use crate::{
    editor::read_file,
    runtime::{Command, Link, Runtime, View},
    theme::*,
};
use eframe::egui::*;
use fly_fight::protocol;
use rfd::FileDialog;

pub struct SerialUi {
    ports: Vec<String>,
    port: String,
    baud: u32,
    hz: u32,
    custom: bool,
    text: String,
    notice: String,
}

impl Default for SerialUi {
    fn default() -> Self {
        Self {
            ports: Vec::new(),
            port: String::new(),
            baud: 115200,
            hz: 50,
            custom: false,
            text: protocol::DEFAULT_TEMPLATE.into(),
            notice: String::new(),
        }
    }
}

impl SerialUi {
    pub fn scan(&mut self) {
        match serialport::available_ports() {
            Ok(ports) => {
                self.ports = ports.into_iter().map(|p| p.port_name).collect();
                self.ports.sort();
                self.ports.dedup();
                self.notice = if self.ports.is_empty() {
                    "未检测到串口".into()
                } else {
                    String::new()
                };
                if !self.ports.contains(&self.port) {
                    self.port = self.ports.first().cloned().unwrap_or_default();
                }
            }
            Err(e) => self.notice = e.to_string(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, rt: &Runtime, view: &View) {
        let connected = view.port.is_some();
        ui.horizontal(|ui| {
            heading(ui, "串口输出");
            ui.label(small("AURIX TC  /  8N1"));
        });
        ui.add_enabled_ui(!connected, |ui| {
            ui.horizontal(|ui| {
                ComboBox::from_id_salt("ports")
                    .selected_text(if self.port.is_empty() {
                        "选择串口"
                    } else {
                        &self.port
                    })
                    .width(146.)
                    .show_ui(ui, |ui| {
                        for port in &self.ports {
                            ui.selectable_value(&mut self.port, port.clone(), port);
                        }
                    });
                if ui.button("刷新").clicked() {
                    self.scan();
                }
            });
            ui.horizontal(|ui| {
                ComboBox::from_id_salt("baud")
                    .selected_text(format!("{} bps", self.baud))
                    .width(126.)
                    .show_ui(ui, |ui| {
                        for b in [9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600] {
                            ui.selectable_value(&mut self.baud, b, b.to_string());
                        }
                    });
                ComboBox::from_id_salt("hz")
                    .selected_text(format!("{} Hz", self.hz))
                    .width(81.)
                    .show_ui(ui, |ui| {
                        for rate in [1, 5, 10, 20, 25, 50, 100] {
                            ui.selectable_value(&mut self.hz, rate, format!("{rate} Hz"));
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.custom, false, "TC v1 二进制");
                ui.selectable_value(&mut self.custom, true, "ASCII 模板");
            });
            if self.custom {
                ui.add(
                    TextEdit::multiline(&mut self.text)
                        .font(TextStyle::Monospace)
                        .desired_width(ui.available_width())
                        .desired_rows(4)
                        .char_limit(2048),
                );
                ui.label(small(r"字段示例  {speed:.2}  {yaw}  {crc16}  \r\n"));
                ui.horizontal(|ui| {
                    if ui.button("还原").clicked() {
                        self.text = protocol::DEFAULT_TEMPLATE.into();
                    }
                    if ui.button("导入").clicked() {
                        rt.command(Command::Run(false));
                        if let Some(path) =
                            FileDialog::new().add_filter("ASCII", &["txt"]).pick_file()
                        {
                            match read_file(&path, 2048) {
                                Ok(t) => {
                                    self.text = t;
                                    self.notice.clear();
                                }
                                Err(e) => self.notice = e,
                            }
                        }
                    }
                    if ui.button("导出").clicked() {
                        rt.command(Command::Run(false));
                        if let Some(path) =
                            FileDialog::new().set_file_name("template.txt").save_file()
                        {
                            self.notice = std::fs::write(path, &self.text)
                                .map(|_| "已保存模板".to_string())
                                .unwrap_or_else(|e| e.to_string());
                        }
                    }
                });
            }
        });
        let cfg = Link {
            port: self.port.clone(),
            baud: self.baud,
            hz: self.hz,
            template: self.custom.then(|| self.text.clone()),
        };
        let preview = protocol::encode(&view.sample, view.sent as u16, cfg.template.as_deref());
        let valid = preview
            .as_ref()
            .is_ok_and(|bytes| bytes.len() as u32 * 10 * self.hz <= self.baud);
        ui.horizontal(|ui| {
            if connected {
                if button(ui, "断开连接", 105., false).clicked() {
                    rt.command(Command::Disconnect);
                }
            } else if ui
                .add_enabled(
                    valid && !self.port.is_empty(),
                    Button::new(RichText::new("连接串口").color(BG))
                        .fill(MINT)
                        .min_size(vec2(105., 32.)),
                )
                .clicked()
            {
                self.notice.clear();
                rt.command(Command::Connect(cfg));
            }
            if ui
                .add_enabled(
                    connected && !view.running,
                    Button::new("发送一帧").min_size(vec2(105., 32.)),
                )
                .clicked()
            {
                rt.command(Command::Once);
            }
        });
        if !self.notice.is_empty() {
            ui.label(small(&self.notice));
        }
        if let Some(err) = &view.error {
            ui.colored_label(RED, err);
            if ui.button("清除错误").clicked() {
                rt.command(Command::Disconnect);
            }
        }
        ui.label(small("连接后随仿真发送，暂停后停止周期发送。"));
        ui.separator();
        match preview {
            Ok(bytes) => {
                let usage = bytes.len() as f32 * 1000. * self.hz as f32 / self.baud as f32;
                ui.label(
                    RichText::new(format!("帧预览    {} B    带宽 {:.0}%", bytes.len(), usage))
                        .color(if valid { DIM } else { RED })
                        .size(13.),
                );
                let text = if self.custom {
                    String::from_utf8_lossy(&bytes)
                        .replace('\r', "\\r")
                        .replace('\n', "\\n")
                } else {
                    bytes
                        .chunks(8)
                        .map(|chunk| {
                            chunk
                                .iter()
                                .map(|b| format!("{b:02X}"))
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                Frame::new()
                    .fill(BG)
                    .inner_margin(10)
                    .corner_radius(6)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(RichText::new(&text).monospace().color(CYAN).size(13.))
                                .wrap(),
                        );
                    });
                ui.horizontal(|ui| {
                    ui.label(small(format!("已发送 {} 帧", view.sent)));
                    if ui.button("复制预览").clicked() {
                        ui.ctx().copy_text(text);
                    }
                });
                if !valid {
                    ui.colored_label(RED, "请降低频率或提高波特率");
                }
            }
            Err(e) => {
                ui.colored_label(RED, e);
            }
        }
    }
}

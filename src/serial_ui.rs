use crate::{
    editor::read_file,
    runtime::{Command, Link, Mode, Runtime, View},
    theme::*,
};
use eframe::egui::*;
use fly_fight::{
    feedback::{DEFAULT_TEMPLATE, SIMPLE_TEMPLATE, Template},
    protocol,
};
use rfd::FileDialog;

pub struct SerialUi {
    ports: Vec<String>,
    port: String,
    baud: u32,
    hz: u32,
    tx_text: bool,
    tx: String,
    rx_text: bool,
    pub rx: String,
    test_line: String,
    notice: String,
    show_rx: bool,
}

const EXAMPLE: &str = "$TC,65535,4294967295,1,4660,123456,6,6,3,6,9,1,-1250,3750,125,12500,-10025,350,-125,-550,-210,42,840,12100,1,0*83A2";

impl Default for SerialUi {
    fn default() -> Self {
        Self {
            ports: Vec::new(),
            port: String::new(),
            baud: 115200,
            hz: 50,
            tx_text: false,
            tx: protocol::DEFAULT_TEMPLATE.into(),
            rx_text: false,
            rx: DEFAULT_TEMPLATE.trim_end().into(),
            test_line: EXAMPLE.into(),
            notice: String::new(),
            show_rx: true,
        }
    }
}

fn bytes_text(bytes: &[u8], ascii: bool) -> String {
    if ascii {
        String::from_utf8_lossy(bytes)
            .replace('\r', r"\r")
            .replace('\n', r"\n")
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
    }
}

fn preview(ui: &mut Ui, text: String) {
    Frame::new()
        .fill(BG)
        .inner_margin(9)
        .corner_radius(6)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(Label::new(RichText::new(&text).monospace().color(CYAN).size(13.)).wrap());
        });
    if ui.button("复制预览").clicked() {
        ui.ctx().copy_text(text);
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

    fn config(&self, mode: Mode) -> Link {
        Link {
            mode,
            port: self.port.clone(),
            baud: self.baud,
            hz: self.hz,
            template: self.tx_text.then(|| self.tx.clone()),
            receive_template: self.rx_text.then(|| self.rx.clone()),
        }
    }

    fn template(&mut self, ui: &mut Ui, rt: &Runtime, rx: bool) {
        let text = if rx { &mut self.rx } else { &mut self.tx };
        ui.add(
            TextEdit::multiline(text)
                .font(TextStyle::Monospace)
                .desired_width(ui.available_width())
                .desired_rows(3)
                .char_limit(2048),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button("默认").clicked() {
                *text = if rx {
                    DEFAULT_TEMPLATE.trim_end().into()
                } else {
                    protocol::DEFAULT_TEMPLATE.into()
                };
                if rx {
                    self.test_line = EXAMPLE.into();
                }
            }
            if rx && ui.button("简版").clicked() {
                *text = SIMPLE_TEMPLATE.trim_end().into();
                self.test_line = "$D,12,240,4,6,2,5,10.2,-3.5,75".into();
            }
            if ui.button("导入").clicked() {
                rt.command(Command::Run(false));
                if let Some(path) = FileDialog::new().add_filter("ASCII", &["txt"]).pick_file() {
                    match read_file(&path, 2048) {
                        Ok(t) => {
                            *text = t;
                            self.notice.clear();
                        }
                        Err(e) => self.notice = e,
                    }
                }
            }
            if ui.button("导出").clicked() {
                rt.command(Command::Run(false));
                if let Some(path) = FileDialog::new()
                    .set_file_name(if rx { "feedback.txt" } else { "telemetry.txt" })
                    .save_file()
                {
                    self.notice = std::fs::write(path, text.as_bytes())
                        .map(|_| "模板已保存".to_string())
                        .unwrap_or_else(|e| e.to_string());
                }
            }
        });
        if rx {
            ui.label(small(
                "按行接收，支持 LF 和 CRLF。字段之间用逗号或其他固定文本分隔。",
            ));
            ui.collapsing("接收字段与单位", |ui| {
                ui.label(small("必填  {seq} {time_ms} {index} {kind} {phase} {decision}"));
                ui.label(small("节点从 0 开始，未知填 65535。仿真关联需同时回显 {echo_seq} 和 {echo_ms}。"));
                ui.label(small("位置  {x} {y} {z} 以 m 计，{speed} 以 m/s 计。{x} 与 {y} 成对使用。"));
                ui.label(small("角度  {yaw} {pitch} {roll} {steer} {flap} 用度，{throttle} {brake} 用百分数。"));
                ui.label(small("状态  {reason} {position_valid} {gps_valid} {failsafe} {battery_mv}。有效位为 0 或 1。"));
                ui.label(small("默认模板用整数表示 mm、mm/s、0.01° 和千分比。可选 {crc16} 放在末尾。"));
            });
        } else {
            ui.label(small(r"字段示例  {speed:.2}  {yaw}  {crc16}  \r\n"));
        }
    }

    pub fn show(&mut self, ui: &mut Ui, rt: &Runtime, v: &View, offline: bool) {
        let connected = v.port.is_some();
        let field = v.mode == Mode::Field;
        ui.horizontal(|ui| {
            heading(
                ui,
                if field {
                    "实机串口"
                } else {
                    "双向串口"
                },
            );
            ui.label(small("AURIX TC  /  8N1"));
        });
        if field {
            ui.colored_label(
                CYAN,
                RichText::new(if offline {
                    "回放中 · 退出回放后可连接串口"
                } else {
                    "只接收板端上报，不发送仿真帧"
                })
                .size(12.),
            );
        }
        ui.add_enabled_ui(!connected, |ui| {
            ui.horizontal(|ui| {
                ComboBox::from_id_salt("ports")
                    .selected_text(if self.port.is_empty() {
                        "选择串口"
                    } else {
                        &self.port
                    })
                    .width(157.)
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
                    .width(131.)
                    .show_ui(ui, |ui| {
                        for b in [9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600] {
                            ui.selectable_value(&mut self.baud, b, b.to_string());
                        }
                    });
                if !field {
                    ComboBox::from_id_salt("hz")
                        .selected_text(format!("TX {} Hz", self.hz))
                        .width(105.)
                        .show_ui(ui, |ui| {
                            for rate in [1, 5, 10, 20, 25, 50, 100] {
                                ui.selectable_value(&mut self.hz, rate, format!("{rate} Hz"));
                            }
                        });
                }
            });
        });
        let cfg = self.config(v.mode);
        let tx_preview = (!field).then(|| cfg.frame(&v.sample, v.sent as u16));
        let rx_check = cfg
            .receive_template
            .as_deref()
            .map(Template::compile)
            .transpose();
        let tx_error = tx_preview.as_ref().and_then(|p| p.as_ref().err());
        let valid = tx_error.is_none() && rx_check.is_ok();
        ui.horizontal(|ui| {
            if connected {
                if button(ui, "断开连接", 112., false).clicked() {
                    rt.command(Command::Disconnect);
                }
            } else if ui
                .add_enabled(
                    valid && !self.port.is_empty() && !offline,
                    Button::new(
                        RichText::new(if field {
                            "连接并接收"
                        } else {
                            "连接串口"
                        })
                        .color(BG),
                    )
                    .fill(MINT)
                    .min_size(vec2(112., 32.)),
                )
                .clicked()
            {
                self.notice.clear();
                rt.command(Command::Connect(cfg));
            }
            if !field
                && ui
                    .add_enabled(
                        connected && !v.running,
                        Button::new("发送一帧").min_size(vec2(101., 32.)),
                    )
                    .clicked()
            {
                rt.command(Command::Once);
            }
        });
        if let Some(e) = &v.error {
            ui.colored_label(RED, e);
            if ui.button("清除错误").clicked() {
                rt.command(Command::Disconnect);
            }
        }
        if !self.notice.is_empty() {
            ui.label(small(&self.notice));
        }
        if let Some(err) = tx_error {
            ui.colored_label(RED, format!("发送 · {err}"));
        }
        if let Err(err) = &rx_check {
            ui.colored_label(RED, format!("接收 · {err}"));
        }
        ui.separator();
        if field {
            heading(ui, "接收格式");
        } else {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.show_rx, true, "RX  接收");
                ui.selectable_value(&mut self.show_rx, false, "TX  发送");
            });
        }
        let rx = field || self.show_rx;
        ui.add_enabled_ui(!connected, |ui| {
            let mode = if rx {
                &mut self.rx_text
            } else {
                &mut self.tx_text
            };
            ui.horizontal(|ui| {
                ui.selectable_value(mode, false, if rx { "回传 v1" } else { "TC v1 二进制" });
                ui.selectable_value(mode, true, "ASCII 模板");
            });
            if *mode {
                self.template(ui, rt, rx);
            }
        });
        if rx {
            if self.rx_text {
                ui.collapsing("粘贴一帧测试模板", |ui| {
                    ui.add(
                        TextEdit::multiline(&mut self.test_line)
                            .font(TextStyle::Monospace)
                            .desired_width(ui.available_width())
                            .desired_rows(3)
                            .char_limit(514),
                    );
                    if let Ok(Some(t)) = &rx_check {
                        match t.parse(self.test_line.as_bytes()) {
                            Ok(r) => {
                                ui.colored_label(
                                    MINT,
                                    format!(
                                        "帧 {} · {} · {} · {}",
                                        r.seq,
                                        r.kind.label(),
                                        r.phase.label(),
                                        r.decision_label()
                                    ),
                                );
                            }
                            Err(e) => {
                                ui.colored_label(RED, e);
                            }
                        }
                    }
                });
            } else {
                ui.label(small("5A A5 01 3A  ·  58 B  ·  CRC16  ·  小端"));
            }
            if !offline {
                let s = &v.rx;
                ui.separator();
                heading(ui, "接收统计");
                ui.label(small(format!(
                    "有效 {}     坏帧 {}     估计丢帧 {}",
                    s.count.accepted, s.rejected, s.count.lost
                )));
                ui.label(small(format!(
                    "重复 {}     乱序 {}     重启 {}",
                    s.count.duplicate, s.count.out_of_order, s.count.restarts
                )));
                ui.label(small(format!(
                    "接收 {} B     丢弃 {} B",
                    s.bytes, s.discarded
                )));
                if !field {
                    ui.label(small(format!(
                        "输入已匹配 {}     未匹配 {}",
                        s.count.matched, s.count.unmatched
                    )));
                }
                if let Some(msg) = &s.last_error {
                    ui.colored_label(ORANGE, small(format!("最近错误 · {msg}")).color(ORANGE));
                }
                if !s.raw.is_empty() {
                    ui.label(small(if connected {
                        "最近一帧"
                    } else {
                        "断开前最后一帧"
                    }));
                    preview(ui, bytes_text(&s.raw, !s.raw.starts_with(&[0x5a, 0xa5])));
                } else if connected {
                    ui.label(small("等待首个有效回传帧"));
                }
            }
        } else if let Some(Ok(bytes)) = tx_preview {
            ui.label(small("暂停只停止周期发送，仍会接收板端数据。"));
            ui.label(small(format!(
                "发送预览    {} B    带宽 {:.0}%",
                bytes.len(),
                bytes.len() as f32 * 1000. * self.hz as f32 / self.baud as f32
            )));
            preview(ui, bytes_text(&bytes, self.tx_text));
        }
    }
}

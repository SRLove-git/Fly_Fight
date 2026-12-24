use super::*;
use fly_fight::vision::{Camera, ColorMode, ModelInfo, RESOLUTIONS};
use rfd::FileDialog;
use std::ops::RangeInclusive;

fn number(
    ui: &mut Ui,
    name: &str,
    value: &mut f32,
    range: RangeInclusive<f32>,
    speed: f32,
    suffix: &str,
) {
    let decimals = if speed >= 0.5 {
        0
    } else if speed >= 0.05 {
        1
    } else {
        2
    };
    ui.horizontal(|ui| {
        ui.label(name);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_sized(
                [102., 26.],
                DragValue::new(value)
                    .range(range)
                    .speed(speed)
                    .fixed_decimals(decimals)
                    .suffix(suffix),
            );
        });
    });
}
fn mm(ui: &mut Ui, name: &str, metres: &mut f32, range: RangeInclusive<f32>) {
    let original = *metres * 1000.;
    let mut v = original;
    number(ui, name, &mut v, range, 1., " mm");
    if v != original {
        *metres = v / 1000.;
    }
}

fn resolution([w, h]: [u32; 2]) -> String {
    format!("{w} × {h}")
}

impl SceneUi {
    pub fn controls(&mut self, ui: &mut Ui, field: bool, speed: &mut f32, gps: &mut bool) {
        ui.spacing_mut().item_spacing.y = 6.;
        let w = (ui.available_width() - 8.) * 0.5;
        ui.horizontal(|ui| {
            for (page, title) in [(Page::Car, "车模与赛道"), (Page::Camera, "摄像头")] {
                let active = page == self.page;
                let text = RichText::new(title).color(if active { CYAN } else { DIM });
                if ui
                    .add_sized(
                        [w, 30.],
                        Button::new(text).fill(if active {
                            Color32::from_rgb(33, 59, 81)
                        } else {
                            BG
                        }),
                    )
                    .clicked()
                {
                    self.page = page;
                }
            }
        });
        if let Some((msg, ok)) = &self.message
            && ui
                .add(
                    Button::new(small(format!("{msg}  ×")).color(if *ok { MINT } else { ORANGE }))
                        .frame(false),
                )
                .clicked()
        {
            self.message = None;
        }
        if self.import.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(small("正在读取车模…"));
                if ui.button("取消").clicked() {
                    self.import = None;
                }
            });
        }
        let Some(info) = self.display.as_ref().map(|d| d.renderer.info().clone()) else {
            ui.label(small("3D 渲染未就绪"));
            return;
        };
        ui.push_id(self.page == Page::Camera, |ui| {
            if self.page == Page::Car {
                self.car(ui, &info);
                ui.separator();
                heading(ui, "赛道与仿真");
                number(
                    ui,
                    "路面宽度",
                    &mut self.profile.lane_width,
                    0.4..=8.0,
                    0.01,
                    " m",
                );
                ui.checkbox(&mut self.profile.guide_line, "显示中心虚线")
                    .on_hover_text("会进入车载画面");
                if !field {
                    number(ui, "目标速度", speed, 0.0..=30., 0.1, " m/s");
                    ui.checkbox(gps, "GPS 定位有效");
                }
            } else {
                self.camera(ui, &info);
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            if button(ui, "读取参数", w, false).clicked()
                && let Some(path) = FileDialog::new()
                    .add_filter("车模和镜头参数", &["json"])
                    .pick_file()
            {
                let result = Profile::load(&path).map(|p| {
                    self.profile = p;
                    "已读取车模、镜头和路宽参数".into()
                });
                self.notify(result);
            }
            if button(ui, "保存参数", w, false).clicked()
                && let Some(path) = FileDialog::new()
                    .add_filter("车模和镜头参数", &["json"])
                    .set_file_name("profile.json")
                    .save_file()
            {
                self.notify(self.profile.save(&path).map(|_| "已保存参数 JSON".into()));
            }
        });
        ui.label(small(
            "JSON 包含车模尺寸、镜头及路宽。自定义车模需另行载入。",
        ));
    }

    fn car(&mut self, ui: &mut Ui, info: &ModelInfo) {
        ui.add_space(1.);
        ui.add(Label::new(RichText::new(&info.name).strong().size(16.)).truncate())
            .on_hover_text(&info.name);
        ui.label(small(format!(
            "{} 三角面   ·   {} 车轮   ·   {} 贴图",
            info.triangles, info.wheel_count, info.images
        )));
        let w = (ui.available_width() - 8.) * 0.5;
        ui.add_enabled_ui(self.import.is_none(), |ui| {
            ui.horizontal(|ui| {
                if button(ui, "导入车模", w, true)
                    .on_hover_text("导入本机可信的 .blend 或单文件 .glb")
                    .clicked()
                    && let Some(path) = FileDialog::new()
                        .add_filter("可信车模 · Blender / 二进制 glTF", &["blend", "glb"])
                        .pick_file()
                {
                    self.start_import(path, ui.ctx());
                }
                if button(ui, "恢复默认", w, false).clicked() {
                    self.install(Ok(Model::builtin()), true);
                }
            });
        });
        ui.collapsing("Blender 路径与导入说明", |ui| {
            ui.label(small(
                "仅打开可信的 .blend。默认自动查找 Blender，GLB 可直接读取。",
            ));
            if let Some(path) = &self.blender {
                ui.label(small(path.display().to_string()));
            }
            ui.horizontal(|ui| {
                if ui.button("选择程序").clicked()
                    && let Some(path) = FileDialog::new()
                        .set_title("选择 Blender 可执行文件")
                        .pick_file()
                {
                    self.blender = Some(path);
                }
                if ui.button("自动查找").clicked() {
                    self.blender = None;
                }
            });
            ui.label(small(
                "Blender 里车头沿 +X，顶面沿 +Z，单位为米。可用 FF_Camera 指定镜头。",
            ));
        });
        ui.separator();
        let a = &mut self.profile.alignment;
        let prev = *a;
        ui.horizontal(|ui| {
            ui.label("车头方向");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let labels = ["+X", "+Y", "−X", "−Y"];
                ComboBox::from_id_salt("front")
                    .width(102.)
                    .selected_text(labels[a.front as usize])
                    .show_ui(ui, |ui| {
                        for (i, label) in labels.iter().enumerate() {
                            ui.selectable_value(&mut a.front, i as u8, *label);
                        }
                    });
            });
        });
        mm(ui, "标称车长", &mut a.length, 50.0..=3000.0);
        mm(ui, "车底偏移", &mut a.lift, -100.0..=1000.0);
        if let Some([base, track]) = info.axles(*a) {
            let b = base - a.wheelbase_adjust;
            let t = track - a.track_adjust;
            let mut wheelbase = base;
            let mut width = track;
            mm(
                ui,
                "轴距",
                &mut wheelbase,
                ((b - 0.04) * 1000.).max(10.)..=(b + 0.04) * 1000.,
            );
            mm(
                ui,
                "轮距",
                &mut width,
                ((t - 0.035) * 1000.).max(10.)..=(t + 0.035) * 1000.,
            );
            if wheelbase != base {
                a.wheelbase_adjust = (wheelbase - b).clamp(-0.04, 0.04);
            }
            if width != track {
                a.track_adjust = (width - t).clamp(-0.035, 0.035);
            }
        }
        if info.has_kit {
            ui.checkbox(&mut a.show_kit, "显示电控板与镜头支架");
        }
        if self.builtin {
            ui.label(small("R_photo 模型尺寸，镜头视场与下俯角待标定。"));
        }
        if *a != prev
            && (info.mount(prev) == Some(self.profile.camera.mount)
                || (self.builtin && self.profile.camera.mount == Default::default()))
            && let Some(m) = info.mount(*a)
        {
            self.profile.camera.mount = m;
        }
    }

    fn camera(&mut self, ui: &mut Ui, info: &ModelInfo) {
        let w = (ui.available_width() - 8.) * 0.5;
        let camera = &mut self.profile.camera;
        ui.horizontal(|ui| {
            ui.label("输出尺寸");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ComboBox::from_id_salt("res")
                    .width(145.)
                    .selected_text(resolution(camera.resolution))
                    .show_ui(ui, |ui| {
                        for size in RESOLUTIONS {
                            ui.selectable_value(&mut camera.resolution, size, resolution(size));
                        }
                    });
            });
        });
        ui.horizontal(|ui| {
            for mode in [ColorMode::Rgb, ColorMode::Gray, ColorMode::Binary] {
                ui.selectable_value(&mut camera.color, mode, mode.label());
            }
        });
        if camera.color == ColorMode::Binary {
            ui.add(Slider::new(&mut camera.threshold, 0..=255).text("阈值"));
        }
        ui.label(small(format!(
            "焦距 {:.1} px    垂直视场 {:.1}°    {} 通道",
            camera.focal_pixels(),
            camera.vertical_fov(),
            camera.color.channels()
        )));
        let mut save = None;
        ui.add_enabled_ui(self.feed.texture.is_some(), |ui| {
            ui.horizontal(|ui| {
                if button(ui, "保存 PNG", w, true).clicked() {
                    save = Some("png");
                }
                if button(ui, "保存 RAW", w, false)
                    .on_hover_text("从左上角逐行输出 RGB888 或 8 位亮度")
                    .clicked()
                {
                    save = Some("raw");
                }
            });
            let [width, height] = camera.resolution;
            let bytes = width * height * camera.color.channels();
            if button(
                ui,
                &format!("导出 C 头文件 · {:.1} KiB", bytes as f32 / 1024.),
                ui.available_width(),
                false,
            )
            .on_hover_text("单帧静态数组占用的字节数，建议先用 188 × 120 灰度图测试")
            .clicked()
            {
                save = Some("h");
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            heading(ui, "镜头安装位");
            let source = info.mount(self.profile.alignment);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(source.is_some(), Button::new("读取模型镜头"))
                    .on_hover_text("使用车模中的 FF_Camera")
                    .clicked()
                    && let Some(m) = source
                {
                    camera.mount = m;
                }
            });
        });
        let m = &mut camera.mount;
        mm(ui, "前移 (+X)", &mut m.forward, -3000.0..=3000.);
        mm(ui, "左移 (+Y)", &mut m.left, -3000.0..=3000.);
        mm(ui, "高度 (+Z)", &mut m.height, 5.0..=3000.);
        number(ui, "下俯角", &mut m.down_deg, -89.0..=89., 0.1, "°");
        number(ui, "左偏角", &mut m.yaw_deg, -180.0..=180., 0.1, "°");
        number(ui, "横滚角", &mut m.roll_deg, -180.0..=180., 0.1, "°");
        number(ui, "水平视场", &mut m.horizontal_fov, 20.0..=155., 0.1, "°");
        ui.checkbox(&mut camera.show_body, "镜头内显示车体");
        ui.separator();
        heading(ui, "成像参数");
        number(
            ui,
            "曝光补偿",
            &mut camera.exposure_ev,
            -3.0..=3.,
            0.1,
            " EV",
        );
        number(ui, "径向畸变", &mut camera.distortion, -0.4..=0.4, 0.01, "");
        number(ui, "噪声幅度", &mut camera.noise, 0.0..=50., 0.5, "");
        if ui.button("恢复默认镜头参数").clicked() {
            *camera = Camera {
                mount: info.mount(self.profile.alignment).unwrap_or_default(),
                ..Default::default()
            };
        }
        if let Some(ext) = save
            && let Some(d) = &self.display
            && let Some(f) = &d.camera
        {
            let name = if ext == "h" {
                "ff_camera_frame.h".into()
            } else {
                format!("camera_{}ms.{ext}", self.feed.pose.map_or(0, |p| p.time_ms))
            };
            if let Some(mut path) = FileDialog::new()
                .add_filter(ext.to_uppercase(), &[ext])
                .set_file_name(name)
                .save_file()
            {
                if path.extension().is_none() {
                    path.set_extension(ext);
                }
                let result = if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext))
                {
                    d.renderer
                        .read(&f.target)
                        .and_then(|frame| frame.save(&path))
                        .map(|_| format!("已保存 {}", path.display()))
                } else {
                    Err(format!("文件名应以 .{ext} 结尾"))
                };
                self.notify(result);
            }
        }
    }
}

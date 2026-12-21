use super::*;
use crate::{
    dashboard,
    editor::Editor,
    review::Review,
    runtime::{Command, Runtime},
};
use fly_fight::{
    sim::{Phase, Simulation},
    vision::Viewpoint,
};

pub(super) struct Orbit {
    rotation: f32,
    tilt: f32,
    zoom: f32,
    offset: Vec3,
}
impl Default for Orbit {
    fn default() -> Self {
        Self {
            rotation: 0.,
            tilt: 0.,
            zoom: 1.,
            offset: Vec3::ZERO,
        }
    }
}

pub(super) struct Probe {
    pose: Pose,
    pixel: [u32; 2],
    camera: fly_fight::vision::Camera,
    label: String,
}

fn image_pixel(rect: Rect, pos: Pos2, size: [u32; 2]) -> Option<[u32; 2]> {
    if !rect.contains(pos) || !rect.is_positive() {
        return None;
    }
    let uv = (pos - rect.min) / rect.size();
    Some([
        ((uv.x * size[0] as f32) as u32).min(size[0] - 1),
        ((uv.y * size[1] as f32) as u32).min(size[1] - 1),
    ])
}

impl SceneUi {
    fn pixel_probe(&mut self, p: &Painter, resp: &Response, rect: Rect) {
        let Some(pose) = self.feed.pose else { return };
        let camera = self.profile.camera;
        let [w, h] = camera.resolution;
        if resp.secondary_clicked() {
            self.probe = None;
        }
        if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
            && let Some(pixel) = image_pixel(rect, pos, [w, h])
            && let Some(d) = &self.display
            && let Some(f) = &d.camera
            && f.target.resolution() == [w, h]
            && f.target.color() == camera.color
        {
            match d.renderer.read(&f.target) {
                Ok(frame) => {
                    let [x, y] = pixel;
                    let n = frame.color.channels() as usize;
                    let k = (y * w + x) as usize * n;
                    let values = if n == 3 {
                        format!(
                            "RGB  {}  {}  {}",
                            frame.bytes[k],
                            frame.bytes[k + 1],
                            frame.bytes[k + 2]
                        )
                    } else {
                        format!("Y  {}", frame.bytes[k])
                    };
                    self.probe = Some(Probe {
                        pose,
                        pixel,
                        camera,
                        label: format!("{} ms   ·   ({x}, {y})   ·   {values}", pose.time_ms),
                    });
                }
                Err(e) => self.notify(Err(e)),
            }
        }
        if let Some(probe) = &self.probe
            && camera == probe.camera
        {
            if pose == probe.pose {
                let [x, y] = probe.pixel;
                let at = rect.min
                    + rect.size() * vec2((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
                p.circle_stroke(at, 6., Stroke::new(4., BG));
                p.circle_stroke(at, 6., Stroke::new(1.5, MINT));
            }
            badge(p, rect.left_bottom() + vec2(10., -42.), &probe.label, MINT);
        }
    }
}

fn fit_image(p: &Painter, id: TextureId, bounds: Rect, [w, h]: [u32; 2]) -> Rect {
    let original = vec2(w as f32, h as f32);
    let scale = (bounds.size() / original).min_elem();
    let rect = Rect::from_center_size(bounds.center(), original * scale);
    p.image(
        id,
        rect,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
    rect
}

impl SceneUi {
    fn change_view(&mut self, mode: ViewMode) {
        self.view = mode;
        self.orbit = Orbit::default();
    }

    pub fn sidebar(
        &mut self,
        ui: &mut Ui,
        editor: &mut Editor,
        v: &View,
        rt: &Runtime,
        speed: f32,
        gps: bool,
    ) -> bool {
        let mut located = false;
        Panel::left("scene sidebar")
            .exact_size(224.)
            .resizable(false)
            .frame(Frame::new().fill(PANEL).inner_margin(13))
            .show(ui, |ui| {
                let camera = self.profile.camera;
                let inset = self.feed.alternate.is_some();
                let [w, h] = if inset { [400, 300] } else { camera.resolution };
                ui.horizontal(|ui| {
                    heading(
                        ui,
                        if inset {
                            "跟车视角"
                        } else {
                            "车载镜头"
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            small(if inset {
                                "外部".into()
                            } else {
                                format!("{w} × {h}")
                            })
                            .color(CYAN),
                        );
                    });
                });
                let width = ui.available_width();
                let height = (width * h as f32 / w as f32).clamp(70., 155.);
                let (r, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                let p = ui.painter_at(r);
                p.rect_filled(r, 4, BG);
                if let Some(id) = self.feed.alternate.or(self.feed.texture) {
                    fit_image(&p, id, r, [w, h]);
                }
                if resp.hovered() {
                    p.rect_stroke(r, 4, Stroke::new(2., CYAN), StrokeKind::Inside);
                }
                if resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("切换车载画面与跟车视角")
                    .clicked()
                {
                    self.change_view(if self.view == ViewMode::Sensor {
                        ViewMode::Chase
                    } else {
                        ViewMode::Sensor
                    });
                    self.page = Page::Camera;
                }
                ui.horizontal(|ui| {
                    ui.label(small(format!(
                        "{}  ·  {:.0}°  ·  {:.0} mm",
                        camera.color.label(),
                        camera.mount.horizontal_fov,
                        camera.mount.height * 1000.
                    )));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                Button::new(small(if inset { "跟车" } else { "放大" }).color(CYAN))
                                    .frame(false),
                            )
                            .clicked()
                        {
                            self.change_view(if inset {
                                ViewMode::Chase
                            } else {
                                ViewMode::Sensor
                            });
                            self.page = Page::Camera;
                        }
                    });
                });
                ui.separator();
                ui.label(RichText::new("赛道定位").strong().size(16.));
                ui.add(Label::new(small(&editor.track.name)).truncate());
                self.mini_map(ui, editor);
                let enabled = v.port.is_none() && speed > 0.;
                let tip = if v.port.is_some() {
                    "已连接串口，跳转停用"
                } else if speed == 0. {
                    "提高目标速度后可定位"
                } else {
                    "点击节点，按目标速度重算至入口"
                };
                ui.label(small(tip).color(if enabled { DIM } else { ORANGE }));
                ui.spacing_mut().item_spacing.y = 3.;
                ScrollArea::vertical()
                    .id_salt("locate")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (i, node) in editor.route.nodes().iter().enumerate() {
                            let (r, response) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 30.),
                                Sense::click(),
                            );
                            if !ui.is_rect_visible(r) {
                                continue;
                            }
                            let active = self.feed.sample.is_some_and(|a| a.index == i);
                            let p = ui.painter();
                            if active || enabled && response.hovered() {
                                p.rect_filled(
                                    r,
                                    5,
                                    if active {
                                        Color32::from_rgb(27, 64, 67)
                                    } else {
                                        CARD
                                    },
                                );
                            }
                            let origin = r.left_center();
                            p.text(
                                origin + vec2(7., 0.),
                                Align2::LEFT_CENTER,
                                format!("{:02}", i + 1),
                                FontId::monospace(12.),
                                DIM,
                            );
                            symbol(p, origin + vec2(40., 0.), node.kind, 7.);
                            p.text(
                                origin + vec2(55., 0.),
                                Align2::LEFT_CENTER,
                                editor.route.label(i),
                                FontId::proportional(14.),
                                if active { MINT } else { TEXT },
                            );
                            p.text(
                                r.right_center() - vec2(5., 0.),
                                Align2::RIGHT_CENTER,
                                format!("{:.1} m", editor.route.marks[i]),
                                FontId::monospace(12.),
                                DIM,
                            );
                            if enabled
                                && response.on_hover_cursor(CursorIcon::PointingHand).clicked()
                            {
                                let distance = editor.route.marks[i];
                                let mut sim = Simulation::new(&editor.route);
                                sim.sample.gps_valid = gps;
                                while sim.sample.distance < distance
                                    && sim.sample.time_ms < 1_800_000
                                {
                                    sim.step(&editor.route, speed, gps);
                                }
                                if sim.sample.distance < distance {
                                    self.notify(Err("定位超过 30 分钟，请提高目标速度".into()));
                                } else {
                                    editor.selected = i;
                                    rt.command(Command::Locate(editor.route.clone(), sim));
                                    located = true;
                                }
                            }
                        }
                    });
            });
        located
    }

    fn mini_map(&self, ui: &mut Ui, editor: &Editor) {
        let Some(d) = self.display.as_ref() else {
            return;
        };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 92.), Sense::hover());
        let p = ui.painter_at(r);
        p.rect_filled(r, 6, BG);
        let scale = ((r.width() - 14.) / d.size.x).min((r.height() - 14.) / d.size.y);
        let coord = |x: f32, y: f32| r.center() + vec2(x - d.center.x, d.center.y - y) * scale;
        let route = &editor.route;
        let point = |s: f32| {
            let [x, y] = route.at(s);
            coord(x, y)
        };
        let total = route.total();
        let n = (route.nodes().len() * 12).clamp(90, 800);
        let steps = |distance: f32| -> Vec<_> {
            (0..=n)
                .map(|i| point(distance * i as f32 / n as f32))
                .collect()
        };
        p.add(Shape::line(
            steps(total),
            Stroke::new(3., Color32::from_rgb(67, 89, 113)),
        ));
        if let Some(sample) = self.feed.sample {
            if sample.distance > 0. {
                p.add(Shape::line(steps(sample.distance), Stroke::new(2., MINT)));
            }
            for node in route.nodes() {
                p.circle_filled(coord(node.x, node.y), 2., color(node.kind));
            }
            let pos = coord(sample.x, sample.y);
            p.circle_filled(pos, 7., MINT.gamma_multiply(0.28));
            p.circle_filled(pos, 4., MINT);
            p.circle_stroke(pos, 4., Stroke::new(1.2, TEXT));
        }
    }

    pub fn center(&mut self, ui: &mut Ui, v: &View, s: &Screen, review: &mut Review) {
        let field = v.mode == Mode::Field;
        if field {
            Panel::bottom("scene playback")
                .resizable(false)
                .exact_size((ui.available_height() * 0.255).clamp(148., 190.))
                .frame(Frame::new().fill(PANEL).inner_margin(8))
                .show(ui, |ui| dashboard::field(ui, review, s));
        } else {
            Panel::bottom("scene data")
                .resizable(false)
                .exact_size(82.)
                .frame(Frame::new().fill(PANEL).inner_margin(10))
                .show(ui, |ui| self.stats(ui, v));
        }
        Panel::top("scene viewport options")
            .resizable(false)
            .exact_size(50.)
            .frame(
                Frame::new()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(10, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    for (mode, title) in [
                        (ViewMode::Chase, "跟车"),
                        (ViewMode::Orbit, "环视"),
                        (ViewMode::Overview, "全景"),
                        (ViewMode::Sensor, "车载"),
                    ] {
                        let active = self.view == mode;
                        if ui
                            .add_sized(
                                [64., 30.],
                                Button::new(RichText::new(title).color(if active {
                                    CYAN
                                } else {
                                    DIM
                                }))
                                .fill(if active {
                                    Color32::from_rgb(33, 59, 81)
                                } else {
                                    CARD
                                }),
                            )
                            .clicked()
                        {
                            self.change_view(mode);
                            if mode == ViewMode::Sensor {
                                self.page = Page::Camera;
                            }
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.feed.historical {
                            if ui.button("返回当前").clicked() {
                                review.cursor = None;
                            }
                        } else if self.view == ViewMode::Sensor {
                            ui.label(
                                small(if field {
                                    "姿态重建"
                                } else {
                                    "仿真镜头"
                                })
                                .color(CYAN),
                            );
                        } else if ui.button("重置视角").clicked() {
                            self.orbit = Orbit::default();
                        }
                        if ui.available_width() > 155. && self.view == ViewMode::Sensor {
                            ui.label(small("左键取样 · 右键清除"));
                        }
                        if ui.available_width() > 155. && self.view != ViewMode::Sensor {
                            ui.label(small("左键旋转 · 右键平移 · 滚轮缩放"));
                        }
                    });
                });
            });
        CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(0))
            .show(ui, |ui| {
                if let Some(err) = self.fatal.clone() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(35.);
                        heading(ui, "3D 视图不可用");
                        ui.label(RichText::new(err).color(ORANGE));
                        if ui.button("重试").clicked() {
                            self.fatal = None;
                        }
                    });
                    return;
                }
                let (rect, resp) =
                    ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
                let p = ui.painter_at(rect);
                if self.view == ViewMode::Sensor {
                    if let Some(id) = self.feed.texture {
                        let area = fit_image(&p, id, rect, self.profile.camera.resolution);
                        self.pixel_probe(&p, &resp, area);
                        if resp.hovered() {
                            resp.ctx.set_cursor_icon(CursorIcon::Crosshair);
                        }
                    }
                } else if let Err(e) = self.exterior(&resp, &p, rect) {
                    self.fatal = Some(e);
                }
                if field && self.feed.pose.is_none() {
                    badge(
                        &p,
                        rect.left_top() + vec2(13., 13.),
                        "缺少 XY 或航向，等待有效位姿",
                        ORANGE,
                    );
                } else if field {
                    let message = if self.feed.incomplete {
                        "位姿重建 · 缺失的高度或姿态按零显示"
                    } else if s.stale {
                        "位姿重建 · 末帧已过期"
                    } else if s.offline {
                        "回放 · 位姿重建"
                    } else {
                        "实机 · 位姿重建"
                    };
                    badge(
                        &p,
                        rect.left_top() + vec2(13., 13.),
                        message,
                        if s.stale { ORANGE } else { CYAN },
                    );
                } else if self.view != ViewMode::Sensor
                    && let Some(s) = self.feed.sample
                {
                    let prefix = if self.feed.historical {
                        "已匹配输入"
                    } else if v.running {
                        "运行"
                    } else if s.time_ms == 0 {
                        "就绪"
                    } else {
                        "停帧"
                    };
                    let caption = format!(
                        "●  {prefix}    {:.2} s    /    {:02}  {}",
                        s.time_ms as f32 / 1000.,
                        s.index + 1,
                        s.kind.label()
                    );
                    badge(
                        &p,
                        rect.left_top() + vec2(13., 13.),
                        &caption,
                        if self.feed.historical { ORANGE } else { MINT },
                    );
                }
            });
    }

    fn exterior(&mut self, resp: &Response, p: &Painter, rect: Rect) -> Result<(), String> {
        let Some(d) = self.display.as_mut() else {
            return Ok(());
        };
        let pose = self.feed.pose;
        let len = self.profile.alignment.length;
        let aspect = rect.aspect_ratio();
        let orbit = &mut self.orbit;
        if resp.double_clicked() {
            *orbit = Orbit::default();
        }
        if resp.dragged_by(PointerButton::Primary) {
            let motion = resp.drag_delta();
            orbit.rotation = (orbit.rotation + motion.x * 0.34).rem_euclid(360.);
            orbit.tilt = (orbit.tilt + motion.y * 0.26).clamp(-87., 87.);
        }
        if resp.hovered() {
            let delta = resp.ctx.input(|i| i.smooth_scroll_delta.y);
            orbit.zoom = (orbit.zoom * (-delta * 0.0028).exp()).clamp(0.14, 180.);
        }
        let (target, yaw, elevation, distance) = match (self.view, pose) {
            (ViewMode::Chase, Some(car)) => (
                car.position + Vec3::Z * len * 0.34,
                car.yaw + 29.,
                16.,
                len * 2.03,
            ),
            (ViewMode::Orbit, Some(car)) => (
                car.position + Vec3::Z * len * 0.21,
                car.yaw + 139.,
                25.,
                len * 1.96,
            ),
            _ => {
                let diameter = d.size.x.max(d.size.y * aspect);
                (d.center, 90., 74., diameter * 1.18)
            }
        };
        let heading = yaw + orbit.rotation;
        let elevation = (elevation + orbit.tilt).clamp(2., 89.);
        let distance = (distance * orbit.zoom).clamp(0.07, 6500.);
        if resp.dragged_by(PointerButton::Secondary) || resp.dragged_by(PointerButton::Middle) {
            let delta = resp.drag_delta() * distance * 1.1 / rect.width().max(1.);
            let (s, c) = heading.to_radians().sin_cos();
            orbit.offset += Vec3::new(-s, c, 0.) * delta.x + Vec3::new(c, s, 0.) * delta.y;
        }
        let focus = target + orbit.offset;
        let view = Viewpoint::orbit(focus, heading, elevation, distance);
        let size = rect.size() * resp.ctx.pixels_per_point();
        let ratio = (1920. / size.x.max(size.y)).min(1.);
        let [w, h] = (size * ratio).round().into();
        let id = d.scene(
            pose,
            self.profile,
            view,
            [w.max(2.) as u32, h.max(2.) as u32],
        )?;
        p.image(
            id,
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        if self.view == ViewMode::Overview
            && let Some(car) = pose
        {
            let clip = view.matrix(aspect) * car.position.extend(1.);
            let ndc = clip.truncate() / clip.w;
            if clip.w > 0. && ndc.x.abs() < 1. && ndc.y.abs() < 1. {
                let pos = rect.center() + rect.size() * vec2(ndc.x, -ndc.y) * 0.5;
                p.circle_stroke(pos, 8., Stroke::new(3., BG));
                p.circle_stroke(pos, 8., Stroke::new(1.5, MINT));
            }
        }
        Ok(())
    }

    fn stats(&self, ui: &mut Ui, v: &View) {
        let s = self.feed.sample.unwrap_or(v.sample);
        let (r, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let p = ui.painter_at(r);
        let w = r.width() / 5.;
        let font = if w > 119. { 20. } else { 16. };
        let stats = [
            ("速度 m/s", format!("{:.2}", s.speed), MINT),
            ("高度 m", format!("{:.3}", s.z), CYAN),
            ("里程 m", format!("{:.1}", s.distance), TEXT),
            ("俯仰 °", format!("{:.1}", s.pitch), TEXT),
            (
                "阶段",
                s.phase.label().into(),
                if s.phase == Phase::Failed {
                    RED
                } else {
                    color(s.kind)
                },
            ),
        ];
        for (i, (name, value, tint)) in stats.into_iter().enumerate() {
            let at = r.left_top() + vec2(w * i as f32, 0.);
            if i != 0 {
                line(&p, at + vec2(0., 3.), at + vec2(0., 46.), 1., BORDER);
            }
            p.text(
                at + vec2(10., 2.),
                Align2::LEFT_TOP,
                name,
                FontId::proportional(12.),
                DIM,
            );
            p.text(
                at + vec2(10., 20.),
                Align2::LEFT_TOP,
                value,
                if i == 4 {
                    FontId::proportional(font - 1.)
                } else {
                    FontId::monospace(font)
                },
                tint,
            );
        }
        if let Some(d) = &self.display {
            let bar = Rect::from_min_size(r.left_bottom() - vec2(0., 3.), vec2(r.width(), 3.));
            p.rect_filled(bar, 2, CARD);
            let f = (s.distance / d.route.total()).clamp(0., 1.);
            p.rect_filled(
                Rect::from_min_size(bar.min, vec2(bar.width() * f, 3.)),
                2,
                MINT,
            );
        }
    }
}

fn badge(p: &Painter, pos: Pos2, text: &str, color: Color32) {
    let galley = p.layout_no_wrap(text.into(), FontId::proportional(13.), color);
    let box_rect = Rect::from_min_size(pos, galley.size() + vec2(22., 14.));
    p.rect_filled(box_rect, 6, Color32::from_black_alpha(194));
    p.galley(pos + vec2(11., 7.), galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picking_handles_letterbox_and_last_pixel() {
        let r = Rect::from_min_size(pos2(30., 40.), vec2(752., 480.));
        let at = |x, y| image_pixel(r, pos2(x, y), [188, 120]);
        assert_eq!(at(10., 100.), None);
        assert_eq!(at(30., 40.), Some([0, 0]));
        assert_eq!(at(406., 280.), Some([94, 60]));
        assert_eq!(at(782., 520.), Some([187, 119]));
    }
}

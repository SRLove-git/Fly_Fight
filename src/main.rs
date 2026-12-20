#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod dashboard;
mod editor;
mod map;
mod runtime;
mod serial_ui;
mod theme;

use crate::{
    editor::{Editor, TOOLS},
    map::Map,
    runtime::{Command, Runtime, View},
    serial_ui::SerialUi,
    theme::*,
};
use eframe::egui::*;
use fly_fight::{DETOUR, EMPTY, ROUND_TRIP, sim::Phase};
use rfd::FileDialog;
use std::{sync::Arc, time::Duration};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1360., 850.])
            .with_min_inner_size([1040., 650.]),
        ..Default::default()
    };
    eframe::run_native(
        "Fly Fight  ·  凌空飞渡仿真器",
        options,
        Box::new(|cc| {
            setup(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    )
}

struct App {
    editor: Editor,
    runtime: Runtime,
    map: Map,
    serial: SerialUi,
    link_tab: bool,
    gps: bool,
    speed: f32,
    saved: bool,
    exit: bool,
    confirm: bool,
}

impl App {
    fn new() -> Self {
        let editor = Editor::new();
        let speed = 10.;
        let runtime = Runtime::new(editor.route.clone(), speed);
        let mut map = Map::default();
        map.labels = true;
        Self {
            editor,
            runtime,
            map,
            serial: SerialUi::default(),
            link_tab: false,
            gps: true,
            speed,
            saved: false,
            exit: false,
            confirm: false,
        }
    }

    fn open(&mut self) {
        self.runtime.command(Command::Run(false));
        if let Some(file) = FileDialog::new()
            .add_filter("赛道 JSON", &["json"])
            .pick_file()
        {
            match editor::read_file(&file, 1 << 20) {
                Ok(json) => {
                    self.load(&json);
                }
                Err(e) => self.editor.error = Some(format!("打开失败 · {e}")),
            }
        }
    }

    fn load(&mut self, json: &str) {
        self.runtime.command(Command::Run(false));
        if self.editor.dirty {
            let choice = rfd::MessageDialog::new()
                .set_title("切换赛道")
                .set_description("当前赛道有未保存的修改。切换前保存吗？")
                .set_buttons(rfd::MessageButtons::YesNoCancel)
                .show();
            match choice {
                rfd::MessageDialogResult::No => {}
                rfd::MessageDialogResult::Yes if self.save() => {}
                _ => return,
            }
        }
        if self.editor.load(json) {
            self.map.fit();
        }
    }

    fn save(&mut self) -> bool {
        self.runtime.command(Command::Run(false));
        if let Some(path) = FileDialog::new()
            .add_filter("赛道 JSON", &["json"])
            .set_file_name("track.json")
            .save_file()
        {
            let data = serde_json::to_string_pretty(&self.editor.track).unwrap();
            match std::fs::write(&path, data) {
                Ok(()) => {
                    self.editor.error = None;
                    self.editor.dirty = false;
                    self.saved = true;
                    return true;
                }
                Err(e) => self.editor.error = Some(format!("保存失败 · {e}")),
            }
        }
        false
    }

    fn toggle(&mut self, v: &View) {
        self.editor.tool = None;
        self.runtime.command(Command::Run(!v.running));
    }

    fn header(&mut self, ui: &mut Ui, v: &View) {
        let frame = Frame::new()
            .fill(PANEL)
            .inner_margin(Margin::symmetric(18, 0));
        Panel::top("header")
            .exact_size(63.)
            .resizable(false)
            .frame(frame)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(36., 33.), Sense::hover());
                    let p = ui.painter();
                    let at = |x, y| r.min + vec2(x, y);
                    for (y, w, c) in [(2., 33., MINT), (13., 22., CYAN), (24., 11., MINT)] {
                        let dx = (24. - y) * 0.29;
                        p.add(Shape::convex_polygon(
                            vec![at(dx, y), at(w, y), at(w - 4., y + 7.), at(dx - 2., y + 7.)],
                            c,
                            Stroke::NONE,
                        ));
                    }
                    ui.label(RichText::new("FLY FIGHT").size(21.).strong().italics());
                    ui.label(RichText::new("凌空飞渡").size(15.).color(DIM));
                    ui.add_space(13.);
                    ui.menu_button("切换赛道", |ui| {
                        ui.label(small("载入内置赛道"));
                        for (name, json) in [
                            ("双向飞渡", ROUND_TRIP),
                            ("地面绕行", DETOUR),
                            ("新建空白赛道", EMPTY),
                        ] {
                            if ui.button(name).clicked() {
                                self.load(json);
                                ui.close();
                            }
                        }
                    });
                    if button(ui, "打开", 60., false).clicked() {
                        self.open();
                    }
                    if button(ui, "保存", 60., false).clicked() {
                        self.save();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let text = if v.running {
                            "     暂停仿真"
                        } else if v.sample.phase == Phase::Finished {
                            "     重新仿真"
                        } else if v.sample.time_ms > 0 {
                            "     继续仿真"
                        } else {
                            "     开始仿真"
                        };
                        let play = button(ui, text, 126., true).on_hover_text("空格键");
                        let pos = play.rect.left_center() + vec2(29., 0.);
                        let p = ui.painter();
                        if v.running {
                            for dx in [-3., 3.] {
                                line(p, pos + vec2(dx, -6.), pos + vec2(dx, 6.), 3., BG);
                            }
                        } else {
                            p.add(Shape::convex_polygon(
                                vec![
                                    pos + vec2(-4., -6.),
                                    pos + vec2(6., 0.),
                                    pos + vec2(-4., 6.),
                                ],
                                BG,
                                Stroke::NONE,
                            ));
                        }
                        if play.clicked() {
                            self.toggle(v);
                        }
                        if button(ui, "复位", 68., false).clicked() {
                            self.runtime
                                .command(Command::Reset(self.editor.route.clone()));
                        }
                        if button(ui, "单步", 68., false)
                            .on_hover_text("暂停并前进 10 ms")
                            .clicked()
                        {
                            self.runtime.command(Command::Step);
                        }
                        ui.add_space(8.);
                        let (text, c) = if let Some(port) = &v.port {
                            (format!("●  {port} 已连接"), MINT)
                        } else if v.error.is_some() {
                            ("●  串口错误".into(), RED)
                        } else {
                            ("●  串口未连接".into(), DIM)
                        };
                        if ui
                            .add(Button::new(RichText::new(text).color(c).size(13.)).frame(false))
                            .clicked()
                        {
                            self.link_tab = true;
                            if v.port.is_none() {
                                self.serial.scan();
                            }
                        }
                    });
                });
            });
    }

    fn sidebar(&mut self, ui: &mut Ui, v: &View) {
        Panel::left("library")
            .exact_size(219.)
            .resizable(false)
            .frame(Frame::new().fill(PANEL).inner_margin(14))
            .show(ui, |ui| {
                heading(ui, "赛道元素");
                ui.label(small("选取后点击画布，插入到所选点后"));
                ui.add_enabled_ui(!v.running, |ui| {
                    for row in TOOLS.chunks(2) {
                        ui.horizontal(|ui| {
                            let width = (ui.available_width() - 8.) / 2.;
                            for &k in row {
                                let (r, response) =
                                    ui.allocate_exact_size(vec2(width, 43.), Sense::click());
                                let active = self.editor.tool == Some(k);
                                let p = ui.painter();
                                let fill = if active {
                                    Color32::from_rgb(32, 70, 73)
                                } else if response.hovered() {
                                    BORDER
                                } else {
                                    CARD
                                };
                                p.rect(
                                    r,
                                    6,
                                    fill,
                                    Stroke::new(1., if active { MINT } else { BORDER }),
                                    StrokeKind::Inside,
                                );
                                symbol(p, r.left_center() + vec2(20., 0.), k, 10.);
                                p.text(
                                    r.left_center() + vec2(37., 0.),
                                    Align2::LEFT_CENTER,
                                    k.label(),
                                    FontId::proportional(13.),
                                    TEXT,
                                );
                                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    self.editor.tool = (!active).then_some(k);
                                }
                            }
                        });
                    }
                });
                ui.add_space(4.);
                ui.separator();
                ui.horizontal(|ui| {
                    heading(ui, "节点顺序");
                    ui.label(small(format!("{} 个", self.editor.track.nodes.len())));
                });
                ScrollArea::vertical()
                    .id_salt("nodes")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.;
                        for (i, node) in self.editor.track.nodes.iter().enumerate() {
                            let active = self.editor.selected == i;
                            let (r, response) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 31.),
                                Sense::click(),
                            );
                            let p = ui.painter();
                            if active || response.hovered() {
                                p.rect_filled(
                                    r,
                                    5,
                                    if active {
                                        Color32::from_rgb(31, 66, 69)
                                    } else {
                                        CARD
                                    },
                                );
                            }
                            let q = r.left_center();
                            p.text(
                                q + vec2(8., 0.),
                                Align2::LEFT_CENTER,
                                format!("{:02}", i + 1),
                                FontId::monospace(12.),
                                if active { MINT } else { DIM },
                            );
                            symbol(p, q + vec2(43., 0.), node.kind, 7.);
                            p.text(
                                q + vec2(59., 0.),
                                Align2::LEFT_CENTER,
                                node.kind.label(),
                                FontId::proportional(13.),
                                TEXT,
                            );
                            p.text(
                                r.right_center() - vec2(12., 0.),
                                Align2::RIGHT_CENTER,
                                format!("{:.1} m", self.editor.route.marks[i]),
                                FontId::monospace(11.),
                                DIM,
                            );
                            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                self.editor.selected = i;
                                self.link_tab = false;
                            }
                        }
                    });
            });
    }

    fn node_panel(&mut self, ui: &mut Ui) {
        let i = self.editor.selected;
        let mut node = self.editor.track.nodes[i];
        ui.horizontal(|ui| {
            heading(ui, &format!("节点 {:02}", i + 1));
            if self.editor.internal() {
                ComboBox::from_id_salt("kind")
                    .selected_text(RichText::new(node.kind.label()).color(color(node.kind)))
                    .width(110.)
                    .show_ui(ui, |ui| {
                        for k in TOOLS {
                            ui.selectable_value(&mut node.kind, k, k.label());
                        }
                    });
            } else {
                ui.colored_label(color(node.kind), node.kind.label());
            }
        });
        Grid::new("position")
            .spacing([9., 7.])
            .num_columns(2)
            .show(ui, |ui| {
                for (label, val, range) in [
                    ("X  东向", &mut node.x, -1000.0..=1000.),
                    ("Y  北向", &mut node.y, -1000.0..=1000.),
                    ("作用长度", &mut node.length, 0.5..=100.),
                ] {
                    ui.label(small(label));
                    ui.add_sized(
                        [125., 27.],
                        DragValue::new(val)
                            .speed(0.1)
                            .fixed_decimals(2)
                            .suffix(" m")
                            .range(range),
                    );
                    ui.end_row();
                }
            });
        if node != self.editor.track.nodes[i] {
            self.editor.change(node, true);
        }
        if let Some(next) = self.editor.route.marks.get(i + 1) {
            let d = next - self.editor.route.marks[i];
            if d + 0.001 < node.length {
                ui.colored_label(ORANGE, format!("受下个节点限制，实际 {d:.2} m"));
            }
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.editor.internal() && i > 1, Button::new("上移"))
                .clicked()
            {
                self.editor.reorder(-1);
            }
            if ui
                .add_enabled(
                    self.editor.internal() && i + 2 < self.editor.track.nodes.len(),
                    Button::new("下移"),
                )
                .clicked()
            {
                self.editor.reorder(1);
            }
            if ui
                .add_enabled(
                    self.editor.internal(),
                    Button::new(RichText::new("删除").color(RED)),
                )
                .clicked()
            {
                self.editor.remove();
            }
        });
    }

    fn inspector(&mut self, ui: &mut Ui, v: &View) {
        Panel::right("inspector")
            .exact_size(277.)
            .resizable(false)
            .frame(Frame::new().fill(PANEL).inner_margin(16))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (mode, title) in [(false, "属性与状态"), (true, "串口调试")] {
                        let active = self.link_tab == mode;
                        let text = RichText::new(title).color(if active { MINT } else { DIM });
                        if ui
                            .add_sized(
                                [112., 34.],
                                Button::new(text).fill(if active {
                                    Color32::from_rgb(30, 67, 70)
                                } else {
                                    CARD
                                }),
                            )
                            .clicked()
                        {
                            self.link_tab = mode;
                            if mode && v.port.is_none() {
                                self.serial.scan();
                            }
                        }
                    }
                });
                ui.add_space(4.);
                ScrollArea::vertical()
                    .id_salt(("settings", self.link_tab))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.link_tab {
                            self.serial.show(ui, &self.runtime, v);
                        } else {
                            ui.add_enabled_ui(!v.running, |ui| self.node_panel(ui));
                            ui.separator();
                            heading(ui, "仿真参数");
                            ui.horizontal(|ui| {
                                ui.label(small("目标速度"));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.add(
                                        DragValue::new(&mut self.speed)
                                            .speed(0.1)
                                            .range(0.0..=30.0)
                                            .fixed_decimals(1)
                                            .suffix(" m/s"),
                                    );
                                });
                            });
                            ui.spacing_mut().slider_width = ui.available_width() - 5.;
                            ui.add(
                                Slider::new(&mut self.speed, 0.0..=30.0)
                                    .step_by(0.1)
                                    .show_value(false),
                            );
                            ui.checkbox(&mut self.gps, "GPS 定位有效");
                            ui.separator();
                            dashboard::properties(ui, v);
                        }
                    });
            });
    }

    fn center(&mut self, ui: &mut Ui, v: &View) {
        let h = (ui.available_height() * 0.25).clamp(139., 185.);
        Panel::bottom("data")
            .resizable(false)
            .exact_size(h)
            .frame(Frame::new().fill(PANEL).inner_margin(5))
            .show(ui, |ui| {
                dashboard::telemetry(ui, v, self.editor.route.total())
            });
        Panel::top("map_tools")
            .resizable(false)
            .exact_size(54.)
            .frame(
                Frame::new()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(12, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let w = (ui.available_width() - 368.).clamp(90., 240.);
                    if ui
                        .add_enabled(
                            !v.running,
                            TextEdit::singleline(&mut self.editor.track.name)
                                .char_limit(48)
                                .hint_text("赛道名")
                                .desired_width(w)
                                .frame(Frame::NONE)
                                .font(TextStyle::Heading),
                        )
                        .changed()
                    {
                        self.editor.dirty = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("适配").clicked() {
                            self.map.fit();
                        }
                        if ui.button("＋").clicked() {
                            self.map.zoom(1.22);
                        }
                        if ui.button("−").clicked() {
                            self.map.zoom(1. / 1.22);
                        }
                        ui.checkbox(&mut self.map.labels, "标签");
                        ui.checkbox(&mut self.map.snap, "吸附")
                            .on_hover_text("坐标取整到米");
                        if ui.add_enabled(!v.running, Button::new("重做")).clicked() {
                            self.editor.history(true);
                        }
                        if ui.add_enabled(!v.running, Button::new("撤销")).clicked() {
                            self.editor.history(false);
                        }
                    });
                });
            });
        CentralPanel::default()
            .frame(Frame::new().fill(BG))
            .show(ui, |ui| {
                self.map.show(ui, &mut self.editor, v.sample, v.running);
            });
    }

    fn status(&mut self, ui: &mut Ui, v: &View) {
        Panel::bottom("status")
            .exact_size(33.)
            .resizable(false)
            .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(16, 0)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if let Some(e) = &self.editor.error {
                        if ui
                            .add(
                                Button::new(RichText::new(format!("{e}   ×")).color(RED).size(12.))
                                    .frame(false),
                            )
                            .clicked()
                        {
                            self.editor.error = None;
                        }
                    } else {
                        let state = if self.editor.dirty {
                            "有未保存修改"
                        } else if self.saved {
                            "已保存"
                        } else {
                            "赛道已载入"
                        };
                        ui.label(small(format!(
                            "{state}     /     {:.2} m     /     {} 个节点",
                            self.editor.route.total(),
                            self.editor.track.nodes.len()
                        )));
                        if let Some(pos) = self.map.cursor {
                            ui.label(small(format!(
                                "      X  {:.2}     Y  {:.2} m",
                                pos.x, pos.y
                            )));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(small(format!(
                            "TX  {}       /       10 ms       /       v{}",
                            v.sent,
                            env!("CARGO_PKG_VERSION")
                        )));
                        ui.colored_label(
                            if self.gps { MINT } else { ORANGE },
                            RichText::new(if self.gps { "GPS 有效" } else { "GPS 丢失" }).size(12.),
                        );
                    });
                });
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let view = self.runtime.view();
        let prev = self.editor.route.clone();
        let controls = (self.speed, self.gps);
        if !self.exit && self.editor.dirty && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.runtime.command(Command::Run(false));
            self.confirm = true;
        }
        if !self.confirm && !ctx.egui_wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(Key::Space)) {
                self.toggle(&view);
            }
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.editor.tool = None;
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::S)) {
                self.save();
            }
            if !view.running {
                if ctx.input(|i| i.key_pressed(Key::Delete)) {
                    self.editor.remove();
                }
                if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Z)) {
                    self.editor.history(false);
                }
                if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Y)) {
                    self.editor.history(true);
                }
            }
        }
        self.header(ui, &view);
        self.status(ui, &view);
        self.sidebar(ui, &view);
        self.inspector(ui, &view);
        self.center(ui, &view);
        if self.confirm {
            Modal::new(Id::unique("unsaved")).show(&ctx, |ui| {
                heading(ui, "退出前保存赛道修改？");
                ui.horizontal(|ui| {
                    if button(ui, "保存并退出", 108., true).clicked() {
                        self.exit = self.save();
                        self.confirm = false;
                    }
                    if ui.button("放弃修改").clicked() {
                        self.exit = true;
                    }
                    if ui.button("取消").clicked() {
                        self.confirm = false;
                    }
                });
            });
            if self.exit {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        if !Arc::ptr_eq(&prev, &self.editor.route) {
            self.runtime
                .command(Command::Reset(self.editor.route.clone()));
            self.saved = false;
        }
        if (self.speed, self.gps) != controls {
            self.runtime
                .command(Command::Controls(self.speed, self.gps));
        }
        ctx.request_repaint_after(Duration::from_millis(if view.running { 12 } else { 90 }));
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use eframe::App as _;
    use fly_fight::sim::Kind;

    #[test]
    fn click_insert_drag_and_undo_in_canvas() {
        let mut app = App::new();
        let ctx = Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let mut draw = |app: &mut App, events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1360., 850.))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
            output.textures_delta.clear();
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for _ in 0..3 {
            draw(&mut app, vec![]);
        }
        let pos = pos2(600., 350.);
        app.editor.tool = Some(Kind::Grass);
        draw(&mut app, vec![Event::PointerMoved(pos), button(pos, true)]);
        draw(&mut app, vec![button(pos, false)]);
        assert_eq!(app.editor.selected, 5);
        let old = app.editor.track.nodes[5];
        assert_eq!(old.kind, Kind::Grass);
        let to = pos + vec2(32., -12.);
        draw(&mut app, vec![button(pos, true)]);
        draw(&mut app, vec![Event::PointerMoved(to)]);
        draw(&mut app, vec![button(to, false)]);
        let new = app.editor.track.nodes[5];
        assert!(new.x > old.x && new.y > old.y);
        app.editor.history(false);
        assert_eq!(app.editor.track.nodes[5], old);
        app.link_tab = true;
        draw(&mut app, vec![]);
    }
}

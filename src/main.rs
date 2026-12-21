#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod dashboard;
mod decision_ui;
mod editor;
mod map;
mod review;
mod scene_ui;
use fly_fight::runtime;
mod serial_ui;
mod theme;

use crate::{
    editor::{Editor, Placement, TOOLS},
    map::Map,
    review::{Review, Screen},
    runtime::{Command, Mode, Runtime, View},
    serial_ui::SerialUi,
    theme::*,
};
use eframe::egui::*;
use fly_fight::{
    COMPETITION, DETOUR, EMPTY, ROUND_TRIP,
    sim::{Kind, Phase},
};
use rfd::FileDialog;
use std::{sync::Arc, time::Duration};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: if std::env::args_os().any(|a| a == "--opengl") {
            eframe::Renderer::Glow
        } else {
            eframe::Renderer::Wgpu
        },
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tab {
    Track,
    Board,
    Serial,
}

struct App {
    editor: Editor,
    runtime: Runtime,
    map: Map,
    scene: scene_ui::SceneUi,
    serial: SerialUi,
    tab: Tab,
    review: Review,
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
            scene: scene_ui::SceneUi::default(),
            serial: SerialUi::default(),
            tab: Tab::Track,
            review: Review::default(),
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
            self.review.filter_node = None;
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

    fn serial_tab(&mut self, v: &View) {
        self.tab = Tab::Serial;
        if v.port.is_none() {
            self.serial.scan();
        }
    }

    fn header(&mut self, ui: &mut Ui, v: &View) {
        let field = v.mode == Mode::Field;
        let offline = self.review.player.is_some();
        Panel::top("header")
            .exact_size(63.)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(16, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let full = ui.available_width() > 1230.;
                    let (r, _) = ui.allocate_exact_size(vec2(36., 33.), Sense::hover());
                    let at = |x, y| r.min + vec2(x, y);
                    for (y, w, c) in [(2., 33., MINT), (13., 22., CYAN), (24., 11., MINT)] {
                        let dx = (24. - y) * 0.29;
                        ui.painter().add(Shape::convex_polygon(
                            vec![at(dx, y), at(w, y), at(w - 4., y + 7.), at(dx - 2., y + 7.)],
                            c,
                            Stroke::NONE,
                        ));
                    }
                    ui.label(RichText::new("FLY FIGHT").size(21.).strong().italics());
                    if full {
                        ui.label(RichText::new("凌空飞渡").size(15.).color(DIM));
                    }
                    ui.add_space(8.);
                    for (mode, title) in [(Mode::Bench, "仿真联调"), (Mode::Field, "实机监看")]
                    {
                        let active = v.mode == mode;
                        let color = if mode == Mode::Field { CYAN } else { MINT };
                        let label = RichText::new(title)
                            .color(if active { color } else { DIM })
                            .strong();
                        if ui
                            .add_sized(
                                [89., 35.],
                                Button::new(label).corner_radius(6).fill(if active {
                                    color.gamma_multiply(0.17)
                                } else {
                                    CARD
                                }),
                            )
                            .on_hover_text("切换时停止仿真、断开串口，两种模式分别保留历史")
                            .clicked()
                            && !active
                        {
                            self.editor.tool = None;
                            self.review.leave();
                            self.tab = if mode == Mode::Field {
                                Tab::Board
                            } else {
                                Tab::Track
                            };
                            self.map.fit();
                            self.runtime.command(Command::Switch(mode));
                        }
                    }
                    ui.add_space(3.);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.;
                        for (enabled, name) in [(false, "2D"), (true, "3D")] {
                            let active = self.scene.enabled == enabled;
                            if ui
                                .add_sized(
                                    [44., 32.],
                                    Button::new(
                                        RichText::new(name)
                                            .color(if active { CYAN } else { DIM })
                                            .strong(),
                                    )
                                    .fill(if active {
                                        Color32::from_rgb(31, 60, 83)
                                    } else {
                                        CARD
                                    }),
                                )
                                .clicked()
                                && !active
                            {
                                self.scene.enabled = enabled;
                                self.editor.tool = None;
                                self.tab = if field && !enabled {
                                    Tab::Board
                                } else {
                                    Tab::Track
                                };
                            }
                        }
                    });
                    ui.add_space(3.);
                    if !offline && (!field || v.port.is_none()) {
                        ui.menu_button(if field { "参考赛道" } else { "赛道" }, |ui| {
                            if ui.button("打开 JSON").clicked() {
                                self.open();
                                ui.close();
                            }
                            if !field && ui.button("保存赛道").clicked() {
                                self.save();
                                ui.close();
                            }
                            ui.separator();
                            ui.label(small("内置赛道"));
                            for (name, json) in [
                                ("比赛训练场", COMPETITION),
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
                    }
                    if !field && full && button(ui, "保存", 61., false).clicked() {
                        self.save();
                    }
                    if button(ui, "决策记录", 87., false).clicked() {
                        self.review.table = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !field {
                            self.play_buttons(ui, v);
                        } else if offline {
                            if button(ui, "退出回放", 95., false).clicked() {
                                self.review.leave();
                                self.map.fit();
                            }
                            if let Some(p) = &self.review.player {
                                ui.label(RichText::new(&p.title).color(ORANGE).size(14.));
                            }
                        } else if v.port.is_none() {
                            if button(ui, "连接设置", 98., true).clicked() {
                                self.serial_tab(v);
                            }
                            if button(ui, "示例回放", 94., false).clicked() {
                                self.review.demo();
                                self.map.fit();
                                self.tab = Tab::Board;
                            }
                            if button(ui, "打开记录", 94., false)
                                .on_hover_text("读取已保存回放、二进制或 ASCII 文件")
                                .clicked()
                            {
                                match self.review.open(&self.editor.track, &self.serial.rx) {
                                    Ok(true) => {
                                        self.map.fit();
                                        self.tab = Tab::Board;
                                    }
                                    Err(e) => {
                                        self.review.notice = Some(e);
                                    }
                                    _ => {}
                                }
                            }
                        } else {
                            if button(ui, "断开连接", 98., false).clicked() {
                                self.runtime.command(Command::Disconnect);
                            }
                            if button(ui, "保存回放", 98., false).clicked() {
                                self.review.export(v, &self.editor.track, false);
                            }
                        }
                        if !offline && (!field || v.port.is_some()) {
                            let (text, c) = if let Some(port) = &v.port {
                                (format!("●  {port} 已连接"), MINT)
                            } else if v.error.is_some() {
                                ("●  串口错误".into(), RED)
                            } else {
                                ("●  串口未连接".into(), DIM)
                            };
                            if ui
                                .add(
                                    Button::new(RichText::new(text).color(c).size(13.))
                                        .frame(false),
                                )
                                .clicked()
                            {
                                self.serial_tab(v);
                            }
                        }
                    });
                });
            });
    }
    fn play_buttons(&mut self, ui: &mut Ui, v: &View) {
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
                                    ui.allocate_exact_size(vec2(width, 34.), Sense::click());
                                let active = self.editor.tool == Some(Placement::Single(k));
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
                                    self.editor.tool = (!active).then_some(Placement::Single(k));
                                }
                            }
                        });
                    }
                    let mut race = self.editor.route.is_race();
                    if ui
                        .checkbox(&mut race, "比赛场地")
                        .on_hover_text("启用单锥绕桩、双台阶及绕行路线。关闭恢复旧版联调布局。")
                        .changed()
                    {
                        self.editor.set_race(race);
                    }
                    if race {
                        for row in [
                            [Placement::Slalom, Placement::Turn],
                            [Placement::Flight, Placement::Bypass],
                        ] {
                            ui.horizontal(|ui| {
                                let w = (ui.available_width() - 8.) / 2.;
                                for tool in row {
                                    let active = self.editor.tool == Some(tool);
                                    if ui
                                        .add_sized(
                                            [w, 28.],
                                            Button::new(
                                                RichText::new(tool.label()).size(13.).color(MINT),
                                            )
                                            .selected(active),
                                        )
                                        .on_hover_text("按前一节点到鼠标的方向成组放置，可整体撤销")
                                        .clicked()
                                    {
                                        self.editor.tool = (!active).then_some(tool);
                                    }
                                }
                            });
                        }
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
                                self.editor.route.label(i),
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
                                if self.tab == Tab::Board {
                                    self.review.filter_node = Some(i);
                                } else {
                                    self.tab = Tab::Track;
                                }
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
        let race = self.editor.route.is_race();
        if race && matches!(node.kind, Kind::Glide | Kind::Detour) {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut node.kind, Kind::Glide, "双阶飞渡");
                ui.selectable_value(&mut node.kind, Kind::Detour, "地面绕行");
            });
        }
        let cone = race && node.kind == Kind::Cone;
        Grid::new("position")
            .spacing([9., 7.])
            .num_columns(2)
            .show(ui, |ui| {
                for (label, val, range) in [
                    ("X  东向", &mut node.x, -1000.0..=1000.),
                    ("Y  北向", &mut node.y, -1000.0..=1000.),
                    (
                        if cone { "锥桶偏距" } else { "作用长度" },
                        &mut node.length,
                        0.5..=if cone { 3. } else { 100. },
                    ),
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
            let d = self
                .editor
                .route
                .crossing(i)
                .map_or(next - self.editor.route.marks[i], |zone| zone.length);
            if !cone && d + 0.001 < node.length {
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

    fn inspector(&mut self, ui: &mut Ui, v: &View, s: &Screen) {
        let field = v.mode == Mode::Field;
        Panel::right("inspector")
            .exact_size(294.)
            .resizable(false)
            .frame(Frame::new().fill(PANEL).inner_margin(13))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (mode, title) in [
                        (
                            Tab::Track,
                            if self.scene.enabled {
                                "场景设置"
                            } else {
                                "赛道属性"
                            },
                        ),
                        (Tab::Board, "板端决策"),
                        (Tab::Serial, "串口调试"),
                    ] {
                        if field && !self.scene.enabled && mode == Tab::Track {
                            continue;
                        }
                        let active = self.tab == mode;
                        let text = RichText::new(title).color(if active { MINT } else { DIM });
                        if ui
                            .add_sized(
                                [
                                    if field && !self.scene.enabled {
                                        126.
                                    } else {
                                        82.
                                    },
                                    34.,
                                ],
                                Button::new(text).fill(if active {
                                    Color32::from_rgb(30, 67, 70)
                                } else {
                                    CARD
                                }),
                            )
                            .clicked()
                        {
                            self.tab = mode;
                            if mode == Tab::Serial {
                                self.serial_tab(v);
                            }
                        }
                    }
                });
                ui.add_space(4.);
                ScrollArea::vertical()
                    .id_salt(("settings", self.tab, self.scene.enabled))
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        Tab::Serial => self.serial.show(ui, &self.runtime, v, s.offline),
                        Tab::Board => {
                            if s.pinned
                                && button(ui, "回到最新回传", ui.available_width(), false).clicked()
                            {
                                self.review.cursor = None;
                            }
                            decision_ui::details(ui, v, s);
                            if !field {
                                ui.separator();
                                self.review.events(ui, s, self.editor.selected);
                            }
                        }
                        Tab::Track if self.scene.enabled => {
                            self.scene
                                .controls(ui, field, &mut self.speed, &mut self.gps);
                        }
                        Tab::Track => {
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

    fn field_sidebar(&mut self, ui: &mut Ui, v: &View, s: &Screen) {
        Panel::left("field_sidebar")
            .exact_size(224.)
            .resizable(false)
            .frame(Frame::new().fill(PANEL).inner_margin(13))
            .show(ui, |ui| {
                let (state, tint) = decision_ui::health(v, s);
                ui.horizontal(|ui| {
                    heading(
                        ui,
                        if s.offline {
                            "回放数据"
                        } else {
                            "实机数据"
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(small(state).color(tint));
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{}", s.count))
                            .size(25.)
                            .color(CYAN)
                            .monospace(),
                    );
                    ui.label(small("帧"));
                    if !s.offline {
                        ui.label(small(format!(
                            "坏帧 {}  丢帧 {}",
                            v.rx.rejected, v.rx.count.lost
                        )));
                    }
                });
                ui.separator();
                let selected = self.review.selected_map(&mut self.editor).selected;
                self.review.events(ui, s, selected);
            });
    }

    fn field_center(&mut self, ui: &mut Ui, s: &Screen) {
        let h = (ui.available_height() * 0.255).clamp(148., 190.);
        Panel::bottom("field_data")
            .resizable(false)
            .exact_size(h)
            .frame(Frame::new().fill(PANEL).inner_margin(8))
            .show(ui, |ui| dashboard::field(ui, &mut self.review, s));
        Panel::top("field_tools")
            .resizable(false)
            .exact_size(53.)
            .frame(
                Frame::new()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(12, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let name = &self.review.selected_map(&mut self.editor).track.name;
                    ui.add_sized(
                        [(ui.available_width() - 318.).max(120.), 25.],
                        Label::new(
                            RichText::new(if self.map.trace_only {
                                "板端轨迹"
                            } else {
                                name
                            })
                            .size(16.),
                        )
                        .truncate(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("适配").clicked() {
                            self.map.fit();
                            self.map.follow = false;
                        }
                        if ui.button("＋").clicked() {
                            self.map.zoom(1.22);
                        }
                        if ui.button("−").clicked() {
                            self.map.zoom(1. / 1.22);
                        }
                        ui.checkbox(&mut self.map.follow, "跟车");
                        if ui.checkbox(&mut self.map.trace_only, "仅轨迹").changed() {
                            self.map.fit();
                        }
                        ui.add_enabled(
                            !self.map.trace_only,
                            Checkbox::new(&mut self.map.labels, "标签"),
                        );
                    });
                });
            });
        CentralPanel::default()
            .frame(Frame::new().fill(BG))
            .show(ui, |ui| {
                let editor = self.review.selected_map(&mut self.editor);
                if let Some(i) = self.map.show(ui, editor, None, true, s) {
                    self.review.filter_node = Some(i);
                }
            });
    }
    fn center(&mut self, ui: &mut Ui, v: &View, s: &Screen) {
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
                if let Some(i) = self
                    .map
                    .show(ui, &mut self.editor, Some(v.sample), v.running, s)
                    && self.tab == Tab::Board
                {
                    self.review.filter_node = Some(i);
                }
            });
    }

    fn status(&mut self, ui: &mut Ui, v: &View, s: &Screen) {
        Panel::bottom("status")
            .exact_size(34.)
            .resizable(false)
            .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(14, 0)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if let Some(e) = self.review.notice.as_ref().or(self.editor.error.as_ref()) {
                        let label = format!("{}   ×", e.chars().take(48).collect::<String>());
                        if ui
                            .add(
                                Button::new(RichText::new(label).color(ORANGE).size(12.))
                                    .frame(false),
                            )
                            .on_hover_text(e)
                            .clicked()
                        {
                            self.editor.error = None;
                            self.review.notice = None;
                        }
                    } else if v.mode == Mode::Bench {
                        let state = if self.editor.dirty {
                            "有未保存修改"
                        } else if self.saved {
                            "已保存"
                        } else {
                            "赛道已载入"
                        };
                        ui.label(small(format!(
                            "{state}   /   {:.2} m   /   {} 个节点",
                            self.editor.route.total(),
                            self.editor.track.nodes.len()
                        )));
                        if !self.scene.enabled
                            && let Some(pos) = self.map.cursor
                        {
                            ui.label(small(format!("    X  {:.2}     Y  {:.2} m", pos.x, pos.y)));
                        }
                    } else if s.offline {
                        ui.label(small("回放数据   /   串口已禁用   /   速度与高度独立缩放"));
                    } else {
                        ui.label(small("实机只接收   /   轨迹为板端上报的局部坐标"));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if s.offline {
                            ui.label(small(format!("第 {} / {} 帧", s.id + 1, s.count)));
                        } else {
                            ui.label(small(format!(
                                "TX {}    RX {}    /    v{}",
                                v.sent,
                                v.rx.count.accepted,
                                env!("CARGO_PKG_VERSION")
                            )));
                            let (state, c) = decision_ui::health(v, s);
                            if ui
                                .add(Button::new(small(state).color(c)).frame(false))
                                .clicked()
                            {
                                self.serial_tab(v);
                            }
                            if let Some(row) = s.current
                                && v.mode == Mode::Bench
                            {
                                let title = format!(
                                    "板端   {}   ·   {}",
                                    decision_ui::reported(&row),
                                    row.report.decision_label()
                                );
                                if ui
                                    .add(
                                        Button::new(small(title).color(if s.stale {
                                            DIM
                                        } else {
                                            decision_ui::tint(&row)
                                        }))
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    self.tab = Tab::Board;
                                }
                            }
                        }
                    });
                });
            });
    }
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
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
                if view.mode == Mode::Bench {
                    self.toggle(&view);
                } else {
                    self.review.toggle_playback();
                }
            }
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.editor.tool = None;
            }
            if view.mode == Mode::Bench
                && ctx.input(|i| i.modifiers.command && i.key_pressed(Key::S))
            {
                self.save();
            }
            if !self.scene.enabled && !view.running && view.mode == Mode::Bench {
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

        let s = self.review.screen(&view);
        self.status(ui, &view, &s);
        if self.scene.enabled {
            let route = self.review.selected_map(&mut self.editor).route.clone();
            self.scene.prepare(frame, &route, &view, &s);
            if view.mode == Mode::Field {
                self.field_sidebar(ui, &view, &s);
            } else if self.scene.sidebar(
                ui,
                &mut self.editor,
                &view,
                &self.runtime,
                self.speed,
                self.gps,
            ) {
                self.review.cursor = None;
            }
            self.inspector(ui, &view, &s);
            self.scene.center(ui, &view, &s, &mut self.review);
        } else if view.mode == Mode::Field {
            self.field_sidebar(ui, &view, &s);
            self.inspector(ui, &view, &s);
            self.field_center(ui, &s);
        } else {
            self.sidebar(ui, &view);
            self.inspector(ui, &view, &s);
            self.center(ui, &view, &s);
        }
        let old_node = self.review.filter_node;
        let (picked, clear) = self.review.decision_window(&ctx, &view, &self.editor.track);
        if let Some(i) = self.review.filter_node
            && old_node != Some(i)
        {
            let editor = self.review.selected_map(&mut self.editor);
            if i < editor.track.nodes.len() {
                editor.selected = i;
            }
        }
        if picked {
            self.tab = Tab::Board;
        }
        if clear {
            self.review.leave();
            self.runtime.command(Command::Clear);
        }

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
        ctx.request_repaint_after(Duration::from_millis(
            if view.running || self.review.player.as_ref().is_some_and(|p| p.playing) {
                12
            } else if view.port.is_some() {
                30
            } else {
                90
            },
        ));
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use eframe::App as _;
    use fly_fight::sim::Kind;

    #[test]
    fn navigate_field_playback_and_return_to_bench() {
        let mut app = App::new();
        let ctx = Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let draw = |app: &mut App, frame: &mut eframe::Frame, events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1360., 850.))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.ui(ui, frame));
            output.textures_delta.clear();
            output.shapes
        };
        let click = |app: &mut App, frame: &mut eframe::Frame, label: &str| {
            draw(app, frame, vec![]);
            let shapes = draw(app, frame, vec![]);
            let pos = shapes
                .iter()
                .rev()
                .find_map(|s| match &s.shape {
                    Shape::Text(text) if text.galley.text() == label => {
                        Some(text.pos + text.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("UI label {label} missing"));
            let press = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            draw(app, frame, vec![Event::PointerMoved(pos), press(true)]);
            draw(app, frame, vec![press(false)]);
        };
        let wait = |app: &App, mode: Mode| {
            let start = std::time::Instant::now();
            while app.runtime.view().mode != mode {
                assert!(start.elapsed() < Duration::from_secs(3));
                std::thread::yield_now();
            }
        };
        let initial = app.editor.route.clone();
        click(&mut app, &mut frame, "3D");
        assert!(app.scene.enabled);
        click(&mut app, &mut frame, "车载");
        assert!(app.scene.view == scene_ui::ViewMode::Sensor);
        click(&mut app, &mut frame, "2D");
        assert!(!app.scene.enabled);
        assert!(Arc::ptr_eq(&app.editor.route, &initial));
        click(&mut app, &mut frame, "实机监看");
        wait(&app, Mode::Field);
        assert_eq!(app.tab, Tab::Board);
        click(&mut app, &mut frame, "示例回放");
        assert!(app.review.player.is_some());
        click(&mut app, &mut frame, "暂停");
        assert!(!app.review.player.as_ref().unwrap().playing);
        click(&mut app, &mut frame, "3D");
        assert!(app.scene.enabled);
        assert_eq!(app.tab, Tab::Track);
        click(&mut app, &mut frame, "2D");
        assert_eq!(app.tab, Tab::Board);
        assert!(!app.review.player.as_ref().unwrap().playing);
        click(&mut app, &mut frame, "决策记录");
        assert!(app.review.table);
        click(&mut app, &mut frame, "全部节点");
        click(&mut app, &mut frame, "05  滑翔区");
        assert_eq!(app.review.filter_node, Some(4));
        click(&mut app, &mut frame, "全部决策");
        click(&mut app, &mut frame, "05  起飞");
        assert_eq!(app.review.filter_decision, Some(5));
        click(&mut app, &mut frame, "5 · 起飞");
        assert!(!app.review.table);
        let s = app.review.screen(&app.runtime.view());
        assert_eq!(s.current.unwrap().report.decision, 5);
        assert!(s.offline);
        click(&mut app, &mut frame, "退出回放");
        assert!(app.review.player.is_none());
        click(&mut app, &mut frame, "仿真联调");
        wait(&app, Mode::Bench);
        assert_eq!(app.tab, Tab::Track);
        let v = app.runtime.view();
        assert!(v.port.is_none() && !v.running);
        assert_eq!(v.sent, 0);
        assert!(v.rx.log.lock().unwrap().rows().is_empty());
    }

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
        app.editor.tool = Some(Placement::Single(Kind::Grass));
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
        app.tab = Tab::Serial;
        draw(&mut app, vec![]);
    }
}

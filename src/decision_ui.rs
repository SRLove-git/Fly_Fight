use crate::{
    review::{Review, Screen},
    theme::*,
};
use eframe::egui::*;
use fly_fight::{
    monitor::{Log, Record},
    runtime::{Mode, View},
    sim::Track,
};
use std::{collections::BTreeMap, sync::Mutex};

pub fn value(n: Option<f32>, precision: usize) -> String {
    n.map(|n| format!("{n:.precision$}"))
        .unwrap_or_else(|| "—".into())
}

fn source(row: &Record) -> String {
    if let Some(s) = row.stimulus {
        format!("{:02} {}", s.sample.index + 1, s.sample.kind.label())
    } else if row.report.reference.is_some() {
        "未匹配".into()
    } else {
        "—".into()
    }
}

pub fn reported(row: &Record) -> String {
    let prefix = row
        .report
        .index
        .map(|i| format!("{:02}", i + 1))
        .unwrap_or_else(|| "--".into());
    format!("{} {}", prefix, row.report.kind.label())
}

pub fn tint(row: &Record) -> Color32 {
    if row.report.failsafe == Some(true) {
        return RED;
    }
    match row.report.decision {
        3 | 4 | 8 => ORANGE,
        5..=7 => CYAN,
        9 | 10 => RED,
        0 => DIM,
        _ => MINT,
    }
}

pub fn health(v: &View, s: &Screen) -> (&'static str, Color32) {
    if s.offline {
        return ("离线回放", ORANGE);
    }
    if s.pinned {
        return ("历史快照", ORANGE);
    }
    if v.port.is_none() {
        if v.error.is_some() {
            return ("连接异常", RED);
        }
        return if s.current.is_some() {
            ("已断开 · 历史", DIM)
        } else {
            ("未连接", DIM)
        };
    }
    if v.rx.stale() {
        return ("回传超时", RED);
    }
    if v.rx.waiting() {
        return ("未收到有效帧", ORANGE);
    }
    if s.current.is_none() {
        return ("等待回传", DIM);
    }
    ("正在接收", MINT)
}

fn meter(
    ui: &mut Ui,
    name: &str,
    num: Option<f32>,
    max: f32,
    signed: bool,
    unit: &str,
    c: Color32,
) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
    let p = ui.painter();
    p.text(
        r.left_center(),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(13.),
        DIM,
    );
    let mid = Rect::from_min_max(
        r.left_center() + vec2(42., -3.),
        r.right_center() - vec2(69., -3.),
    );
    p.rect_filled(mid, 3, BG);
    let zero = if signed { mid.center().x } else { mid.left() };
    if let Some(n) = num {
        let x = zero + (n / max).clamp(-1., 1.) * (mid.right() - zero);
        let bar = Rect::from_min_max(
            pos2(x.min(zero), mid.top()),
            pos2(x.max(zero), mid.bottom()),
        );
        p.rect_filled(bar, 3, c);
    }
    if signed {
        line(
            p,
            pos2(zero, mid.top() - 2.),
            pos2(zero, mid.bottom() + 2.),
            1.,
            DIM,
        );
    }
    let text = num
        .map(|n| format!("{n:.1}{unit}"))
        .unwrap_or_else(|| "—".into());
    p.text(
        r.right_center(),
        Align2::RIGHT_CENTER,
        text,
        FontId::monospace(13.),
        if num.is_some() { TEXT } else { DIM },
    );
}

pub fn details(ui: &mut Ui, v: &View, screen: &Screen) {
    let (state, col) = health(v, screen);
    ui.horizontal(|ui| {
        heading(ui, "单片机决策");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.colored_label(col, small(state).color(col));
        });
    });
    let Some(row) = screen.current else {
        ui.label(small(
            "等待单片机上传。连接串口后，板端状态与控制量会显示在这里。",
        ));
        if v.mode == Mode::Bench {
            ui.label(small(
                "回传 echo_seq 和 echo_ms，即可核对决策对应的仿真输入。",
            ));
        }
        return;
    };
    let r = row.report;
    let c = if screen.stale { DIM } else { tint(&row) };
    Frame::new()
        .fill(CARD)
        .inner_margin(10)
        .corner_radius(7)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(r.decision_label())
                        .strong()
                        .color(c)
                        .size(22.),
                );
                ui.label(small(format!("D{:02}", r.decision)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.colored_label(TEXT, r.phase.label());
                });
            });
            ui.label(small(format!(
                "板端  {}    ·    {}",
                reported(&row),
                r.reason
                    .map(|n| format!("{} ({n})", r.reason_label()))
                    .unwrap_or_else(|| "未上报原因".into())
            )));
        });
    if r.failsafe == Some(true) {
        ui.colored_label(RED, "板端已触发故障保护");
    }
    if let Some(stimulus) = row.stimulus {
        let m = stimulus.sample;
        ui.label(small(format!(
            "输入  {}  ·  {}",
            source(&row),
            m.phase.label()
        )));
        ui.label(small(format!(
            "仿真 {:.3} s   ·   往返 {} ms",
            m.time_ms as f32 / 1000.,
            stimulus.latency_ms
        )));
        ui.label(small(format!(
            "输入 {:.2} m/s   ·   高度 {:.3} m   ·   {}",
            m.speed,
            m.z,
            if m.gps_valid {
                "GPS 有效"
            } else {
                "GPS 失效"
            }
        )));
        if r.index.is_some_and(|i| i as usize != m.index) || r.kind != m.kind || r.phase != m.phase
        {
            ui.colored_label(
                ORANGE,
                small("输入与板端上报的节点、元素或阶段不同").color(ORANGE),
            );
        }
    } else if r.reference.is_some() {
        ui.colored_label(
            ORANGE,
            small("未匹配到仿真输入，按板端节点显示").color(ORANGE),
        );
    } else if v.mode == Mode::Bench {
        ui.label(small("未回显输入，按板端节点显示"));
    }
    ui.separator();
    heading(ui, "控制输出");
    meter(ui, "油门", r.throttle, 100., true, "%", MINT);
    meter(ui, "转向", r.steer, 45., true, "°", CYAN);
    meter(ui, "制动", r.brake, 100., false, "%", ORANGE);
    meter(
        ui,
        "襟翼",
        r.flap,
        45.,
        true,
        "°",
        Color32::from_rgb(188, 157, 255),
    );
    ui.separator();
    ui.horizontal(|ui| {
        heading(ui, "板端状态");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (name, c) = match r.gps_valid {
                Some(true) => ("GPS 有效", MINT),
                Some(false) => ("GPS 失效", ORANGE),
                None => ("GPS 未上报", DIM),
            };
            ui.label(small(name).color(c));
        });
    });
    Grid::new("vehicle_status")
        .num_columns(2)
        .spacing([12., 6.])
        .show(ui, |ui| {
            for (k, val) in [
                (
                    "位置 / m",
                    r.position
                        .map(|[x, y]| format!("{x:.2}, {y:.2}"))
                        .unwrap_or_else(|| "无有效位置".into()),
                ),
                ("速度 / m/s", value(r.speed, 2)),
                ("高度 / m", value(r.z, 3)),
                ("航向 / °", value(r.yaw, 2)),
                (
                    "俯仰 · 横滚 / °",
                    format!("{}  ·  {}", value(r.pitch, 1), value(r.roll, 1)),
                ),
                (
                    "电池 / V",
                    value(r.battery_mv.map(|mv| mv as f32 / 1000.), 2),
                ),
                ("板端时间", format!("{} ms", r.time_ms)),
                (
                    "回传序号",
                    format!("#{}  /  第 {} 段", r.seq, row.run.max(1)),
                ),
            ] {
                ui.label(small(k));
                ui.label(RichText::new(val).size(13.));
                ui.end_row();
            }
        });
    if let Some(key) = r.reference {
        ui.label(small(format!(
            "输入引用   #{}   ·   {} ms",
            key.seq, key.time_ms
        )));
    }
}

impl Review {
    pub fn events(&mut self, ui: &mut Ui, screen: &Screen, node: usize) {
        ui.horizontal(|ui| {
            heading(ui, "决策变化");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("明细").clicked() {
                    self.table = true;
                }
            });
        });
        ui.horizontal(|ui| {
            let n = self.filter_node.unwrap_or(node);
            ui.selectable_value(&mut self.filter_node, None, "全部");
            ui.selectable_value(&mut self.filter_node, Some(n), format!("节点 {:02}", n + 1));
        });
        if self.filter_node.is_some() {
            ui.label(small("点地图节点或在明细中切换"));
        }
        if screen.events.is_empty() {
            ui.label(small(if self.filter_node.is_some() {
                "所选节点还没有记录"
            } else {
                "暂无决策变化"
            }));
            return;
        }
        let active = screen.current.and_then(|row| {
            screen
                .events
                .iter()
                .find(|(id, event)| *id <= screen.id && !row.changed_from(event))
                .map(|(id, _)| *id)
        });
        let mut picked = None;
        ScrollArea::vertical()
            .id_salt("events")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 5.;
                for &(id, row) in &screen.events {
                    let (r, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::click());
                    let active = active == Some(id);
                    let p = ui.painter();
                    let c = tint(&row);
                    p.rect_filled(
                        r,
                        6,
                        if active {
                            Color32::from_rgb(30, 65, 73)
                        } else if response.hovered() {
                            BORDER
                        } else {
                            CARD
                        },
                    );
                    let top = r.left_top();
                    line(p, top + vec2(1.5, 7.), top + vec2(1.5, 49.), 2.5, c);
                    p.text(
                        top + vec2(11., 8.),
                        Align2::LEFT_TOP,
                        row.report.decision_label(),
                        FontId::proportional(15.),
                        c,
                    );
                    p.text(
                        r.right_top() + vec2(-10., 9.),
                        Align2::RIGHT_TOP,
                        format!("{:.2} s", row.report.time_ms as f64 / 1000.),
                        FontId::monospace(12.),
                        DIM,
                    );
                    p.text(
                        top + vec2(11., 32.),
                        Align2::LEFT_TOP,
                        format!("{}   /   {}", reported(&row), row.report.phase.label()),
                        FontId::proportional(12.),
                        TEXT,
                    );
                    if response
                        .on_hover_text("时间为板端时钟，点击查看该帧状态和控制量")
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        picked = Some(id);
                    }
                }
            });
        if let Some(id) = picked {
            self.pin(id);
        }
    }

    fn table_filter(&mut self, ui: &mut Ui, log: &Mutex<Log>, track: &Track) {
        let current = self
            .filter_node
            .map_or_else(|| "全部节点".to_owned(), |n| format!("节点 {:02}", n + 1));
        ComboBox::from_id_salt("node_filter")
            .width(118.)
            .selected_text(current)
            .show_ui(ui, |ui| {
                // A vehicle can use nodes that are missing from the reference map.
                let track = self.player.as_ref().map_or(track, |p| &p.editor.track);
                let mut options: BTreeMap<_, _> = track
                    .nodes
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (i, n.kind))
                    .collect();
                {
                    let log = log.lock().unwrap();
                    for &id in log.changes() {
                        let row = log.get(id).unwrap();
                        if let Some(i) = row.node() {
                            let kind = row.stimulus.map_or(row.report.kind, |s| s.sample.kind);
                            if kind != fly_fight::sim::Kind::Waypoint {
                                options.insert(i, kind);
                            } else {
                                options.entry(i).or_insert(kind);
                            }
                        }
                    }
                }
                ui.selectable_value(&mut self.filter_node, None, "全部节点");
                for (i, kind) in options {
                    let name = format!("{:02}  {}", i + 1, kind.label());
                    ui.selectable_value(&mut self.filter_node, Some(i), name);
                }
            });

        let label = |n| format!("{:02}  {}", n, fly_fight::feedback::decision_name(n));
        ComboBox::from_id_salt("decision_filter")
            .width(126.)
            .selected_text(
                self.filter_decision
                    .map_or_else(|| "全部决策".into(), label),
            )
            .show_ui(ui, |ui| {
                let mut seen = [false; 256];
                {
                    let log = log.lock().unwrap();
                    for &id in log.changes() {
                        seen[log.get(id).unwrap().report.decision as usize] = true;
                    }
                }
                ui.selectable_value(&mut self.filter_decision, None, "全部决策");
                for (n, _) in seen.iter().enumerate().filter(|(_, exists)| **exists) {
                    ui.selectable_value(&mut self.filter_decision, Some(n as u8), label(n as u8));
                }
            });
        ui.separator();
        ui.selectable_value(&mut self.all_frames, false, "仅变化");
        ui.selectable_value(&mut self.all_frames, true, "每一帧");
    }

    fn filtered_ids(&self, log: &Log) -> Vec<u64> {
        let include = |id: &u64| {
            log.get(*id).is_some_and(|r| {
                (self.filter_node.is_none() || r.node() == self.filter_node)
                    && self.filter_decision.is_none_or(|n| r.report.decision == n)
            })
        };
        if self.all_frames {
            (log.first_id()..=log.last_id())
                .rev()
                .filter(include)
                .collect()
        } else {
            log.changes()
                .iter()
                .rev()
                .copied()
                .filter(include)
                .collect()
        }
    }

    pub fn decision_window(&mut self, ctx: &Context, v: &View, track: &Track) -> (bool, bool) {
        if !self.table {
            return (false, false);
        }
        let mut opened = true;
        let mut picked = None;
        let mut clear = false;
        let width = (ctx.content_rect().width() - 64.).min(1060.);
        Window::new("决策记录")
            .open(&mut opened)
            .default_width(width)
            .default_pos(ctx.content_rect().center() - vec2(width * 0.5, 258.))
            .min_width(560.)
            .default_height(470.)
            .fade_in(false)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                let shared = self.log(v);
                ui.horizontal_wrapped(|ui| {
                    self.table_filter(ui, &shared, track);
                    ui.separator();
                    if ui
                        .button("导出 CSV")
                        .on_hover_text("导出所有保留帧")
                        .clicked()
                    {
                        self.export(v, track, true);
                    }
                    if ui
                        .button("保存回放")
                        .on_hover_text("保存参考图与所有保留帧")
                        .clicked()
                    {
                        self.export(v, track, false);
                    }
                    if self.player.is_none() && v.port.is_none() && ui.button("清空记录").clicked()
                    {
                        clear = rfd::MessageDialog::new()
                            .set_title("清空记录")
                            .set_description("删除当前模式的所有缓存记录？已导出的文件会保留。")
                            .set_buttons(rfd::MessageButtons::YesNo)
                            .show()
                            == rfd::MessageDialogResult::Yes;
                    }
                });
                let (ids, evicted, with_input) = {
                    let log = shared.lock().unwrap();
                    let has_ref = v.mode == Mode::Bench
                        || log
                            .changes()
                            .iter()
                            .any(|&i| log.get(i).is_some_and(|r| r.report.reference.is_some()));
                    (self.filtered_ids(&log), log.first_id(), has_ref)
                };
                let note = if with_input {
                    "优先按输入节点筛选，未匹配时取板端节点"
                } else {
                    "按板端节点筛选，时间来自单片机"
                };
                ui.label(small(format!(
                    "{} 条   ·   倒序显示，单击锁定快照   ·   {note}",
                    ids.len()
                )));
                if self.player.is_none() {
                    ui.label(small(
                        "记录暂存在内存中，请在退出前保存。导出包含全部保留帧。",
                    ));
                }
                if evicted > 0 {
                    ui.colored_label(
                        ORANGE,
                        format!("缓存已滚出 {evicted} 帧，本次导出仅含保留帧"),
                    );
                }
                picked = self.table_body(ui, &shared, &ids, with_input);
            });
        if let Some(id) = picked {
            self.pin(id);
        }
        self.table = opened && picked.is_none() && !clear;
        (picked.is_some(), clear)
    }

    fn table_body(
        &self,
        ui: &mut Ui,
        shared: &Mutex<Log>,
        ids: &[u64],
        with_input: bool,
    ) -> Option<u64> {
        let mut picked = None;
        let mut columns = COLUMNS;
        if !with_input {
            for i in [2, 12, 13, 14] {
                columns[i].1 = 0.;
            }
        }
        let min_width = columns.iter().map(|(_, w)| *w).sum::<f32>();
        let total = ui.available_width().max(min_width);
        for (_, width) in &mut columns {
            *width *= total / min_width;
        }
        ScrollArea::horizontal()
            .id_salt("decision-h")
            .show(ui, |ui| {
                ui.set_min_width(total);
                let (head, _) = ui.allocate_exact_size(vec2(total, 26.), Sense::hover());
                let mut x = head.left() + 6.;
                for (name, w) in columns {
                    if w == 0. {
                        continue;
                    }
                    ui.painter().text(
                        pos2(x, head.center().y),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(13.),
                        DIM,
                    );
                    x += w;
                }
                ui.spacing_mut().item_spacing.y = 1.;
                ScrollArea::vertical()
                    .id_salt((
                        "decision-v",
                        self.filter_node,
                        self.filter_decision,
                        self.all_frames,
                    ))
                    .auto_shrink([false, false])
                    .show_rows(ui, 30., ids.len(), |ui, range| {
                        let rows: Vec<_> = {
                            let log = shared.lock().unwrap();
                            ids[range]
                                .iter()
                                .filter_map(|&id| log.get(id).map(|row| (id, *row)))
                                .collect()
                        };
                        for (id, row) in rows {
                            if draw_row(ui, total, &columns, &row, self.cursor == Some(id)) {
                                picked = Some(id);
                            }
                        }
                    });
            });
        picked
    }
}

const COLUMNS: [(&str, f32); 15] = [
    ("段 / 序号", 94.),
    ("板端时间", 108.),
    ("仿真输入", 93.),
    ("板端节点", 90.),
    ("阶段", 74.),
    ("决策", 101.),
    ("原因", 122.),
    ("速度 m/s", 74.),
    ("转向 °", 66.),
    ("油门 %", 66.),
    ("制动 %", 66.),
    ("襟翼 °", 66.),
    ("往返 ms", 80.),
    ("输入帧", 90.),
    ("仿真 ms", 100.),
];

fn draw_row(
    ui: &mut Ui,
    total: f32,
    columns: &[(&str, f32)],
    row: &Record,
    selected: bool,
) -> bool {
    let r = row.report;
    let values = [
        format!("{} / {}", row.run.max(1), r.seq),
        format!("{:.3} s", r.time_ms as f64 / 1000.),
        source(row),
        reported(row),
        r.phase.label().to_owned(),
        format!("{} · {}", r.decision, r.decision_label()),
        r.reason
            .map(|n| format!("{n} · {}", r.reason_label()))
            .unwrap_or_else(|| "—".into()),
        value(r.speed, 2),
        value(r.steer, 1),
        value(r.throttle, 1),
        value(r.brake, 1),
        value(r.flap, 1),
        row.stimulus
            .map(|s| s.latency_ms.to_string())
            .unwrap_or_else(|| "—".into()),
        r.reference
            .map(|q| q.seq.to_string())
            .unwrap_or_else(|| "—".into()),
        r.reference
            .map(|q| q.time_ms.to_string())
            .unwrap_or_else(|| "—".into()),
    ];
    let (rect, res) = ui.allocate_exact_size(vec2(total, 30.), Sense::click());
    let bg = if selected {
        Color32::from_rgb(30, 65, 73)
    } else if res.hovered() {
        BORDER
    } else {
        CARD
    };
    ui.painter().rect_filled(rect, 2, bg);
    let mut x = rect.left() + 6.;
    for (i, txt) in values.iter().enumerate() {
        let width = columns[i].1;
        if width == 0. {
            continue;
        }
        let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(width - 2., rect.height()));
        ui.painter_at(cell).text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            txt,
            FontId::proportional(13.),
            if i == 5 { tint(row) } else { TEXT },
        );
        x += width;
    }
    res.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_and_decision_filters_correspond_to_the_same_frames() {
        let mut review = Review::default();
        review.demo();
        let e = crate::editor::Editor::new();
        let rt = fly_fight::runtime::Runtime::new(e.route, 10.);
        let log = review.log(&rt.view());
        let log = log.lock().unwrap();
        review.filter_decision = Some(5);
        let takeoffs = review.filtered_ids(&log);
        assert_eq!(takeoffs.len(), 2);
        review.filter_node = Some(4);
        let first = review.filtered_ids(&log);
        assert_eq!(first, takeoffs[1..]);
        review.all_frames = true;
        let frames = review.filtered_ids(&log);
        assert!(frames.len() > 1);
        assert!(frames.iter().all(|&id| {
            let row = log.get(id).unwrap();
            row.node() == Some(4) && row.report.decision == 5
        }));
    }
}

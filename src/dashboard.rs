use crate::{runtime::View, theme::*};
use eframe::egui::*;
use fly_fight::sim::{Phase, Sample};

pub fn telemetry(ui: &mut Ui, view: &View, total: f32) {
    let s = view.sample;
    let width = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(width, 68.), Sense::hover());
    let p = ui.painter_at(r);
    let stats = [
        ("速度", format!("{:.2}", s.speed), "m/s", MINT),
        ("高度", format!("{:.2}", s.z), "m", CYAN),
        ("航向", format!("{:.1}°", s.yaw), "", TEXT),
        ("俯仰", format!("{:.1}°", s.pitch), "", TEXT),
        (
            "用时",
            format!("{:.2}", s.time_ms as f32 / 1000.),
            "s",
            TEXT,
        ),
    ];
    let count = if width < 630. { 4 } else { 5 };
    let step = width / count as f32;
    let mut i = 0;
    for (label, value, unit, c) in stats {
        if label == "俯仰" && count == 4 {
            continue;
        }
        let left = r.left_top() + vec2(step * i as f32, 0.);
        if i > 0 {
            line(&p, left + vec2(0., 8.), left + vec2(0., 56.), 1., BORDER);
        }
        p.text(
            left + vec2(15., 6.),
            Align2::LEFT_TOP,
            label,
            FontId::proportional(12.),
            DIM,
        );
        let value_rect = p.text(
            left + vec2(14., 25.),
            Align2::LEFT_TOP,
            value,
            FontId::monospace(if step > 129. { 23. } else { 18. }),
            c,
        );
        p.text(
            value_rect.right_bottom() + vec2(4., -2.),
            Align2::LEFT_BOTTOM,
            unit,
            FontId::proportional(12.),
            DIM,
        );
        i += 1;
    }
    let (r, _) =
        ui.allocate_exact_size(vec2(width, ui.available_height().max(50.)), Sense::hover());
    let p = ui.painter_at(r);
    let graph = Rect::from_min_max(r.min + vec2(15., 22.), r.max - vec2(15., 8.));
    p.text(
        r.min + vec2(15., 0.),
        Align2::LEFT_TOP,
        format!("里程   {:.1} / {:.1} m", s.distance, total),
        FontId::proportional(12.),
        DIM,
    );
    p.text(
        r.right_top() - vec2(15., 0.),
        Align2::RIGHT_TOP,
        "实时曲线   /   5 s",
        FontId::proportional(12.),
        DIM,
    );
    for i in 0..=10 {
        let x = graph.left() + graph.width() * i as f32 / 10.;
        line(
            &p,
            pos2(x, graph.top()),
            pos2(x, graph.bottom()),
            1.,
            BORDER,
        );
    }
    for i in 0..=2 {
        let y = graph.top() + graph.height() * i as f32 / 2.;
        line(
            &p,
            pos2(graph.left(), y),
            pos2(graph.right(), y),
            1.,
            BORDER,
        );
    }
    let chart = |value: fn(&Sample) -> f32, c| {
        let max = view.history.iter().map(value).fold(1.0_f32, f32::max);
        let mut points: Vec<_> = view
            .history
            .iter()
            .rev()
            .enumerate()
            .map(|(j, sample)| {
                pos2(
                    graph.right() - graph.width() * j as f32 / 499.,
                    graph.bottom() - graph.height() * 0.9 * value(sample) / max,
                )
            })
            .collect();
        if points.len() < 2 {
            points = vec![graph.left_bottom(), graph.right_bottom()];
        }
        p.circle_filled(points[0], 3., c);
        p.add(Shape::line(points, Stroke::new(1.8, c)));
    };
    chart(|s| s.speed, MINT);
    chart(|s| s.z, CYAN);
}

pub fn properties(ui: &mut Ui, view: &View) {
    let s = view.sample;
    ui.horizontal(|ui| {
        heading(ui, "车辆状态");
        let tint = match s.phase {
            Phase::Failed => RED,
            Phase::Glide | Phase::Takeoff => CYAN,
            _ => MINT,
        };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.colored_label(tint, s.phase.label());
        });
    });
    Grid::new("kinematics")
        .num_columns(2)
        .spacing([18., 7.])
        .show(ui, |ui| {
            for (k, v) in [
                (
                    "所处元素",
                    format!("{:02}  {}", s.index + 1, s.kind.label()),
                ),
                ("位置 / m", format!("{:.2}, {:.2}", s.x, s.y)),
                ("横滚角", format!("{:.2}°", s.roll)),
                ("航向角速度", format!("{:.2} °/s", s.yaw_rate)),
                ("纵向加速度", format!("{:.2} m/s²", s.accel)),
            ] {
                ui.label(small(k));
                ui.label(RichText::new(v).size(13.));
                ui.end_row();
            }
        });
    ui.horizontal(|ui| {
        ui.label(small("飞渡结果"));
        ui.colored_label(MINT, format!("成功 {}", view.passed));
        ui.colored_label(
            if view.failed > 0 { RED } else { DIM },
            format!("失败 {}", view.failed),
        );
    });
}

// Field plots are sampled on host timestamps. No interpolated zeroes for missing
// values or missing frames.
pub fn field(ui: &mut Ui, review: &mut crate::review::Review, s: &crate::review::Screen) {
    use crate::decision_ui::value;
    let width = ui.available_width();
    let report = s.current.map(|row| row.report);
    let stats = [
        ("速度 m/s", value(report.and_then(|r| r.speed), 2), MINT),
        ("高度 m", value(report.and_then(|r| r.z), 2), CYAN),
        ("航向 °", value(report.and_then(|r| r.yaw), 1), TEXT),
        ("俯仰 °", value(report.and_then(|r| r.pitch), 1), TEXT),
        (
            "电池 V",
            value(
                report.and_then(|r| r.battery_mv.map(|n| n as f32 / 1000.)),
                2,
            ),
            TEXT,
        ),
    ];
    let (r, _) = ui.allocate_exact_size(vec2(width, 49.), Sense::hover());
    let p = ui.painter_at(r);
    for (i, (label, num, col)) in stats.into_iter().enumerate() {
        let left = r.left_top() + vec2(i as f32 * width / 5., 0.);
        if i > 0 {
            line(&p, left + vec2(0., 3.), left + vec2(0., 46.), 1., BORDER);
        }
        p.text(
            left + vec2(10., 1.),
            Align2::LEFT_TOP,
            label,
            FontId::proportional(12.),
            if s.stale { DIM } else { col },
        );
        p.text(
            left + vec2(10., 19.),
            Align2::LEFT_TOP,
            num,
            FontId::monospace(if width > 610. { 21. } else { 17. }),
            if s.stale { DIM } else { col },
        );
    }
    let (r, _) = ui.allocate_exact_size(
        vec2(width, (ui.available_height() - 40.).max(26.)),
        Sense::hover(),
    );
    let p = ui.painter_at(r);
    let graph = r.shrink2(vec2(10., 4.));
    for i in 0..=10 {
        let x = graph.left() + graph.width() * i as f32 / 10.;
        line(
            &p,
            pos2(x, graph.top()),
            pos2(x, graph.bottom()),
            1.,
            BORDER,
        );
    }
    for i in 0..=2 {
        let y = graph.top() + graph.height() * i as f32 / 2.;
        line(
            &p,
            pos2(graph.left(), y),
            pos2(graph.right(), y),
            1.,
            BORDER,
        );
    }
    if let Some(current) = s.current {
        let chart = |get: fn(&fly_fight::feedback::Report) -> Option<f32>, color| {
            let (lo, hi) = s
                .chart
                .iter()
                .filter_map(|row| get(&row.report))
                .fold((0f32, 0.1f32), |(lo, hi), v| (lo.min(v), hi.max(v)));
            let mut prev = None;
            for row in &s.chart {
                let Some(num) = get(&row.report) else {
                    prev = None;
                    continue;
                };
                let q = pos2(
                    graph.right() - graph.width() * (current.at_ms - row.at_ms) as f32 / 5000.,
                    graph.bottom() - graph.height() * 0.93 * (num - lo) / (hi - lo),
                );
                if let Some((last, time)) = prev
                    && time <= row.at_ms + 1500
                {
                    line(&p, last, q, 1.8, color);
                }
                if row.at_ms == current.at_ms {
                    p.circle_filled(q, 2.5, color);
                }
                prev = Some((q, row.at_ms));
            }
        };
        chart(|r| r.speed, MINT);
        chart(|r| r.z, CYAN);
    } else {
        p.text(
            graph.center(),
            Align2::CENTER_CENTER,
            "等待板端数据",
            FontId::proportional(13.),
            DIM,
        );
    }
    ui.horizontal(|ui| {
        if s.offline {
            let playing = review.player.as_ref().is_some_and(|p| p.playing);
            if ui
                .button(if playing {
                    "暂停"
                } else if s.id == s.last {
                    "重播"
                } else {
                    "播放"
                })
                .clicked()
            {
                review.toggle_playback();
            }
            if let Some(p) = &mut review.player {
                ComboBox::from_id_salt("rate")
                    .width(70.)
                    .selected_text(format!("{}×", p.rate))
                    .show_ui(ui, |ui| {
                        for rate in [0.25, 0.5, 1., 2., 4.] {
                            ui.selectable_value(&mut p.rate, rate, format!("{rate}×"));
                        }
                    });
            }
        } else if s.pinned {
            if ui.button("回到最新").clicked() {
                review.cursor = None;
            }
        } else {
            ui.label(small("最近 5 s"));
        }
        let current = s.current.map_or(s.start_ms, |r| r.at_ms);
        ui.label(small(format!(
            "{:.2} / {:.2} s",
            (current - s.start_ms) as f64 / 1000.,
            (s.end_ms - s.start_ms) as f64 / 1000.
        )))
        .on_hover_text("当前进度 / 记录时长。以第一帧为零点，决策列表使用板端时间。");
        let mut id = s.id;
        ui.spacing_mut().slider_width = ui.available_width().max(60.);
        if ui
            .add_enabled(
                s.count > 1,
                Slider::new(&mut id, s.first..=s.last).show_value(false),
            )
            .on_hover_text("拖动定位历史帧")
            .changed()
        {
            review.pin(id);
        }
    });
}

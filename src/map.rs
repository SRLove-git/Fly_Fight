use crate::{editor::Editor, review::Screen, theme::*};
use eframe::egui::*;
use fly_fight::sim::{Crossing, Kind, Sample};

#[derive(Default)]
pub struct Map {
    center: Pos2,
    scale: f32,
    dragging: Option<usize>,
    drag_offset: Vec2,
    recorded: bool,
    pub snap: bool,
    pub labels: bool,
    pub follow: bool,
    pub trace_only: bool,
    awaiting_position: bool,
    pub cursor: Option<Pos2>,
}

impl Map {
    pub fn fit(&mut self) {
        self.scale = 0.;
    }
    pub fn zoom(&mut self, amount: f32) {
        self.scale = (self.scale * amount).clamp(0.03, 150.);
    }
    fn project(&self, rect: Rect, x: f32, y: f32) -> Pos2 {
        rect.center() + vec2(x - self.center.x, self.center.y - y) * self.scale
    }
    fn world(&self, rect: Rect, pos: Pos2) -> Pos2 {
        let d = (pos - rect.center()) / self.scale;
        self.center + vec2(d.x, -d.y)
    }
    fn locate(&self, rect: Rect, pos: Pos2) -> Pos2 {
        let mut pt = self.world(rect, pos);
        if self.snap {
            pt.x = pt.x.round();
            pt.y = pt.y.round();
        }
        pt
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        editor: &mut Editor,
        sample: Option<Sample>,
        running: bool,
        rx: &Screen,
    ) -> Option<usize> {
        let mut clicked = None;
        let (r, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let field = sample.is_none();
        let running = running || field;
        let actual = rx.current.and_then(|r| r.report.position);
        if field && self.trace_only && self.awaiting_position && actual.is_some() {
            self.fit();
        }
        if self.scale == 0. {
            self.awaiting_position =
                field && self.trace_only && rx.trail.iter().all(Option::is_none);
            let mut bounds = Rect::NOTHING;
            if field {
                for &[x, y] in rx.trail.iter().flatten() {
                    bounds.extend_with(pos2(x, y));
                }
            }
            if !field || !self.trace_only || bounds == Rect::NOTHING {
                for (i, n) in editor.track.nodes.iter().enumerate() {
                    bounds.extend_with(pos2(n.x, n.y));
                    if let Some([x, y]) = editor.route.cone(i) {
                        bounds.extend_with(pos2(x, y));
                    }
                    if let Some(zone) = editor.route.crossing(i) {
                        let [x, y] = zone.point(0.5, true);
                        bounds.extend_with(pos2(x, y));
                    }
                }
            }
            self.center = bounds.center();
            self.scale = ((r.width() - 130.) / bounds.width().max(5.))
                .min((r.height() - 145.) / bounds.height().max(5.))
                .clamp(0.03, 42.);
        }
        if field
            && self.follow
            && let Some([x, y]) = actual
        {
            self.center = pos2(x, y);
        }
        let pointer = response
            .hover_pos()
            .or_else(|| response.interact_pointer_pos());
        self.cursor = pointer.map(|pt| self.locate(r, pt));
        let hit = |pt: Pos2, map: &Self| {
            editor
                .track
                .nodes
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    let d = map.project(r, n.x, n.y).distance(pt);
                    (
                        i,
                        editor
                            .route
                            .cone(i)
                            .map_or(d, |[x, y]| d.min(map.project(r, x, y).distance(pt))),
                    )
                })
                .filter(|&(_, d)| d < 16.)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        };
        let over = pointer
            .and_then(|p| hit(p, self))
            .filter(|_| !field || !self.trace_only);
        if response.drag_started() {
            self.dragging = ui
                .input(|i| i.pointer.press_origin())
                .and_then(|pt| hit(pt, self));
            self.drag_offset = Vec2::ZERO;
            if let Some(i) = self.dragging
                && editor.route.cone(i).is_some()
                && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            {
                let n = editor.track.nodes[i];
                self.drag_offset = pos2(n.x, n.y) - self.world(r, origin);
            }
            self.recorded = false;
        }
        if let Some(pt) = pointer {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel != 0. && response.hovered() {
                let before = self.world(r, pt);
                self.zoom((wheel * 0.003).exp());
                self.center += before - self.world(r, pt);
            }
            if response.secondary_clicked() {
                editor.tool = None;
            }
            if response.clicked() {
                if editor.tool.is_some() && !running {
                    let pos = self.locate(r, pt);
                    editor.insert(pos.x, pos.y);
                } else if let Some(i) = over {
                    editor.selected = i;
                    clicked = Some(i);
                }
            }
            if response.dragged() {
                if let Some(i) = self
                    .dragging
                    .filter(|&i| i < editor.track.nodes.len() && !running)
                {
                    editor.selected = i;
                    let pos = self.locate(
                        r,
                        pt + vec2(self.drag_offset.x, -self.drag_offset.y) * self.scale,
                    );
                    let mut node = editor.track.nodes[i];
                    if [pos.x, pos.y] != [node.x, node.y] {
                        node.x = pos.x;
                        node.y = pos.y;
                        self.recorded |= editor.change(node, !self.recorded);
                    }
                } else {
                    let d = response.drag_delta();
                    self.follow = false;
                    self.center += vec2(-d.x, d.y) / self.scale;
                }
            }
        }
        if response.drag_stopped() {
            self.dragging = None;
        }
        let cursor = if editor.tool.is_some() && !running {
            CursorIcon::Crosshair
        } else if response.dragged() {
            CursorIcon::Grabbing
        } else if over.is_some() {
            CursorIcon::PointingHand
        } else {
            CursorIcon::Grab
        };
        response.on_hover_cursor(cursor);
        let p = ui.painter_at(r);
        p.rect_filled(r, 0, BG);
        self.grid(&p, r);
        if !field || !self.trace_only {
            self.road(&p, r, editor, sample.map_or(0., |s| s.distance));
            if !field {
                self.markers(&p, r, editor, over, Some(editor.selected));
            }
        }
        if let (Some(_), Some(pt)) = (editor.tool, self.cursor)
            && !running
        {
            let mut last = None;
            for node in editor.preview(pt.x, pt.y) {
                let kind = node.kind;
                let q = self.project(r, node.x, node.y);
                if let Some(a) = last {
                    line(&p, a, q, 2., MINT);
                }
                last = Some(q);
                p.circle_filled(q, 14., PANEL);
                p.circle_stroke(q, 14., Stroke::new(1.5, color(kind)));
                symbol(&p, q, kind, 9.);
            }
        }
        if field {
            let tint = if rx.stale { DIM } else { CYAN };
            for part in rx.trail.split(Option::is_none) {
                if part.len() < 2 {
                    continue;
                }
                let path: Vec<_> = part
                    .iter()
                    .flatten()
                    .map(|&[x, y]| self.project(r, x, y))
                    .collect();
                p.add(Shape::line(
                    path.clone(),
                    Stroke::new(7., BG.gamma_multiply(0.8)),
                ));
                p.add(Shape::line(path, Stroke::new(3., tint)));
            }
            if !self.trace_only {
                let active = rx
                    .filter_node
                    .or_else(|| rx.current.and_then(|row| row.node()));
                self.markers(&p, r, editor, over, active);
            }
            if let Some([x, y]) = actual {
                let pos = self.project(r, x, y);
                if let Some(yaw) = rx.current.and_then(|s| s.report.yaw) {
                    Self::car(&p, pos, yaw, tint);
                } else {
                    p.circle(pos, 8., tint, Stroke::new(2., BG));
                }
            }
        } else if let Some(sample) = sample {
            Self::car(&p, self.project(r, sample.x, sample.y), sample.yaw, MINT);
            if rx.pinned
                && let Some(input) = rx.current.and_then(|r| r.stimulus)
            {
                let pos = self.project(r, input.sample.x, input.sample.y);
                p.circle_stroke(pos, 18., Stroke::new(2., CYAN));
                p.circle_filled(pos, 4., CYAN);
            }
        }
        let note = if field {
            match rx.current {
                None => "等待单片机上报位置与决策".into(),
                Some(_) if rx.stale => "数据已停止更新   ·   显示最后一次上报".into(),
                Some(_) if actual.is_none() => "当前位置无效或未上报   ·   轨迹已断开".into(),
                Some(_) if self.trace_only => "板端轨迹   ·   拖动平移   ·   滚轮缩放".into(),
                Some(_) => "蓝色为板端轨迹   ·   灰色为参考赛道".into(),
            }
        } else if let Some(k) = editor.tool.filter(|_| !running) {
            format!("点击放置{}   ·   右键取消", k.label())
        } else if rx.pinned && rx.current.is_some_and(|r| r.stimulus.is_some()) {
            "蓝圈为决策对应的输入位置   ·   绿色为当前仿真车".into()
        } else if running {
            "仿真中   ·   暂停后编辑赛道".into()
        } else {
            "拖动节点调整位置   ·   拖动画布平移   ·   滚轮缩放".into()
        };
        p.text(
            r.center_bottom() - vec2(0., 17.),
            Align2::CENTER_CENTER,
            note,
            FontId::proportional(12.),
            DIM,
        );
        clicked
    }

    fn car(p: &Painter, car: Pos2, yaw: f32, tint: Color32) {
        let dir = Vec2::angled(-yaw.to_radians());
        let side = dir.rot90();
        let nose = car + dir * 15.;
        p.circle_filled(car, 18., tint.gamma_multiply(0.12));
        p.add(Shape::convex_polygon(
            vec![
                nose,
                car - dir * 10. + side * 9.,
                car - dir * 7. - side * 9.,
            ],
            tint,
            Stroke::new(2., BG),
        ));
        line(
            p,
            car - dir * 2. - side * 3.,
            car - dir * 2. + side * 3.,
            2.,
            BG,
        );
    }

    fn grid(&self, p: &Painter, r: Rect) {
        let step = [0.2, 0.5, 1., 2., 5., 10., 20., 50., 100., 200., 500., 1000.]
            .into_iter()
            .find(|s| *s * self.scale >= 22.)
            .unwrap_or(1000.);
        let size = self.scale * step;
        let origin = self.project(r, 0., 0.);
        for vertical in [true, false] {
            let (start, end, base) = if vertical {
                (r.left(), r.right(), origin.x)
            } else {
                (r.top(), r.bottom(), origin.y)
            };
            for i in ((start - base) / size).ceil() as i32..=((end - base) / size).floor() as i32 {
                let c = if i % 5 == 0 {
                    Color32::from_rgb(31, 44, 59)
                } else {
                    Color32::from_rgb(22, 32, 45)
                };
                let x = base + i as f32 * size;
                if vertical {
                    line(p, pos2(x, r.top()), pos2(x, r.bottom()), 1., c);
                } else {
                    line(p, pos2(r.left(), x), pos2(r.right(), x), 1., c);
                }
            }
        }
        let north = r.right_top() + vec2(-26., 32.);
        p.text(
            north - vec2(0., 11.),
            Align2::CENTER_CENTER,
            "N",
            FontId::monospace(12.),
            DIM,
        );
        p.add(Shape::convex_polygon(
            vec![north, north + vec2(-5., 14.), north + vec2(5., 14.)],
            DIM,
            Stroke::NONE,
        ));
        let base = r.left_top() + vec2(20., 22.);
        line(p, base, base + vec2(size, 0.), 1.5, DIM);
        for a in [base, base + vec2(size, 0.)] {
            line(p, a - vec2(0., 3.), a + vec2(0., 3.), 1.5, DIM);
        }
        p.text(
            base + vec2(size + 8., 0.),
            Align2::LEFT_CENTER,
            format!("{step} m"),
            FontId::monospace(12.),
            DIM,
        );
    }

    fn road(&self, p: &Painter, r: Rect, e: &Editor, distance: f32) {
        let route = &e.route;
        let total = route.total();
        let point = |d: f32| {
            let [x, y] = route.at(d);
            self.project(r, x, y)
        };
        let segment = |start: f32, end: f32| {
            let count = (((end - start) * self.scale / 4.).ceil() as usize).clamp(2, 5000);
            (0..=count)
                .map(|i| point(start + (end - start) * i as f32 / count as f32))
                .collect::<Vec<_>>()
        };
        let width = (self.scale * 2.8).clamp(16., 48.);
        let path = segment(0., total);
        for (w, c) in [
            (width + 6., Color32::from_rgb(9, 14, 22)),
            (width + 2., Color32::from_rgb(76, 97, 118)),
            (width, Color32::from_rgb(41, 55, 72)),
        ] {
            p.add(Shape::line(path.clone(), Stroke::new(w, c)));
        }
        for (i, node) in e.track.nodes.iter().enumerate() {
            if matches!(
                node.kind,
                Kind::Waypoint | Kind::Cone | Kind::Start | Kind::Finish
            ) {
                continue;
            }
            let begin = route.marks[i];
            let end = route.end(i);
            let c = color(node.kind);
            p.add(Shape::line(
                segment(begin, end),
                Stroke::new(width - 1., c.gamma_multiply(0.38)),
            ));
            let n = (((end - begin) * self.scale / 7.) as usize).clamp(2, 50);
            for j in 0..n {
                let d = begin + (end - begin) * j as f32 / n as f32;
                let here = point(d);
                let dir = (point(d + 0.08) - point(d - 0.08)).normalized();
                let side = dir.rot90() * (width * 0.42);
                let tint = c.gamma_multiply(0.65);
                match node.kind {
                    Kind::Bumps | Kind::Grass => {
                        line(p, here - side, here + side + dir * 3., 2., tint)
                    }
                    Kind::Glide | Kind::Ramp => {
                        line(p, here - side, here + dir * 4., 1.6, tint);
                        line(p, here + side, here + dir * 4., 1.6, tint);
                    }
                    _ => {
                        for q in [here - side, here + side] {
                            line(p, q, q + dir * 4., 2., tint);
                        }
                    }
                }
            }
        }
        if route.is_race() {
            for (i, node) in route.nodes().iter().enumerate() {
                if let Some([x, y]) = route.cone(i) {
                    let a = self.project(r, x, y);
                    line(p, point(route.marks[i]), a, 1., ORANGE);
                    p.circle_filled(a, 7., PANEL);
                    symbol(p, a, Kind::Cone, 6.);
                }
                if let Some(zone) = route.crossing(i) {
                    let map = |t, bypass| {
                        let [x, y] = zone.point(t, bypass);
                        self.project(r, x, y)
                    };
                    let alternate = node.kind == Kind::Glide;
                    let alt = color(if alternate { Kind::Detour } else { Kind::Glide });
                    for j in (0..24).step_by(2) {
                        line(
                            p,
                            map(j as f32 / 24., alternate),
                            map((j + 1) as f32 / 24., alternate),
                            1.6,
                            alt,
                        );
                    }
                    let side = vec2(zone.forward[1], zone.forward[0])
                        * (Crossing::HALF_WIDTH * self.scale).max(9.);
                    for t in Crossing::STEPS {
                        let q = map(t, false);
                        line(p, q - side, q + side, 5., BG);
                        for j in (0..8).step_by(2) {
                            let a = q + side * (j as f32 / 4. - 1.);
                            line(p, a, a + side * 0.25, 4., Color32::from_rgb(255, 202, 68));
                        }
                    }
                }
                if matches!(node.kind, Kind::Start | Kind::Finish) {
                    let d = route.marks[i];
                    let (s, c) = route.yaw(d).to_radians().sin_cos();
                    let side = vec2(s, c);
                    let dir = vec2(c, -s);
                    for j in -5..5 {
                        let a = point(d) + side * j as f32 * 4.;
                        for k in 0..2 {
                            let q = a + dir * (k as f32 * 4. - 2.);
                            line(
                                p,
                                q,
                                q + side * 4.,
                                4.,
                                if (j + k) % 2 == 0 { TEXT } else { BG },
                            );
                        }
                    }
                }
            }
        }
        let n = ((total * self.scale / 16.) as usize).clamp(1, 1800);
        for i in 0..n {
            let d = i as f32 / n as f32 * total;
            line(p, point(d), point(d + total / n as f32 * 0.42), 1.5, DIM);
        }
        for pair in route.marks.windows(2) {
            let d = (pair[0] + pair[1]) * 0.5;
            if (pair[1] - pair[0]) * self.scale > 97. && d > distance {
                let c = point(d);
                let dir = (point(d + 0.1) - point(d - 0.1)).normalized();
                for sign in [-1., 1.] {
                    line(
                        p,
                        c - dir * 3. + dir.rot90() * sign * 4.,
                        c + dir * 3.,
                        2.,
                        TEXT,
                    );
                }
            }
        }
        if distance > 0. {
            p.add(Shape::line(
                segment(0., distance.min(total)),
                Stroke::new(3., MINT),
            ));
        }
    }

    fn markers(
        &self,
        p: &Painter,
        r: Rect,
        e: &Editor,
        over: Option<usize>,
        active: Option<usize>,
    ) {
        let positions: Vec<_> = e
            .track
            .nodes
            .iter()
            .map(|n| self.project(r, n.x, n.y))
            .collect();
        let mut used = Vec::new();
        let mut order: Vec<_> = (0..positions.len()).collect();
        order.sort_by_key(|&i| (Some(i) != active, Some(i) != over));
        for i in order {
            let q = positions[i];
            if !r.expand(45.).contains(q) {
                continue;
            }
            let kind = e.track.nodes[i].kind;
            let c = color(kind);
            let selected = Some(i) == active;
            let cone = e.route.cone(i);
            let radius = if cone.is_some() {
                3.
            } else if e.route.is_race()
                && matches!(kind, Kind::Glide | Kind::Landing | Kind::Detour)
            {
                (self.scale * 1.5).clamp(6., 12.)
            } else if kind == Kind::Waypoint {
                6.
            } else {
                12.
            };
            p.circle_filled(q, radius, PANEL);
            p.circle_stroke(q, radius, Stroke::new(1.5, c));
            if selected || Some(i) == over {
                p.circle_stroke(
                    q,
                    radius + 4.,
                    Stroke::new(1.8, if selected { MINT } else { TEXT }),
                );
            }
            if cone.is_none() {
                symbol(p, q, kind, radius * 0.7);
            }

            if !selected && Some(i) != over && (!self.labels || kind == Kind::Waypoint) {
                continue;
            }
            let dir = if q.y < r.center().y { -1. } else { 1. };
            let text = format!("{:02}  {}", i + 1, e.route.label(i));
            let font = FontId::proportional(12.);
            let size = p.layout_no_wrap(text.clone(), font.clone(), TEXT).size() + vec2(13., 7.);
            for offset in [
                vec2(0., dir * 34.),
                vec2(0., -dir * 34.),
                vec2(56., 0.),
                vec2(-56., 0.),
            ] {
                let box_rect = Rect::from_center_size(q + offset, size);
                if !r.contains_rect(box_rect)
                    || used.iter().any(|b: &Rect| b.intersects(box_rect))
                    || positions
                        .iter()
                        .any(|&pos| box_rect.expand(12.).contains(pos))
                {
                    continue;
                }
                p.rect(
                    box_rect,
                    5,
                    if selected { MINT } else { PANEL },
                    Stroke::new(1., if selected { MINT } else { BORDER }),
                    StrokeKind::Inside,
                );
                p.text(
                    box_rect.center(),
                    Align2::CENTER_CENTER,
                    text,
                    font,
                    if selected { BG } else { TEXT },
                );
                used.push(box_rect.expand(3.));
                break;
            }
        }
    }
}

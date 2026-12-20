use eframe::egui::*;
use fly_fight::sim::Kind;

pub const BG: Color32 = Color32::from_rgb(13, 19, 28);
pub const PANEL: Color32 = Color32::from_rgb(21, 29, 41);
pub const CARD: Color32 = Color32::from_rgb(31, 42, 57);
pub const BORDER: Color32 = Color32::from_rgb(46, 60, 77);
pub const TEXT: Color32 = Color32::from_rgb(232, 240, 248);
pub const DIM: Color32 = Color32::from_rgb(149, 168, 190);
pub const MINT: Color32 = Color32::from_rgb(74, 232, 189);
pub const CYAN: Color32 = Color32::from_rgb(101, 198, 255);
pub const ORANGE: Color32 = Color32::from_rgb(255, 171, 94);
pub const RED: Color32 = Color32::from_rgb(255, 118, 125);

pub fn setup(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for file in [
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/simhei.ttf",
        "/System/Library/Fonts/PingFang.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ] {
        if let Ok(bytes) = std::fs::read(file) {
            fonts
                .font_data
                .insert("cjk".into(), FontData::from_owned(bytes).into());
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts.families.get_mut(&family).unwrap().push("cjk".into());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);
    let mut v = Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.faint_bg_color = CARD;
    v.extreme_bg_color = BG;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = Color32::from_rgb(32, 94, 93);
    v.selection.stroke = Stroke::new(1., MINT);
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.hovered.weak_bg_fill = BORDER;
    v.widgets.active.weak_bg_fill = Color32::from_rgb(40, 81, 87);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1., BORDER);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(8., 8.);
        s.spacing.button_padding = vec2(10., 6.);
        s.spacing.interact_size.y = 28.;
        for (style, size) in [
            (TextStyle::Body, 14.),
            (TextStyle::Button, 14.),
            (TextStyle::Small, 12.),
            (TextStyle::Heading, 18.),
        ] {
            s.text_styles.insert(style, FontId::proportional(size));
        }
    });
}

pub fn color(kind: Kind) -> Color32 {
    match kind {
        Kind::Start => MINT,
        Kind::Finish => TEXT,
        Kind::Waypoint => DIM,
        Kind::Cone => ORANGE,
        Kind::Bumps => Color32::from_rgb(245, 196, 97),
        Kind::Ramp => Color32::from_rgb(190, 150, 255),
        Kind::Glide => CYAN,
        Kind::Grass => Color32::from_rgb(149, 218, 106),
        Kind::Landing => MINT,
        Kind::Detour => Color32::from_rgb(237, 146, 189),
    }
}

pub fn small(text: impl Into<String>) -> RichText {
    RichText::new(text).size(12.).color(DIM)
}
pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).strong().size(16.));
}
pub fn button(ui: &mut Ui, text: &str, w: f32, primary: bool) -> Response {
    let (fill, fg) = if primary { (MINT, BG) } else { (CARD, TEXT) };
    ui.add_sized(
        [w, 32.],
        Button::new(RichText::new(text).color(fg))
            .corner_radius(6)
            .fill(fill),
    )
}
pub fn line(p: &Painter, a: Pos2, b: Pos2, width: f32, c: Color32) {
    p.line_segment([a, b], Stroke::new(width, c));
}
pub fn symbol(p: &Painter, pos: Pos2, kind: Kind, size: f32) {
    let c = color(kind);
    let at = |x: f32, y: f32| pos + size * vec2(x, y);
    let path = |points: &[(f32, f32)]| {
        p.add(Shape::line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            Stroke::new(1.8, c),
        ));
    };
    match kind {
        Kind::Waypoint => {
            p.circle_stroke(pos, 0.7 * size, Stroke::new(1.6, c));
            p.circle_filled(pos, 2.4, c);
        }
        Kind::Cone => {
            p.add(Shape::convex_polygon(
                vec![
                    at(-0.7, 0.7),
                    at(-0.12, -0.88),
                    at(0.12, -0.88),
                    at(0.7, 0.7),
                ],
                c,
                Stroke::NONE,
            ));
            line(p, at(-0.38, -0.05), at(0.38, -0.05), size * 0.28, TEXT);
            line(p, at(-0.95, 0.75), at(0.95, 0.75), 2., c);
        }
        Kind::Ramp => path(&[(-0.95, 0.6), (0.8, -0.7), (0.8, 0.6), (-0.95, 0.6)]),
        Kind::Bumps => path(&[
            (-1., 0.55),
            (-0.5, -0.5),
            (0., 0.55),
            (0.5, -0.5),
            (1., 0.55),
        ]),
        Kind::Grass => {
            path(&[(-0.85, 0.65), (0.85, 0.65)]);
            for i in [-1., 0., 1.] {
                line(
                    p,
                    at(i * 0.35, 0.5),
                    at(i * 0.85, -0.8 + i.abs() * 0.4),
                    1.8,
                    c,
                );
            }
        }
        Kind::Glide => {
            p.add(Shape::convex_polygon(
                vec![at(-1., 0.4), at(0.98, -0.8), at(0., 0.2)],
                c,
                Stroke::NONE,
            ));
            p.add(Shape::convex_polygon(
                vec![at(0., 0.2), at(0.98, -0.8), at(0.55, 0.9)],
                c,
                Stroke::NONE,
            ));
        }
        Kind::Landing => {
            path(&[(-0.8, -0.75), (0.55, 0.2), (0.55, -0.4)]);
            path(&[(0.55, 0.2), (-0.04, 0.22)]);
            path(&[(-0.8, 0.73), (0.85, 0.73)]);
        }
        Kind::Detour => {
            path(&[(-0.95, 0.6), (-0.4, -0.5), (0.85, -0.5)]);
            path(&[(0.38, -0.95), (0.85, -0.5), (0.38, -0.05)]);
        }
        Kind::Start | Kind::Finish => {
            line(p, at(-0.55, 0.9), at(-0.55, -0.9), 1.5, c);
            for i in 0..3 {
                for j in 0..2 {
                    let q = at(-0.51 + i as f32 * 0.45, -0.84 + j as f32 * 0.45);
                    if kind == Kind::Start || (i + j) % 2 == 0 {
                        p.rect_filled(Rect::from_min_size(q, Vec2::splat(size * 0.45)), 0, c);
                    }
                }
            }
        }
    }
}

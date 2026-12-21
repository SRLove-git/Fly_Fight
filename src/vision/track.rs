//! Build a ribbon along the exact centreline and height profile used by the 2D simulation.
use super::geometry::{Mesh, Paint};
use crate::sim::{Crossing, Kind, Route};
use glam::{Vec3, vec3};

const X: Vec3 = Vec3::X;
const Y: Vec3 = Vec3::Y;
const Z: Vec3 = Vec3::Z;

pub struct Course {
    pub(super) mesh: Mesh,
    pub center: Vec3,
    pub size: Vec3,
    pub width: f32,
}

#[derive(Clone, Copy)]
struct Slice {
    center: Vec3,
    forward: Vec3,
    left: Vec3,
    normal: Vec3,
    s: f32,
}

impl Slice {
    fn at(route: &Route, s: f32) -> Self {
        let distance = s.clamp(0., route.total());
        let [x, y] = route.at(distance);
        let (z, pitch) = route.surface(distance);
        let (sy, cy) = route.yaw(distance).to_radians().sin_cos();
        let (sp, cp) = pitch.to_radians().sin_cos();
        let forward = vec3(cy, sy, 0.);
        Self {
            center: vec3(x, y, z) + forward * (s - distance),
            forward,
            left: vec3(-sy, cy, 0.),
            normal: Z * cp - forward * sp,
            s,
        }
    }
    fn side(self, l: f32) -> Vec3 {
        self.center + l * self.left
    }
}

impl Course {
    pub fn new(route: &Route, width: f32) -> Result<Self, String> {
        if !(0.4..=8.).contains(&width) {
            return Err("路宽应为 0.4 到 8 米".into());
        }
        let radius = width * 0.5;
        let mut mesh = Mesh::default();
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        let nodes = route.nodes();
        for (i, node) in nodes.iter().enumerate() {
            let start = route.marks[i];
            let a = Slice::at(route, start);
            let end = route.end(i);
            let next = route.marks.get(i + 1).copied().unwrap_or(start);
            if i == 0 {
                span(&mut mesh, route, radius, -3., 0., Kind::Waypoint);
            }
            span(&mut mesh, route, radius, start, end, node.kind);
            span(&mut mesh, route, radius, end, next, Kind::Waypoint);
            if i == nodes.len() - 1 {
                span(&mut mesh, route, radius, start, start + 1., Kind::Finish);
                span(
                    &mut mesh,
                    route,
                    radius,
                    start + 1.,
                    start + 4.,
                    Kind::Waypoint,
                );
            }
            if let Some(zone) = route.crossing(i) {
                steps(&mut mesh, zone, node.kind == Kind::Detour);
            }
            if route.is_race() && matches!(node.kind, Kind::Start | Kind::Finish) {
                timing_gate(&mut mesh, a, radius);
            }
            match node.kind {
                Kind::Cone if route.is_race() => {
                    let [x, y] = route.cone(i).unwrap();
                    cone(&mut mesh, vec3(x, y, 0.), width);
                }
                Kind::Cone => {
                    for side in [-1., 1.] {
                        cone(&mut mesh, a.side(side * radius * 0.86), width);
                    }
                }
                Kind::Detour if !route.is_race() => {
                    for j in 0..3 {
                        let center = Slice::at(route, start + (end - start) * j as f32 / 3.);
                        cone(&mut mesh, center.side(radius * 0.82), width);
                    }
                }
                Kind::Start | Kind::Finish | Kind::Glide | Kind::Landing => {
                    let color = match node.kind {
                        Kind::Start => 0x078aa2,
                        Kind::Finish => 0xf04b32,
                        Kind::Glide => 0x0361ca,
                        _ => 0x009572,
                    };
                    for side in [-1., 1.] {
                        flag(
                            &mut mesh,
                            a.side(side * (radius + 0.23)),
                            a.left * side,
                            a.forward,
                            color,
                        );
                    }
                }
                Kind::Ramp | Kind::Bumps => {
                    for side in [-1., 1.] {
                        cone(&mut mesh, a.side(side * (radius + 0.14)), width);
                    }
                }
                _ => {}
            }
            lo = lo.min(a.center);
            hi = hi.max(a.center);
        }
        let center = 0.5 * (lo + hi);
        let size = hi - lo + vec3(width + 6., width + 6., 1.);
        field(&mut mesh, center, size * 0.5 + vec3(6., 6., 0.));
        Ok(Self {
            mesh,
            center,
            size,
            width,
        })
    }
}

fn steps(m: &mut Mesh, zone: Crossing, bypass: bool) {
    let [x, y] = zone.forward;
    let forward = vec3(x, y, 0.);
    let left = vec3(-y, x, 0.);
    let w = Crossing::HALF_WIDTH;
    if bypass {
        let [x, y] = zone.point(0.5, false);
        m.block(
            vec3(x, y, -0.014),
            forward * zone.length * 0.27,
            left * w,
            Z * 0.013,
            Paint::rgb(0x375576),
        );
    }
    let half = Z * Crossing::HEIGHT * 0.5;
    for t in Crossing::STEPS {
        let [x, y] = zone.point(t, false);
        for j in 0..12 {
            let p = vec3(x, y, 0.) + left * w * ((j as f32 + 0.5) / 6. - 1.);
            let color = if j % 2 == 0 { 0xffbd17 } else { 0x22252b };
            m.block(
                p + half,
                forward * (zone.length * 0.05).min(0.12),
                left * w / 12.,
                half,
                Paint::rgb(color),
            );
        }
    }
}

fn timing_gate(m: &mut Mesh, a: Slice, r: f32) {
    let w = r + 0.5;
    let frame = Paint::rgb(0x20304a);
    for side in [-w, w] {
        m.block(
            a.side(side) + Z * 0.85,
            a.forward * 0.075,
            a.left * 0.055,
            Z * 0.85,
            frame,
        );
    }
    for j in 0..16 {
        for row in 0..2 {
            let p = a.side(w * ((j as f32 + 0.5) / 8. - 1.)) + Z * (1.7 + row as f32 * 0.13);
            m.block(
                p,
                a.forward * 0.07,
                a.left * w / 16.,
                Z * 0.065,
                if (j + row) % 2 == 0 {
                    frame
                } else {
                    Paint::rgb(0xf5f6f2)
                },
            );
        }
    }
}

fn span(mesh: &mut Mesh, route: &Route, r: f32, from: f32, to: f32, kind: Kind) {
    if to <= from {
        return;
    }
    let (surface, step, max) = match kind {
        Kind::Ramp => (Paint::tinted(0x55616b, 3.), 0.075, 192),
        Kind::Bumps => (Paint::tinted(0x69625b, 4.), 0.035, 768),
        Kind::Grass => (Paint::tinted(0x6a913b, 5.), 0.25, 64),
        Kind::Glide => (Paint::tinted(0x355f83, 6.), 0.25, 64),
        Kind::Landing => (Paint::tinted(0x387b70, 7.), 0.25, 64),
        Kind::Detour => (Paint::tinted(0x555760, 8.), 0.25, 64),
        Kind::Finish => (Paint::tinted(0x484d54, 9.), 0.25, 64),
        Kind::Start => (Paint::tinted(0x484d54, 10.), 0.25, 64),
        _ => (Paint::tinted(0x484d54, 2.), 0.25, 128),
    };
    let n = (((to - from) / step).ceil() as usize).clamp(1, max);
    let raised = matches!(kind, Kind::Ramp | Kind::Bumps);
    let mut a = Slice::at(route, from);
    for i in 1..=n {
        let s = if i == n {
            to
        } else {
            from + (to - from) * i as f32 / n as f32
        };
        let b = Slice::at(route, s);
        let (s0, s1) = if matches!(kind, Kind::Finish | Kind::Start) {
            (a.s - from, s - from)
        } else {
            (a.s, s)
        };
        mesh.strip(
            [a.side(-r), b.side(-r), b.side(r), a.side(r)],
            [a.normal, b.normal, b.normal, a.normal],
            [[-1., s0], [-1., s1], [1., s1], [1., s0]],
            surface,
        );
        if raised {
            for side in [-r, r] {
                let p = a.side(side);
                let q = b.side(side);
                mesh.quad(
                    [p, q, q.with_z(-0.02), p.with_z(-0.02)],
                    Paint::rgb(0x505867),
                );
            }
        }
        a = b;
    }
}

fn cone(m: &mut Mesh, center: Vec3, width: f32) {
    let f = width.clamp(0.65, 1.6) / 1.4;
    let p = |z| center + Z * (f * z);
    let color = Paint::rgb(0xff5316);
    m.block(
        p(0.009),
        X * 0.092 * f,
        Y * 0.092 * f,
        Z * 0.012 * f,
        Paint::rgb(0x1d2630),
    );
    m.block(p(0.024), X * 0.077 * f, Y * 0.077 * f, Z * 0.006 * f, color);
    for (bottom, top, white) in [
        (0.03, 0.12, false),
        (0.12, 0.16, true),
        (0.16, 0.2, false),
        (0.2, 0.235, true),
        (0.235, 0.29, false),
    ] {
        let radius = |z| f * (0.075 - 0.215 * z);
        m.taper(
            p(bottom),
            p(top),
            radius(bottom),
            radius(top),
            14,
            if white { Paint::rgb(0xfdfbf2) } else { color },
        );
    }
}

fn flag(m: &mut Mesh, p: Vec3, out: Vec3, along: Vec3, color: u32) {
    let steel = Paint::rgb(0x526276);
    let white = Paint::rgb(0xf5f8fb);
    m.block(p + Z * 0.03, X * 0.14, Y * 0.14, Z * 0.04, steel);
    m.taper(p, p + Z * 1.55, 0.018, 0.01, 10, white);
    m.block(
        p + Z * 1.08 + out * 0.18,
        along * 0.005,
        out * 0.18,
        Z * 0.46,
        Paint::rgb(color),
    );
    for h in [0.8, 0.94, 1.08] {
        let up = p + out * 0.18 + Z * h - along * 0.009;
        for sign in [-1., 1.] {
            let d = out * sign * 0.122;
            m.quad(
                [up, up + Z * 0.06, up + d - Z * 0.016, up + d - Z * 0.076],
                white,
            );
        }
    }
}

fn field(m: &mut Mesh, c: Vec3, h: Vec3) {
    // A training ground with room beyond the editable bounds. The surroundings
    // do not participate in the simulation, even for very large custom layouts.
    let grass = Paint::tinted(0x68984a, 1.);
    let concrete = Paint::rgb(0xcbd2d4);
    let dark = Paint::rgb(0x485f73);
    let rail = Paint::rgb(0xe8f0f2);
    let extent = h.x.max(h.y) + 1100.;
    let x = X * extent;
    let y = Y * extent;
    let p = c - Z * 0.018;
    m.quad([p - x - y, p + x - y, p + x + y, p - x + y], grass);
    for (side, along, offset, length) in [(Y, X, h.y, h.x), (X, Y, h.x, h.y)] {
        for dir in [-1., 1.] {
            let out = side * dir;
            let v = c + out * offset;
            let size = length + if side == Y { 5. } else { 0. };
            m.block(
                v + out * 2.5 - Z * 0.016,
                along * size,
                out * 2.5,
                Z * 0.012,
                Paint::rgb(0xb96548),
            );
            for lane in 0..=5 {
                m.block(
                    v + out * lane as f32 - Z * 0.002,
                    along * size,
                    out * 0.025,
                    Z * 0.001,
                    rail,
                );
            }
            let base = v + out * 5.5;
            m.block(
                base + Z * 0.27,
                along * (length + 5.5),
                out * 0.12,
                Z * 0.29,
                concrete,
            );
            for z in [0.62, 1.12] {
                m.block(
                    base + Z * z,
                    along * (length + 5.5),
                    out * 0.035,
                    Z * 0.03,
                    rail,
                );
            }
            let posts = (length * 0.75).ceil().min(100.) as i32;
            for j in -posts..=posts {
                let t = j as f32 / posts as f32;
                let pole = base + along * t * (length + 5.5);
                m.block(pole + Z * 0.83, X * 0.024, Y * 0.024, Z * 0.3, dark);
                if j % 3 == 0 {
                    tree(m, pole + out * (5. + (2. * t).sin() * 1.2), j);
                }
            }
            for t in [-0.78, 0.78] {
                let post = base + along * (length * t) + out * 0.5;
                m.taper(post, post + Z * 12., 0.14, 0.08, 8, dark);
                m.block(post + Z * 12., along * 1.5, out * 0.12, Z * 0.56, dark);
                for k in -3..=3 {
                    for z in [-0.25, 0.25] {
                        m.block(
                            post + Z * (12. + z) - out * 0.14 + along * 0.4 * k as f32,
                            along * 0.17,
                            out * 0.07,
                            Z * 0.19,
                            Paint::rgb(0xfffae3),
                        );
                    }
                }
            }
            // Compact campus buildings beyond the tree line.
            let n = (length / 15.).ceil().clamp(1., 5.) as i32;
            for j in -n..=n {
                let origin =
                    base + along * j as f32 * 26. + out * (28. + (j as f32 * 14.).sin() * 6.);
                let floors = 2 + (j * j + 1) % 4;
                let height = floors as f32 * 3.3;
                m.block(
                    origin + Z * height * 0.5,
                    along * 10.,
                    out * 6.,
                    Z * height * 0.5,
                    concrete,
                );
                m.block(origin + Z * height, along * 10.5, out * 6.5, Z * 0.3, dark);
                for floor in 0..floors {
                    let row = origin + Z * (1.8 + floor as f32 * 3.3) - out * 6.;
                    m.block(row, along * 9.6, out * 0.09, Z * 0.97, Paint::rgb(0x47718b));
                    for w in -4..=4 {
                        m.block(
                            row + along * 2. * w as f32,
                            along * 0.08,
                            out * 0.12,
                            Z * 1.,
                            rail,
                        );
                    }
                }
            }
        }
    }
}

fn tree(m: &mut Mesh, base: Vec3, seed: i32) {
    let k = (seed as f32 * 13.3).cos();
    let h = 4.6 + 1.2 * k;
    let p = base + Z * h;
    m.taper(base, p, 0.22, 0.11, 7, Paint::rgb(0x665039));
    for (z, r, r2, rgb) in [
        (-1.7, 0.84, 1.95, 0x376944),
        (-0.45, 1.95, 1.53, 0x4a8747),
        (0.8, 1.53, 0.15, 0x719e48),
    ] {
        m.taper(
            p + Z * z,
            p + Z * (z + 1.25),
            r * (1. + k * 0.18),
            r2 * (1. + k * 0.18),
            9,
            Paint::rgb(rgb),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_profiles_and_finite_meshes() {
        let mut seen = [false; 11];
        for json in [
            crate::COMPETITION,
            crate::EMPTY,
            crate::ROUND_TRIP,
            crate::DETOUR,
        ] {
            let route = Route::new(&serde_json::from_str(json).unwrap()).unwrap();
            let scene = Course::new(&route, 1.8).unwrap();
            assert!(scene.mesh.triangles() < 120000);
            for v in scene.mesh.vertices {
                seen[v.params[2] as usize] = true;
                assert!(Vec3::from_array(v.pos).is_finite());
                assert!(Vec3::from_array(v.normal).is_finite());
            }
        }
        assert!(seen.into_iter().all(|v| v));
    }
}

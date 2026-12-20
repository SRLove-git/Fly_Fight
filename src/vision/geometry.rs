use glam::{Vec3, Vec4};
use std::collections::BTreeMap;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
    pub uv: [f32; 2],
    // roughness, metalness, shader surface identifier, emissive strength
    pub params: [f32; 4],
    // Optional wheel pivot, +1 for front, -1 for rear
    pub axle: [f32; 4],
}

#[derive(Default)]
pub(super) struct Mesh {
    pub vertices: Vec<Vertex>,
    // Zero is the fallback white texel, all other ids are 1-based indices.
    pub batches: BTreeMap<usize, Vec<u32>>,
    pub images: Vec<image::RgbaImage>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Paint {
    pub color: Vec4,
    pub kind: f32,
}

impl Paint {
    pub fn rgb(rgb: u32) -> Self {
        Self::tinted(rgb, 0.)
    }
    pub fn tinted(rgb: u32, kind: f32) -> Self {
        let s = |k| (((rgb >> k) & 255u32) as f32 / 255.).powf(2.2);
        Self {
            color: Vec4::new(s(16), s(8), s(0), 1.),
            kind,
        }
    }
}

impl Mesh {
    pub fn triangles(&self) -> usize {
        self.batches.values().map(|i| i.len() / 3).sum()
    }
    pub fn quad(&mut self, pts: [Vec3; 4], paint: Paint) {
        let n = (pts[1] - pts[0]).cross(pts[2] - pts[0]).normalize_or_zero();
        self.strip(pts, [n; 4], [[0., 0.], [1., 0.], [1., 1.], [0., 1.]], paint);
    }

    pub fn strip(&mut self, pts: [Vec3; 4], normals: [Vec3; 4], uv: [[f32; 2]; 4], paint: Paint) {
        let i = self.vertices.len() as u32;
        for k in 0..4 {
            self.vertices.push(Vertex {
                pos: pts[k].to_array(),
                normal: normals[k].to_array(),
                color: paint.color.to_array(),
                uv: uv[k],
                params: [0.85, 0., paint.kind, 0.],
                axle: [0.; 4],
            });
        }
        self.batches
            .entry(0)
            .or_default()
            .extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    }

    /// Oriented box, each vector is a half-axis.
    pub fn block(&mut self, c: Vec3, a: Vec3, b: Vec3, z: Vec3, p: Paint) {
        for (x, y, h) in [(a, b, z), (b, z, a), (z, a, b)] {
            for s in [-1., 1.] {
                let q = c + h * s;
                let x = x * s;
                self.quad([q - x - y, q + x - y, q + x + y, q - x + y], p);
            }
        }
    }
    pub fn taper(&mut self, a: Vec3, b: Vec3, rb: f32, rt: f32, n: u32, p: Paint) {
        let axis = (b - a).normalize_or_zero();
        let u = axis.any_orthonormal_vector();
        let v = axis.cross(u);
        let slope = (rb - rt) / (b - a).length();
        let dir = |i| {
            let angle = std::f32::consts::TAU * (i as f32 / n as f32);
            u * angle.cos() + v * angle.sin()
        };
        for i in 0..n {
            let (l, r) = (dir(i), dir(i + 1));
            let norm = |d: Vec3| (d + axis * slope).normalize_or_zero();
            self.strip(
                [a + l * rb, a + r * rb, b + r * rt, b + l * rt],
                [norm(l), norm(r), norm(r), norm(l)],
                [[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                p,
            );
            if rt > 0.0 {
                self.quad([b, b + l * rt, b + r * rt, b], p);
            }
        }
    }
}

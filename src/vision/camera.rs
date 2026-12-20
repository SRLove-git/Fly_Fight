use crate::{feedback::Report, sim::Sample};
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::{io::Write, path::Path};

pub const RESOLUTIONS: [[u32; 2]; 5] = [
    [188, 120],
    [320, 240],
    [640, 480],
    [1280, 720],
    [1920, 1080],
];

/// Yaw is CCW from world east. A positive pitch points the nose up.
pub(super) fn attitude(yaw: f32, pitch: f32, roll: f32) -> Quat {
    Quat::from_rotation_z(yaw.to_radians())
        * Quat::from_rotation_y(-pitch.to_radians())
        * Quat::from_rotation_x(roll.to_radians())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: Vec3,
    pub orientation: Quat,
    pub yaw: f32,
    pub distance: f32,
    pub steering: f32,
    pub time_ms: u32,
}

impl Pose {
    pub fn simulated(s: &Sample, wheelbase: f32) -> Self {
        // Bicycle-model visual steering. Board feedback never controls the simulation.
        let steering = if s.speed.abs() > 0.05 {
            (wheelbase * s.yaw_rate.to_radians() / s.speed)
                .atan()
                .clamp(-0.73, 0.73)
        } else {
            0.
        };
        Self {
            position: Vec3::new(s.x, s.y, s.z),
            orientation: attitude(s.yaw, s.pitch, s.roll),
            yaw: s.yaw,
            distance: s.distance,
            steering,
            time_ms: s.time_ms,
        }
    }
    pub fn reported(r: &Report, distance: f32) -> Option<Self> {
        let [x, y] = r.position?;
        let yaw = r.yaw?;
        Some(Self {
            position: Vec3::new(x, y, r.z.unwrap_or(0.)),
            orientation: attitude(yaw, r.pitch.unwrap_or(0.), r.roll.unwrap_or(0.)),
            yaw,
            distance,
            steering: r.steer.unwrap_or(0.).to_radians(),
            time_ms: r.time_ms,
        })
    }
    pub fn body(self) -> Mat4 {
        Mat4::from_rotation_translation(self.orientation, self.position)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mount {
    pub forward: f32,
    pub left: f32,
    pub height: f32,
    pub yaw_deg: f32,
    /// Down is positive in the installation controls.
    pub down_deg: f32,
    pub roll_deg: f32,
    pub horizontal_fov: f32,
}
impl Default for Mount {
    fn default() -> Self {
        Self {
            forward: 0.1621,
            left: 0.,
            height: 0.1463,
            yaw_deg: 0.,
            down_deg: 12.,
            roll_deg: 0.,
            horizontal_fov: 90.,
        }
    }
}
impl Mount {
    pub fn validate(&self) -> Result<(), String> {
        for (v, lo, hi) in [
            (self.forward, -3., 3.),
            (self.left, -3., 3.),
            (self.height, 0.005, 3.),
            (self.yaw_deg, -180., 180.),
            (self.down_deg, -89., 89.),
            (self.roll_deg, -180., 180.),
            (self.horizontal_fov, 20., 155.),
        ] {
            if !(lo..=hi).contains(&v) {
                return Err("镜头位置、角度或视场角超出范围".into());
            }
        }
        Ok(())
    }

    pub(crate) fn from_gltf(transform: Mat4, hfov: f32) -> Option<Self> {
        // glTF cameras look along their local -Z, with +Y up.
        let dir = transform.transform_vector3(-Vec3::Z).try_normalize()?;
        let up = transform.transform_vector3(Vec3::Y).try_normalize()?;
        let pos = transform.transform_point3(Vec3::ZERO);
        let yaw = dir.y.atan2(dir.x).to_degrees();
        let pitch = dir.z.clamp(-1., 1.).asin().to_degrees();
        let up0 = attitude(yaw, pitch, 0.) * Vec3::Z;
        let roll = dir.dot(up0.cross(up)).atan2(up.dot(up0)).to_degrees();
        let m = Self {
            forward: pos.x,
            left: pos.y,
            height: pos.z,
            yaw_deg: yaw,
            down_deg: -pitch,
            roll_deg: roll,
            horizontal_fov: hfov,
        };
        m.validate().ok().map(|_| m)
    }

    pub fn lens(&self, pose: Pose) -> Viewpoint {
        let origin =
            pose.position + pose.orientation * Vec3::new(self.forward, self.left, self.height);
        let r = pose.orientation * attitude(self.yaw_deg, -self.down_deg, self.roll_deg);
        Viewpoint {
            origin,
            direction: r * Vec3::X,
            up: r * Vec3::Z,
            horizontal_fov: self.horizontal_fov,
            near: 0.005,
            far: 600.,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ColorMode {
    #[default]
    Rgb,
    Gray,
    Binary,
}

impl ColorMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rgb => "彩色",
            Self::Gray => "灰度",
            Self::Binary => "二值化",
        }
    }
    pub fn channels(self) -> u32 {
        if self == Self::Rgb { 3 } else { 1 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub mount: Mount,
    pub resolution: [u32; 2],
    pub color: ColorMode,
    pub threshold: u8,
    pub exposure_ev: f32,
    pub distortion: f32,
    pub noise: f32,
    pub show_body: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            mount: Mount::default(),
            resolution: RESOLUTIONS[2],
            color: ColorMode::Rgb,
            threshold: 128,
            exposure_ev: 0.,
            distortion: 0.,
            noise: 0.,
            show_body: true,
        }
    }
}
impl Camera {
    pub fn validate(&self) -> Result<(), String> {
        self.mount.validate()?;
        let [w, h] = self.resolution;
        if !(16..=1920).contains(&w) || !(16..=1080).contains(&h) {
            return Err("分辨率超出 16×16 至 1920×1080 的范围".into());
        }
        if !(-3.0..=3.0).contains(&self.exposure_ev)
            || !(-0.4..=0.4).contains(&self.distortion)
            || !(0.0..=50.0).contains(&self.noise)
        {
            return Err("曝光、畸变或噪声设置无效".into());
        }
        Ok(())
    }
    pub fn focal_pixels(&self) -> f32 {
        self.resolution[0] as f32 * 0.5 / (0.5 * self.mount.horizontal_fov.to_radians()).tan()
    }
    pub fn vertical_fov(&self) -> f32 {
        2.0 * (0.5 * self.resolution[1] as f32 / self.focal_pixels())
            .atan()
            .to_degrees()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewpoint {
    pub origin: Vec3,
    pub direction: Vec3,
    pub up: Vec3,
    pub horizontal_fov: f32,
    pub near: f32,
    pub far: f32,
}
impl Viewpoint {
    pub fn orbit(focus: Vec3, heading: f32, elevation: f32, distance: f32) -> Self {
        let rot = attitude(heading, -elevation, 0.);
        let direction = rot * Vec3::X;
        Self {
            origin: focus - direction * distance,
            direction,
            up: rot * Vec3::Z,
            horizontal_fov: 58.,
            near: (distance * 0.007).clamp(0.008, 2.),
            far: (distance + 900.).max(1000.),
        }
    }
    pub fn matrix(&self, aspect: f32) -> Mat4 {
        let fovy = 2. * ((self.horizontal_fov.to_radians() * 0.5).tan() / aspect).atan();
        Mat4::perspective_rh(fovy, aspect, self.near, self.far)
            * Mat4::look_to_rh(self.origin, self.direction, self.up)
    }
}

/// Rows are top-to-bottom, with no GPU row padding or UI overlays.
pub struct CameraFrame {
    pub resolution: [u32; 2],
    pub color: ColorMode,
    pub bytes: Vec<u8>,
}

impl CameraFrame {
    fn validate(&self) -> Result<(), String> {
        let [w, h] = self.resolution;
        let expected = u64::from(w)
            .checked_mul(u64::from(h))
            .and_then(|px| px.checked_mul(u64::from(self.color.channels())));
        if w == 0 || h == 0 || Some(self.bytes.len() as u64) != expected {
            return Err("图像数据长度不匹配".into());
        }
        Ok(())
    }

    pub fn write_png(&self, dest: impl Write) -> Result<(), String> {
        use image::{ExtendedColorType as Pixel, ImageEncoder};
        self.validate()?;
        let [w, h] = self.resolution;
        let mode = if self.color == ColorMode::Rgb {
            Pixel::Rgb8
        } else {
            Pixel::L8
        };
        image::codecs::png::PngEncoder::new(dest)
            .write_image(&self.bytes, w, h, mode)
            .map_err(|e| e.to_string())
    }

    /// A standalone C99 fixture, for feeding a camera algorithm without a live sensor.
    pub fn write_header(&self, mut dest: impl Write) -> std::io::Result<()> {
        self.validate().map_err(std::io::Error::other)?;
        let [w, h] = self.resolution;
        let channels = self.color.channels();
        writeln!(
            dest,
            "/* Fly Fight synthetic frame. Top-left origin, packed rows. */"
        )?;
        writeln!(
            dest,
            "#ifndef FF_CAMERA_FRAME_H\n#define FF_CAMERA_FRAME_H\n#include <stdint.h>"
        )?;
        writeln!(
            dest,
            "#define FF_CAMERA_WIDTH {w}u\n#define FF_CAMERA_HEIGHT {h}u"
        )?;
        writeln!(dest, "#define FF_CAMERA_CHANNELS {channels}u")?;
        writeln!(
            dest,
            "#define FF_CAMERA_BINARY {}u",
            u8::from(self.color == ColorMode::Binary)
        )?;
        writeln!(
            dest,
            "#define FF_CAMERA_STRIDE (FF_CAMERA_WIDTH * FF_CAMERA_CHANNELS)"
        )?;
        writeln!(
            dest,
            "static const uint8_t ff_camera_pixels[FF_CAMERA_HEIGHT][FF_CAMERA_STRIDE] = {{"
        )?;
        for row in self.bytes.chunks_exact(w as usize * channels as usize) {
            writeln!(dest, "    {{")?;
            for line in row.chunks(20) {
                write!(dest, "        ")?;
                for b in line {
                    write!(dest, "{b},")?;
                }
                writeln!(dest)?;
            }
            writeln!(dest, "    }},")?;
        }
        writeln!(dest, "}};\n#endif")
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "png" | "raw" | "h") {
            return Err("仅支持 PNG、RAW 或 .h 图像".into());
        }
        let mut file =
            std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| e.to_string())?);
        match ext.as_str() {
            "raw" => file.write_all(&self.bytes).map_err(|e| e.to_string())?,
            "h" => self.write_header(&mut file).map_err(|e| e.to_string())?,
            _ => self.write_png(&mut file)?,
        }
        file.flush().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn right_handed_projection_matches_intrinsics_and_car_pose() {
        let c = Camera::default();
        assert!((c.focal_pixels() - 320.).abs() < 0.01);
        assert!((c.vertical_fov() - 73.74).abs() < 0.01);
        let pose = Pose {
            position: Vec3::new(4., 7., 1.),
            orientation: attitude(90., 12., 0.),
            yaw: 90.,
            steering: 0.,
            distance: 0.,
            time_ms: 0,
        };
        let view = c.mount.lens(pose);
        assert!(view.direction.abs_diff_eq(Vec3::Y, 1e-5));
        assert!(view.origin.z > 1.14);
        let m = view.matrix(4. / 3.);
        let center = m.project_point3(view.origin + Vec3::Y);
        assert!(center.x.abs() < 1e-4 && center.y.abs() < 1e-4);
        let right = m.project_point3(view.origin + Vec3::Y + Vec3::X);
        assert!((right.x - 1.).abs() < 1e-4);
    }
    #[test]
    fn invalid_camera_values_do_not_reach_the_renderer() {
        let mut c = Camera {
            resolution: [0, 100],
            ..Default::default()
        };
        assert!(c.validate().is_err());
        c.resolution = [188, 120];
        c.mount.horizontal_fov = 180.;
        assert!(c.validate().is_err());
        c.mount = Mount::default();
        c.noise = f32::NAN;
        assert!(c.validate().is_err());
    }
}

//! Metric off-screen rendering shared by the interactive and batch camera tools.
//! Coordinates: world east/north/up, vehicle forward/left/up, distances in metres.
mod camera;
mod geometry;
mod gpu;
mod model;
mod pipeline;
mod track;

pub use camera::{Camera, CameraFrame, ColorMode, Mount, Pose, RESOLUTIONS, Viewpoint};
pub use gpu::{Renderer, Target};
pub use model::{Alignment, Model, ModelInfo, find_blender};
pub use track::Course;

/// Portable JSON calibration. Executables and model paths stay out of this file.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u32,
    pub alignment: Alignment,
    pub camera: Camera,
    pub lane_width: f32,
    pub guide_line: bool,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            version: 1,
            alignment: Alignment::default(),
            camera: Camera::default(),
            lane_width: 1.8,
            guide_line: false,
        }
    }
}
impl Profile {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err("仅支持版本 1 的相机与车模参数".into());
        }
        if !(0.4..=8.).contains(&self.lane_width) {
            return Err("路宽应为 0.4 到 8 米".into());
        }
        self.alignment.validate()?;
        self.camera.validate()
    }
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(65537).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        if bytes.len() > 65536 {
            return Err("参数文件超过 64 KiB".into());
        }
        let profile: Self = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        profile.validate()?;
        Ok(profile)
    }
    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        self.validate()?;
        std::fs::write(
            path,
            serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())
    }
    pub fn wheelbase(&self, model: &ModelInfo) -> f32 {
        model
            .axles(self.alignment)
            .map_or(0.587 * self.alignment.length, |axes| axes[0])
    }
}

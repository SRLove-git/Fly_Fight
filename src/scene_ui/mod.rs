//! Desktop 3D view. GPU resources live here, separate from the UART worker.
mod controls;
mod viewport;

use crate::{
    review::Screen,
    runtime::{Mode, View},
    theme::*,
};
use eframe::{egui::*, egui_wgpu::RenderState};
use fly_fight::{
    sim::{Route, Sample},
    vision::{Course, Model, Pose, Profile, Renderer, Target},
};
use glam::Vec3;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum ViewMode {
    #[default]
    Chase,
    Orbit,
    Overview,
    Sensor,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Page {
    #[default]
    Car,
    Camera,
}

struct Framebuffer {
    id: TextureId,
    target: Target,
}

impl Framebuffer {
    fn prepare<'a>(
        slot: &'a mut Option<Self>,
        rs: &RenderState,
        renderer: &Renderer,
        size: [u32; 2],
    ) -> Result<&'a mut Self, String> {
        if slot.as_ref().is_none_or(|t| t.target.resolution() != size) {
            let target = renderer.target(size)?;
            let filter = if size[1] <= 240 {
                wgpu::FilterMode::Nearest
            } else {
                wgpu::FilterMode::Linear
            };
            let mut painter = rs.renderer.write();
            let id = if let Some(old) = slot {
                painter.update_egui_texture_from_wgpu_texture(
                    &rs.device,
                    &target.view,
                    filter,
                    old.id,
                );
                old.id
            } else {
                painter.register_native_texture(&rs.device, &target.view, filter)
            };
            *slot = Some(Self { id, target });
        }
        Ok(slot.as_mut().unwrap())
    }
}

struct Display {
    rs: RenderState,
    renderer: Renderer,
    camera: Option<Framebuffer>,
    outside: Option<Framebuffer>,
    route: Arc<Route>,
    width: f32,
    center: Vec3,
    size: Vec3,
}

impl Display {
    fn new(rs: &RenderState, route: &Arc<Route>, width: f32) -> Result<Self, String> {
        let course = Course::new(route, width)?;
        let renderer = Renderer::new(
            rs.device.clone(),
            rs.queue.clone(),
            &course,
            &Model::builtin(),
        )?;
        Ok(Self {
            rs: rs.clone(),
            renderer,
            camera: None,
            outside: None,
            route: route.clone(),
            width,
            center: course.center,
            size: course.size,
        })
    }
    fn track(&mut self, route: &Arc<Route>, width: f32) -> Result<bool, String> {
        if Arc::ptr_eq(route, &self.route) && self.width == width {
            return Ok(false);
        }
        let course = Course::new(route, width)?;
        self.renderer.set_course(&course)?;
        self.route = route.clone();
        self.center = course.center;
        self.size = course.size;
        self.width = width;
        Ok(true)
    }
    fn sensor(&mut self, pose: Pose, profile: Profile) -> Result<TextureId, String> {
        let frame = Framebuffer::prepare(
            &mut self.camera,
            &self.rs,
            &self.renderer,
            profile.camera.resolution,
        )?;
        self.renderer
            .render(&mut frame.target, Some(pose), profile, None)?;
        Ok(frame.id)
    }

    fn scene(
        &mut self,
        pose: Option<Pose>,
        profile: Profile,
        view: fly_fight::vision::Viewpoint,
        size: [u32; 2],
    ) -> Result<TextureId, String> {
        let frame = Framebuffer::prepare(&mut self.outside, &self.rs, &self.renderer, size)?;
        self.renderer
            .render(&mut frame.target, pose, profile, Some(view))?;
        Ok(frame.id)
    }
}

struct Import {
    result: mpsc::Receiver<Result<Model, String>>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Import {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Default)]
struct Feed {
    sample: Option<Sample>,
    pose: Option<Pose>,
    texture: Option<TextureId>,
    alternate: Option<TextureId>,
    historical: bool,
    incomplete: bool,
}

impl Feed {
    fn from_view(v: &View, s: &Screen, wheelbase: f32) -> Self {
        if v.mode == Mode::Bench {
            let input = s.current.filter(|_| s.pinned).and_then(|r| r.stimulus);
            let sample = input.map_or(v.sample, |r| r.sample);
            Self {
                sample: Some(sample),
                pose: Some(Pose::simulated(&sample, wheelbase)),
                historical: input.is_some(),
                ..Self::default()
            }
        } else {
            let report = s.current.map(|r| r.report);
            let distance = s
                .trail
                .windows(2)
                .filter_map(|p| {
                    let (a, b) = (p[0]?, p[1]?);
                    Some((a[0] - b[0]).hypot(a[1] - b[1]))
                })
                .sum();
            Self {
                pose: report.and_then(|r| Pose::reported(&r, distance)),
                incomplete: report
                    .is_some_and(|r| r.pitch.is_none() || r.roll.is_none() || r.z.is_none()),
                ..Self::default()
            }
        }
    }
}

#[derive(Default)]
pub struct SceneUi {
    pub enabled: bool,
    pub view: ViewMode,
    profile: Profile,
    display: Option<Display>,
    page: Page,
    feed: Feed,
    orbit: viewport::Orbit,
    blender: Option<PathBuf>,
    import: Option<Import>,
    fatal: Option<String>,
    message: Option<(String, bool)>,
    builtin: bool,
    probe: Option<viewport::Probe>,
}

impl SceneUi {
    pub fn prepare(&mut self, frame: &eframe::Frame, route: &Arc<Route>, v: &View, s: &Screen) {
        self.feed = Feed::default();
        if self.fatal.is_some() {
            return;
        }
        if let Err(err) = self.sync(frame, route, v, s) {
            self.fatal = Some(err);
        }
    }
    fn sync(
        &mut self,
        frame: &eframe::Frame,
        route: &Arc<Route>,
        v: &View,
        s: &Screen,
    ) -> Result<(), String> {
        if self.display.is_none() {
            let rs = frame
                .wgpu_render_state()
                .ok_or("3D 需要 wgpu 渲染。请使用默认启动方式或切回 2D。")?;
            self.display = Some(Display::new(rs, route, self.profile.lane_width)?);
            self.builtin = true;
        }
        self.poll_import();
        let d = self.display.as_mut().unwrap();
        if d.track(route, self.profile.lane_width)? {
            self.orbit = viewport::Orbit::default();
        }
        self.feed = Feed::from_view(v, s, self.profile.wheelbase(d.renderer.info()));
        if let Some(pose) = self.feed.pose {
            self.feed.texture = Some(d.sensor(pose, self.profile)?);
            if v.mode == Mode::Bench && self.view == ViewMode::Sensor {
                let length = self.profile.alignment.length;
                let view = fly_fight::vision::Viewpoint::orbit(
                    pose.position + Vec3::Z * length * 0.28,
                    pose.yaw + 27.,
                    19.,
                    length * 1.82,
                );
                self.feed.alternate = Some(d.scene(Some(pose), self.profile, view, [400, 300])?);
            }
        }
        Ok(())
    }

    fn start_import(&mut self, path: PathBuf, ctx: &Context) {
        let blender = self.blender.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let ctx = ctx.clone();
        let (tx, result) = mpsc::channel();
        std::thread::spawn(move || {
            let model = Model::load_cancelable(&path, blender.as_deref(), &stop);
            let _ = tx.send(model);
            ctx.request_repaint();
        });
        self.import = Some(Import { result, cancel });
        self.message = None;
    }

    fn poll_import(&mut self) {
        let Some(task) = &self.import else { return };
        let result = match task.result.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("车模导入意外中止".into()),
        };
        self.import = None;
        self.install(result, false);
    }

    fn install(&mut self, result: Result<Model, String>, builtin: bool) {
        let Some(d) = &mut self.display else { return };
        let result = result.and_then(|model| {
            d.renderer.set_model(&model)?;
            let a = if builtin {
                Default::default()
            } else {
                model.info.recommended()
            };
            self.profile.alignment = a;
            let camera = model.info.mount(a);
            self.profile.camera.mount = camera.unwrap_or_default();
            self.orbit = viewport::Orbit::default();
            self.builtin = builtin;
            Ok(if camera.is_some() {
                "车模和 FF_Camera 已载入".into()
            } else {
                "已载入车模，镜头使用默认安装位".into()
            })
        });
        self.notify(result);
    }
    fn notify(&mut self, r: Result<String, String>) {
        self.message = Some(match r {
            Ok(text) => (text, true),
            Err(text) => (text, false),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{editor::Editor, review::Review, runtime::Runtime};
    use fly_fight::monitor::Stimulus;

    #[test]
    fn recovery_requires_board_position_and_heading() {
        let e = Editor::new();
        let rt = Runtime::new(e.route, 10.);
        let mut v = rt.view();
        v.mode = Mode::Field;
        let mut review = Review::default();
        review.demo();
        review.pin(416);
        let mut s = review.screen(&v);
        let pose = Feed::from_view(&v, &s, 0.22).pose.unwrap();
        assert!(pose.position.z > 0.2);
        s.current.as_mut().unwrap().report.pitch = None;
        let feed = Feed::from_view(&v, &s, 0.22);
        assert!(feed.pose.is_some() && feed.incomplete);
        s.current.as_mut().unwrap().report.yaw = None;
        assert!(Feed::from_view(&v, &s, 0.22).pose.is_none());
        review.pin(710);
        assert!(Feed::from_view(&v, &review.screen(&v), 0.22).pose.is_none());
    }

    #[test]
    fn pinned_bench_camera_uses_matched_input_and_clears_on_release() {
        let e = Editor::new();
        let rt = Runtime::new(e.route.clone(), 10.);
        let v = rt.view();
        let mut review = Review::default();
        review.demo();
        review.pin(400);
        let mut s = review.screen(&v);
        s.pinned = true;
        let mut sample = v.sample;
        sample.time_ms = 10;
        sample.x += 0.4;
        s.current.as_mut().unwrap().stimulus = Some(Stimulus {
            sample,
            latency_ms: 22,
        });
        let selected = Feed::from_view(&v, &s, 0.22);
        assert!(selected.historical);
        assert_eq!(selected.pose.unwrap().time_ms, 10);
        s.pinned = false;
        let current = Feed::from_view(&v, &s, 0.22);
        assert_eq!(current.sample.unwrap(), v.sample);
        assert!(!current.historical);
    }
}

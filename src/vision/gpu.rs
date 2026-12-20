//! A single wgpu renderer for the desktop viewport and the off-screen capture tool.
use super::{
    CameraFrame, ColorMode, Course, Model, ModelInfo, Pose, Profile, Viewpoint,
    geometry::Mesh,
    pipeline::{DEPTH, OUTPUT, Pipelines, SAMPLES, pair},
};
use glam::{Mat4, Vec3, vec3};
use wgpu::{
    util::{BufferInitDescriptor, DeviceExt},
    *,
};

const LIGHT_SIZE: u32 = 2048;
type Matrix = [[f32; 4]; 4];
type Vector = [f32; 4];

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    projection: Matrix,
    body: Matrix,
    align: Matrix,
    light: Matrix,
    eye: Vector,
    right: Vector,
    up: Vector,
    forward: Vector,
    sun: Vector,
    wheels: Vector,
    options: Vector,
    sensor: Vector,
    optics: Vector,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct FrameKey {
    pose: Option<Pose>,
    outside: Option<Viewpoint>,
    profile: Profile,
    revision: u64,
}

/// A reusable colour/depth attachment set. No CPU readback during normal playback.
pub struct Target {
    pub view: TextureView,
    texture: Texture,
    msaa: TextureView,
    depth: TextureView,
    resolved: TextureView,
    source: BindGroup,
    key: Option<FrameKey>,
}

impl Target {
    pub fn resolution(&self) -> [u32; 2] {
        [self.texture.width(), self.texture.height()]
    }
    pub fn color(&self) -> ColorMode {
        self.key
            .filter(|k| k.outside.is_none())
            .map_or(ColorMode::Rgb, |k| k.profile.camera.color)
    }
}

fn texture(
    device: &Device,
    [width, height]: [u32; 2],
    fmt: TextureFormat,
    sample_count: u32,
    usage: TextureUsages,
    label: &'static str,
) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: Some(label),
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: TextureDimension::D2,
        format: fmt,
        usage: TextureUsages::RENDER_ATTACHMENT | usage,
        view_formats: &[],
    })
}

struct Batch {
    indices: Buffer,
    count: u32,
    material: BindGroup,
}

struct Object {
    vertices: Buffer,
    batches: Vec<Batch>,
}
impl Object {
    fn new(
        device: &Device,
        queue: &Queue,
        pipelines: &Pipelines,
        mesh: &Mesh,
    ) -> Result<Self, String> {
        let limits = device.limits();
        let vertices = bytemuck::cast_slice(&mesh.vertices);
        if vertices.len() as u64 > limits.max_buffer_size {
            return Err("网格超出了当前 GPU 的缓冲区大小限制".into());
        }
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("material sampler"),
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let vertices = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("world vertices"),
            usage: BufferUsages::VERTEX,
            contents: vertices,
        });
        let mut batches = Vec::new();
        for (&i, indices) in &mesh.batches {
            if indices.is_empty() {
                continue;
            }
            let (width, height, data) = if i == 0 {
                (1, 1, &[255u8; 4][..])
            } else {
                let img = mesh.images.get(i - 1).ok_or("车模缺失贴图")?;
                (img.width(), img.height(), img.as_raw().as_slice())
            };
            if width.max(height) > limits.max_texture_dimension_2d {
                return Err("纹理尺寸超过显卡限制".into());
            }
            let tex = device.create_texture_with_data(
                queue,
                &TextureDescriptor {
                    label: Some("material"),
                    size: Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: TextureFormat::Rgba8UnormSrgb,
                    usage: TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                util::TextureDataOrder::LayerMajor,
                data,
            );
            let material = pair(
                device,
                &pipelines.texture,
                &tex.create_view(&Default::default()),
                &sampler,
            );
            batches.push(Batch {
                count: indices.len() as u32,
                material,
                indices: device.create_buffer_init(&BufferInitDescriptor {
                    label: Some("surface indices"),
                    usage: BufferUsages::INDEX,
                    contents: bytemuck::cast_slice(indices),
                }),
            });
        }
        Ok(Self { vertices, batches })
    }

    fn draw(&self, pass: &mut RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        for batch in &self.batches {
            pass.set_index_buffer(batch.indices.slice(..), IndexFormat::Uint32);
            pass.set_bind_group(1, &batch.material, &[]);
            pass.draw_indexed(0..batch.count, 0, 0..1);
        }
    }
}

pub struct Renderer {
    device: Device,
    queue: Queue,
    pipelines: Pipelines,
    uniforms: Buffer,
    globals: BindGroup,
    depth: TextureView,
    shadow: BindGroup,
    course: Object,
    vehicle: Object,
    info: ModelInfo,
    width: f32,
    center: Vec3,
    revision: u64,
    shadow_key: Option<(Option<Pose>, super::Alignment, u64)>,
}

fn checked<T>(device: &Device, create: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let oom = device.push_error_scope(ErrorFilter::OutOfMemory);
    let scope = device.push_error_scope(ErrorFilter::Validation);
    let item = create();
    let validation = pollster::block_on(scope.pop());
    let memory = pollster::block_on(oom.pop());
    if let Some(error) = validation.or(memory) {
        return Err(format!("GPU 初始化失败 · {error}"));
    }
    item
}

impl Renderer {
    pub fn headless(course: &Course, model: &Model) -> Result<Self, String> {
        let instance = Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| format!("无法创建 3D 适配器 · {e}"))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&DeviceDescriptor::default()))
                .map_err(|e| e.to_string())?;
        Self::new(device, queue, course, model)
    }

    pub fn new(
        device: Device,
        queue: Queue,
        course: &Course,
        model: &Model,
    ) -> Result<Self, String> {
        checked(&device.clone(), || {
            let pipelines = Pipelines::new(&device);
            let uniforms = device.create_buffer(&BufferDescriptor {
                label: Some("view parameters"),
                size: size_of::<Uniforms>() as u64,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let globals = device.create_bind_group(&BindGroupDescriptor {
                label: Some("globals"),
                layout: &pipelines.globals,
                entries: &[BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                }],
            });
            let depth = texture(
                &device,
                [LIGHT_SIZE; 2],
                DEPTH,
                1,
                TextureUsages::TEXTURE_BINDING,
                "sun shadow map",
            )
            .create_view(&Default::default());
            let sampler = device.create_sampler(&SamplerDescriptor {
                compare: Some(CompareFunction::LessEqual),
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            });
            let shadow = pair(&device, &pipelines.shadow, &depth, &sampler);
            let vehicle = Object::new(&device, &queue, &pipelines, &model.mesh)?;
            let road = Object::new(&device, &queue, &pipelines, &course.mesh)?;
            Ok(Self {
                device,
                queue,
                pipelines,
                uniforms,
                globals,
                depth,
                shadow,
                course: road,
                vehicle,
                info: model.info.clone(),
                width: course.width,
                center: course.center,
                revision: 0,
                shadow_key: None,
            })
        })
    }

    pub fn info(&self) -> &ModelInfo {
        &self.info
    }
    pub fn set_model(&mut self, model: &Model) -> Result<(), String> {
        self.vehicle = checked(&self.device, || {
            Object::new(&self.device, &self.queue, &self.pipelines, &model.mesh)
        })?;
        self.info = model.info.clone();
        self.revision += 1;
        Ok(())
    }
    pub fn set_course(&mut self, course: &Course) -> Result<(), String> {
        self.course = checked(&self.device, || {
            Object::new(&self.device, &self.queue, &self.pipelines, &course.mesh)
        })?;
        self.width = course.width;
        self.center = course.center;
        self.revision += 1;
        Ok(())
    }

    pub fn target(&self, size: [u32; 2]) -> Result<Target, String> {
        let device = &self.device;
        if size.contains(&0)
            || size.into_iter().max().unwrap() > device.limits().max_texture_dimension_2d.min(2560)
        {
            return Err("渲染目标尺寸超出范围".into());
        }
        checked(device, || {
            let make = |fmt, samples, other, name| texture(device, size, fmt, samples, other, name);
            let texture = make(
                OUTPUT,
                1,
                TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
                "final image",
            );
            let view = texture.create_view(&Default::default());
            let msaa = make(OUTPUT, SAMPLES, TextureUsages::empty(), "MSAA")
                .create_view(&Default::default());
            let depth = make(DEPTH, SAMPLES, TextureUsages::empty(), "depth")
                .create_view(&Default::default());
            let resolved = make(OUTPUT, 1, TextureUsages::TEXTURE_BINDING, "lens input")
                .create_view(&Default::default());
            let sampler = device.create_sampler(&SamplerDescriptor {
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            });
            let source = pair(device, &self.pipelines.texture, &resolved, &sampler);
            Ok(Target {
                texture,
                view,
                msaa,
                depth,
                resolved,
                source,
                key: None,
            })
        })
    }

    /// With no exterior viewpoint, use the calibrated onboard camera at its native size.
    pub fn render(
        &mut self,
        target: &mut Target,
        pose: Option<Pose>,
        profile: Profile,
        outside: Option<Viewpoint>,
    ) -> Result<(), String> {
        profile.validate()?;
        let key = FrameKey {
            pose,
            outside,
            profile,
            revision: self.revision,
        };
        if target.key == Some(key) {
            return Ok(());
        }
        let [w, h] = target.resolution();
        let camera = profile.camera;
        let view = if let Some(view) = outside {
            view
        } else {
            if target.resolution() != camera.resolution {
                return Err("车载镜头的渲染尺寸与设定不符".into());
            }
            camera.mount.lens(pose.ok_or("没有有效车身位姿")?)
        };
        let align = profile.alignment;
        let body = pose.map_or(Mat4::from_translation(self.center), Pose::body);
        let center = body.w_axis.truncate();
        let sun = vec3(-0.48, -0.56, 0.78).normalize();
        let light = Mat4::orthographic_rh(-4., 4., -4., 4., 0.1, 40.)
            * Mat4::look_at_rh(center + sun * 20., center, Vec3::Z);
        let aspect = w as f32 / h as f32;
        let tan = (view.horizontal_fov.to_radians() * 0.5).tan();
        let right = view.direction.cross(view.up).normalize();
        let params = Uniforms {
            projection: view.matrix(aspect).to_cols_array_2d(),
            body: body.to_cols_array_2d(),
            align: self.info.align(align).to_cols_array_2d(),
            light: light.to_cols_array_2d(),
            eye: view
                .origin
                .extend(if pose.is_some() { align.length } else { 0. })
                .to_array(),
            right: (right * tan).extend(0.).to_array(),
            up: (view.up * tan / aspect).extend(0.).to_array(),
            forward: view.direction.extend(0.).to_array(),
            sun: sun.extend(0.).to_array(),
            wheels: [
                pose.map_or(0., |p| p.distance),
                pose.map_or(0., |p| p.steering),
                align.wheelbase_adjust * 0.5,
                align.track_adjust * 0.5,
            ],
            options: [
                f32::from(align.show_kit),
                f32::from(profile.guide_line),
                self.width,
                align.lift,
            ],
            sensor: [
                match camera.color {
                    ColorMode::Rgb => 0.,
                    ColorMode::Gray => 1.,
                    ColorMode::Binary => 2.,
                },
                f32::from(camera.threshold) / 255.,
                camera.exposure_ev,
                camera.distortion,
            ],
            optics: [
                camera.noise / 255.,
                pose.map_or(0., |p| (p.time_ms % 100000) as f32),
                aspect,
                0.,
            ],
        };
        self.queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&params));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let shadow_key = (pose, align, self.revision);
        if self.shadow_key != Some(shadow_key) {
            self.draw_shadow(&mut encoder, pose.is_some());
            self.shadow_key = Some(shadow_key);
        }
        let onboard = outside.is_none();
        self.draw_world(
            &mut encoder,
            target,
            pose.is_some() && (!onboard || camera.show_body),
            onboard,
        );
        if onboard {
            self.apply_sensor(&mut encoder, target);
        }
        self.queue.submit([encoder.finish()]);
        target.key = Some(key);
        Ok(())
    }

    fn draw_shadow(&self, encoder: &mut CommandEncoder, visible: bool) {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("directional light"),
            color_attachments: &[],
            depth_stencil_attachment: Some(depth_attachment(&self.depth, StoreOp::Store)),
            ..Default::default()
        });
        pass.set_pipeline(&self.pipelines.light);
        pass.set_bind_group(0, &self.globals, &[]);
        self.course.draw(&mut pass);
        if visible {
            self.vehicle.draw(&mut pass);
        }
    }

    fn draw_world(
        &self,
        encoder: &mut CommandEncoder,
        target: &Target,
        visible: bool,
        onboard: bool,
    ) {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("scene"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &target.msaa,
                depth_slice: None,
                resolve_target: Some(if onboard {
                    &target.resolved
                } else {
                    &target.view
                }),
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(depth_attachment(&target.depth, StoreOp::Discard)),
            ..Default::default()
        });
        pass.set_pipeline(&self.pipelines.sky);
        pass.set_bind_group(0, &self.globals, &[]);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&self.pipelines.surface);
        pass.set_bind_group(2, &self.shadow, &[]);
        self.course.draw(&mut pass);
        if visible {
            self.vehicle.draw(&mut pass);
        }
    }

    fn apply_sensor(&self, encoder: &mut CommandEncoder, target: &Target) {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("camera sensor"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &target.view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipelines.sensor);
        pass.set_bind_group(0, &self.globals, &[]);
        pass.set_bind_group(1, &target.source, &[]);
        pass.draw(0..3, 0..1);
    }

    pub fn read(&self, target: &Target) -> Result<CameraFrame, String> {
        if target.key.is_none() {
            return Err("画面尚未渲染".into());
        }
        let [w, h] = target.resolution();
        let color = target.color();
        let pitch = (4 * w).div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&BufferDescriptor {
            label: Some("camera readback"),
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            size: u64::from(pitch) * u64::from(h),
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.texture.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buffer,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(pitch),
                    rows_per_image: None,
                },
            },
            target.texture.size(),
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        let slice = buffer.slice(..);
        slice.map_async(MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device
            .poll(PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
        let mut bytes = Vec::with_capacity((color.channels() * w * h) as usize);
        for row in data.chunks_exact(pitch as usize) {
            for pixel in row[..(4 * w) as usize].as_chunks::<4>().0 {
                bytes.extend_from_slice(&pixel[..color.channels() as usize]);
            }
        }
        drop(data);
        buffer.unmap();
        Ok(CameraFrame {
            resolution: [w, h],
            color,
            bytes,
        })
    }
}

fn depth_attachment(view: &TextureView, store: StoreOp) -> RenderPassDepthStencilAttachment<'_> {
    RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(Operations {
            load: LoadOp::Clear(1.),
            store,
        }),
        stencil_ops: None,
    }
}

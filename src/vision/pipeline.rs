use super::geometry::Vertex;
use wgpu::*;

pub(super) const SAMPLES: u32 = 4;
pub(super) const OUTPUT: TextureFormat = TextureFormat::Rgba8Unorm;
pub(super) const DEPTH: TextureFormat = TextureFormat::Depth32Float;

pub(super) struct Pipelines {
    pub globals: BindGroupLayout,
    pub texture: BindGroupLayout,
    pub shadow: BindGroupLayout,
    pub light: RenderPipeline,
    pub sky: RenderPipeline,
    pub surface: RenderPipeline,
    pub sensor: RenderPipeline,
}

pub(super) fn pair(
    device: &Device,
    layout: &BindGroupLayout,
    view: &TextureView,
    sampler: &Sampler,
) -> BindGroup {
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("texture and sampler"),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(view),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn texture_layout(device: &Device, shadow: bool) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("texture layout"),
        entries: &[
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: if shadow {
                        TextureSampleType::Depth
                    } else {
                        TextureSampleType::Float { filterable: true }
                    },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(if shadow {
                    SamplerBindingType::Comparison
                } else {
                    SamplerBindingType::Filtering
                }),
                count: None,
            },
        ],
    })
}

enum Phase {
    Light,
    Sky,
    Surface,
    Sensor,
}

impl Pipelines {
    pub fn new(device: &Device) -> Self {
        let globals = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("uniform layout"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture = texture_layout(device, false);
        let shadow = texture_layout(device, true);
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Fly Fight world and camera"),
            source: ShaderSource::Wgsl(
                concat!(
                    include_str!("scene.wgsl"),
                    "\n",
                    include_str!("sensor.wgsl")
                )
                .into(),
            ),
        });
        let pipeline = |phase| {
            let (vs, fs, geometry, msaa, depth, layouts): (
                _,
                _,
                _,
                _,
                _,
                &[Option<&BindGroupLayout>],
            ) = match phase {
                Phase::Light => (
                    "vs_light",
                    "fs_light",
                    true,
                    false,
                    true,
                    &[Some(&globals), Some(&texture)],
                ),
                Phase::Sky => ("vs_screen", "fs_sky", false, true, true, &[Some(&globals)]),
                Phase::Surface => (
                    "vs_world",
                    "fs_world",
                    true,
                    true,
                    true,
                    &[Some(&globals), Some(&texture), Some(&shadow)],
                ),
                Phase::Sensor => (
                    "vs_screen",
                    "fs_sensor",
                    false,
                    false,
                    false,
                    &[Some(&globals), Some(&texture)],
                ),
            };
            let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some(fs),
                bind_group_layouts: layouts,
                immediate_size: 0,
            });
            let buffers = [Some(VertexBufferLayout {
                array_stride: size_of::<Vertex>() as u64,
                step_mode: VertexStepMode::Vertex,
                attributes: &vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x4,3=>Float32x2,
                    4=>Float32x4,5=>Float32x4],
            })];
            let targets = [Some(ColorTargetState {
                format: OUTPUT,
                blend: None,
                write_mask: ColorWrites::ALL,
            })];
            let light = matches!(phase, Phase::Light);
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&layout),
                vertex: VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    buffers: if geometry { &buffers } else { &[] },
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    targets: if light { &[] } else { &targets },
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: depth.then_some(DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(geometry),
                    depth_compare: Some(if geometry {
                        CompareFunction::Less
                    } else {
                        CompareFunction::Always
                    }),
                    stencil: Default::default(),
                    bias: if light {
                        DepthBiasState {
                            constant: 2,
                            slope_scale: 1.5,
                            clamp: 0.,
                        }
                    } else {
                        Default::default()
                    },
                }),
                multisample: MultisampleState {
                    count: if msaa { SAMPLES } else { 1 },
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let light = pipeline(Phase::Light);
        let sky = pipeline(Phase::Sky);
        let surface = pipeline(Phase::Surface);
        let sensor = pipeline(Phase::Sensor);
        Self {
            globals,
            texture,
            shadow,
            light,
            sky,
            surface,
            sensor,
        }
    }
}

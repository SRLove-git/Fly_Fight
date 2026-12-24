//! Single-file, local-only vehicle assets. Never follow glTF sidecar paths or URLs.
use super::{
    Mount,
    geometry::{Mesh, Vertex},
};
use glam::{Mat3, Mat4, Vec3, Vec4};
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File},
    io::{Cursor, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const MAX_FILE: u64 = 96 * 1024 * 1024;
const MAX_VERTICES: usize = 1_000_000;
const MAX_INDICES: usize = 3_000_000;
const MAX_PIXELS: usize = 24 * 1024 * 1024;
const R_PHOTO: &[u8] = include_bytes!("../../models/R_photo.glb");

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alignment {
    /// Model-space forward direction, in quarter turns from Blender +X.
    pub front: u8,
    pub length: f32,
    pub lift: f32,
    pub show_kit: bool,
    pub wheelbase_adjust: f32,
    pub track_adjust: f32,
}
impl Default for Alignment {
    fn default() -> Self {
        Self {
            front: 0,
            length: 0.375,
            lift: 0.,
            show_kit: true,
            wheelbase_adjust: 0.,
            track_adjust: 0.,
        }
    }
}
impl Alignment {
    pub fn validate(&self) -> Result<(), String> {
        if self.front > 3
            || !(0.05..=3.).contains(&self.length)
            || !(-0.1..=1.).contains(&self.lift)
            || !(-0.04..=0.04).contains(&self.wheelbase_adjust)
            || !(-0.035..=0.035).contains(&self.track_adjust)
        {
            return Err("车模方向、长度或偏移超出可用范围".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct ModelInfo {
    pub name: String,
    pub triangles: usize,
    pub images: usize,
    pub has_kit: bool,
    pub wheel_count: usize,
    min: Vec3,
    max: Vec3,
    camera: Option<(Mat4, f32)>,
    wheels: Option<[Vec3; 4]>,
}

impl ModelInfo {
    fn scale(&self, a: Alignment) -> f32 {
        let len = self.max - self.min;
        a.length
            / if a.front.is_multiple_of(2) {
                len.x
            } else {
                len.y
            }
            .max(1e-6)
    }
    pub fn align(&self, a: Alignment) -> Mat4 {
        let center = (self.max + self.min) * 0.5;
        Mat4::from_translation(Vec3::Z * a.lift)
            * Mat4::from_rotation_z(-std::f32::consts::FRAC_PI_2 * f32::from(a.front))
            * Mat4::from_scale(Vec3::splat(self.scale(a)))
            * Mat4::from_translation(-Vec3::new(center.x, center.y, self.min.z))
    }
    pub fn mount(&self, a: Alignment) -> Option<Mount> {
        let (cam, fov) = self.camera?;
        Mount::from_gltf(self.align(a) * cam, fov)
    }
    pub fn dimensions(&self, a: Alignment) -> Vec3 {
        self.align(a).transform_vector3(self.max - self.min).abs()
    }
    /// Nominal axle spacing and track width in metres for the named wheel pivots.
    pub fn axles(&self, a: Alignment) -> Option<[f32; 2]> {
        let mm = self.align(a);
        let [fl, fr, rl, rr] = self.wheels?.map(|p| mm.transform_point3(p));
        let base = (fl.x + fr.x - rl.x - rr.x) * 0.5;
        let track = (fl.y + rl.y - fr.y - rr.y) * 0.5;
        if base <= 0.01 || track <= 0.01 {
            return None;
        }
        Some([
            (base + a.wheelbase_adjust).max(0.01),
            (track + a.track_adjust).max(0.01),
        ])
    }
    pub fn recommended(&self) -> Alignment {
        let len = self.max.x - self.min.x;
        Alignment {
            length: if (0.05..=3.).contains(&len) {
                len
            } else {
                0.375
            },
            ..Default::default()
        }
    }
}

pub struct Model {
    pub info: ModelInfo,
    pub(super) mesh: Mesh,
}

impl Model {
    pub fn builtin() -> Self {
        Self::from_glb(R_PHOTO, "R_photo · 极速越野").expect("invalid bundled R_photo")
    }
    pub fn load(path: &Path, blender: Option<&Path>) -> Result<Self, String> {
        Self::load_cancelable(path, blender, &AtomicBool::new(false))
    }
    pub fn load_cancelable(
        path: &Path,
        blender: Option<&Path>,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let ext = path
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let bytes = match ext.as_str() {
            "glb" => read_glb(path)?,
            "blend" => convert(path, blender, cancel)?,
            _ => return Err("请选择 Blender 工程 .blend 或单文件 .glb".into()),
        };
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消导入".into());
        }
        Self::from_glb(&bytes, &name)
    }
    pub fn from_glb(data: &[u8], name: &str) -> Result<Self, String> {
        if data.len() as u64 > MAX_FILE || !data.starts_with(b"glTF") {
            return Err("需要 96 MiB 以内的二进制 glTF 文件".into());
        }
        std::panic::catch_unwind(|| parse(data, name))
            .map_err(|_| "车模数据不完整，无法解析".to_string())?
    }
}
fn read_glb(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("无法读取车模 · {e}"))?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("GLB 超过 96 MiB，请在 Blender 中简化模型".into());
    }
    Ok(bytes)
}

pub fn find_blender() -> Option<PathBuf> {
    if let Some(file) = env::var_os("BLENDER_EXE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
    {
        return Some(file);
    }
    let exe = if cfg!(windows) {
        "blender.exe"
    } else {
        "blender"
    };
    let path = env::var_os("PATH").unwrap_or_default();
    for root in env::split_paths(&path).filter(|p| p.is_absolute()) {
        let p = root.join(exe);
        if p.is_file() {
            return Some(p);
        }
    }
    #[cfg(windows)]
    {
        for root in ["ProgramFiles", "ProgramFiles(x86)"]
            .into_iter()
            .filter_map(env::var_os)
            .map(PathBuf::from)
        {
            if let Ok(entries) = fs::read_dir(root.join("Blender Foundation")) {
                let mut installs: Vec<_> = entries
                    .flatten()
                    .map(|e| e.path().join(exe))
                    .filter(|p| p.is_file())
                    .collect();
                installs.sort();
                if let Some(p) = installs.pop() {
                    return Some(p);
                }
            }
            let p = root.join("Steam/steamapps/common/Blender/blender.exe");
            if p.is_file() {
                return Some(p);
            }
        }
        // A Steam library need not be installed on the system drive.
        for drive in 'C'..='Z' {
            let p = PathBuf::from(format!(
                "{drive}:/SteamLibrary/steamapps/common/Blender/blender.exe"
            ));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let p = PathBuf::from("/Applications/Blender.app/Contents/MacOS/Blender");
    p.is_file().then_some(p)
}

fn convert(path: &Path, blender: Option<&Path>, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    let program = blender
        .map(Path::to_owned)
        .or_else(find_blender)
        .ok_or("未找到 Blender。请指定程序路径，或先在 Blender 中导出 GLB")?;
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let out = temp.path().join("vehicle.glb");
    let source = std::path::absolute(path).map_err(|e| e.to_string())?;
    if !source.is_file() {
        return Err("找不到 Blender 工程文件".into());
    }
    let mut cmd = Command::new(program);
    cmd.args([
        "--background",
        "--factory-startup",
        "--disable-autoexec",
        "--offline-mode",
        "--python-exit-code",
        "1",
        "--python-expr",
        include_str!("export_blend.py"),
        "--",
    ])
    .arg(&source)
    .arg(&out)
    .current_dir(temp.path())
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|e| format!("无法启动 Blender · {e}"))?;
    let started = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) || started.elapsed() > Duration::from_secs(180) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Blender 转换已取消或超时".into());
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if status.success() && out.is_file() {
                return read_glb(&out);
            }
            return Err("Blender 导出失败，请检查版本和可见网格，或手动导出 GLB".into());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn texture(bytes: &[u8], remaining: &mut usize) -> Result<image::RgbaImage, String> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|e| format!("无法读取内嵌 PNG 或 JPEG 纹理 · {e}"))?;
    let n = image.width() as usize * image.height() as usize;
    *remaining = remaining
        .checked_sub(n)
        .ok_or("纹理总像素超过 24 Mi，建议烘焙或缩小贴图")?;
    Ok(image.into_rgba8())
}

fn parse(data: &[u8], name: &str) -> Result<Model, String> {
    let glb = gltf::Gltf::from_slice(data).map_err(|e| format!("无效 GLB · {e}"))?;
    let bytes = glb.blob.as_deref().ok_or("没有 GLB 内嵌二进制数据")?;
    if glb
        .buffers()
        .any(|b| !matches!(b.source(), gltf::buffer::Source::Bin) || b.length() > bytes.len())
    {
        return Err("请使用包含全部网格与贴图的单文件 GLB".into());
    }
    let mut mesh = Mesh::default();
    let mut pixels = MAX_PIXELS;
    if glb.images().len() > 64 || glb.nodes().len() > 8192 {
        return Err("车模的节点或纹理过多".into());
    }
    for img in glb.images() {
        let gltf::image::Source::View { view, .. } = img.source() else {
            return Err("请把纹理打包进 GLB，不支持外部路径".into());
        };
        let range = view.offset()
            ..view
                .offset()
                .checked_add(view.length())
                .ok_or("纹理长度无效")?;
        mesh.images
            .push(texture(bytes.get(range).ok_or("纹理越界")?, &mut pixels)?);
    }
    let scene = glb
        .default_scene()
        .or_else(|| glb.scenes().next())
        .ok_or("找不到车模场景")?;
    // Blender Z-up → glTF Y-up is a -90° X turn. Undo it only once, at the root.
    let basis = Mat4::from_cols(Vec4::X, Vec4::Z, -Vec4::Y, Vec4::W);
    let mut pending: Vec<_> = scene.nodes().map(|n| (n, basis)).collect();
    let mut visited = vec![false; glb.nodes().len()];
    let mut wheels = [None; 4];
    let mut camera = None;
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = -min;
    let mut has_kit = false;
    let mut total = 0usize;
    while let Some((node, parent)) = pending.pop() {
        if std::mem::replace(&mut visited[node.index()], true) {
            return Err("场景中出现重复节点或循环引用".into());
        }
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        if !world.is_finite() {
            return Err("车模节点坐标无效".into());
        }
        pending.extend(node.children().map(|n| (n, world)));
        let label = node.name().unwrap_or_default();
        if label == "FF_Camera"
            && let Some(cam) = node.camera()
            && let gltf::camera::Projection::Perspective(p) = cam.projection()
        {
            let hfov = 2.
                * ((p.yfov() * 0.5).tan() * p.aspect_ratio().unwrap_or(4. / 3.))
                    .atan()
                    .to_degrees();
            camera = Some((world, hfov));
        }
        let Some(src) = node.mesh() else { continue };
        if node.skin().is_some() {
            return Err("请在 Blender 中应用骨骼与修改器，再导出静态网格".into());
        }
        let kit = label.starts_with("FF_Kit_");
        has_kit |= kit;
        let wheel = ["FF_Wheel_FL", "FF_Wheel_FR", "FF_Wheel_RL", "FF_Wheel_RR"]
            .iter()
            .position(|&s| s == label);
        let mut axle = [0.; 4];
        if let Some(i) = wheel {
            let p = world.transform_point3(Vec3::ZERO);
            wheels[i] = Some(p);
            axle = p.extend(if i < 2 { 1. } else { -1. }).to_array();
        }
        let normals = Mat3::from_mat4(world).inverse().transpose();
        if !normals.is_finite() {
            return Err("车模存在零缩放节点".into());
        }
        for primitive in src.primitives() {
            if primitive.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let reader = primitive.reader(|_| Some(bytes));
            let material = primitive.material();
            let pbr = material.pbr_metallic_roughness();
            let tint = Vec4::from_array(pbr.base_color_factor());
            let light = Vec3::from_array(material.emissive_factor());
            let tex = pbr.base_color_texture();
            let id = tex.as_ref().map_or(0, |t| t.texture().source().index() + 1);
            let set = tex.as_ref().map_or(0, |t| t.tex_coord());
            let pos = reader
                .read_positions()
                .ok_or("缺少顶点，请关闭 Draco 或 Meshopt 压缩")?;
            let n = pos.len();
            let first = mesh.vertices.len();
            if n == 0 || n > MAX_VERTICES - first {
                return Err("车模超过 100 万个顶点或没有有效顶点".into());
            }
            let mut normal = reader.read_normals();
            let mut uv = reader.read_tex_coords(set).map(|v| v.into_f32());
            let mut color = reader.read_colors(0).map(|v| v.into_rgba_f32());
            if id > 0 && uv.is_none() {
                return Err("贴图缺少 UV 坐标".into());
            }
            for v in pos {
                let pt = world.transform_point3(Vec3::from_array(v));
                let u = uv.as_mut().and_then(|t| t.next()).unwrap_or_default();
                let norm = normal
                    .as_mut()
                    .and_then(|it| it.next())
                    .map(|v| (normals * Vec3::from_array(v)).normalize_or_zero())
                    .unwrap_or_default();
                let col = tint
                    * Vec4::from_array(color.as_mut().and_then(|c| c.next()).unwrap_or([1.; 4]));
                if !pt.is_finite()
                    || !norm.is_finite()
                    || !col.is_finite()
                    || !u.into_iter().all(f32::is_finite)
                    || pt.abs().max_element() > 1e6
                {
                    return Err("车模网格数值超出范围".into());
                }
                min = min.min(pt);
                max = max.max(pt);
                mesh.vertices.push(Vertex {
                    pos: pt.to_array(),
                    normal: norm.to_array(),
                    color: (col + light.extend(0.)).to_array(),
                    uv: u,
                    params: [
                        pbr.roughness_factor(),
                        pbr.metallic_factor(),
                        if kit { 21. } else { 20. },
                        light.max_element(),
                    ],
                    axle,
                });
            }
            let index_count = primitive.indices().map_or(n, |a| a.count());
            if !index_count.is_multiple_of(3) || index_count > MAX_INDICES - total {
                return Err("无效索引或车模超过 100 万个三角形".into());
            }
            let indices = if let Some(index) = reader.read_indices() {
                index.into_u32().collect::<Vec<_>>()
            } else if primitive.indices().is_none() {
                (0..n as u32).collect()
            } else {
                return Err("车模索引数据损坏".into());
            };
            if indices.len() != index_count || indices.iter().any(|&j| j as usize >= n) {
                return Err("车模索引越界".into());
            }
            if normal.is_none() {
                let vertices = &mut mesh.vertices[first..];
                for tri in indices.as_chunks::<3>().0 {
                    let [i, j, k] = [tri[0], tri[1], tri[2]].map(|n| n as usize);
                    let pos = |n: usize| Vec3::from_array(vertices[n].pos);
                    let face = (pos(j) - pos(i)).cross(pos(k) - pos(i));
                    for index in [i, j, k] {
                        let dst = &mut vertices[index].normal;
                        *dst = (Vec3::from_array(*dst) + face).to_array();
                    }
                }
                for v in vertices {
                    v.normal = Vec3::from_array(v.normal).normalize_or_zero().to_array();
                }
            }
            mesh.batches
                .entry(id)
                .or_default()
                .extend(indices.into_iter().map(|v| v + first as u32));
            total += index_count;
        }
    }
    if total == 0 || (max - min).min_element() < 1e-6 {
        return Err("需要三维三角网格，请检查可见对象和坐标轴".into());
    }
    let info = ModelInfo {
        name: name.to_owned(),
        triangles: mesh.triangles(),
        images: mesh.images.len(),
        min,
        max,
        camera,
        has_kit,
        wheel_count: wheels.iter().flatten().count(),
        wheels: if let [Some(a), Some(b), Some(c), Some(d)] = wheels {
            Some([a, b, c, d])
        } else {
            None
        },
    };
    Ok(Model { mesh, info })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r_photo_geometry_matches_wheel_and_camera_mounts() {
        let info = Model::builtin().info;
        let a = Alignment::default();
        let size = info.dimensions(a);
        assert!(info.triangles > 300_000 && info.has_kit);
        assert_eq!(info.wheel_count, 4);
        assert!(size.abs_diff_eq(Vec3::new(0.375, 0.2108, 0.229), 0.0002));
        for (i, p) in info.wheels.unwrap().iter().enumerate() {
            assert!((p.z - 0.036).abs() < 0.0001);
            assert_eq!(p.x > 0., i < 2);
            assert_eq!(p.y > 0., i % 2 == 0);
        }
        let [base, track] = info.axles(a).unwrap();
        assert!((base - 0.220).abs() < 0.002 && (track - 0.178).abs() < 0.002);
        let cam = info.mount(a).unwrap();
        assert!((cam.height - 0.218).abs() < 0.0001 && (cam.forward - 0.1355).abs() < 0.0001);
        let mount = Mount::default();
        assert!(
            (mount.height - cam.height).abs() < 0.0001
                && (mount.forward - cam.forward).abs() < 0.0001
        );
        assert!(cam.left.abs() < 0.0001);
        assert!((cam.down_deg - 12.).abs() < 0.02 && (cam.horizontal_fov - 90.).abs() < 0.02);
        assert!(cam.yaw_deg.abs() < 0.02 && cam.roll_deg.abs() < 0.02);
    }

    // A second asset independent from Blender exercises indexed material batches,
    // glTF +Y up, image decoding, fallback normals and repeated local references.
    fn painted_model(external: bool) -> Vec<u8> {
        use image::ImageEncoder;
        let mut data = Vec::new();
        let positions: [f32; 12] = [0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1.];
        let uv: [f32; 8] = [0., 0., 1., 0., 0., 1., 1., 1.];
        let indices: [u16; 12] = [0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3];
        for f in positions.into_iter().chain(uv) {
            data.extend(f.to_le_bytes());
        }
        for n in indices {
            data.extend(n.to_le_bytes());
        }
        let offset = data.len();
        image::codecs::png::PngEncoder::new(&mut data)
            .write_image(&[24, 192, 160, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        let image = if external {
            serde_json::json!({"uri":"sample-sidecar.png"})
        } else {
            serde_json::json!({"bufferView":3,"mimeType":"image/png"})
        };
        let doc = serde_json::json!({
            "asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],
            "nodes":[{"mesh":0,"translation":[3,4,5]}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"TEXCOORD_0":1},"indices":2,"material":0}]}],
            "materials":[{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}],
            "textures":[{"source":0}],"images":[image],
            "buffers":[{"byteLength":data.len()}],
            "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":48},
                {"buffer":0,"byteOffset":48,"byteLength":32},
                {"buffer":0,"byteOffset":80,"byteLength":24},
                {"buffer":0,"byteOffset":offset,"byteLength":data.len()-offset}],
            "accessors":[
                {"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[0,0,0],"max":[1,1,1]},
                {"bufferView":1,"componentType":5126,"count":4,"type":"VEC2"},
                {"bufferView":2,"componentType":5123,"count":12,"type":"SCALAR"}]
        });
        let mut json = serde_json::to_vec(&doc).unwrap();
        json.resize(json.len().next_multiple_of(4), b' ');
        data.resize(data.len().next_multiple_of(4), 0);
        let mut glb = b"glTF".to_vec();
        glb.extend(2u32.to_le_bytes());
        glb.extend(((28 + json.len() + data.len()) as u32).to_le_bytes());
        for (kind, chunk) in [(b"JSON", json), (b"BIN\0", data)] {
            glb.extend((chunk.len() as u32).to_le_bytes());
            glb.extend(kind);
            glb.extend(chunk);
        }
        glb
    }

    #[test]
    fn respects_object_transform_uv_embedded_color_and_fallback_normals() {
        let scene = Model::from_glb(&painted_model(false), "painted").unwrap();
        assert_eq!(scene.info.triangles, 4);
        assert_eq!(scene.info.images, 1);
        assert_eq!(scene.mesh.images[0].as_raw(), &[24u8, 192, 160, 255]);
        assert_eq!(scene.mesh.batches[&1].len(), 12);
        assert_eq!(scene.mesh.vertices[0].pos, [3., -5., 4.]);
        assert_eq!(scene.mesh.vertices[1].uv, [1., 0.]);
        assert!(
            scene
                .mesh
                .vertices
                .iter()
                .all(|v| Vec3::from_array(v.normal).is_normalized())
        );
        assert!(Model::from_glb(&painted_model(true), "external").is_err());
        let a = Alignment {
            front: 1,
            length: 0.4,
            lift: 0.02,
            ..Default::default()
        };
        assert!(scene.info.dimensions(a).abs_diff_eq(Vec3::splat(0.4), 1e-5));
        let origin = scene
            .info
            .align(a)
            .transform_point3(Vec3::new(3.5, -5.5, 4.));
        assert!(origin.abs_diff_eq(Vec3::Z * 0.02, 1e-5));
    }
    #[test]
    fn invalid_or_truncated_glb_is_rejected() {
        for n in [0, 1, 4, 15, 50, 4096, R_PHOTO.len() / 2, R_PHOTO.len() - 1] {
            assert!(Model::from_glb(&R_PHOTO[..n], "broken").is_err());
        }
    }
    #[test]
    #[ignore = "requires Blender"]
    fn blender_round_trip() {
        let imported = Model::load(Path::new("models/R_photo.blend"), None).unwrap();
        let bundled = Model::builtin();
        assert_eq!(imported.info.triangles, bundled.info.triangles);
        assert_eq!(imported.info.wheels, bundled.info.wheels);
        let legacy = Model::load(Path::new("models/r1.blend"), None).unwrap();
        assert_eq!(legacy.info.wheel_count, 4);
        assert!((legacy.info.mount(Alignment::default()).unwrap().height - 0.146).abs() < 0.002);
        assert_eq!(
            imported.info.mount(Alignment::default()),
            bundled.info.mount(Alignment::default())
        );
    }
}

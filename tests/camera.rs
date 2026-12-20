#![cfg(feature = "vision")]

use fly_fight::{
    ROUND_TRIP,
    sim::{Route, Simulation},
    vision::*,
};
use glam::Vec3;

#[test]
#[ignore = "requires a working wgpu adapter"]
fn gpu_capture() {
    let route = Route::new(&serde_json::from_str(ROUND_TRIP).unwrap()).unwrap();
    let mut profile = Profile::default();
    let course = Course::new(&route, profile.lane_width).unwrap();
    let model = Model::builtin();
    let mut renderer = Renderer::headless(&course, &model).unwrap();
    let mut sim = Simulation::new(&route);
    let pose = Pose::simulated(&sim.sample, 0.22);
    let mut chase = renderer.target([1440, 900]).unwrap();
    let save = |frame: CameraFrame, name: &str| {
        if let Some(dest) = std::env::var_os("FF_TEST_RENDER") {
            frame
                .save(&std::path::PathBuf::from(dest).join(format!("{name}.png")))
                .unwrap();
        }
    };
    for (yaw, elevation, distance, name) in [
        (24., 22., 0.88, "chase"),
        (140., 26., 0.66, "model"),
        (0., 12., 0.93, "rear"),
    ] {
        let view = Viewpoint::orbit(pose.position + Vec3::Z * 0.085, yaw, elevation, distance);
        renderer
            .render(&mut chase, Some(pose), profile, Some(view))
            .unwrap();
        save(renderer.read(&chase).unwrap(), name);
    }
    let view = Viewpoint::orbit(course.center, -25., 64., 143.);
    renderer
        .render(&mut chase, None, profile, Some(view))
        .unwrap();
    save(renderer.read(&chase).unwrap(), "overview");
    let mut target = renderer.target(profile.camera.resolution).unwrap();
    for (distance, name) in [
        (0., "start"),
        (11., "bumps"),
        (25.5, "ramp"),
        (61., "glide"),
        (64.5, "flight"),
        (128., "turn"),
    ] {
        while sim.sample.distance < distance {
            sim.step(&route, 10., true);
        }
        let p = Pose::simulated(&sim.sample, 0.22);
        renderer
            .render(&mut target, Some(p), profile, None)
            .unwrap();
        let frame = renderer.read(&target).unwrap();
        assert_eq!(frame.bytes.len(), 640 * 480 * 3);
        assert!(
            frame.bytes.iter().copied().max().unwrap() - frame.bytes.iter().copied().min().unwrap()
                > 100
        );
        save(frame, name);
    }
    profile.camera.resolution = [188, 120];
    let mut target = renderer.target([188, 120]).unwrap();
    assert!(renderer.render(&mut target, None, profile, None).is_err());
    profile.camera.color = ColorMode::Gray;
    renderer
        .render(&mut target, Some(pose), profile, None)
        .unwrap();
    let gray = renderer.read(&target).unwrap();
    assert_eq!(gray.bytes.len(), 188 * 120);
    profile.camera.mount.down_deg += 18.;
    renderer
        .render(&mut target, Some(pose), profile, None)
        .unwrap();
    assert_ne!(gray.bytes, renderer.read(&target).unwrap().bytes);
    profile.camera.color = ColorMode::Binary;
    renderer
        .render(&mut target, Some(pose), profile, None)
        .unwrap();
    let binary = renderer.read(&target).unwrap();
    assert!(binary.bytes.iter().all(|x| matches!(*x, 0 | 255)));
    assert!(binary.bytes.contains(&0) && binary.bytes.contains(&255));
    profile.camera.color = ColorMode::Gray;
    profile.camera.mount.down_deg = 12.;
    profile.camera.noise = 12.;
    profile.camera.distortion = 0.18;
    renderer
        .render(&mut target, Some(pose), profile, None)
        .unwrap();
    let noisy = renderer.read(&target).unwrap();
    assert_ne!(noisy.bytes, gray.bytes);
    profile.camera.exposure_ev = 1.;
    renderer
        .render(&mut target, Some(pose), profile, None)
        .unwrap();
    let brighter = renderer.read(&target).unwrap();
    assert!(brighter.bytes.iter().zip(&noisy.bytes).all(|(a, b)| a >= b));
    profile.camera.exposure_ev = 0.;
    renderer
        .render(&mut target, Some(pose), profile, None)
        .unwrap();
    assert_eq!(renderer.read(&target).unwrap().bytes, noisy.bytes);
    save(gray, "gray");
    save(binary, "binary");
}

#[test]
fn tc_frame_matches_the_camera_template_and_c_example() {
    let dir = tempfile::tempdir().unwrap();
    let profile = Profile::load(std::path::Path::new("templates/camera-gray.json")).unwrap();
    let camera = profile.camera;
    assert_eq!(camera.resolution, [188, 120]);
    assert_eq!(camera.color, ColorMode::Gray);
    let raw = include_bytes!("../samples/camera/frame_000000_8320ms.raw");
    let frame = CameraFrame {
        resolution: camera.resolution,
        color: camera.color,
        bytes: raw.to_vec(),
    };
    let mut header = Vec::new();
    frame.write_header(&mut header).unwrap();
    assert_eq!(
        header,
        include_bytes!("../samples/camera/ff_camera_frame.h")
    );
    let png = dir.path().join("capture.png");
    frame.save(&png).unwrap();
    let loaded = image::open(png).unwrap();
    assert_eq!(loaded.as_luma8().unwrap().as_raw().as_slice(), raw);
    let out = dir.path().join("camera.json");
    profile.save(&out).unwrap();
    assert_eq!(Profile::load(&out).unwrap(), profile);
    let text = std::fs::read_to_string(&out).unwrap();
    std::fs::write(&out, text.replace("\"version\": 1", "\"version\": 2")).unwrap();
    assert!(Profile::load(&out).is_err());
    std::fs::write(&out, text.replacen('{', "{\"blender_exe\":\"bad\",", 1)).unwrap();
    assert!(Profile::load(&out).is_err());
}

#[test]
fn color_export_has_no_alpha_channel_or_row_padding() {
    let mut frame = CameraFrame {
        resolution: [2, 1],
        color: ColorMode::Rgb,
        bytes: vec![1, 2, 3, 4, 5, 6],
    };
    let mut header = Vec::new();
    frame.write_header(&mut header).unwrap();
    let header = String::from_utf8(header).unwrap();
    assert!(header.contains("FF_CAMERA_CHANNELS 3u"));
    assert!(header.contains("1,2,3,4,5,6,"));
    frame.bytes.pop();
    assert!(frame.write_header(Vec::new()).is_err());
    assert!(frame.write_png(Vec::new()).is_err());
}

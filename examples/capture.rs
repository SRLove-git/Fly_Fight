//! Export reproducible, UI-free camera sequences. This tool never opens a serial port.
use fly_fight::{
    sim::{Phase, Route, Simulation, Track},
    vision::{Course, Model, Pose, Profile, Renderer, Viewpoint},
};
use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    io::{BufWriter, Read, Write},
    path::PathBuf,
    process::ExitCode,
};
const USAGE: &str = "用法  capture 赛道.json 新目录 [选项]
  --speed m/s    目标速度，默认 10
  --start-ms N   首帧时间，默认 0，按 10 ms 对齐
  --step-ms N    帧间隔，默认 100，按 10 ms 对齐
  --frames N     最大帧数，默认 1，到终点提前停止
  --profile FILE 用界面保存的相机和车模参数 JSON
  --model FILE   使用自己的 GLB 或可信的 Blender 工程
  --blender EXE  指定本机 Blender 可执行文件
  --header       额外导出首帧 C 数组 ff_camera_frame.h
  --raw          无文件头的 RGB888 或 8 位亮度，默认 PNG
  --chase        导出跟车外景，默认车载镜头";

#[derive(Debug)]
struct Options {
    track: PathBuf,
    out: PathBuf,
    speed: f32,
    start: u32,
    step: u32,
    count: u32,
    raw: bool,
    header: bool,
    chase: bool,
    profile: Option<PathBuf>,
    model: Option<PathBuf>,
    blender: Option<PathBuf>,
}

fn options(args: impl IntoIterator<Item = OsString>) -> Result<Options, String> {
    let mut args = args.into_iter();
    let mut opts = Options {
        track: args.next().ok_or(USAGE)?.into(),
        out: args.next().ok_or(USAGE)?.into(),
        speed: 10.,
        start: 0,
        step: 100,
        count: 1,
        raw: false,
        header: false,
        chase: false,
        profile: None,
        model: None,
        blender: None,
    };
    while let Some(flag) = args.next() {
        let flag = flag.to_string_lossy();
        let mut next = || args.next().ok_or_else(|| format!("选项 {flag} 缺少值"));
        let mut number = || {
            next()?
                .to_string_lossy()
                .parse::<u32>()
                .map_err(|_| format!("无效的整数 · {flag}"))
        };
        match flag.as_ref() {
            "--speed" => opts.speed = next()?.to_string_lossy().parse().map_err(|_| "无效速度")?,
            "--start-ms" => opts.start = number()?,
            "--step-ms" => opts.step = number()?,
            "--frames" => opts.count = number()?,
            "--raw" => opts.raw = true,
            "--header" => opts.header = true,
            "--chase" => opts.chase = true,
            "--model" => opts.model = Some(next()?.into()),
            "--blender" => opts.blender = Some(next()?.into()),
            "--profile" => opts.profile = Some(next()?.into()),
            _ => return Err(format!("未知选项 · {flag}\n{USAGE}")),
        }
    }
    if !(0.1..=30.).contains(&opts.speed) {
        return Err("速度应为 0.1–30 m/s".into());
    }
    if !(1..=100000).contains(&opts.count)
        || opts.step == 0
        || !opts.step.is_multiple_of(10)
        || !opts.start.is_multiple_of(10)
        || u64::from(opts.start) + u64::from(opts.count - 1) * u64::from(opts.step) > 1800000
    {
        return Err(
            "时间必须按 10 ms 对齐，帧间隔至少 10 ms，最多 10 万帧且总时长不超过 30 分钟".into(),
        );
    }
    Ok(opts)
}

fn run(o: Options) -> Result<(), String> {
    if o.out.exists() {
        return Err("输出目录已存在，请指定新目录".into());
    }
    let mut json = String::new();
    File::open(&o.track)
        .and_then(|f| f.take(1048577).read_to_string(&mut json))
        .map_err(|e| e.to_string())?;
    if json.len() > 1048576 {
        return Err("赛道 JSON 超过 1 MiB".into());
    }
    let track: Track =
        serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let route = Route::new(&track)?;
    let mut sim = Simulation::new(&route);
    while sim.sample.time_ms < o.start {
        if sim.sample.phase == Phase::Finished {
            return Err("起始时间晚于终点".into());
        }
        sim.step(&route, o.speed, true);
    }
    let model = if let Some(path) = &o.model {
        Model::load(path, o.blender.as_deref())?
    } else {
        Model::builtin()
    };
    let mut profile = Profile::default();
    if let Some(path) = &o.profile {
        profile = Profile::load(path)?;
    } else if o.model.is_some() {
        profile.alignment = model.info.recommended();
        profile.camera.mount = model.info.mount(profile.alignment).unwrap_or_default();
    }
    let course = Course::new(&route, profile.lane_width)?;
    let mut renderer = Renderer::headless(&course, &model)?;
    let [w, h] = profile.camera.resolution;
    let mut target = renderer.target([w, h])?;
    let wheelbase = profile.wheelbase(&model.info);
    let ext = if o.raw { "raw" } else { "png" };
    let parent = o
        .out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    let dest = tempfile::Builder::new()
        .prefix(".ff-capture-")
        .tempdir_in(parent)
        .map_err(|e| format!("无法在输出目录的上级创建临时目录 · {e}"))?;
    let path = dest.path();
    profile.save(&path.join("profile.json"))?;
    fs::write(path.join("track.json"), json).map_err(|e| e.to_string())?;
    let meta = serde_json::json!({
        "version":1,"model":model.info.name,"view":if o.chase{"chase"}else{"camera"},
        "format":ext,"width":w,"height":h,"channels":if o.chase{3}else{profile.camera.color.channels()},
        "speed_mps":o.speed,"step_ms":o.step,"start_ms":o.start,
        "horizontal_fov_deg":if o.chase{58.}else{profile.camera.mount.horizontal_fov},
        "wheelbase_m":wheelbase
    });
    fs::write(
        path.join("capture.json"),
        serde_json::to_vec_pretty(&meta).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    let mut log = BufWriter::new(File::create(path.join("frames.csv")).map_err(|e| e.to_string())?);
    writeln!(log,"file,time_ms,node_index,kind,phase,distance_m,x_m,y_m,z_m,speed_mps,yaw_deg,pitch_deg,roll_deg,yaw_rate_dps,eye_x_m,eye_y_m,eye_z_m,dir_x,dir_y,dir_z,up_x,up_y,up_z")
        .map_err(|e|e.to_string())?;
    let mut count = 0;
    for i in 0..o.count {
        let time = o.start + i * o.step;
        while sim.sample.time_ms < time && sim.sample.phase != Phase::Finished {
            sim.step(&route, o.speed, true);
        }
        let s = sim.sample;
        let pose = Pose::simulated(&s, wheelbase);
        let exterior = o.chase.then(|| {
            Viewpoint::orbit(
                pose.position + glam::Vec3::Z * (profile.alignment.length * 0.30),
                pose.yaw + 20.,
                16.,
                profile.alignment.length * 2.20,
            )
        });
        let view = exterior.unwrap_or_else(|| profile.camera.mount.lens(pose));
        renderer.render(&mut target, Some(pose), profile, exterior)?;
        let frame = renderer.read(&target)?;
        let name = format!("frame_{i:06}_{}ms.{ext}", s.time_ms);
        frame.save(&path.join(&name))?;
        if o.header && i == 0 {
            frame.save(&path.join("ff_camera_frame.h"))?;
        }
        let a = view.origin;
        let b = view.direction;
        let c = view.up;
        writeln!(
            log,
            "{name},{},{},{:?},{:?},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            s.time_ms,
            s.index,
            s.kind,
            s.phase,
            s.distance,
            s.x,
            s.y,
            s.z,
            s.speed,
            s.yaw,
            s.pitch,
            s.roll,
            s.yaw_rate,
            a.x,
            a.y,
            a.z,
            b.x,
            b.y,
            b.z,
            c.x,
            c.y,
            c.z
        )
        .map_err(|e| e.to_string())?;
        count += 1;
        if s.phase == Phase::Finished {
            break;
        }
    }
    log.flush().map_err(|e| e.to_string())?;
    drop(log);
    if o.out.exists() {
        return Err("输出目录已存在".into());
    }
    fs::rename(path, &o.out).map_err(|e| format!("无法完成输出 · {e}"))?;
    println!("已导出 {count} 帧 · {w}×{h} · {ext} · {}", o.out.display());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && (args[0] == "-h" || args[0] == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if let Err(e) = options(args).and_then(run) {
        eprintln!("{e}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn opts(args: &str) -> Result<Options, String> {
        options(args.split_whitespace().map(OsString::from))
    }
    #[test]
    fn rejects_non_step_times_and_overflow() {
        for args in [
            "a b --start-ms 7",
            "a b --frames 0",
            "a b --step-ms 0",
            "a b --frames 5000 --step-ms 4294967290",
            "a b --speed NaN",
            "a b --model",
        ] {
            assert!(opts(args).is_err());
        }
        let o =
            opts("赛道.json 输出 --profile a.json --raw --start-ms 200 --frames 100 --step-ms 20")
                .unwrap();
        assert_eq!(o.step, 20);
        assert!(o.raw);
        assert_eq!(o.count, 100);
    }

    #[test]
    fn rejects_existing_destinations_without_touching_them() {
        let temp = tempfile::tempdir().unwrap();
        let mut o = opts("track.json out").unwrap();
        o.out = temp.path().to_path_buf();
        let file = temp.path().join("frame.png");
        fs::write(&file, [123]).unwrap();
        assert!(run(o).unwrap_err().contains("已存在"));
        assert_eq!(fs::read(file).unwrap(), [123]);
    }
}

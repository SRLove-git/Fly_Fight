//! Generate a deterministic UART stream without opening a port or creating a window.

use std::{
    env,
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::Path,
    process::ExitCode,
};

use fly_fight::{
    protocol::encode,
    sim::{Phase, Route, Simulation, Track},
};

const MAX_INPUT: u64 = 1024 * 1024;
const MAX_OUTPUT: usize = 32 * 1024 * 1024;
const MAX_TIME_MS: u32 = 30 * 60 * 1000;
const USAGE: &str =
    "用法  cargo run --example replay -- 赛道.json 新文件.bin [速度m/s] [ASCII模板.txt]";

fn read_text(path: &Path) -> Result<String, String> {
    let mut text = String::new();
    File::open(path)
        .and_then(|file| file.take(MAX_INPUT + 1).read_to_string(&mut text))
        .map_err(|e| format!("读取 {} 失败，文件应为 UTF-8 文本。{e}", path.display()))?;
    if text.len() as u64 > MAX_INPUT {
        return Err(format!("{} 超过 1 MiB", path.display()));
    }
    if text.starts_with('\u{feff}') {
        text.remove(0);
    }
    Ok(text)
}

struct Replay {
    data: Vec<u8>,
    frames: usize,
    sim: Simulation,
}

fn replay(route: &Route, speed: f32, template: Option<&str>) -> Result<Replay, String> {
    if !(0.1..=30.0).contains(&speed) {
        return Err("速度应在 0.1 至 30 m/s 之间".into());
    }
    let mut sim = Simulation::new(route);
    let mut data = Vec::new();
    let mut frames = 0;
    loop {
        let sample = &sim.sample;
        let finished = sample.phase == Phase::Finished;
        if sample.time_ms.is_multiple_of(20) || finished {
            let frame = encode(sample, frames as u16, template)?;
            if data.len() + frame.len() > MAX_OUTPUT {
                return Err("输出超过 32 MiB，请缩短赛道或模板".into());
            }
            data.extend(frame);
            frames += 1;
        }
        if finished {
            return Ok(Replay { data, frames, sim });
        }
        if sample.time_ms >= MAX_TIME_MS {
            return Err("仿真时间超过 30 分钟，请缩短赛道或提高速度".into());
        }
        sim.step(route, speed, true);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if !(2..=4).contains(&args.len()) {
        return Err(USAGE.into());
    }
    let speed = args.get(2).map_or(Ok(10.0), |s| {
        s.to_string_lossy()
            .parse::<f32>()
            .map_err(|_| "无法解析速度")
    })?;
    let track: Track = serde_json::from_str(&read_text(Path::new(&args[0]))?)
        .map_err(|e| format!("赛道 JSON 无效。{e}"))?;
    let route = Route::new(&track)?;
    let template = args.get(3).map(|p| read_text(Path::new(p))).transpose()?;
    let result = replay(&route, speed, template.as_deref())?;

    // Do not create the destination until every frame has been validated.
    let output = Path::new(&args[1]);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|e| format!("无法创建 {}，请指定新文件。{e}", output.display()))?;
    file.write_all(&result.data)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("写入 {} 未完成。{e}", output.display()))?;
    println!(
        "{} · {} · 50 Hz · 目标 {:.2} m/s · {:.2} m · {:.2} s",
        track
            .name
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect::<String>(),
        if template.is_some() { "ASCII" } else { "TC v1" },
        speed,
        route.total(),
        f64::from(result.sim.sample.time_ms) / 1000.0,
    );
    println!(
        "飞渡成功 {} 次，失败 {} 次。已写入 {} 帧，共 {} 字节，保存至 {}",
        result.sim.successes,
        result.sim.failures,
        result.frames,
        result.data.len(),
        output.display(),
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fly_fight::{
        protocol::FRAME_LEN,
        sim::{Kind, Node},
    };

    fn short_route(length: f32) -> Route {
        Route::new(&Track {
            version: 1,
            name: "测试".into(),
            nodes: vec![
                Node {
                    x: 0.0,
                    y: 0.0,
                    kind: Kind::Start,
                    length: 0.5,
                },
                Node {
                    x: length,
                    y: 0.0,
                    kind: Kind::Finish,
                    length: 0.5,
                },
            ],
        })
        .unwrap()
    }

    #[test]
    fn includes_ready_and_exactly_one_finished_frame_on_both_tick_parities() {
        // From rest, s = 2 t². These finish at 230 and 240 ms respectively.
        for (d, time) in [(0.101, 230), (0.11, 240)] {
            let route = short_route(d);
            let binary = replay(&route, 10.0, None).unwrap();
            assert_eq!(binary.sim.sample.time_ms, time);
            assert_eq!(binary.frames, 13);
            assert_eq!(binary.data.len(), 13 * FRAME_LEN);
            let ascii = replay(&route, 10.0, Some("{seq},{time_ms},{phase}\\n")).unwrap();
            let text = String::from_utf8(ascii.data).unwrap();
            assert!(text.starts_with("0,0,0\n1,20,1\n"));
            assert!(text.ends_with(&format!("12,{time},6\n")));
            assert_eq!(text.lines().count(), 13);
        }
    }

    #[test]
    fn rejects_unusable_speed_or_template() {
        let route = short_route(10.0);
        for speed in [0.0, -1.0, 31.0, f32::NAN] {
            assert!(replay(&route, speed, None).is_err());
        }
        assert!(replay(&route, 10.0, Some("{invalid}")).is_err());
    }
}

//! MCU → host messages. Independent of the existing host → MCU TC v1 format.
mod ascii;
pub use ascii::Template;

use crate::{
    protocol::crc16,
    sim::{Kind, Phase},
};
use serde::{Deserialize, Serialize};

pub const FRAME_LEN: usize = 58;
const HEADER: [u8; 4] = [0x5a, 0xa5, 1, FRAME_LEN as u8];
pub const MAX_LINE: usize = 512;
pub const DEFAULT_TEMPLATE: &str = include_str!("../../templates/feedback.txt");
pub const SIMPLE_TEMPLATE: &str = include_str!("../../templates/feedback-minimal.txt");

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Reference {
    pub seq: u16,
    pub time_ms: u32,
}

/// Optional data stays absent when the board doesn't report it. The UI never
/// fills a gap with a simulated measurement.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub seq: u16,
    pub time_ms: u32,
    pub reference: Option<Reference>,
    pub index: Option<u16>,
    pub kind: Kind,
    pub phase: Phase,
    pub decision: u8,
    pub reason: Option<u16>,
    pub position: Option<[f32; 2]>,
    pub z: Option<f32>,
    pub speed: Option<f32>,
    pub yaw: Option<f32>,
    pub pitch: Option<f32>,
    pub roll: Option<f32>,
    pub steer: Option<f32>,
    pub throttle: Option<f32>,
    pub brake: Option<f32>,
    pub flap: Option<f32>,
    pub battery_mv: Option<u16>,
    pub gps_valid: Option<bool>,
    pub failsafe: Option<bool>,
}

impl Report {
    pub fn validate(&self) -> Result<(), String> {
        if self.index.is_some_and(|i| i >= 512) {
            return Err("节点下标应为 0–511，未知请用 65535".into());
        }
        for (name, value, min, max) in [
            ("X", self.position.map(|p| p[0]), -2_147_484., 2_147_484.),
            ("Y", self.position.map(|p| p[1]), -2_147_484., 2_147_484.),
            ("高度", self.z, -2_147_484., 2_147_484.),
            ("速度", self.speed, -200., 200.),
            ("航向", self.yaw, -180., 180.),
            ("俯仰", self.pitch, -180., 180.),
            ("横滚", self.roll, -180., 180.),
            ("转向", self.steer, -180., 180.),
            ("油门", self.throttle, -100., 100.),
            ("制动", self.brake, 0., 100.),
            ("襟翼", self.flap, -180., 180.),
        ] {
            if value.is_some_and(|v| !(min..=max).contains(&v)) {
                return Err(format!("{name} 超出范围 {min} 至 {max}"));
            }
        }
        Ok(())
    }

    pub fn decision_label(&self) -> &'static str {
        decision_name(self.decision)
    }

    pub fn reason_label(&self) -> &'static str {
        match self.reason {
            None => "未上报",
            Some(0) => "常规控制",
            Some(1) => "进入弯道",
            Some(2) => "地形限速",
            Some(3) => "满足起飞条件",
            Some(4) => "速度不足",
            Some(5) => "检测到着陆",
            Some(6) => "定位失效",
            Some(7) => "到达终点",
            Some(8) => "外设故障",
            Some(9) => "进入滑翔区",
            _ => "自定义",
        }
    }
}

pub fn decision_name(code: u8) -> &'static str {
    match code {
        0 => "待命",
        1 => "循迹",
        2 => "加速",
        3 => "减速",
        4 => "避障",
        5 => "起飞",
        6 => "滑翔",
        7 => "着陆",
        8 => "绕行",
        9 => "停车",
        10 => "故障保护",
        _ => "自定义",
    }
}

fn kind(code: u8) -> Result<Kind, String> {
    use Kind::*;
    [
        Start, Waypoint, Cone, Ramp, Bumps, Grass, Glide, Landing, Detour, Finish,
    ]
    .get(code as usize)
    .copied()
    .ok_or_else(|| format!("未知元素 {code}"))
}
fn phase(code: u8) -> Result<Phase, String> {
    use Phase::*;
    [Ready, Ground, Takeoff, Glide, Landing, Failed, Finished]
        .get(code as usize)
        .copied()
        .ok_or_else(|| format!("未知阶段 {code}"))
}

fn binary(frame: &[u8]) -> Result<Report, String> {
    if frame.len() != FRAME_LEN || !frame.starts_with(&HEADER) {
        return Err("TC 回传帧头、版本或长度不正确".into());
    }
    let u16_at = |i| u16::from_le_bytes([frame[i], frame[i + 1]]);
    let u32_at = |i| u32::from_le_bytes([frame[i], frame[i + 1], frame[i + 2], frame[i + 3]]);
    let mm = |i| (u32_at(i) as i32) as f32 / 1000.;
    let angle = |i| Some((u16_at(i) as i16) as f32 / 100.);
    if crc16(&frame[..56]) != u16_at(56) {
        return Err("TC 回传 CRC16 错误".into());
    }
    let flags = frame[21];
    if flags & !15 != 0 {
        return Err("回传保留位非零".into());
    }
    let report = Report {
        seq: u16_at(4),
        time_ms: u32_at(8),
        reference: (flags & 1 != 0).then(|| Reference {
            seq: u16_at(6),
            time_ms: u32_at(12),
        }),
        index: (u16_at(16) != u16::MAX).then(|| u16_at(16)),
        kind: kind(frame[18])?,
        phase: phase(frame[19])?,
        decision: frame[20],
        reason: Some(u16_at(22)),
        position: (flags & 2 != 0).then(|| [mm(24), mm(28)]),
        z: Some(mm(32)),
        speed: Some(mm(36)),
        yaw: angle(40),
        pitch: angle(42),
        roll: angle(44),
        steer: angle(46),
        throttle: Some((u16_at(48) as i16) as f32 / 10.),
        brake: Some(u16_at(50) as f32 / 10.),
        flap: angle(52),
        battery_mv: (u16_at(54) != 0).then(|| u16_at(54)),
        gps_valid: Some(flags & 4 != 0),
        failsafe: Some(flags & 8 != 0),
    };
    report.validate()?;
    Ok(report)
}

/// Incremental bounded decoder. Rejects bad candidates, retaining any suffix
/// that can start a new binary frame. ASCII overflows discard until LF.
#[derive(Default)]
pub struct Decoder {
    template: Option<Template>,
    buffer: Vec<u8>,
    overflow: bool,
    pub rejected: u64,
    pub discarded: u64,
    pub last_error: Option<String>,
    pub latest_bytes: Vec<u8>,
}

impl Decoder {
    pub fn new(template: Option<&str>) -> Result<Self, String> {
        Ok(Self {
            template: template.map(Template::compile).transpose()?,
            ..Self::default()
        })
    }

    fn reject(&mut self, msg: String) {
        self.rejected += 1;
        self.last_error = Some(msg);
    }

    pub fn feed(&mut self, input: &[u8], mut receive: impl FnMut(Report)) {
        for &b in input {
            if self.template.is_some() {
                if b == b'\n' {
                    if !self.overflow && !self.buffer.is_empty() {
                        let result = self.template.as_ref().unwrap().parse(&self.buffer);
                        match result {
                            Ok(report) => {
                                self.latest_bytes.clone_from(&self.buffer);
                                receive(report);
                            }
                            Err(err) => self.reject(err),
                        }
                    }
                    self.overflow = false;
                    self.buffer.clear();
                } else if self.overflow {
                    self.discarded += 1;
                } else if self.buffer.len() >= MAX_LINE {
                    self.discarded += (self.buffer.len() + 1) as u64;
                    self.buffer.clear();
                    self.overflow = true;
                    self.reject("ASCII 行过长".into());
                } else {
                    self.buffer.push(b);
                }
                continue;
            }
            self.buffer.push(b);
            if self.buffer.len() == FRAME_LEN {
                match binary(&self.buffer) {
                    Ok(report) => {
                        self.latest_bytes.clone_from(&self.buffer);
                        receive(report);
                        self.buffer.clear();
                        continue;
                    }
                    Err(e) => self.reject(e),
                }
                self.buffer.remove(0);
                self.discarded += 1;
            }
            // The prefix test is bounded by the 4-byte header. Avoid a scan
            // over payload bytes while waiting for the rest of a good frame.
            while !self.buffer.is_empty() {
                let n = self.buffer.len().min(HEADER.len());
                if self.buffer[..n] == HEADER[..n] {
                    break;
                }
                if self.buffer.starts_with(&HEADER[..2]) {
                    self.reject("TC 回传版本或长度错误".into());
                }
                self.buffer.remove(0);
                self.discarded += 1;
            }
        }
    }

    pub fn incomplete(&self) -> bool {
        self.overflow || !self.buffer.is_empty()
    }
}

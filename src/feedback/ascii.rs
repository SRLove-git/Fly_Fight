use super::{MAX_LINE, Reference, Report, crc16, kind, phase};
use std::str::FromStr;

const REQUIRED: [&str; 6] = ["seq", "time_ms", "index", "kind", "phase", "decision"];
const OPTIONAL: [&str; 17] = [
    "has_ref",
    "echo_seq",
    "echo_ms",
    "reason",
    "position_valid",
    "x",
    "y",
    "z",
    "speed",
    "yaw",
    "pitch",
    "roll",
    "steer",
    "throttle",
    "brake",
    "flap",
    "battery_mv",
];

#[derive(Clone, Debug)]
struct Slot {
    key: String,
    scale: Option<f32>,
    separator: String,
}

#[derive(Clone, Debug)]
pub struct Template {
    prefix: String,
    slots: Vec<Slot>,
}

fn unit(field: &str) -> (&str, Option<f32>) {
    match field {
        "x_mm" | "y_mm" | "z_mm" | "speed_mm_s" => (field.split('_').next().unwrap(), Some(1000.)),
        "yaw_cdeg" | "pitch_cdeg" | "roll_cdeg" | "steer_cdeg" | "flap_cdeg" => {
            (field.strip_suffix("_cdeg").unwrap(), Some(100.))
        }
        "throttle_pm" | "brake_pm" => (field.strip_suffix("_pm").unwrap(), Some(10.)),
        _ => (field, None),
    }
}

impl Template {
    /// The port always frames ASCII by LF. Literal field delimiters make
    /// matching deterministic and avoid evaluating user-supplied expressions.
    pub fn compile(source: &str) -> Result<Self, String> {
        let src = source.trim_end_matches(['\r', '\n']);
        let src = src
            .strip_suffix(r"\r\n")
            .or_else(|| src.strip_suffix(r"\n"))
            .unwrap_or(src);
        let src = src.replace(r"\t", "\t");
        if src.len() > MAX_LINE || !src.bytes().all(|b| b == b'\t' || (32..=126).contains(&b)) {
            return Err("接收模板应为单行可打印 ASCII，最长 512 字节".into());
        }
        let mut parts = src.split('{');
        let prefix = parts.next().unwrap().to_owned();
        if prefix.contains('}') {
            return Err("前缀包含多余右花括号".into());
        }
        let mut slots: Vec<Slot> = Vec::new();
        for part in parts {
            let (field, sep) = part.split_once('}').ok_or("模板缺少右花括号")?;
            let (key, scale) = unit(field);
            if !(REQUIRED.contains(&key)
                || OPTIONAL.contains(&key)
                || ["gps_valid", "failsafe", "crc16"].contains(&key))
            {
                return Err(format!("未知接收字段 {{{field}}}"));
            }
            if slots.iter().any(|s| s.key == key) {
                return Err(format!("重复接收字段 {{{key}}}"));
            }
            if sep.contains('}')
                || sep
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E'))
            {
                return Err("字段后需要明确的分隔符，例如逗号或竖线".into());
            }
            if let Some(last) = slots.last() {
                if last.separator.is_empty() {
                    return Err("相邻字段之间需要分隔符".into());
                }
                if last.key == "crc16" {
                    return Err("CRC16 只能出现在最后".into());
                }
            }
            if key == "crc16" && !sep.is_empty() {
                return Err("CRC16 后只允许换行".into());
            }
            slots.push(Slot {
                key: key.into(),
                scale,
                separator: sep.into(),
            });
        }
        let has = |k: &str| slots.iter().any(|s| s.key == k);
        for name in REQUIRED {
            if !has(name) {
                return Err(format!("接收模板缺少 {{{name}}}"));
            }
        }
        if has("x") != has("y") || (has("position_valid") && !has("x")) {
            return Err("位置需要 X、Y 两个坐标".into());
        }
        if has("echo_seq") != has("echo_ms") || (has("has_ref") && !has("echo_seq")) {
            return Err("仿真关联需要 {echo_seq} 和 {echo_ms}".into());
        }
        Ok(Self { prefix, slots })
    }

    pub fn parse(&self, bytes: &[u8]) -> Result<Report, String> {
        if !bytes.is_ascii() || bytes.len() > MAX_LINE {
            return Err("接收帧应为 512 字节以内的 ASCII".into());
        }
        let line = std::str::from_utf8(bytes).unwrap();
        let line = line.strip_suffix('\n').unwrap_or(line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let mut rest = line.strip_prefix(&self.prefix).ok_or("接收帧前缀不匹配")?;
        let mut fields = Vec::with_capacity(self.slots.len());
        for slot in &self.slots {
            let start = line.len() - rest.len();
            let (raw, tail) = if slot.separator.is_empty() {
                (rest, "")
            } else {
                rest.split_once(&slot.separator)
                    .ok_or_else(|| format!("{} 后的分隔符不匹配", slot.key))?
            };
            rest = tail;
            if slot.key == "crc16" {
                if raw.len() != 4
                    || !raw.as_bytes().iter().all(u8::is_ascii_hexdigit)
                    || u16::from_str_radix(raw, 16).ok() != Some(crc16(&line.as_bytes()[..start]))
                {
                    return Err("ASCII 回传 CRC16 错误".into());
                }
            } else {
                fields.push((slot, raw.trim()));
            }
        }
        if !rest.is_empty() {
            return Err("接收帧存在多余内容".into());
        }
        let f = Fields(fields);
        let position = match (f.number("x")?, f.number("y")?) {
            (Some(x), Some(y)) if f.flag("position_valid")?.unwrap_or(true) => Some([x, y]),
            _ => None,
        };
        let reference = match (f.int("echo_seq")?, f.int("echo_ms")?) {
            (Some(seq), Some(time_ms)) if f.flag("has_ref")?.unwrap_or(true) => {
                Some(Reference { seq, time_ms })
            }
            _ => None,
        };
        let index = f.required("index")?;
        let report = Report {
            seq: f.required("seq")?,
            time_ms: f.required("time_ms")?,
            reference,
            index: (index != u16::MAX).then_some(index),
            kind: kind(f.required("kind")?)?,
            phase: phase(f.required("phase")?)?,
            decision: f.required("decision")?,
            reason: f.int("reason")?,
            position,
            z: f.number("z")?,
            speed: f.number("speed")?,
            yaw: f.number("yaw")?,
            pitch: f.number("pitch")?,
            roll: f.number("roll")?,
            steer: f.number("steer")?,
            throttle: f.number("throttle")?,
            brake: f.number("brake")?,
            flap: f.number("flap")?,
            battery_mv: f.int("battery_mv")?.filter(|&v| v > 0),
            gps_valid: f.flag("gps_valid")?,
            failsafe: f.flag("failsafe")?,
        };
        report.validate()?;
        Ok(report)
    }
}

struct Fields<'a>(Vec<(&'a Slot, &'a str)>);
impl Fields<'_> {
    fn int<T: FromStr>(&self, key: &str) -> Result<Option<T>, String> {
        self.0
            .iter()
            .find(|(s, _)| s.key == key)
            .map(|(_, v)| v.parse::<T>().map_err(|_| format!("字段 {key} 无效")))
            .transpose()
    }
    fn required<T: FromStr>(&self, key: &str) -> Result<T, String> {
        self.int(key)?.ok_or_else(|| format!("缺少 {key}"))
    }
    fn flag(&self, key: &str) -> Result<Option<bool>, String> {
        match self.int::<u8>(key)? {
            None => Ok(None),
            Some(n @ 0..=1) => Ok(Some(n == 1)),
            _ => Err(format!("{key} 只能是 0 或 1")),
        }
    }
    fn number(&self, key: &str) -> Result<Option<f32>, String> {
        let Some((s, v)) = self.0.iter().find(|(s, _)| s.key == key) else {
            return Ok(None);
        };
        let value = if let Some(scale) = s.scale {
            v.parse::<i32>().ok().map(|n| n as f32 / scale)
        } else {
            v.parse::<f32>().ok()
        };
        value
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| format!("字段 {key} 数值无效"))
    }
}

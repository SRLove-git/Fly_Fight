//! Fly Fight bench telemetry. The binary format is shared with firmware/tc/ff_tc.c.

use crate::sim::Sample;

pub const FRAME_LEN: usize = 52;
pub const DEFAULT_TEMPLATE: &str =
    r"$FF,{seq},{time_ms},{x},{y},{z},{speed},{yaw},{phase},{kind},{gps_valid}\r\n";
const MAX_ASCII: usize = 512;

/// Encode exactly one UART frame. Use the same path for preview, logging and TX.
pub fn encode(sample: &Sample, seq: u16, template: Option<&str>) -> Result<Vec<u8>, String> {
    match template {
        None => binary(sample, seq),
        Some(text) => ascii(sample, seq, text),
    }
}

pub(crate) fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0xffff_u16;
    for &byte in bytes {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn binary(s: &Sample, seq: u16) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(FRAME_LEN);
    out.extend([0xa5, 0x5a, 1, FRAME_LEN as u8]);
    out.extend(seq.to_le_bytes());
    let index = u16::try_from(s.index).map_err(|_| "元素编号超过 65535")?;
    out.extend(index.to_le_bytes());
    out.extend(s.time_ms.to_le_bytes());

    // Round in f64 before narrowing so integer limits are represented exactly.
    macro_rules! fixed {
        ($field:ident, $ty:ty, $scale:literal) => {{
            let v = (f64::from(s.$field) * $scale).round();
            if !v.is_finite() || v < <$ty>::MIN as f64 || v > <$ty>::MAX as f64 {
                return Err(format!("{} 超出 TC v1 编码范围", stringify!($field)));
            }
            out.extend((v as $ty).to_le_bytes());
        }};
    }
    fixed!(x, i32, 1000.0);
    fixed!(y, i32, 1000.0);
    fixed!(z, i32, 1000.0);
    fixed!(distance, u32, 1000.0);
    fixed!(speed, i32, 1000.0);
    fixed!(yaw_rate, i32, 100.0);
    fixed!(accel, i32, 1000.0);
    fixed!(yaw, i16, 100.0);
    fixed!(pitch, i16, 100.0);
    fixed!(roll, i16, 100.0);
    out.extend([s.kind as u8, s.phase as u8, u8::from(s.gps_valid), 0]);
    out.extend(crc16(&out).to_le_bytes());
    debug_assert_eq!(out.len(), FRAME_LEN);
    Ok(out)
}

fn ascii(s: &Sample, seq: u16, template: &str) -> Result<Vec<u8>, String> {
    if !template.is_ascii() || template.is_empty() {
        return Err("请填写非空 ASCII 模板".into());
    }
    let mut out = String::new();
    let mut rest = template;
    while let Some(&byte) = rest.as_bytes().first() {
        rest = &rest[1..]; // The template was checked for ASCII.
        match byte {
            b'\\' => {
                out.push(match rest.as_bytes().first() {
                    Some(b'r') => '\r',
                    Some(b'n') => '\n',
                    Some(b't') => '\t',
                    Some(b'\\') => '\\',
                    _ => return Err(r"仅支持 \r \n \t 和 \\ 转义".into()),
                });
                rest = &rest[1..];
            }
            b'{' | b'}' if rest.starts_with(char::from(byte)) => {
                out.push(char::from(byte));
                rest = &rest[1..];
            }
            b'{' => {
                let (key, remaining) = rest.split_once('}').ok_or("模板缺少右花括号")?;
                rest = remaining;
                let value = if key == "crc16" {
                    format!("{:04X}", crc16(out.as_bytes()))
                } else {
                    field(s, seq, key)?
                };
                out.push_str(&value);
            }
            b'}' => return Err("模板中存在多余的右花括号".into()),
            b' '..=b'~' | b'\r' | b'\n' | b'\t' => out.push(char::from(byte)),
            _ => return Err("模板含不支持的 ASCII 控制字符".into()),
        }
        if out.len() > MAX_ASCII {
            return Err(format!("ASCII 帧超过 {MAX_ASCII} 字节"));
        }
    }
    Ok(out.into_bytes())
}

fn field(s: &Sample, seq: u16, key: &str) -> Result<String, String> {
    let (name, precision) = match key.split_once(':') {
        Some((name, spec)) => match spec.as_bytes() {
            [b'.', digit @ b'0'..=b'6'] => (name, usize::from(*digit - b'0')),
            _ => return Err("小数格式示例 {speed:.2}，支持 0 至 6 位".into()),
        },
        None => (key, 3),
    };
    let value = match name {
        "x" => s.x,
        "y" => s.y,
        "z" => s.z,
        "speed" => s.speed,
        "yaw" => s.yaw,
        "pitch" => s.pitch,
        "roll" => s.roll,
        "yaw_rate" => s.yaw_rate,
        "accel" => s.accel,
        "distance" => s.distance,
        _ => {
            return Ok(match key {
                "seq" => seq.to_string(),
                "time_ms" => s.time_ms.to_string(),
                "index" => s.index.to_string(),
                "kind" => (s.kind as u8).to_string(),
                "phase" => (s.phase as u8).to_string(),
                "gps_valid" => u8::from(s.gps_valid).to_string(),
                _ => return Err(format!("未知字段或格式错误 {{{key}}}")),
            });
        }
    };
    if !value.is_finite() {
        return Err(format!("{name} 数值无效"));
    }
    Ok(format!("{value:.precision$}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{Kind, Phase};

    fn sample() -> Sample {
        Sample {
            time_ms: 123456,
            x: -1.25,
            y: 3.75,
            z: 0.125,
            distance: 65.75,
            speed: 12.5,
            yaw_rate: 360.25,
            accel: -1.375,
            yaw: -100.25,
            pitch: 3.5,
            roll: -1.25,
            index: 6,
            kind: Kind::Glide,
            phase: Phase::Glide,
            gps_valid: true,
        }
    }

    #[test]
    fn matches_firmware_fixture() {
        assert_eq!(crc16(b"123456789"), 0x29b1);
        let expected: Vec<_> = include_str!("../firmware/tc/sample_v1.inc")
            .split(',')
            .map(|lit| u8::from_str_radix(lit.trim().trim_start_matches("0x"), 16).unwrap())
            .collect();
        assert_eq!(expected.len(), FRAME_LEN);
        assert_eq!(encode(&sample(), 0x1234, None).unwrap(), expected);
    }

    #[test]
    fn binary_rejects_invalid_samples() {
        for invalid in [
            Sample {
                pitch: 380.,
                ..sample()
            },
            Sample {
                distance: -1.,
                ..sample()
            },
            Sample {
                index: 65536,
                ..sample()
            },
            Sample {
                speed: f32::NAN,
                ..sample()
            },
            Sample {
                x: f32::MAX,
                ..sample()
            },
        ] {
            assert!(encode(&invalid, 0, None).is_err());
        }
    }

    #[test]
    fn ascii_fields_formatting_and_escapes() {
        let render = |t| encode(&sample(), 9, Some(t)).unwrap();
        assert_eq!(
            render(DEFAULT_TEMPLATE),
            b"$FF,9,123456,-1.250,3.750,0.125,12.500,-100.250,3,6,1\r\n"
        );
        assert_eq!(
            render(r"{{{index}}}\t{pitch:.1},{roll:.2},{yaw_rate},{accel},{distance:.0}\\"),
            b"{6}\t3.5,-1.25,360.250,-1.375,66\\"
        );
        assert_eq!(render("123456789{crc16}"), b"12345678929B1");
    }

    #[test]
    fn malformed_templates_fail_before_tx() {
        for t in [
            "",
            "非 ASCII",
            "\0",
            "{",
            "}",
            "{}",
            "{x:.7}",
            "{seq:.1}",
            "{foo}",
            "\\",
            r"\q",
            &"A".repeat(MAX_ASCII + 1),
        ] {
            assert!(encode(&sample(), 0, Some(t)).is_err(), "{t:?}");
        }
    }
}

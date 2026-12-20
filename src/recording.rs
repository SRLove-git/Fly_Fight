//! Offline analysis uses the exact same decoder, units and event detection as a live link.
use crate::{
    feedback::Decoder,
    monitor::{Log, MAX_ROWS, Record, Tracker},
    sim::Track,
};
use serde::{Deserialize, Serialize};
use std::io::Write;

#[derive(Serialize, Deserialize)]
pub struct Recording {
    pub version: u8,
    pub track: Track,
    pub rows: Vec<Record>,
}

impl Recording {
    pub fn from_log(track: &Track, log: &Log) -> Self {
        Self {
            version: 1,
            track: track.clone(),
            rows: log.rows().iter().copied().collect(),
        }
    }

    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let file: Self =
            serde_json::from_slice(bytes).map_err(|e| format!("记录格式错误 · {e}"))?;
        if file.version != 1 {
            return Err("未知的回放格式版本".into());
        }
        file.track.validate()?;
        if file.rows.is_empty() || file.rows.len() > MAX_ROWS {
            return Err(format!("回放要求 1 至 {MAX_ROWS} 帧"));
        }
        let mut last = 0;
        let mut run = 0;
        for row in &file.rows {
            row.report.validate()?;
            if row.run < run || row.at_ms < last || row.at_ms > u64::from(u32::MAX) * 100 {
                return Err("回放时间轴无效".into());
            }
            run = row.run;
            last = row.at_ms;
            if let Some(s) = row.stimulus
                && (s.sample.index >= 512
                    || row
                        .report
                        .reference
                        .is_none_or(|r| r.time_ms != s.sample.time_ms))
            {
                return Err("回放记录中的仿真输入与引用不一致".into());
            }
        }
        Ok(file)
    }

    /// A raw capture has no host timestamps. Rebuild an elapsed clock using the
    /// device's wrapping millisecond counter; start a new run on a reboot.
    pub fn from_wire(
        track: &Track,
        bytes: &[u8],
        template: Option<&str>,
    ) -> Result<(Self, String), String> {
        let mut decoder = Decoder::new(template)?;
        let mut tracker = Tracker::default();
        tracker.new_run();
        let mut rows: Vec<Record> = Vec::new();
        let mut at = 0u64;
        let mut append = |r: crate::feedback::Report| {
            if rows.len() > MAX_ROWS {
                return;
            }
            let mut next = at;
            if let Some(prev) = rows.last() {
                let delta = r.time_ms.wrapping_sub(prev.report.time_ms);
                if delta <= i32::MAX as u32 {
                    next += u64::from(delta);
                } else {
                    next += 1;
                }
            }
            if let Some(row) = tracker.accept(r, next) {
                at = next;
                rows.push(row);
            }
        };
        decoder.feed(bytes, &mut append);
        if template.is_some() && decoder.incomplete() {
            decoder.feed(b"\n", append);
        }
        if rows.is_empty() {
            return Err(decoder
                .last_error
                .unwrap_or_else(|| "没有有效回传帧，请检查文件与接收模板".into()));
        }
        if rows.len() > MAX_ROWS {
            return Err(format!("回放文件超过 {MAX_ROWS} 帧，请先分段"));
        }
        let skip = tracker.counters.duplicate + tracker.counters.out_of_order + decoder.rejected;
        let warning = if skip > 0 || decoder.discarded > 0 || decoder.incomplete() {
            format!(
                "已跳过 {skip} 帧，丢弃 {} 字节{}",
                decoder.discarded,
                if decoder.incomplete() {
                    "，末帧不完整"
                } else {
                    ""
                }
            )
        } else {
            String::new()
        };
        Ok((
            Self {
                version: 1,
                track: track.clone(),
                rows,
            },
            warning,
        ))
    }

    pub fn into_log(self) -> (Track, Log) {
        let mut log = Log::default();
        for r in self.rows {
            log.push(r);
        }
        (self.track, log)
    }

    pub fn write_csv(&self, mut dst: impl Write) -> std::io::Result<()> {
        writeln!(
            dst,
            "run,host_ms,seq,mcu_ms,index,kind,phase,decision,reason,x_m,y_m,z_m,speed_m_s,yaw_deg,pitch_deg,roll_deg,steer_deg,throttle_pct,brake_pct,flap_deg,battery_mv,gps_valid,failsafe,echo_seq,echo_ms,input_index,input_kind,input_phase,input_speed_m_s,roundtrip_ms"
        )?;
        fn field(v: Option<impl ToString>) -> String {
            v.map(|f| f.to_string()).unwrap_or_default()
        }
        for row in &self.rows {
            let r = row.report;
            let input = row.stimulus.map(|s| s.sample);
            let line = [
                row.run.to_string(),
                row.at_ms.to_string(),
                r.seq.to_string(),
                r.time_ms.to_string(),
                field(r.index),
                (r.kind as u8).to_string(),
                (r.phase as u8).to_string(),
                r.decision.to_string(),
                field(r.reason),
                field(r.position.map(|p| p[0])),
                field(r.position.map(|p| p[1])),
                field(r.z),
                field(r.speed),
                field(r.yaw),
                field(r.pitch),
                field(r.roll),
                field(r.steer),
                field(r.throttle),
                field(r.brake),
                field(r.flap),
                field(r.battery_mv),
                field(r.gps_valid.map(u8::from)),
                field(r.failsafe.map(u8::from)),
                field(r.reference.map(|r| r.seq)),
                field(r.reference.map(|r| r.time_ms)),
                field(input.map(|s| s.index)),
                field(input.map(|s| s.kind as u8)),
                field(input.map(|s| s.phase as u8)),
                field(input.map(|s| s.speed)),
                field(row.stimulus.map(|s| s.latency_ms)),
            ];
            writeln!(dst, "{}", line.join(","))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ROUND_TRIP, feedback::SIMPLE_TEMPLATE};
    #[test]
    fn round_trip_log_preserves_every_report_and_csv_headers() {
        let track = serde_json::from_str(ROUND_TRIP).unwrap();
        let (rec, note) =
            Recording::from_wire(&track, include_bytes!("../samples/demo.bin"), None).unwrap();
        assert!(note.is_empty());
        let json = serde_json::to_vec(&rec).unwrap();
        let loaded = Recording::read(&json).unwrap();
        assert_eq!(rec.rows, loaded.rows);
        assert_eq!(rec.rows.last().unwrap().at_ms, 24710);
        let mut bytes = Vec::new();
        loaded.write_csv(&mut bytes).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert_eq!(text.lines().count(), 1238);
        assert!(text.lines().all(|r| r.split(',').count() == 30));
        assert!(text.lines().nth(1).unwrap().ends_with(",,,,,,,"));
    }
    #[test]
    fn ascii_import_uses_board_time_and_skips_corruption() {
        let track = serde_json::from_str(ROUND_TRIP).unwrap();
        let data = b"bad\n$D,65535,4294967295,2,3,1,1,10,0,50\n$D,0,19,3,1,1,2,10,0,30";
        let (rec, msg) = Recording::from_wire(&track, data, Some(SIMPLE_TEMPLATE)).unwrap();
        assert!(!msg.is_empty());
        assert_eq!(rec.rows.len(), 2);
        assert_eq!(rec.rows[1].at_ms, 20);
        assert!(Recording::from_wire(&track, data, None).is_err());
    }
}

//! Match decisions to actual writes. Keep time in the host's monotonic domain
//! separate from both the simulation clock and the MCU clock.
use crate::{
    feedback::{Reference, Report},
    sim::Sample,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const MAX_ROWS: usize = 100_000;
const MAX_PENDING: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stimulus {
    pub sample: Sample,
    pub latency_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub at_ms: u64,
    pub run: u32,
    pub report: Report,
    pub stimulus: Option<Stimulus>,
}

impl Record {
    /// Index in the *input* track when there is an exact match, otherwise
    /// retain the board's own index. Never guess based on current PC location.
    pub fn node(&self) -> Option<usize> {
        self.stimulus
            .map(|s| s.sample.index)
            .or_else(|| self.report.index.map(usize::from))
    }

    pub fn changed_from(&self, prev: &Self) -> bool {
        let a = self.report;
        let b = prev.report;
        let expected = |r: &Self| {
            r.stimulus
                .map(|s| (s.sample.index, s.sample.phase, s.sample.kind))
        };
        self.run != prev.run
            || expected(self) != expected(prev)
            || a.reference.is_some() != b.reference.is_some()
            || a.index != b.index
            || a.kind != b.kind
            || a.phase != b.phase
            || a.decision != b.decision
            || a.reason != b.reason
            || a.failsafe != b.failsafe
            || a.gps_valid != b.gps_valid
            || a.position.is_some() != b.position.is_some()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Counters {
    pub accepted: u64,
    pub matched: u64,
    pub unmatched: u64,
    pub duplicate: u64,
    pub out_of_order: u64,
    pub lost: u64,
    pub restarts: u64,
}

#[derive(Default)]
pub struct Tracker {
    pending: VecDeque<(u16, Sample, u64)>,
    last: Option<(u16, u32, u64)>,
    pub counters: Counters,
    run: u32,
}

impl Tracker {
    pub fn sent(&mut self, seq: u16, sample: Sample, now: u64) {
        if self.pending.len() == MAX_PENDING {
            self.pending.pop_front();
        }
        self.pending.push_back((seq, sample, now));
    }

    pub fn new_run(&mut self) {
        self.run = self.run.saturating_add(1);
        self.pending.clear();
        self.last = None;
    }

    pub fn run(&self) -> u32 {
        self.run
    }

    fn find(&self, reference: Reference, now: u64) -> Option<Stimulus> {
        self.pending
            .iter()
            .rev()
            .find(|(n, s, _)| *n == reference.seq && s.time_ms == reference.time_ms)
            .map(|(_, s, t)| Stimulus {
                sample: *s,
                latency_ms: now.saturating_sub(*t),
            })
    }

    pub fn accept(&mut self, r: Report, now: u64) -> Option<Record> {
        if let Some((seq, clock, arrived)) = self.last {
            let gap = r.seq.wrapping_sub(seq);
            let backwards = r.time_ms.wrapping_sub(clock) > i32::MAX as u32;
            if gap == 0 && r.time_ms == clock {
                self.counters.duplicate += 1;
                return None;
            }
            // Short out-of-order bursts are not reboots. A reboot normally
            // resets both counters, or follows a long silence.
            let restart = (backwards
                && r.seq < 4
                && r.time_ms < 2000
                && clock > r.time_ms.saturating_add(500))
                || ((backwards || gap > 32767 || gap == 0) && now.saturating_sub(arrived) > 1500);
            if restart {
                self.counters.restarts += 1;
                self.run = self.run.saturating_add(1);
            } else if backwards || gap > 32767 || gap == 0 {
                self.counters.out_of_order += 1;
                return None;
            } else {
                self.counters.lost += u64::from(gap - 1);
            }
        }
        self.last = Some((r.seq, r.time_ms, now));
        self.counters.accepted += 1;
        let stimulus = r.reference.and_then(|key| self.find(key, now));
        if stimulus.is_some() {
            self.counters.matched += 1;
        } else if r.reference.is_some() {
            self.counters.unmatched += 1;
        }
        Some(Record {
            at_ms: now,
            run: self.run,
            report: r,
            stimulus,
        })
    }
}

/// Stable row numbers keep a frozen cursor fixed while old data is evicted.
/// Every row is retained for scrubbing, transition indices for fast browsing.
#[derive(Default)]
pub struct Log {
    first: u64,
    rows: VecDeque<Record>,
    changes: VecDeque<u64>,
}

impl Log {
    pub fn push(&mut self, record: Record) {
        let id = self.first + self.rows.len() as u64;
        if self
            .rows
            .back()
            .is_none_or(|prev| record.changed_from(prev))
        {
            self.changes.push_back(id);
        }
        self.rows.push_back(record);
        if self.rows.len() > MAX_ROWS {
            if self.changes.front() == Some(&self.first) {
                self.changes.pop_front();
            }
            self.rows.pop_front();
            self.first += 1;
            if self.changes.front() != Some(&self.first) {
                self.changes.push_front(self.first);
            }
        }
    }
    pub fn first_id(&self) -> u64 {
        self.first
    }
    pub fn last_id(&self) -> u64 {
        self.first + (self.rows.len().saturating_sub(1)) as u64
    }
    pub fn get(&self, id: u64) -> Option<&Record> {
        self.rows
            .get(usize::try_from(id.checked_sub(self.first)?).ok()?)
    }
    pub fn rows(&self) -> &VecDeque<Record> {
        &self.rows
    }
    pub fn changes(&self) -> &VecDeque<u64> {
        &self.changes
    }
    pub fn at_time(&self, t: u64) -> u64 {
        self.first
            + self
                .rows
                .partition_point(|r| r.at_ms <= t)
                .saturating_sub(1) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ROUND_TRIP,
        feedback::{SIMPLE_TEMPLATE, Template},
        sim::{Route, Simulation, Track},
    };
    fn sample() -> Sample {
        let t: Track = serde_json::from_str(ROUND_TRIP).unwrap();
        Simulation::new(&Route::new(&t).unwrap()).sample
    }
    fn report(seq: u16, clock: u32) -> Report {
        Template::compile(SIMPLE_TEMPLATE)
            .unwrap()
            .parse(format!("$D,{seq},{clock},4,6,3,6,10,2.5,30").as_bytes())
            .unwrap()
    }

    #[test]
    fn late_decision_matches_sent_frame_not_current_position() {
        let mut t = Tracker::default();
        let mut s = sample();
        s.time_ms = 800;
        s.index = 1;
        t.sent(65535, s, 10);
        s.time_ms = 820;
        s.index = 2;
        t.sent(0, s, 30);
        let mut r = report(1, 30);
        r.reference = Some(Reference {
            seq: 65535,
            time_ms: 800,
        });
        let row = t.accept(r, 70).unwrap();
        assert_eq!(row.node(), Some(1));
        assert_eq!(row.report.index, Some(4));
        assert_eq!(row.stimulus.unwrap().latency_ms, 60);
        r.seq = 2;
        r.reference.as_mut().unwrap().time_ms = 820;
        assert_eq!(t.accept(r, 75).unwrap().stimulus, None);
        assert_eq!(t.counters.unmatched, 1);
        t.new_run();
        r.reference.as_mut().unwrap().time_ms = 800;
        assert_eq!(t.accept(r, 76).unwrap().stimulus, None);
    }

    #[test]
    fn duplicate_loss_wrap_and_board_restart() {
        let mut t = Tracker::default();
        assert!(t.accept(report(65535, u32::MAX), 0).is_some());
        assert!(t.accept(report(0, 0), 1).is_some());
        assert!(t.accept(report(0, 0), 2).is_none());
        assert!(t.accept(report(2, 1000), 3).is_some());
        assert!(t.accept(report(1, 990), 4).is_none());
        assert!(t.accept(report(0, 0), 5).is_some());
        assert_eq!(t.counters.lost, 1);
        assert_eq!(t.counters.duplicate, 1);
        assert_eq!(t.counters.out_of_order, 1);
        assert_eq!(t.counters.restarts, 1);
    }

    #[test]
    fn history_is_bounded_and_indexes_changes_only() {
        let mut l = Log::default();
        let mut row = Tracker::default().accept(report(1, 1), 0).unwrap();
        for i in 0..MAX_ROWS + 10 {
            row.at_ms = i as u64;
            if i == 23 {
                row.report.decision = 9;
            }
            if i == 31 {
                row.report.failsafe = Some(true);
            }
            l.push(row);
        }
        assert_eq!(l.changes(), &VecDeque::from([10, 23, 31]));
        assert_eq!(l.at_time(24), 24);
        assert!(l.get(9).is_none());
        assert_eq!(l.rows().len(), MAX_ROWS);
    }
}

//! UI state for freezing and replaying reports. The worker never waits for a
//! file dialog, a plot or a table to finish drawing.
use crate::editor::Editor;
use fly_fight::{
    ROUND_TRIP,
    monitor::{Log, Record},
    recording::Recording,
    runtime::{Mode, View},
    sim::Track,
};
use rfd::FileDialog;
use std::{
    fs::File,
    io::{BufWriter, Read, Write},
    sync::{Arc, Mutex},
    time::Instant,
};

pub struct Playback {
    pub editor: Editor,
    pub title: String,
    log: Arc<Mutex<Log>>,
    pub playing: bool,
    pub rate: f32,
    clock: Instant,
    position: f64,
}

#[derive(Default)]
pub struct Review {
    pub player: Option<Playback>,
    pub cursor: Option<u64>,
    pub notice: Option<String>,
    pub table: bool,
    pub filter_node: Option<usize>,
    pub filter_decision: Option<u8>,
    pub all_frames: bool,
}

#[derive(Default)]
pub struct Screen {
    pub current: Option<Record>,
    pub id: u64,
    pub first: u64,
    pub last: u64,
    pub count: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    pub events: Vec<(u64, Record)>,
    pub trail: Vec<Option<[f32; 2]>>,
    pub chart: Vec<Record>,
    pub offline: bool,
    pub pinned: bool,
    pub stale: bool,
    pub filter_node: Option<usize>,
}

impl Review {
    pub fn selected_map<'a>(&'a mut self, base: &'a mut Editor) -> &'a mut Editor {
        match self.player.as_mut() {
            Some(p) => &mut p.editor,
            None => base,
        }
    }
    pub fn log(&self, v: &View) -> Arc<Mutex<Log>> {
        self.player
            .as_ref()
            .map_or_else(|| v.rx.log.clone(), |p| p.log.clone())
    }
    pub fn pin(&mut self, id: u64) {
        self.cursor = Some(id);
        if let Some(p) = self.player.as_mut() {
            p.playing = false;
            if let Some(r) = p.log.lock().unwrap().get(id) {
                p.position = r.at_ms as f64;
            }
        }
    }
    pub fn toggle_playback(&mut self) {
        if let Some(p) = self.player.as_mut() {
            p.playing = !p.playing;
            p.clock = Instant::now();
            let log = p.log.lock().unwrap();
            if p.playing && self.cursor == Some(log.last_id()) {
                self.cursor = Some(log.first_id());
                p.position = log.rows().front().unwrap().at_ms as f64;
            }
        }
    }
    pub fn leave(&mut self) {
        self.cursor = None;
        self.player = None;
        self.filter_node = None;
        self.filter_decision = None;
        self.table = false;
        self.notice = None;
    }

    fn install(&mut self, rec: Recording, title: String) -> Result<(), String> {
        let position = rec.rows.first().ok_or("没有回放数据")?.at_ms as f64;
        let (track, log) = rec.into_log();
        let mut editor = Editor::new();
        if !editor.load(&serde_json::to_string(&track).map_err(|e| e.to_string())?) {
            return Err(editor.error.unwrap_or_else(|| "无法加载参考图".into()));
        }
        self.leave();
        self.cursor = Some(0);
        self.player = Some(Playback {
            editor,
            title,
            log: Arc::new(Mutex::new(log)),
            playing: true,
            rate: 1.,
            position,
            clock: Instant::now(),
        });
        Ok(())
    }

    pub fn demo(&mut self) {
        let track = serde_json::from_str(ROUND_TRIP).unwrap();
        let (rec, _) =
            Recording::from_wire(&track, include_bytes!("../samples/demo.bin"), None).unwrap();
        self.install(rec, "示例回放 · 合成数据".into()).unwrap();
    }

    pub fn open(&mut self, track: &Track, template: &str) -> Result<bool, String> {
        let Some(path) = FileDialog::new()
            .add_filter("Fly Fight 记录 / 原始回传", &["json", "bin", "txt"])
            .pick_file()
        else {
            return Ok(false);
        };
        const MAX: u64 = 128 * 1024 * 1024;
        let mut bytes = Vec::new();
        File::open(&path)
            .and_then(|f| f.take(MAX + 1).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX {
            return Err("记录文件超过 128 MiB".into());
        }
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let (rec, msg) = match ext.as_str() {
            "json" => (Recording::read(&bytes)?, String::new()),
            "bin" => Recording::from_wire(track, &bytes, None)?,
            "txt" => Recording::from_wire(track, &bytes, Some(template))?,
            _ => return Err("不支持此文件格式".into()),
        };
        self.install(rec, "文件回放".into())?;
        if !msg.is_empty() {
            self.notice = Some(msg);
        }
        Ok(true)
    }

    pub fn export(&mut self, v: &View, track: &Track, csv: bool) {
        let source = self.log(v);
        let track = self
            .player
            .as_ref()
            .map(|p| &p.editor.track)
            .unwrap_or(track);
        let rec = Recording::from_log(track, &source.lock().unwrap());
        if rec.rows.is_empty() {
            self.notice = Some("还没有可导出的记录".into());
            return;
        }
        let (name, ext) = if csv {
            ("decisions.csv", "csv")
        } else {
            ("run.fflog.json", "json")
        };
        let Some(path) = FileDialog::new()
            .add_filter("Fly Fight", &[ext])
            .set_file_name(name)
            .save_file()
        else {
            return;
        };
        let result = (|| -> std::io::Result<()> {
            let mut dest = BufWriter::new(File::create(&path)?);
            if csv {
                rec.write_csv(&mut dest)?;
            } else {
                serde_json::to_writer(&mut dest, &rec)?;
            }
            dest.flush()
        })();
        self.notice = Some(match result {
            Ok(()) => format!("已导出 {} 帧", rec.rows.len()),
            Err(e) => format!("导出失败 · {e}"),
        });
    }

    pub fn screen(&mut self, v: &View) -> Screen {
        let shared = self.log(v);
        let log = shared.lock().unwrap();
        let Some(first) = log.rows().front() else {
            self.cursor = None;
            return Screen {
                filter_node: self.filter_node,
                ..Default::default()
            };
        };
        let last = log.rows().back().unwrap();
        if let Some(p) = self.player.as_mut()
            && p.playing
        {
            p.position += p.clock.elapsed().as_secs_f64() * 1000. * f64::from(p.rate);
            p.clock = Instant::now();
            self.cursor = Some(log.at_time(p.position as u64));
            if p.position >= last.at_ms as f64 {
                p.playing = false;
                self.cursor = Some(log.last_id());
            }
        }
        if self.cursor.is_some_and(|id| id < log.first_id()) {
            self.cursor = Some(log.first_id());
            self.notice = Some("早期帧已滚出缓存，已定位至最早保留帧".into());
        }
        let id = self
            .cursor
            .unwrap_or(log.last_id())
            .clamp(log.first_id(), log.last_id());
        let row = log.get(id).unwrap();
        let offline = self.player.is_some();
        let pinned = self.cursor.is_some() && !offline;
        let waiting = !offline && !pinned && v.port.is_some() && row.run != v.rx.run;
        let mut screen = Screen {
            filter_node: self.filter_node,
            current: (!waiting).then_some(*row),
            count: log.rows().len(),
            id,
            first: log.first_id(),
            last: log.last_id(),
            start_ms: first.at_ms,
            end_ms: last.at_ms,
            offline,
            pinned,
            stale: !offline && !pinned && (v.port.is_none() || v.rx.stale()),
            ..Default::default()
        };
        screen.events = log
            .changes()
            .iter()
            .rev()
            .filter(|&&i| !offline || i <= id)
            .filter_map(|&i| log.get(i).map(|r| (i, *r)))
            .filter(|(_, r)| self.filter_node.is_none() || r.node() == self.filter_node)
            .take(100)
            .collect();

        if waiting || v.mode == Mode::Bench {
            return screen;
        }
        let end = (id - log.first_id()) as usize;
        let start = log.rows().partition_point(|r| r.run < row.run);
        let count = end + 1 - start;
        // Keep gaps in the track at GPS/position dropouts and long silences.
        let stride = count.div_ceil(2400);
        let mut prev = None;
        for (j, r) in log.rows().range(start..=end).enumerate() {
            if (prev.is_some_and(|t| r.at_ms > t + 1500) || r.report.position.is_none())
                && matches!(screen.trail.last(), Some(Some(_)))
            {
                screen.trail.push(None);
            }
            if let Some(pos) = r.report.position
                && (j % stride == 0 || j + 1 == count || matches!(screen.trail.last(), Some(None)))
            {
                screen.trail.push(Some(pos));
            }
            prev = Some(r.at_ms);
        }
        screen.chart = log
            .rows()
            .range(start..=end)
            .rev()
            .take_while(|r| row.at_ms - r.at_ms <= 5000)
            .take(2000)
            .copied()
            .collect();
        screen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fly_fight::runtime::Runtime;
    #[test]
    fn offline_scrub_tracks_decision_and_location_gaps() {
        let e = Editor::new();
        let rt = Runtime::new(e.route.clone(), 10.);
        let mut view = rt.view();
        view.mode = Mode::Field;
        let mut review = Review::default();
        review.demo();
        review.pin(416);
        let s = review.screen(&view);
        assert_eq!(s.current.unwrap().report.decision, 6);
        assert!(s.offline && !s.trail.is_empty());
        review.filter_node = Some(4);
        let filtered = review.screen(&view);
        assert!(!filtered.events.is_empty());
        assert!(
            filtered
                .events
                .iter()
                .all(|(id, r)| *id <= 416 && r.node() == Some(4))
        );
        review.pin(710);
        let s = review.screen(&view);
        assert_eq!(s.current.unwrap().report.position, None);
        assert_eq!(s.trail.last(), Some(&None));
        review.pin(800);
        assert!(review.screen(&view).trail.contains(&None));
        review.leave();
        assert!(review.screen(&view).current.is_none());
        assert!(review.filter_node.is_none());
    }
}

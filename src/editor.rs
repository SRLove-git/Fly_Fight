use fly_fight::{
    ROUND_TRIP,
    sim::{Kind, Node, Route, Track},
};
use std::{fs, io::Read, path::Path, sync::Arc};

pub const TOOLS: [Kind; 8] = [
    Kind::Waypoint,
    Kind::Cone,
    Kind::Ramp,
    Kind::Bumps,
    Kind::Grass,
    Kind::Glide,
    Kind::Landing,
    Kind::Detour,
];

pub struct Editor {
    pub track: Track,
    pub route: Arc<Route>,
    pub selected: usize,
    pub tool: Option<Kind>,
    pub dirty: bool,
    pub error: Option<String>,
    undo: Vec<(Track, usize)>,
    redo: Vec<(Track, usize)>,
}

impl Editor {
    pub fn new() -> Self {
        let track = serde_json::from_str(ROUND_TRIP).unwrap();
        let route = Arc::new(Route::new(&track).unwrap());
        Self {
            track,
            route,
            selected: 4,
            tool: None,
            dirty: false,
            error: None,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    fn install(&mut self, track: Track, index: usize, record: bool) -> bool {
        match Route::new(&track) {
            Ok(route) => {
                if record {
                    if self.undo.len() >= 80 {
                        self.undo.remove(0);
                    }
                    self.undo.push((self.track.clone(), self.selected));
                    self.redo.clear();
                }
                self.route = Arc::new(route);
                self.track = track;
                self.selected = index.min(self.track.nodes.len() - 1);
                self.dirty = true;
                self.error = None;
                true
            }
            Err(e) => {
                self.error = Some(e);
                false
            }
        }
    }

    pub fn history(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some((track, index)) = from.pop() {
            to.push((self.track.clone(), self.selected));
            self.install(track, index, false);
            self.tool = None;
        }
    }

    pub fn load(&mut self, json: &str) -> bool {
        match serde_json::from_str::<Track>(json) {
            Ok(mut track) => {
                track.name = track
                    .name
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(48)
                    .collect();
                if self.install(track, 0, true) {
                    self.tool = None;
                    self.dirty = false;
                    return true;
                }
            }
            Err(e) => self.error = Some(format!("JSON 解析失败 · {e}")),
        }
        false
    }

    pub fn insert(&mut self, x: f32, y: f32) {
        let Some(kind) = self.tool else { return };
        let length = match kind {
            Kind::Glide | Kind::Bumps => 7.,
            Kind::Grass => 8.,
            Kind::Ramp | Kind::Detour => 6.,
            Kind::Landing => 5.,
            _ => 1.,
        };
        let mut track = self.track.clone();
        let index = (self.selected + 1).min(track.nodes.len() - 1);
        track.nodes.insert(index, Node { x, y, kind, length });
        if self.install(track, index, true) {
            self.tool = None;
        }
    }

    pub fn change(&mut self, node: Node, begin: bool) -> bool {
        let mut track = self.track.clone();
        track.nodes[self.selected] = node;
        self.install(track, self.selected, begin)
    }

    pub fn internal(&self) -> bool {
        self.selected > 0 && self.selected + 1 < self.track.nodes.len()
    }

    pub fn remove(&mut self) {
        if self.internal() {
            let mut track = self.track.clone();
            track.nodes.remove(self.selected);
            self.install(track, self.selected - 1, true);
        }
    }

    pub fn reorder(&mut self, delta: isize) {
        let index = self.selected.saturating_add_signed(delta);
        if self.internal() && index > 0 && index + 1 < self.track.nodes.len() {
            let mut track = self.track.clone();
            track.nodes.swap(self.selected, index);
            self.install(track, index, true);
        }
    }
}

pub fn read_file(path: &Path, limit: u64) -> Result<String, String> {
    let mut text = String::new();
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    file.take(limit + 1)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() as u64 > limit {
        return Err("文件过大".into());
    }
    if text.starts_with('\u{feff}') {
        text.remove(0);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fly_fight::EMPTY;
    #[test]
    fn placement_validation_and_history() {
        let mut e = Editor::new();
        assert!(e.load(EMPTY));
        e.tool = Some(Kind::Glide);
        e.insert(0., 0.);
        assert!(e.error.is_some());
        assert_eq!(e.track.nodes.len(), 2);
        e.insert(20., 1.);
        e.tool = Some(Kind::Cone);
        e.insert(30., 0.);
        e.reorder(-1);
        assert_eq!(e.track.nodes[1].kind, Kind::Cone);
        e.remove();
        e.history(false);
        assert_eq!(e.track.nodes.len(), 4);
        e.history(true);
        let copy = e.track.clone();
        assert!(!e.load("{}"));
        assert_eq!(e.track, copy);
        assert!(e.load(&serde_json::to_string(&copy).unwrap()));
        assert_eq!(e.track, copy);
    }
}

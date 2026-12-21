use fly_fight::{
    COMPETITION,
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Single(Kind),
    Slalom,
    Turn,
    Flight,
    Bypass,
}

impl Placement {
    pub fn label(self) -> &'static str {
        match self {
            Self::Single(k) => k.label(),
            Self::Slalom => "连续绕桩",
            Self::Turn => "绕锥掉头",
            Self::Flight => "双阶飞渡",
            Self::Bypass => "地面绕行",
        }
    }
}

pub struct Editor {
    pub track: Track,
    pub route: Arc<Route>,
    pub selected: usize,
    pub tool: Option<Placement>,
    pub dirty: bool,
    pub error: Option<String>,
    undo: Vec<(Track, usize)>,
    redo: Vec<(Track, usize)>,
}

impl Editor {
    pub fn new() -> Self {
        let track = serde_json::from_str(COMPETITION).unwrap();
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

    pub fn set_race(&mut self, race: bool) {
        let mut track = self.track.clone();
        track.version = if race { 2 } else { 1 };
        self.tool = None;
        self.install(track, self.selected, true);
    }

    pub fn preview(&self, x: f32, y: f32) -> Vec<Node> {
        let Some(tool) = self.tool else { return vec![] };
        let from = self.track.nodes[self.selected.min(self.track.nodes.len() - 2)];
        let (sin, cos) = (y - from.y).atan2(x - from.x).sin_cos();
        let at = |forward: f32, left: f32, kind, length| Node {
            x: x + forward * cos - left * sin,
            y: y + forward * sin + left * cos,
            kind,
            length,
        };
        let kind = match tool {
            Placement::Single(k) => k,
            Placement::Slalom => {
                return (0..5)
                    .map(|i| {
                        at(
                            i as f32 * 6.,
                            if i % 2 == 0 { 1. } else { -1. },
                            Kind::Cone,
                            1.,
                        )
                    })
                    .collect();
            }
            Placement::Turn => {
                return vec![
                    at(0., 0., Kind::Waypoint, 1.),
                    at(6., 6., Kind::Cone, 1.5),
                    at(0., 12., Kind::Waypoint, 1.),
                ];
            }
            Placement::Flight | Placement::Bypass => {
                return vec![
                    at(
                        0.,
                        0.,
                        if tool == Placement::Flight {
                            Kind::Glide
                        } else {
                            Kind::Detour
                        },
                        9.,
                    ),
                    at(9., 0., Kind::Landing, 6.),
                ];
            }
        };
        let length = match kind {
            Kind::Glide | Kind::Bumps => 7.,
            Kind::Grass => 8.,
            Kind::Ramp | Kind::Detour => 6.,
            Kind::Landing => 5.,
            _ => 1.,
        };
        vec![Node { x, y, kind, length }]
    }

    pub fn insert(&mut self, x: f32, y: f32) {
        let added = self.preview(x, y);
        if added.is_empty() {
            return;
        }
        let mut track = self.track.clone();
        let index = (self.selected + 1).min(track.nodes.len() - 1);
        let last = index + added.len() - 1;
        track.nodes.splice(index..index, added);
        if self.install(track, last, true) {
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
    fn race_groups_rotate_and_undo_atomically() {
        for (tool, count) in [
            (Placement::Slalom, 5),
            (Placement::Turn, 3),
            (Placement::Flight, 2),
            (Placement::Bypass, 2),
        ] {
            let mut editor = Editor::new();
            assert!(editor.load(EMPTY));
            let original = editor.track.clone();
            editor.set_race(true);
            let from = editor.track.nodes[0];
            editor.tool = Some(tool);
            let preview = editor.preview(from.x, from.y + 5.);
            assert_eq!(preview.len(), count);
            if count == 2 {
                assert!((preview[1].y - from.y - 14.).abs() < 0.001);
            }
            editor.insert(from.x, from.y + 5.);
            assert_eq!(&editor.track.nodes[1..=count], preview);
            assert_eq!(editor.selected, count);
            if tool == Placement::Turn {
                assert_eq!(editor.route.label(2), "掉头锥");
            }
            editor.history(false);
            assert_eq!(editor.track.nodes, original.nodes);
            editor.history(false);
            assert_eq!(editor.track, original);
            editor.history(true);
            editor.history(true);
            assert_eq!(editor.track.nodes.len(), count + 2);
        }
    }

    #[test]
    fn placement_validation_and_history() {
        let mut e = Editor::new();
        assert!(e.load(EMPTY));
        e.tool = Some(Placement::Single(Kind::Glide));
        e.insert(0., 0.);
        assert!(e.error.is_some());
        assert_eq!(e.track.nodes.len(), 2);
        e.insert(20., 1.);
        e.tool = Some(Placement::Single(Kind::Cone));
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

//! Deterministic, fixed-step course replay. All lengths are in metres, angles in degrees.

use std::f32::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

const STEP_MS: u32 = 10;
const DT: f32 = STEP_MS as f32 / 1000.0;
const TAKEOFF_SPEED: f32 = 8.0;

/// Discriminants are part of the TC v1 wire format.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Kind {
    Start = 0,
    Waypoint = 1,
    Cone = 2,
    Ramp = 3,
    Bumps = 4,
    Grass = 5,
    Glide = 6,
    Landing = 7,
    Detour = 8,
    Finish = 9,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "起点",
            Self::Waypoint => "航点",
            Self::Cone => "锥桶",
            Self::Ramp => "坡道",
            Self::Bumps => "颠簸路",
            Self::Grass => "草坪",
            Self::Glide => "滑翔区",
            Self::Landing => "着陆区",
            Self::Detour => "绕行",
            Self::Finish => "终点",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Phase {
    Ready = 0,
    Ground = 1,
    Takeoff = 2,
    Glide = 3,
    Landing = 4,
    Failed = 5,
    Finished = 6,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "就绪",
            Self::Ground => "地面行驶",
            Self::Takeoff => "起飞",
            Self::Glide => "滑翔",
            Self::Landing => "着陆",
            Self::Failed => "飞渡失败",
            Self::Finished => "已完赛",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub x: f32,
    pub y: f32,
    pub kind: Kind,
    pub length: f32,
}

impl Node {
    fn position(self) -> [f32; 2] {
        [self.x, self.y]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub version: u32,
    pub name: String,
    pub nodes: Vec<Node>,
}

impl Track {
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(self.version, 1 | 2) {
            return Err(format!("不支持赛道版本 {}，需要版本 1 或 2", self.version));
        }
        let n = self.nodes.len();
        if !(2..=512).contains(&n) {
            return Err("赛道需要 2 到 512 个节点".into());
        }
        for (i, node) in self.nodes.iter().enumerate() {
            let num = i + 1;
            if (node.kind == Kind::Start) != (i == 0) || (node.kind == Kind::Finish) != (num == n) {
                return Err("首尾必须分别为起点和终点，且只能各有一个".into());
            }
            if !(-1000.0..=1000.0).contains(&node.x) || !(-1000.0..=1000.0).contains(&node.y) {
                return Err(format!("节点 {num} 坐标超出 ±1000 m"));
            }
            if !(0.5..=100.0).contains(&node.length) {
                return Err(format!("节点 {num} 长度应在 0.5 到 100 m 之间"));
            }
            // At ±1000 m a nominal 0.1 m step can round down by a few hundredths of a mm.
            if i > 0 && separation(self.nodes[i - 1].position(), node.position()) < 0.1 - 0.0001 {
                return Err(format!("节点 {i} 与 {num} 至少要相距 0.1 m"));
            }
        }
        Ok(())
    }
}

fn separation(a: [f32; 2], b: [f32; 2]) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Average the two unit directions, limiting the derivative by the shorter chord.
/// This also gives a zero tangent at an exact reversal.
fn tangent(nodes: &[Node], i: usize) -> [f32; 2] {
    let p = nodes[i].position();
    let prev = nodes[i.saturating_sub(1)].position();
    let next = nodes[(i + 1).min(nodes.len() - 1)].position();
    let a = separation(prev, p);
    let b = separation(p, next);
    [0, 1].map(|k| {
        if a == 0.0 || b == 0.0 {
            next[k] - prev[k]
        } else {
            0.5 * a.min(b) * ((p[k] - prev[k]) / a + (next[k] - p[k]) / b)
        }
    })
}

/// Competition obstacle coordinates are independent of the chosen approach.
#[derive(Clone, Copy, Debug)]
pub struct Crossing {
    pub origin: [f32; 2],
    pub forward: [f32; 2],
    pub length: f32,
}

impl Crossing {
    pub const STEPS: [f32; 2] = [0.27, 0.73];
    pub const HALF_WIDTH: f32 = 1.2;
    pub const HEIGHT: f32 = 0.08;

    fn between(a: Node, b: Node) -> Self {
        let d = separation(a.position(), b.position());
        Self {
            origin: a.position(),
            forward: [(b.x - a.x) / d, (b.y - a.y) / d],
            length: a.length.min(d),
        }
    }

    pub fn point(self, fraction: f32, bypass: bool) -> [f32; 2] {
        let t = (fraction.min(1. - fraction) / Self::STEPS[0]).clamp(0., 1.);
        let offset = if bypass {
            2.35 * t * t * (3. - 2. * t)
        } else {
            0.
        };
        let [dx, dy] = self.forward;
        let s = self.length * fraction;
        [
            self.origin[0] + s * dx + offset * dy,
            self.origin[1] + s * dy - offset * dx,
        ]
    }
}

#[derive(Clone, Debug)]
pub struct Route {
    /// Arc length at each editable node, with the start at zero.
    pub marks: Vec<f32>,
    race: bool,
    ends: Vec<f32>,
    nodes: Vec<Node>,
    points: Vec<(f32, [f32; 2])>,
}

impl Route {
    pub fn new(track: &Track) -> Result<Self, String> {
        track.validate()?;
        let nodes = &track.nodes;
        let mut marks = vec![0.0];
        let race = track.version == 2;
        let mut ends = Vec::with_capacity(nodes.len());
        let mut prev = nodes[0].position();
        let mut points = vec![(0.0, prev)];
        let mut distance = 0.0_f64;
        for (i, pair) in nodes.windows(2).enumerate() {
            let [a, b] = [pair[0].position(), pair[1].position()];
            if race && matches!(pair[0].kind, Kind::Glide | Kind::Detour) {
                // Both choices cross the same footprint. Measure the longer
                // bypass along the actual curve, keeping the JSON length intact.
                let zone = Crossing::between(pair[0], pair[1]);
                for j in 1..=100 {
                    let p = if j == 100 && zone.length == separation(a, b) {
                        b
                    } else {
                        zone.point(j as f32 / 100., pair[0].kind == Kind::Detour)
                    };
                    distance += f64::from(separation(prev, p));
                    points.push((distance as f32, p));
                    prev = p;
                }
                ends.push(distance as f32);
                if prev != b {
                    distance += f64::from(separation(prev, b));
                    points.push((distance as f32, b));
                    prev = b;
                }
                marks.push(distance as f32);
                continue;
            }
            let [ta, tb] = [tangent(nodes, i), tangent(nodes, i + 1)];
            let steps = (separation(a, b) * 10.0).ceil().clamp(24.0, 512.0) as usize;
            for j in 1..=steps {
                // Cubic Hermite interpolation pinned to the original nodes.
                let t = j as f32 / steps as f32;
                let u = 1.0 - t;
                let p = if j == steps {
                    b
                } else {
                    [0, 1].map(|k| {
                        a[k] + (b[k] - a[k]) * (1.0 + 2.0 * u) * t * t
                            + t * u * (u * ta[k] - t * tb[k])
                    })
                };
                distance += f64::from(separation(prev, p));
                points.push((distance as f32, p));
                prev = p;
            }
            // In race maps Cone.length sets lateral offset, independent
            // of the one-metre TC detection window.
            let length = if race && pair[0].kind == Kind::Cone {
                1.
            } else {
                pair[0].length
            };
            ends.push((marks[i] + length).min(distance as f32));
            marks.push(distance as f32);
        }
        ends.push(distance as f32);
        Ok(Self {
            race,
            ends,
            marks,
            nodes: nodes.clone(),
            points,
        })
    }

    pub fn total(&self) -> f32 {
        self.marks[self.marks.len() - 1]
    }

    pub fn at(&self, distance: f32) -> [f32; 2] {
        let i = self.points.partition_point(|&(s, _)| s < distance);
        if i == 0 {
            return self.points[0].1;
        }
        let (s0, a) = self.points[i - 1];
        let Some(&(s1, b)) = self.points.get(i) else {
            return a;
        };
        if distance == s1 {
            return b;
        }
        let t = (distance - s0) / (s1 - s0);
        [0, 1].map(|k| a[k] + t * (b[k] - a[k]))
    }

    pub fn yaw(&self, distance: f32) -> f32 {
        // Look across multiple polyline samples to suppress rate spikes at joins.
        let a = self.at(distance - 0.25);
        let b = self.at(distance + 0.25);
        (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees()
    }

    pub fn end(&self, i: usize) -> f32 {
        self.ends[i]
    }

    pub fn is_race(&self) -> bool {
        self.race
    }

    pub fn crossing(&self, i: usize) -> Option<Crossing> {
        let node = *self.nodes.get(i)?;
        (self.race && matches!(node.kind, Kind::Glide | Kind::Detour))
            .then(|| Crossing::between(node, self.nodes[i + 1]))
    }

    /// The editable node is the passing point. Place one cone toward
    /// the inside of the bend, alternating sides in a slalom.
    pub fn cone(&self, i: usize) -> Option<[f32; 2]> {
        let p = self.nodes.get(i)?;
        if !self.race || p.kind != Kind::Cone {
            return None;
        }
        let a = self.nodes[i - 1];
        let b = self.nodes[i + 1];
        let cross = (p.x - a.x) * (b.y - p.y) - (p.y - a.y) * (b.x - p.x);
        let offset = if cross < 0. { -1. } else { 1. } * p.length.min(3.);
        let (s, c) = self.yaw(self.marks[i]).to_radians().sin_cos();
        Some([p.x - offset * s, p.y + offset * c])
    }

    pub fn label(&self, i: usize) -> &'static str {
        let p = self.nodes[i];
        if self.race && p.kind == Kind::Cone {
            let a = self.nodes[i - 1];
            let b = self.nodes[i + 1];
            let dot = (p.x - a.x) * (b.x - p.x) + (p.y - a.y) * (b.y - p.y);
            if dot
                <= 0.001
                    * separation(a.position(), p.position())
                    * separation(b.position(), p.position())
            {
                "掉头锥"
            } else {
                "绕桩锥"
            }
        } else {
            p.kind.label()
        }
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// Physical surface (not the aircraft height). The renderer and the
    /// simulation use the same clipped interval and pitch at every point.
    pub fn surface(&self, distance: f32) -> (f32, f32) {
        let i = self
            .marks
            .partition_point(|&d| d <= distance)
            .saturating_sub(1);
        let start = self.marks[i];
        let end = self.end(i);
        if distance < start || distance >= end {
            return (0., 0.);
        }
        profile(self.nodes[i].kind, distance - start, end - start)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub time_ms: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub speed: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub yaw_rate: f32,
    pub accel: f32,
    pub distance: f32,
    pub index: usize,
    pub kind: Kind,
    pub phase: Phase,
    pub gps_valid: bool,
}

#[derive(Clone, Copy, Debug)]
struct Flight {
    start: f32,
    touchdown: f32,
    clears: bool,
}

#[derive(Clone, Debug)]
pub struct Simulation {
    pub sample: Sample,
    pub successes: u32,
    pub failures: u32,
    // Accumulate in f64 so motion at low speeds does not stall on long runs.
    distance: f64,
    flight: Option<Flight>,
    outcome_ms: u32,
}

impl Simulation {
    pub fn new(route: &Route) -> Self {
        let [x, y] = route.at(0.0);
        Self {
            sample: Sample {
                time_ms: 0,
                x,
                y,
                z: 0.0,
                speed: 0.0,
                yaw: route.yaw(0.0),
                pitch: 0.0,
                roll: 0.0,
                yaw_rate: 0.0,
                accel: 0.0,
                distance: 0.0,
                index: 0,
                kind: Kind::Start,
                phase: Phase::Ready,
                gps_valid: true,
            },
            successes: 0,
            failures: 0,
            distance: 0.0,
            flight: None,
            outcome_ms: 0,
        }
    }

    /// Advance by exactly 10 ms. Recreate the simulation when changing the route.
    pub fn step(&mut self, route: &Route, target_speed: f32, gps_valid: bool) {
        if self.sample.phase == Phase::Finished {
            return;
        }
        let last = self.sample;
        let surface = match last.kind {
            Kind::Grass => 0.65,
            Kind::Bumps => 0.75,
            _ => 1.0,
        };
        let target = if target_speed.is_finite() {
            target_speed.clamp(0.0, 30.0) * surface
        } else {
            0.0
        };
        let dv = if self.flight.is_some() {
            0.0
        } else {
            (target - last.speed).clamp(-6.0 * DT, 4.0 * DT)
        };
        self.distance += f64::from((last.speed + 0.5 * dv) * DT);
        let s = (self.distance as f32).min(route.total());
        let yaw = route.yaw(s);
        let yaw_rate = ((yaw - last.yaw + 180.0).rem_euclid(360.0) - 180.0) / DT;
        let speed = last.speed + dv;
        let [x, y] = route.at(s);
        self.outcome_ms = self.outcome_ms.saturating_sub(STEP_MS);
        self.sample = Sample {
            time_ms: last.time_ms.wrapping_add(STEP_MS),
            x,
            y,
            z: 0.0,
            speed,
            yaw,
            pitch: 0.0,
            roll: -0.18 * (speed * yaw_rate.to_radians() / 9.81).atan().to_degrees(),
            yaw_rate,
            accel: dv / DT,
            distance: s,
            index: last.index,
            kind: last.kind,
            phase: if self.outcome_ms > 0 {
                last.phase
            } else {
                Phase::Ground
            },
            gps_valid,
        };

        // A fast step can cross several short elements. Resolve each in route order.
        self.check_touchdown();
        while route
            .marks
            .get(self.sample.index + 1)
            .is_some_and(|&mark| mark <= s)
        {
            self.sample.index += 1;
            let i = self.sample.index;
            if route.nodes[i].kind == Kind::Glide {
                self.enter_glide(route.marks[i], route.end(i));
                self.check_touchdown();
            }
        }
        let i = self.sample.index;
        if s >= route.total() {
            self.sample.kind = Kind::Finish;
            self.sample.phase = Phase::Finished;
            self.sample.speed = 0.0;
            self.sample.accel = 0.0;
            self.sample.roll = 0.0;
            self.sample.yaw_rate = 0.0;
            return;
        }
        let end = route.end(i);
        self.sample.kind = if s < end {
            route.nodes[i].kind
        } else {
            Kind::Waypoint
        };
        if let Some(flight) = self.flight {
            let d = s - flight.start;
            let t = d / (flight.touchdown - flight.start);
            self.sample.phase = if t < 0.2 {
                Phase::Takeoff
            } else {
                Phase::Glide
            };
            self.sample.z = 0.14 * d * (1.0 - t);
            self.sample.pitch = (0.14 * (1.0 - 2.0 * t)).atan().to_degrees();
        } else if s < end {
            (self.sample.z, self.sample.pitch) =
                profile(self.sample.kind, s - route.marks[i], end - route.marks[i]);
        }
    }

    fn enter_glide(&mut self, start: f32, end: f32) {
        let speed = self.sample.speed;
        if speed < TAKEOFF_SPEED {
            self.record_outcome(false);
            return;
        }
        // Synthetic range limit, independent of any preceding ramp.
        let range = 0.1 * speed * speed;
        self.outcome_ms = 0;
        self.flight = Some(Flight {
            start,
            touchdown: (start + range).min(end),
            clears: start + range >= end,
        });
    }

    fn check_touchdown(&mut self) {
        if let Some(flight) = self.flight
            && self.sample.distance >= flight.touchdown
        {
            self.flight = None;
            self.record_outcome(flight.clears);
        }
    }

    fn record_outcome(&mut self, success: bool) {
        if success {
            self.successes += 1;
            self.sample.phase = Phase::Landing;
            self.outcome_ms = 300;
        } else {
            self.failures += 1;
            self.sample.phase = Phase::Failed;
            self.outcome_ms = 500;
        }
    }
}

fn profile(kind: Kind, d: f32, length: f32) -> (f32, f32) {
    let (cycles, height) = match kind {
        Kind::Ramp => (1.0, (length / 12.0).min(0.6)),
        Kind::Bumps => {
            let n = (length / 0.8).round().max(1.0);
            (n, (length / n * 0.04).min(0.025))
        }
        _ => return (0., 0.),
    };
    let wave = TAU * cycles * d / length;
    let z = height * 0.5 * (1.0 - wave.cos());
    let pitch = (height * PI * cycles / length * wave.sin())
        .atan()
        .to_degrees();
    (z, pitch)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn straight(kind: Kind, length: f32) -> Track {
        Track {
            version: 1,
            name: "直线测试".into(),
            nodes: vec![
                Node {
                    x: 0.0,
                    y: 0.0,
                    kind: Kind::Start,
                    length: 1.0,
                },
                Node {
                    x: 16.0,
                    y: 0.0,
                    kind,
                    length,
                },
                Node {
                    x: 36.0,
                    y: 0.0,
                    kind: Kind::Finish,
                    length: 1.0,
                },
            ],
        }
    }

    fn replay(track: &Track, speed: f32) -> (Simulation, Vec<Sample>) {
        let route = Route::new(track).unwrap();
        let mut sim = Simulation::new(&route);
        let mut log = vec![sim.sample];
        for _ in 0..2000 {
            sim.step(&route, speed, true);
            log.push(sim.sample);
            if sim.sample.phase == Phase::Finished {
                let final_sample = sim.sample;
                sim.step(&route, speed, false);
                assert_eq!(sim.sample, final_sample);
                assert_eq!(sim.sample.distance, route.total());
                assert_eq!(sim.sample.speed, 0.0);
                return (sim, log);
            }
        }
        panic!("simulation timed out");
    }

    #[test]
    fn rejects_invalid_files_and_geometry() {
        let orig = straight(Kind::Waypoint, 2.0);
        let json = serde_json::to_string(&orig).unwrap();
        assert_eq!(serde_json::from_str::<Track>(&json).unwrap(), orig);
        let mut track = orig.clone();
        track.version = 3;
        assert!(track.validate().is_err());
        for kind in [Kind::Start, Kind::Finish] {
            assert!(straight(kind, 1.0).validate().is_err());
        }
        for x in [f32::NAN, f32::INFINITY, -1001.0, 0.05, 36.0] {
            track = orig.clone();
            track.nodes[1].x = x;
            assert!(Route::new(&track).is_err());
        }
        for length in [f32::NAN, 0.0, 101.0] {
            assert!(straight(Kind::Ramp, length).validate().is_err());
        }
        track = orig;
        track.nodes[0].x = 999.9;
        track.nodes[1].x = 1000.0;
        assert!(track.validate().is_ok());
    }

    #[test]
    fn arc_table_interpolates_nodes_and_clamps_endpoints() {
        let mut track = straight(Kind::Cone, 2.0);
        track.nodes[1].y = 10.0;
        let route = Route::new(&track).unwrap();
        assert!(route.total() > 36.0);
        for (&s, node) in route.marks.iter().zip(&track.nodes) {
            assert_eq!(route.at(s), node.position());
        }
        assert_eq!(route.at(-1.0), [0.0, 0.0]);
        assert_eq!(route.at(100.0), [36.0, 0.0]);
    }

    #[test]
    fn yaw_wrap_has_no_rate_spike() {
        let mut track = straight(Kind::Cone, 2.0);
        track.nodes.reverse();
        track.nodes[0].kind = Kind::Start;
        track.nodes[2].kind = Kind::Finish;
        track.nodes[1].y = 1.0;
        let (_, log) = replay(&track, 10.0);
        assert!(log.iter().any(|s| s.yaw < -170.0));
        assert!(log.iter().any(|s| s.yaw > 170.0));
        assert!(log.iter().all(|s| s.yaw_rate.abs() < 50.0));
    }

    #[test]
    fn fixed_step_and_gps_loss_preserve_reference_motion() {
        let route = Route::new(&straight(Kind::Cone, 2.0)).unwrap();
        let mut sim = Simulation::new(&route);
        for _ in 0..100 {
            sim.step(&route, 10.0, false);
        }
        assert_eq!(sim.sample.time_ms, 1000);
        assert!(!sim.sample.gps_valid);
        assert!((sim.sample.speed - 4.0).abs() < 0.001);
        assert!((sim.sample.x - 2.0).abs() < 0.001);
        assert_eq!(sim.sample.kind, Kind::Waypoint);
        assert_eq!(sim.sample.index, 0);
        sim.step(&route, 0.0, true);
        assert!(sim.sample.gps_valid);
        assert!((sim.sample.accel + 6.0).abs() < 0.001);
    }

    #[test]
    fn terrain_profiles_and_speed_are_bounded() {
        for (kind, max_height, min_speed) in [
            (Kind::Grass, 0.0, 6.5),
            (Kind::Ramp, 0.6, 10.0),
            (Kind::Bumps, 0.025, 7.5),
        ] {
            let (_, log) = replay(&straight(kind, 12.0), 10.0);
            let peak = log.iter().map(|s| s.z).fold(0.0, f32::max);
            let lowest = log
                .iter()
                .filter(|s| s.kind == kind)
                .map(|s| s.speed)
                .fold(f32::INFINITY, f32::min);
            assert!((peak - max_height).abs() < 0.001);
            assert!((lowest - min_speed).abs() < 0.001);
            assert!(
                log.iter()
                    .filter(|s| s.kind == Kind::Waypoint)
                    .all(|s| s.z == 0.0)
            );
        }
    }

    #[test]
    fn flat_takeoff_and_successful_landing() {
        let (sim, log) = replay(&straight(Kind::Glide, 7.0), 10.0);
        assert_eq!((sim.successes, sim.failures), (1, 0));
        let mut states = log.iter().map(|s| s.phase).collect::<Vec<_>>();
        states.dedup();
        assert_eq!(
            states,
            [
                Phase::Ready,
                Phase::Ground,
                Phase::Takeoff,
                Phase::Glide,
                Phase::Landing,
                Phase::Ground,
                Phase::Finished,
            ]
        );
        let peak = log.iter().map(|s| s.z).fold(0.0, f32::max);
        assert!((peak - 0.245).abs() < 0.001);
    }

    #[test]
    fn failed_launch_and_short_flight_do_not_retrigger() {
        for (speed, airborne) in [(6.0, false), (8.0, true)] {
            let (sim, log) = replay(&straight(Kind::Glide, 7.0), speed);
            assert_eq!((sim.successes, sim.failures), (0, 1));
            assert_eq!(log.iter().any(|s| s.z > 0.0), airborne);
            assert_eq!(log.iter().filter(|s| s.phase == Phase::Failed).count(), 50);
            assert!(!log.iter().any(|s| s.phase == Phase::Landing));
        }
    }

    #[test]
    fn adjacent_zones_clip_and_resolve_in_order() {
        let mut track = straight(Kind::Glide, 100.0);
        track.nodes.insert(
            2,
            Node {
                x: 17.0,
                y: 0.0,
                kind: Kind::Glide,
                length: 12.0,
            },
        );
        let (sim, _) = replay(&track, 10.0);
        assert_eq!((sim.successes, sim.failures), (1, 1));
    }
}

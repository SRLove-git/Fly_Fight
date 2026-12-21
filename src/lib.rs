#![forbid(unsafe_code)]
pub mod feedback;
pub mod monitor;
pub mod protocol;
pub mod recording;
pub mod runtime;
pub mod sim;
#[cfg(feature = "vision")]
pub mod vision;

pub const COMPETITION: &str = include_str!("../tracks/competition.json");
pub const ROUND_TRIP: &str = include_str!("../tracks/round_trip.json");
pub const DETOUR: &str = include_str!("../tracks/detour.json");
pub const EMPTY: &str = include_str!("../tracks/empty.json");

#[cfg(test)]
mod tests {
    use super::*;
    use sim::{Phase, Route, Simulation, Track};

    #[test]
    fn drive_builtin_tracks_and_check_every_frame() {
        for (map, speed, expected) in [
            (COMPETITION, 10., (2, 0)),
            (COMPETITION, 6., (0, 2)),
            (ROUND_TRIP, 10.0, (2, 0)),
            (ROUND_TRIP, 6.0, (0, 2)),
            (DETOUR, 10.0, (0, 0)),
            (EMPTY, 10.0, (0, 0)),
        ] {
            let track: Track = serde_json::from_str(map).unwrap();
            let route = Route::new(&track).unwrap();
            let mut sim = Simulation::new(&route);
            for seq in 0..10_000 {
                sim.step(&route, speed, true);
                let bytes = protocol::encode(&sim.sample, seq, None).unwrap();
                assert_eq!(bytes.len(), protocol::FRAME_LEN);
                if sim.sample.phase == Phase::Finished {
                    break;
                }
            }
            assert_eq!(sim.sample.phase, Phase::Finished);
            assert_eq!((sim.successes, sim.failures), expected);
        }
    }
}

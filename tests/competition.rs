use fly_fight::{
    COMPETITION, ROUND_TRIP,
    sim::{Crossing, Kind, Phase, Route, Simulation, Track},
};

fn run(track: &Track, expected: u32) {
    let route = Route::new(track).unwrap();
    let mut sim = Simulation::new(&route);
    let mut touched = vec![false; track.nodes.len()];
    for _ in 0..4_000 {
        sim.step(&route, 10., true);
        let s = sim.sample;
        assert!(s.yaw_rate.is_finite());
        touched[s.index] = true;
        if s.kind == Kind::Detour || s.kind == Kind::Cone {
            assert_eq!(s.phase, Phase::Ground);
            assert_eq!(s.z, 0.);
        }
        if s.phase == Phase::Finished {
            break;
        }
    }
    assert_eq!(sim.sample.phase, Phase::Finished);
    assert_eq!((sim.successes, sim.failures), (expected, 0));
    assert!(touched.into_iter().all(|v| v));
}

#[test]
fn two_directions_can_be_switched_independently() {
    let mut track: Track = serde_json::from_str(COMPETITION).unwrap();
    run(&track, 2);
    for (i, remaining) in [(4, 1), (9, 0)] {
        let flight = Route::new(&track).unwrap();
        track.nodes[i].kind = Kind::Detour;
        let road = Route::new(&track).unwrap();
        let zone = road.crossing(i).unwrap();
        assert!(road.total() > flight.total() + 2.);
        assert_eq!(road.end(i), road.marks[i + 1]);
        for t in Crossing::STEPS {
            assert_eq!(
                zone.point(t, false),
                flight.crossing(i).unwrap().point(t, false)
            );
            let [x, y] = zone.point(t, false);
            // Check clearance from both ends of the actual striped block.
            for j in 0..=200 {
                let d = road.marks[i] + (road.end(i) - road.marks[i]) * j as f32 / 200.;
                let [px, py] = road.at(d);
                if (x - px).abs() < 0.3 {
                    assert!((y - py).abs() > Crossing::HALF_WIDTH + 0.2);
                }
            }
        }
        run(&track, remaining);
        #[cfg(feature = "vision")]
        fly_fight::vision::Course::new(&road, 1.8).unwrap();
    }
}

#[test]
fn cones_are_inside_turns_and_alternate_at_slalom() {
    let track: Track = serde_json::from_str(COMPETITION).unwrap();
    let route = Route::new(&track).unwrap();
    assert_eq!(route.label(7), "掉头锥");
    assert!(route.cone(7).unwrap()[0] < 94.);
    for (i, node) in track.nodes.iter().enumerate().take(18).skip(12) {
        assert_eq!(route.label(i), "绕桩锥");
        let [_, y] = route.cone(i).unwrap();
        assert!((y - 24.).abs() < 0.05);
        assert_eq!(y > node.y, i % 2 == 0);
    }
    let old = Route::new(&serde_json::from_str(ROUND_TRIP).unwrap()).unwrap();
    assert!(!old.is_race());
    for i in 0..old.nodes().len() {
        assert!(old.cone(i).is_none() && old.crossing(i).is_none());
    }
}

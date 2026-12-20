use fly_fight::{
    ROUND_TRIP,
    feedback::{DEFAULT_TEMPLATE, Decoder, FRAME_LEN, Report, SIMPLE_TEMPLATE, Template},
    monitor::Tracker,
    sim::{Kind, Phase, Route, Simulation, Track},
};

const FIXTURE: &str = "5A A5 01 3A FF FF 34 12 FF FF FF FF 40 E2 01 00 06 00 06 03 06 07 09 00 1E FB FF FF A6 0E 00 00 7D 00 00 00 D4 30 00 00 D7 D8 5E 01 83 FF DA FD 2E FF 2A 00 48 03 44 2F 69 B4";
const TEXT:&[u8]=b"$TC,65535,4294967295,1,4660,123456,6,6,3,6,9,1,-1250,3750,125,12500,-10025,350,-125,-550,-210,42,840,12100,1,0*83A2\r\n";

fn fixture() -> Vec<u8> {
    FIXTURE
        .split_whitespace()
        .map(|s| u8::from_str_radix(s, 16).unwrap())
        .collect()
}
fn decode(bytes: &[u8], template: Option<&str>) -> Vec<Report> {
    let mut d = Decoder::new(template).unwrap();
    let mut rows = Vec::new();
    for chunk in bytes.chunks(13) {
        d.feed(chunk, |r| rows.push(r));
    }
    assert!(!d.incomplete());
    assert_eq!((d.rejected, d.discarded), (0, 0), "{:?}", d.last_error);
    rows
}

#[test]
fn signed_c_fixture_decodes_identically() {
    let a = decode(&fixture(), None);
    assert_eq!(a, decode(TEXT, Some(DEFAULT_TEMPLATE)));
    assert_eq!(a.len(), 1);
    let r = a[0];
    assert_eq!((r.seq, r.time_ms), (u16::MAX, u32::MAX));
    assert_eq!(r.reference.unwrap().seq, 4660);
    assert_eq!(r.reference.unwrap().time_ms, 123456);
    assert_eq!(r.index, Some(6));
    assert_eq!(
        (r.kind, r.phase, r.decision, r.reason),
        (Kind::Glide, Phase::Glide, 6, Some(9))
    );
    assert_eq!(r.position, Some([-1.25, 3.75]));
    assert_eq!(
        (r.z, r.speed, r.yaw),
        (Some(0.125), Some(12.5), Some(-100.25))
    );
    assert_eq!(
        (r.pitch, r.roll, r.steer),
        (Some(3.5), Some(-1.25), Some(-5.5))
    );
    assert_eq!(
        (r.throttle, r.brake, r.flap),
        (Some(-21.), Some(4.2), Some(8.4))
    );
    assert_eq!(
        (r.battery_mv, r.gps_valid, r.failsafe),
        (Some(12100), Some(true), Some(false))
    );
}

#[test]
fn truncated_corrupted_or_echoed_frames_cannot_desync_the_next_frame() {
    let frame = fixture();
    for i in 0..FRAME_LEN {
        let mut d = Decoder::default();
        let mut count = 0;
        d.feed(
            &[0, 0x5a, 0x5a, 0xa5, 0, 0, 0xa5, 0x5a, 1, 52],
            |_| panic!(),
        );
        d.feed(&frame[..i], |_| panic!());
        d.feed(&frame, |_| count += 1);
        assert_eq!(count, 1);
        for bit in 0..8 {
            let mut broken = frame.clone();
            broken[i] ^= 1 << bit;
            d.feed(&broken, |_| panic!());
            d.feed(&frame, |_| count += 1);
        }
        assert_eq!(count, 9);
    }
}

#[test]
fn custom_template_parses_labels_and_rejects_malformed_values() {
    let t=Template::compile(r"ID={seq}|t={time_ms}|n={index}|p={phase}|a={decision}|k={kind}|x={x}|y={y}|gps={gps_valid}\n").unwrap();
    let input = "ID=1|t=99|n=65535|p=3|a=128|k=6|x=-1.5|y=11|gps=0";
    let r = t.parse(input.as_bytes()).unwrap();
    assert_eq!(r.index, None);
    assert_eq!(r.steer, None);
    assert_eq!(r.position, Some([-1.5, 11.]));
    assert_eq!(r.gps_valid, Some(false));
    assert_eq!(r.decision, 128);
    for (a, b) in [
        ("ID", "Id"),
        ("65535", "512"),
        ("gps=0", "gps=9"),
        ("k=6", "k=10"),
        ("-1.5", "inf"),
        ("-1.5", "NaN"),
        ("p=3", "p=7"),
        ("a=128", "a=256"),
    ] {
        assert!(t.parse(input.replace(a, b).as_bytes()).is_err());
    }
    let base = SIMPLE_TEMPLATE.replace(r"\r\n", "");
    for invalid in [
        "{seq}".to_string(),
        format!("{base},{{x}}"),
        format!("{base},{{bogus}}"),
        format!("{base},{{speed_mm_s}}"),
        format!("{base},{{echo_ms}}"),
        format!("{base},{{crc16}},{{reason}}"),
        base.replace("},{", "}{"),
    ] {
        assert!(Template::compile(&invalid).is_err());
    }
}

#[test]
fn line_noise_overflow_bad_crc_and_concatenated_input() {
    let mut d = Decoder::new(Some(DEFAULT_TEMPLATE)).unwrap();
    let mut bad = TEXT.to_vec();
    bad[11] = b'1';
    d.feed(&[b'x'; 1200], |_| panic!());
    d.feed(b"\n\xff\n", |_| panic!());
    d.feed(&bad, |_| panic!());
    let mut good = 0;
    d.feed(&[TEXT, TEXT].concat(), |_| good += 1);
    assert_eq!((d.rejected, good), (3, 2));
}

#[test]
fn embedded_field_session_has_gps_loss_and_two_landings() {
    let records = decode(include_bytes!("../samples/demo.bin"), None);
    assert_eq!(records.last().unwrap().phase, Phase::Finished);
    assert!(records.iter().all(|r| r.reference.is_none()));
    assert!(
        records.iter().any(|r| r.position.is_none()
            && r.gps_valid == Some(false)
            && r.failsafe == Some(true))
    );
    assert_eq!(
        records
            .windows(2)
            .filter(|p| p[0].decision != 7 && p[1].decision == 7)
            .count(),
        2
    );
}

/// Invoked by scripts/check-tc.ps1 after compiling and running the C encoder.
#[test]
#[ignore = "requires generated C outputs"]
fn check_c_output() {
    let dir = std::env::var("FF_RX_TEST_DIR").unwrap();
    for mode in ["field", "bench"] {
        let bin = std::fs::read(format!("{dir}/{mode}.bin")).unwrap();
        let txt = std::fs::read(format!("{dir}/{mode}.txt")).unwrap();
        let rows = decode(&bin, None);
        assert_eq!(rows, decode(&txt, Some(DEFAULT_TEMPLATE)));
        assert_eq!(rows.len(), 1237);
        let track: Track = serde_json::from_str(ROUND_TRIP).unwrap();
        let route = Route::new(&track).unwrap();
        let mut sim = Simulation::new(&route);
        let mut tracker = Tracker::default();
        tracker.new_run();
        for (i, r) in rows.iter().enumerate() {
            assert_eq!(r.seq as usize, i);
            if mode == "bench" {
                let input = r.reference.unwrap();
                assert_eq!(input.seq, r.seq);
                assert_eq!(input.time_ms + 3200, r.time_ms);
                // Reproduce the independent host clock. The C reply may
                // arrive after the vehicle has moved beyond this node.
                if i > 0 {
                    loop {
                        sim.step(&route, 10., true);
                        if sim.sample.time_ms.is_multiple_of(20)
                            || sim.sample.phase == Phase::Finished
                        {
                            break;
                        }
                    }
                }
                let now = u64::from(sim.sample.time_ms);
                tracker.sent(i as u16, sim.sample, now);
                let rec = tracker.accept(*r, now + 17).unwrap();
                let stim = rec.stimulus.unwrap();
                assert_eq!(stim.latency_ms, 17);
                assert_eq!(stim.sample.time_ms, input.time_ms);
                assert_eq!(
                    (
                        Some(stim.sample.index as u16),
                        stim.sample.kind,
                        stim.sample.phase
                    ),
                    (r.index, r.kind, r.phase)
                );
                assert!((stim.sample.speed - r.speed.unwrap()).abs() < 0.0006);
            } else {
                assert!(r.reference.is_none());
            }
        }
        if mode == "field" {
            assert_eq!(bin.as_slice(), include_bytes!("../samples/demo.bin"));
        } else {
            assert_eq!(tracker.counters.matched, 1237);
            assert_eq!(sim.sample.phase, Phase::Finished);
        }
    }
}

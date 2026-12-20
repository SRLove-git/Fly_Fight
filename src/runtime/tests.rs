use super::*;
use crate::{ROUND_TRIP, feedback::SIMPLE_TEMPLATE, sim::Track};

#[derive(Default, Clone)]
struct Cable {
    host_tx: Arc<Mutex<Vec<u8>>>,
    host_rx: Arc<Mutex<VecDeque<u8>>>,
}
impl Cable {
    fn reply(&self, b: &[u8]) {
        self.host_rx.lock().unwrap().extend(b);
    }
    fn sent(&self) -> Vec<u8> {
        self.host_tx.lock().unwrap().clone()
    }
}
impl Write for Cable {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let n = bytes.len().min(8);
        self.host_tx.lock().unwrap().extend(&bytes[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Device for Cable {
    fn read_ready(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut queue = self.host_rx.lock().unwrap();
        let n = queue.len().min(9).min(buf.len());
        for dest in &mut buf[..n] {
            *dest = queue.pop_front().unwrap();
        }
        Ok(n)
    }
}

fn link(mode: Mode) -> Link {
    Link {
        port: "test".into(),
        baud: 115200,
        hz: 50,
        template: None,
        receive_template: Some(SIMPLE_TEMPLATE.into()),
        mode,
    }
}
fn engine() -> Engine {
    let track: Track = serde_json::from_str(ROUND_TRIP).unwrap();
    Engine::new(Arc::new(Route::new(&track).unwrap()), 10.)
}
fn connected(mode: Mode) -> (Engine, Cable) {
    let mut e = engine();
    e.handle(Command::Switch(mode)).unwrap();
    let c = Cable::default();
    e.attach(
        link(mode),
        Box::new(c.clone()),
        Decoder::new(Some(SIMPLE_TEMPLATE)).unwrap(),
    );
    (e, c)
}
fn wait_for(rt: &Runtime, condition: impl Fn(&View) -> bool) {
    let until = Instant::now() + Duration::from_secs(3);
    while !condition(&rt.view()) {
        assert!(
            Instant::now() < until,
            "worker did not publish expected state"
        );
        thread::yield_now();
    }
}

#[test]
fn locate_is_local_and_never_sends_or_changes_a_connected_clock() {
    let mut e = engine();
    let mut target = Simulation::new(&e.route);
    for _ in 0..800 {
        target.step(&e.route, 10., true);
    }
    let locate = |e: &mut Engine| {
        e.handle(Command::Locate(e.route.clone(), target.clone()))
            .unwrap()
    };
    e.view.running = true;
    locate(&mut e);
    assert_eq!(e.sim.sample, target.sample);
    assert!(!e.view.running);
    e.reset();
    let old_route = e.route.clone();
    e.handle(Command::Reset(Arc::new((*old_route).clone())))
        .unwrap();
    e.handle(Command::Locate(old_route, target.clone()))
        .unwrap();
    assert_eq!(e.sim.sample.time_ms, 0);
    for mode in [Mode::Bench, Mode::Field] {
        let (mut e, c) = connected(mode);
        locate(&mut e);
        assert_eq!(e.sim.sample.time_ms, 0);
        assert!(c.sent().is_empty());
        assert!(e.link.is_some());
    }
}

#[test]
fn partial_writes_frequency_reset_and_disconnect() {
    let (mut e, c) = connected(Mode::Bench);
    let mut invalid = link(Mode::Bench);
    invalid.baud = 9600;
    assert!(invalid.frame(&e.sim.sample, 0).is_err());
    for _ in 0..100 {
        e.tick(false).unwrap();
    }
    assert_eq!(e.view.sent, 50);
    e.handle(Command::Controls(8., false)).unwrap();
    e.handle(Command::Reset(e.route.clone())).unwrap();
    e.handle(Command::Once).unwrap();
    e.handle(Command::Disconnect).unwrap();
    e.handle(Command::Step).unwrap();
    let data = c.sent();
    assert_eq!(data.len(), 51 * protocol::FRAME_LEN);
    assert_eq!(&data[4..6], &[0, 0]);
    assert_eq!(&data[8..12], &20u32.to_le_bytes());
    assert_eq!(&data[2604..2606], &[50, 0]);
    assert_eq!(&data[2608..2612], &[0; 4]);
    assert_eq!(data[2648], 0);
}

#[test]
fn field_worker_never_transmits_and_preserves_history() {
    let (e, c) = connected(Mode::Field);
    let rt = Runtime::spawn(e);
    rt.command(Command::Run(true));
    rt.command(Command::Step);
    rt.command(Command::Once);
    c.reply(b"noise\n$D,2,40,4,6,2,5,10,1,80\r\n$D,3,60,4,6,3,6,10,2,0\r\n");
    wait_for(&rt, |v| v.rx.count.accepted == 2);
    let v = rt.view();
    assert!(!v.running);
    assert_eq!((v.sent, v.rx.rejected), (0, 1));
    assert_eq!(v.sample.time_ms, 0);
    assert_eq!(v.rx.log.lock().unwrap().rows()[1].report.decision, 6);
    assert!(c.sent().is_empty());
    rt.command(Command::Switch(Mode::Bench));
    wait_for(&rt, |v| v.mode == Mode::Bench);
    assert!(rt.view().port.is_none());
    assert_eq!(rt.view().rx.count.accepted, 0);
    rt.command(Command::Switch(Mode::Field));
    wait_for(&rt, |v| v.mode == Mode::Field);
    assert_eq!(rt.view().rx.count.accepted, 2);
    rt.command(Command::Clear);
    wait_for(&rt, |v| v.rx.count.accepted == 0);
}

#[test]
fn paused_worker_still_receives_and_correlates() {
    let (mut e, c) = connected(Mode::Bench);
    let text = r"$D,{seq},{time_ms},{index},{kind},{phase},{decision},{echo_seq},{echo_ms}\n";
    e.link.as_mut().unwrap().decoder = Decoder::new(Some(text)).unwrap();
    let rt = Runtime::spawn(e);
    rt.command(Command::Step);
    rt.command(Command::Step);
    wait_for(&rt, |v| v.sent == 2);
    c.reply(b"$D,42,101,0,0,1,1,0,10\r\n$D,43,110,0,0,1,2,1,20\r\n");
    wait_for(&rt, |v| v.rx.count.matched == 2);
    let v = rt.view();
    assert_eq!(v.sample.time_ms, 20);
    assert_eq!(
        v.rx.log.lock().unwrap().rows()[0]
            .stimulus
            .unwrap()
            .sample
            .time_ms,
        10
    );
    assert_eq!(c.sent().len(), 104);
    rt.command(Command::Disconnect);
    wait_for(&rt, |v| v.port.is_none());
    assert_eq!(rt.view().rx.log.lock().unwrap().rows().len(), 2);
}

#[test]
fn corrupt_input_does_not_refresh_last_valid_timestamp() {
    let (mut e, c) = connected(Mode::Field);
    e.view.rx.connected_at = Some(Instant::now() - Duration::from_secs(4));
    assert!(e.view.rx.waiting());
    c.reply(b"$D,2,40,4,6,2,5,10,1,80\r\n");
    e.receive().unwrap();
    assert!(!e.view.rx.waiting());
    e.view.rx.last_at = Some(Instant::now() - Duration::from_secs(2));
    c.reply(b"bad\n");
    e.receive().unwrap();
    assert!(e.view.rx.stale());
    assert_eq!(e.view.rx.rejected, 1);
}

#[cfg(target_os = "linux")]
#[test]
fn actual_serialport_pseudo_terminal_pair() {
    use serialport::{SerialPort, TTYPort};
    // Open the slave using the production serialport builder rather than
    // replacing the read/write implementation with a fake.
    let (mut host, slave) = TTYPort::pair().unwrap();
    let path = slave.name().unwrap();
    drop(slave);
    host.set_timeout(Duration::from_secs(2)).unwrap();
    for mode in [Mode::Bench, Mode::Field] {
        let mut e = engine();
        e.handle(Command::Switch(mode)).unwrap();
        let cfg = Link {
            port: path.clone(),
            ..link(mode)
        };
        e.handle(Command::Connect(cfg)).unwrap();
        let rt = Runtime::spawn(e);
        rt.command(Command::Step);
        if mode == Mode::Bench {
            let mut data = [0u8; 52];
            host.read_exact(&mut data).unwrap();
            assert_eq!(&data[..4], &[0xa5, 0x5a, 1, 52]);
        }
        host.write_all(b"$D,2,40,4,6,2,5,10,1,80\r\n").unwrap();
        wait_for(&rt, |v| v.rx.count.accepted == 1);
        assert_eq!(
            rt.view().rx.log.lock().unwrap().rows()[0].report.decision,
            5
        );
        assert_eq!(host.bytes_to_read().unwrap(), 0);
    }
}

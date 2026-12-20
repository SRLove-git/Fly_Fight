//! One worker owns the simulation clock and the duplex UART. Receive polling
//! is independent of the simulation, including while paused or finished.
use crate::{
    feedback::Decoder,
    monitor::{Counters, Log, Tracker},
    protocol,
    sim::{Phase, Route, Sample, Simulation},
};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

const DT: Duration = Duration::from_millis(10);
const POLL: Duration = Duration::from_millis(4);

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    #[default]
    Bench,
    Field,
}

#[derive(Clone)]
pub struct Link {
    pub port: String,
    pub baud: u32,
    pub hz: u32,
    pub template: Option<String>,
    pub receive_template: Option<String>,
    pub mode: Mode,
}

impl Link {
    pub fn frame(&self, sample: &Sample, seq: u16) -> Result<Vec<u8>, String> {
        if self.mode != Mode::Bench {
            return Err("实机模式只接收数据".into());
        }
        let frame = protocol::encode(sample, seq, self.template.as_deref())?;
        if ![1, 5, 10, 20, 25, 50, 100].contains(&self.hz) {
            return Err("不支持的发送频率".into());
        }
        if frame.len() as u32 * 10 * self.hz > self.baud {
            return Err("帧长超过串口带宽，请降低频率或提高波特率".into());
        }
        Ok(frame)
    }
}

pub enum Command {
    Reset(Arc<Route>),
    /// A local, precomputed preview. Never change the clock under a connected board.
    Locate(Arc<Route>, Simulation),
    Run(bool),
    Step,
    Controls(f32, bool),
    Connect(Link),
    Disconnect,
    Once,
    Switch(Mode),
    Clear,
}

#[derive(Clone, Default)]
pub struct RxView {
    pub log: Arc<Mutex<Log>>,
    pub count: Counters,
    pub run: u32,
    pub bytes: u64,
    pub rejected: u64,
    pub discarded: u64,
    pub last_error: Option<String>,
    pub raw: Vec<u8>,
    pub last_at: Option<Instant>,
    pub connected_at: Option<Instant>,
}

impl RxView {
    pub fn stale(&self) -> bool {
        self.last_at
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(1500))
    }

    pub fn waiting(&self) -> bool {
        self.last_at.is_none()
            && self
                .connected_at
                .is_some_and(|t| t.elapsed() >= Duration::from_millis(1500))
    }
}

#[derive(Clone)]
pub struct View {
    pub running: bool,
    pub sample: Sample,
    pub passed: u32,
    pub failed: u32,
    pub port: Option<String>,
    pub sent: u64,
    pub error: Option<String>,
    pub history: VecDeque<Sample>,
    pub mode: Mode,
    pub rx: RxView,
}

trait Device: Write + Send {
    fn read_ready(&mut self, buf: &mut [u8]) -> io::Result<usize>;
}

impl Device for Box<dyn serialport::SerialPort> {
    fn read_ready(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = (self.bytes_to_read()? as usize).min(buf.len());
        if n == 0 {
            return Ok(0);
        }
        match self.read(&mut buf[..n]) {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                Ok(0)
            }
            result => result,
        }
    }
}

struct Connection {
    config: Link,
    port: Box<dyn Device>,
    decoder: Decoder,
}

struct Engine {
    sim: Simulation,
    route: Arc<Route>,
    speed: f32,
    gps: bool,
    view: View,
    link: Option<Connection>,
    clock: Instant,
    tracker: Tracker,
    // The two modes retain separate histories even when the user switches.
    inactive: (Tracker, RxView),
}

impl Engine {
    fn new(route: Arc<Route>, speed: f32) -> Self {
        let sim = Simulation::new(&route);
        let view = View {
            running: false,
            sample: sim.sample,
            passed: 0,
            failed: 0,
            port: None,
            sent: 0,
            error: None,
            history: VecDeque::new(),
            mode: Mode::Bench,
            rx: RxView::default(),
        };
        Self {
            route,
            sim,
            view,
            speed,
            gps: true,
            link: None,
            clock: Instant::now(),
            tracker: Tracker::default(),
            inactive: Default::default(),
        }
    }

    fn handle(&mut self, cmd: Command) -> Result<(), String> {
        match cmd {
            Command::Reset(route) => {
                self.view.running = false;
                self.route = route;
                self.reset();
            }
            Command::Switch(mode) if self.view.mode != mode => {
                self.disconnect();
                self.view.running = false;
                self.view.mode = mode;
                self.view.sent = 0;
                std::mem::swap(&mut self.tracker, &mut self.inactive.0);
                std::mem::swap(&mut self.view.rx, &mut self.inactive.1);
            }
            Command::Connect(link) => {
                if link.mode != self.view.mode {
                    return Err("请按当前模式重新连接".into());
                }
                if self.view.mode == Mode::Bench {
                    link.frame(&self.sim.sample, 0)?;
                }
                let decoder = Decoder::new(link.receive_template.as_deref())?;
                let port = serialport::new(&link.port, link.baud)
                    .data_bits(serialport::DataBits::Eight)
                    .parity(serialport::Parity::None)
                    .stop_bits(serialport::StopBits::One)
                    .flow_control(serialport::FlowControl::None)
                    .timeout(Duration::from_millis(50))
                    .open()
                    .map_err(|e| format!("打开 {} 失败 · {e}", link.port))?;
                self.attach(link, Box::new(port), decoder);
            }
            Command::Disconnect => self.disconnect(),
            Command::Clear => {
                // Only erase a disconnected session. Never discard incoming
                // bytes or invalidate a live request in response to a UI race.
                if self.link.is_none() {
                    self.view.rx = RxView::default();
                    self.tracker = Tracker::default();
                    self.view.sent = 0;
                }
            }
            // The receiver-only boundary is enforced here AND in send().
            _ if self.view.mode == Mode::Field => {}
            Command::Locate(route, sim) => {
                if self.link.is_none() && Arc::ptr_eq(&self.route, &route) {
                    self.view.running = false;
                    self.view.history.clear();
                    self.sim = sim;
                }
            }
            Command::Run(run) => {
                if run && self.sim.sample.phase == Phase::Finished {
                    self.reset();
                }
                self.view.running = run;
            }
            Command::Step => {
                self.view.running = false;
                self.tick(true)?;
            }
            Command::Controls(speed, gps) => {
                self.speed = speed;
                self.gps = gps;
                self.sim.sample.gps_valid = gps;
            }
            Command::Once => self.send()?,
            Command::Switch(_) => {}
        }
        Ok(())
    }

    fn attach(&mut self, config: Link, port: Box<dyn Device>, decoder: Decoder) {
        self.view.sent = 0;
        self.view.error = None;
        self.view.port = Some(config.port.clone());
        self.tracker.new_run();
        self.tracker.counters = Counters::default();
        self.view.rx = RxView {
            log: self.view.rx.log.clone(),
            connected_at: Some(Instant::now()),
            run: self.tracker.run(),
            ..Default::default()
        };
        self.link = Some(Connection {
            config,
            port,
            decoder,
        });
    }

    fn disconnect(&mut self) {
        self.link = None;
        self.view.port = None;
        self.view.error = None;
        self.view.rx.connected_at = None;
    }

    fn reset(&mut self) {
        self.sim = Simulation::new(&self.route);
        self.sim.sample.gps_valid = self.gps;
        self.view.history.clear();
        // A reference map change in field mode must not reset the board clock.
        if self.view.mode == Mode::Bench && self.link.is_some() {
            self.tracker.new_run();
            self.view.rx.run = self.tracker.run();
            self.view.rx.last_at = None;
            self.view.rx.connected_at = Some(Instant::now());
        }
    }

    fn send(&mut self) -> Result<(), String> {
        if self.view.mode != Mode::Bench {
            return Ok(());
        }
        if let Some(link) = &mut self.link {
            let seq = self.view.sent as u16;
            let bytes = link.config.frame(&self.sim.sample, seq)?;
            let at = self.clock.elapsed().as_millis() as u64;
            link.port
                .write_all(&bytes)
                .map_err(|e| format!("串口发送失败 · {e}"))?;
            self.tracker.sent(seq, self.sim.sample, at);
            self.view.sent += 1;
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<bool, String> {
        let Some(link) = &mut self.link else {
            return Ok(false);
        };
        let rx = &mut self.view.rx;
        let before = rx.bytes;
        let mut buffer = [0u8; 4096];
        // Limit work per poll even if the device keeps filling its FIFO.
        for _ in 0..4 {
            let n = link
                .port
                .read_ready(&mut buffer)
                .map_err(|e| format!("串口读取失败 · {e}"))?;
            if n == 0 {
                break;
            }
            rx.bytes += n as u64;
            let now = Instant::now();
            let at = now.duration_since(self.clock).as_millis() as u64;
            let mut log = rx.log.lock().unwrap();
            link.decoder.feed(&buffer[..n], |report| {
                if let Some(record) = self.tracker.accept(report, at) {
                    log.push(record);
                    rx.last_at = Some(now);
                }
            });
        }
        if before == rx.bytes {
            return Ok(false);
        }
        rx.count = self.tracker.counters;
        rx.run = self.tracker.run();
        rx.rejected = link.decoder.rejected;
        rx.discarded = link.decoder.discarded;
        rx.last_error.clone_from(&link.decoder.last_error);
        rx.raw.clone_from(&link.decoder.latest_bytes);
        Ok(true)
    }

    fn tick(&mut self, once: bool) -> Result<(), String> {
        if self.view.mode != Mode::Bench || self.sim.sample.phase == Phase::Finished {
            return Ok(());
        }
        self.sim.step(&self.route, self.speed, self.gps);
        let s = self.sim.sample;
        if self.view.history.len() == 500 {
            self.view.history.pop_front();
        }
        self.view.history.push_back(s);
        let done = s.phase == Phase::Finished;
        if done {
            self.view.running = false;
        }
        if once
            || done
            || self
                .link
                .as_ref()
                .is_some_and(|c| s.time_ms.is_multiple_of(1000 / c.config.hz))
        {
            self.send()?;
        }
        Ok(())
    }

    fn on_error(&mut self, e: String) {
        self.disconnect();
        self.view.error = Some(e);
        self.view.running = false;
    }
}
pub struct Runtime {
    tx: Option<Sender<Command>>,
    view: Arc<Mutex<View>>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Runtime {
    pub fn new(route: Arc<Route>, speed: f32) -> Self {
        Self::spawn(Engine::new(route, speed))
    }

    fn spawn(mut engine: Engine) -> Self {
        let (tx, rx) = mpsc::channel::<Command>();
        let view = Arc::new(Mutex::new(engine.view.clone()));
        let output = Arc::clone(&view);
        let worker = thread::spawn(move || {
            let mut tick_due = Instant::now() + DT;
            let mut rx_due = Instant::now();
            loop {
                let running = engine.view.running;
                let connected = engine.link.is_some();
                let event = if running || connected {
                    let deadline = match (running, connected) {
                        (true, true) => tick_due.min(rx_due),
                        (true, false) => tick_due,
                        _ => rx_due,
                    };
                    rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                } else {
                    rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                let mut changed = false;
                match event {
                    Ok(cmd) => {
                        if let Err(e) = engine.handle(cmd) {
                            engine.on_error(e);
                        }
                        if !running {
                            tick_due = Instant::now() + DT;
                        }
                        if !connected {
                            rx_due = Instant::now();
                        }
                        changed = true;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                let now = Instant::now();
                if engine.link.is_some() && now >= rx_due {
                    match engine.receive() {
                        Ok(got) => changed |= got,
                        Err(e) => {
                            engine.on_error(e);
                            changed = true;
                        }
                    }
                    rx_due = now + POLL;
                }
                if engine.view.running && now >= tick_due {
                    if let Err(e) = engine.tick(false) {
                        engine.on_error(e);
                    }
                    tick_due += DT;
                    if tick_due.elapsed() > DT * 2 {
                        tick_due = Instant::now() + DT;
                    }
                    changed = true;
                }
                if changed {
                    engine.view.sample = engine.sim.sample;
                    engine.view.passed = engine.sim.successes;
                    engine.view.failed = engine.sim.failures;
                    output.lock().unwrap().clone_from(&engine.view);
                }
            }
        });
        Self {
            tx: Some(tx),
            view,
            worker: Some(worker),
        }
    }
    pub fn command(&self, cmd: Command) {
        self.tx
            .as_ref()
            .unwrap()
            .send(cmd)
            .expect("simulation worker stopped");
    }
    pub fn view(&self) -> View {
        self.view.lock().unwrap().clone()
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests;

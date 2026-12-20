//! One worker owns the simulation clock and UART. Rendering never drives the tick rate.
use fly_fight::{
    protocol,
    sim::{Phase, Route, Sample, Simulation},
};
use std::{
    collections::VecDeque,
    io::Write,
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

const DT: Duration = Duration::from_millis(10);

#[derive(Clone)]
pub struct Link {
    pub port: String,
    pub baud: u32,
    pub hz: u32,
    pub template: Option<String>,
}

impl Link {
    fn frame(&self, sample: &Sample, seq: u16) -> Result<Vec<u8>, String> {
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
    Run(bool),
    Step,
    Controls(f32, bool),
    Connect(Link),
    Disconnect,
    Once,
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
}

struct Engine {
    sim: Simulation,
    route: Arc<Route>,
    speed: f32,
    gps: bool,
    view: View,
    tx: Option<(Link, Box<dyn Write + Send>)>,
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
        };
        Self {
            route,
            sim,
            view,
            speed,
            gps: true,
            tx: None,
        }
    }

    fn handle(&mut self, cmd: Command) -> Result<(), String> {
        match cmd {
            Command::Reset(route) => {
                self.view.running = false;
                self.route = route;
                self.reset();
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
            Command::Connect(link) => {
                link.frame(&self.sim.sample, 0)?;
                let port = serialport::new(&link.port, link.baud)
                    .data_bits(serialport::DataBits::Eight)
                    .parity(serialport::Parity::None)
                    .stop_bits(serialport::StopBits::One)
                    .flow_control(serialport::FlowControl::None)
                    .timeout(Duration::from_millis(100))
                    .open()
                    .map_err(|e| format!("打开 {} 失败 · {e}", link.port))?;
                self.view.sent = 0;
                self.view.error = None;
                self.view.port = Some(link.port.clone());
                self.tx = Some((link, Box::new(port)));
            }
            Command::Disconnect => {
                self.tx = None;
                self.view.port = None;
                self.view.error = None;
            }
            Command::Once => self.send()?,
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.sim = Simulation::new(&self.route);
        self.sim.sample.gps_valid = self.gps;
        self.view.history.clear();
    }

    fn send(&mut self) -> Result<(), String> {
        if let Some((link, port)) = &mut self.tx {
            let bytes = link.frame(&self.sim.sample, self.view.sent as u16)?;
            port.write_all(&bytes)
                .map_err(|e| format!("串口发送失败 · {e}"))?;
            self.view.sent += 1;
        }
        Ok(())
    }

    fn tick(&mut self, once: bool) -> Result<(), String> {
        if self.sim.sample.phase == Phase::Finished {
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
                .tx
                .as_ref()
                .is_some_and(|(cfg, _)| s.time_ms.is_multiple_of(1000 / cfg.hz))
        {
            self.send()?;
        }
        Ok(())
    }
}

pub struct Runtime {
    tx: Sender<Command>,
    view: Arc<Mutex<View>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Runtime {
    pub fn new(route: Arc<Route>, speed: f32) -> Self {
        let (tx, rx) = mpsc::channel::<Command>();
        let mut engine = Engine::new(route, speed);
        let view = Arc::new(Mutex::new(engine.view.clone()));
        let output = Arc::clone(&view);
        let worker = thread::spawn(move || {
            let mut next = Instant::now();
            loop {
                let running = engine.view.running;
                let event = if running {
                    rx.recv_timeout(next.saturating_duration_since(Instant::now()))
                } else {
                    rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                let result = match event {
                    Ok(cmd) => engine.handle(cmd),
                    Err(RecvTimeoutError::Timeout) => {
                        next += DT;
                        engine.tick(false)
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                if let Err(e) = result {
                    engine.tx = None;
                    engine.view.port = None;
                    engine.view.error = Some(e);
                    engine.view.running = false;
                }
                // Do not send a backlog after a device stall or system sleep.
                if !running || next.elapsed() > DT * 2 {
                    next = Instant::now() + DT;
                }
                engine.view.sample = engine.sim.sample;
                engine.view.passed = engine.sim.successes;
                engine.view.failed = engine.sim.failures;
                output.lock().unwrap().clone_from(&engine.view);
            }
        });
        Self {
            tx,
            view,
            worker: Some(worker),
        }
    }

    pub fn command(&self, cmd: Command) {
        self.tx.send(cmd).expect("simulation worker stopped");
    }

    pub fn view(&self) -> View {
        self.view.lock().unwrap().clone()
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // Close the channel first so a paused worker can exit its blocking receive.
        let (dummy, _) = mpsc::channel();
        drop(std::mem::replace(&mut self.tx, dummy));
        if let Some(thread) = self.worker.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fly_fight::{ROUND_TRIP, sim::Track};
    use std::io;

    struct Capture(Arc<Mutex<Vec<u8>>>);
    impl Write for Capture {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let n = bytes.len().min(8);
            self.0.lock().unwrap().extend(&bytes[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn partial_writes_frequency_reset_and_disconnect() {
        let track: Track = serde_json::from_str(ROUND_TRIP).unwrap();
        let route = Arc::new(Route::new(&track).unwrap());
        let mut e = Engine::new(route.clone(), 10.);
        let capture = Arc::new(Mutex::new(Vec::new()));
        let mut cfg = Link {
            port: "test".into(),
            baud: 9600,
            hz: 50,
            template: None,
        };
        assert!(cfg.frame(&e.sim.sample, 0).is_err());
        cfg.baud = 115200;
        e.tx = Some((cfg, Box::new(Capture(capture.clone()))));
        for _ in 0..100 {
            e.tick(false).unwrap();
        }
        assert_eq!(e.view.sent, 50);
        e.handle(Command::Controls(8., false)).unwrap();
        e.handle(Command::Reset(route)).unwrap();
        e.handle(Command::Once).unwrap();
        e.handle(Command::Disconnect).unwrap();
        e.handle(Command::Step).unwrap();
        let data = capture.lock().unwrap();
        assert_eq!(data.len(), 51 * protocol::FRAME_LEN);
        assert_eq!(&data[4..6], &[0, 0]);
        assert_eq!(&data[8..12], &20u32.to_le_bytes());
        assert_eq!(&data[2604..2606], &[50, 0]);
        assert_eq!(&data[2608..2612], &[0; 4]);
        assert_eq!(data[2648], 0);
    }
}

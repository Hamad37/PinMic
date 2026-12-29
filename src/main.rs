#![windows_subsystem = "windows"]
mod driver;
mod preferences;
mod reserve;
mod voice;
mod window;

use pinmic::{Sink, PORT, STEREO};
use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

#[derive(Clone)]
struct State {
    ips: Vec<Ipv4Addr>,
    pin: String,
    phone: Option<SocketAddr>,
    peak: u16,
    missed: u64,
    warnings: u64,
    err: Option<String>,
    remembered: bool,
}
static UI: OnceLock<Mutex<State>> = OnceLock::new();

struct Live {
    driver: driver::Driver,
    window: usize,
    dsp: voice::Voice,
    reserve: reserve::Reserve,
}
impl Live {
    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut UI.get().unwrap().lock().unwrap());
        window::refresh(self.window);
    }
}
impl Sink for Live {
    fn saved(&mut self) -> Option<[u8; 32]> {
        preferences::saved()
    }
    fn remember(&mut self, key: [u8; 32]) -> Result<(), String> {
        preferences::remember(key)
            .map_err(|_| "Windows could not save the phone pairing.".to_owned())?;
        self.update(|s| s.remembered = true);
        Ok(())
    }
    fn voice(&self) -> u16 {
        preferences::voice()
    }
    fn set_voice(&mut self, v: u16) {
        if preferences::update(v) {
            window::changed(self.window);
        }
    }
    fn start(&mut self, a: SocketAddr) -> Result<(), String> {
        self.reserve = reserve::Reserve::new();
        self.dsp.start(self.voice());
        self.driver.reset()?;
        self.update(|s| {
            s.err = None;
            s.phone = Some(a);
            s.peak = 0;
            s.missed = 0;
            s.warnings = 0
        });
        Ok(())
    }
    fn push(&mut self, b: &[u8; STEREO]) -> Result<i32, String> {
        // Recover one transient driver failure in place. Persistent failures
        // go through the sleeping retry loop, never a busy write loop.
        let mut output = [0; STEREO];
        self.dsp.process(self.voice(), b, &mut output);
        match self.reserve.send(&mut output, |b| self.driver.write(b)) {
            Ok(queued) => Ok(queued),
            Err(_) => {
                self.driver.reset()?;
                let warnings = self.reserve.warnings + 1;
                self.reserve = reserve::Reserve::new();
                self.reserve.warnings = warnings;
                self.reserve.send(&mut output, |b| self.driver.write(b))
            }
        }
    }
    fn meter(&mut self, _: u16, m: u64) {
        let p = std::mem::take(&mut self.dsp.peak);
        if window::minimized() {
            return;
        }
        if let Ok(mut s) = UI.get().unwrap().try_lock() {
            if s.missed != m
                || s.warnings != self.reserve.warnings
                || window::bars(s.peak) != window::bars(p)
            {
                s.peak = p;
                s.missed = m;
                s.warnings = self.reserve.warnings;
                drop(s);
                window::refresh(self.window);
            }
        }
    }
    fn idle(&mut self) {
        self.dsp = voice::Voice::new();
        let _ = self.driver.reset();
        self.update(|s| s.phone = None);
    }
}

fn run(hwnd: usize, pin: u32) -> Result<(), String> {
    let mut live = Live {
        driver: driver::Driver::open()?,
        window: hwnd,
        dsp: voice::Voice::new(),
        reserve: reserve::Reserve::new(),
    };
    let mut delay = 1u64;
    loop {
        let started = Instant::now();
        let err = match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT)) {
            Ok(socket) => {
                live.update(|s| s.err = None);
                match pinmic::listen(socket, pin, &mut live, false) {
                    Ok(()) => return Ok(()),
                    Err(e) => e,
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                return Err(format!(
                    "UDP {PORT} is in use. Close other copies of PinMic."
                ))
            }
            Err(e) => e.to_string(),
        };
        if started.elapsed() > Duration::from_secs(10) {
            delay = 1
        }
        live.update(|s| {
            s.phone = None;
            s.err = Some(format!("Retrying in {delay} s. {err}"));
        });
        std::thread::sleep(Duration::from_secs(delay));
        delay = (delay * 2).min(8);
    }
}

fn main() {
    preferences::load();
    let pin = pinmic::new_pin();
    let code = format!("{pin:08}");
    let ips = window::addresses();
    let _ = UI.set(Mutex::new(State {
        ips,
        pin: format!("{}  {}", &code[..4], &code[4..]),
        phone: None,
        peak: 0,
        missed: 0,
        warnings: 0,
        err: None,
        remembered: preferences::saved().is_some(),
    }));
    window::show(move |hwnd| {
        std::thread::spawn(move || {
            if let Err(error) = run(hwnd, pin) {
                UI.get().unwrap().lock().unwrap().err = Some(error);
                window::refresh(hwnd);
            }
        });
    });
}

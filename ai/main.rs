#![windows_subsystem = "windows"]
mod convert;
#[cfg(not(test))]
#[path = "../src/driver.rs"]
mod driver;
#[cfg(test)]
#[path = "loopback.rs"]
mod driver;
mod neural;
mod preferences;
#[path = "../src/reserve.rs"]
mod reserve;
#[path = "../src/voice.rs"]
mod voice;
mod window;
use convert::Engine;
use neural::Model;
use pinmic::{Sink, PORT, STEREO};
use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
};
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Mode {
    #[default]
    Idle,
    Starting,
    Ready,
    Live,
    Stopping,
    Demo,
}
#[derive(Default, Clone)]
struct State {
    mode: Mode,
    peak: u16,
    missed: u64,
    warnings: u64,
    err: Option<String>,
}
static UI: OnceLock<Mutex<State>> = OnceLock::new();
static RUN: AtomicBool = AtomicBool::new(false);
static MUTE: AtomicBool = AtomicBool::new(false);
static HOT: AtomicBool = AtomicBool::new(false);
fn state() -> State {
    UI.get().unwrap().lock().unwrap().clone()
}
fn update(hwnd: usize, f: impl FnOnce(&mut State)) {
    f(&mut UI.get().unwrap().lock().unwrap());
    window::refresh(hwnd);
}
fn load_model() -> Result<Model, String> {
    let dir = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .unwrap()
        .join("model");
    Model::load(&dir)
}

struct Live {
    driver: driver::Driver,
    hwnd: usize,
    model: Model,
    engine: Option<Engine>,
    dsp: voice::Voice,
    reserve: reserve::Reserve,
    peak: u16,
    muted: bool,
}
impl Sink for Live {
    fn saved_only(&self) -> bool {
        true
    }
    fn running(&self) -> bool {
        RUN.load(Ordering::Acquire)
    }
    fn saved(&mut self) -> Option<[u8; 32]> {
        #[cfg(test)]
        return Some(self.driver.test_key);
        #[cfg(not(test))]
        preferences::saved()
    }
    fn voice(&self) -> u16 {
        preferences::voice()
    }
    fn set_voice(&mut self, v: u16) {
        if preferences::update(v) {
            window::changed(self.hwnd);
        }
    }
    fn start(&mut self, _: SocketAddr) -> Result<(), String> {
        self.engine = Some(Engine::new(&self.model, preferences::patch())?);
        self.reserve = reserve::Reserve::new();
        self.dsp.start((self.voice() & !31) | 12);
        self.peak = 0;
        self.driver.reset()?;
        update(self.hwnd, |s| {
            if s.mode != Mode::Stopping {
                *s = State {
                    mode: Mode::Live,
                    ..Default::default()
                };
            }
        });
        Ok(())
    }
    fn push(&mut self, b: &[u8; STEREO]) -> Result<i32, String> {
        let mut output = [0; STEREO];
        let muted = MUTE.load(Ordering::Relaxed);
        if !self.running() {
            return Ok(0);
        }
        if muted != self.muted {
            self.muted = muted;
            self.driver.reset()?;
            self.reserve = reserve::Reserve::new();
            self.peak = 0;
            self.engine = None;
            if !muted {
                self.engine = Some(Engine::new(&self.model, preferences::patch())?);
                self.dsp.start((self.voice() & !31) | 12);
            }
        }
        if !muted {
            let config = self.voice();
            let mut clean = [0; STEREO];
            // Clean before inference, apply phone volume to the converted signal.
            self.dsp.process((config & !31) | 12, b, &mut clean);
            let net = self
                .engine
                .as_mut()
                .ok_or("AI unavailable. Output stopped.")?;
            let peak = net.render(
                &self.model,
                preferences::patch(),
                &clean,
                &mut output,
                (config & 31) as i32 - 12,
            )?;
            self.peak = self.peak.max(peak);
        }
        match self.reserve.send(&mut output, |x| self.driver.write(x)) {
            Ok(n) => Ok(n),
            Err(_) => {
                self.driver.reset()?;
                let warnings = self.reserve.warnings + 1;
                self.reserve = reserve::Reserve::new();
                self.reserve.warnings = warnings;
                self.reserve.send(&mut output, |x| self.driver.write(x))
            }
        }
    }
    fn meter(&mut self, _: u16, missed: u64) {
        let peak = std::mem::take(&mut self.peak);
        if window::minimized() {
            return;
        }
        if let Ok(mut s) = UI.get().unwrap().try_lock() {
            if s.missed != missed
                || s.warnings != self.reserve.warnings
                || window::bars(peak) != window::bars(s.peak)
            {
                s.missed = missed;
                s.peak = peak;
                s.warnings = self.reserve.warnings;
                drop(s);
                window::refresh(self.hwnd);
            }
        }
    }
    fn idle(&mut self) {
        self.engine = None;
        self.dsp = voice::Voice::new();
        let _ = self.driver.reset();
        update(self.hwnd, |s| {
            if s.mode != Mode::Stopping {
                s.mode = Mode::Ready;
            }
            s.peak = 0;
        });
    }
}
fn run(hwnd: usize) -> Result<(), String> {
    if preferences::saved().is_none() {
        return Err("Pair your phone in regular PinMic first.".into());
    }
    let sock = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT)).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AddrInUse {
            "Close regular PinMic, then try again.".to_owned()
        } else {
            format!("Network error. {e}")
        }
    })?;
    let model = load_model()?;
    if !RUN.load(Ordering::Acquire) {
        return Ok(());
    }
    let mut live = Live {
        driver: driver::Driver::open()?,
        hwnd,
        model,
        engine: None,
        dsp: voice::Voice::new(),
        reserve: reserve::Reserve::new(),
        peak: 0,
        muted: false,
    };
    update(hwnd, |s| {
        if s.mode != Mode::Stopping {
            s.mode = Mode::Ready
        }
    });
    // The AI endpoint accepts RESUME only. No new or replacement pairings.
    let result = pinmic::listen(sock, pinmic::new_pin(), &mut live, false);
    if live.engine.is_some() {
        let _ = live.driver.reset();
    }
    result
}
fn activate(hwnd: usize) {
    match state().mode {
        Mode::Idle => {
            MUTE.store(false, Ordering::Relaxed);
            RUN.store(true, Ordering::Release);
            update(hwnd, |s| {
                *s = State {
                    mode: Mode::Starting,
                    ..Default::default()
                }
            });
            std::thread::spawn(move || {
                let err = run(hwnd).err();
                RUN.store(false, Ordering::Release);
                MUTE.store(false, Ordering::Relaxed);
                update(hwnd, |s| {
                    *s = State {
                        err,
                        ..Default::default()
                    }
                });
            });
        }
        Mode::Live | Mode::Ready => {
            update(hwnd, |s| s.mode = Mode::Stopping);
            RUN.store(false, Ordering::Release);
        }
        _ => {}
    }
}
fn preview(hwnd: usize) {
    if state().mode != Mode::Idle {
        return;
    }
    let patch = preferences::patch();
    update(hwnd, |s| {
        s.mode = Mode::Demo;
        s.err = None;
    });
    std::thread::spawn(move || {
        let result = load_model()
            .and_then(|model| convert::demo(&model, patch))
            .and_then(|buf| {
                // Synchronous on this worker. The virtual mic is never opened in preview.
                let ok = unsafe {
                    PlaySoundW(
                        buf.as_ptr().cast(),
                        std::ptr::null_mut(),
                        SND_MEMORY | SND_SYNC | SND_NODEFAULT,
                    )
                };
                if ok == 0 {
                    Err("Check the default playback device.".to_owned())
                } else {
                    Ok(())
                }
            });
        update(hwnd, |s| {
            s.mode = Mode::Idle;
            s.err = result.err();
        });
    });
}
fn main() {
    preferences::load();
    let _ = UI.set(Mutex::new(State::default()));
    window::show();
}

//! Test only. Never touches a real driver, saved pairing or mic.
use super::*;
use pinmic::{Phone, MONO};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};
pub struct Driver {
    pub test_key: [u8; 32],
    frames: usize,
    audible: usize,
    resets: usize,
}
impl Driver {
    pub fn open() -> Result<Self, String> {
        let mut key = [0; 32];
        getrandom::getrandom(&mut key).unwrap();
        Ok(Self {
            test_key: key,
            frames: 0,
            audible: 0,
            resets: 0,
        })
    }
    pub fn reset(&mut self) -> Result<(), String> {
        self.resets += 1;
        Ok(())
    }
    pub fn write(&mut self, b: &[u8; STEREO]) -> Result<i32, String> {
        self.frames += 1;
        let mut peak = 0;
        for &[a, b, c, d] in b.as_chunks::<4>().0 {
            assert_eq!((a, b), (c, d));
            peak = peak.max(i16::from_le_bytes([a, b]).unsigned_abs());
        }
        assert!(peak <= 29166);
        if (205..245).contains(&self.frames) {
            assert_eq!(peak, 0);
        }
        if peak > 1000 {
            self.audible += 1;
        }
        match self.frames {
            195 => MUTE.store(true, Ordering::Release),
            252 => MUTE.store(false, Ordering::Release),
            300 => preferences::select(convert::PRESETS[7].1),
            _ => {}
        }
        Ok(5 * STEREO as i32)
    }
}
#[test]
fn streaming_phone_ai_with_switch_and_mute() {
    let _ = UI.set(Mutex::new(State::default()));
    RUN.store(true, Ordering::Release);
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = socket.local_addr().unwrap();
    let driver = Driver::open().unwrap();
    let mut key = driver.test_key;
    preferences::select(convert::PRESETS[6].1);
    let model = Model::load(Path::new(env!("PINMIC_AI_DIR")).join("model").as_path()).unwrap();
    let phone = thread::spawn(move || {
        let mut sender = Phone::remembered(addr, None, &mut key, || true).unwrap();
        let t = Instant::now();
        for (i, chunk) in convert::DEMO.as_chunks::<MONO>().0.iter().enumerate() {
            if i == 130 {
                sender.set_voice(12 | (40 << 5));
            }
            sender.audio(chunk).unwrap();
            thread::sleep(Duration::from_millis(10 * (i + 1) as u64).saturating_sub(t.elapsed()));
        }
        assert_eq!(sender.voice(), Some(12 | (40 << 5)));
    });
    let mut out = Live {
        driver,
        hwnd: 0,
        model,
        engine: None,
        dsp: voice::Voice::new(),
        reserve: reserve::Reserve::new(),
        peak: 0,
        muted: false,
    };
    pinmic::listen(socket, pinmic::new_pin(), &mut out, true).unwrap();
    phone.join().unwrap();
    assert!(out.engine.is_none());
    assert!(out.driver.audible > 40);
    assert_eq!(out.driver.resets, 4);
    assert_eq!(state().missed, 0);
    assert_eq!(preferences::patch(), convert::PRESETS[7].1);
    assert!(out.driver.frames >= convert::DEMO.len() / MONO);
    println!(
        "Loopback passed: {} driver blocks including primer, {} voiced, {} lost",
        out.driver.frames,
        out.driver.audible,
        state().missed
    );
}
#[test]
fn rejects_invalid_controls() {
    for i in 0..100 {
        for shift in -12..=12 {
            for f in -4..=4 {
                let p = convert::Patch::new(i, shift, f);
                assert_eq!(convert::Patch::unpack(p.pack()), Some(p));
            }
        }
    }
    for x in [u32::MAX, 100, 255, 65535, 9 << 16, 25 << 8] {
        assert_eq!(convert::Patch::unpack(x), None);
    }
}

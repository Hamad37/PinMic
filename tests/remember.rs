use pinmic::*;
use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    thread,
    time::Duration,
};

#[derive(Default)]
struct Pc {
    pair: Option<[u8; 32]>,
    voice: u16,
    sessions: u32,
    changes: u32,
}
impl Sink for Pc {
    fn saved(&mut self) -> Option<[u8; 32]> {
        self.pair
    }
    fn remember(&mut self, secret: [u8; 32]) -> Result<(), String> {
        self.pair = Some(secret);
        Ok(())
    }
    fn voice(&self) -> u16 {
        self.voice
    }
    fn set_voice(&mut self, word: u16) {
        self.voice = word;
        self.changes += 1;
    }
    fn start(&mut self, _: SocketAddr) -> Result<(), String> {
        self.sessions += 1;
        Ok(())
    }
    fn push(&mut self, _: &[u8; STEREO]) -> Result<i32, String> {
        Ok(0)
    }
    fn meter(&mut self, _: u16, _: u64) {}
    fn idle(&mut self) {}
}
fn boot(mut pc: Pc, pin: u32) -> (SocketAddr, thread::JoinHandle<Pc>) {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = socket.local_addr().unwrap();
    (
        address,
        thread::spawn(move || {
            listen(socket, pin, &mut pc, true).unwrap();
            pc
        }),
    )
}
fn sync(phone: &mut Phone, want: u16) {
    for _ in 0..100 {
        phone.audio(&[0; MONO]).unwrap();
        thread::sleep(Duration::from_millis(2));
        if phone.voice() == Some(want) {
            return;
        }
    }
    assert_eq!(phone.voice(), Some(want));
}
#[test]
fn remember_restart_sync_and_forget() {
    let mut secret = [0; 32];
    let (addr, t) = boot(
        Pc {
            voice: DEFAULT_VOICE,
            ..Default::default()
        },
        12340001,
    );
    let mut phone = Phone::remembered(addr, Some(12340001), &mut secret, || true).unwrap();
    assert_ne!(secret, [0; 32]);
    sync(&mut phone, DEFAULT_VOICE);
    let high = 22 | (76 << 5);
    phone.set_voice(high);
    sync(&mut phone, high);
    phone.set_voice(u16::MAX);
    drop(phone);
    let mut pc = t.join().unwrap();
    assert_eq!(pc.sessions, 1);
    assert_eq!(pc.changes, 1);
    assert_eq!(pc.voice, high);
    assert_eq!(pc.pair, Some(secret));

    pc.voice = 6;
    let (addr, t) = boot(pc, 12340002);
    let mut phone = Phone::remembered(addr, None, &mut secret, || true).unwrap();
    sync(&mut phone, 6);
    drop(phone);
    let mut pc = t.join().unwrap();
    assert_eq!(pc.sessions, 2);
    assert_eq!(pc.pair, Some(secret));

    pc.pair = None;
    let (addr, t) = boot(pc, 12340003);
    assert!(matches!(
        Phone::remembered(addr, None, &mut secret, || true),
        Err(Failure::Pin)
    ));
    thread::sleep(Duration::from_millis(300));
    let old = secret;
    let phone = Phone::remembered(addr, Some(12340003), &mut secret, || true).unwrap();
    drop(phone);
    let pc = t.join().unwrap();
    assert_ne!(secret, old);
    assert_eq!(pc.pair, Some(secret));
    assert_eq!(pc.sessions, 3);
}

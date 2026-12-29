//! PinMic v1. The phone and Windows use the same authenticated UDP format.
//! 10 ms, 48 kHz, one channel of signed 16-bit little endian PCM per packet.
use chacha20poly1305::{
    aead::{AeadInPlace, KeyInit},
    ChaCha20Poly1305, Tag,
};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use std::{
    io,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

pub const FRAMES: usize = 480;
pub const MONO: usize = FRAMES * 2;
pub const STEREO: usize = MONO * 2;
pub const PORT: u16 = 47381;
pub const PACKET: usize = 12 + MONO + 16;
const HELLO: &[u8; 4] = b"PMH1";
const ENROLL: &[u8; 4] = b"PMN2";
const RESUME: &[u8; 4] = b"PMS2";
const VOICE: &[u8; 4] = b"PMV2";
const STATUS: &[u8; 4] = b"PMT2";
pub const DEFAULT_VOICE: u16 = 15 | (65 << 5) | (1 << 12);
pub fn valid_voice(v: u16) -> bool {
    v < 8192 && v & 31 <= 30 && ((v >> 5) & 127) <= 100
}
const REPLY: &[u8; 4] = b"PMR1";
const READY: &[u8; 4] = b"PMY1";
const ACCEPT: &[u8; 4] = b"PMK1";
const AUDIO: &[u8; 4] = b"PMA1";
const HEART: &[u8; 4] = b"PMB1";
const STOP: &[u8; 4] = b"PME1";
const HEADER: usize = 12;
const CONTROL: usize = HEADER + 16;
const SHARE: usize = 33;

pub fn local(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_loopback() || ip.is_link_local()
}
fn local_addr(a: SocketAddr) -> bool {
    matches!(a.ip(),std::net::IpAddr::V4(ip) if local(ip))
}
pub fn new_pin() -> u32 {
    loop {
        let mut b = [0; 4];
        getrandom::getrandom(&mut b).expect("Windows random source unavailable");
        let n = u32::from_le_bytes(b);
        if n < 4_200_000_000 {
            return n % 100_000_000;
        }
    }
}
fn exchange(pin: u32, phone: bool) -> (Spake2<Ed25519Group>, Vec<u8>) {
    begin(&format!("{pin:08}").into_bytes(), phone, HELLO)
}
fn begin(secret: &[u8], phone: bool, kind: &[u8; 4]) -> (Spake2<Ed25519Group>, Vec<u8>) {
    let pw = Password::new(secret);
    let mut a = Identity::new(b"PinMic Android v1");
    let mut b = Identity::new(b"PinMic receiver v1");
    if kind != HELLO {
        a = Identity::new(&[b"PinMic Android ".as_slice(), kind].concat());
        b = Identity::new(&[b"PinMic receiver ".as_slice(), kind].concat());
    }
    if phone {
        Spake2::start_a(&pw, &a, &b)
    } else {
        Spake2::start_b(&pw, &a, &b)
    }
}
fn key(pair: Spake2<Ed25519Group>, remote: &[u8]) -> Option<ChaCha20Poly1305> {
    ChaCha20Poly1305::new_from_slice(&pair.finish(remote).ok()?).ok()
}
fn finish_exchange(
    pair: Spake2<Ed25519Group>,
    remote: &[u8],
    kind: &[u8; 4],
) -> Option<(ChaCha20Poly1305, Option<[u8; 32]>)> {
    if kind == HELLO {
        return Some((key(pair, remote)?, None));
    }
    let shared = pair.finish(remote).ok()?;
    let hk = hkdf::Hkdf::<sha2::Sha256>::new(None, &shared);
    let mut session = [0; 32];
    hk.expand(b"PinMic 2 session", &mut session).ok()?;
    let saved = if kind == ENROLL {
        let mut k = [0; 32];
        hk.expand(b"PinMic 2 remembered device", &mut k).ok()?;
        Some(k)
    } else {
        None
    };
    Some((ChaCha20Poly1305::new((&session).into()), saved))
}
// Each message kind has its own nonce prefix. A fresh SPAKE2 exchange
// establishes the key for each stream. Resends reuse identical sealed bytes.
fn seal(k: &ChaCha20Poly1305, kind: &[u8; 4], seq: u64, buf: &mut [u8]) {
    let (nonce, tail) = buf.split_at_mut(HEADER);
    nonce[..4].copy_from_slice(kind);
    nonce[4..].copy_from_slice(&seq.to_le_bytes());
    let (plain, tag) = tail.split_at_mut(tail.len() - 16);
    tag.copy_from_slice(
        &k.encrypt_in_place_detached((&*nonce).into(), b"PinMic1", plain)
            .unwrap(),
    );
}
fn control(k: &ChaCha20Poly1305, kind: &[u8; 4], seq: u64) -> [u8; CONTROL] {
    let mut b = [0; CONTROL];
    seal(k, kind, seq, &mut b);
    b
}
fn verify(k: &ChaCha20Poly1305, kind: &[u8; 4], buf: &mut [u8]) -> Option<u64> {
    if buf.len() != if kind == AUDIO { PACKET } else { CONTROL } || !buf.starts_with(kind) {
        return None;
    }
    let (nonce, tail) = buf.split_at_mut(HEADER);
    let (data, tag) = tail.split_at_mut(tail.len() - 16);
    k.decrypt_in_place_detached((&*nonce).into(), b"PinMic1", data, Tag::from_slice(tag))
        .ok()?;
    Some(u64::from_le_bytes(nonce[4..].try_into().ok()?))
}
fn timeout(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock
            | io::ErrorKind::TimedOut
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::Interrupted
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    NoReply,
    Pin,
    Disconnected,
    Network,
}
impl From<io::Error> for Failure {
    fn from(_: io::Error) -> Self {
        Self::Network
    }
}

pub struct Phone {
    socket: UdpSocket,
    key: ChaCha20Poly1305,
    seq: u64,
    last_ack: u64,
    last_seen: Instant,
    packet: [u8; PACKET],
    voice: Option<u16>,
    update: Option<u64>,
}
impl Phone {
    pub fn pair(pc: SocketAddr, pin: u32) -> Result<Self, Failure> {
        Self::pair_while(pc, pin, || true)
    }
    // Cancellation is sampled between blocking reads, never in the audio path.
    pub fn pair_while(
        pc: SocketAddr,
        pin: u32,
        running: impl FnMut() -> bool,
    ) -> Result<Self, Failure> {
        Self::establish(pc, pin, HELLO, &mut [0; 32], running)
    }
    /// With a code, establish a new remembered pairing. Without one, prove
    /// possession of the saved secret. Never send the secret over the network.
    pub fn remembered(
        pc: SocketAddr,
        code: Option<u32>,
        saved: &mut [u8; 32],
        running: impl FnMut() -> bool,
    ) -> Result<Self, Failure> {
        if code.is_none() && *saved == [0; 32] {
            return Err(Failure::Pin);
        }
        Self::establish(
            pc,
            code.unwrap_or(0),
            if code.is_some() { ENROLL } else { RESUME },
            saved,
            running,
        )
    }
    fn establish(
        pc: SocketAddr,
        pin: u32,
        kind: &[u8; 4],
        saved: &mut [u8; 32],
        mut running: impl FnMut() -> bool,
    ) -> Result<Self, Failure> {
        if !local_addr(pc) || pin >= 100_000_000 {
            return Err(Failure::Network);
        }
        if !running() {
            return Err(Failure::Disconnected);
        }
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.connect(pc)?;
        socket.set_read_timeout(Some(Duration::from_millis(300)))?;
        let (own, share) = if kind == RESUME {
            begin(saved, true, kind)
        } else if kind == HELLO {
            exchange(pin, true)
        } else {
            begin(format!("{pin:08}").as_bytes(), true, kind)
        };
        let mut hello = kind.to_vec();
        hello.extend_from_slice(&share);
        let mut buf = [0; 128];
        let mut matched = None;
        for _ in 0..8 {
            if !running() {
                return Err(Failure::Disconnected);
            }
            if let Err(e) = socket.send(&hello) {
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e.into());
            }
            match socket.recv(&mut buf) {
                Ok(n) if n == SHARE + CONTROL && buf.starts_with(REPLY) => {
                    let (k, remember) =
                        finish_exchange(own, &buf[CONTROL..n], kind).ok_or(Failure::Pin)?;
                    if verify(&k, REPLY, &mut buf[..CONTROL]) != Some(0) {
                        return Err(Failure::Pin);
                    }
                    matched = Some((k, remember));
                    break;
                }
                Err(e) if !timeout(&e) => return Err(e.into()),
                _ => {}
            }
        }
        let (key, remember) = matched.ok_or(Failure::NoReply)?;
        let confirm = control(&key, READY, 0);
        for _ in 0..5 {
            if !running() {
                return Err(Failure::Disconnected);
            }
            socket.send(&confirm)?;
            match socket.recv(&mut buf) {
                Ok(n) if verify(&key, ACCEPT, &mut buf[..n]) == Some(0) => {
                    socket.set_nonblocking(true)?;
                    if let Some(new) = remember {
                        *saved = new;
                    }
                    return Ok(Self {
                        socket,
                        key,
                        seq: 0,
                        last_ack: 0,
                        last_seen: Instant::now(),
                        packet: [0; PACKET],
                        voice: None,
                        update: None,
                    });
                }
                Err(e) if !timeout(&e) => return Err(e.into()),
                _ => {}
            }
        }
        Err(Failure::NoReply)
    }
    pub fn set_voice(&mut self, word: u16) {
        if valid_voice(word) {
            self.update = Some(((self.seq + 1) << 16) | word as u64);
        }
    }
    pub fn voice(&self) -> Option<u16> {
        self.voice
    }
    pub fn audio(&mut self, mono: &[u8; MONO]) -> Result<(), Failure> {
        // Check the deadline before any queued replies after a capture stall.
        if self.last_seen.elapsed() > Duration::from_millis(2500) {
            return Err(Failure::Disconnected);
        }
        self.seq += 1;
        if let Some(cmd) = self.update {
            let age = self.seq - (cmd >> 16);
            if age.is_multiple_of(6) {
                let _ = self.socket.send(&control(&self.key, VOICE, cmd));
            }
            if age >= 18 {
                self.update = None
            }
        }
        self.packet[HEADER..HEADER + MONO].copy_from_slice(mono);
        seal(&self.key, AUDIO, self.seq, &mut self.packet);
        match self.socket.send(&self.packet) {
            Ok(_) => {}
            Err(e) if timeout(&e) => {}
            Err(e) => return Err(e.into()),
        }
        if self.seq.is_multiple_of(20) {
            let mut buf = [0; 128];
            for _ in 0..6 {
                match self.socket.recv(&mut buf) {
                    Ok(n) => {
                        let status = verify(&self.key, STATUS, &mut buf[..n]);
                        if let Some(s) = status
                            .map(|w| w >> 16)
                            .or_else(|| verify(&self.key, HEART, &mut buf[..n]))
                        {
                            if s > self.last_ack && s <= self.seq && self.seq - s <= 100 {
                                self.last_ack = s;
                                if let Some(word) =
                                    status.map(|w| w as u16).filter(|w| valid_voice(*w))
                                {
                                    self.voice = Some(word);
                                }
                                self.last_seen = Instant::now();
                            }
                        }
                    }
                    Err(e) if timeout(&e) => break,
                    Err(e) => return Err(e.into()),
                }
            }
        }
        Ok(())
    }
}
impl Drop for Phone {
    fn drop(&mut self) {
        let _ = self.socket.send(&control(&self.key, STOP, self.seq + 1));
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod endurance;
#[cfg(not(target_os = "android"))]
mod playout;
#[cfg(not(target_os = "android"))]
mod receiver;
#[cfg(not(target_os = "android"))]
pub use receiver::*;
#[cfg(target_os = "android")]
mod android;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tampering_or_changed_type_fails() {
        let (a, aa) = exchange(1234, true);
        let (b, bb) = exchange(1234, false);
        let tx = key(a, &bb).unwrap();
        let rx = key(b, &aa).unwrap();
        let mut p = [53u8; PACKET];
        seal(&tx, AUDIO, 7, &mut p);
        for index in [0, 5, 20, PACKET - 1] {
            let mut bad = p;
            bad[index] ^= 1;
            assert!(verify(&rx, AUDIO, &mut bad).is_none());
        }
        assert_eq!(verify(&rx, AUDIO, &mut p), Some(7));
        assert_eq!(&p[HEADER..HEADER + MONO], &[53; MONO]);
        let mut ping = control(&rx, HEART, 10);
        assert!(verify(&tx, STOP, &mut ping).is_none());
        assert_eq!(verify(&tx, HEART, &mut ping), Some(10));
    }
    #[test]
    fn invalid_packets_do_not_reach_the_driver() {
        use std::thread;
        struct Count(u32);
        impl Sink for Count {
            fn start(&mut self, _: SocketAddr) -> Result<(), String> {
                Ok(())
            }
            fn push(&mut self, _: &[u8; STEREO]) -> Result<i32, String> {
                self.0 += 1;
                Ok(0)
            }
            fn meter(&mut self, _: u16, _: u64) {}
            fn idle(&mut self) {}
        }
        let s = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = s.local_addr().unwrap();
        let t = thread::spawn(move || {
            let mut c = Count(0);
            listen(s, 17043009, &mut c, true).unwrap();
            c.0
        });
        let mut p = Phone::pair(addr, 17043009).unwrap();
        p.audio(&[13; MONO]).unwrap();
        p.socket.send(&p.packet).unwrap();
        p.socket.send(&p.packet[..PACKET - 1]).unwrap();
        p.socket.send(&[0; 2000]).unwrap();
        p.packet[4] = 5;
        p.socket.send(&p.packet).unwrap();
        p.audio(&[28; MONO]).unwrap();
        drop(p);
        assert_eq!(t.join().unwrap(), 3); // one priming frame and two distinct frames
    }
}

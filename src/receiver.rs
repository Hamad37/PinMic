use super::*;
use crate::playout::Playout;

pub trait Sink {
    fn saved_only(&self) -> bool {
        false
    }
    fn running(&self) -> bool {
        true
    }
    fn saved(&mut self) -> Option<[u8; 32]> {
        None
    }
    fn remember(&mut self, _secret: [u8; 32]) -> Result<(), String> {
        Err("Saved pairing unavailable".into())
    }
    fn voice(&self) -> u16 {
        DEFAULT_VOICE
    }
    fn set_voice(&mut self, _value: u16) {}
    fn start(&mut self, addr: SocketAddr) -> Result<(), String>;
    /// The driver reports the number of bytes queued after a write.
    fn push(&mut self, data: &[u8; STEREO]) -> Result<i32, String>;
    fn meter(&mut self, peak: u16, missed: u64);
    fn idle(&mut self);
}
struct Pending {
    kind: [u8; 4],
    remember: Option<[u8; 32]>,
    prior: Option<[u8; 32]>,
    peer: SocketAddr,
    hello: [u8; SHARE],
    reply: [u8; CONTROL + SHARE],
    key: ChaCha20Poly1305,
    at: Instant,
}
struct Stream {
    modern: bool,
    changed: u64,
    peer: SocketAddr,
    key: ChaCha20Poly1305,
    last: Instant,
    high: u64,
    report: Instant,
    audio: Playout,
}
/// All audio processing and calls to the installed driver are serialized here.
/// Idle waits block in Winsock. A stream times out without authenticated audio.
pub fn listen(
    sock: UdpSocket,
    pin: u32,
    sink: &mut impl Sink,
    finish_after_one: bool,
) -> Result<(), String> {
    let mut pending: Option<Pending> = None;
    let mut active: Option<Stream> = None;
    let mut buf = [0u8; 1500];
    let mut attempts = 0;
    let mut period = Instant::now();
    let mut last_attempt = None;
    let idle_timeout = sink.saved_only().then_some(Duration::from_millis(350));
    sock.set_read_timeout(idle_timeout)
        .map_err(|e| e.to_string())?;
    loop {
        if !sink.running() {
            if active.is_some() {
                sink.idle();
            }
            return Ok(());
        }
        if active
            .as_ref()
            .is_some_and(|s| s.last.elapsed() >= Duration::from_millis(1800))
        {
            sink.idle();
            if finish_after_one {
                return Ok(());
            }
            active = None;
            sock.set_read_timeout(idle_timeout)
                .map_err(|e| e.to_string())?;
        }
        let (n, addr) = match sock.recv_from(&mut buf) {
            Ok(x) => x,
            Err(e) if timeout(&e) || e.raw_os_error() == Some(10040) => continue,
            Err(e) => return Err(e.to_string()),
        };
        if !local_addr(addr) || !sink.running() {
            continue;
        }
        let pkt = &mut buf[..n];
        let now = Instant::now();
        if let Some(s) = active.as_mut() {
            if addr != s.peer {
                continue;
            }
            if s.high == 0 && verify(&s.key, READY, pkt) == Some(0) {
                let _ = sock.send_to(&control(&s.key, ACCEPT, 0), addr);
                continue;
            }
            if verify(&s.key, STOP, pkt).is_some_and(|seq| seq > s.high) {
                sink.idle();
                if finish_after_one {
                    return Ok(());
                }
                active = None;
                sock.set_read_timeout(idle_timeout)
                    .map_err(|e| e.to_string())?;
                continue;
            }
            if s.modern && pkt.starts_with(VOICE) {
                if let Some(v) = verify(&s.key, VOICE, pkt) {
                    let revision = v >> 16;
                    if revision > s.changed
                        && revision <= s.high.saturating_add(200)
                        && valid_voice(v as u16)
                    {
                        s.changed = revision;
                        sink.set_voice(v as u16);
                    }
                }
                continue;
            }
            let Some(seq) = verify(&s.key, AUDIO, pkt) else {
                continue;
            };
            let pcm = (&pkt[HEADER..HEADER + MONO]).try_into().unwrap();
            if !s.audio.accept(seq, pcm, sink)? {
                continue;
            }
            if s.high == 0 || seq / 25 > s.high / 25 {
                let reply = if s.modern {
                    control(&s.key, STATUS, (seq << 16) | sink.voice() as u64)
                } else {
                    control(&s.key, HEART, seq)
                };
                let _ = sock.send_to(&reply, addr);
            }
            s.high = s.high.max(seq);
            s.last = now;
            if now.duration_since(s.report) >= Duration::from_millis(250) {
                sink.meter(s.audio.peak, s.audio.missed);
                s.audio.peak = 0;
                s.report = now;
            }
            continue;
        }
        if pending
            .as_ref()
            .is_some_and(|p| p.at.elapsed() > Duration::from_secs(5))
        {
            pending = None
        }
        if n == CONTROL && pkt.starts_with(READY) {
            let Some(p) = &pending else { continue };
            if p.peer != addr || verify(&p.key, READY, pkt) != Some(0) {
                continue;
            }
            let p = pending.take().unwrap();
            if p.kind == *RESUME && (p.prior.is_none() || sink.saved() != p.prior) {
                continue;
            }
            if let Some(secret) = p.remember {
                sink.remember(secret)?
            }
            sink.start(addr)?;
            sock.set_read_timeout(Some(Duration::from_millis(400)))
                .map_err(|e| e.to_string())?;
            let _ = sock.send_to(&control(&p.key, ACCEPT, 0), addr);
            active = Some(Stream {
                modern: p.kind != *HELLO,
                changed: 0,
                peer: addr,
                key: p.key,
                last: now,
                high: 0,
                report: now,
                audio: Playout::new(),
            });
            attempts = 0;
        } else if n == 4 + SHARE && [HELLO, ENROLL, RESUME].iter().any(|m| pkt.starts_with(*m)) {
            let kind: [u8; 4] = pkt[..4].try_into().unwrap();
            if sink.saved_only() && kind != *RESUME {
                continue;
            }
            if let Some(p) = &pending {
                if p.peer == addr && p.kind == kind && p.hello == pkt[4..] {
                    let _ = sock.send_to(&p.reply, addr);
                    continue;
                }
            }
            if now.duration_since(period) >= Duration::from_secs(60) {
                attempts = 0;
                period = now
            }
            if attempts >= 12
                || last_attempt.is_some_and(|t| now.duration_since(t) < Duration::from_millis(250))
            {
                continue;
            }
            last_attempt = Some(now);
            attempts += 1;
            let prior = if kind == *RESUME { sink.saved() } else { None };
            let (own, share) = if kind == *RESUME {
                let mut secret = prior.unwrap_or_default();
                if prior.is_none() {
                    getrandom::getrandom(&mut secret).map_err(|e| e.to_string())?
                }
                begin(&secret, false, &kind)
            } else if kind == *HELLO {
                exchange(pin, false)
            } else {
                begin(format!("{pin:08}").as_bytes(), false, &kind)
            };
            let Some((k, remember)) = finish_exchange(own, &pkt[4..], &kind) else {
                continue;
            };
            let mut reply = [0u8; CONTROL + SHARE];
            reply[..CONTROL].copy_from_slice(&control(&k, REPLY, 0));
            reply[CONTROL..].copy_from_slice(&share);
            let _ = sock.send_to(&reply, addr);
            pending = Some(Pending {
                kind,
                remember,
                prior,
                peer: addr,
                hello: pkt[4..].try_into().unwrap(),
                key: k,
                reply,
                at: now,
            });
        }
    }
}

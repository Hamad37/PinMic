use pinmic::*;
use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    thread,
    time::Duration,
};

#[derive(Default)]
struct SinkTest {
    started: u32,
    mic: Vec<[u8; STEREO]>,
    idle: bool,
}
impl Sink for SinkTest {
    fn start(&mut self, _: SocketAddr) -> Result<(), String> {
        self.started += 1;
        Ok(())
    }
    fn push(&mut self, d: &[u8; STEREO]) -> Result<i32, String> {
        self.mic.push(*d);
        Ok(0)
    }
    fn meter(&mut self, _: u16, _: u64) {}
    fn idle(&mut self) {
        self.idle = true
    }
}
fn receiver() -> (SocketAddr, thread::JoinHandle<SinkTest>) {
    let s = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = s.local_addr().unwrap();
    let t = thread::spawn(move || {
        let mut out = SinkTest::default();
        listen(s, 1234567, &mut out, true).unwrap();
        out
    });
    (addr, t)
}
#[test]
fn rejects_incorrect_pin_and_reconnects() {
    let (addr, t) = receiver();
    assert!(matches!(Phone::pair(addr, 7654321), Err(Failure::Pin)));
    thread::sleep(Duration::from_millis(300));
    let mut sender = Phone::pair(addr, 1234567).unwrap();
    let mut data = [0; MONO];
    data[..4].copy_from_slice(&[255, 127, 0, 128]);
    sender.audio(&data).unwrap();
    drop(sender);
    let sink = t.join().unwrap();
    assert_eq!(sink.started, 1);
    assert!(sink.idle);
    assert_eq!(sink.mic.len(), 2);
    assert_eq!(sink.mic[0], [0; STEREO]);
    assert_eq!(sink.mic[1][..8], [255, 127, 255, 127, 0, 128, 0, 128]);
}

#[test]
fn rejects_public_addresses() {
    assert!(local(Ipv4Addr::new(172, 28, 2, 3)));
    assert!(!local(Ipv4Addr::new(172, 32, 2, 3)));
    assert!(!local(Ipv4Addr::BROADCAST));
    assert!(matches!(
        Phone::pair("198.51.100.1:47381".parse().unwrap(), 1),
        Err(Failure::Network)
    ));
}
#[test]
fn stops_after_lost_peer() {
    let (addr, t) = receiver();
    let mut phone = Phone::pair(addr, 1234567).unwrap();
    phone.audio(&[0; MONO]).unwrap();
    assert!(t.join().unwrap().idle);
    thread::sleep(Duration::from_millis(2100));
    assert!((0..12).any(|_| phone.audio(&[0; MONO]).is_err()));
}

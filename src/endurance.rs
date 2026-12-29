//! Fast deterministic workload. The long run uses synthetic packets without
//! sockets or sleeping. It is deliberately not a battery or wall-time test.
use crate::{playout::Playout, *};

#[derive(Default)]
struct CountingSink {
    frames: u64,
    marker: u16,
    full: bool,
}
impl Sink for CountingSink {
    fn start(&mut self, _: SocketAddr) -> Result<(), String> {
        Ok(())
    }
    fn idle(&mut self) {}
    fn meter(&mut self, _: u16, _: u64) {}
    fn push(&mut self, b: &[u8; STEREO]) -> Result<i32, String> {
        self.frames += 1;
        self.marker = u16::from_le_bytes([b[STEREO - 4], b[STEREO - 3]]);
        assert_eq!(b[STEREO - 4..STEREO - 2], b[STEREO - 2..]);
        Ok(if self.full {
            24 * STEREO as i32
        } else {
            2 * STEREO as i32
        })
    }
}

#[test]
fn out_of_order_late_and_repeated_packets() {
    let mut s = CountingSink::default();
    let mut q = Playout::new();
    for i in [1, 3, 3, 2, 1, 2, 5, 6, 4, 7] {
        let fresh = q.accept(i, &[i as u8; MONO], &mut s).unwrap();
        assert_eq!(s.marker, (q.seq as u16) * 257);
        if i == 4 {
            assert!(!fresh)
        }
    }
    assert_eq!((q.missed, q.seq, s.frames), (1, 7, 8));
    assert!(q.accept(6000, &[0; MONO], &mut s).unwrap());
    assert_eq!(s.frames, 9); // no long backlog after the gap
    s.full = true;
    q.accept(6001, &[0; MONO], &mut s).unwrap();
    q.accept(6003, &[0; MONO], &mut s).unwrap();
    q.accept(6004, &[0; MONO], &mut s).unwrap();
    q.accept(6005, &[0; MONO], &mut s).unwrap();
    assert_eq!(s.frames, 13); // no padding when the driver is full
}

#[test]
fn pairing_can_be_cancelled_without_a_reply() {
    let silent = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut checks = 0;
    let start = Instant::now();
    let result = Phone::pair_while(silent.local_addr().unwrap(), 10000000, || {
        checks += 1;
        checks <= 2
    });
    assert!(matches!(result, Err(Failure::Disconnected)));
    assert_eq!(checks, 3);
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
#[ignore = "accelerated six-hour workload, run with --release -- --ignored"]
fn six_hours_of_frames() {
    let (a, aa) = exchange(70112233, true);
    let (b, bb) = exchange(70112233, false);
    let tx = key(a, &bb).unwrap();
    let rx = key(b, &aa).unwrap();
    let mut s = CountingSink::default();
    let mut q = Playout::new();
    let count: u64 = 6 * 3600 * 100;
    let mut packet = [0; PACKET];
    let mut dropped = 0;
    let mut swaps = 0;
    let mut duplicates = 0;
    for i in 1..=count {
        // Delay one packet by one position and lose one per 200 frames.
        let seq = match i % 200 {
            10 => {
                swaps += 1;
                i + 1
            }
            11 => i - 1,
            55 => {
                dropped += 1;
                continue;
            }
            _ => i,
        };
        packet[HEADER..HEADER + MONO].fill(seq as u8);
        seal(&tx, AUDIO, seq, &mut packet);
        let id = verify(&rx, AUDIO, &mut packet).unwrap();
        let frame = (&packet[HEADER..HEADER + MONO]).try_into().unwrap();
        assert!(q.accept(id, frame, &mut s).unwrap());
        if i % 200 == 10 || i % 200 == 90 {
            assert!(!q.accept(id, frame, &mut s).unwrap());
            duplicates += 1;
        }
        assert_eq!(s.marker, ((q.seq as u8) as u16) * 257);
    }
    assert_eq!((q.seq, q.missed, s.frames), (count, dropped, count + 1));
    println!("frames={count}, lost={dropped}, swapped={swaps}, rejected duplicates={duplicates}, playout bytes={}",std::mem::size_of::<Playout>());
}

#[test]
fn reorder_two_and_conceal_isolated_losses() {
    #[derive(Default)]
    struct Test {
        levels: Vec<u16>,
    }
    impl Sink for Test {
        fn start(&mut self, _: SocketAddr) -> Result<(), String> {
            Ok(())
        }
        fn idle(&mut self) {}
        fn meter(&mut self, _: u16, _: u64) {}
        fn push(&mut self, b: &[u8; STEREO]) -> Result<i32, String> {
            let peak = b
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&[a, b, _, _]| i16::from_le_bytes([a, b]).unsigned_abs())
                .max()
                .unwrap();
            self.levels.push(peak);
            Ok(5 * STEREO as i32)
        }
    }
    let mut q = Playout::new();
    let mut sink = Test::default();
    let mut data = [0; MONO];
    for (n, s) in data.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        *s = ((4096. * (n as f32 * std::f32::consts::TAU / 240.).sin()) as i16).to_le_bytes();
    }
    for n in [1, 4, 3, 2, 6, 7, 8, 9, 12, 13, 14, 15] {
        assert!(q.accept(n, &data, &mut sink).unwrap());
        if n == 2 {
            assert_eq!(q.seq, 4);
            assert_eq!(q.missed, 0);
        }
        assert!(!q.accept(n, &data, &mut sink).unwrap());
    }
    assert_eq!(q.missed, 3);
    assert_eq!(q.seq, 15);
    assert_eq!(sink.levels.len(), 16);
    // No silent 10 ms hole on a steady voiced input. Real packets remain intact.
    assert!(sink.levels[1..].iter().all(|&p| p > 2000));
    assert!(sink.levels[5] < 4096 && sink.levels[11] < sink.levels[10]);
}

#[test]
fn reorder_random_delays_preserve_order_and_account_for_every_position() {
    let mut q = Playout::new();
    let mut sink = CountingSink::default();
    let mut seed = 524u32;
    for n in 1..=30000 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let i = n + (seed as u64 >> 29);
        sink.full = (seed & 128) != 0;
        let old = q.seq;
        q.accept(i, &[i as u8; MONO], &mut sink).unwrap();
        assert!(q.seq >= old);
        if q.seq != 0 {
            assert_eq!(sink.marker, (q.seq as u8 as u16) * 257);
        }
    }
    assert!(q.seq >= 29996);
    assert!(q.missed > 0 && q.missed < q.seq);
}

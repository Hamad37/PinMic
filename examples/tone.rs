//! Test sender. Use only with your own receiver and leave calls before testing.
use pinmic::*;
use std::{
    env,
    time::{Duration, Instant},
};
fn main() {
    let pin = env::args()
        .nth(1)
        .expect("supply the displayed code")
        .parse()
        .unwrap();
    let seconds: u64 = env::args()
        .nth(2)
        .unwrap_or_else(|| "3".into())
        .parse()
        .unwrap();
    let mut p = Phone::pair(
        ("127.0.0.1".parse::<std::net::Ipv4Addr>().unwrap(), PORT).into(),
        pin,
    )
    .unwrap();
    let mut pcm = [0; MONO];
    for i in 0..FRAMES {
        let x = ((i as f32 * std::f32::consts::TAU / 96.).sin() * 3500.) as i16;
        pcm[2 * i..2 * i + 2].copy_from_slice(&x.to_le_bytes());
    }
    let start = Instant::now();
    for n in 1..=100 * seconds {
        p.audio(&pcm).unwrap();
        std::thread::sleep(
            (start + Duration::from_millis(n * 10)).saturating_duration_since(Instant::now()),
        );
    }
    println!("Sent {} frames in {:?}", 100 * seconds, start.elapsed());
}

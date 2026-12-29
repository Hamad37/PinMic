//! 10 ms in, 10 ms out. Two streaming FIRs retain their history across
//! packet boundaries. Only the neural model operates at 16/24 kHz.
use crate::neural::{Context, Model};
use pinmic::{FRAMES, STEREO};
use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Patch {
    pub speaker: usize,
    pub shift: i8,
    pub tone: i8,
}
impl Patch {
    pub const fn new(speaker: usize, shift: i8, tone: i8) -> Self {
        Self {
            speaker,
            shift,
            tone,
        }
    }
    pub fn pack(self) -> u32 {
        self.speaker as u32 | (((self.shift + 12) as u32) << 8) | (((self.tone + 4) as u32) << 16)
    }
    pub fn unpack(n: u32) -> Option<Self> {
        if n >> 24 != 0 || n & 255 >= 100 || (n >> 8) & 255 > 24 || n >> 16 > 8 {
            return None;
        }
        Some(Self::new(
            (n & 255) as usize,
            ((n >> 8) & 255) as i8 - 12,
            (n >> 16) as i8 - 4,
        ))
    }
}
pub const PRESETS: [(&str, Patch); 8] = [
    ("Titan", Patch::new(5, -5, -3)),
    ("Rogue", Patch::new(21, -2, 0)),
    ("Atlas", Patch::new(40, 1, 1)),
    ("Velvet", Patch::new(91, 5, -1)),
    ("Nova", Patch::new(59, 8, 1)),
    ("Sprite", Patch::new(25, 11, 3)),
    ("Peach", Patch::new(3, 11, 2)),
    ("Smoky", Patch::new(63, 4, -1)),
];
const N: usize = 63;
fn fir(cut: f32, scale: f32) -> [f32; N] {
    let mut h = std::array::from_fn(|i| {
        let n = i as f32 - 31.;
        let t = 2. * PI * i as f32 / (N - 1) as f32;
        let w = 0.42 - 0.5 * t.cos() + 0.08 * (2. * t).cos();
        w * if n == 0. {
            2. * cut
        } else {
            (2. * PI * cut * n).sin() / (PI * n)
        }
    });
    let norm = scale / h.iter().sum::<f32>();
    for v in &mut h {
        *v *= norm;
    }
    h
}
pub struct Engine {
    context: Context,
    down: [f32; N],
    up: [f32; N],
    a: [f32; 480 + N - 1],
    b: [f32; 240 + 31],
    gain: f32,
    limit: f32,
}
impl Engine {
    pub fn new(m: &Model, p: Patch) -> Result<Self, String> {
        Ok(Self {
            context: Context::new(m, p.speaker, p.tone)?,
            down: fir(7200. / 48000., 1.),
            up: fir(11100. / 48000., 2.),
            a: [0.; 480 + N - 1],
            b: [0.; 240 + 31],
            gain: 1.,
            limit: 1.,
        })
    }
    pub fn render(
        &mut self,
        m: &Model,
        patch: Patch,
        input: &[u8; STEREO],
        out: &mut [u8; STEREO],
        db: i32,
    ) -> Result<u16, String> {
        self.context.select(m, patch.speaker, patch.tone);
        for (x, s) in self.a[N - 1..].iter_mut().zip(input.as_chunks::<4>().0) {
            *x = i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.;
        }
        let x = std::array::from_fn(|i| {
            self.a[3 * i..3 * i + N]
                .iter()
                .zip(self.down.iter())
                .map(|(x, w)| x * w)
                .sum()
        });
        self.a.copy_within(480.., 0);
        let y = self.context.infer(m, &x, patch.shift as i32);
        if y.iter().any(|s| !s.is_finite()) {
            out.fill(0);
            return Err("AI stopped. Check the model files.".into());
        }
        self.b[31..].copy_from_slice(&y);
        let mut pcm = [0f32; FRAMES];
        let target = 10f32.powf((db.clamp(-12, 18) as f32 - 1.5) / 20.);
        let step = (target - self.gain) / FRAMES as f32;
        let mut peak = 0f32;
        for (i, pair) in pcm.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let s = &self.b[i..i + 32];
            let (mut even, mut odd) = (0., 0.);
            for j in 0..31 {
                even += s[j] * self.up[2 * j];
                odd += s[j + 1] * self.up[2 * j + 1];
            }
            even += s[31] * self.up[62];
            self.gain += step;
            pair[0] = even * self.gain;
            self.gain += step;
            pair[1] = odd * self.gain;
            peak = peak.max(pair[0].abs()).max(pair[1].abs());
        }
        self.b.copy_within(240.., 0);
        self.gain = target;
        let safe = (0.89 / peak.max(0.89)).min(1.);
        self.limit = safe.min(self.limit + 0.07 * (1. - self.limit));
        let mut meter = 0;
        for (s, d) in pcm.iter().zip(out.as_chunks_mut::<4>().0) {
            let v = (s * self.limit * 32767.).round() as i16;
            meter = meter.max(v.unsigned_abs());
            let [a, b] = v.to_le_bytes();
            *d = [a, b, a, b];
        }
        Ok(meter)
    }
}
pub const DEMO: &[u8] = include_bytes!(env!(
    "PINMIC_DEMO",
    "Use build-windows.ps1 -AI to create the local preview"
));
pub fn stereo(chunk: &[u8]) -> [u8; STEREO] {
    let mut input = [0u8; STEREO];
    for (d, s) in input
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(chunk.as_chunks::<2>().0)
    {
        *d = [s[0], s[1], s[0], s[1]];
    }
    input
}
pub fn demo(m: &Model, p: Patch) -> Result<Vec<u8>, String> {
    let mut net = Engine::new(m, p)?;
    let mut buf = Vec::with_capacity(DEMO.len() + 44);
    let n = (DEMO.len() / 960 * 960) as u32;
    buf.extend(b"RIFF");
    buf.extend((n + 36).to_le_bytes());
    buf.extend(b"WAVEfmt ");
    for x in [16u32, 65537, 48000, 96000, 1048578] {
        buf.extend(x.to_le_bytes());
    }
    buf.extend(b"data");
    buf.extend(n.to_le_bytes());
    for chunk in DEMO.as_chunks::<960>().0 {
        let mut out = [0; STEREO];
        net.render(m, p, &stereo(chunk), &mut out, 0)?;
        for s in out.as_chunks::<4>().0 {
            buf.extend(&s[..2]);
        }
    }
    Ok(buf)
}

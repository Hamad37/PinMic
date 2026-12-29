//! 48 kHz mono speech processing. The network thread supplies exactly 10 ms.
//! The bypass path is bit exact. Gain and limiter controls are smoothed.
use nnnoiseless::DenoiseState;
use pinmic::{FRAMES, STEREO};
use std::f32::consts::{FRAC_1_SQRT_2, TAU};
const CEILING: f32 = 29204.; // -1 dBFS sample peak
const _: () = assert!(FRAMES == DenoiseState::FRAME_SIZE);

struct Filter {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}
impl Filter {
    fn new(hz: f32, q: f32, boost: Option<f32>) -> Self {
        let (s, c) = (TAU * hz / 48000.).sin_cos();
        let alpha = s / (2. * q);
        let a = 10f32.powf(boost.unwrap_or(0.) / 40.);
        let a0 = 1. + alpha / a;
        let (b0, b1, b2) = if boost.is_some() {
            (1. + alpha * a, -2. * c, 1. - alpha * a)
        } else {
            ((1. + c) / 2., -1. - c, (1. + c) / 2.)
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: -2. * c / a0,
            a2: (1. - alpha / a) / a0,
            z1: 0.,
            z2: 0.,
        }
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
    fn clear(&mut self) {
        self.z1 = 0.;
        self.z2 = 0.;
    }
    fn quiet(&mut self) {
        if self.z1.abs() + self.z2.abs() < 1e-16 {
            self.clear()
        }
    }
}
pub struct Voice {
    rn: Option<Box<DenoiseState<'static>>>,
    dry: [f32; FRAMES],
    hp: Filter,
    presence: Filter,
    gain: f32,
    compression: f32,
    limit: f32,
    clarity: bool,
    wet: f32,
    floor: f32,
    steady: u8,
    residual: f32,
    pub peak: u16,
}
impl Voice {
    pub fn new() -> Self {
        Self {
            rn: None,
            dry: [0.; FRAMES],
            hp: Filter::new(70., FRAC_1_SQRT_2, None),
            presence: Filter::new(3100., 0.85, Some(2.)),
            gain: 1.,
            compression: 1.,
            limit: 1.,
            clarity: false,
            wet: 0.,
            floor: 0.,
            steady: 0,
            residual: 1.,
            peak: 0,
        }
    }
    pub fn start(&mut self, word: u16) {
        *self = Self::new();
        self.gain = 10f32.powf(((word & 31) as f32 - 12.) / 20.);
        // Allocate the denoiser and warm FFT plans before the first packet.
        if word & 0xfe0 != 0 {
            let mut rn = DenoiseState::new();
            rn.process_frame(&mut [0.; FRAMES], &[0.; FRAMES]);
            self.rn = Some(rn);
            self.wet = ((word >> 5) & 127) as f32 / 100.;
        }
    }
    // Some continuous broadband hiss passes through RNNoise. Only reduce
    // the wet path after 250 ms of both stable energy and low correlation.
    // The current input previews the output by one frame, so a voice can
    // open the expander before the corresponding audio leaves the denoiser.
    fn residual_gain(&mut self, input: &[f32; FRAMES]) -> f32 {
        let (mut energy, mut lag, mut prev) = (0f32, 0f32, 0f32);
        for &x in input {
            energy += x * x;
            lag += x * prev;
            prev = x;
        }
        if energy > 0.
            && lag.abs() < 0.55 * energy
            && (energy - self.floor).abs() <= 0.22 * self.floor
        {
            self.steady = self.steady.saturating_add(1);
            self.floor += 0.05 * (energy - self.floor);
        } else {
            self.floor = energy;
            self.steady = 0;
        }
        if self.steady >= 25 {
            self.residual + 0.08 * (0.1 - self.residual)
        } else {
            1.
        }
    }
    pub fn process(&mut self, packed: u16, source: &[u8; STEREO], dst: &mut [u8; STEREO]) {
        let db = (packed & 31) as f32 - 12.;
        let mix = ((packed >> 5) & 127) as f32 / 100.;
        let clarity = packed & 4096 != 0;
        if self.clarity != clarity {
            self.hp.clear();
            self.presence.clear();
            self.compression = 1.;
            self.clarity = clarity;
        }
        if mix == 0. && self.rn.is_some() {
            self.rn = None;
            self.wet = 0.;
            self.floor = 0.;
            self.steady = 0;
            self.residual = 1.;
            self.dry.fill(0.)
        }
        if packed == 12 {
            dst.copy_from_slice(source);
            self.gain = 1.;
            self.limit = 1.;
            for v in source.as_chunks::<4>().0 {
                self.peak = self
                    .peak
                    .max(i16::from_le_bytes([v[0], v[1]]).unsigned_abs());
            }
            return;
        }
        let mut input = [0f32; FRAMES];
        for (sample, src) in input.iter_mut().zip(source.as_chunks::<4>().0) {
            *sample = i16::from_le_bytes([src[0], src[1]]) as f32;
        }
        let mut frame = [0f32; FRAMES];
        if mix > 0. {
            let residual = self.residual_gain(&input);
            let slope = (residual - self.residual) / FRAMES as f32;
            let rn = self.rn.get_or_insert_with(DenoiseState::new);
            rn.process_frame(&mut frame, &input);
            // The overlap-add denoiser has a one-frame delay. Align the
            // untreated signal before blending to prevent comb filtering.
            let step = (mix - self.wet) / FRAMES as f32;
            for (i, y) in frame.iter_mut().enumerate() {
                self.wet += step;
                self.residual += slope;
                *y = self.dry[i] + self.wet * (*y * self.residual - self.dry[i]);
            }
            self.residual = residual;
            self.dry = input;
            self.wet = mix;
        } else {
            frame = input
        }
        if clarity {
            let mut power = 0.;
            for s in &mut frame {
                *s = self.presence.tick(self.hp.tick(*s));
                power += *s * *s;
            }
            self.hp.quiet();
            self.presence.quiet();
            let rms = (power / FRAMES as f32).sqrt();
            // Gentle 2:1 downward compression above -18 dBFS. No upward
            // automatic gain during pauses or on a noisy room floor.
            let wanted = (4125. / rms.max(4125.)).sqrt();
            self.compression += (wanted - self.compression)
                * if wanted < self.compression {
                    0.55
                } else {
                    0.045
                };
        }
        let target = 10f32.powf(db / 20.) * self.compression;
        let step = (target - self.gain) / FRAMES as f32;
        let mut max = 1f32;
        let mut attack = 96; // 2 ms, or faster if a peak arrives sooner
        for (i, s) in frame.iter_mut().enumerate() {
            self.gain += step;
            *s *= self.gain;
            max = max.max(s.abs());
            if i < attack && s.abs() * self.limit > CEILING {
                attack = i + 1;
            }
        }
        self.gain = target;
        let safe = (CEILING / max).min(1.);
        // Use the block already available to catch peaks without an extra
        // look-ahead buffer. Recover slowly so breaths don't pump the gain.
        let (end, duration) = if safe < self.limit {
            (safe, attack)
        } else {
            (self.limit + (safe - self.limit) * 0.065, FRAMES)
        };
        let delta = (end - self.limit) / duration as f32;
        for (i, (sample, out)) in frame.iter().zip(dst.as_chunks_mut::<4>().0).enumerate() {
            if i < duration {
                self.limit += delta;
            }
            let n = (*sample * self.limit).clamp(-CEILING, CEILING).round() as i16;
            self.peak = self.peak.max(n.unsigned_abs());
            let [a, b] = n.to_le_bytes();
            *out = [a, b, a, b];
        }
        self.limit = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(buf: &mut [u8; STEREO], mut generate: impl FnMut() -> i16) {
        for dst in buf.as_chunks_mut::<4>().0 {
            let [a, b] = generate().to_le_bytes();
            *dst = [a, b, a, b];
        }
    }
    fn sample(buf: &[u8; STEREO], i: usize) -> i16 {
        let s = buf.as_chunks::<4>().0[i];
        assert_eq!(s[..2], s[2..]);
        i16::from_le_bytes([s[0], s[1]])
    }

    #[test]
    fn gain_presets_raw_bypass_and_peak_limiter() {
        let mut src = [0; STEREO];
        let mut dst = [0; STEREO];
        let mut v = Voice::new();
        fill(&mut src, || 1000);
        for (word, expected) in [(6, 501), (15, 1413), (22, 3162), (30, 7943)] {
            v.start(word);
            v.process(word, &src, &mut dst);
            assert_eq!(sample(&dst, 0), expected);
            assert_eq!(sample(&dst, 479), expected);
        }
        src[..4].copy_from_slice(&[0, 128, 0, 128]);
        src[4..8].copy_from_slice(&[255, 127, 255, 127]);
        v.process(30, &src, &mut dst);
        assert_eq!(sample(&dst, 0), -29204);
        assert!(sample(&dst, 1) >= 29202);
        // Subsequent, softer samples should retain their relative volume.
        assert!((890..=892).contains(&sample(&dst, 2)));
        v.process(12, &src, &mut dst);
        assert_eq!(src, dst);
    }

    #[test]
    fn steady_noise_suppression_and_disable() {
        let mut v = Voice::new();
        let mut src = [0; STEREO];
        let mut dst = [0; STEREO];
        let mut state = 42u32;
        let mut power = [0f64; 2];
        let word = 12 | (100 << 5);
        v.start(word);
        let start = std::time::Instant::now();
        for f in 0..300 {
            fill(&mut src, || {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state as i32 >> 20) as i16
            });
            v.process(word, &src, &mut dst);
            if f >= 200 {
                for i in 0..FRAMES {
                    power[0] += (sample(&src, i) as f64).powi(2);
                    power[1] += (sample(&dst, i) as f64).powi(2);
                }
            }
        }
        eprintln!(
            "3s synthetic noise in {:?}, {:.1} dB change at full suppression",
            start.elapsed(),
            10. * (power[1] / power[0]).log10()
        );
        assert!(power[1] < power[0] * 0.25);
        // The first correlated frame must reopen the residual expander.
        assert!(v.residual < 0.5);
        fill(&mut src, || 1200);
        v.process(word, &src, &mut dst);
        assert_eq!(v.residual, 1.);
        v.process(12, &src, &mut dst);
        assert!(v.rn.is_none());
        assert_eq!(src, dst);
    }

    #[test]
    fn clarity_attenuates_rumble_but_keeps_speech_band() {
        let rms = |hz: f32| {
            let mut v = Voice::new();
            let mut src = [0; STEREO];
            let mut dst = [0; STEREO];
            let mut t = 0.;
            let word = 4096 | 12;
            v.start(word);
            for _ in 0..25 {
                fill(&mut src, || {
                    t += 1.;
                    (1000. * (t * TAU * hz / 48000.).sin()) as i16
                });
                v.process(word, &src, &mut dst);
            }
            (0..FRAMES)
                .map(|i| (sample(&dst, i) as f32).powi(2))
                .sum::<f32>()
                / FRAMES as f32
        };
        assert!(rms(20.) < 10000.);
        assert!(rms(1000.) > 450000.);
        assert!(rms(3100.) > 700000.);
    }
}

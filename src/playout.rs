//! A bounded reorder window plus short speech loss concealment.
//! Normal packets go directly into the driver's clocked playback queue.
use super::{Sink, FRAMES, MONO, STEREO};

struct Pending {
    id: u64,
    mono: [u8; MONO],
}

pub(crate) struct Playout {
    pub seq: u64,
    pub missed: u64,
    pub peak: u16,
    // Only seq+2 and seq+3 can wait. An arrival outside the window
    // advances it immediately, with no loop over the size of a gap.
    held: [Pending; 2],
    waiting: usize,
    output: [u8; STEREO],
    history: [i16; 2 * FRAMES],
    queued: i32,
}

const JOIN: usize = 96;
impl Playout {
    pub const fn new() -> Self {
        Self {
            seq: 0,
            missed: 0,
            peak: 0,
            held: [const {
                Pending {
                    id: 0,
                    mono: [0; MONO],
                }
            }; 2],
            waiting: 0,
            output: [0; STEREO],
            history: [0; 2 * FRAMES],
            queued: 0,
        }
    }
    pub fn accept(
        &mut self,
        seq: u64,
        mono: &[u8; MONO],
        sink: &mut impl Sink,
    ) -> Result<bool, String> {
        if seq <= self.seq || self.held[..self.waiting].iter().any(|p| p.id == seq) {
            return Ok(false);
        }
        // When short on buffered playback, wait for only one successor.
        let window = if self.queued >= 4 * STEREO as i32 {
            3
        } else {
            2
        };
        while self.waiting > 0
            && self.held[0].id < seq
            && (seq - self.seq > window || self.held[0].id - self.seq == 1)
        {
            self.pop(sink)?;
        }
        if seq - self.seq == 1 || seq - self.seq > window {
            self.emit(seq, mono, sink)?;
            while self.waiting > 0 && self.held[0].id - self.seq == 1 {
                self.pop(sink)?;
            }
        } else {
            self.held[self.waiting].id = seq;
            self.held[self.waiting].mono.copy_from_slice(mono);
            self.waiting += 1;
            if self.waiting == 2 && self.held[0].id > self.held[1].id {
                self.held.swap(0, 1);
            }
        }
        Ok(true)
    }
    fn pop(&mut self, sink: &mut impl Sink) -> Result<(), String> {
        self.waiting -= 1;
        self.held.swap(0, self.waiting);
        let id = self.held[self.waiting].id;
        let data = self.held[self.waiting].mono;
        self.emit(id, &data, sink)
    }

    // Search 2.5–13.3 ms pitch periods only on a gap. Use a decimated
    // 6 ms similarity window, normalized for varying speech amplitude.
    fn period(&self) -> (usize, bool) {
        let h = &self.history;
        let start = h.len() - 288;
        let energy: f32 = h[start..]
            .iter()
            .step_by(4)
            .map(|&x| (x as f32).powi(2))
            .sum();
        if energy < 72. * 32. * 32. {
            return (FRAMES, false);
        }
        let mut best = 0.0;
        let mut period = FRAMES;
        for lag in 120..=640 {
            let (mut cross, mut other) = (0f32, 0f32);
            for i in (start..h.len()).step_by(4) {
                let y = h[i - lag] as f32;
                cross += h[i] as f32 * y;
                other += y * y;
            }
            let score = 2. * cross / (energy + other);
            if score > best {
                period = lag;
                best = score;
            }
        }
        if best >= 0.65 {
            (period, true)
        } else {
            (FRAMES, false)
        }
    }

    fn emit(&mut self, seq: u64, mono: &[u8; MONO], sink: &mut impl Sink) -> Result<(), String> {
        let gap = seq - self.seq - 1;
        self.missed += gap;
        let mut blend = [0i16; JOIN];
        if self.seq == 0 {
            sink.push(&[0; STEREO])?;
        } else if (1..=2).contains(&gap) && self.queued <= 18 * STEREO as i32 {
            let (lag, voiced) = self.period();
            let len = gap as usize * FRAMES;
            let h = &self.history;
            let predict = |i: usize| {
                let x = h[h.len() - lag + i % lag] as i32;
                // Gradually damp voiced sounds. Keep unvoiced gaps softer.
                let end = if voiced {
                    if gap == 1 {
                        90
                    } else {
                        55
                    }
                } else {
                    15
                };
                let gain = 100 - (100 - end) * i.min(len) as i32 / len as i32;
                (x * gain / 100) as i16
            };
            for frame in 0..gap as usize {
                for (j, dst) in self.output.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let i = frame * FRAMES + j;
                    let mut sample = predict(i);
                    if i < 48 {
                        let last = h[h.len() - 1] as i32;
                        // Start the first synthetic cycle at the last real sample.
                        sample = (sample as i32 + (last - predict(0) as i32) * (47 - i as i32) / 48)
                            .clamp(i16::MIN as i32, i16::MAX as i32)
                            as i16;
                    }
                    let [a, b] = sample.to_le_bytes();
                    *dst = [a, b, a, b];
                }
                self.queued = sink.push(&self.output)?;
            }
            for (i, s) in blend.iter_mut().enumerate() {
                *s = predict(len + i);
            }
        }
        // Larger holes jump straight to the newest audio. Never replay
        // seconds of an outage or extrapolate across a discontinuity.
        if gap != 0 {
            self.history[..FRAMES].fill(0);
        } else {
            self.history.copy_within(FRAMES.., 0);
        }
        let src = mono.as_chunks::<2>().0;
        for (i, dst) in self.output.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = i16::from_le_bytes(src[i]);
            self.history[FRAMES + i] = x;
            self.peak = self.peak.max(x.unsigned_abs());
            let y = if gap > 0 && i < JOIN {
                let n = (i + 1) as i32;
                ((blend[i] as i32 * (JOIN as i32 - n) + x as i32 * n) / JOIN as i32) as i16
            } else {
                x
            };
            let [a, b] = y.to_le_bytes();
            *dst = [a, b, a, b];
        }
        self.queued = sink.push(&self.output)?;
        self.seq = seq;
        Ok(())
    }
}

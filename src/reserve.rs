//! Playback follows the driver's clock. A large queue is only capacity:
//! first sound starts with 40 ms of headroom, not a full queue. Delayed
//! batches create extra lead naturally. Reclaim it between phrases.
use pinmic::STEREO;

pub const CAPACITY: usize = 24;
const BYTES: i32 = STEREO as i32;
const PRIME: i32 = 4;

pub struct Reserve {
    pub warnings: u64,
    primed: bool,
    low: bool,
    full: bool,
    previous: i32,
    minimum: i32,
    prior_min: i32,
    count: usize,
    adjust: i32,
    cooldown: usize,
    tail: i16,
    join: bool,
}

impl Reserve {
    pub fn new() -> Self {
        Self {
            warnings: 0,
            primed: false,
            low: false,
            full: false,
            previous: 0,
            minimum: i32::MAX,
            prior_min: 0,
            count: 0,
            adjust: 0,
            cooldown: 0,
            tail: 0,
            join: false,
        }
    }

    // Measure the *bottom* of the queue over successive seconds. The high
    // point of a normal Wi-Fi burst tells us nothing about excess latency.
    fn observe(&mut self, queued: i32) {
        let low = queued <= BYTES;
        let full = queued >= BYTES * CAPACITY as i32;
        if (low && !self.low) || (full && !self.full) {
            self.warnings += 1;
        }
        if low {
            self.low = true;
        } else if queued >= BYTES * 2 {
            self.low = false;
        }
        self.full = full;
        self.previous = queued;
        self.minimum = self.minimum.min(queued);
        self.count += 1;
        if queued <= BYTES * 4 && self.adjust < 0 {
            self.adjust = 0;
        }
        if self.count == 100 {
            let stable = self.prior_min.min(self.minimum);
            self.adjust = if self.minimum < 3 * BYTES {
                // Restore headroom after a short read or source clock drift.
                ((4 * BYTES - self.minimum) / BYTES).clamp(1, 3)
            } else if stable >= 7 * BYTES {
                // Only after two windows of continuous surplus.
                -((stable / BYTES) - 5).min(8)
            } else {
                0
            };
            self.prior_min = self.minimum;
            self.count = 0;
            self.minimum = i32::MAX;
        }
    }

    pub fn send(
        &mut self,
        block: &mut [u8; STEREO],
        mut write: impl FnMut(&[u8; STEREO]) -> Result<i32, String>,
    ) -> Result<i32, String> {
        if !self.primed {
            // The first block from Playout is already a silent priming block.
            for _ in 1..PRIME {
                write(&[0; STEREO])?;
            }
            self.primed = true;
        }
        // Only trim or extend soft blocks (< -40 dBFS peak). During speech
        // let the hardware queue absorb bursts, without changing vocal pitch.
        if self.cooldown > 0 {
            self.cooldown -= 1;
        } else if self.adjust != 0
            && block
                .as_chunks::<4>()
                .0
                .iter()
                .all(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() < 320)
        {
            if self.adjust < 0 && self.previous >= 6 * BYTES {
                self.cooldown = 5;
                self.adjust += 1;
                self.join = true;
                return Ok(self.previous);
            }
            if self.adjust > 0 && self.previous <= 7 * BYTES {
                self.cooldown = 5;
                self.adjust -= 1;
                write(block)?;
                self.tail = i16::from_le_bytes([block[STEREO - 4], block[STEREO - 3]]);
                self.join = true;
            }
        }
        if self.join {
            // A one-millisecond ramp avoids a click at the quiet seam.
            for (i, s) in block.as_chunks_mut::<4>().0[..48].iter_mut().enumerate() {
                let y = i16::from_le_bytes([s[0], s[1]]) as i32;
                let n = i as i32 + 1;
                let [a, b] = ((((48 - n) * self.tail as i32 + n * y) / 48) as i16).to_le_bytes();
                *s = [a, b, a, b];
            }
            self.join = false;
        }
        self.tail = i16::from_le_bytes([block[STEREO - 4], block[STEREO - 3]]);
        let queued = write(block)?;
        self.observe(queued);
        Ok(queued)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wireless_bursts_fit_without_forcing_full_delay_on_steady_input() {
        for group in [1, 2, 6, 10, 18] {
            let mut r = Reserve::new();
            let mut fill = 0;
            for n in 0..900 {
                if n > 0 && n % group == 0 {
                    assert!(fill >= group);
                    fill -= group;
                }
                let mut write = |_: &[u8; STEREO]| {
                    fill += 1;
                    assert!(fill < CAPACITY);
                    Ok(fill as i32 * BYTES)
                };
                if n == 0 {
                    r.send(&mut [0; STEREO], &mut write).unwrap();
                }
                r.send(&mut [0; STEREO], write).unwrap();
            }
            assert_eq!(fill, 4 + group);
            assert_eq!(r.warnings, 0);
        }
    }
    #[test]
    fn recover_excess_latency_between_phrases() {
        let mut r = Reserve::new();
        let mut fill = 0i32;
        for i in 0..600 {
            // First 100 ms arrives as a single batch. Then steady playback.
            if i >= 10 {
                fill -= 1;
            }
            let mut write = |_: &[u8; STEREO]| {
                fill += 1;
                Ok(fill * BYTES)
            };
            if i == 0 {
                r.send(&mut [0; STEREO], &mut write).unwrap();
            }
            if i < 300 {
                r.send(&mut [14; STEREO], write).unwrap();
                if i > 10 {
                    assert_eq!(fill, 14);
                }
            } else {
                r.send(&mut [0; STEREO], write).unwrap();
            }
        }
        assert!((4..=6).contains(&fill));
        assert_eq!(r.warnings, 0);
    }
    #[test]
    fn recover_after_one_rundry_and_reset_on_new_session() {
        let mut r = Reserve::new();
        let mut fill = 0i32;
        for i in 0..300 {
            // Two independent playback clocks can drift. Simulate a stall
            // long enough to exhaust the initial reserve.
            if i > 0 {
                fill = (fill - 1).max(0);
            }
            if i == 30 {
                fill = 0;
            }
            let mut write = |_: &[u8; STEREO]| {
                fill += 1;
                Ok(fill * BYTES)
            };
            if i == 0 {
                r.send(&mut [0; STEREO], &mut write).unwrap();
            }
            r.send(&mut [0; STEREO], write).unwrap();
        }
        assert_eq!(r.warnings, 1);
        assert!((4..=6).contains(&fill));
        assert_eq!(Reserve::new().warnings, 0);
    }
}

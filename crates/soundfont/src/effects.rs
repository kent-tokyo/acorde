//! Post-processing for the full synthesizer: a room reverb and a peak limiter.

/// Delay lengths in samples at 48 kHz, mutually prime so their echoes do not pile up.
const DELAYS: [usize; 8] = [1433, 1601, 1867, 2053, 2251, 2399, 2617, 2797];
const DIFFUSERS: [usize; 4] = [241, 383, 557, 701];
const PRE_DELAY_SECS: f64 = 0.012;

struct Line {
    buffer: Vec<f32>,
    at: usize,
}

impl Line {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length.max(1)],
            at: 0,
        }
    }

    fn read(&self) -> f32 {
        self.buffer[self.at]
    }

    fn write(&mut self, value: f32) {
        self.buffer[self.at] = value;
        self.at += 1;
        if self.at == self.buffer.len() {
            self.at = 0;
        }
    }
}

/// An eight-line feedback delay network fed through four all-pass diffusers, with the high
/// frequencies decaying faster than the low ones.
pub(crate) struct Reverb {
    pre_delay: Line,
    diffusers: [Line; 4],
    lines: [Line; 8],
    feedback: [f32; 8],
    damped: [f32; 8],
    damping: f32,
    low_cut: f32,
    low_state: f32,
    wet: f32,
}

impl Reverb {
    /// `time_secs` is the time to decay by 60 dB; `wet` is the reverb level added to the
    /// unchanged direct sound.
    pub(crate) fn new(sample_rate: u32, time_secs: f32, wet: f32) -> Self {
        let scale = f64::from(sample_rate) / 48_000.0;
        let length = |samples: usize| (samples as f64 * scale).round() as usize;
        let lines = DELAYS.map(|delay| Line::new(length(delay)));
        let feedback = std::array::from_fn(|i| {
            let secs = lines[i].buffer.len() as f32 / sample_rate as f32;
            10.0_f32.powf(-3.0 * secs / time_secs.max(0.1))
        });
        let pole = |hz: f32| (-std::f32::consts::TAU * hz / sample_rate as f32).exp();
        Self {
            pre_delay: Line::new((PRE_DELAY_SECS * f64::from(sample_rate)) as usize),
            diffusers: DIFFUSERS.map(|delay| Line::new(length(delay))),
            lines,
            feedback,
            damped: [0.0; 8],
            damping: pole(6_000.0),
            low_cut: pole(180.0),
            low_state: 0.0,
            wet,
        }
    }

    pub(crate) fn reset(&mut self) {
        for line in std::iter::once(&mut self.pre_delay)
            .chain(&mut self.diffusers)
            .chain(&mut self.lines)
        {
            line.buffer.fill(0.0);
        }
        self.damped = [0.0; 8];
        self.low_state = 0.0;
    }

    pub(crate) fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let mono = (*l + *r) * 0.5;
            // Keep the bass out of the room so it does not turn muddy. The tiny offset
            // keeps the decaying tail out of denormal numbers.
            self.low_state = mono + (self.low_state - mono) * self.low_cut;
            let mut input = self.pre_delay.read() + 1e-18;
            self.pre_delay.write(mono - self.low_state);
            for diffuser in &mut self.diffusers {
                let delayed = diffuser.read();
                let fed = input - 0.6 * delayed;
                diffuser.write(fed);
                input = delayed + 0.6 * fed;
            }
            let mut out = [0.0_f32; 8];
            for (i, value) in out.iter_mut().enumerate() {
                let delayed = self.lines[i].read();
                self.damped[i] = delayed + (self.damped[i] - delayed) * self.damping;
                *value = self.damped[i] * self.feedback[i];
            }
            // Householder mixing: every line feeds every other without gaining energy.
            let common = out.iter().sum::<f32>() * 0.25;
            for (i, line) in self.lines.iter_mut().enumerate() {
                line.write(out[i] - common + input);
            }
            *l += self.wet * (out[0] - out[2] + out[4] - out[6]);
            *r += self.wet * (out[1] - out[3] + out[5] - out[7]);
        }
    }
}

/// Highest sample the limiter lets through: -1 dBFS.
pub(crate) const CEILING: f32 = 0.891;

/// A stereo-linked peak limiter without latency: quiet material passes unchanged, a peak
/// above the ceiling lowers the gain at once and the gain recovers slowly.
pub(crate) struct Limiter {
    gain: f32,
    hold: u32,
    hold_frames: u32,
    recovery: f32,
}

impl Limiter {
    pub(crate) fn new(sample_rate: u32) -> Self {
        Self {
            gain: 1.0,
            hold: 0,
            hold_frames: sample_rate / 50,
            recovery: (-1.0 / (0.25 * sample_rate as f32)).exp(),
        }
    }

    pub(crate) fn reset(&mut self) {
        self.gain = 1.0;
        self.hold = 0;
    }

    pub(crate) fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let peak = l.abs().max(r.abs());
            if peak * self.gain > CEILING {
                self.gain = CEILING / peak;
                self.hold = self.hold_frames;
            } else if self.hold > 0 {
                self.hold -= 1;
            } else if self.gain < 1.0 {
                self.gain = 1.0 - (1.0 - self.gain) * self.recovery;
                self.gain = self.gain.min(CEILING / peak.max(CEILING));
            }
            *l *= self.gain;
            *r *= self.gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverb_decays_after_an_impulse_and_resets() {
        let mut reverb = Reverb::new(48_000, 2.0, 0.3);
        let mut left = vec![0.0_f32; 48_000 * 3];
        let mut right = left.clone();
        left[0] = 1.0;
        right[0] = 1.0;
        reverb.process(&mut left, &mut right);
        let energy = |range: std::ops::Range<usize>| -> f32 {
            left[range].iter().map(|v| v * v).sum()
        };
        assert!(energy(2_000..14_000) > 0.0);
        assert!(energy(96_000..108_000) < energy(2_000..14_000) * 0.001);
        assert!(left.iter().all(|v| v.is_finite()));
        reverb.reset();
        let (mut l, mut r) = (vec![0.0_f32; 4_000], vec![0.0_f32; 4_000]);
        reverb.process(&mut l, &mut r);
        assert!(l.iter().all(|v| v.abs() < 1e-12));
    }

    #[test]
    fn limiter_keeps_peaks_under_the_ceiling_and_leaves_quiet_sound() {
        let mut limiter = Limiter::new(48_000);
        let mut left = vec![0.5_f32, 2.0, -3.0, 0.5];
        let mut right = vec![0.0_f32; 4];
        limiter.process(&mut left, &mut right);
        assert_eq!(left[0], 0.5);
        assert!(left.iter().all(|v| v.abs() <= CEILING + 1e-6));
    }
}

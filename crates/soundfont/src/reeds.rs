//! Free-reed samples for accordion, bandoneon and concertina.
//!
//! With the `recorded-reeds` feature, or `loadable-reeds` once the recordings are loaded, they
//! are recordings of single accordion reeds (see [`recorded`]); otherwise they are synthesized
//! as described below.
//!
//! General MIDI banks either lack these instruments or reuse one detuned accordion for them.
//! Each key gets one period-exact loop built from its harmonics, so it sustains without a
//! seam: the harmonic levels follow the reed's roll-off and the resonances of the instrument's
//! case (the accordion's were fitted to CC0 recordings of a button accordion), and the beating
//! of a tremolo register is set in hertz rather than in cents.

use std::collections::{BTreeMap, BTreeSet};

use acorde_core::FreeReedKind;

use crate::Error;

#[cfg(any(feature = "recorded-reeds", feature = "loadable-reeds"))]
pub(crate) mod recorded;

/// The reeds of one instrument register, as a generated preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Patch {
    pub kind: FreeReedKind,
    pub low: bool,
    pub middle: u8,
    pub high: bool,
}

/// Keys a patch sounds.
pub(crate) type Patches = Vec<(u8, Patch, BTreeSet<u8>)>;

/// Frames of the loop at 44.1 kHz; doubled for `high_quality`, keeping the same 0.67 Hz grid.
const LOOP: usize = 1 << 16;
const RATE: f64 = 44_100.0;
/// Highest harmonic frequency generated.
const CEILING: f64 = 16_000.0;
/// RMS of a generated loop, on the PCM16 scale.
const LEVEL: f64 = 3_200.0;

/// Case resonance in dB at half-octave steps from 100 Hz to 12.8 kHz.
const ACCORDION: [f64; 15] = [
    26.8, 21.6, 16.6, 12.1, 8.6, 5.4, 1.8, -0.2, 0.2, -0.5, -3.8, -7.5, -15.2, -27.8, -38.1,
];
const BANDONEON: [f64; 15] = [
    19.0, 17.0, 14.0, 11.0, 8.0, 5.0, 3.0, 5.0, 1.0, 3.0, -3.0, -8.0, -16.0, -28.0, -38.0,
];
const CONCERTINA: [f64; 15] = [
    12.0, 11.0, 9.0, 7.0, 5.0, 3.0, 1.0, 1.0, 3.0, 4.0, 1.0, -5.0, -13.0, -24.0, -34.0,
];

struct Voicing {
    body: &'static [f64; 15],
    /// Extra level change per octave of harmonic number.
    slope: f64,
    /// Level of harmonics above the fundamental at 220 Hz, and its change per octave of pitch.
    step: f64,
    step_per_octave: f64,
}

fn voicing(kind: FreeReedKind) -> Voicing {
    match kind {
        FreeReedKind::Bandoneon => Voicing {
            body: &BANDONEON,
            slope: -0.7,
            step: 4.0,
            step_per_octave: -8.0,
        },
        FreeReedKind::Concertina => Voicing {
            body: &CONCERTINA,
            slope: -0.9,
            step: 2.0,
            step_per_octave: -8.0,
        },
        _ => Voicing {
            body: &ACCORDION,
            slope: -0.5,
            step: 5.5,
            step_per_octave: -11.3,
        },
    }
}

/// Resonance at `hz`, interpolated over the half-octave knots.
fn body(knots: &[f64; 15], hz: f64) -> f64 {
    let x = ((hz / 100.0).log2() * 2.0).clamp(0.0, 14.0);
    let i = (x as usize).min(13);
    knots[i] + (knots[i + 1] - knots[i]) * (x - i as f64)
}

/// A repeatable value in `0.0..1.0` for `seed`.
fn noise(seed: u64) -> f64 {
    let mut x = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
}

/// Beats per second of a tremolo register at `key`: slower in the bass, gentle on top.
fn beat_hz(key: u8) -> f64 {
    (1.6 + f64::from(i16::from(key) - 60) * 0.05).clamp(1.0, 3.4)
}

/// One generated loop and the rate that puts it on pitch.
struct Loop {
    pcm: Vec<i16>,
    rate: u32,
}

/// What a sample of the rebuilt SoundFont is made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Source {
    #[cfg_attr(
        all(feature = "recorded-reeds", not(feature = "loadable-reeds")),
        allow(dead_code)
    )]
    Synthesized { patch: Patch, key: u8 },
    #[cfg(any(feature = "recorded-reeds", feature = "loadable-reeds"))]
    Recorded {
        recording: usize,
        instrument: FreeReedKind,
    },
}

/// One layer of one key: which sample it plays and with what SF2 generators.
pub(crate) struct ReedZone {
    pub velocities: (u8, u8),
    pub source: Source,
    pub generators: BTreeMap<u16, u16>,
}

/// A sample and its loop, in frames from its start.
pub(crate) struct Reed {
    pub pcm: Vec<i16>,
    pub loop_start: usize,
    pub loop_end: usize,
    pub rate: u32,
    pub root: u8,
}

/// The zones that sound `key` of `patch`.
pub(crate) fn zones(patch: Patch, key: u8) -> Vec<ReedZone> {
    #[cfg(any(feature = "recorded-reeds", feature = "loadable-reeds"))]
    if recorded::available() {
        return recorded::zones(patch, key);
    }
    synthesized_zones(key)
        .into_iter()
        .map(|(velocities, generators)| ReedZone {
            velocities,
            source: Source::Synthesized { patch, key },
            generators,
        })
        .collect()
}

/// Make the sample of `source`; with `high_quality` it is meant to be oversampled.
pub(crate) fn sample(source: Source, high_quality: bool) -> Result<Reed, Error> {
    match source {
        Source::Synthesized { patch, key } => {
            let reed = synthesize(patch, key, high_quality);
            Ok(Reed {
                loop_start: 0,
                loop_end: reed.pcm.len(),
                pcm: reed.pcm,
                rate: reed.rate,
                root: key,
            })
        }
        #[cfg(any(feature = "recorded-reeds", feature = "loadable-reeds"))]
        Source::Recorded {
            recording,
            instrument,
        } => recorded::sample(recording, instrument, high_quality),
    }
}

/// Build the loop of `key` for `patch`.
fn synthesize(patch: Patch, key: u8, high_quality: bool) -> Loop {
    let frames = if high_quality { LOOP * 2 } else { LOOP };
    let base = if high_quality { RATE * 2.0 } else { RATE };
    let step = base / frames as f64;
    let pitch = 440.0 * ((f64::from(key) - 69.0) / 12.0).exp2();
    // Bins of the written reed, even so the 16' reed also fits the loop exactly.
    let written = (((pitch / step / 2.0).round() as usize) * 2).max(2);
    let rate = (pitch * frames as f64 / written as f64).round();
    let bin = rate / frames as f64;
    let beat = ((beat_hz(key) / bin).round() as usize).max(2);

    // (bins of the fundamental, amplitude, reed number)
    let mut reeds = Vec::new();
    match patch.middle {
        0 => {}
        1 => reeds.push((written, 1.0, 0)),
        2 => reeds.extend([(written, 1.0, 0), (written + beat, 0.8, 1)]),
        _ => reeds.extend([
            (written - beat, 0.75, 2),
            (written, 1.0, 0),
            (written + beat + 1, 0.75, 1),
        ]),
    }
    if patch.low {
        reeds.push((written / 2, 0.7, 3));
    }
    if patch.high {
        let level = if patch.kind == FreeReedKind::Bandoneon {
            0.8
        } else {
            0.5
        };
        reeds.push((written * 2, level, 4));
    }

    let voice = voicing(patch.kind);
    let mut real = vec![0.0_f64; frames];
    let mut imaginary = vec![0.0_f64; frames];
    for (fundamental, level, reed) in reeds {
        let hz = fundamental as f64 * bin;
        let octaves = (hz / 220.0).log2().clamp(-1.0, 1.9);
        for harmonic in 1.. {
            let index = fundamental * harmonic;
            let frequency = index as f64 * bin;
            if frequency > CEILING || index >= frames / 2 {
                break;
            }
            let seed = (patch.kind as u64) << 40
                | u64::from(key) << 24
                | (reed as u64) << 16
                | harmonic as u64;
            let mut db = body(voice.body, frequency) + voice.slope * (harmonic as f64).log2();
            if harmonic > 1 {
                db += voice.step + voice.step_per_octave * octaves;
                db += (noise(seed) - 0.5) * 4.0;
            }
            let amplitude = level * 10.0_f64.powf(db / 20.0);
            // Partly aligned phases keep the buzz of a free reed without its peaks.
            let phase = std::f64::consts::PI * (noise(seed ^ 0x5555) - 0.5) * 1.4;
            real[index] += amplitude * phase.cos();
            imaginary[index] += amplitude * phase.sin();
        }
    }
    // Air through the reed slots, far below the tone.
    let tone: f64 = real
        .iter()
        .zip(&imaginary)
        .map(|(r, i)| r * r + i * i)
        .sum::<f64>()
        .sqrt();
    let (from, to) = ((1_500.0 / bin) as usize, (6_000.0 / bin) as usize);
    let hiss = tone * 0.004 / ((to - from) as f64).sqrt();
    for index in from..to.min(frames / 2) {
        let phase = std::f64::consts::TAU * noise((u64::from(key) << 32) | index as u64);
        real[index] += hiss * phase.cos();
        imaginary[index] += hiss * phase.sin();
    }

    inverse_fft(&mut real, &mut imaginary);
    let rms = (real.iter().map(|x| x * x).sum::<f64>() / frames as f64).sqrt();
    let peak = real.iter().fold(0.0_f64, |peak, x| peak.max(x.abs()));
    let gain = (LEVEL / rms.max(1e-12)).min(32_000.0 / peak.max(1e-12));
    Loop {
        pcm: real
            .iter()
            .map(|x| (x * gain).round().clamp(-32_768.0, 32_767.0) as i16)
            .collect(),
        rate: rate as u32,
    }
}

/// In-place radix-2 inverse transform, unscaled. The length is a power of two.
fn inverse_fft(real: &mut [f64], imaginary: &mut [f64]) {
    let length = real.len();
    let bits = length.trailing_zeros();
    for i in 0..length {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if j > i {
            real.swap(i, j);
            imaginary.swap(i, j);
        }
    }
    let twiddles: Vec<(f64, f64)> = (0..length / 2)
        .map(|k| {
            let (sin, cos) = (std::f64::consts::TAU * k as f64 / length as f64).sin_cos();
            (cos, sin)
        })
        .collect();
    let mut half = 1;
    while half < length {
        let stride = length / (2 * half);
        for start in (0..length).step_by(2 * half) {
            for k in 0..half {
                let (cos, sin) = twiddles[k * stride];
                let (a, b) = (start + k, start + k + half);
                let r = real[b] * cos - imaginary[b] * sin;
                let i = real[b] * sin + imaginary[b] * cos;
                real[b] = real[a] - r;
                imaginary[b] = imaginary[a] - i;
                real[a] += r;
                imaginary[a] += i;
            }
        }
        half *= 2;
    }
}

/// Envelope and brightness of one key, as SF2 generators for three velocity ranges.
fn synthesized_zones(key: u8) -> [((u8, u8), BTreeMap<u16, u16>); 3] {
    let timecents = |seconds: f64| (1200.0 * seconds.log2()).round() as i16 as u16;
    let cents = |hz: f64| {
        (1200.0 * (hz / 8.176).log2())
            .round()
            .clamp(1_500.0, 13_500.0) as i32
    };
    // Low reeds take longer to speak.
    let attack = (0.085 - f64::from(i16::from(key) - 48) * 0.0011).clamp(0.03, 0.11);
    let pitch = 440.0 * ((f64::from(key) - 69.0) / 12.0).exp2();
    [
        ((0, 55), 3_500.0, 5.0),
        ((56, 95), 6_500.0, 9.0),
        ((96, 127), 12_000.0, 16.0),
    ]
    .map(|(velocities, hz, multiple): (_, f64, f64)| {
        let open = cents(hz.max(pitch * multiple));
        // The filter opens during the attack, so low harmonics speak first.
        let closed = (open - 2_400).max(1_500);
        let generators = BTreeMap::from([
            (8, closed as u16),
            (11, (open - closed) as u16),
            (26, timecents(attack * 1.5)),
            (29, 0),
            (30, timecents(0.1)),
            (34, timecents(attack)),
            (38, timecents(0.09)),
            (54, 1),
            (58, u16::from(key)),
        ]);
        (velocities, generators)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCORDION_MUSETTE: Patch = Patch {
        kind: FreeReedKind::Accordion,
        low: true,
        middle: 3,
        high: true,
    };

    #[test]
    fn the_loop_is_seamless_repeatable_and_on_pitch() {
        for high_quality in [false, true] {
            let first = synthesize(ACCORDION_MUSETTE, 40, high_quality);
            let again = synthesize(ACCORDION_MUSETTE, 40, high_quality);
            assert_eq!(first.pcm, again.pcm);
            // The step from the last frame back to the first is no larger than inside.
            let inside = first
                .pcm
                .windows(2)
                .map(|w| i32::from(w[1]).abs_diff(i32::from(w[0])))
                .max()
                .unwrap_or(0);
            let seam = i32::from(first.pcm[0]).abs_diff(i32::from(first.pcm[first.pcm.len() - 1]));
            assert!(seam <= inside);
            // The written reed completes a whole number of periods, within a cent of the key.
            let pitch = 440.0 * ((40.0 - 69.0) / 12.0_f64).exp2();
            let cycles = pitch * first.pcm.len() as f64 / f64::from(first.rate);
            assert!((cycles - cycles.round()).abs() < cycles * 0.0006);
        }
    }

    /// How strongly the level of the loop swings below 10 Hz, relative to its mean.
    fn beating(patch: Patch, key: u8) -> f64 {
        let reed = synthesize(patch, key, false);
        let block = (reed.rate / 50) as usize;
        let levels: Vec<f64> = reed
            .pcm
            .chunks_exact(block)
            .map(|c| (c.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / c.len() as f64).sqrt())
            .collect();
        let mean = levels.iter().sum::<f64>() / levels.len() as f64;
        let spread = levels.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / levels.len() as f64;
        spread.sqrt() / mean
    }

    #[test]
    fn only_tremolo_registers_beat() {
        let patch = |kind, middle, high| Patch {
            kind,
            low: false,
            middle,
            high,
        };
        let tremolo = beating(patch(FreeReedKind::Accordion, 2, false), 69);
        let bandoneon = beating(patch(FreeReedKind::Bandoneon, 1, true), 69);
        let concertina = beating(patch(FreeReedKind::Concertina, 1, false), 69);
        assert!(tremolo > 0.2, "{tremolo}");
        assert!(bandoneon < 0.05, "{bandoneon}");
        assert!(concertina < 0.05, "{concertina}");
    }

    #[test]
    fn louder_notes_open_the_filter_further() {
        let [soft, medium, loud] = synthesized_zones(60);
        let cutoff = |zone: &((u8, u8), BTreeMap<u16, u16>)| zone.1[&8] + zone.1[&11];
        assert!(cutoff(&soft) < cutoff(&medium) && cutoff(&medium) < cutoff(&loud));
        assert_eq!((soft.0.0, loud.0.1), (0, 127));
    }
}

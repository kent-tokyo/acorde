//! Recorded single accordion reeds: TinySOL (IRCAM Studio On Line), CC BY 4.0.
//! See `assets/ATTRIBUTION.md`; `scripts/build_reed_samples.py` builds `assets/reeds.bin`.
//!
//! One take every third key at two dynamics. Each reed of a note is its own zone, so a
//! tremolo, an octave register and each instrument's tone come from how reeds are combined.

use std::collections::BTreeMap;

use acorde_core::FreeReedKind;

use super::{Patch, Reed, ReedZone, Source, beat_hz};
use crate::Error;

/// SHA-256 of `assets/reeds.bin`; loaded bytes must be exactly this file.
#[cfg_attr(feature = "recorded-reeds", allow(dead_code))]
const ASSET_SHA256: &str = "dd2a8420882ef7a6bbf26e7e05a77ec7c21ece40b959d3554c5f8051928e1c50";

#[cfg(feature = "recorded-reeds")]
fn asset() -> &'static [u8] {
    include_bytes!("../../assets/reeds.bin")
}

#[cfg(not(feature = "recorded-reeds"))]
static LOADED: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();

#[cfg(not(feature = "recorded-reeds"))]
fn asset() -> &'static [u8] {
    LOADED.get().map_or(&[], Vec::as_slice)
}

/// Whether there are recordings to play.
pub(crate) fn available() -> bool {
    !asset().is_empty()
}

/// Play free reeds with the recordings in `bytes`, this crate's `assets/reeds.bin`. Nothing
/// else is accepted. With the `recorded-reeds` feature they are built in and this only checks
/// the bytes.
pub fn load_reed_recordings(bytes: Vec<u8>) -> Result<(), Error> {
    use sha2::{Digest, Sha256};
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if digest != ASSET_SHA256 {
        return Err(Error::InvalidSample);
    }
    #[cfg(not(feature = "recorded-reeds"))]
    let _ = LOADED.set(bytes);
    Ok(())
}
const HEADER: usize = 12;
const ENTRY: usize = 24;
/// Velocity from which the loudly played takes sound.
const FORTE: u8 = 96;

struct Recording {
    key: u8,
    loud: bool,
    loop_start: usize,
    loop_end: usize,
    /// Where the Vorbis stream lies in the asset.
    data: (usize, usize),
    gain: f32,
    /// Measured fundamental in hertz.
    pitch: f64,
}

fn word(at: usize) -> u32 {
    let data = asset();
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

fn sample_rate() -> u32 {
    word(8)
}

fn count() -> usize {
    usize::from(u16::from_le_bytes([asset()[6], asset()[7]]))
}

fn recording(number: usize) -> Recording {
    let at = HEADER + number * ENTRY;
    let start = HEADER
        + count() * ENTRY
        + (0..number)
            .map(|n| word(HEADER + n * ENTRY + 12) as usize)
            .sum::<usize>();
    Recording {
        key: asset()[at],
        loud: asset()[at + 1] == 1,
        loop_start: word(at + 4) as usize,
        loop_end: word(at + 8) as usize,
        data: (start, start + word(at + 12) as usize),
        gain: f32::from_bits(word(at + 16)),
        pitch: f64::from(f32::from_bits(word(at + 20))),
    }
}

/// The take of the wanted dynamic recorded nearest `key`.
fn nearest(key: i32, loud: bool) -> usize {
    (0..count())
        .filter(|&n| recording(n).loud == loud)
        .min_by_key(|&n| (i32::from(recording(n).key) - key).abs())
        .unwrap_or(0)
}

/// One reed of a note.
struct Voice {
    /// Semitones from the written key.
    octave: i32,
    /// Hertz above the reed's nominal pitch, for tremolo.
    detune: f64,
    decibels: f64,
    /// SF2 pan, -500 (left) to 500.
    pan: i16,
    /// Play the take of the other dynamic, so two reeds of one pitch are not copies.
    other: bool,
}

fn voice(octave: i32, detune: f64, decibels: f64, pan: i16, other: bool) -> Voice {
    Voice {
        octave,
        detune,
        decibels,
        pan,
        other,
    }
}

fn voices(patch: Patch, key: u8) -> Vec<Voice> {
    let beat = beat_hz(key);
    let mut voices = Vec::new();
    match (patch.kind, patch.middle) {
        (_, 0) => {}
        (FreeReedKind::Accordion, 2) => voices.extend([
            voice(0, 0.0, 0.0, -110, false),
            voice(0, beat, -3.0, 110, true),
        ]),
        (FreeReedKind::Accordion, 3) => voices.extend([
            voice(0, -beat, -4.0, -160, true),
            voice(0, 0.0, 0.0, 0, false),
            voice(0, beat * 1.15, -4.0, 160, true),
        ]),
        (FreeReedKind::Bandoneon, _) => voices.push(voice(0, 0.0, 0.0, -70, false)),
        _ => voices.push(voice(0, 0.0, 0.0, 0, false)),
    }
    if patch.low {
        voices.push(voice(-12, 0.0, -3.0, -40, false));
    }
    if patch.high {
        let (decibels, pan) = if patch.kind == FreeReedKind::Bandoneon {
            (-2.0, 70)
        } else {
            (-6.0, 40)
        };
        voices.push(voice(12, 0.0, decibels, pan, false));
    }
    voices
}

/// The zones of `key`: each reed for soft, medium and loud notes.
pub(super) fn zones(patch: Patch, key: u8) -> Vec<ReedZone> {
    let timecents = |seconds: f64| (1200.0 * seconds.log2()).round() as i16 as u16;
    let cents = |hz: f64| {
        (1200.0 * (hz / 8.176).log2())
            .round()
            .clamp(1_500.0, 13_500.0) as u16
    };
    let pitch = 440.0 * ((f64::from(key) - 69.0) / 12.0).exp2();
    let mut zones = Vec::new();
    for voice in voices(patch, key) {
        let target = i32::from(key) + voice.octave;
        // A reed outside the recorded compass would be pure transposition: leave it out.
        if voice.octave != 0 && !(28..=108).contains(&target) {
            continue;
        }
        for (velocities, loud, cutoff) in [
            ((0, 55), false, Some((pitch * 6.0).max(3_200.0))),
            ((56, FORTE - 1), false, None),
            ((FORTE, 127), true, None),
        ] {
            let number = nearest(target, loud != voice.other);
            let take = recording(number);
            // Tune the take to equal temperament, then add the tremolo offset.
            let nominal = 440.0 * ((f64::from(take.key) - 69.0) / 12.0).exp2();
            let frequency = 440.0 * ((f64::from(target) - 69.0) / 12.0).exp2();
            let tune =
                1200.0 * ((frequency + voice.detune) / frequency * nominal / take.pitch).log2();
            let coarse = (tune / 100.0).trunc();
            let root = (i32::from(take.key) - voice.octave).clamp(0, 127) as u16;
            let mut generators = BTreeMap::from([
                (17, voice.pan as u16),
                (34, timecents(0.004)),
                (38, timecents(0.11)),
                (48, (-voice.decibels / 0.04).round() as u16),
                (51, coarse as i16 as u16),
                (52, (tune - coarse * 100.0).round() as i16 as u16),
                (54, 1),
                (58, root),
            ]);
            if let Some(hz) = cutoff {
                generators.insert(8, cents(hz));
            }
            zones.push(ReedZone {
                velocities,
                source: Source::Recorded {
                    recording: number,
                    instrument: patch.kind,
                },
                generators,
            });
        }
    }
    zones
}

/// A biquad from the RBJ cookbook, in transposed direct form.
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

impl Biquad {
    fn peaking(rate: f64, hz: f64, q: f64, decibels: f64) -> Self {
        let amplitude = 10.0_f64.powf(decibels / 40.0);
        let (sin, cos) = (std::f64::consts::TAU * hz / rate).sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha / amplitude;
        Self {
            b: [
                (1.0 + alpha * amplitude) / a0,
                -2.0 * cos / a0,
                (1.0 - alpha * amplitude) / a0,
            ],
            a: [-2.0 * cos / a0, (1.0 - alpha / amplitude) / a0],
        }
    }

    fn shelf(rate: f64, hz: f64, decibels: f64, high: bool) -> Self {
        let amplitude = 10.0_f64.powf(decibels / 40.0);
        let (sin, cos) = (std::f64::consts::TAU * hz / rate).sin_cos();
        let beta = 2.0 * amplitude.sqrt() * sin / std::f64::consts::SQRT_2;
        let (plus, minus) = (amplitude + 1.0, amplitude - 1.0);
        let sign = if high { 1.0 } else { -1.0 };
        let a0 = plus - sign * minus * cos + beta;
        Self {
            b: [
                amplitude * (plus + sign * minus * cos + beta) / a0,
                -2.0 * sign * amplitude * (minus + sign * plus * cos) / a0,
                amplitude * (plus + sign * minus * cos - beta) / a0,
            ],
            a: [
                2.0 * sign * (minus - sign * plus * cos) / a0,
                (plus - sign * minus * cos - beta) / a0,
            ],
        }
    }

    fn run(&self, samples: &mut [f64]) {
        let (mut first, mut second) = (0.0, 0.0);
        for sample in samples {
            let input = *sample;
            let output = self.b[0] * input + first;
            first = self.b[1] * input - self.a[0] * output + second;
            second = self.b[2] * input - self.a[1] * output;
            *sample = output;
        }
    }
}

/// How the case of each instrument colours the reed.
fn filters(kind: FreeReedKind, rate: f64) -> Vec<Biquad> {
    match kind {
        // Nasal and woody: the two resonances of the bandoneon's open reed blocks.
        FreeReedKind::Bandoneon => vec![
            Biquad::shelf(rate, 220.0, -3.0, false),
            Biquad::peaking(rate, 900.0, 1.1, 4.0),
            Biquad::peaking(rate, 2_200.0, 1.4, 3.0),
            Biquad::shelf(rate, 6_500.0, -3.0, true),
        ],
        // A small case: little body, a clear top.
        FreeReedKind::Concertina => vec![
            Biquad::shelf(rate, 350.0, -7.0, false),
            Biquad::peaking(rate, 1_600.0, 0.9, 3.0),
            Biquad::shelf(rate, 4_000.0, 2.0, true),
        ],
        _ => vec![Biquad::shelf(rate, 7_000.0, -2.0, true)],
    }
}

/// Decode one take and give it the tone of `kind`.
pub(super) fn sample(
    number: usize,
    kind: FreeReedKind,
    _high_quality: bool,
) -> Result<Reed, Error> {
    let take = recording(number);
    let decoded = crate::prepare::decode_vorbis(&asset()[take.data.0..take.data.1])?;
    let rate = sample_rate();
    let mut samples: Vec<f64> = decoded.iter().map(|&x| f64::from(x)).collect();
    let level = |x: &[f64]| (x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64).sqrt();
    let before = level(&samples);
    for filter in filters(kind, f64::from(rate)) {
        filter.run(&mut samples);
    }
    // The colouring must not change how loud the take is.
    let gain = f64::from(take.gain) * before / level(&samples).max(1e-9);
    let pcm: Vec<i16> = samples
        .iter()
        .map(|x| (x * gain).round().clamp(-32_768.0, 32_767.0) as i16)
        .collect();
    let loop_end = take.loop_end.min(pcm.len());
    Ok(Reed {
        loop_start: take.loop_start.min(loop_end),
        loop_end,
        pcm,
        rate,
        root: take.key,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [FreeReedKind; 3] = [
        FreeReedKind::Accordion,
        FreeReedKind::Bandoneon,
        FreeReedKind::Concertina,
    ];

    fn load() {
        load_reed_recordings(include_bytes!("../../assets/reeds.bin").to_vec()).unwrap();
    }

    #[test]
    fn only_the_shipped_recordings_load() {
        load();
        assert!(load_reed_recordings(vec![0; 64]).is_err());
    }

    #[test]
    fn every_recording_decodes_with_a_loop_and_leaves_headroom() {
        load();
        for number in 0..count() {
            for kind in KINDS {
                let reed = sample(number, kind, false).unwrap();
                assert!(reed.loop_start + 1_000 < reed.loop_end && reed.loop_end <= reed.pcm.len());
                let peak = reed.pcm.iter().map(|x| x.unsigned_abs()).max().unwrap();
                assert!((1_000..32_000).contains(&peak), "{number} {kind:?} {peak}");
            }
        }
    }

    #[test]
    fn each_key_plays_takes_recorded_nearby_and_stays_in_tune() {
        load();
        for loud in [false, true] {
            for key in 28..=108 {
                let take = recording(nearest(key, loud));
                assert!((i32::from(take.key) - key).abs() <= 1, "{key}");
                let nominal = 440.0 * ((f64::from(take.key) - 69.0) / 12.0).exp2();
                assert!(
                    (1200.0 * (take.pitch / nominal).log2()).abs() < 30.0,
                    "{key}"
                );
            }
        }
    }

    #[test]
    fn registers_choose_the_reeds() {
        load();
        let patch = |kind, low, middle, high| Patch {
            kind,
            low,
            middle,
            high,
        };
        let reeds = |p, key| voices(p, key).len();
        assert_eq!(reeds(patch(FreeReedKind::Accordion, true, 3, true), 60), 5);
        assert_eq!(reeds(patch(FreeReedKind::Bandoneon, false, 1, true), 60), 2);
        assert_eq!(
            reeds(patch(FreeReedKind::Concertina, false, 1, false), 60),
            1
        );
        // No 4' reed above the recorded compass.
        let top = zones(patch(FreeReedKind::Bandoneon, false, 1, true), 100);
        assert_eq!(top.len(), 3);
    }
}

//! A learned harmony reading: chords, inversions, local keys and Roman
//! numerals.
//!
//! A small network reads the inputs of [`crate::harmony_features`] at every
//! sounding slice, once for each of the twelve possible roots, with the same
//! weights. It gives the chord's root and quality, its inversion and whether
//! the candidate is the tonic of a major or minor key.
//!
//! Two models share this code, told apart by [`HarmonyAnalysis::model_id`]:
//!
//! - `free-harmony-v1`, the default (`harmony_model_free_v1.bin`), trained by
//!   `scripts/train_free_harmony_model.py` on public domain and CC0 scores and
//!   generated progressions. Local keys come from
//!   [`crate::estimate_local_key_regions`]. Its chords then follow three
//!   conventions of harmonic analysis ([`apply_conventions`]).
//! - `dcml-harmony-v1`, with the `learned-models` feature
//!   (`harmony_model_v1.bin`, see `MODELS.md` for its licence), which also
//!   reads local keys, as a path through the piece that pays for every change.

use crate::chordify::SoundingSlice;
use crate::harmony_features::{INPUTS, ROWS, harmony_inputs};
use crate::{agreed_concert_key_at_measure, estimate_local_key_regions};
use acorde_core::{KeySignature, NoteAddr, Score};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// Whether the model in this build also reads local keys.
const READS_KEYS: bool = cfg!(feature = "learned-models");
#[cfg(feature = "learned-models")]
const MODEL_ID: &str = "dcml-harmony-v1";
#[cfg(feature = "learned-models")]
const MODEL_BYTES: &[u8] = include_bytes!("harmony_model_v1.bin");
#[cfg(not(feature = "learned-models"))]
const MODEL_ID: &str = "free-harmony-v1";
#[cfg(not(feature = "learned-models"))]
const MODEL_BYTES: &[u8] = include_bytes!("harmony_model_free_v1.bin");
/// Whether the chords follow [`apply_conventions`]. The DCML model learned the
/// same conventions from its own labels.
const CONVENTIONS: bool = !cfg!(feature = "learned-models");
/// Different chords after a six-four in which its dominant may arrive.
const SIX_FOUR_REACH: usize = 5;
/// Slices after a six-four searched for that dominant.
const SIX_FOUR_SLICES: usize = 12;
/// Log-probability a key change has to earn.
const KEY_CHANGE_COST: f32 = 2.0;
const QUALITIES: usize = 12;
const INVERSIONS: usize = 4;
const OUTPUTS: usize = QUALITIES + INVERSIONS + 2;

/// Chord quality, in the DCML vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum HarmonyQuality {
    Major,
    Minor,
    DominantSeventh,
    Diminished,
    DiminishedSeventh,
    MinorSeventh,
    HalfDiminishedSeventh,
    MajorSeventh,
    Augmented,
    GermanSixth,
    ItalianSixth,
    FrenchSixth,
}

/// The model's class order.
const QUALITY_ORDER: [HarmonyQuality; QUALITIES] = [
    HarmonyQuality::Major,
    HarmonyQuality::Minor,
    HarmonyQuality::DominantSeventh,
    HarmonyQuality::Diminished,
    HarmonyQuality::DiminishedSeventh,
    HarmonyQuality::MinorSeventh,
    HarmonyQuality::HalfDiminishedSeventh,
    HarmonyQuality::MajorSeventh,
    HarmonyQuality::Augmented,
    HarmonyQuality::GermanSixth,
    HarmonyQuality::ItalianSixth,
    HarmonyQuality::FrenchSixth,
];

impl HarmonyQuality {
    fn is_seventh(self) -> bool {
        matches!(
            self,
            Self::DominantSeventh
                | Self::DiminishedSeventh
                | Self::MinorSeventh
                | Self::HalfDiminishedSeventh
                | Self::MajorSeventh
        )
    }
}

/// One chord of [`analyze_harmony`], held until the chord, inversion or key
/// changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct HarmonySegment {
    /// Physical measure of the segment start.
    pub measure: usize,
    /// Quarter-note beat from the start of that measure.
    pub beat: f64,
    /// Quarter-note offset from the start of the score.
    pub offset: f64,
    /// Length in quarter notes.
    pub duration: f64,
    /// Concert-pitch root name such as `F#` or `Bb`.
    pub root: String,
    pub quality: HarmonyQuality,
    /// 0 root position, 1 third in the bass, 2 fifth, 3 seventh.
    pub inversion: u8,
    /// Local key.
    pub key: KeySignature,
    /// Roman numeral in the DCML convention: degrees of the natural scale of
    /// the key (`#viio7` for the leading-tone chord in minor).
    pub roman_numeral: String,
    /// Mean model probability of this root and quality over the segment.
    pub probability: f64,
    /// Notes sounding in the segment's first slice.
    pub evidence: Vec<NoteAddr>,
}

/// Result of [`analyze_harmony`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct HarmonyAnalysis {
    pub model_id: String,
    pub segments: Vec<HarmonySegment>,
}

struct Layer {
    inputs: usize,
    outputs: usize,
    /// `inputs` rows of `outputs` weights, so a sparse input adds whole rows.
    weights: Vec<f32>,
    bias: Vec<f32>,
}

impl Layer {
    fn row(&self, input: usize) -> &[f32] {
        &self.weights[input * self.outputs..][..self.outputs]
    }

    /// The bias plus one weighted row per input, added in the order given.
    fn apply(&self, nonzero: &[(usize, f32)]) -> Vec<f32> {
        let mut out = self.bias.clone();
        // Four rows at a time, so the sums are stored a quarter as often.
        let (groups, rest) = nonzero.as_chunks::<4>();
        for &[(a, va), (b, vb), (c, vc), (d, vd)] in groups {
            let n = out.len();
            let (ra, rb) = (&self.row(a)[..n], &self.row(b)[..n]);
            let (rc, rd) = (&self.row(c)[..n], &self.row(d)[..n]);
            for i in 0..n {
                out[i] = out[i] + va * ra[i] + vb * rb[i] + vc * rc[i] + vd * rd[i];
            }
        }
        for &(input, value) in rest {
            for (o, w) in out.iter_mut().zip(self.row(input)) {
                *o += value * w;
            }
        }
        out
    }
}

fn model() -> &'static [Layer] {
    static MODEL: OnceLock<Vec<Layer>> = OnceLock::new();
    MODEL.get_or_init(|| {
        fn take<'a>(data: &mut &'a [u8], n: usize) -> &'a [u8] {
            let (head, tail) = data.split_at(n);
            *data = tail;
            head
        }
        fn floats(data: &mut &[u8], n: usize) -> Vec<f32> {
            take(data, n * 4)
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&b| f32::from_le_bytes(b))
                .collect()
        }
        let mut data = MODEL_BYTES;
        assert_eq!(take(&mut data, 4), b"AHM1", "harmony model header");
        let count = take(&mut data, 1)[0];
        let layers: Vec<Layer> = (0..count)
            .map(|_| {
                let size = take(&mut data, 4);
                let inputs = usize::from(u16::from_le_bytes([size[0], size[1]]));
                let outputs = usize::from(u16::from_le_bytes([size[2], size[3]]));
                let scale = floats(&mut data, outputs);
                let bias = floats(&mut data, outputs);
                let quantized = take(&mut data, inputs * outputs);
                let mut weights = vec![0.0; inputs * outputs];
                for (output, row) in quantized.chunks_exact(inputs).enumerate() {
                    for (input, &q) in row.iter().enumerate() {
                        weights[input * outputs + output] =
                            f32::from(i8::from_le_bytes([q])) * scale[output];
                    }
                }
                Layer {
                    inputs,
                    outputs,
                    weights,
                    bias,
                }
            })
            .collect();
        assert!(data.is_empty(), "harmony model has trailing bytes");
        assert_eq!(layers[0].inputs, INPUTS, "harmony model inputs");
        assert_eq!(layers[layers.len() - 1].outputs, OUTPUTS);
        layers
    })
}

/// Network outputs for the twelve candidate roots of one slice.
fn forward(inputs: &[f32]) -> [[f32; OUTPUTS]; 12] {
    let layers = model();
    let nonzero: Vec<(usize, f32)> = inputs
        .iter()
        .copied()
        .enumerate()
        .filter(|&(_, value)| value != 0.0)
        .collect();
    let mut rotated = Vec::with_capacity(nonzero.len());
    let mut active = Vec::new();
    std::array::from_fn(|root| {
        rotated.clear();
        rotated.extend(nonzero.iter().map(|&(index, value)| {
            if index < ROWS * 12 {
                let class = index % 12;
                (index - class + (class + 12 - root) % 12, value)
            } else {
                (index, value)
            }
        }));
        let mut hidden = layers[0].apply(&rotated);
        for layer in &layers[1..] {
            active.clear();
            active.extend(
                hidden
                    .iter()
                    .map(|v| v.max(0.0))
                    .enumerate()
                    .filter(|&(_, v)| v != 0.0),
            );
            hidden = layer.apply(&active);
        }
        std::array::from_fn(|i| hidden[i])
    })
}

fn log_softmax(values: &mut [f32]) {
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let total: f32 = values.iter().map(|v| (v - max).exp()).sum();
    let shift = max + total.ln();
    for value in values {
        *value -= shift;
    }
}

fn argmax(values: &[f32]) -> usize {
    let mut best = 0;
    for (index, value) in values.iter().enumerate() {
        if *value > values[best] {
            best = index;
        }
    }
    best
}

struct Reading {
    root: usize,
    quality: usize,
    inversion: usize,
    probability: f32,
    keys: [f32; 24],
    /// Log-probability of every root and quality.
    chords: [f32; 12 * QUALITIES],
    /// The inversion each candidate root would have.
    inversions: [usize; 12],
}

impl Reading {
    fn set(&mut self, root: usize, quality: usize, inversion: usize) {
        self.root = root;
        self.quality = quality;
        self.inversion = inversion;
        self.probability = self.chords[root * QUALITIES + quality].exp();
    }
}

fn read_slice(inputs: &[f32]) -> Reading {
    let out = forward(inputs);
    let mut chords = [0.0_f32; 12 * QUALITIES];
    let mut keys = [0.0_f32; 24];
    for (root, row) in out.iter().enumerate() {
        chords[root * QUALITIES..][..QUALITIES].copy_from_slice(&row[..QUALITIES]);
        keys[root * 2..][..2].copy_from_slice(&row[QUALITIES + INVERSIONS..]);
    }
    log_softmax(&mut chords);
    log_softmax(&mut keys);
    let best = argmax(&chords);
    let root = best / QUALITIES;
    let inversions = std::array::from_fn(|r| argmax(&out[r][QUALITIES..QUALITIES + INVERSIONS]));
    Reading {
        root,
        quality: best % QUALITIES,
        inversion: inversions[root],
        probability: chords[best].exp(),
        keys,
        chords,
        inversions,
    }
}

/// The pitch classes sounding in a slice, one bit each.
fn sounding(slice: &SoundingSlice) -> u16 {
    slice
        .midi
        .iter()
        .fold(0, |set, midi| set | 1 << midi.rem_euclid(12))
}

fn holds(set: u16, pc: usize) -> bool {
    set & (1 << (pc % 12)) != 0
}

/// Semitones from the root to the seventh, for the qualities that have one.
fn seventh(quality: HarmonyQuality) -> Option<usize> {
    use HarmonyQuality as Q;
    match quality {
        Q::DiminishedSeventh => Some(9),
        Q::DominantSeventh | Q::MinorSeventh | Q::HalfDiminishedSeventh => Some(10),
        Q::MajorSeventh => Some(11),
        _ => None,
    }
}

fn class_of(quality: HarmonyQuality) -> usize {
    QUALITY_ORDER
        .iter()
        .position(|q| *q == quality)
        .expect("every quality has a class")
}

/// Rewrites the model's chords as harmonic analysis names them:
///
/// 1. A seventh chord needs its seventh to sound; without it the chord is the
///    likeliest triad on the same root.
/// 2. A second-inversion triad followed by the chord on its bass is that
///    dominant's six-four (the cadential six-four), not a chord of its own.
/// 3. A dominant seventh whose root sounds neither here nor next to it is the
///    diminished chord on its third.
fn apply_conventions(slices: &[SoundingSlice], readings: &mut [Reading]) {
    use HarmonyQuality as Q;
    let major = class_of(Q::Major);
    let minor = class_of(Q::Minor);
    let dominant = class_of(Q::DominantSeventh);
    let diminished = class_of(Q::Diminished);
    let diminished_seventh = class_of(Q::DiminishedSeventh);

    for (slice, reading) in slices.iter().zip(readings.iter_mut()) {
        let quality = QUALITY_ORDER[reading.quality];
        let Some(interval) = seventh(quality) else {
            continue;
        };
        if holds(sounding(slice), reading.root + interval) {
            continue;
        }
        let root = reading.root;
        let triad = match quality {
            Q::DiminishedSeventh | Q::HalfDiminishedSeventh => diminished,
            _ if reading.chords[root * QUALITIES + minor]
                > reading.chords[root * QUALITIES + major] =>
            {
                minor
            }
            _ => major,
        };
        reading.set(root, triad, reading.inversion);
    }

    let bass = |slice: &SoundingSlice| slice.midi.first().map(|midi| midi.rem_euclid(12) as usize);
    for index in 0..readings.len() {
        let (root, quality) = (readings[index].root, readings[index].quality);
        let fifth = (root + 7) % 12;
        if (quality != major && quality != minor) || bass(&slices[index]) != Some(fifth) {
            continue;
        }
        let mut others = 0;
        let end = (index + 1 + SIX_FOUR_SLICES).min(readings.len());
        for next in index + 1..end {
            let later = &readings[next];
            if later.root == root && later.quality == quality && bass(&slices[next]) == Some(fifth)
            {
                continue;
            }
            if later.root == fifth && (later.quality == major || later.quality == dominant) {
                readings[index].set(fifth, major, 0);
                break;
            }
            others += 1;
            if others == SIX_FOUR_REACH {
                break;
            }
        }
    }

    for index in 0..readings.len() {
        if readings[index].quality != dominant {
            continue;
        }
        let around = slices[index.saturating_sub(1)..(index + 2).min(slices.len())]
            .iter()
            .fold(0, |set, slice| set | sounding(slice));
        let root = readings[index].root;
        let third = (root + 4) % 12;
        if holds(around, root) || !holds(around, third) || !holds(around, root + 10) {
            continue;
        }
        let quality = if holds(around, root + 1) {
            diminished_seventh
        } else {
            diminished
        };
        let inversion = match bass(&slices[index]).map(|pc| (pc + 12 - third) % 12) {
            Some(0) => 0,
            Some(3) => 1,
            Some(6) => 2,
            Some(9) => 3,
            _ => readings[index].inversions[third],
        };
        readings[index].set(third, quality, inversion);
    }
}

/// Best path through the key log-probabilities with a flat change cost.
fn key_path(readings: &[Reading], slices: &[SoundingSlice]) -> Vec<usize> {
    let weight = |s: &SoundingSlice| (s.duration as f32).clamp(0.05, 4.0).sqrt();
    let mut total = readings[0].keys.map(|v| v * weight(&slices[0]));
    let mut back = Vec::with_capacity(readings.len());
    for (reading, slice) in readings.iter().zip(slices).skip(1) {
        let best = argmax(&total);
        let jump = total[best] - KEY_CHANGE_COST;
        let mut from = [0_usize; 24];
        for state in 0..24 {
            if total[state] >= jump {
                from[state] = state;
            } else {
                from[state] = best;
                total[state] = jump;
            }
            total[state] += reading.keys[state] * weight(slice);
        }
        back.push(from);
    }
    let mut path = vec![argmax(&total); readings.len()];
    for index in (0..back.len()).rev() {
        path[index] = back[index][path[index + 1]];
    }
    path
}

/// The path state of every slice from the key-profile regions of its bar.
fn region_path(score: &Score, slices: &[SoundingSlice]) -> Vec<usize> {
    let regions = estimate_local_key_regions(score);
    let mut state = 0;
    slices
        .iter()
        .map(|slice| {
            if let Some(region) = regions.iter().find(|r| r.measure == slice.measure) {
                let minor = region.key.mode == "minor";
                let tonic = i32::from(region.key.fifths) + if minor { 3 } else { 0 };
                state = (tonic * 7).rem_euclid(12) as usize * 2 + usize::from(minor);
            }
            state
        })
        .collect()
}

/// Spellings are positions on the line of fifths with C = 0.
fn tpc_name(tpc: i32) -> String {
    const LETTERS: [char; 7] = ['F', 'C', 'G', 'D', 'A', 'E', 'B'];
    let letter = LETTERS[(tpc + 1).rem_euclid(7) as usize];
    let alter = (tpc + 1).div_euclid(7);
    let accidental = if alter < 0 { "b" } else { "#" };
    format!(
        "{letter}{}",
        accidental.repeat(alter.unsigned_abs() as usize)
    )
}

/// The spelling of pitch class `pc` nearest to `near` on the line of fifths.
fn spell(pc: usize, near: i32) -> i32 {
    let base = (pc as i32 * 7).rem_euclid(12);
    [base - 24, base - 12, base, base + 12, base + 24]
        .into_iter()
        .min_by_key(|tpc| ((tpc - near).abs(), tpc.abs()))
        .unwrap_or(base)
}

/// The key of a path state, spelled nearest to the written signature.
fn key_of(state: usize, signature: i32) -> (i32, bool) {
    let (pc, minor) = (state / 2, state % 2 == 1);
    // A minor tonic sits three fifths above its signature.
    let shift = if minor { 3 } else { 0 };
    (spell(pc, signature + shift), minor)
}

/// Scale-degree numeral of `root` in the key, with accidentals against the
/// natural major or minor scale, and the degree's index.
fn degree(root: i32, tonic: i32, minor: bool) -> (String, usize) {
    const NUMERALS: [&str; 7] = ["I", "II", "III", "IV", "V", "VI", "VII"];
    const MAJOR: [i32; 7] = [0, 2, 4, -1, 1, 3, 5];
    const MINOR: [i32; 7] = [0, 2, -3, -1, 1, -4, -2];
    let interval = root - tonic;
    let index = (interval * 4).rem_euclid(7) as usize;
    let alter = (interval - if minor { MINOR } else { MAJOR }[index]).div_euclid(7);
    let accidental = if alter < 0 { "b" } else { "#" };
    let prefix = accidental.repeat(alter.unsigned_abs() as usize);
    (format!("{prefix}{}", NUMERALS[index]), index)
}

fn figure(numeral: &str, quality: HarmonyQuality, inversion: u8) -> String {
    use HarmonyQuality as Q;
    match quality {
        Q::GermanSixth => return "Ger65".to_string(),
        Q::ItalianSixth => return "It6".to_string(),
        Q::FrenchSixth => return "Fr43".to_string(),
        _ => {}
    }
    let lower = matches!(
        quality,
        Q::Minor
            | Q::MinorSeventh
            | Q::Diminished
            | Q::DiminishedSeventh
            | Q::HalfDiminishedSeventh
    );
    let numeral = if lower {
        numeral.replace('I', "i").replace('V', "v")
    } else {
        numeral.to_string()
    };
    let mark = match quality {
        Q::Diminished | Q::DiminishedSeventh => "o",
        Q::HalfDiminishedSeventh => "%",
        Q::Augmented => "+",
        Q::MajorSeventh => "M",
        _ => "",
    };
    let figures: [&str; 4] = if quality.is_seventh() {
        ["7", "65", "43", "2"]
    } else {
        ["", "6", "64", ""]
    };
    format!("{numeral}{mark}{}", figures[usize::from(inversion.min(3))])
}

/// The Roman numeral of a chord, written as applied (`V7/V`, `viio7/ii`)
/// when a chromatic dominant or leading-tone chord resolves to the next one.
fn roman(
    (root, quality, inversion): (i32, HarmonyQuality, u8),
    (tonic, minor): (i32, bool),
    next: Option<(i32, HarmonyQuality)>,
) -> String {
    use HarmonyQuality as Q;
    let (numeral, _) = degree(root, tonic, minor);
    if let Some((target, target_quality)) = next {
        let dominant = matches!(quality, Q::Major | Q::DominantSeventh) && target == root - 1;
        let leading = matches!(
            quality,
            Q::Diminished | Q::DiminishedSeventh | Q::HalfDiminishedSeventh
        ) && target == root - 5;
        // Every note of a diatonic chord lies in the key's signature; the
        // harmonic minor's leading tone is not counted as chromatic.
        let low = tonic - if minor { 4 } else { 1 };
        let tones: &[i32] = match quality {
            Q::Major => &[0, 4, 1],
            Q::DominantSeventh => &[0, 4, 1, -2],
            Q::Diminished => &[0, -3, -6],
            Q::DiminishedSeventh => &[0, -3, -6, -9],
            Q::HalfDiminishedSeventh => &[0, -3, -6, -2],
            _ => &[0],
        };
        let chromatic = tones
            .iter()
            .any(|&t| !(low..low + 7).contains(&(root + t)) && !(minor && root + t == tonic + 5));
        if (dominant || leading) && chromatic && target != tonic {
            let applied_to = figure(&degree(target, tonic, minor).0, target_quality, 0);
            let applied_to = applied_to.trim_end_matches(|c: char| c.is_ascii_digit());
            let head = if dominant { "V" } else { "VII" };
            return format!("{}/{applied_to}", figure(head, quality, inversion));
        }
    }
    figure(&numeral, quality, inversion)
}

/// Read the chords, inversions, local keys and Roman numerals of a score.
///
/// Every sounding slice is read in its context, and consecutive slices with
/// the same chord, inversion and key form one [`HarmonySegment`]. Pitches are
/// concert pitch and repeats are not expanded. Unlike
/// [`crate::analyze_vertical_sonorities`], a chord does not need all of its
/// notes to sound at once, and notes outside the chord are passed over.
pub fn analyze_harmony(score: &Score) -> HarmonyAnalysis {
    let (slices, inputs) = harmony_inputs(score);
    let mut readings: Vec<Reading> = inputs
        .as_chunks::<INPUTS>()
        .0
        .iter()
        .map(|slice| read_slice(slice))
        .collect();
    if CONVENTIONS {
        apply_conventions(&slices, &mut readings);
    }
    let mut segments: Vec<HarmonySegment> = Vec::new();
    // (root tpc, quality, inversion, tonic tpc, minor) per segment.
    let mut spelled: Vec<(i32, HarmonyQuality, u8, i32, bool)> = Vec::new();
    if readings.is_empty() {
        return HarmonyAnalysis {
            model_id: MODEL_ID.to_string(),
            segments,
        };
    }
    let path = if READS_KEYS {
        key_path(&readings, &slices)
    } else {
        region_path(score, &slices)
    };
    let mut signature = 0;
    let mut last_measure = None;
    let mut start = 0;
    while start < readings.len() {
        let reading = &readings[start];
        let same = |i: usize| {
            readings[i].root == reading.root
                && readings[i].quality == reading.quality
                && readings[i].inversion == reading.inversion
                && path[i] == path[start]
        };
        let end = (start + 1..readings.len())
            .find(|&i| !same(i))
            .unwrap_or(readings.len());
        let first = &slices[start];
        if last_measure != Some(first.measure) {
            for measure in last_measure.map_or(0, |m| m + 1)..=first.measure {
                if let Some(key) = agreed_concert_key_at_measure(score, measure) {
                    signature = i32::from(key.fifths);
                }
            }
            last_measure = Some(first.measure);
        }
        let (tonic, minor) = key_of(path[start], signature);
        // The score's own spelling of the root, when the chord sounds it.
        let written = slices[start..end]
            .iter()
            .flat_map(|s| &s.pitches)
            .find(|p| usize::from(p.to_midi().rem_euclid(12) as u8) == reading.root)
            .map(|p| {
                const STEPS: [i32; 7] = [0, 2, 4, -1, 1, 3, 5];
                STEPS[crate::chord_identity::step_index(&p.step) as usize] + 7 * i32::from(p.alter)
            });
        let root = written.unwrap_or_else(|| spell(reading.root, tonic + 2));
        let quality = QUALITY_ORDER[reading.quality];
        let inversion = if quality.is_seventh() {
            reading.inversion as u8
        } else {
            (reading.inversion as u8).min(2)
        };
        let last = &slices[end - 1];
        let weight: f64 = slices[start..end].iter().map(|s| s.duration).sum();
        let probability = slices[start..end]
            .iter()
            .zip(&readings[start..end])
            .map(|(s, r)| s.duration * f64::from(r.probability))
            .sum::<f64>()
            / weight.max(f64::MIN_POSITIVE);
        segments.push(HarmonySegment {
            measure: first.measure,
            beat: first.beat,
            offset: first.offset,
            duration: last.offset + last.duration - first.offset,
            root: tpc_name(root),
            quality,
            inversion,
            key: KeySignature {
                fifths: (tonic - if minor { 3 } else { 0 }) as i8,
                mode: if minor { "minor" } else { "major" }.to_string(),
            },
            roman_numeral: String::new(),
            probability,
            evidence: first.sources.clone(),
        });
        spelled.push((root, quality, inversion, tonic, minor));
        start = end;
    }
    for (index, segment) in segments.iter_mut().enumerate() {
        let (root, quality, inversion, tonic, minor) = spelled[index];
        // The next different chord in the same key.
        let next = spelled[index + 1..]
            .iter()
            .find(|n| (n.0, n.1) != (root, quality))
            .filter(|n| (n.3, n.4) == (tonic, minor))
            .map(|n| (n.0, n.1));
        segment.roman_numeral = roman((root, quality, inversion), (tonic, minor), next);
    }
    HarmonyAnalysis {
        model_id: MODEL_ID.to_string(),
        segments,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{Duration, Note, Pitch, Step};

    fn chords(fifths: i8, bars: &[[(Step, i8, i8); 4]]) -> Score {
        let mut score = Score::new("harmony", 120, 4, 4, fifths, bars.len() as u32);
        for (measure, tones) in bars.iter().enumerate() {
            let mut pitches = tones.iter().cloned().map(|(step, alter, octave)| {
                let mut pitch = Pitch::new(step, octave);
                pitch.alter = alter;
                pitch
            });
            let mut note = Note::new(pitches.next().expect("a tone"), Duration::Whole);
            note.pitches.extend(pitches);
            score.parts[0].staves[0].measures[measure].voices[0] = vec![note];
        }
        score
    }

    #[test]
    fn a_cadence_is_read_with_key_and_numerals() {
        use Step::{A, B, C, D, E, F, G};
        let score = chords(
            0,
            &[
                [(C, 0, 3), (E, 0, 4), (G, 0, 4), (C, 0, 5)],
                [(F, 0, 3), (F, 0, 4), (A, 0, 4), (C, 0, 5)],
                [(G, 0, 2), (B, 0, 3), (D, 0, 4), (F, 0, 4)],
                [(C, 0, 3), (E, 0, 4), (G, 0, 4), (C, 0, 5)],
            ],
        );
        let analysis = analyze_harmony(&score);
        assert_eq!(analysis.model_id, MODEL_ID);
        let read: Vec<_> = analysis
            .segments
            .iter()
            .map(|s| (s.measure, s.root.as_str(), s.roman_numeral.as_str()))
            .collect();
        assert_eq!(
            read,
            [(0, "C", "I"), (1, "F", "IV"), (2, "G", "V7"), (3, "C", "I")]
        );
        assert!(analysis.segments.iter().all(|s| s.key.fifths == 0
            && s.key.mode == "major"
            && (0.0..=1.0).contains(&s.probability)));
    }

    #[test]
    fn numerals_follow_the_dcml_convention() {
        use HarmonyQuality as Q;
        // G-sharp diminished seventh in A minor (tpc A = 3, G# = 8).
        assert_eq!(
            roman((8, Q::DiminishedSeventh, 0), (3, true), None),
            "#viio7"
        );
        // D7 resolving to G in C major, and F-sharp leading to G.
        let to_g = Some((1, Q::Major));
        assert_eq!(roman((2, Q::DominantSeventh, 1), (0, false), to_g), "V65/V");
        assert_eq!(roman((6, Q::Diminished, 0), (0, false), to_g), "viio/V");
        // Diatonic resolutions keep their own degree.
        assert_eq!(
            roman((1, Q::DominantSeventh, 0), (0, false), Some((0, Q::Major))),
            "V7"
        );
        assert_eq!(roman((2, Q::GermanSixth, 1), (0, true), None), "Ger65");
        assert_eq!(tpc_name(-2), "Bb");
        assert_eq!(tpc_name(6), "F#");
    }

    /// A reading that prefers `root` and `quality` over everything else.
    fn reading(root: usize, quality: HarmonyQuality) -> Reading {
        let mut chords = [-20.0_f32; 12 * QUALITIES];
        chords[root * QUALITIES + class_of(quality)] = -0.1;
        Reading {
            root,
            quality: class_of(quality),
            inversion: 0,
            probability: 0.9,
            keys: [0.0; 24],
            chords,
            inversions: [0; 12],
        }
    }

    fn read_as(readings: &[Reading]) -> Vec<(usize, HarmonyQuality, usize)> {
        readings
            .iter()
            .map(|r| (r.root, QUALITY_ORDER[r.quality], r.inversion))
            .collect()
    }

    #[test]
    fn conventions_rename_six_fours_bare_sevenths_and_rootless_dominants() {
        use HarmonyQuality as Q;
        use Step::{B, C, D, E, F, G};
        let score = chords(
            0,
            &[
                // C over G, then the dominant on G without its seventh.
                [(G, 0, 2), (C, 0, 4), (E, 0, 4), (G, 0, 4)],
                [(G, 0, 2), (B, 0, 3), (D, 0, 4), (G, 0, 4)],
                [(C, 0, 3), (E, 0, 4), (G, 0, 4), (C, 0, 5)],
            ],
        );
        let slices = crate::chordify::chordify(&score);
        let mut readings = vec![
            reading(0, Q::Major),
            reading(7, Q::DominantSeventh),
            reading(0, Q::Major),
        ];
        apply_conventions(&slices, &mut readings);
        assert_eq!(
            read_as(&readings),
            [(7, Q::Major, 0), (7, Q::Major, 0), (0, Q::Major, 0)]
        );

        // B-D-F with no G near it is not G7 but the diminished chord on B.
        let score = chords(0, &[[(D, 0, 3), (F, 0, 3), (B, 0, 3), (D, 0, 4)]]);
        let slices = crate::chordify::chordify(&score);
        let mut readings = vec![reading(7, Q::DominantSeventh)];
        apply_conventions(&slices, &mut readings);
        assert_eq!(read_as(&readings), [(11, Q::Diminished, 1)]);
    }

    #[test]
    fn an_empty_score_has_no_segments() {
        let score = Score::new("empty", 120, 4, 4, 0, 2);
        assert!(analyze_harmony(&score).segments.is_empty());
    }
}

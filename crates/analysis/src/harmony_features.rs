//! Input features of the learned harmony model ([`crate::analyze_harmony`]).
//!
//! Each sounding slice of [`chordify`] is described by rows of twelve pitch
//! classes (what sounds now, what enters, and duration-weighted profiles of
//! windows around the slice, with their basses) plus a few scalars about its
//! place in the bar and the piece. Rotating the twelve-class rows by a
//! candidate root gives the same input for every transposition, so one set of
//! weights reads all keys. The layout is part of the trained model.

use crate::chordify::{SoundingSlice, chordify};
use crate::{agreed_concert_key_at_measure, vertical_measure_starts};
use acorde_core::Score;

const EPSILON: f64 = 1e-7;
/// Windows in quarter notes around the slice start.
const WINDOWS: [(f64, f64); 13] = [
    (0.0, 0.5),
    (0.0, 1.0),
    (0.0, 2.0),
    (0.0, 4.0),
    (-0.5, 0.0),
    (-1.0, 0.0),
    (-2.0, 0.0),
    (-4.0, 0.0),
    (1.0, 2.0),
    (2.0, 4.0),
    (4.0, 8.0),
    (-16.0, 16.0),
    (-64.0, 64.0),
];
/// Twelve-class rows: now, now's bass, now's top, entering notes, the
/// neighbouring slices and their basses, the windows' profiles and basses, the bar's profile and bass, the whole
/// piece, and the key signature.
/// Slices before and after whose sounding notes and bass are given.
const NEIGHBOURS: [isize; 4] = [-2, -1, 1, 2];
pub(crate) const ROWS: usize = 4 + NEIGHBOURS.len() * 2 + WINDOWS.len() * 2 + 4;
pub(crate) const SCALARS: usize = 8;
pub(crate) const INPUTS: usize = ROWS * 12 + SCALARS;

/// The slices of a score and `INPUTS` features for each, in one flat vector.
pub(crate) fn harmony_inputs(score: &Score) -> (Vec<SoundingSlice>, Vec<f32>) {
    let slices = chordify(score);
    if slices.is_empty() {
        return (slices, Vec::new());
    }
    let timeline = Timeline::new(&slices);
    let measure_starts = vertical_measure_starts(score);
    let starts: &[f64] = measure_starts
        .first()
        .and_then(|part| part.first())
        .map_or(&[], Vec::as_slice);
    let end = slices.last().map_or(0.0, |s| s.offset + s.duration);
    let whole = timeline.window(0.0, end);
    let mut signatures: Vec<Option<usize>> = Vec::new();
    let measures = slices.last().map_or(0, |s| s.measure + 1);
    let mut current = None;
    for measure in 0..measures {
        if let Some(key) = agreed_concert_key_at_measure(score, measure) {
            current = Some((i32::from(key.fifths) * 7).rem_euclid(12) as usize);
        }
        signatures.push(current);
    }
    let mut inputs = vec![0.0_f32; slices.len() * INPUTS];
    for (index, (slice, out)) in slices
        .iter()
        .zip(inputs.as_chunks_mut::<INPUTS>().0)
        .enumerate()
    {
        let mut rows = out[..ROWS * 12].as_chunks_mut::<12>().0.iter_mut();
        let mut next = || rows.next().expect("row count");
        let now = next();
        for &midi in &slice.midi {
            now[class(midi)] = 1.0;
        }
        if let Some(&low) = slice.midi.first() {
            next()[class(low)] = 1.0;
        }
        if let Some(&high) = slice.midi.last() {
            next()[class(high)] = 1.0;
        }
        let entering = next();
        let previous = index.checked_sub(1).map(|i| &slices[i]);
        for &midi in &slice.midi {
            let held = previous.is_some_and(|p| {
                (p.offset + p.duration - slice.offset).abs() < EPSILON && p.midi.contains(&midi)
            });
            if !held {
                entering[class(midi)] = 1.0;
            }
        }
        for step in NEIGHBOURS {
            let other = index.checked_add_signed(step).and_then(|i| slices.get(i));
            let notes = next();
            for &midi in other.map_or(&[][..], |o| &o.midi) {
                notes[class(midi)] = 1.0;
            }
            let bass = next();
            if let Some(&low) = other.and_then(|o| o.midi.first()) {
                bass[class(low)] = 1.0;
            }
        }
        let t = slice.offset;
        for (a, b) in WINDOWS {
            let (profile, bass) = timeline.window(t + a, t + b);
            normalize(next(), &profile);
            normalize(next(), &bass);
        }
        let bar_start = starts.get(slice.measure).copied().unwrap_or(0.0);
        let bar_end = starts
            .get(slice.measure + 1)
            .copied()
            .unwrap_or(end)
            .max(bar_start + slice.beat + slice.duration);
        let (profile, bass) = timeline.window(bar_start, bar_end);
        normalize(next(), &profile);
        normalize(next(), &bass);
        normalize(next(), &whole.0);
        let signature = next();
        if let Some(Some(pc)) = signatures.get(slice.measure) {
            signature[*pc] = 1.0;
        }
        let on = |value: bool| if value { 1.0 } else { 0.0 };
        let beat = slice.beat;
        out[ROWS * 12..].copy_from_slice(&[
            on(beat.abs() < 1e-4),
            on((beat - beat.round()).abs() < 1e-4),
            on((beat * 0.5 - (beat * 0.5).round()).abs() < 1e-4),
            (beat / 8.0).min(1.0) as f32,
            (slice.duration / 4.0).min(1.0) as f32,
            (slice.offset / 16.0).min(1.0) as f32,
            ((end - slice.offset) / 16.0).min(1.0) as f32,
            (slice.midi.len() as f32 / 6.0).min(1.0),
        ]);
    }
    (slices, inputs)
}

fn class(midi: i16) -> usize {
    midi.rem_euclid(12) as usize
}

fn normalize(out: &mut [f32], weights: &[f64; 12]) {
    let total: f64 = weights.iter().sum();
    if total > EPSILON {
        for (o, w) in out.iter_mut().zip(weights) {
            *o = (w / total) as f32;
        }
    }
}

/// Running pitch-class and bass durations, for constant-time windows.
struct Timeline<'a> {
    slices: &'a [SoundingSlice],
    before: Vec<([f64; 12], [f64; 12])>,
}

impl<'a> Timeline<'a> {
    fn new(slices: &'a [SoundingSlice]) -> Self {
        let mut before = Vec::with_capacity(slices.len() + 1);
        let mut total = ([0.0; 12], [0.0; 12]);
        before.push(total);
        for slice in slices {
            add(&mut total, slice, slice.duration);
            before.push(total);
        }
        Self { slices, before }
    }

    /// Cumulative durations up to time `t`.
    fn at(&self, t: f64) -> ([f64; 12], [f64; 12]) {
        let index = self.slices.partition_point(|s| s.offset <= t);
        let Some(last) = index.checked_sub(1) else {
            return ([0.0; 12], [0.0; 12]);
        };
        let slice = &self.slices[last];
        let mut total = self.before[last];
        add(
            &mut total,
            slice,
            (t - slice.offset).clamp(0.0, slice.duration),
        );
        total
    }

    fn window(&self, from: f64, to: f64) -> ([f64; 12], [f64; 12]) {
        let (a, b) = (self.at(from), self.at(to));
        (
            std::array::from_fn(|i| (b.0[i] - a.0[i]).max(0.0)),
            std::array::from_fn(|i| (b.1[i] - a.1[i]).max(0.0)),
        )
    }
}

fn add(total: &mut ([f64; 12], [f64; 12]), slice: &SoundingSlice, duration: f64) {
    let mut seen = 0_u16;
    for &midi in &slice.midi {
        let pc = class(midi);
        if seen & (1 << pc) == 0 {
            seen |= 1 << pc;
            total.0[pc] += duration;
        }
    }
    if let Some(&low) = slice.midi.first() {
        total.1[class(low)] += duration;
    }
}

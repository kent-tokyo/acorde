//! Bars whose length differs from the meter (pickups, split and overlong bars).
//!
//! MEI has no attribute for a bar's length. `@metcon="false"` says that a bar does not follow the
//! meter, and its content then gives the length, so export makes the content say it.

use super::*;
use acorde_core::MeasureLength;
use std::collections::BTreeMap;

const EPSILON: f64 = 1e-6;

fn is_bar_rest(voice: &[Note]) -> bool {
    matches!(voice, [only] if only.is_plain_whole_rest())
}

/// Length of the longest voice at `measure_index`. A lone whole rest stands for the whole bar,
/// whatever its length, so it says nothing.
fn content_beats<'a>(staves: impl Iterator<Item = &'a Staff>, measure_index: usize) -> f64 {
    staves
        .filter_map(|staff| staff.measures.get(measure_index))
        .flat_map(|measure| &measure.voices)
        .filter(|voice| !is_bar_rest(voice))
        .map(|voice| voice.iter().map(Note::beats).sum())
        .fold(0.0, f64::max)
}

/// Give each bar read with `@metcon="false"` the length of its content, on every staff.
pub(super) fn set_mei_irregular_lengths(staves: &mut [Staff], measures: &[usize]) {
    for &index in measures {
        let length = MeasureLength::from_beats(content_beats(staves.iter(), index));
        for staff in staves.iter_mut() {
            if let Some(measure) = staff.measures.get_mut(index) {
                measure.actual_length = length;
            }
        }
    }
}

/// Drop the lengths that equal the staff's own meter: those bars are regular.
pub(super) fn clear_mei_regular_lengths(staff: &mut Staff, default: &TimeSignature) {
    let mut meter_beats = default.total_beats();
    for measure in &mut staff.measures {
        if let Some(time) = &measure.time_sig {
            meter_beats = time.total_beats();
        }
        if measure
            .actual_length
            .and_then(|length| length.beats())
            .is_some_and(|beats| (beats - meter_beats).abs() < EPSILON)
        {
            measure.actual_length = None;
        }
    }
}

/// Authored bar lengths, in quarter-note beats, that differ from the meter.
pub(super) fn mei_irregular_lengths(score: &Score) -> BTreeMap<usize, f64> {
    let mut lengths = BTreeMap::new();
    for staff in score.parts.iter().flat_map(|part| &part.staves) {
        let mut meter = &score.settings.time_signature;
        for (index, measure) in staff.measures.iter().enumerate() {
            meter = measure.time_sig.as_ref().unwrap_or(meter);
            if let Some(beats) = measure.actual_length.and_then(|length| length.beats())
                && (beats - meter.total_beats()).abs() > EPSILON
            {
                lengths.entry(index).or_insert(beats);
            }
        }
    }
    lengths
}

/// Rests lasting `beats`, as far as plain note values reach.
fn rests(beats: f64, hidden: bool) -> Vec<Note> {
    let mut rests = Vec::new();
    let mut left = beats;
    while left >= Duration::HundredTwentyEighth.beats(0) - 1e-9 {
        let mut rest = Note::rest(Duration::whole_filling_beats(left));
        rest.hidden = hidden;
        left -= rest.beats();
        rests.push(rest);
    }
    rests
}

/// Make the content of every irregular bar last as long as the bar: a bar shorter in notes gets
/// trailing `<space>`, and a bar of rest gets written rests instead of `<mRest>`, which has no
/// length of its own.
pub(super) fn mei_fill_irregular_measures(score: &mut Score, lengths: &BTreeMap<usize, f64>) {
    for (&index, &length) in lengths {
        let content = content_beats(score.parts.iter().flat_map(|part| &part.staves), index);
        if content > length - EPSILON {
            continue;
        }
        let mut bars: Vec<&mut Measure> = score
            .parts
            .iter_mut()
            .flat_map(|part| &mut part.staves)
            .filter_map(|staff| staff.measures.get_mut(index))
            .collect();
        if content > 0.0 {
            if let Some(voice) = bars
                .iter_mut()
                .flat_map(|bar| &mut bar.voices)
                .find(|voice| {
                    !is_bar_rest(voice)
                        && (voice.iter().map(Note::beats).sum::<f64>() - content).abs() < EPSILON
                })
            {
                voice.extend(rests(length - content, true));
            }
            continue;
        }
        let mut filled = false;
        for voice in bars.iter_mut().flat_map(|bar| &mut bar.voices) {
            if !is_bar_rest(voice) {
                continue;
            }
            let mut fill = rests(length, voice[0].hidden);
            if is_bar_rest(&fill) {
                // One whole rest would read as a bar rest again.
                let mut half = fill.remove(0);
                half.duration = Duration::Half;
                fill = vec![half.clone(), half];
            }
            if let Some(first) = fill.first_mut() {
                // The bar rest keeps its marks (a fermata) on the first written rest.
                let duration = first.duration.clone();
                *first = voice[0].clone();
                first.duration = duration;
                *voice = fill;
                filled = true;
            }
        }
        if !filled
            && bars.iter().all(|bar| bar.multi_rest_count.is_none())
            && let Some(bar) = bars.first_mut()
        {
            bar.voices[0].extend(rests(length, true));
        }
    }
}

/// Irregular bars whose length the exported content cannot state: notes running past the bar's
/// end, or a remainder no plain rest fills.
pub(super) fn mei_lost_measure_lengths(score: &Score) -> Vec<(usize, f64)> {
    let lengths = mei_irregular_lengths(score);
    if lengths.is_empty() {
        return Vec::new();
    }
    let mut filled = score.clone();
    mei_fill_irregular_measures(&mut filled, &lengths);
    lengths
        .into_iter()
        .filter(|&(index, length)| {
            let staves = filled.parts.iter().flat_map(|part| &part.staves);
            (content_beats(staves, index) - length).abs() > EPSILON
        })
        .collect()
}

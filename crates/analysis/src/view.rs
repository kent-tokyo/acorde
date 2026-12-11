//! Selecting part of a score and turning a chordified score back into a
//! score, so that analyses can be combined the way music21 combines them on
//! a `Stream`: select parts, staves, voices or bars, chordify, then run any
//! analysis on the result, or render and export it.
//!
//! [`select_score`] keeps the score's shape (parts, staves, bars and voice
//! slots) and empties what is not selected, so every [`NoteAddr`] an
//! analysis reports on the selection still names the same note in the
//! original score. [`chordify_score`] writes the sounding slices of
//! [`chordify`] as chords on a grand staff, like music21's
//! `Score.chordify()`.

use crate::chordify::chordify;
use acorde_core::{Clef, Duration, Measure, Note, NoteAddr, Part, Pitch, Score, Staff, TupletInfo};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Which parts, staves, voices and bars of a score to keep. `None` keeps
/// everything of that kind. Bar indices are physical and inclusive.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ScoreSelection {
    /// Zero-based part indices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<usize>>,
    /// `(part, staff)` pairs, zero-based.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staves: Option<Vec<(usize, usize)>>,
    /// Zero-based voice slots (0–3) kept on every selected staff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voices: Option<Vec<usize>>,
    /// First and last physical bar, zero-based and inclusive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measures: Option<(usize, usize)>,
}

impl ScoreSelection {
    /// Keep everything.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_parts(mut self, parts: impl IntoIterator<Item = usize>) -> Self {
        self.parts = Some(parts.into_iter().collect());
        self
    }

    pub fn with_staves(mut self, staves: impl IntoIterator<Item = (usize, usize)>) -> Self {
        self.staves = Some(staves.into_iter().collect());
        self
    }

    pub fn with_voices(mut self, voices: impl IntoIterator<Item = usize>) -> Self {
        self.voices = Some(voices.into_iter().collect());
        self
    }

    /// Bars `first..=last` (physical, zero-based).
    pub fn with_measures(mut self, first: usize, last: usize) -> Self {
        self.measures = Some((first, last));
        self
    }

    fn keeps(&self, part: usize, staff: usize, measure: usize, voice: usize) -> bool {
        self.parts
            .as_ref()
            .is_none_or(|parts| parts.contains(&part))
            && self
                .staves
                .as_ref()
                .is_none_or(|staves| staves.contains(&(part, staff)))
            && self
                .voices
                .as_ref()
                .is_none_or(|voices| voices.contains(&voice))
            && self
                .measures
                .is_none_or(|(first, last)| (first..=last).contains(&measure))
    }
}

/// A selection that names something the score does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SelectionError {
    Part(usize),
    Staff(usize, usize),
    Voice(usize),
    Measures(usize, usize),
}

impl fmt::Display for SelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Part(part) => write!(f, "the score has no part {part}"),
            Self::Staff(part, staff) => write!(f, "part {part} has no staff {staff}"),
            Self::Voice(voice) => write!(f, "voice {voice} is not one of the slots 0-3"),
            Self::Measures(first, last) => {
                write!(f, "bars {first}-{last} are not a range of the score's bars")
            }
        }
    }
}

impl std::error::Error for SelectionError {}

/// A copy of `score` in which only the selected notes remain.
///
/// Unselected voices are emptied; parts, staves, bars, signatures and voice
/// slots stay where they are, so note addresses in any analysis of the
/// result are addresses in `score`. Typed spanners that touch an emptied
/// note are dropped.
pub fn select_score(score: &Score, selection: &ScoreSelection) -> Result<Score, SelectionError> {
    for &part in selection.parts.iter().flatten() {
        if part >= score.parts.len() {
            return Err(SelectionError::Part(part));
        }
    }
    for &(part, staff) in selection.staves.iter().flatten() {
        if score
            .parts
            .get(part)
            .is_none_or(|p| staff >= p.staves.len())
        {
            return Err(SelectionError::Staff(part, staff));
        }
    }
    for &voice in selection.voices.iter().flatten() {
        if voice > 3 {
            return Err(SelectionError::Voice(voice));
        }
    }
    let measure_count = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .map(|staff| staff.measures.len())
        .max()
        .unwrap_or(0);
    if let Some((first, last)) = selection.measures
        && (first > last || last >= measure_count)
    {
        return Err(SelectionError::Measures(first, last));
    }
    let mut selected = score.clone();
    for (p, part) in selected.parts.iter_mut().enumerate() {
        for (s, staff) in part.staves.iter_mut().enumerate() {
            for (m, measure) in staff.measures.iter_mut().enumerate() {
                for (v, voice) in measure.voices.iter_mut().enumerate() {
                    if !selection.keeps(p, s, m, v) {
                        voice.clear();
                    }
                }
            }
        }
    }
    let keeps = |addr: &NoteAddr| selection.keeps(addr.part, addr.staff, addr.measure, addr.voice);
    selected
        .spanners
        .retain(|spanner| keeps(&spanner.start) && keeps(&spanner.end));
    Ok(selected)
}

/// Ticks per quarter note when writing slice lengths as note values: exact
/// for binary, triplet, quintuplet and septuplet subdivisions.
const TICKS: i64 = 3 * 5 * 7 * 64;

/// Note values (with dots and tuplet) that add up to `ticks`, longest first.
/// What no value can express (below a 128th-note septuplet) is dropped.
fn note_values(mut ticks: i64) -> Vec<(Duration, u8, Option<TupletInfo>)> {
    let bases = [
        (Duration::Breve, TICKS * 8),
        (Duration::Whole, TICKS * 4),
        (Duration::Half, TICKS * 2),
        (Duration::Quarter, TICKS),
        (Duration::Eighth, TICKS / 2),
        (Duration::Sixteenth, TICKS / 4),
        (Duration::ThirtySecond, TICKS / 8),
        (Duration::SixtyFourth, TICKS / 16),
        (Duration::HundredTwentyEighth, TICKS / 32),
    ];
    let mut candidates: Vec<(i64, Duration, u8, Option<TupletInfo>)> = Vec::new();
    for (duration, base) in bases {
        candidates.push((base, duration.clone(), 0, None));
        if base % 2 == 0 {
            candidates.push((base * 3 / 2, duration.clone(), 1, None));
        }
        if base % 4 == 0 {
            candidates.push((base * 7 / 4, duration.clone(), 2, None));
        }
        for (actual, normal) in [(3u8, 2u8), (5, 4), (7, 4)] {
            let length = base * i64::from(normal);
            if length % i64::from(actual) == 0 {
                candidates.push((
                    length / i64::from(actual),
                    duration.clone(),
                    0,
                    Some(TupletInfo {
                        actual_notes: actual,
                        normal_notes: normal,
                    }),
                ));
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then(a.3.is_some().cmp(&b.3.is_some())));
    let plain_unit = TICKS / 32;
    let mut out = Vec::new();
    while ticks > 0 {
        // Prefer a plain value whose remainder plain values can finish.
        let Some((length, duration, dots, tuplet)) = candidates
            .iter()
            .find(|c| c.0 <= ticks && c.3.is_none() && (ticks - c.0) % plain_unit == 0)
            .or_else(|| candidates.iter().find(|c| c.0 <= ticks))
            .cloned()
        else {
            break;
        };
        out.push((duration, dots, tuplet));
        ticks -= length;
    }
    out
}

fn push_event(voice: &mut Vec<Note>, pitches: &[Pitch], ticks: i64, tie_in: bool, tie_out: bool) {
    let values = note_values(ticks);
    let count = values.len();
    for (index, (duration, dots, tuplet)) in values.into_iter().enumerate() {
        let mut note = match pitches.first() {
            Some(first) => {
                let mut note = Note::new(first.clone(), duration);
                note.pitches = pitches.to_vec();
                let starts = vec![index + 1 < count || tie_out; pitches.len()];
                let ends = vec![index > 0 || tie_in; pitches.len()];
                note.set_pitch_ties(&starts, &ends);
                note
            }
            None => Note::rest(duration),
        };
        note.dot_count = dots;
        note.tuplet = tuplet;
        voice.push(note);
    }
}

/// The sounding slices of `score` written as chords, like music21's
/// `Score.chordify()`.
///
/// The result has one part on a grand staff with the bars, time and key
/// signatures of the first staff of `score`. Each slice becomes a chord,
/// split at bar lines and tied across them; pitches below middle C go to the
/// lower staff. Silences become rests, and beams follow the metre
/// ([`Score::apply_auto_beams`]). Durations are exact for binary,
/// triplet, quintuplet and septuplet subdivisions.
pub fn chordify_score(score: &Score) -> Score {
    let Some(template) = score.parts.first().and_then(|part| part.staves.first()) else {
        return Score::default();
    };
    let lengths: Vec<i64> = (0..template.measures.len())
        .map(|index| {
            (template.measure_beats(index, &score.settings.time_signature) * TICKS as f64).round()
                as i64
        })
        .collect();
    let mut starts = Vec::with_capacity(lengths.len() + 1);
    let mut total = 0i64;
    for length in &lengths {
        starts.push(total);
        total += length;
    }
    starts.push(total);
    // (start, end, pitches) of every slice, in ticks, split at bar lines.
    let mut events: Vec<(i64, i64, Vec<Pitch>)> = Vec::new();
    for slice in chordify(score) {
        let start = (slice.offset * TICKS as f64).round() as i64;
        let end = ((slice.offset + slice.duration) * TICKS as f64).round() as i64;
        if end <= start || start >= total {
            continue;
        }
        events.push((start, end.min(total), slice.pitches));
    }
    let blank = |measure: &Measure| {
        let mut out = Measure::default();
        out.number = measure.number;
        out.time_sig = measure.time_sig.clone();
        out.time_sig_hidden = measure.time_sig_hidden;
        out.time_symbol = measure.time_symbol;
        out.key_sig = measure.key_sig.clone();
        out.barline_left = measure.barline_left.clone();
        out.barline_right = measure.barline_right.clone();
        out.volta = measure.volta.clone();
        out.actual_length = measure.actual_length;
        out
    };
    let mut upper = Staff::new(Clef::Treble);
    let mut lower = Staff::new(Clef::Bass);
    let middle_c = Pitch::new(acorde_core::Step::C, 4).to_midi_cents();
    for (index, measure) in template.measures.iter().enumerate() {
        let (bar_start, bar_end) = (starts[index], starts[index + 1]);
        let mut staves = [blank(measure), blank(measure)];
        for (staff_index, staff) in staves.iter_mut().enumerate() {
            let voice = &mut staff.voices[0];
            let mut cursor = bar_start;
            for (event_start, event_end, pitches) in &events {
                let (start, end) = ((*event_start).max(bar_start), (*event_end).min(bar_end));
                if end <= start {
                    continue;
                }
                let own: Vec<Pitch> = pitches
                    .iter()
                    .filter(|pitch| (pitch.to_midi_cents() < middle_c) == (staff_index == 1))
                    .cloned()
                    .collect();
                if own.is_empty() {
                    // Silence on this staff joins the rest before the next chord.
                    continue;
                }
                if start > cursor {
                    push_event(voice, &[], start - cursor, false, false);
                }
                // A slice that crosses a bar line is tied over it.
                push_event(
                    voice,
                    &own,
                    end - start,
                    *event_start < bar_start,
                    *event_end > bar_end,
                );
                cursor = end;
            }
            if cursor < bar_end {
                push_event(voice, &[], bar_end - cursor, false, false);
            }
        }
        let [top, bottom] = staves;
        upper.measures.push(top);
        lower.measures.push(bottom);
    }
    let mut part = Part::new("Chordify", "Ch.");
    part.staves = vec![upper, lower];
    let mut result = Score::default();
    result.metadata = score.metadata.clone();
    result.settings = score.settings.clone();
    result.parts = vec![part];
    result.apply_auto_beams();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::Step;

    fn n(step: Step, octave: i8, duration: Duration) -> Note {
        Note::new(Pitch::new(step, octave), duration)
    }

    /// Two parts: C major chord tones in part 0 (two voices), a bass in part 1.
    fn two_parts() -> Score {
        use Duration::{Half, Quarter, Whole};
        let mut score = Score::new("view", 120, 4, 4, 0, 2);
        let mut bass = Part::new("Bass", "B.");
        bass.staves.push(Staff::new(Clef::Bass));
        for _ in 0..2 {
            bass.staves[0].measures.push(Measure::empty(4, 4));
        }
        score.parts.push(bass);
        let top = &mut score.parts[0].staves[0].measures;
        top[0].voices[0] = vec![n(Step::E, 5, Half), n(Step::D, 5, Half)];
        top[0].voices[1] = vec![n(Step::G, 4, Whole)];
        top[1].voices[0] = vec![n(Step::C, 5, Whole)];
        top[1].voices[1] = vec![
            n(Step::E, 4, Quarter),
            n(Step::G, 4, Quarter),
            Note::rest(Half),
        ];
        let low = &mut score.parts[1].staves[0].measures;
        low[0].voices[0] = vec![n(Step::C, 3, Half), n(Step::G, 2, Half)];
        low[1].voices[0] = vec![n(Step::C, 3, Whole)];
        score
    }

    #[test]
    fn selection_keeps_addresses_and_empties_the_rest() {
        let score = two_parts();
        let bass_only = select_score(&score, &ScoreSelection::new().with_parts([1])).unwrap();
        let slices = chordify(&bass_only);
        assert_eq!(slices.len(), 3);
        assert!(
            slices
                .iter()
                .all(|slice| slice.sources.iter().all(|a| a.part == 1))
        );
        assert_eq!(bass_only.parts.len(), 2, "shape is kept");

        let upper_voice = select_score(
            &score,
            &ScoreSelection::new().with_parts([0]).with_voices([0]),
        )
        .unwrap();
        let pitches: Vec<i16> = chordify(&upper_voice)
            .iter()
            .flat_map(|s| s.midi.clone())
            .collect();
        assert_eq!(pitches, vec![76, 74, 72]);

        let second_bar = select_score(&score, &ScoreSelection::new().with_measures(1, 1)).unwrap();
        let slices = chordify(&second_bar);
        assert!(slices.iter().all(|slice| slice.measure == 1));
        assert_eq!(slices[0].midi, vec![48, 64, 72]);

        assert_eq!(
            select_score(&score, &ScoreSelection::new().with_parts([2])).err(),
            Some(SelectionError::Part(2))
        );
        assert_eq!(
            select_score(&score, &ScoreSelection::new().with_staves([(0, 1)])).err(),
            Some(SelectionError::Staff(0, 1))
        );
        assert_eq!(
            select_score(&score, &ScoreSelection::new().with_voices([4])).err(),
            Some(SelectionError::Voice(4))
        );
        assert_eq!(
            select_score(&score, &ScoreSelection::new().with_measures(1, 2)).err(),
            Some(SelectionError::Measures(1, 2))
        );
        assert!(SelectionError::Measures(1, 2).to_string().contains("1-2"));
    }

    #[test]
    fn chordify_score_writes_slices_as_valid_tied_chords() {
        let chords = chordify_score(&two_parts());
        assert!(acorde_core::validate(&chords).is_valid());
        assert_eq!(chords.parts.len(), 1);
        assert_eq!(chords.parts[0].staves.len(), 2);
        let upper = &chords.parts[0].staves[0].measures;
        let lower = &chords.parts[0].staves[1].measures;
        for measure in upper.iter().chain(lower) {
            assert_eq!(measure.voices[0].iter().map(Note::beats).sum::<f64>(), 4.0);
        }
        // Bar 2: E4 C5 / C3 for a quarter, then G4 C5 / C3, then C5 / C3 for a half.
        let treble: Vec<Vec<i16>> = upper[1].voices[0]
            .iter()
            .map(|note| {
                note.pitches
                    .iter()
                    .map(|p| (p.to_midi_cents() / 100) as i16)
                    .collect()
            })
            .collect();
        assert_eq!(treble, vec![vec![64, 72], vec![67, 72], vec![72]]);
        assert_eq!(lower[1].voices[0].len(), 3);
        // The same slices again from the chordified score.
        let again = chordify(&chords);
        let original = chordify(&two_parts());
        assert_eq!(
            again
                .iter()
                .map(|s| (s.offset, s.midi.clone()))
                .collect::<Vec<_>>(),
            original
                .iter()
                .map(|s| (s.offset, s.midi.clone()))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn odd_slice_lengths_use_tuplets_and_ties() {
        use Duration::{Half, Quarter};
        let mut score = Score::new("tie", 120, 3, 4, 0, 2);
        let voice = &mut score.parts[0].staves[0].measures;
        let held = n(Step::C, 5, Half);
        let mut triplet = n(Step::D, 5, Quarter);
        triplet.tuplet = Some(TupletInfo {
            actual_notes: 3,
            normal_notes: 2,
        });
        voice[0].voices[0] = vec![
            n(Step::B, 4, Half),
            triplet.clone(),
            triplet.clone(),
            triplet,
        ];
        voice[1].voices[0] = vec![held, n(Step::E, 5, Quarter)];
        let chords = chordify_score(&score);
        assert!(acorde_core::validate(&chords).is_valid());
        let bar = &chords.parts[0].staves[0].measures[0].voices[0];
        assert!(bar.iter().any(|note| note.tuplet.is_some()));
        assert!((bar.iter().map(Note::beats).sum::<f64>() - 3.0).abs() < 1e-9);
        assert_eq!(
            note_values(TICKS * 3 / 2).len(),
            1,
            "a dotted quarter is one value"
        );
        assert_eq!(
            note_values(TICKS * 5 / 4).len(),
            2,
            "a quarter tied to a sixteenth"
        );
        assert!(note_values(0).is_empty());
    }
}

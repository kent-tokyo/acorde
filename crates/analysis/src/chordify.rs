//! Score reduction to sounding slices (music21 `chordify` equivalent) and
//! set-class labels for each slice.

use super::{SetClass, sounding_transpose, vertical_measure_starts, written_staff_measure_events};
use crate::set_theory::PitchClassSet;
use acorde_core::{NoteAddr, Pitch, Score};
use serde::{Deserialize, Serialize};

const EPSILON: f64 = 1e-7;

/// A time span in which one unchanging group of notes sounds, across all
/// parts, staves and voices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SoundingSlice {
    /// Physical measure of the first staff containing the slice start.
    pub measure: usize,
    /// Quarter-note beat from the start of that measure.
    pub beat: f64,
    /// Quarter-note offset from the start of the score.
    pub offset: f64,
    /// Length in quarter notes.
    pub duration: f64,
    /// Concert-pitch MIDI numbers, ascending, duplicates kept once.
    pub midi: Vec<i16>,
    /// Notes sounding in the slice, including tied continuations.
    pub sources: Vec<NoteAddr>,
    /// Spelled concert pitches, low to high, each spelling once. A
    /// transposing staff is spelled by the usual interval for its semitone
    /// shift (for example a major second down for −2).
    #[serde(default)]
    pub pitches: Vec<Pitch>,
}

impl SoundingSlice {
    pub fn pitch_class_set(&self) -> PitchClassSet {
        PitchClassSet::from_pitch_classes(self.midi.iter().map(|&m| i32::from(m)))
    }
}

/// The Forte set class of one sounding slice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetClassObservation {
    pub slice: SoundingSlice,
    /// music21-style name such as `3-11B`.
    pub forte_class: String,
    pub normal_order: Vec<u8>,
    pub set_class: SetClass,
}

/// One sounding pitch of one written note, on the absolute quarter-note timeline.
pub(crate) struct SoundingEvent {
    pub start: f64,
    pub end: f64,
    pub midi: i16,
    pub pitch: Pitch,
    pub address: NoteAddr,
}

/// Concert spelling of a written pitch on a staff that sounds `semitones`
/// away, using the usual diatonic interval for that shift.
pub(crate) fn concert_pitch(written: &Pitch, semitones: i8) -> Pitch {
    if semitones == 0 {
        return written.clone();
    }
    const STEPS_FOR: [i32; 12] = [0, 1, 1, 2, 2, 3, 3, 4, 5, 5, 6, 6];
    let shift = i32::from(semitones);
    let steps = shift.div_euclid(12) * 7 + STEPS_FOR[shift.rem_euclid(12) as usize];
    let number =
        i32::from(written.octave) * 7 + crate::chord_identity::step_index(&written.step) + steps;
    let step = crate::chord_identity::STEPS[number.rem_euclid(7) as usize].clone();
    let mut pitch = Pitch::new(step, number.div_euclid(7) as i8);
    let target = written.to_midi() + i16::from(semitones);
    pitch.alter = (target - pitch.to_midi()) as i8;
    pitch.microtone_cents = written.microtone_cents;
    pitch
}

/// Every pitched, sounding note pitch in concert pitch. Microtones are rounded.
pub(crate) fn sounding_events(score: &Score) -> Vec<SoundingEvent> {
    let starts = vertical_measure_starts(score);
    let mut events = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let staff_starts = &starts[part_index][staff_index];
            for (measure_index, &offset) in
                staff_starts.iter().enumerate().take(staff.measures.len())
            {
                for written in
                    written_staff_measure_events(score, part_index, staff_index, measure_index)
                {
                    let note = written.note;
                    if note.is_rest || note.is_unpitched || written.end - written.start <= EPSILON {
                        continue;
                    }
                    let Some(transpose) = sounding_transpose(score, &written.address) else {
                        continue;
                    };
                    for pitch in &note.pitches {
                        let midi = (f64::from(pitch.to_midi_cents()) / 100.0).round() as i16
                            + i16::from(transpose);
                        events.push(SoundingEvent {
                            start: offset + written.start,
                            end: offset + written.end,
                            midi,
                            pitch: concert_pitch(pitch, transpose),
                            address: written.address.clone(),
                        });
                    }
                }
            }
        }
    }
    events
}

/// Splits the score at every note start and end and lists the notes
/// sounding in each span. Rests and unpitched notes are omitted, so a span
/// where nothing sounds yields no slice. Pitches are concert pitch;
/// microtonal offsets are rounded. Staves are aligned by absolute written
/// beats; repeats are not expanded.
pub fn chordify(score: &Score) -> Vec<SoundingSlice> {
    let starts = vertical_measure_starts(score);
    let events: Vec<(f64, f64, i16, NoteAddr, Pitch)> = sounding_events(score)
        .into_iter()
        .map(|e| (e.start, e.end, e.midi, e.address, e.pitch))
        .collect();
    let mut boundaries: Vec<f64> = events.iter().flat_map(|e| [e.0, e.1]).collect();
    boundaries.sort_by(f64::total_cmp);
    boundaries.dedup_by(|a, b| (*a - *b).abs() < EPSILON);
    let reference: &[f64] = starts
        .first()
        .and_then(|part| part.first())
        .map_or(&[], Vec::as_slice);
    // Windows advance in time, so a sweep over the notes by onset visits each note
    // once. `sounding` holds positions in `events`, which keeps their source order.
    let mut by_onset: Vec<usize> = (0..events.len()).collect();
    by_onset.sort_by(|&a, &b| events[a].0.total_cmp(&events[b].0));
    let mut next = 0;
    let mut sounding = std::collections::BTreeSet::new();
    let mut slices = Vec::new();
    for window in boundaries.windows(2) {
        let (start, end) = (window[0], window[1]);
        while let Some(&index) = by_onset.get(next)
            && events[index].0 <= start + EPSILON
        {
            sounding.insert(index);
            next += 1;
        }
        sounding.retain(|&index| events[index].1 >= end - EPSILON);
        let active: Vec<_> = sounding.iter().map(|&index| &events[index]).collect();
        if active.is_empty() {
            continue;
        }
        let mut midi: Vec<i16> = active.iter().map(|e| e.2).collect();
        midi.sort_unstable();
        midi.dedup();
        let mut sources: Vec<NoteAddr> = active.iter().map(|e| e.3.clone()).collect();
        sources.dedup();
        let mut pitches: Vec<Pitch> = Vec::new();
        let mut ordered: Vec<&Pitch> = active.iter().map(|e| &e.4).collect();
        ordered.sort_by_key(|p| {
            (
                p.to_midi_cents(),
                crate::chord_identity::step_index(&p.step),
            )
        });
        for pitch in ordered {
            if !pitches.contains(pitch) {
                pitches.push(pitch.clone());
            }
        }
        let measure = reference
            .iter()
            .rposition(|&s| s <= start + EPSILON)
            .unwrap_or(0);
        let beat = start - reference.get(measure).copied().unwrap_or(0.0);
        slices.push(SoundingSlice {
            measure,
            beat,
            offset: start,
            duration: end - start,
            midi,
            sources,
            pitches,
        });
    }
    slices
}

/// Labels every sounding slice with its Forte set class and normal order.
pub fn analyze_set_classes(score: &Score) -> Vec<SetClassObservation> {
    chordify(score)
        .into_iter()
        .filter_map(|slice| {
            let set = slice.pitch_class_set();
            let set_class = set.set_class()?;
            Some(SetClassObservation {
                forte_class: set_class.forte_name(),
                normal_order: set.normal_order(),
                set_class,
                slice,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{Duration, Note, Pitch, Step};

    #[test]
    fn slices_split_at_every_boundary_across_voices() {
        let mut score = Score::new("slices", 120, 4, 4, 0, 1);
        let measure = &mut score.parts[0].staves[0].measures[0];
        measure.voices[0] = vec![
            Note::new(Pitch::new(Step::C, 4), Duration::Half),
            Note::rest(Duration::Half),
        ];
        let mut third = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
        third.pitches.push(Pitch::new(Step::G, 4));
        measure.voices[1] = vec![
            Note::rest(Duration::Quarter),
            third,
            Note::new(Pitch::new(Step::B, 3), Duration::Half),
        ];
        let slices = chordify(&score);
        let summary: Vec<_> = slices
            .iter()
            .map(|s| (s.beat, s.duration, s.midi.clone()))
            .collect();
        assert_eq!(
            summary,
            vec![
                (0.0, 1.0, vec![60]),
                (1.0, 1.0, vec![60, 64, 67]),
                (2.0, 2.0, vec![59]),
            ]
        );
        let classes: Vec<_> = analyze_set_classes(&score)
            .into_iter()
            .map(|o| o.forte_class)
            .collect();
        assert_eq!(classes, ["1-1", "3-11B", "1-1"]);
    }
}

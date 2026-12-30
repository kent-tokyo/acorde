//! Name each melody note that is outside the written chord symbol in force, by how it is
//! approached and left.

use acorde_core::{NoteAddr, Pitch, Score};
use serde::{Deserialize, Serialize};

use crate::{ThreeNoteLinearSegment, realize_chord_symbol};

/// How a note outside its chord is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum NonChordToneKind {
    /// Stepwise in one direction between two other notes.
    Passing,
    /// A step away from a note and back to it.
    Neighbor,
    /// Held or repeated from the note before and resolved down by step.
    Suspension,
    /// Sounds before the chord that holds it.
    Anticipation,
    /// Reached by leap and left by step.
    Appoggiatura,
    /// Reached by step and left by leap.
    Escape,
    /// None of the above, or a neighbouring note is missing.
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct NonChordTone {
    pub note: NoteAddr,
    pub kind: NonChordToneKind,
}

struct Sounding<'a> {
    address: NoteAddr,
    /// `None` for a rest, which breaks the line.
    pitch: Option<&'a Pitch>,
    /// Pitch classes of the chord symbol in force, if one is written and can be read.
    chord: Option<Vec<u8>>,
}

fn class(pitch: &Pitch) -> u8 {
    pitch.to_midi().rem_euclid(12) as u8
}

/// Chord symbols of the whole score as `(measure, beat, pitch classes)`, in time order.
fn chords(score: &Score) -> Vec<(usize, f64, Option<Vec<u8>>)> {
    let mut found = Vec::new();
    for part in &score.parts {
        for staff in &part.staves {
            for (index, measure) in staff.measures.iter().enumerate() {
                for voice in &measure.voices {
                    let mut beat = 0.0;
                    for note in voice.iter().filter(|n| !n.is_grace && !n.is_cue) {
                        if let Some(symbol) = &note.chord_symbol {
                            let tones = realize_chord_symbol(&symbol.display_text())
                                .ok()
                                .map(|chord| chord.pitches.iter().map(class).collect());
                            found.push((index, beat, tones));
                        }
                        beat += note.beats();
                    }
                }
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    found
}

fn step(from: &Pitch, to: &Pitch) -> bool {
    matches!((from.to_midi() - to.to_midi()).abs(), 1 | 2)
}

fn name(line: &[Sounding<'_>], at: usize) -> Option<NonChordToneKind> {
    let here = &line[at];
    let (pitch, chord) = (here.pitch?, here.chord.as_ref()?);
    if chord.contains(&class(pitch)) {
        return None;
    }
    let before = at.checked_sub(1).and_then(|i| line[i].pitch);
    let after = line.get(at + 1);
    let next = after.and_then(|n| n.pitch);
    let same = |other: &Pitch| other.to_midi() == pitch.to_midi();
    if let (Some(before), Some(next)) = (before, next) {
        let segment = ThreeNoteLinearSegment::new(before.clone(), pitch.clone(), next.clone());
        if segment.could_be_passing_tone() == Some(true) {
            return Some(NonChordToneKind::Passing);
        }
        if segment.could_be_neighbor_tone() == Some(true) {
            return Some(NonChordToneKind::Neighbor);
        }
        if same(before) && step(pitch, next) && next.to_midi() < pitch.to_midi() {
            return Some(NonChordToneKind::Suspension);
        }
    }
    if let (Some(next), Some(after)) = (next, after)
        && same(next)
        && after.chord.as_ref() != Some(chord)
        && after
            .chord
            .as_ref()
            .is_some_and(|c| c.contains(&class(pitch)))
    {
        return Some(NonChordToneKind::Anticipation);
    }
    Some(match (before, next) {
        (Some(before), Some(next))
            if !step(before, pitch) && !same(before) && step(pitch, next) =>
        {
            NonChordToneKind::Appoggiatura
        }
        (Some(before), Some(next)) if step(before, pitch) && !step(pitch, next) && !same(next) => {
            NonChordToneKind::Escape
        }
        _ => NonChordToneKind::Other,
    })
}

/// The notes of the first voice of one staff that are outside the chord symbol in force,
/// in score order. Chord symbols are read from the whole score; notes before the first
/// symbol, and under a symbol that cannot be read, are not judged. Of a chord of notes,
/// the highest is taken. An unknown part or staff gives an empty list.
pub fn classify_non_chord_tones(score: &Score, part: usize, staff: usize) -> Vec<NonChordTone> {
    let Some(source) = score.parts.get(part).and_then(|p| p.staves.get(staff)) else {
        return Vec::new();
    };
    let chords = chords(score);
    let mut upcoming = chords.iter().peekable();
    let mut current = None;
    let mut line = Vec::new();
    for (measure, bar) in source.measures.iter().enumerate() {
        let mut beat = 0.0;
        for (index, note) in bar.voices.first().into_iter().flatten().enumerate() {
            if note.is_grace || note.is_cue {
                continue;
            }
            while let Some(&&(m, b, _)) = upcoming.peek()
                && (m < measure || (m == measure && b <= beat + 1e-9))
            {
                current = upcoming.next().and_then(|c| c.2.clone());
            }
            line.push(Sounding {
                address: NoteAddr {
                    part,
                    staff,
                    measure,
                    voice: 0,
                    note: index,
                },
                pitch: (!note.is_rest)
                    .then(|| note.pitches.iter().max_by_key(|p| p.to_midi()))
                    .flatten(),
                chord: current.clone(),
            });
            beat += note.beats();
        }
    }
    (0..line.len())
        .filter_map(|at| {
            Some(NonChordTone {
                kind: name(&line, at)?,
                note: line[at].address.clone(),
            })
        })
        .collect()
}

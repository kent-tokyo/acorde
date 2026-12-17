//! music21's counting helpers: `analysis.pitchAnalysis.pitchAttributeCount`
//! and `analysis.elements.attributeCount(..., 'quarterLength')`.

use crate::chord_identity::{pitch_class, pitch_name, semitone};
use acorde_core::{Pitch, Score};
use serde::{Deserialize, Serialize};

/// The pitch attribute to count, as music21 names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum PitchAttribute {
    /// `name`: `C#`, `B-`.
    Name,
    /// `nameWithOctave`: `C#4`.
    NameWithOctave,
    /// `step`: `C`.
    Step,
    /// `octave`.
    Octave,
    /// `pitchClass`, 0–11.
    PitchClass,
    /// `midi`.
    Midi,
}

impl PitchAttribute {
    fn of(self, pitch: &Pitch) -> String {
        match self {
            Self::Name => pitch_name(pitch),
            Self::NameWithOctave => format!("{}{}", pitch_name(pitch), pitch.octave),
            Self::Step => pitch.step.to_char().to_string(),
            Self::Octave => pitch.octave.to_string(),
            Self::PitchClass => pitch_class(pitch).to_string(),
            Self::Midi => semitone(pitch).to_string(),
        }
    }
}

/// Counts in the order of Python's `Counter.most_common()`: most frequent
/// first, ties in order of first appearance.
fn most_common<K: PartialEq>(keys: impl IntoIterator<Item = K>) -> Vec<(K, usize)> {
    let mut counts: Vec<(K, usize)> = Vec::new();
    for key in keys {
        match counts.iter_mut().find(|(k, _)| *k == key) {
            Some(entry) => entry.1 += 1,
            None => counts.push((key, 1)),
        }
    }
    counts.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    counts
}

/// music21 `pitchAttributeCount(score, attribute).most_common()`: every
/// written pitch of every note and chord, part by part and bar by bar.
pub fn pitch_attribute_count(score: &Score, attribute: PitchAttribute) -> Vec<(String, usize)> {
    let mut keys = Vec::new();
    for part in &score.parts {
        for staff in &part.staves {
            for measure in &staff.measures {
                for voice in &measure.voices {
                    for note in voice {
                        if note.is_rest || note.is_unpitched {
                            continue;
                        }
                        keys.extend(note.pitches.iter().map(|p| attribute.of(p)));
                    }
                }
            }
        }
    }
    most_common(keys)
}

/// music21 `attributeCount(score.flatten().notesAndRests,
/// 'quarterLength').most_common()` on one staff: how many notes, chords
/// and rests have each length.
pub fn quarter_length_count(score: &Score, part: usize, staff: usize) -> Vec<(f64, usize)> {
    let events = crate::staff_search_events(score, part, staff);
    most_common(events.iter().map(|e| e.quarter_length))
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{Duration, Note, Step};

    #[test]
    fn counts_follow_counter_most_common() {
        let mut score = Score::new("counts", 100, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            Note::new(Pitch::new(Step::E, 4), Duration::Quarter),
            Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
            Note::new(Pitch::new(Step::C, 5), Duration::Half),
        ];
        let names = pitch_attribute_count(&score, PitchAttribute::Name);
        assert_eq!(names, vec![("C".to_string(), 2), ("E".to_string(), 1)]);
        let octaves = pitch_attribute_count(&score, PitchAttribute::Octave);
        assert_eq!(octaves, vec![("4".to_string(), 2), ("5".to_string(), 1)]);
        assert_eq!(quarter_length_count(&score, 0, 0), vec![(1.0, 2), (2.0, 1)]);
    }
}

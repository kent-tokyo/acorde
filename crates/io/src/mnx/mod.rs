//! MNX import and export (experimental).
//!
//! MNX is the JSON score format the W3C Music Notation Community Group is drafting as a
//! successor to MusicXML. The specification is not final: this module follows its
//! `version: 1` schema and may change with it.
//!
//! MNX stores sounding pitches; [`acorde_core::Staff::transpose_semitones`] parts are
//! converted to and from written pitches through the part's `transposition` interval.

mod export;
mod import;
#[cfg(test)]
mod tests;

pub use export::serialize_mnx;
pub(crate) use export::write_score;
pub use import::{parse_mnx, parse_mnx_with_report};

use acorde_core::{Duration, Pitch, Step};

/// MNX note value names, in the order of acorde's durations.
const NOTE_VALUES: [(&str, Duration); 10] = [
    ("longa", Duration::Longa),
    ("breve", Duration::Breve),
    ("whole", Duration::Whole),
    ("half", Duration::Half),
    ("quarter", Duration::Quarter),
    ("eighth", Duration::Eighth),
    ("16th", Duration::Sixteenth),
    ("32nd", Duration::ThirtySecond),
    ("64th", Duration::SixtyFourth),
    ("128th", Duration::HundredTwentyEighth),
];

const STEPS: [Step; 7] = [
    Step::C,
    Step::D,
    Step::E,
    Step::F,
    Step::G,
    Step::A,
    Step::B,
];

fn value_name(duration: &Duration) -> &'static str {
    NOTE_VALUES
        .iter()
        .find(|(_, value)| value == duration)
        .map_or("quarter", |(name, _)| name)
}

fn value_of(name: &str) -> Option<Duration> {
    NOTE_VALUES
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|(_, value)| value.clone())
}

fn step_index(step: &Step) -> i32 {
    STEPS.iter().position(|s| s == step).map_or(0, |i| i as i32)
}

/// Letters between two pitches `semitones` apart, for the usual spelling of that interval.
fn staff_distance(semitones: i32) -> i32 {
    let simple = [0, 1, 1, 2, 2, 3, 3, 4, 5, 5, 6, 6];
    let size = semitones.unsigned_abs() as i32;
    let distance = size / 12 * 7 + simple[(size % 12) as usize];
    if semitones < 0 { -distance } else { distance }
}

/// Move a pitch by `letters` staff positions and `semitones` half steps.
fn transpose(pitch: &Pitch, letters: i32, semitones: i32) -> Pitch {
    let natural = |index: i32| {
        index.div_euclid(7) * 12 + i32::from(STEPS[index.rem_euclid(7) as usize].to_semitone())
    };
    let from = i32::from(pitch.octave) * 7 + step_index(&pitch.step);
    let to = from + letters;
    let midi = natural(from) + i32::from(pitch.alter) + semitones;
    let mut moved = pitch.clone();
    moved.step = STEPS[to.rem_euclid(7) as usize].clone();
    moved.octave = to.div_euclid(7).clamp(-1, 10) as i8;
    moved.alter = (midi - natural(to)).clamp(-3, 3) as i8;
    moved
}

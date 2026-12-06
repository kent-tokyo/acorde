//! music21's `voiceLeading.ThreeNoteLinearSegment`: could the middle of
//! three melodic notes be a passing tone or a neighbour tone?

use crate::chord_identity::{SpelledInterval, pitch_name};
use acorde_core::Pitch;

/// Three consecutive notes of a line.
///
/// Each test answers `None` where music21 raises `IntervalException`: an
/// interval it measures is more than quadruply augmented or diminished.
#[derive(Debug, Clone, PartialEq)]
pub struct ThreeNoteLinearSegment {
    pub n1: Pitch,
    pub n2: Pitch,
    pub n3: Pitch,
}

/// Generic size (1 for a unison, 2 for a step) and chromatic semitones of
/// an interval music21 can name.
fn measured(from: &Pitch, to: &Pitch) -> Option<(i32, i32)> {
    let interval = SpelledInterval::between(from, to);
    interval
        .has_specifier()
        .then_some((interval.generic.abs(), interval.semitones))
}

impl ThreeNoteLinearSegment {
    pub fn new(n1: Pitch, n2: Pitch, n3: Pitch) -> Self {
        Self { n1, n2, n3 }
    }

    /// music21's `melodicIntervals`: both intervals are built together.
    fn melodic(&self) -> Option<((i32, i32), (i32, i32))> {
        Some((measured(&self.n1, &self.n2)?, measured(&self.n2, &self.n3)?))
    }

    fn same_outer_notes(&self) -> bool {
        pitch_name(&self.n1) == pitch_name(&self.n3) && self.n1.octave == self.n3.octave
    }

    /// `couldBePassingTone`: a diatonic or a chromatic passing tone.
    pub fn could_be_passing_tone(&self) -> Option<bool> {
        if self.could_be_diatonic_passing_tone()? {
            return Some(true);
        }
        self.could_be_chromatic_passing_tone()
    }

    /// `couldBeDiatonicPassingTone`: steps of a second in one direction
    /// between outer notes a skip apart.
    pub fn could_be_diatonic_passing_tone(&self) -> Option<bool> {
        let (outer, _) = measured(&self.n1, &self.n3)?;
        if outer <= 2 {
            return Some(false);
        }
        let ((left, left_semitones), (right, right_semitones)) = self.melodic()?;
        Some(left == 2 && right == 2 && left_semitones.signum() * right_semitones.signum() == 1)
    }

    /// `couldBeChromaticPassingTone`: a unison-or-second then a
    /// second-or-unison, each one semitone, in one direction.
    pub fn could_be_chromatic_passing_tone(&self) -> Option<bool> {
        let ((left, left_semitones), (right, right_semitones)) = self.melodic()?;
        Some(
            matches!(left, 1 | 2)
                && matches!(right, 1 | 2)
                && left * right == 2
                && left_semitones.abs() == 1
                && right_semitones.abs() == 1
                && left_semitones.signum() * right_semitones.signum() == 1,
        )
    }

    /// `couldBeNeighborTone`: a diatonic or a chromatic neighbour tone.
    pub fn could_be_neighbor_tone(&self) -> Option<bool> {
        if self.could_be_diatonic_neighbor_tone()? {
            return Some(true);
        }
        self.could_be_chromatic_neighbor_tone()
    }

    /// `couldBeDiatonicNeighborTone`: the same outer notes, the middle two
    /// semitones away and back.
    pub fn could_be_diatonic_neighbor_tone(&self) -> Option<bool> {
        self.neighbor(2)
    }

    /// `couldBeChromaticNeighborTone`: the same outer notes, the middle one
    /// semitone away and back.
    pub fn could_be_chromatic_neighbor_tone(&self) -> Option<bool> {
        self.neighbor(1)
    }

    fn neighbor(&self, semitones: i32) -> Option<bool> {
        if !self.same_outer_notes() {
            return Some(false);
        }
        let ((_, left), (_, right)) = self.melodic()?;
        Some(
            left.abs() == semitones
                && right.abs() == semitones
                && left.signum() * right.signum() == -1,
        )
    }
}

//! Twelve-tone rows (music21 `serial.TwelveToneRow`): transformations,
//! the 12×12 matrix, finding a transformation, all-interval rows and
//! hexachordal combinatoriality. Results agree with music21 10.5.2 on 151
//! rows; see `tests/transformations_music21.rs`.

use crate::set_theory::PitchClassSet;
use serde::{Deserialize, Serialize};

/// Row form: prime, inversion, retrograde or retrograde-inversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RowForm {
    P,
    I,
    R,
    RI,
}

impl RowForm {
    pub const ALL: [RowForm; 4] = [RowForm::P, RowForm::I, RowForm::R, RowForm::RI];

    pub fn label(self) -> &'static str {
        match self {
            RowForm::P => "P",
            RowForm::I => "I",
            RowForm::R => "R",
            RowForm::RI => "RI",
        }
    }
}

/// An ordering of all twelve pitch classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ToneRow([u8; 12]);

impl ToneRow {
    /// `None` unless `pitch_classes` holds each of 0–11 exactly once.
    pub fn new(pitch_classes: [u8; 12]) -> Option<Self> {
        let set: PitchClassSet = pitch_classes.iter().copied().collect();
        (pitch_classes.iter().all(|&pc| pc < 12) && set == PitchClassSet::CHROMATIC)
            .then_some(Self(pitch_classes))
    }

    pub fn pitch_classes(&self) -> [u8; 12] {
        self.0
    }

    fn map(&self, f: impl Fn(u8) -> u8) -> Self {
        Self(self.0.map(f))
    }

    fn reversed(mut self) -> Self {
        self.0.reverse();
        self
    }

    /// Zero-centred form: P*n* and I*n* begin on pitch class *n*; R*n* and
    /// RI*n* are P*n* and I*n* backwards (music21 `zeroCenteredTransformation`).
    pub fn transform(&self, form: RowForm, n: u8) -> Self {
        let first = self.0[0];
        let prime = self.map(|pc| (pc + 12 - first + n) % 12);
        let inversion = self.map(|pc| (first + 12 - pc + n) % 12);
        match form {
            RowForm::P => prime,
            RowForm::I => inversion,
            RowForm::R => prime.reversed(),
            RowForm::RI => inversion.reversed(),
        }
    }

    /// Form relative to the row as written: P0 is the row itself, I0 its
    /// inversion about the first note (music21 `originalCenteredTransformation`).
    pub fn transform_from_original(&self, form: RowForm, n: u8) -> Self {
        self.transform(form, (self.0[0] + n) % 12)
    }

    /// Rows are P forms; row *k* starts on I0's *k*-th note, so row 0 is P0
    /// and column 0 is I0 (music21 `matrix`, zero-centred).
    pub fn matrix(&self) -> [[u8; 12]; 12] {
        let inversion = self.transform(RowForm::I, 0).0;
        inversion.map(|start| self.transform(RowForm::P, start).0)
    }

    /// Every zero-centred (form, n) that equals `other`.
    pub fn find_transformations(&self, other: &ToneRow) -> Vec<(RowForm, u8)> {
        RowForm::ALL
            .into_iter()
            .flat_map(|form| (0..12).map(move |n| (form, n)))
            .filter(|&(form, n)| self.transform(form, n) == *other)
            .collect()
    }

    /// Every original-centred (form, n) that equals `other`.
    pub fn find_transformations_from_original(&self, other: &ToneRow) -> Vec<(RowForm, u8)> {
        RowForm::ALL
            .into_iter()
            .flat_map(|form| (0..12).map(move |n| (form, n)))
            .filter(|&(form, n)| self.transform_from_original(form, n) == *other)
            .collect()
    }

    /// The eleven successive intervals, ascending mod 12.
    pub fn intervals(&self) -> [u8; 11] {
        std::array::from_fn(|i| (self.0[i + 1] + 12 - self.0[i]) % 12)
    }

    /// Whether the eleven intervals are 1–11, each once.
    pub fn is_all_interval(&self) -> bool {
        let mut seen = [false; 12];
        self.intervals().iter().all(|&i| {
            let fresh = i != 0 && !seen[usize::from(i)];
            seen[usize::from(i)] = true;
            fresh
        })
    }

    /// Whether the first hexachords of two zero-centred forms together hold
    /// all twelve pitch classes (music21 `areCombinatorial`).
    pub fn are_combinatorial(&self, a: (RowForm, u8), b: (RowForm, u8)) -> bool {
        let first = self.transform(a.0, a.1).0;
        let second = self.transform(b.0, b.1).0;
        let union: PitchClassSet = first[..6].iter().chain(&second[..6]).copied().collect();
        union == PitchClassSet::CHROMATIC
    }
}

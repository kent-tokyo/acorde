//! Pitch-class set theory: normal order, Forte prime form and set-class
//! names, interval vectors and Z relations.
//!
//! Every result agrees with music21 10.5.2 (`Chord.normalOrder`,
//! `primeForm`, `forteClass`, `intervalVector`, `hasZRelation`) on all 4,095
//! non-empty pitch-class sets; see `tests/set_theory_music21.rs`.

use acorde_core::Pitch;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// Forte prime forms as 12-bit masks, indexed `[cardinality][ordinal - 1]`.
/// Numbering and prime forms follow Allen Forte, *The Structure of Atonal
/// Music* (1973), as tabulated by music21 10.5.2 (`chord.tables.FORTE`).
const FORTE_PRIMES: [&[u16]; 13] = [
    &[0],
    &[0x001],
    &[0x003, 0x005, 0x009, 0x011, 0x021, 0x041],
    &[
        0x007, 0x00b, 0x013, 0x023, 0x043, 0x015, 0x025, 0x045, 0x085, 0x049, 0x089, 0x111,
    ],
    &[
        0x00f, 0x017, 0x01b, 0x027, 0x047, 0x087, 0x033, 0x063, 0x0c3, 0x02d, 0x02b, 0x04d, 0x04b,
        0x08d, 0x053, 0x0a3, 0x099, 0x093, 0x113, 0x123, 0x055, 0x095, 0x0a5, 0x115, 0x145, 0x129,
        0x125, 0x249, 0x08b,
    ],
    &[
        0x01f, 0x02f, 0x037, 0x04f, 0x08f, 0x067, 0x0c7, 0x05d, 0x057, 0x05b, 0x09d, 0x06b, 0x117,
        0x0a7, 0x147, 0x09b, 0x11b, 0x0b3, 0x0cb, 0x18b, 0x133, 0x193, 0x0ad, 0x0ab, 0x12d, 0x135,
        0x12b, 0x14d, 0x14b, 0x153, 0x24b, 0x253, 0x155, 0x255, 0x295, 0x097, 0x139, 0x127,
    ],
    &[
        0x03f, 0x05f, 0x06f, 0x077, 0x0cf, 0x0e7, 0x1c7, 0x0bd, 0x0af, 0x0bb, 0x0b7, 0x0d7, 0x0db,
        0x13b, 0x137, 0x173, 0x197, 0x1a7, 0x19b, 0x333, 0x15d, 0x157, 0x16d, 0x15b, 0x16b, 0x1ab,
        0x25b, 0x26b, 0x34b, 0x2cb, 0x32b, 0x2b5, 0x2ad, 0x2ab, 0x555, 0x09f, 0x11f, 0x18f, 0x13d,
        0x12f, 0x14f, 0x24f, 0x167, 0x267, 0x25d, 0x257, 0x297, 0x2a7, 0x29b, 0x2d3,
    ],
    &[
        0x07f, 0x0bf, 0x13f, 0x0df, 0x0ef, 0x19f, 0x1cf, 0x17d, 0x15f, 0x25f, 0x17b, 0x29f, 0x177,
        0x1af, 0x1d7, 0x26f, 0x277, 0x32f, 0x2cf, 0x397, 0x337, 0x367, 0x2bd, 0x2af, 0x2dd, 0x2bb,
        0x2b7, 0x2eb, 0x2d7, 0x357, 0x2db, 0x35b, 0x557, 0x55b, 0x56b, 0x16f, 0x1bb, 0x1b7,
    ],
    &[
        0x0ff, 0x17f, 0x27f, 0x1bf, 0x1df, 0x1ef, 0x33f, 0x39f, 0x3cf, 0x2fd, 0x2bf, 0x2fb, 0x2df,
        0x2f7, 0x35f, 0x3af, 0x37b, 0x36f, 0x377, 0x3b7, 0x55f, 0x56f, 0x5af, 0x577, 0x5d7, 0x6b7,
        0x5b7, 0x6db, 0x2ef,
    ],
    &[
        0x1ff, 0x2ff, 0x37f, 0x3bf, 0x3df, 0x57f, 0x5bf, 0x5df, 0x5ef, 0x6df, 0x6ef, 0x777,
    ],
    &[0x3ff, 0x5ff, 0x6ff, 0x77f, 0x7bf, 0x7df],
    &[0x7ff],
    &[0xfff],
];

/// A set of pitch classes (0 = C … 11 = B), stored as a 12-bit mask.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PitchClassSet(u16);

/// Whether a set is the Forte prime orientation, its inversion, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetOrientation {
    /// A transposition of the tabulated prime form (music21 suffix `A`).
    Prime,
    /// A transposition of the inverted prime form (music21 suffix `B`).
    Inversion,
    /// Inversionally symmetric: prime and inversion coincide (no suffix).
    Symmetric,
}

/// A Forte set class, for example `3-11B` (a major triad).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SetClass {
    pub cardinality: u8,
    /// Forte's ordinal within the cardinality, from 1.
    pub ordinal: u8,
    pub orientation: SetOrientation,
    /// The class shares its interval vector with another class of the same size.
    pub z_related: bool,
}

struct ForteIndex {
    /// Transposition-class representative mask → (ordinal, orientation).
    by_class: std::collections::HashMap<u16, (u8, SetOrientation)>,
}

fn rotate(mask: u16, n: u32) -> u16 {
    let n = n % 12;
    ((mask << n) | (mask >> ((12 - n) % 12))) & 0x0fff
}

fn invert_mask(mask: u16) -> u16 {
    (0..12)
        .filter(|pc| mask >> pc & 1 == 1)
        .fold(0, |acc, pc| acc | 1 << ((12 - pc) % 12))
}

/// Smallest mask among the twelve transpositions.
fn transposition_class(mask: u16) -> u16 {
    (0..12).map(|n| rotate(mask, n)).min().unwrap_or(0)
}

fn forte_index() -> &'static ForteIndex {
    static INDEX: OnceLock<ForteIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut by_class = std::collections::HashMap::new();
        for primes in FORTE_PRIMES.iter().skip(1) {
            for (index, &prime) in primes.iter().enumerate() {
                let ordinal = (index + 1) as u8;
                let a = transposition_class(prime);
                let b = transposition_class(invert_mask(prime));
                if a == b {
                    by_class.insert(a, (ordinal, SetOrientation::Symmetric));
                } else {
                    by_class.insert(a, (ordinal, SetOrientation::Prime));
                    by_class.insert(b, (ordinal, SetOrientation::Inversion));
                }
            }
        }
        ForteIndex { by_class }
    })
}

fn interval_vector_of(mask: u16) -> [u8; 6] {
    let pcs: Vec<u16> = (0..12).filter(|pc| mask >> pc & 1 == 1).collect();
    let mut vector = [0u8; 6];
    for (i, a) in pcs.iter().enumerate() {
        for b in &pcs[i + 1..] {
            let d = (b - a) % 12;
            let class = d.min(12 - d);
            vector[usize::from(class) - 1] += 1;
        }
    }
    vector
}

fn is_z_related(cardinality: usize, prime: u16) -> bool {
    let vector = interval_vector_of(prime);
    FORTE_PRIMES[cardinality]
        .iter()
        .any(|&other| other != prime && interval_vector_of(other) == vector)
}

impl PitchClassSet {
    pub const EMPTY: Self = Self(0);
    pub const CHROMATIC: Self = Self(0x0fff);

    /// Builds a set from a 12-bit mask where bit `n` is pitch class `n`.
    /// Higher bits are ignored.
    pub const fn from_mask(mask: u16) -> Self {
        Self(mask & 0x0fff)
    }

    /// The 12-bit mask where bit `n` is pitch class `n`.
    pub const fn mask(self) -> u16 {
        self.0
    }

    /// Builds a set from integers, reduced modulo 12.
    pub fn from_pitch_classes<I: IntoIterator<Item = i32>>(pitch_classes: I) -> Self {
        Self(
            pitch_classes
                .into_iter()
                .fold(0, |acc, pc| acc | 1 << pc.rem_euclid(12)),
        )
    }

    /// The pitch classes of sounding pitches; microtonal offsets are rounded
    /// to the nearest semitone.
    pub fn from_pitches<'a, I: IntoIterator<Item = &'a Pitch>>(pitches: I) -> Self {
        Self::from_pitch_classes(
            pitches
                .into_iter()
                .map(|pitch| (pitch.to_midi_cents() as f64 / 100.0).round() as i32),
        )
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn contains(self, pitch_class: i32) -> bool {
        self.0 >> pitch_class.rem_euclid(12) & 1 == 1
    }

    pub fn cardinality(self) -> usize {
        self.0.count_ones() as usize
    }

    /// Pitch classes in ascending numeric order.
    pub fn pitch_classes(self) -> Vec<u8> {
        (0..12).filter(|pc| self.0 >> pc & 1 == 1).collect()
    }

    /// Transposition by `semitones` (Tn).
    pub fn transpose(self, semitones: i32) -> Self {
        Self(rotate(self.0, semitones.rem_euclid(12) as u32))
    }

    /// Inversion about pitch class 0 (I), then transposition: TnI.
    pub fn invert(self, semitones: i32) -> Self {
        Self(invert_mask(self.0)).transpose(semitones)
    }

    /// The pitch classes not in this set.
    pub fn complement(self) -> Self {
        Self(!self.0 & 0x0fff)
    }

    /// Forte normal order: the most compact rotation, ties broken by packing
    /// intervals toward the first element. Starts at the actual pitch class.
    pub fn normal_order(self) -> Vec<u8> {
        let sorted = self.pitch_classes();
        let n = sorted.len();
        if n == 0 {
            return Vec::new();
        }
        let key = |rotation: &[u8]| -> Vec<u8> {
            let first = rotation[0];
            let span = (rotation[n - 1] + 12 - first) % 12;
            std::iter::once(span)
                .chain(rotation[1..].iter().map(|pc| (pc + 12 - first) % 12))
                .chain(std::iter::once(first))
                .collect()
        };
        (0..n)
            .map(|start| {
                sorted[start..]
                    .iter()
                    .chain(&sorted[..start])
                    .copied()
                    .collect::<Vec<_>>()
            })
            .min_by_key(|rotation| key(rotation))
            .unwrap_or_default()
    }

    /// The Forte set class, or `None` for the empty set.
    pub fn set_class(self) -> Option<SetClass> {
        let cardinality = self.cardinality();
        if cardinality == 0 {
            return None;
        }
        let &(ordinal, orientation) = forte_index().by_class.get(&transposition_class(self.0))?;
        let prime = FORTE_PRIMES[cardinality][usize::from(ordinal) - 1];
        Some(SetClass {
            cardinality: cardinality as u8,
            ordinal,
            orientation,
            z_related: is_z_related(cardinality, prime),
        })
    }

    /// Forte's prime form from 0, as tabulated (e.g. `[0, 3, 7]` for any triad).
    pub fn prime_form(self) -> Vec<u8> {
        self.set_class()
            .map(|class| class.prime_form())
            .unwrap_or_default()
    }

    /// Counts of interval classes 1 through 6.
    pub fn interval_vector(self) -> [u8; 6] {
        interval_vector_of(self.0)
    }

    /// music21-style Forte name such as `3-11B`; `None` for the empty set.
    pub fn forte_class(self) -> Option<String> {
        self.set_class().map(|class| class.forte_name())
    }

    /// Whether some TnI maps the set onto itself.
    pub fn is_inversionally_symmetric(self) -> bool {
        !self.is_empty() && (0..12).any(|n| self.invert(n) == self)
    }

    /// Transpositions n (0–11) with Tn(set) = set. Always contains 0.
    pub fn transpositional_invariance(self) -> Vec<u8> {
        (0..12)
            .filter(|&n| self.transpose(i32::from(n)) == self)
            .collect()
    }

    /// Normal orders of the distinct transpositions T0, T1, … in that order
    /// (music21 `analysis.transposition.TranspositionChecker
    /// .listDistinctNormalOrders`); its length is
    /// `numDistinctTranspositions`.
    pub fn distinct_transpositions(self) -> Vec<Vec<u8>> {
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for n in 0..12 {
            let order = self.transpose(n).normal_order();
            if !seen.contains(&order) {
                seen.push(order);
            }
        }
        seen
    }
}

impl FromIterator<u8> for PitchClassSet {
    fn from_iter<I: IntoIterator<Item = u8>>(iter: I) -> Self {
        Self::from_pitch_classes(iter.into_iter().map(i32::from))
    }
}

impl SetClass {
    /// Name in music21's format: `3-11A`, `3-11B`, or `4-28`.
    pub fn forte_name(&self) -> String {
        format!("{}-{}{}", self.cardinality, self.ordinal, self.suffix())
    }

    /// Name in Forte's own format, which marks Z-related classes: `4-Z15A`.
    pub fn forte_name_with_z(&self) -> String {
        let z = if self.z_related { "Z" } else { "" };
        format!("{}-{z}{}{}", self.cardinality, self.ordinal, self.suffix())
    }

    /// The transposition-and-inversion class name without A/B: `3-11`.
    pub fn tni_name(&self) -> String {
        format!("{}-{}", self.cardinality, self.ordinal)
    }

    fn suffix(&self) -> &'static str {
        match self.orientation {
            SetOrientation::Prime => "A",
            SetOrientation::Inversion => "B",
            SetOrientation::Symmetric => "",
        }
    }

    /// Forte's tabulated prime form from 0.
    pub fn prime_form(&self) -> Vec<u8> {
        PitchClassSet(self.prime_mask()).pitch_classes()
    }

    fn prime_mask(&self) -> u16 {
        FORTE_PRIMES[usize::from(self.cardinality)][usize::from(self.ordinal) - 1]
    }

    pub fn interval_vector(&self) -> [u8; 6] {
        interval_vector_of(self.prime_mask())
    }

    /// The other class with the same interval vector, if Z-related.
    pub fn z_partner(&self) -> Option<SetClass> {
        if !self.z_related {
            return None;
        }
        let prime = self.prime_mask();
        let vector = interval_vector_of(prime);
        FORTE_PRIMES[usize::from(self.cardinality)]
            .iter()
            .find(|&&other| other != prime && interval_vector_of(other) == vector)
            .and_then(|&other| PitchClassSet(other).set_class())
    }

    /// All Forte set classes of one cardinality (0–12), in Forte order,
    /// in prime orientation.
    pub fn all_of_cardinality(cardinality: usize) -> Vec<SetClass> {
        FORTE_PRIMES
            .get(cardinality)
            .filter(|_| cardinality > 0)
            .map(|primes| {
                primes
                    .iter()
                    .filter_map(|&prime| PitchClassSet(prime).set_class())
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl std::fmt::Display for SetClass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.forte_name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triads_and_tetrachords() {
        let major = PitchClassSet::from_pitch_classes([0, 4, 7]);
        assert_eq!(major.forte_class().as_deref(), Some("3-11B"));
        assert_eq!(major.prime_form(), vec![0, 3, 7]);
        assert_eq!(major.interval_vector(), [0, 0, 1, 1, 1, 0]);
        let all_interval = PitchClassSet::from_pitch_classes([0, 1, 4, 6]);
        let class = all_interval.set_class().unwrap();
        assert_eq!(class.forte_name_with_z(), "4-Z15A");
        assert_eq!(class.z_partner().unwrap().tni_name(), "4-29");
        assert_eq!(
            PitchClassSet::from_pitch_classes([10, 2, 5]).normal_order(),
            vec![10, 2, 5]
        );
        let dim7 = PitchClassSet::from_pitch_classes([0, 3, 6, 9]);
        assert_eq!(dim7.transpositional_invariance(), vec![0, 3, 6, 9]);
        assert!(dim7.is_inversionally_symmetric());
        assert_eq!(PitchClassSet::EMPTY.set_class(), None);
        assert_eq!(
            (1..=12)
                .map(|n| SetClass::all_of_cardinality(n).len())
                .sum::<usize>(),
            223
        );
    }
}

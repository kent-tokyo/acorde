//! Neo-Riemannian triad transformations (music21 `analysis.neoRiemannian`),
//! on pitch classes. Results agree with music21 10.5.2 on all 24 triads;
//! see `tests/transformations_music21.rs`.

use crate::set_theory::PitchClassSet;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriadQuality {
    Major,
    Minor,
}

/// A major or minor triad by root pitch class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Triad {
    pub root: u8,
    pub quality: TriadQuality,
}

/// One of music21's four chromatic-mediant relations, named from the first
/// triad: upper/lower, flat/sharp mediant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChromaticMediant {
    /// `UFM`: a minor third up.
    UpperFlat,
    /// `USM`: a major third up.
    UpperSharp,
    /// `LFM`: a major third down.
    LowerFlat,
    /// `LSM`: a minor third down.
    LowerSharp,
}

/// The four hexatonic systems (Cohn), named as music21 names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HexatonicSystem {
    Northern,
    Eastern,
    Southern,
    Western,
}

/// A single neo-Riemannian operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum NeoRiemannianOp {
    /// Parallel: same root, other mode.
    P,
    /// Leading-tone exchange.
    L,
    /// Relative.
    R,
    /// Nebenverwandt (RLP): C major ↔ F minor.
    N,
    /// Slide (LPR): C major ↔ C-sharp minor.
    S,
}

impl NeoRiemannianOp {
    pub fn from_char(c: char) -> Option<Self> {
        match c.to_ascii_uppercase() {
            'P' => Some(Self::P),
            'L' => Some(Self::L),
            'R' => Some(Self::R),
            'N' => Some(Self::N),
            'S' => Some(Self::S),
            _ => None,
        }
    }

    pub fn as_char(self) -> char {
        match self {
            Self::P => 'P',
            Self::L => 'L',
            Self::R => 'R',
            Self::N => 'N',
            Self::S => 'S',
        }
    }
}

fn add(pc: u8, n: u8) -> u8 {
    (pc + n) % 12
}

impl Triad {
    pub const fn major(root: u8) -> Self {
        Self {
            root: root % 12,
            quality: TriadQuality::Major,
        }
    }

    pub const fn minor(root: u8) -> Self {
        Self {
            root: root % 12,
            quality: TriadQuality::Minor,
        }
    }

    /// The triad formed by exactly these three pitch classes, if any.
    pub fn from_pitch_classes(set: PitchClassSet) -> Option<Self> {
        (0..12u8)
            .flat_map(|root| [Self::major(root), Self::minor(root)])
            .find(|triad| triad.pitch_classes() == set)
    }

    pub fn pitch_classes(self) -> PitchClassSet {
        let third = match self.quality {
            TriadQuality::Major => 4,
            TriadQuality::Minor => 3,
        };
        PitchClassSet::from_pitch_classes([
            i32::from(self.root),
            i32::from(self.root + third),
            i32::from(self.root + 7),
        ])
    }

    fn is_major(self) -> bool {
        self.quality == TriadQuality::Major
    }

    pub fn apply(self, op: NeoRiemannianOp) -> Self {
        use NeoRiemannianOp::*;
        let r = self.root;
        match (op, self.is_major()) {
            (P, true) => Self::minor(r),
            (P, false) => Self::major(r),
            (L, true) => Self::minor(add(r, 4)),
            (L, false) => Self::major(add(r, 8)),
            (R, true) => Self::minor(add(r, 9)),
            (R, false) => Self::major(add(r, 3)),
            (N, true) => Self::minor(add(r, 5)),
            (N, false) => Self::major(add(r, 7)),
            (S, true) => Self::minor(add(r, 1)),
            (S, false) => Self::major(add(r, 11)),
        }
    }

    /// Applies operations left to right, e.g. `"LPR"` (music21
    /// `LRP_combinations`). Returns `None` for an unknown letter.
    pub fn transform(self, ops: &str) -> Option<Self> {
        ops.chars().try_fold(self, |triad, c| {
            Some(triad.apply(NeoRiemannianOp::from_char(c)?))
        })
    }

    /// The first of `ops` that maps `self` to `other` in one step (music21
    /// `isNeoR`, default `"LRP"`).
    pub fn single_step_to(self, other: Self, ops: &str) -> Option<NeoRiemannianOp> {
        ops.chars()
            .filter_map(NeoRiemannianOp::from_char)
            .find(|&op| self.apply(op) == other)
    }

    /// A shortest sequence of P, L and R operations from `self` to `other`
    /// (empty when they are equal). Ties are broken by trying P, then L, then R.
    pub fn shortest_plr_path(self, other: Self) -> Vec<NeoRiemannianOp> {
        use std::collections::VecDeque;
        let index = |t: Triad| usize::from(t.root) * 2 + usize::from(!t.is_major());
        let mut previous: [Option<(Triad, NeoRiemannianOp)>; 24] = [None; 24];
        let mut seen = [false; 24];
        seen[index(self)] = true;
        let mut queue = VecDeque::from([self]);
        while let Some(triad) = queue.pop_front() {
            if triad == other {
                break;
            }
            for op in [NeoRiemannianOp::P, NeoRiemannianOp::L, NeoRiemannianOp::R] {
                let next = triad.apply(op);
                if !seen[index(next)] {
                    seen[index(next)] = true;
                    previous[index(next)] = Some((triad, op));
                    queue.push_back(next);
                }
            }
        }
        let mut path = Vec::new();
        let mut at = other;
        while let Some((from, op)) = previous[index(at)] {
            path.push(op);
            at = from;
        }
        path.reverse();
        path
    }

    /// The chromatic mediant of the same quality (music21 `chromaticMediants`).
    pub fn chromatic_mediant(self, kind: ChromaticMediant) -> Self {
        let interval = match kind {
            ChromaticMediant::UpperFlat => 3,
            ChromaticMediant::UpperSharp => 4,
            ChromaticMediant::LowerFlat => 8,
            ChromaticMediant::LowerSharp => 9,
        };
        Self {
            root: add(self.root, interval),
            quality: self.quality,
        }
    }

    /// Which chromatic mediant `other` is, if any (music21 `isChromaticMediant`).
    pub fn chromatic_mediant_relation(self, other: Self) -> Option<ChromaticMediant> {
        [
            ChromaticMediant::UpperFlat,
            ChromaticMediant::UpperSharp,
            ChromaticMediant::LowerFlat,
            ChromaticMediant::LowerSharp,
        ]
        .into_iter()
        .find(|&kind| self.chromatic_mediant(kind) == other)
    }

    /// The disjunct mediant: a third away, other quality, no common tone
    /// (music21 `disjunctMediants`, `upper` or `lower`).
    pub fn disjunct_mediant(self, upper: bool) -> Self {
        let interval = match (self.is_major(), upper) {
            (true, true) => 3,
            (true, false) => 8,
            (false, true) => 4,
            (false, false) => 9,
        };
        Self {
            root: add(self.root, interval),
            quality: if self.is_major() {
                TriadQuality::Minor
            } else {
                TriadQuality::Major
            },
        }
    }

    pub fn hexatonic_system(self) -> HexatonicSystem {
        match self.root % 4 {
            0 => HexatonicSystem::Northern,
            1 => HexatonicSystem::Eastern,
            2 => HexatonicSystem::Southern,
            _ => HexatonicSystem::Western,
        }
    }

    /// The six triads of the hexatonic cycle, alternating P and L from
    /// `self` and ending on `self` (music21 `completeHexatonic`).
    pub fn hexatonic_cycle(self) -> [Self; 6] {
        let mut cycle = [self; 6];
        let mut at = self;
        for (i, slot) in cycle.iter_mut().enumerate() {
            at = at.apply(if i % 2 == 0 {
                NeoRiemannianOp::P
            } else {
                NeoRiemannianOp::L
            });
            *slot = at;
        }
        cycle
    }
}

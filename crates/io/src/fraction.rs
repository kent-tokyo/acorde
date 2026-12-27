//! Exact note lengths for the text writers, as fractions of a whole note.

use acorde_core::Note;

/// A non-negative fraction in lowest terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Fraction {
    pub num: u64,
    pub den: u64,
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

impl Default for Fraction {
    fn default() -> Self {
        Self::ZERO
    }
}

impl Fraction {
    pub const ZERO: Self = Self { num: 0, den: 1 };

    pub fn new(num: u64, den: u64) -> Self {
        let divisor = gcd(num, den).max(1);
        Self {
            num: num / divisor,
            den: (den / divisor).max(1),
        }
    }

    #[cfg_attr(
        not(any(feature = "lilypond", feature = "humdrum", feature = "mnx")),
        allow(dead_code)
    )]
    /// A length given in quarter-note beats, to the nearest 1/3840 of a beat.
    pub fn from_beats(beats: f64) -> Self {
        let units = (beats.max(0.0) * 3840.0).round().min(u32::MAX.into());
        Self::new(units as u64, 4 * 3840)
    }

    /// The sounding length of a note: zero for grace and cue notes.
    pub fn of(note: &Note) -> Self {
        if note.is_grace || note.is_cue {
            return Self::ZERO;
        }
        let (num, den) = note.duration.as_fraction();
        let dots = u32::from(note.dot_count.min(4));
        let mut length = Self::new(
            u64::from(num) * ((1 << (dots + 1)) - 1),
            u64::from(den) << dots,
        );
        if let Some(tuplet) = &note.tuplet {
            length = Self::new(
                length.num * u64::from(tuplet.normal_notes.max(1)),
                length.den * u64::from(tuplet.actual_notes.max(1)),
            );
        }
        length
    }

    #[allow(clippy::should_implement_trait)]
    pub fn add(self, other: Self) -> Self {
        let den = self.den / gcd(self.den, other.den) * other.den;
        Self::new(
            self.num * (den / self.den) + other.num * (den / other.den),
            den,
        )
    }

    #[cfg_attr(
        not(any(feature = "lilypond", feature = "humdrum", feature = "mnx")),
        allow(dead_code)
    )]
    /// `self - other`, or zero when `other` is larger.
    pub fn minus(self, other: Self) -> Self {
        let den = self.den / gcd(self.den, other.den) * other.den;
        Self::new(
            (self.num * (den / self.den)).saturating_sub(other.num * (den / other.den)),
            den,
        )
    }

    pub fn less_than(self, other: Self) -> bool {
        u128::from(self.num) * u128::from(other.den) < u128::from(other.num) * u128::from(self.den)
    }
}

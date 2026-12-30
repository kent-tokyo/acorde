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

fn wide_gcd(a: u128, b: u128) -> u128 {
    if b == 0 { a } else { wide_gcd(b, a % b) }
}

/// Parts of a whole note in the grid `from_beats` rounds to.
const GRID: u128 = 4 * 3840;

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
        let (a, b, den) = self.over_common_denominator(other);
        match a.checked_add(b) {
            Some(sum) => Self::reduce(sum, den),
            // Only near the limits of `u128`, where halving loses nothing that shows.
            None => Self::reduce(a / 2 + b / 2, den / 2),
        }
    }

    /// Both numerators over the least common denominator.
    fn over_common_denominator(self, other: Self) -> (u128, u128, u128) {
        let shared = u128::from(gcd(self.den, other.den).max(1));
        let den = u128::from(self.den) / shared * u128::from(other.den);
        (
            u128::from(self.num) * (den / u128::from(self.den)),
            u128::from(other.num) * (den / u128::from(other.den)),
            den,
        )
    }

    /// Lowest terms. Terms too large for `u64` (a bar of many unrelated tuplets) are rounded
    /// to the grid of [`Fraction::from_beats`].
    fn reduce(num: u128, den: u128) -> Self {
        let divisor = wide_gcd(num, den).max(1);
        match (u64::try_from(num / divisor), u64::try_from(den / divisor)) {
            (Ok(num), Ok(den)) => Self::new(num, den),
            _ => {
                // Drop low bits of huge terms so that `rest * GRID` fits below.
                let shift = (u128::BITS - den.leading_zeros()).saturating_sub(100);
                let (num, den) = (num >> shift, den >> shift);
                // Round half up.
                let whole = num / den;
                let rest = ((num % den) * GRID + den / 2) / den;
                let units = whole.saturating_mul(GRID).saturating_add(rest);
                Self::new(u64::try_from(units).unwrap_or(u64::MAX), GRID as u64)
            }
        }
    }

    #[cfg_attr(
        not(any(feature = "lilypond", feature = "humdrum", feature = "mnx")),
        allow(dead_code)
    )]
    /// `self - other`, or zero when `other` is larger.
    pub fn minus(self, other: Self) -> Self {
        let (a, b, den) = self.over_common_denominator(other);
        Self::reduce(a.saturating_sub(b), den)
    }

    pub fn less_than(self, other: Self) -> bool {
        u128::from(self.num) * u128::from(other.den) < u128::from(other.num) * u128::from(self.den)
    }
}

#[cfg(test)]
mod tests {
    use super::Fraction;

    fn parse(text: &str) -> Fraction {
        let (num, den) = text.split_once('/').expect("n/d");
        Fraction {
            num: num.parse().expect("numerator"),
            den: den.parse().expect("denominator"),
        }
    }

    #[test]
    fn agrees_with_the_lean_model() {
        let vectors = include_str!("../tests/data/formal_vectors.txt");
        let mut checked = 0;
        for line in vectors.lines().filter(|line| line.starts_with("length ")) {
            let words: Vec<&str> = line.split(' ').collect();
            let (a, b) = (parse(words[1]), parse(words[2]));
            assert_eq!(a.add(b), parse(words[3]), "{line}");
            assert_eq!(a.minus(b), parse(words[4]), "{line}");
            assert_eq!(a.less_than(b), words[5] == "1", "{line}");
            checked += 1;
        }
        assert!(checked > 100, "only {checked} vectors");
    }

    #[test]
    fn many_unrelated_tuplets_in_one_bar_do_not_overflow() {
        let primes = [
            251u64, 241, 239, 233, 229, 227, 223, 211, 199, 197, 193, 191,
        ];
        let mut total = Fraction::ZERO;
        for &prime in &primes {
            total = total.add(Fraction::new(1, prime));
        }
        let expected: f64 = primes.iter().map(|&p| 1.0 / p as f64).sum();
        assert!((total.num as f64 / total.den as f64 - expected).abs() < 1e-3);
        for &prime in &primes {
            total = total.minus(Fraction::new(1, prime));
        }
        assert!((total.num as f64 / total.den as f64) < 1e-3);
    }

    #[test]
    fn sums_of_huge_terms_stay_close() {
        let near_one = Fraction::new(u64::MAX - 1, u64::MAX);
        let other = Fraction::new(u64::MAX - 2, u64::MAX - 1);
        let sum = near_one.add(other);
        assert!((sum.num as f64 / sum.den as f64 - 2.0).abs() < 1e-3);
    }
}

//! Melodic measures and respelling from music21 10.5.2: `analysis.patel`
//! (nPVI and melodic interval variability), `analysis.metrical`
//! (Thomassen melodic accent), `analysis.discrete.Ambitus` (pitch span) and
//! `analysis.enharmonics` (enharmonic simplifier).

use crate::chord_identity::{SpelledInterval, pitch_name, semitone, step_index};
use acorde_core::Pitch;

/// Normalized pairwise variability index (Low, Grabe & Nolan 2000) of a
/// sequence of durations, as music21 `nPVI`: pairs with a zero duration add
/// nothing but still count. `None` for fewer than two durations.
pub fn npvi(durations: &[f64]) -> Option<f64> {
    if durations.len() < 2 {
        return None;
    }
    let mut sum = 0.0;
    for pair in durations.windows(2) {
        let (previous, this) = (pair[0], pair[1]);
        if this > 0.0 && previous > 0.0 {
            sum += (this - previous).abs() / ((this + previous) / 2.0);
        }
    }
    Some(sum * 100.0 / (durations.len() - 1) as f64)
}

/// Melodic interval variability (Patel): 100 × the coefficient of variation
/// of the absolute semitone steps between consecutive pitches (MIDI or
/// pitch-space numbers). `None` below three pitches, and when every step is
/// zero, where music21 divides by zero.
pub fn melodic_interval_variability(pitches: &[f64]) -> Option<f64> {
    let steps: Vec<f64> = pitches
        .windows(2)
        .map(|p| (p[1] - p[0]).abs().trunc())
        .collect();
    if steps.len() < 2 {
        return None;
    }
    let n = steps.len() as f64;
    let mean = steps.iter().sum::<f64>() / n;
    if mean == 0.0 {
        return None;
    }
    let variance = steps.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / (n - 1.0);
    Some(100.0 * variance.sqrt() / mean)
}

/// Thomassen (1982) melodic accent of each note, as music21
/// `thomassenMelodicAccent` (after Huron and Royal): the first note gets 1,
/// the last note the accent of the last interval alone.
pub fn thomassen_melodic_accents(pitches: &[f64]) -> Vec<f64> {
    let mut accents = Vec::with_capacity(pitches.len());
    let mut carried = 1.0;
    for i in 0..pitches.len() {
        if i == 0 {
            accents.push(1.0);
            continue;
        }
        if i == pitches.len() - 1 {
            accents.push(carried);
            continue;
        }
        let (last, this, next) = (pitches[i - 1], pitches[i], pitches[i + 1]);
        let (this_accent, next_accent) = if last == this && this == next {
            (0.0, 0.0)
        } else if last != this && this == next {
            (1.0, 0.0)
        } else if last == this && this != next {
            (0.0, 1.0)
        } else if last < this && this > next {
            (0.83, 0.17)
        } else if last > this && this < next {
            (0.71, 0.29)
        } else if last < this && this < next {
            (0.33, 0.67)
        } else {
            (0.5, 0.5)
        };
        accents.push(this_accent * carried);
        carried = next_accent;
    }
    accents
}

/// Lowest and highest pitch (first of equals, by sounding pitch) and the
/// interval between them, as music21 `Ambitus.getPitchSpan`.
pub fn pitch_span(pitches: &[Pitch]) -> Option<(&Pitch, &Pitch, SpelledInterval)> {
    let key = |p: &Pitch| f64::from(p.to_midi_cents()) / 100.0;
    let mut low = pitches.first()?;
    let mut high = low;
    for pitch in pitches {
        if key(pitch) < key(low) {
            low = pitch;
        }
        if key(pitch) > key(high) {
            high = pitch;
        }
    }
    Some((low, high, SpelledInterval::between(low, high)))
}

/// Most pitches [`simplify_enharmonics`] will search; music21 tries every
/// combination of spellings.
pub const MAX_ENHARMONIC_PITCHES: usize = 20;

/// One letter up (`up`) or down, keeping the sounding pitch (music21
/// `getHigherEnharmonic` / `getLowerEnharmonic`).
fn enharmonic_neighbour(pitch: &Pitch, up: bool) -> Pitch {
    let step_number = step_index(&pitch.step) + if up { 1 } else { -1 };
    let step = crate::chord_identity::STEPS[step_number.rem_euclid(7) as usize].clone();
    let octave = i32::from(pitch.octave) + step_number.div_euclid(7);
    let mut result = Pitch::new(step, octave as i8);
    result.alter = (semitone(pitch) - semitone(&result)) as i8;
    result.microtone_cents = pitch.microtone_cents;
    result
}

/// music21's default spelling of a MIDI number (sharps, but E- and B-).
fn default_spelling(midi: i32, microtone_cents: i16) -> Pitch {
    const NAMES: [(usize, i8); 12] = [
        (0, 0),
        (0, 1),
        (1, 0),
        (2, -1),
        (2, 0),
        (3, 0),
        (3, 1),
        (4, 0),
        (4, 1),
        (5, 0),
        (6, -1),
        (6, 0),
    ];
    let (step, alter) = NAMES[midi.rem_euclid(12) as usize];
    let mut pitch = Pitch::new(
        crate::chord_identity::STEPS[step].clone(),
        (midi.div_euclid(12) - 1) as i8,
    );
    pitch.alter = alter;
    pitch.microtone_cents = microtone_cents;
    pitch
}

/// The pitch, then the respellings music21 `getAllCommonEnharmonics(1)`
/// returns, in its order.
fn common_spellings(pitch: &Pitch) -> Vec<Pitch> {
    let mut post: Vec<Pitch> = Vec::new();
    let name = pitch_name(pitch);
    if pitch.alter.abs() >= 2 || ["E#", "B#", "C-", "F-"].contains(&name.as_str()) {
        let simple = default_spelling(semitone(pitch), pitch.microtone_cents);
        if pitch_name(&simple) != name {
            post.push(simple);
        }
    }
    for up in [true, false] {
        let mut current = pitch.clone();
        loop {
            current = enharmonic_neighbour(&current, up);
            if current.alter.abs() > 1 || post.contains(&current) {
                break;
            }
            post.push(current.clone());
        }
    }
    let mut out = vec![pitch.clone()];
    out.extend(post);
    out
}

fn base40(pitch: &Pitch) -> Option<i32> {
    const BASE: [i32; 7] = [3, 9, 15, 20, 26, 32, 38];
    (-2..=2)
        .contains(&pitch.alter)
        .then(|| BASE[step_index(&pitch.step) as usize] + i32::from(pitch.alter))
}

fn base40_interval_is_augmented_or_diminished(diff: i32) -> (usize, usize) {
    const TABLE: [(i32, &str); 26] = [
        (0, "P1"),
        (1, "A1"),
        (4, "d2"),
        (5, "m2"),
        (6, "M2"),
        (7, "A2"),
        (10, "d3"),
        (11, "m3"),
        (12, "M3"),
        (13, "A3"),
        (16, "d4"),
        (17, "P4"),
        (18, "A4"),
        (22, "d5"),
        (23, "P5"),
        (24, "A5"),
        (27, "d6"),
        (28, "m6"),
        (29, "M6"),
        (30, "A6"),
        (33, "d7"),
        (34, "m7"),
        (35, "M7"),
        (36, "A7"),
        (39, "d8"),
        (40, "P8"),
    ];
    let name = TABLE
        .iter()
        .find(|(d, _)| *d == diff)
        .map_or("ddd", |(_, n)| n);
    (name.matches('A').count(), name.matches('d').count())
}

/// Respell a pitch sequence with music21's `EnharmonicSimplifier`
/// (`bestPitches`): fewest accidentals, fewest augmented and diminished
/// steps between neighbours and, with `chord_rules`
/// (`ChordEnharmonicScoreRules`), fewest mixed sharps and flats; the first
/// best combination wins. `None` above [`MAX_ENHARMONIC_PITCHES`] pitches or
/// for a pitch beyond double sharp or flat.
pub fn simplify_enharmonics(pitches: &[Pitch], chord_rules: bool) -> Option<Vec<Pitch>> {
    if pitches.is_empty() || pitches.len() > MAX_ENHARMONIC_PITCHES {
        return None;
    }
    let options: Vec<Vec<Pitch>> = pitches.iter().map(common_spellings).collect();
    let mut choice = vec![0usize; pitches.len()];
    let mut best: Option<(i32, Vec<usize>)> = None;
    loop {
        let spelled: Vec<&Pitch> = choice.iter().zip(&options).map(|(&c, o)| &o[c]).collect();
        let mut aug_dim = 0;
        for pair in spelled.windows(2) {
            let diff = (base40(pair[1])? - base40(pair[0])?).rem_euclid(40);
            let (a, d) = base40_interval_is_augmented_or_diminished(diff);
            aug_dim += a + d;
        }
        let (flats, sharps) = spelled.iter().fold((0, 0), |(f, s), p| {
            let n = i32::from(p.alter.unsigned_abs());
            if p.alter < 0 { (f + n, s) } else { (f, s + n) }
        });
        let mix = if chord_rules {
            flats.min(sharps) * 2
        } else {
            1
        };
        let score = (aug_dim as i32 + 1) * 2 + (flats + sharps + 1) * 4 + mix;
        if best.as_ref().is_none_or(|(b, _)| score < *b) {
            best = Some((score, choice.clone()));
        }
        // Advance like itertools.product: the last position varies fastest.
        let mut position = choice.len();
        loop {
            if position == 0 {
                let (_, choice) = best?;
                return Some(
                    choice
                        .iter()
                        .zip(options)
                        .map(|(&c, o)| o[c].clone())
                        .collect(),
                );
            }
            position -= 1;
            choice[position] += 1;
            if choice[position] < options[position].len() {
                break;
            }
            choice[position] = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music21_docstring_examples() {
        assert_eq!(npvi(&[1.0, 1.0, 1.0, 1.0]), Some(0.0));
        assert!((npvi(&[2.0, 1.0, 2.0, 1.0]).unwrap() - 66.666_666_666).abs() < 1e-6);
        let accents = thomassen_melodic_accents(&[60.0, 60.0, 60.0, 62.0, 64.0, 62.0, 62.0]);
        let rounded: Vec<f64> = accents
            .iter()
            .map(|a| (a * 10000.0).round() / 10000.0)
            .collect();
        assert_eq!(rounded, [1.0, 0.0, 0.0, 0.33, 0.5561, 0.17, 0.0]);
        assert_eq!(melodic_interval_variability(&[60.0, 62.0, 64.0]), Some(0.0));
    }

    #[test]
    fn distinct_transpositions_match_music21_docstring() {
        use crate::PitchClassSet;
        let augmented = PitchClassSet::from_pitch_classes([0, 4, 8]);
        assert_eq!(
            augmented.distinct_transpositions(),
            [vec![0, 4, 8], vec![1, 5, 9], vec![2, 6, 10], vec![3, 7, 11]]
        );
        let diminished = PitchClassSet::from_pitch_classes([0, 3, 6, 9]);
        assert_eq!(diminished.distinct_transpositions().len(), 3);
        assert_eq!(
            PitchClassSet::from_pitch_classes([0, 4, 7])
                .distinct_transpositions()
                .len(),
            12
        );
    }
}

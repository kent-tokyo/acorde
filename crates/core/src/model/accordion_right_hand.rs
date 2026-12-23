//! Right-hand additions to an accordion melody: chord tones under long notes and a
//! piano-keyboard fingering proposal.
use super::{
    arrange::{PositionedAccordionChord, accordion_pitch_class},
    notation::ChordSymbol,
    pitch::Pitch,
    score::Score,
    standard_bass_patterns::spell,
};

/// Notes this long (in quarter notes) or longer are filled with chord tones.
const LONG_BEATS: f64 = 2.0;
/// The lowest pitch added to the right hand (F3).
const LOWEST: u8 = 53;

fn pitch_classes(chord: &ChordSymbol) -> Vec<u8> {
    let Some(root) = accordion_pitch_class(&chord.root) else {
        return vec![];
    };
    let intervals: &[u8] = match chord.kind.as_str() {
        "major" | "major-add9" => &[4, 7, 0],
        "minor" | "minor-add9" => &[3, 7, 0],
        "diminished" => &[3, 6, 0],
        "augmented" => &[4, 8, 0],
        "dominant" | "dominant-ninth" => &[4, 10, 7, 0],
        "major-seventh" | "major-ninth" => &[4, 11, 7, 0],
        "minor-seventh" | "minor-ninth" => &[3, 10, 7, 0],
        "half-diminished" => &[3, 10, 6, 0],
        "diminished-seventh" => &[3, 9, 6, 0],
        "major-sixth" => &[4, 9, 7, 0],
        "minor-sixth" => &[3, 9, 7, 0],
        _ => return vec![],
    };
    intervals.iter().map(|i| (root + i) % 12).collect()
}

/// Add up to two chord tones below each long, untied single note of the melody staff,
/// within an octave of it. Returns the number of notes filled.
pub(super) fn fill_right_hand_chords(
    score: &mut Score,
    chords: &[PositionedAccordionChord],
) -> usize {
    let Some(staff) = score.parts.first_mut().and_then(|p| p.staves.first_mut()) else {
        return 0;
    };
    let mut filled = 0;
    for (index, measure) in staff.measures.iter_mut().enumerate() {
        let mut beats = 0.0;
        for note in measure.voices.first_mut().into_iter().flatten() {
            let start = beats;
            beats += note.beats();
            if note.is_rest
                || note.is_grace
                || note.is_cue
                || note.tie_start
                || note.tie_end
                || note.pitches.len() != 1
                || note.beats() < LONG_BEATS - 1e-9
            {
                continue;
            }
            let Some(chord) = chords
                .iter()
                .filter(|c| (c.measure_index, c.offset_beats) <= (index, start + 1e-9))
                .max_by(|a, b| {
                    (a.measure_index, a.offset_beats)
                        .partial_cmp(&(b.measure_index, b.offset_beats))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
            else {
                continue;
            };
            let Ok(melody) = u8::try_from(note.pitches[0].to_midi()) else {
                continue;
            };
            let classes = pitch_classes(&chord.chord);
            // The most telling tones come first; the melody's own class is not doubled.
            let mut added: Vec<u8> = classes
                .iter()
                .filter(|&&class| class != melody % 12)
                .filter_map(|&class| {
                    let below = (melody + 12 - class) % 12;
                    let midi = melody.checked_sub(if below < 3 { below + 12 } else { below })?;
                    (midi >= LOWEST && melody - midi <= 12).then_some(midi)
                })
                .take(2)
                .collect();
            if added.is_empty() {
                continue;
            }
            added.sort_unstable();
            let top = note.pitches[0].clone();
            note.pitches = added.iter().map(|&m| spell(m, &chord.chord)).collect();
            note.pitches.push(top);
            filled += 1;
        }
    }
    filled
}

fn is_black(midi: u8) -> bool {
    matches!(midi % 12, 1 | 3 | 6 | 8 | 10)
}

/// How awkward it is to play `to` with finger `b` after `from` with finger `a`.
fn step_cost(from: u8, a: u8, to: u8, b: u8) -> u32 {
    let interval = i32::from(to) - i32::from(from);
    let mut cost = if is_black(to) && (b == 1 || b == 5) {
        3
    } else {
        0
    };
    cost += u32::from(b == 4 || b == 5);
    cost + if interval == 0 {
        if a == b { 0 } else { 3 }
    } else if a == b {
        8
    } else if (interval > 0 && b == 1 && (a == 2 || a == 3) && interval <= 5)
        || (interval < 0 && a == 1 && (b == 3 || b == 4) && interval >= -5)
    {
        // The thumb passes under, or fingers cross over it: easiest by step.
        3 + interval.unsigned_abs()
    } else {
        // Fingers in their natural order: the interval measured from the lower finger.
        let span = (i32::from(b) - i32::from(a)) * 2;
        let reach = if span > 0 { interval } else { -interval };
        let (low, high) = (a.min(b), a.max(b));
        let (min, max) = match (low, high) {
            (1, 2) => (1, 7),
            (1, 3) => (3, 8),
            (1, 4) => (5, 10),
            (1, 5) => (7, 12),
            (2, 3) => (1, 4),
            (2, 4) => (3, 6),
            (2, 5) => (4, 8),
            (3, 4) | (4, 5) => (1, 2),
            _ => (3, 5),
        };
        let excess = (min - reach).max(reach - max).max(0);
        (4 * excess + (reach - span.abs()).abs()).unsigned_abs()
    }
}

/// The cheapest fingers (1 = thumb) for a run of pitches.
fn finger_run(pitches: &[u8]) -> Vec<u8> {
    let mut cost = [0u32; 5];
    for (finger, value) in cost.iter_mut().enumerate() {
        let black_edge = is_black(pitches[0]) && (finger == 0 || finger == 4);
        *value = if black_edge { 3 } else { 0 };
    }
    let mut back = vec![[0usize; 5]; pitches.len()];
    for (index, pair) in pitches.windows(2).enumerate() {
        let mut next = [u32::MAX; 5];
        for (b, value) in next.iter_mut().enumerate() {
            for (a, previous) in cost.iter().enumerate() {
                let total =
                    previous.saturating_add(step_cost(pair[0], a as u8 + 1, pair[1], b as u8 + 1));
                if total < *value {
                    *value = total;
                    back[index + 1][b] = a;
                }
            }
        }
        cost = next;
    }
    let mut finger = (0..5).min_by_key(|&f| cost[f]).unwrap_or(0);
    let mut fingers = vec![0; pitches.len()];
    for index in (0..pitches.len()).rev() {
        fingers[index] = finger as u8 + 1;
        finger = back[index][finger];
    }
    fingers
}

/// Write a piano-keyboard fingering on the top note line of the melody staff. A rest of a
/// beat or more lets the hand move freely. Tied continuations get no number.
pub(super) fn write_right_hand_fingering(score: &mut Score) {
    let Some(staff) = score.parts.first_mut().and_then(|p| p.staves.first_mut()) else {
        return;
    };
    let mut runs: Vec<Vec<(usize, usize, u8)>> = vec![vec![]];
    for (measure_index, measure) in staff.measures.iter().enumerate() {
        for (note_index, note) in measure.voices.first().into_iter().flatten().enumerate() {
            if note.is_rest {
                if note.beats() >= 1.0 {
                    runs.push(vec![]);
                }
                continue;
            }
            if note.is_grace || note.tie_end {
                continue;
            }
            if let (Some(top), Some(run)) = (
                note.pitches
                    .iter()
                    .filter_map(|pitch| u8::try_from(Pitch::to_midi(pitch)).ok())
                    .max(),
                runs.last_mut(),
            ) {
                run.push((measure_index, note_index, top));
            }
        }
    }
    for run in runs.iter().filter(|run| !run.is_empty()) {
        let pitches: Vec<u8> = run.iter().map(|&(_, _, midi)| midi).collect();
        for (&(measure, note, _), finger) in run.iter().zip(finger_run(&pitches)) {
            if let Some(note) = staff
                .measures
                .get_mut(measure)
                .and_then(|m| m.voices.first_mut())
                .and_then(|v| v.get_mut(note))
            {
                note.fingering = Some(finger);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::finger_run;

    #[test]
    fn scales_and_arpeggios_use_the_usual_fingers() {
        // C major, one octave up: thumb passes under after the third finger.
        assert_eq!(
            finger_run(&[60, 62, 64, 65, 67, 69, 71, 72]),
            [1, 2, 3, 1, 2, 3, 4, 5]
        );
        assert_eq!(finger_run(&[60, 64, 67, 72]), [1, 2, 3, 5]);
    }
}

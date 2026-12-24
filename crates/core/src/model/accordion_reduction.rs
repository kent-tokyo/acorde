//! A piano, song or ensemble score as an accordion needs it: the melody on one staff, and
//! the chords that all of its notes sound.
use super::{
    arrange::PositionedAccordionChord,
    notation::{Clef, KeySignature},
    pitch::Pitch,
    score::{Score, Staff, transpose_checked},
};

/// Chord kinds looked for, with their intervals above the root.
const KINDS: [(&str, &[u8]); 4] = [
    ("major", &[0, 4, 7]),
    ("minor", &[0, 3, 7]),
    ("dominant", &[0, 4, 7, 10]),
    ("diminished", &[0, 3, 6]),
];
const MAX_MEASURES: usize = 2048;
const MAX_SOUNDS: usize = 100_000;

fn is_percussion(staff: &Staff, midi_channel: u8) -> bool {
    midi_channel == 9 || staff.clef == Clef::Percussion
}

/// The first voice of one staff as a score of its own, at concert pitch.
pub(super) fn melody_staff(score: &Score, part: usize, staff: usize) -> Result<Score, String> {
    let source = score.parts.get(part).ok_or("the score has no such part")?;
    let chosen = source
        .staves
        .get(staff)
        .ok_or("the part has no such staff")?;
    let mut line = chosen.clone();
    for measure in &mut line.measures {
        for voice in measure.voices.iter_mut().skip(1) {
            voice.clear();
        }
    }
    // Bar marks such as tempo and repeats may be written only on the top staff.
    if let Some(top) = score.parts.first().and_then(|p| p.staves.first()) {
        for (measure, first) in line.measures.iter_mut().zip(&top.measures) {
            measure.time_sig = measure.time_sig.take().or_else(|| first.time_sig.clone());
            measure.tempo = measure.tempo.or(first.tempo);
        }
    }
    let transposition = line.transpose_semitones;
    line.transpose_semitones = 0;
    let mut melody = score.clone();
    let mut only = source.clone();
    only.staves = vec![line];
    melody.parts = vec![only];
    melody.part_groups.clear();
    melody.views.clear();
    // Slurs and lines stay only where both ends are still on the melody.
    melody.spanners.retain_mut(|spanner| {
        [&mut spanner.start, &mut spanner.end]
            .into_iter()
            .all(|end| {
                let kept = end.part == part && end.staff == staff && end.voice == 0;
                if kept {
                    (end.part, end.staff) = (0, 0);
                }
                kept
            })
    });
    if transposition == 0 {
        return Ok(melody);
    }
    transpose_checked(&melody, transposition).map_err(|e| e.to_string())
}

struct Sound {
    start: f64,
    end: f64,
    pitch: Pitch,
    midi: i32,
}

/// Every pitched note of the score, timed in quarter notes from its start.
fn sounds(score: &Score, bar_starts: &[f64]) -> Vec<Sound> {
    let mut sounds = Vec::new();
    for part in &score.parts {
        for staff in &part.staves {
            if is_percussion(staff, part.midi_channel) {
                continue;
            }
            for (measure, bar) in staff.measures.iter().enumerate() {
                let Some(&bar_start) = bar_starts.get(measure) else {
                    break;
                };
                for voice in &bar.voices {
                    let mut at = bar_start;
                    for note in voice {
                        if note.is_grace || note.is_cue {
                            continue;
                        }
                        let beats = note.beats();
                        if !note.is_rest {
                            for pitch in &note.pitches {
                                if sounds.len() == MAX_SOUNDS {
                                    return sounds;
                                }
                                sounds.push(Sound {
                                    start: at,
                                    end: at + beats,
                                    pitch: pitch.clone(),
                                    midi: i32::from(pitch.to_midi())
                                        + i32::from(staff.transpose_semitones),
                                });
                            }
                        }
                        at += beats;
                    }
                }
            }
        }
    }
    sounds
}

/// The length of one beat, the shortest time a chord is assumed to last.
fn beat(numerator: u8, denominator: u8) -> f64 {
    if denominator == 8 && numerator >= 6 && numerator.is_multiple_of(3) {
        1.5
    } else {
        4.0 / f64::from(denominator.max(1))
    }
}

fn root_name(pc: u8, window: &[&Sound], key: &KeySignature) -> String {
    // Spell the root as the score does when the score sounds it.
    if let Some(sound) = window
        .iter()
        .find(|s| s.pitch.to_midi().rem_euclid(12) == i32::from(pc).try_into().unwrap_or(0))
        && sound.pitch.alter.abs() <= 1
    {
        let accidental = match sound.pitch.alter {
            1 => "#",
            -1 => "b",
            _ => "",
        };
        return format!("{}{accidental}", sound.pitch.step.to_char());
    }
    const SHARPS: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    const FLATS: [&str; 12] = [
        "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
    ];
    let names = if key.fifths < 0 { FLATS } else { SHARPS };
    names[usize::from(pc % 12)].into()
}

const CHOICES: usize = 12 * KINDS.len();
/// What a change of chord must gain, per quarter note of the beat it starts on: little at a
/// bar line, more in the middle of a bar, most elsewhere.
const CHANGE_AT_BAR: f64 = 0.2;
const CHANGE_AT_HALF_BAR: f64 = 0.4;
const CHANGE_ELSEWHERE: f64 = 0.6;

/// How well each root and kind explains the notes sounding between `from` and `to`.
fn chord_scores(window: &[&Sound], from: f64, to: f64) -> [f64; CHOICES] {
    let mut weight = [0.0_f64; 12];
    let mut lowest: Option<&Sound> = None;
    for sound in window {
        let mut held = sound.end.min(to) - sound.start.max(from);
        // What sounds as the beat starts counts for more than what passes by.
        if sound.start <= from + 1e-9 {
            held *= 1.5;
        }
        weight[sound.midi.rem_euclid(12) as usize] += held;
        if lowest.is_none_or(|low| sound.midi < low.midi) {
            lowest = Some(sound);
        }
    }
    let total: f64 = weight.iter().sum();
    let mut scores = [0.0; CHOICES];
    let Some(bass) = lowest.map(|low| low.midi.rem_euclid(12) as usize) else {
        return scores;
    };
    // Scaled so that a beat counts by its length, however many notes sound in it.
    let scale = (to - from) / total.max(1e-9);
    for (choice, score) in scores.iter_mut().enumerate() {
        let (root, (kind, intervals)) = (choice / KINDS.len(), KINDS[choice % KINDS.len()]);
        let tone = |interval: &u8| weight[(root + usize::from(*interval)) % 12];
        let inside: f64 = intervals.iter().map(tone).sum();
        let missing = intervals.iter().filter(|i| tone(i) <= 0.0).count();
        let mut value =
            inside - (total - inside) - 0.15 * total * missing as f64 + 0.25 * weight[root];
        if root == bass {
            value += 0.3 * total;
        }
        // A seventh chord needs its seventh.
        if kind == "dominant" && tone(&10) <= 0.0 {
            value -= total;
        }
        *score = value * scale;
    }
    scores
}

struct Beat {
    measure: usize,
    offset: f64,
    scores: [f64; CHOICES],
    change_cost: f64,
}

/// The chords that explain all the beats best, counting a cost for each change.
fn progression(beats: &[Beat]) -> Vec<usize> {
    let mut totals = [0.0; CHOICES];
    let mut back: Vec<[usize; CHOICES]> = Vec::with_capacity(beats.len());
    for beat in beats {
        let mut best = 0;
        for choice in 1..CHOICES {
            if totals[choice] > totals[best] {
                best = choice;
            }
        }
        let change = totals[best] - beat.change_cost;
        let mut from = [0; CHOICES];
        let mut next = [0.0; CHOICES];
        for choice in 0..CHOICES {
            let (before, value) = if totals[choice] >= change {
                (choice, totals[choice])
            } else {
                (best, change)
            };
            from[choice] = before;
            next[choice] = value + beat.scores[choice];
        }
        back.push(from);
        totals = next;
    }
    let mut choice = 0;
    for other in 1..CHOICES {
        if totals[other] > totals[choice] {
            choice = other;
        }
    }
    let mut path = vec![0; beats.len()];
    for (index, from) in back.iter().enumerate().rev() {
        path[index] = choice;
        choice = from[choice];
    }
    path
}

/// The chords the whole score sounds, one for each change. Empty when nothing sounds.
pub(super) fn sounding_chords(score: &Score) -> Vec<PositionedAccordionChord> {
    let Some(top) = score.parts.first().and_then(|p| p.staves.first()) else {
        return vec![];
    };
    let count = top.measures.len().min(MAX_MEASURES);
    let mut bar_starts = Vec::with_capacity(count);
    let mut at = 0.0;
    for measure in 0..count {
        bar_starts.push(at);
        at += score.playback_measure_beats(measure);
    }
    let mut all = sounds(score, &bar_starts);
    all.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut beats = Vec::new();
    // For each beat, what sounds in it and the key, to spell its root.
    let mut heard: Vec<(Vec<&Sound>, KeySignature)> = Vec::new();
    let mut key = score.settings.key_signature.clone();
    // Notes that have started and may still sound.
    let mut sounding: Vec<&Sound> = Vec::new();
    let mut next = 0;
    for (measure, &bar_start) in bar_starts.iter().enumerate() {
        if let Some(changed) = top.measures[measure].key_sig.as_ref() {
            key = changed.clone();
        }
        let meter = top.meter_at(measure, &score.settings.time_signature);
        let bar = score.playback_measure_beats(measure);
        let step = beat(meter.numerator, meter.denominator);
        let mut offset = 0.0;
        while offset < bar - 1e-9 {
            let length = step.min(bar - offset);
            let from = bar_start + offset;
            let to = from + length;
            while next < all.len() && all[next].start < to - 1e-9 {
                sounding.push(&all[next]);
                next += 1;
            }
            sounding.retain(|s| s.end > from + 1e-9);
            // Silent beats keep the chord before them.
            if !sounding.is_empty() {
                let cost = if offset < 1e-9 {
                    CHANGE_AT_BAR
                } else if (offset - bar / 2.0).abs() < 1e-9 {
                    CHANGE_AT_HALF_BAR
                } else {
                    CHANGE_ELSEWHERE
                };
                beats.push(Beat {
                    measure,
                    offset,
                    scores: chord_scores(&sounding, from, to),
                    change_cost: cost * length,
                });
                heard.push((sounding.clone(), key.clone()));
            }
            offset += step;
        }
    }
    let mut chords = Vec::new();
    let mut previous = None;
    for ((beat, choice), (window, key)) in beats.iter().zip(progression(&beats)).zip(&heard) {
        if previous == Some(choice) {
            continue;
        }
        previous = Some(choice);
        let chord = super::notation::ChordSymbol {
            root: root_name((choice / KINDS.len()) as u8, window, key),
            kind: KINDS[choice % KINDS.len()].0.into(),
            ..Default::default()
        };
        chords.push(PositionedAccordionChord {
            measure_index: beat.measure,
            offset_beats: beat.offset,
            chord,
        });
    }
    chords
}

/// Move what the right hand cannot reach by octaves: the whole melody when one shift is
/// enough, else note by note. Returns the bars changed and by how much (the largest move).
pub(super) fn fit_range(score: &mut Score, lowest: u8, highest: u8) -> Vec<(usize, i8)> {
    let (lowest, highest) = (i16::from(lowest), i16::from(highest));
    let Some(staff) = score.parts.first_mut().and_then(|p| p.staves.first_mut()) else {
        return vec![];
    };
    let pitches = || {
        staff
            .measures
            .iter()
            .flat_map(|m| m.voices.iter().flatten())
            .filter(|n| !n.is_rest)
            .flat_map(|n| &n.pitches)
            .map(Pitch::to_midi)
    };
    let (Some(bottom), Some(top)) = (pitches().min(), pitches().max()) else {
        return vec![];
    };
    if bottom >= lowest && top <= highest {
        return vec![];
    }
    // The smallest whole-melody shift that brings everything in.
    let whole = [1_i16, -1, 2, -2, 3, -3]
        .into_iter()
        .map(|octaves| octaves * 12)
        .find(|shift| bottom + shift >= lowest && top + shift <= highest);
    let mut moved = Vec::new();
    for (index, measure) in staff.measures.iter_mut().enumerate() {
        let mut largest = 0_i16;
        for pitch in measure
            .voices
            .iter_mut()
            .flatten()
            .filter(|n| !n.is_rest)
            .flat_map(|n| &mut n.pitches)
        {
            let midi = pitch.to_midi();
            let shift = whole.unwrap_or_else(|| {
                if midi < lowest {
                    (lowest - midi + 11) / 12 * 12
                } else if midi > highest {
                    -((midi - highest + 11) / 12 * 12)
                } else {
                    0
                }
            });
            pitch.octave += (shift / 12) as i8;
            if shift.abs() > largest.abs() {
                largest = shift;
            }
        }
        if largest != 0 {
            moved.push((index, largest as i8));
        }
    }
    moved
}

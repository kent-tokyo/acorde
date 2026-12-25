//! A piano, song or ensemble score as an accordion needs it: the melody on one staff, and
//! the chords that all of its notes sound.
use super::{
    arrange::PositionedAccordionChord,
    duration::Duration,
    notation::{Clef, KeySignature},
    pitch::Pitch,
    score::{Note, Score, Staff, transpose_checked},
    standard_bass_templates::BassLine,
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

fn concert(pitch: &Pitch, transposition: i8, flats: bool) -> Pitch {
    if transposition == 0 {
        return pitch.clone();
    }
    let midi = (pitch.to_midi() + i16::from(transposition)).clamp(0, 127);
    Pitch::from_midi(midi as u8, flats)
}

/// Fill each bar in which the melody staff only rests with the highest line another staff
/// plays there. Returns the bars filled and the staff each came from.
pub(super) fn hand_over(
    melody: &mut Score,
    score: &Score,
    part: usize,
    staff: usize,
) -> Vec<(usize, usize, usize)> {
    let flats = score.settings.key_signature.fifths < 0;
    let Some(line) = melody.parts.first_mut().and_then(|p| p.staves.first_mut()) else {
        return vec![];
    };
    let mut handed = Vec::new();
    for (index, bar) in line.measures.iter_mut().enumerate() {
        if bar.voices[0].iter().any(|note| !note.is_rest) {
            continue;
        }
        // The shorter of the score's bar and the rests written here: a pickup may hold a
        // whole rest, and another staff may be written longer than this one.
        let rested: f64 = bar.voices[0].iter().map(Note::beats).sum();
        let mut length = score.playback_measure_beats(index);
        if rested > 0.0 {
            length = length.min(rested);
        }
        let donor = score
            .parts
            .iter()
            .enumerate()
            .flat_map(|(p, other)| {
                other
                    .staves
                    .iter()
                    .enumerate()
                    .map(move |(s, st)| (p, s, other.midi_channel, st))
            })
            .filter(|&(p, s, channel, st)| (p, s) != (part, staff) && !is_percussion(st, channel))
            .filter_map(|(p, s, _, st)| {
                let voice = &st.measures.get(index)?.voices[0];
                let filled: f64 = voice
                    .iter()
                    .filter(|n| !n.is_grace && !n.is_cue)
                    .map(Note::beats)
                    .sum();
                let tops: Vec<f64> = voice
                    .iter()
                    .filter(|n| !n.is_rest && !n.is_cue)
                    .filter_map(|n| n.pitches.iter().map(Pitch::to_midi).max())
                    .map(|midi| f64::from(midi) + f64::from(st.transpose_semitones))
                    .collect();
                if tops.is_empty() || filled > length + 1e-6 {
                    return None;
                }
                let height = tops.iter().sum::<f64>() / tops.len() as f64;
                Some((height, p, s, voice, st.transpose_semitones))
            })
            .max_by(|a, b| {
                a.0.total_cmp(&b.0)
                    .then_with(|| (b.1, b.2).cmp(&(a.1, a.2)))
            });
        let Some((_, p, s, voice, transposition)) = donor else {
            continue;
        };
        bar.voices[0] = voice.clone();
        for note in &mut bar.voices[0] {
            for pitch in &mut note.pitches {
                *pitch = concert(pitch, transposition, flats);
            }
        }
        // Another staff may hold less than the bar: rest for what remains.
        pad(&mut bar.voices[0], length);
        bar.multi_rest_count = None;
        handed.push((index, p, s));
    }
    let bars: Vec<usize> = handed.iter().map(|&(bar, ..)| bar).collect();
    drop_spanners(melody, &bars);
    handed
}

/// Add under each melody note up to `most` notes that other lines strike with it, within an
/// octave of its top note and not below `lowest`. Short and tied notes stay single.
pub(super) fn thicken(melody: &mut Score, score: &Score, most: u8, lowest: u8) {
    let flats = score.settings.key_signature.fifths < 0;
    let mut bar_starts = Vec::new();
    let mut at = 0.0;
    let Some(line) = melody.parts.first_mut().and_then(|p| p.staves.first_mut()) else {
        return;
    };
    for measure in 0..line.measures.len().min(MAX_MEASURES) {
        bar_starts.push(at);
        at += score.playback_measure_beats(measure);
    }
    let mut all = sounds(score, &bar_starts);
    all.sort_by(|a, b| a.start.total_cmp(&b.start));
    for (measure, &bar_start) in line.measures.iter_mut().zip(&bar_starts) {
        let mut at = bar_start;
        // A moving second voice already fills the hand.
        if !measure.voices[1].is_empty() {
            continue;
        }
        for note in &mut measure.voices[0] {
            if note.is_grace || note.is_cue {
                continue;
            }
            let beats = note.beats();
            let onset = at;
            at += beats;
            if note.is_rest || note.tie_start || note.tie_end || beats < 0.5 - 1e-9 {
                continue;
            }
            let midis = note.pitches.iter().map(|p| i32::from(p.to_midi()));
            let (Some(top), Some(bottom)) = (midis.clone().max(), midis.min()) else {
                continue;
            };
            let first = all.partition_point(|s| s.start < onset - 1e-6);
            let mut under: Vec<&Sound> = all[first..]
                .iter()
                .take_while(|s| s.start < onset + 1e-6)
                .filter(|s| s.midi < bottom && s.midi >= top - 12 && s.midi >= i32::from(lowest))
                .collect();
            under.sort_by_key(|s| -s.midi);
            let mut classes: Vec<i32> = note
                .pitches
                .iter()
                .map(|p| i32::from(p.to_midi()) % 12)
                .collect();
            let mut added = 0;
            for sound in under {
                if added == most {
                    break;
                }
                if classes.contains(&(sound.midi % 12)) {
                    continue;
                }
                classes.push(sound.midi % 12);
                let transposition = (sound.midi - i32::from(sound.pitch.to_midi())) as i8;
                note.pitches
                    .push(concert(&sound.pitch, transposition, flats));
                added += 1;
            }
            note.pitches.sort_by_key(Pitch::to_midi);
        }
    }
}

/// Where the lowest sounding line of the score strikes a note, bar by bar.
pub(super) fn bass_attacks(score: &Score) -> BassLine {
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
    let mut bars = vec![Vec::new(); count];
    let mut sounding: Vec<&Sound> = Vec::new();
    let mut next = 0;
    while next < all.len() {
        let now = all[next].start;
        sounding.retain(|s| s.end > now + 1e-6);
        while next < all.len() && all[next].start <= now + 1e-6 {
            sounding.push(&all[next]);
            next += 1;
        }
        let Some(low) = sounding.iter().min_by_key(|s| s.midi) else {
            continue;
        };
        if low.start < now - 1e-6 {
            continue;
        }
        let measure = bar_starts.partition_point(|&start| start <= now + 1e-6) - 1;
        // Ticks of 1/64 quarter; buttons are not struck faster than a sixteenth apart.
        let tick = ((now - bar_starts[measure]) * 64.0).round() as u32;
        // A bass struck again and again is played once in a bar, leaving the other beats to
        // the chord button.
        let class = low.midi.rem_euclid(12) as u8;
        if tick.is_multiple_of(16) && bars[measure].last().is_none_or(|&(_, last)| last != class) {
            bars[measure].push((tick, class));
        }
    }
    bars
}

/// The first other staff line that moves while the melody holds, written as a second voice
/// of the right hand: folded under the held note within an octave, or, when it lies above
/// the note and cannot be folded, taking the melody with the held note below it.
pub(super) fn add_moving_voice(
    melody: &mut Score,
    score: &Score,
    part: usize,
    staff: usize,
    (lowest, highest): (u8, u8),
) -> Vec<usize> {
    let flats = score.settings.key_signature.fifths < 0;
    let Some(line) = melody.parts.first_mut().and_then(|p| p.staves.first_mut()) else {
        return vec![];
    };
    let mut changed = Vec::new();
    for (index, bar) in line.measures.iter_mut().enumerate() {
        let mut held = bar.voices[0].iter().filter(|n| !n.is_rest && !n.is_grace);
        let (Some(note), None) = (held.next(), held.next()) else {
            continue;
        };
        if bar.voices.iter().skip(1).any(|voice| !voice.is_empty()) {
            continue;
        }
        let length: f64 = bar.voices[0].iter().map(Note::beats).sum();
        let pitches = note.pitches.iter().map(Pitch::to_midi);
        let (Some(top), Some(bottom)) = (pitches.clone().max(), pitches.min()) else {
            continue;
        };
        let Some((mut moving, transposition)) = other_lines(score, index, (part, staff), length)
            .max_by_key(|(voice, t)| {
                let attacks = voice.iter().filter(|n| !n.is_rest && !n.tie_end).count();
                let height: i16 = voice
                    .iter()
                    .flat_map(|n| n.pitches.iter().map(Pitch::to_midi))
                    .max()
                    .unwrap_or(0);
                (attacks, height + i16::from(*t))
            })
        else {
            continue;
        };
        if moving.iter().filter(|n| !n.is_rest && !n.tie_end).count() < 3 {
            continue;
        }
        for note in &mut moving {
            for pitch in &mut note.pitches {
                *pitch = concert(pitch, transposition, flats);
            }
            // One line: the top of a double stop.
            if let Some(top) = note.pitches.iter().max_by_key(|p| p.to_midi()).cloned() {
                note.pitches = vec![top];
            }
        }
        pad(&mut moving, length);
        let range = || {
            moving
                .iter()
                .flat_map(|n| n.pitches.iter().map(Pitch::to_midi))
        };
        let (Some(low), Some(high)) = (range().min(), range().max()) else {
            continue;
        };
        // Octave shift that puts the whole line under the held note, within its reach.
        let under = [0_i16, -12, 12, -24, 24].into_iter().find(|shift| {
            high + shift < top && low + shift >= top - 12 && low + shift >= i16::from(lowest)
        });
        if let Some(shift) = under {
            for pitch in moving.iter_mut().flat_map(|n| &mut n.pitches) {
                pitch.octave += (shift / 12) as i8;
            }
            bar.voices[1] = moving;
        } else if low > top && high - bottom <= 12 && high <= i16::from(highest) {
            bar.voices[1] = std::mem::replace(&mut bar.voices[0], moving);
        } else {
            continue;
        }
        changed.push(index);
    }
    drop_spanners(melody, &changed);
    changed
}

/// The first voice of every other pitched staff that fits in `length` of one bar.
fn other_lines<'a>(
    score: &'a Score,
    measure: usize,
    melody: (usize, usize),
    length: f64,
) -> impl Iterator<Item = (Vec<Note>, i8)> + 'a {
    score
        .parts
        .iter()
        .enumerate()
        .flat_map(|(p, part)| {
            part.staves
                .iter()
                .enumerate()
                .map(move |(s, st)| (p, s, part.midi_channel, st))
        })
        .filter(move |&(p, s, channel, st)| (p, s) != melody && !is_percussion(st, channel))
        .filter_map(move |(_, _, _, st)| {
            let voice = &st.measures.get(measure)?.voices[0];
            let filled: f64 = voice
                .iter()
                .filter(|n| !n.is_grace && !n.is_cue)
                .map(Note::beats)
                .sum();
            (filled <= length + 1e-6).then(|| {
                let notes = voice
                    .iter()
                    .filter(|n| !n.is_grace && !n.is_cue)
                    .cloned()
                    .collect();
                (notes, st.transpose_semitones)
            })
        })
}

/// Rest for what a voice leaves of its bar.
fn pad(voice: &mut Vec<Note>, length: f64) {
    let mut left = length - voice.iter().map(Note::beats).sum::<f64>();
    for value in [4.0, 2.0, 1.0, 0.5, 0.25, 0.125, 0.0625] {
        while left > value - 1e-9 {
            voice.push(Note::rest(Duration::whole_filling_beats(value)));
            left -= value;
        }
    }
}

/// Where the melody rests within a bar, play what another staff has wholly inside that
/// rest. Returns the bars filled.
pub(super) fn fill_rests(
    melody: &mut Score,
    score: &Score,
    part: usize,
    staff: usize,
) -> Vec<usize> {
    let flats = score.settings.key_signature.fifths < 0;
    let Some(line) = melody.parts.first_mut().and_then(|p| p.staves.first_mut()) else {
        return vec![];
    };
    let mut filled = Vec::new();
    for (index, bar) in line.measures.iter_mut().enumerate() {
        let voice = &bar.voices[0];
        if voice.iter().all(|n| n.is_rest) || voice.iter().any(|n| n.tuplet.is_some()) {
            continue;
        }
        let length: f64 = voice.iter().map(Note::beats).sum();
        // Runs of rests: first and past-last note index, and their time span.
        let mut runs = Vec::new();
        let (mut at, mut i) = (0.0, 0);
        while i < voice.len() {
            if !voice[i].is_rest {
                at += voice[i].beats();
                i += 1;
                continue;
            }
            let (first, from) = (i, at);
            while i < voice.len() && voice[i].is_rest {
                at += voice[i].beats();
                i += 1;
            }
            runs.push((first, i, from, at));
        }
        // Where the hand already is in this bar.
        let here: Vec<i32> = voice
            .iter()
            .filter(|n| !n.is_rest)
            .filter_map(|n| n.pitches.iter().map(Pitch::to_midi).max())
            .map(i32::from)
            .collect();
        let here = here.iter().sum::<i32>() / i32::try_from(here.len().max(1)).unwrap_or(1);
        let mut any = false;
        // Last run first, so the earlier indices stay valid.
        for &(first, past, from, to) in runs.iter().rev() {
            let best = other_lines(score, index, (part, staff), length)
                .filter_map(|(notes, transposition)| {
                    let mut inside = Vec::new();
                    let mut at = 0.0;
                    for note in notes {
                        let end = at + note.beats();
                        if at >= from - 1e-6 && end <= to + 1e-6 {
                            if note.tuplet.is_some() {
                                return None;
                            }
                            inside.push((at, note));
                        }
                        at = end;
                    }
                    let tops: Vec<i16> = inside
                        .iter()
                        .filter_map(|(_, n)| n.pitches.iter().map(Pitch::to_midi).max())
                        .collect();
                    let height = tops.iter().map(|&m| i32::from(m)).sum::<i32>()
                        / i32::try_from(tops.len().max(1)).unwrap_or(1)
                        + i32::from(transposition);
                    (!tops.is_empty()).then_some((tops.len(), height, inside, transposition))
                })
                .max_by_key(|(count, height, ..)| (*count, *height));
            let Some((_, height, inside, transposition)) = best else {
                continue;
            };
            // The octave nearest the melody, so that the hand does not leap for it.
            let octaves = (f64::from(here - height) / 12.0).round() as i8;
            let mut run = Vec::new();
            for (start, mut note) in inside {
                pad(&mut run, start - from);
                for pitch in &mut note.pitches {
                    *pitch = concert(pitch, transposition, flats);
                    pitch.octave += octaves;
                }
                // What is tied or slurred from outside the rest starts afresh.
                note.tie_start = false;
                note.tie_end = false;
                note.slur_start = false;
                note.slur_end = false;
                run.push(note);
            }
            pad(&mut run, to - from);
            bar.voices[0].splice(first..past, run);
            any = true;
        }
        if any {
            filled.push(index);
        }
    }
    drop_spanners(melody, &filled);
    filled
}

/// Slurs and lines address notes by position, so those of rewritten bars are dropped.
fn drop_spanners(melody: &mut Score, bars: &[usize]) {
    melody.spanners.retain(|spanner| {
        !bars
            .iter()
            .any(|&bar| (spanner.start.measure..=spanner.end.measure).contains(&bar))
    });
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
    let mut heard: Vec<(Vec<&Sound>, KeySignature, f64)> = Vec::new();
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
                heard.push((sounding.clone(), key.clone(), from));
            }
            offset += step;
        }
    }
    let mut chords = Vec::new();
    let mut previous = None;
    for ((beat, choice), (window, key, from)) in beats.iter().zip(progression(&beats)).zip(&heard) {
        if previous == Some(choice) {
            continue;
        }
        previous = Some(choice);
        let root = (choice / KINDS.len()) as u8;
        let (kind, intervals) = KINDS[choice % KINDS.len()];
        // An inversion keeps its bass: the lowest note sounding as the chord starts.
        let bass = window
            .iter()
            .filter(|s| s.start <= *from + 1e-6)
            .min_by_key(|s| s.midi)
            .map(|s| s.midi.rem_euclid(12) as u8)
            .filter(|&pc| pc != root && intervals.iter().any(|i| (root + i) % 12 == pc))
            .map(|pc| root_name(pc, window, key));
        let chord = super::notation::ChordSymbol {
            root: root_name(root, window, key),
            kind: kind.into(),
            bass,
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

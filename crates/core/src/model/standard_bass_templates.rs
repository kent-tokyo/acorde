//! Accompaniment timing for profiled patterns in meters and rhythms the built-in presets
//! do not cover. Only the timing, the bass/chord roles and the articulations matter here:
//! every attack is replaced by a button afterwards.
use std::borrow::Cow;

use super::{
    arrange::{PositionedAccordionChord, accordion_pitch_class},
    duration::Duration,
    notation::{Articulation, Clef},
    pitch::Pitch,
    score::{Measure, Note, NoteAddr, Part, Score, Staff},
};

/// Ticks per quarter note.
const GRID: f64 = 64.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Bass,
    Alternate,
    Chord,
    Rest,
    /// The bass button of this pitch class, as the source's own bass plays it.
    Note(u8),
}

/// For each bar, where the source's lowest line strikes: tick in the bar and pitch class.
pub(super) type BassLine = Vec<Vec<(u32, u8)>>;

struct Slot {
    start: u32,
    length: u32,
    role: Role,
    articulation: Option<Articulation>,
}

pub(super) struct Template {
    pub score: Score,
    pub source_notes: Vec<NoteAddr>,
    pub generated_notes: Vec<NoteAddr>,
}

pub(super) type TemplateError = (Cow<'static, str>, String, Option<usize>);

fn slot(start: u32, length: u32, role: Role) -> Slot {
    Slot {
        start,
        length,
        role,
        articulation: None,
    }
}

/// Whether the melody of a five-beat bar attacks the third beat but not the fourth, the
/// mark of a 2+3 grouping.
fn two_then_three(melody: &[Note], pulse: u32) -> bool {
    let mut beat = 0.0;
    let mut attacks = [false; 2];
    for note in melody.iter().filter(|note| !note.is_grace) {
        if !note.is_rest && !note.tie_end {
            for (found, index) in attacks.iter_mut().zip([2, 3]) {
                *found |= (beat * GRID - f64::from(index * pulse)).abs() < 1.0;
            }
        }
        beat += note.beats();
    }
    attacks == [true, false]
}

/// The attacks of one full bar. `basses` counts bass notes so that they alternate.
fn bar_slots(
    pattern: &str,
    meter: (u8, u8),
    melody: &[Note],
    basses: &mut u32,
) -> Option<Vec<Slot>> {
    let (numerator, denominator) = (u32::from(meter.0), meter.1);
    let compound = matches!(denominator, 8 | 16) && numerator >= 6 && numerator.is_multiple_of(3);
    let eighth_or_sixteenth = if denominator == 8 { 32 } else { 16 };
    let (pulse, count) = match denominator {
        2 => (128, numerator),
        4 => (64, numerator),
        8 | 16 if compound => (eighth_or_sixteenth * 3, numerator / 3),
        8 | 16 => (eighth_or_sixteenth, numerator),
        _ => return None,
    };
    // A bass starts each group: 5 beats are 3+2 (2+3 where the melody says so), 7 are 2+2+3
    // and 8 are 3+3+2.
    let groups: &[u32] = match count {
        1 => &[1],
        2 => &[2],
        3 => &[3],
        4 => &[2, 2],
        5 if two_then_three(melody, pulse) => &[2, 3],
        5 => &[3, 2],
        6 => &[3, 3],
        7 => &[2, 2, 3],
        8 => &[3, 3, 2],
        _ => return None,
    };
    let mut next_bass = |strict: bool| {
        let alternate = strict && !basses.is_multiple_of(2);
        *basses += 1;
        if alternate {
            Role::Alternate
        } else {
            Role::Bass
        }
    };
    let alternating = !matches!(pattern, "bass-pulse" | "waltz-bass");
    let mut slots = Vec::new();
    let bar = pulse * count;
    match pattern {
        "offbeat-chords" => {
            for index in 0..count {
                let start = index * pulse;
                let rest = if compound { pulse / 3 } else { pulse / 2 };
                slots.push(slot(start, rest, Role::Rest));
                slots.push(slot(start + rest, pulse - rest, Role::Chord));
            }
        }
        // Bass and short chord in every beat (or half beat).
        "march" | "tango" => {
            let march = pattern == "march";
            let split = compound || pulse == 128 || count == 2;
            let (beat, beats) = if split {
                (pulse, count)
            } else {
                (pulse * 2, count / 2)
            };
            if !split && !count.is_multiple_of(2) {
                return None;
            }
            for index in 0..beats {
                let start = index * beat;
                if march {
                    let first = if compound { 64 } else { beat / 2 };
                    slots.push(slot(start, first, next_bass(true)));
                    let mut chord = slot(start + first, beat - first, Role::Chord);
                    chord.articulation = Some(Articulation::Staccato);
                    slots.push(chord);
                } else {
                    // Marcato: every note short, the basses accented.
                    for half in 0..2 {
                        let role = if half == 0 {
                            next_bass(true)
                        } else {
                            Role::Chord
                        };
                        let mut note = slot(start + half * beat / 2, beat / 2, role);
                        note.articulation = Some(if half == 0 {
                            Articulation::Accent
                        } else {
                            Articulation::Staccato
                        });
                        slots.push(note);
                    }
                }
            }
        }
        // Dotted rhythm over half a 4/4 bar or a whole 2/4 bar.
        "habanera" => {
            let span = if bar == 256 { 256 } else { 128 };
            if bar % span != 0 {
                return None;
            }
            let unit = span / 128;
            for index in 0..bar / span {
                let mut start = index * span;
                for (length, bass) in [(48, true), (16, false), (32, true), (32, false)] {
                    let role = if bass { next_bass(true) } else { Role::Chord };
                    slots.push(slot(start, length * unit, role));
                    start += length * unit;
                }
            }
        }
        _ => {
            let mut index = 0;
            for &size in groups {
                for position in 0..size {
                    let role = if position == 0 {
                        next_bass(alternating)
                    } else {
                        Role::Chord
                    };
                    slots.push(slot(index * pulse, pulse, role));
                    index += 1;
                }
            }
        }
    }
    Some(slots)
}

/// The largest plain or dotted value that fits, with its dot count and length.
fn value(ticks: u32) -> Option<(Duration, u8, u32)> {
    let mut best: Option<(Duration, u8, u32)> = None;
    for beats in [4.0, 2.0, 1.0, 0.5, 0.25, 0.125, 0.0625] {
        let duration = Duration::whole_filling_beats(beats);
        for dots in 0..2u8 {
            let length = (duration.beats(dots) * GRID).round() as u32;
            if length > 0 && length <= ticks && best.as_ref().is_none_or(|&(_, _, l)| length > l) {
                best = Some((duration.clone(), dots, length));
            }
        }
    }
    best
}

/// One attack of `role` lasting `ticks`: a note, followed by rests for what a single
/// value cannot hold, since buttons are not tied.
fn notes_for(role: Role, bass_class: u8, ticks: u32) -> Option<Vec<Note>> {
    let mut notes = Vec::new();
    let mut remaining = ticks;
    while remaining > 0 {
        let (duration, dots, length) = value(remaining)?;
        let attack = notes.is_empty() && role != Role::Rest;
        let mut note = if attack {
            let midi: &[u8] = match role {
                Role::Bass => &[36 + bass_class],
                Role::Alternate => &[36 + (bass_class + 7) % 12],
                Role::Note(class) => &[36 + class % 12],
                _ => &[48, 52, 55],
            };
            let mut note = Note::new(Pitch::from_midi(midi[0], false), duration);
            note.pitches = midi.iter().map(|&m| Pitch::from_midi(m, false)).collect();
            note
        } else {
            Note::rest(duration)
        };
        note.dot_count = dots;
        notes.push(note);
        remaining -= length;
    }
    Some(notes)
}

/// One bar of `bass-line`: a bass button wherever the source's bass strikes, else a chord
/// button on each beat while it holds. Without a source bass, the chord's bass starts the
/// bar.
fn line_slots(meter: (u8, u8), ticks: u32, attacks: Option<&[(u32, u8)]>) -> Vec<Slot> {
    let compound = matches!(meter.1, 8 | 16) && meter.0 >= 6 && meter.0.is_multiple_of(3);
    let beat = (256 / u32::from(meter.1.max(1))).max(16);
    let pulse = if compound { beat * 3 } else { beat };
    let attacks = attacks.unwrap_or_default();
    let mut starts: Vec<u32> = (0..ticks).step_by(pulse as usize).collect();
    starts.extend(attacks.iter().map(|&(t, _)| t).filter(|&t| t < ticks));
    starts.sort_unstable();
    starts.dedup();
    let mut slots: Vec<Slot> = Vec::new();
    for (index, &start) in starts.iter().enumerate() {
        let length = starts.get(index + 1).copied().unwrap_or(ticks) - start;
        let role = match attacks.iter().find(|&&(t, _)| t == start) {
            Some(&(_, class)) => Role::Note(class),
            None if start == 0 => Role::Bass,
            None => Role::Chord,
        };
        slots.push(slot(start, length, role));
    }
    slots
}

/// Build the two-staff score of `pattern` for a melody and its chords.
pub(super) fn meter_template(
    score: &Score,
    chords: &[PositionedAccordionChord],
    pattern: &str,
    lead_rest: bool,
    bass_line: Option<&BassLine>,
) -> Result<Template, TemplateError> {
    let unsupported =
        |message: &str, measure| ("unsupported-source".into(), message.to_string(), measure);
    let [part] = score.parts.as_slice() else {
        return Err(unsupported("expected one melody part", None));
    };
    let [source] = part.staves.as_slice() else {
        return Err(unsupported("expected one melody staff", None));
    };
    if source.measures.is_empty() || source.measures.len() > 2048 {
        return Err(unsupported("measure count is empty or exceeds 2048", None));
    }
    if chords.is_empty() || chords.len() > 8192 {
        return Err((
            "missing-chords".into(),
            "provide 1 to 8192 positioned chords".into(),
            None,
        ));
    }
    if let Some(error) = super::validate::validate(score).errors.first() {
        return Err((
            "invalid-source".into(),
            format!("source validation failed: {error:?}"),
            None,
        ));
    }
    let mut ordered: Vec<(usize, u32, &PositionedAccordionChord)> = Vec::new();
    for placed in chords {
        let ticks = (placed.offset_beats * GRID).round();
        if placed.measure_index >= source.measures.len()
            || !ticks.is_finite()
            || ticks < 0.0
            || ticks / GRID >= score.playback_measure_beats(placed.measure_index)
        {
            return Err((
                "chord-position".into(),
                "chord is outside the score".into(),
                Some(placed.measure_index),
            ));
        }
        ordered.push((placed.measure_index, ticks as u32, placed));
    }
    ordered.sort_by_key(|&(measure, ticks, _)| (measure, ticks));

    let mut left = Staff::new(Clef::Bass);
    left.measures.clear();
    let mut generated_notes = Vec::new();
    let mut meter = (
        score.settings.time_signature.numerator,
        score.settings.time_signature.denominator,
    );
    let mut basses = 0;
    let mut current: Option<&PositionedAccordionChord> = None;
    let mut next_chord = 0;
    for (index, source_measure) in source.measures.iter().enumerate() {
        if source_measure.multi_rest_count.is_some() {
            return Err(unsupported(
                "measure repeats are not supported",
                Some(index),
            ));
        }
        if let Some(time) = &source_measure.time_sig {
            meter = (time.numerator, time.denominator);
        }
        // A bar whose length is off the 64th-note grid (rounded durations in an imported
        // file) is filled to the last 64th that fits.
        let ticks = (score.playback_measure_beats(index) * GRID).round() as u32 / 4 * 4;
        let own_bass = (pattern == "bass-line").then(|| {
            line_slots(
                meter,
                ticks,
                bass_line
                    .and_then(|bars| bars.get(index))
                    .map(Vec::as_slice),
            )
        });
        // Its slots are measured from the start of this bar, pickup or not.
        let follows = own_bass.is_some();
        let slots = own_bass
            .or_else(|| bar_slots(pattern, meter, &source_measure.voices[0], &mut basses))
            .ok_or_else(|| {
                (
                    "unsupported-meter".into(),
                    format!("{pattern} does not support this meter"),
                    Some(index),
                )
            })?;
        let nominal: u32 = slots.iter().map(|s| s.length).sum();
        // A bar written longer than its meter repeats the pattern until it is full.
        let mut covered = nominal;
        let mut slots = slots;
        while covered < ticks && nominal > 0 {
            let Some(again) = bar_slots(pattern, meter, &source_measure.voices[0], &mut basses)
            else {
                break;
            };
            slots.extend(again.into_iter().map(|mut slot| {
                slot.start += covered;
                slot
            }));
            covered += nominal;
        }
        // A short first bar is a pickup: it takes the end of a full bar.
        let skipped = if index == 0 && !follows {
            nominal.saturating_sub(ticks)
        } else {
            0
        };
        let mut measure = Measure::empty(meter.0, meter.1);
        measure.number = source_measure.number;
        measure.time_sig = source_measure.time_sig.clone();
        measure.key_sig = source_measure.key_sig.clone();
        measure.tempo = source_measure.tempo;
        measure.tempo_ramp_to = source_measure.tempo_ramp_to;
        measure.barline_left = source_measure.barline_left.clone();
        measure.barline_right = source_measure.barline_right.clone();
        measure.volta = source_measure.volta.clone();
        measure.system_break = source_measure.system_break;
        measure.page_break = source_measure.page_break;
        measure.section_break = source_measure.section_break;
        measure.actual_length = source_measure.actual_length;
        measure.voices[0].clear();
        let mut filled = 0;
        let mut announced = None;
        for slot in &slots {
            let start = slot.start.max(skipped) - skipped;
            let end = (slot.start + slot.length)
                .saturating_sub(skipped)
                .min(ticks);
            let mut from = start;
            while from < end {
                while let Some(&(m, t, placed)) = ordered.get(next_chord)
                    && (m, t) <= (index, from)
                {
                    current = Some(placed);
                    next_chord += 1;
                }
                // A chord change inside the slot splits it.
                let to = ordered
                    .get(next_chord)
                    .filter(|&&(m, t, _)| m == index && t < end)
                    .map_or(end, |&(_, t, _)| t);
                let changed_within = from > start && slot.role != Role::Rest;
                let role = if changed_within && !follows && pattern != "offbeat-chords" {
                    Role::Bass
                } else {
                    slot.role
                };
                let Some(placed) = current else {
                    // Before the first chord the left hand can wait, as at a pickup.
                    if lead_rest && !ordered.is_empty() {
                        let notes = notes_for(Role::Rest, 0, to - from).ok_or_else(|| {
                            (
                                "unsupported-rhythm".into(),
                                "chord changes must fall on a 1/64-beat grid".to_string(),
                                Some(index),
                            )
                        })?;
                        measure.voices[0].extend(notes);
                        filled += to - from;
                        from = to;
                        continue;
                    }
                    return Err((
                        "missing-harmony".into(),
                        "no chord covers the accompaniment".into(),
                        Some(index),
                    ));
                };
                let bass_class = placed
                    .chord
                    .bass
                    .as_deref()
                    .or(Some(placed.chord.root.as_str()))
                    .and_then(accordion_pitch_class)
                    .ok_or_else(|| {
                        (
                            "unsupported-chord".into(),
                            "unsupported chord root or bass".to_string(),
                            Some(index),
                        )
                    })?;
                let mut notes = notes_for(role, bass_class, to - from).ok_or_else(|| {
                    (
                        "unsupported-rhythm".into(),
                        "chord changes must fall on a 1/64-beat grid".to_string(),
                        Some(index),
                    )
                })?;
                if let Some(first) = notes.first_mut() {
                    let key = (placed.measure_index, placed.offset_beats.to_bits());
                    if announced != Some(key) {
                        first.chord_symbol = Some(placed.chord.clone());
                        announced = Some(key);
                    }
                    if !first.is_rest {
                        first.articulations.extend(slot.articulation.clone());
                    }
                }
                for note in notes {
                    if !note.is_rest {
                        generated_notes.push(NoteAddr {
                            part: 0,
                            staff: 1,
                            measure: index,
                            voice: 0,
                            note: measure.voices[0].len(),
                        });
                    }
                    measure.voices[0].push(note);
                }
                filled += to - from;
                from = to;
            }
        }
        if filled != ticks {
            return Err((
                "unsupported-rhythm".into(),
                "the pattern cannot fill this bar".into(),
                Some(index),
            ));
        }
        left.measures.push(measure);
    }
    let source_notes = source
        .measures
        .iter()
        .enumerate()
        .flat_map(|(measure, bar)| {
            bar.voices[0]
                .iter()
                .enumerate()
                .filter(|(_, note)| !note.is_rest)
                .map(move |(note, _)| NoteAddr {
                    part: 0,
                    staff: 0,
                    measure,
                    voice: 0,
                    note,
                })
        })
        .collect();
    let mut output = score.clone();
    output.id = uuid::Uuid::new_v4().to_string();
    let mut accordion = Part::new("Accordion", "Acc.");
    accordion.midi_program = 21;
    accordion.staves = vec![source.clone(), left];
    output.parts = vec![accordion];
    output.part_groups.clear();
    output.views.clear();
    Ok(Template {
        score: output,
        source_notes,
        generated_notes,
    })
}

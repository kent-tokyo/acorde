//! Turn detected symbols into a score draft.

use super::NoteConfidence;
use super::detect::Symbol;
use super::staff::Trace;
use super::{Doubt, DoubtReason, Draft};
use acorde_core::NoteAddr;
use acorde_core::{
    Clef, Duration, KeySignature, Measure, Note, Part, Pitch, Score, Staff, Step, TimeSignature,
};

const BLACK: usize = 0;
const HALF: usize = 1;
const WHOLE: usize = 2;
const SHARP: usize = 3;
const FLAT: usize = 4;
const NATURAL: usize = 5;
const REST_QUARTER: usize = 6;
const REST_32: usize = 9;
const REST_BLOCK: usize = 10;
const G_CLEF: usize = 11;
const F_CLEF: usize = 12;
const C_CLEF: usize = 13;
const FLAG_8: usize = 14;
const FLAG_16: usize = 15;
pub(super) const DOT: usize = 16;
const DIGIT: usize = 17;
const COMMON: usize = 24;
const BEAM_1: usize = 25;
const BEAM_3: usize = 27;
const DIGIT_VALUES: [u8; 7] = [1, 2, 3, 4, 6, 8, 9];

/// One staff of one system with its measure boundaries and symbols.
pub(crate) struct StaffInput<'a> {
    pub trace: &'a Trace,
    pub symbols: Vec<Symbol>,
}

pub(crate) struct SystemInput<'a> {
    pub staves: Vec<StaffInput<'a>>,
    /// Measure intervals `(from, to)` in page columns.
    pub measures: Vec<(f32, f32)>,
}

pub(crate) struct PageInput<'a> {
    pub systems: Vec<SystemInput<'a>>,
}

#[derive(Debug, Clone)]
struct Event {
    x: f32,
    positions: Vec<(i32, i8)>,
    duration: Duration,
    dots: u8,
    rest: bool,
    whole_measure: bool,
    stem_up: Option<bool>,
    /// The detector's score of the least certain head, or of the rest.
    confidence: f32,
}

/// State carried from one system to the next on the same staff.
#[derive(Clone)]
struct StaffState {
    clef: Clef,
    fifths: i8,
}

fn step_of(index: i32) -> Step {
    match index.rem_euclid(7) {
        0 => Step::C,
        1 => Step::D,
        2 => Step::E,
        3 => Step::F,
        4 => Step::G,
        5 => Step::A,
        _ => Step::B,
    }
}

/// Diatonic index (C0 = 0) written on the top staff line.
fn top_line(clef: &Clef) -> i32 {
    match clef {
        Clef::Bass => 3 * 7 + 5,
        Clef::Alto => 4 * 7 + 4,
        Clef::Tenor => 4 * 7 + 2,
        _ => 5 * 7 + 3,
    }
}

fn key_alter(fifths: i8, step_index: i32) -> i8 {
    const SHARPS: [i32; 7] = [3, 0, 4, 1, 5, 2, 6];
    const FLATS: [i32; 7] = [6, 2, 5, 1, 4, 0, 3];
    let step = step_index.rem_euclid(7);
    if fifths > 0 && SHARPS[..fifths.unsigned_abs().min(7).into()].contains(&step) {
        1
    } else if fifths < 0 && FLATS[..fifths.unsigned_abs().min(7).into()].contains(&step) {
        -1
    } else {
        0
    }
}

fn clef_of(symbol: &Symbol) -> Clef {
    match symbol.class {
        F_CLEF => Clef::Bass,
        C_CLEF if symbol.position < 3.0 => Clef::Tenor,
        C_CLEF => Clef::Alto,
        _ => Clef::Treble,
    }
}

/// The stem tip that belongs to a head: whether the stem goes up, the number
/// of beams there, and the tip itself.
struct Stem {
    up: bool,
    beams: usize,
}

fn stem(trace: &Trace, symbols: &[&Symbol], head: &Symbol) -> Option<Stem> {
    let space = trace.pitch;
    let row = |s: &Symbol| trace.top(s.x) + s.position * space / 2.0;
    symbols
        .iter()
        .filter(|s| (BEAM_1..=BEAM_3).contains(&s.class))
        .filter_map(|s| {
            let rise = row(head) - row(s);
            let dx = s.x - head.x;
            // An up stem stands on the right of its head, a down stem on the left.
            let off = (dx - if rise > 0.0 { 0.55 } else { -0.55 } * space).abs();
            (off < space * 0.6 && rise.abs() > space * 1.6 && rise.abs() < space * 11.0).then_some(
                (
                    off + rise.abs() * 0.02,
                    Stem {
                        up: rise > 0.0,
                        beams: s.class - BEAM_1 + 1,
                    },
                ),
            )
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|found| found.1)
}

fn beamed_duration(beams: usize) -> Duration {
    match beams {
        0 => Duration::Quarter,
        1 => Duration::Eighth,
        2 => Duration::Sixteenth,
        3 => Duration::ThirtySecond,
        _ => Duration::SixtyFourth,
    }
}

/// Events of one staff inside one measure interval.
fn events(staff: &StaffInput<'_>, symbols: &[&Symbol], state: &StaffState) -> Vec<Event> {
    let space = staff.trace.pitch;
    let heads: Vec<&&Symbol> = symbols
        .iter()
        .filter(|s| matches!(s.class, BLACK | HALF | WHOLE))
        .collect();
    let mut chords: Vec<Vec<&Symbol>> = Vec::new();
    for head in heads {
        match chords.last_mut() {
            Some(chord)
                if head.x - chord[0].x < space * 0.7
                    || (head.x - chord[0].x < space * 1.3
                        && chord.iter().any(|c| {
                            (c.position.round() - head.position.round()).abs() == 1.0
                        })) =>
            {
                chord.push(head);
            }
            _ => chords.push(vec![head]),
        }
    }
    let mut accidentals: Vec<(i32, i8)> = Vec::new();
    let mut found = Vec::new();
    for chord in chords {
        let mut positions = Vec::new();
        for head in &chord {
            let position = head.position.round() as i32;
            let accidental = symbols
                .iter()
                .filter(|s| matches!(s.class, SHARP | FLAT | NATURAL))
                .find(|s| {
                    let dx = head.x - s.x;
                    dx > space * 0.6 && dx < space * 2.8 && (s.position - head.position).abs() < 1.2
                })
                .map(|s| match s.class {
                    SHARP => 1,
                    FLAT => -1,
                    _ => 0,
                });
            let index = top_line(&state.clef) - position;
            let alter = match accidental {
                Some(alter) => {
                    accidentals.push((index, alter));
                    alter
                }
                None => accidentals
                    .iter()
                    .rev()
                    .find(|a| a.0 == index)
                    .map_or_else(|| key_alter(state.fifths, index), |a| a.1),
            };
            if !positions.iter().any(|&(p, _)| p == position) {
                positions.push((position, alter));
            }
        }
        let first = chord[0];
        let dots = symbols
            .iter()
            .filter(|s| s.class == DOT)
            .filter(|s| {
                let dx = s.x - first.x;
                dx > space * 0.9
                    && dx < space * 2.6
                    // It sits in a space, level with the head or just above it.
                    && chord
                        .iter()
                        .any(|h| (-1.5..0.6).contains(&(s.position - h.position)))
            })
            .count()
            .min(1) as u8;
        let tip = chord
            .iter()
            .find_map(|head| stem(staff.trace, symbols, head));
        let class = chord
            .iter()
            .map(|h| h.class)
            .max_by_key(|&c| c)
            .unwrap_or(BLACK);
        let duration = if chord.iter().any(|h| h.class == BLACK) {
            // A lone note shows a flag, beamed notes show beams.
            let flag = symbols
                .iter()
                .filter(|s| matches!(s.class, FLAG_8 | FLAG_16))
                .find(|s| {
                    s.x - first.x > -space * 0.9
                        && s.x - first.x < space * 1.8
                        && (s.position - first.position).abs() < 14.0
                })
                .map(|s| if s.class == FLAG_8 { 1 } else { 2 });
            beamed_duration(flag.or_else(|| tip.as_ref().map(|t| t.beams)).unwrap_or(0))
        } else if class == WHOLE {
            Duration::Whole
        } else {
            Duration::Half
        };
        found.push(Event {
            x: first.x,
            positions,
            duration,
            dots,
            rest: false,
            whole_measure: false,
            stem_up: tip.map(|t| t.up),
            confidence: chord.iter().map(|h| h.score).fold(1.0, f32::min),
        });
    }
    for symbol in symbols {
        let (duration, whole_measure) = match symbol.class {
            REST_QUARTER => (Duration::Quarter, false),
            7 => (Duration::Eighth, false),
            8 => (Duration::Sixteenth, false),
            REST_32 => (Duration::ThirtySecond, false),
            REST_BLOCK if symbol.position < 3.0 => (Duration::Whole, true),
            REST_BLOCK => (Duration::Half, false),
            _ => continue,
        };
        let dots = u8::from(symbols.iter().any(|s| {
            s.class == DOT && s.x - symbol.x > space * 0.5 && s.x - symbol.x < space * 2.0
        }));
        found.push(Event {
            x: symbol.x,
            positions: Vec::new(),
            duration,
            dots,
            rest: true,
            whole_measure,
            stem_up: None,
            confidence: symbol.score,
        });
    }
    found.sort_by(|a, b| a.x.total_cmp(&b.x));
    found
}

fn note_of(event: &Event, clef: &Clef) -> Note {
    if event.rest {
        let mut note = Note::rest(event.duration.clone());
        note.dot_count = event.dots;
        return note;
    }
    let pitches: Vec<Pitch> = event
        .positions
        .iter()
        .map(|&(position, alter)| {
            let index = top_line(clef) - position;
            let mut pitch = Pitch::new(step_of(index), index.div_euclid(7) as i8);
            pitch.alter = alter;
            pitch
        })
        .collect();
    let mut note = Note::new(pitches[0].clone(), event.duration.clone());
    note.pitches = pitches;
    note.dot_count = event.dots;
    note.stem_up = event.stem_up;
    note
}

/// When the lengths miss the bar by exactly one misread value, give that event
/// the length its neighbour has.
fn mend(events: &mut [Event], beats: f64) -> Option<DoubtReason> {
    let total: f64 = events.iter().map(|e| e.duration.beats(e.dots)).sum();
    if events.is_empty() || (total - beats).abs() < 1e-9 || events[0].whole_measure {
        return None;
    }
    let found = (0..events.len()).find_map(|i| {
        let before = i.checked_sub(1).map(|j| &events[j]);
        let after = events.get(i + 1);
        [before, after].into_iter().flatten().find_map(|near| {
            let own = &events[i];
            let change = near.duration.beats(near.dots) - own.duration.beats(own.dots);
            (near.rest == own.rest && (total + change - beats).abs() < 1e-9)
                .then(|| (i, near.duration.clone(), near.dots))
        })
    });
    if let Some((i, duration, dots)) = found {
        events[i].duration = duration;
        events[i].dots = dots;
        return Some(DoubtReason::Changed);
    }
    Some(if total < beats {
        DoubtReason::Short
    } else {
        DoubtReason::Long
    })
}

/// Keep the events that fit the bar and fill what remains with rests.
/// Also returns, for each note, the confidence of the symbols it was read from; rests that
/// only fill the bar have none.
fn fit(events: &[Event], clef: &Clef, beats: f64) -> (Vec<Note>, Vec<Option<f32>>) {
    let mut used = 0.0;
    let mut notes = Vec::new();
    let mut confidences = Vec::new();
    for event in events {
        if event.whole_measure && events.len() == 1 {
            break;
        }
        let mut length = event.duration.beats(event.dots);
        let mut event = event.clone();
        if used + length > beats + 1e-9 {
            // Shorten the last event to what is left, if a plain value fits.
            let left = beats - used;
            if left < 0.124 {
                break;
            }
            event.duration = Duration::whole_filling_beats(left);
            event.dots = 0;
            length = event.duration.beats(0);
        }
        used += length;
        notes.push(note_of(&event, clef));
        confidences.push(Some(event.confidence));
    }
    let mut left = beats - used;
    while left > 0.06 {
        let duration = Duration::whole_filling_beats(left);
        left -= duration.beats(0);
        notes.push(Note::rest(duration));
        confidences.push(None);
    }
    (notes, confidences)
}

/// Sharps or flats that follow the clef and precede the first note.
fn key_signature(symbols: &[&Symbol], space: f32) -> Option<i8> {
    let first_note = symbols
        .iter()
        .find(|s| s.class <= WHOLE || (REST_QUARTER..=REST_BLOCK).contains(&s.class))
        .map_or(f32::MAX, |s| s.x);
    let accidentals: Vec<&&Symbol> = symbols
        .iter()
        .filter(|s| matches!(s.class, SHARP | FLAT))
        .filter(|s| s.x < first_note - space * 2.4)
        .collect();
    if accidentals.is_empty() {
        return None;
    }
    let sharps = accidentals.iter().filter(|s| s.class == SHARP).count();
    let count = accidentals.len().min(7) as i8;
    Some(if sharps * 2 > accidentals.len() {
        count
    } else {
        -count
    })
}

fn time_signature(symbols: &[&Symbol]) -> Option<TimeSignature> {
    if symbols.iter().any(|s| s.class == COMMON) {
        return Some(TimeSignature {
            numerator: 4,
            denominator: 4,
        });
    }
    let value = |upper: bool| -> Option<u32> {
        let mut digits: Vec<&&Symbol> = symbols
            .iter()
            .filter(|s| (DIGIT..COMMON).contains(&s.class) && (s.position < 4.0) == upper)
            .collect();
        digits.sort_by(|a, b| a.x.total_cmp(&b.x));
        digits
            .iter()
            .take(2)
            .try_fold(0u32, |total, s| {
                Some(total * 10 + u32::from(DIGIT_VALUES[s.class - DIGIT]))
            })
            .filter(|_| !digits.is_empty())
    };
    let numerator = u8::try_from(value(true)?).ok()?;
    let denominator = u8::try_from(value(false)?).ok()?;
    (matches!(denominator, 2 | 4 | 8) && (1..=16).contains(&numerator)).then_some(TimeSignature {
        numerator,
        denominator,
    })
}

/// A clef or signature before the first barline is not a measure of its own.
fn without_empty_lead(system: &SystemInput<'_>) -> Vec<(f32, f32)> {
    let mut measures = system.measures.clone();
    if measures.len() > 1 {
        let (from, to) = measures[0];
        let sounds = system.staves.iter().any(|staff| {
            staff.symbols.iter().any(|s| {
                s.x >= from
                    && s.x < to
                    && (s.class <= WHOLE || (REST_QUARTER..=REST_BLOCK).contains(&s.class))
            })
        });
        if !sounds {
            measures.remove(0);
            measures[0].0 = from;
        }
    }
    measures
}

/// The bar length most measures add up to, for pages that show no digits.
fn meter_from_content(pages: &[PageInput<'_>]) -> Option<TimeSignature> {
    let mut totals = std::collections::BTreeMap::<u32, usize>::new();
    for system in pages.iter().flat_map(|p| &p.systems) {
        for &(from, to) in &system.measures {
            for staff in &system.staves {
                let inside: Vec<&Symbol> = staff
                    .symbols
                    .iter()
                    .filter(|s| s.x >= from && s.x < to)
                    .collect();
                let state = StaffState {
                    clef: Clef::Treble,
                    fifths: 0,
                };
                let beats: f64 = events(staff, &inside, &state)
                    .iter()
                    .filter(|e| !e.whole_measure)
                    .map(|e| e.duration.beats(e.dots))
                    .sum();
                if beats > 0.0 {
                    *totals.entry((beats * 8.0).round() as u32).or_insert(0) += 1;
                }
            }
        }
    }
    let (&eighths_of_beat, _) = totals.iter().max_by_key(|(_, n)| **n)?;
    // Totals are in eighths of a quarter-note beat.
    let meters = [(12, 3, 8), (16, 2, 4), (24, 3, 4), (32, 4, 4), (48, 6, 4)];
    meters
        .iter()
        .find(|m| m.0 == eighths_of_beat)
        .map(|&(_, numerator, denominator)| TimeSignature {
            numerator,
            denominator,
        })
}

/// The part staff each staff of a system belongs to. A system can hide silent
/// staves, so the order is kept and the printed clefs decide which are missing.
fn staff_slots(system: &SystemInput<'_>, states: &[StaffState]) -> Vec<usize> {
    let shown = system.staves.len();
    if shown >= states.len() {
        return (0..shown).collect();
    }
    let clefs: Vec<Option<Clef>> = system
        .staves
        .iter()
        .map(|staff| {
            staff
                .symbols
                .iter()
                .find(|s| (G_CLEF..=C_CLEF).contains(&s.class) && s.score > 0.7)
                .map(clef_of)
        })
        .collect();
    let mut slot = 0;
    let mut slots = Vec::with_capacity(shown);
    for (index, clef) in clefs.iter().enumerate() {
        // Leave room for the staves below.
        let last = states.len() - (shown - index);
        let found = (slot..=last)
            .find(|&i| clef.as_ref().is_none_or(|c| states[i].clef == *c))
            .unwrap_or(slot);
        slots.push(found);
        slot = found + 1;
    }
    slots
}

/// Build one score from the pages in reading order.
pub(crate) fn score(pages: &[PageInput<'_>]) -> (Draft, Vec<NoteConfidence>) {
    let mut doubts = Vec::new();
    let mut confidences = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    for system in pages.iter().flat_map(|p| &p.systems) {
        *counts.entry(system.staves.len()).or_insert(0usize) += system.measures.len();
    }
    let staff_count = counts
        .iter()
        .max_by_key(|(_, n)| **n)
        .map_or(1, |(&staves, _)| staves)
        // The first system shows every staff, even the ones hidden later.
        .max(
            pages
                .iter()
                .flat_map(|p| &p.systems)
                .next()
                .map_or(1, |s| s.staves.len()),
        );
    let mut states = vec![
        StaffState {
            clef: Clef::Treble,
            fifths: 0,
        };
        staff_count
    ];
    let printed_anywhere = pages
        .iter()
        .flat_map(|p| &p.systems)
        .flat_map(|s| &s.staves)
        .any(|staff| time_signature(&staff.symbols.iter().collect::<Vec<_>>()).is_some());
    let mut meter = (!printed_anywhere)
        .then(|| meter_from_content(pages))
        .flatten()
        .unwrap_or(TimeSignature {
            numerator: 4,
            denominator: 4,
        });
    let mut staves: Vec<Staff> = Vec::new();
    let mut first_meter = None;
    let mut first_fifths = 0;
    let mut number = 0;
    for page in pages {
        for system in &page.systems {
            let slots = staff_slots(system, &states);
            for (index, &(from, to)) in without_empty_lead(system).iter().enumerate() {
                number += 1;
                // The meter printed on any staff applies to all of them.
                let printed = system.staves.iter().find_map(|staff| {
                    let inside: Vec<&Symbol> = staff
                        .symbols
                        .iter()
                        .filter(|s| s.x >= from && s.x < to)
                        .collect();
                    time_signature(&inside)
                });
                let meter_changed = printed.as_ref().is_some_and(|p| *p != meter);
                if let Some(printed) = printed {
                    meter = printed;
                }
                first_meter.get_or_insert_with(|| meter.clone());
                let beats = meter.total_beats();
                for staff_index in 0..staff_count {
                    if staves.len() <= staff_index {
                        staves.push(Staff::new(Clef::Treble));
                    }
                    let mut measure = Measure::empty(meter.numerator, meter.denominator);
                    measure.number = number;
                    if meter_changed && number > 1 {
                        measure.time_sig = Some(meter.clone());
                    }
                    let staff = slots
                        .iter()
                        .position(|&slot| slot == staff_index)
                        .map(|found| &system.staves[found]);
                    if let Some(staff) = staff {
                        let inside: Vec<&Symbol> = staff
                            .symbols
                            .iter()
                            .filter(|s| s.x >= from && s.x < to)
                            .collect();
                        let state = &mut states[staff_index];
                        let space = staff.trace.pitch;
                        let clef = inside
                            .iter()
                            .find(|s| (G_CLEF..=C_CLEF).contains(&s.class) && s.score > 0.7)
                            .map(|s| clef_of(s));
                        let mut clef_changed = false;
                        if let Some(clef) = clef {
                            clef_changed = state.clef != clef;
                            state.clef = clef;
                        }
                        let key = key_signature(&inside, space);
                        let mut key_changed = false;
                        // Every system restates its key; none printed means none.
                        let new_fifths = if index == 0 {
                            Some(key.unwrap_or(0))
                        } else {
                            key
                        };
                        if let Some(fifths) = new_fifths {
                            key_changed = state.fifths != fifths;
                            state.fifths = fifths;
                        }
                        if number == 1 {
                            staves[staff_index].clef = state.clef.clone();
                            if staff_index == 0 {
                                first_fifths = state.fifths;
                            }
                        } else {
                            if clef_changed {
                                measure.clef = Some(state.clef.clone());
                            }
                            if key_changed {
                                measure.key_sig = Some(KeySignature {
                                    fifths: state.fifths,
                                    mode: "major".to_string(),
                                });
                            }
                        }
                        let mut found = events(staff, &inside, state);
                        if let Some(reason) = mend(&mut found, beats) {
                            doubts.push(Doubt {
                                staff: staff_index,
                                measure: number,
                                reason,
                            });
                        }
                        let (notes, scores) = fit(&found, &state.clef, beats);
                        if !found.is_empty() {
                            confidences.extend(scores.into_iter().enumerate().filter_map(
                                |(note, confidence)| {
                                    // Two staves make one part; otherwise each is a part.
                                    let (part, staff) = if staff_count == 2 {
                                        (0, staff_index)
                                    } else {
                                        (staff_index, 0)
                                    };
                                    Some(NoteConfidence {
                                        note: NoteAddr {
                                            part,
                                            staff,
                                            measure: number as usize - 1,
                                            voice: 0,
                                            note,
                                        },
                                        confidence: confidence?,
                                    })
                                },
                            ));
                            measure.voices[0] = notes;
                        }
                    }
                    staves[staff_index].measures.push(measure);
                }
            }
        }
    }
    let meter = first_meter.unwrap_or(meter);

    let mut score = Score::new(
        "OMR draft",
        120,
        meter.numerator,
        meter.denominator,
        first_fifths,
        0,
    );
    let mut parts: Vec<Part> = Vec::new();
    if staff_count == 2 {
        let mut part = Part::new("Piano", "Pno.");
        part.staves = staves;
        parts.push(part);
    } else {
        for staff in staves {
            let mut part = Part::new("Part", "");
            part.staves.push(staff);
            parts.push(part);
        }
    }
    if !parts.is_empty() {
        score.parts = parts;
    }
    (Draft { score, doubts }, confidences)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(duration: Duration) -> Event {
        Event {
            x: 0.0,
            positions: vec![(4, 0)],
            duration,
            dots: 0,
            rest: false,
            whole_measure: false,
            stem_up: None,
            confidence: 1.0,
        }
    }

    #[test]
    fn a_bar_is_mended_only_by_one_neighbouring_length() {
        let mut events = vec![note(Duration::Quarter), note(Duration::Eighth)];
        assert_eq!(mend(&mut events, 2.0), Some(DoubtReason::Changed));
        assert_eq!(events[1].duration, Duration::Quarter);
        let mut short = vec![note(Duration::Quarter)];
        assert_eq!(mend(&mut short, 4.0), Some(DoubtReason::Short));
        let mut long = vec![note(Duration::Whole), note(Duration::Whole)];
        assert_eq!(mend(&mut long, 2.0), Some(DoubtReason::Long));
        assert_eq!(mend(&mut [], 4.0), None);
    }

    #[test]
    fn only_notes_read_from_symbols_carry_a_confidence() {
        let mut low = note(Duration::Quarter);
        low.confidence = 0.6;
        let (notes, confidences) = fit(&[note(Duration::Quarter), low], &Clef::Treble, 4.0);
        assert_eq!(notes.len(), confidences.len());
        assert_eq!(confidences[..2], [Some(1.0), Some(0.6)]);
        assert!(confidences[2..].iter().all(Option::is_none));
    }
}

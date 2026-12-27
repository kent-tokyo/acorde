//! Build measures from formats that write each staff as one stream of signs and notes, with
//! bar lines given only where the writer put them (Capella, NoteWorthy Composer).

use crate::fit::fit_lengths;
use crate::fraction::Fraction;
use acorde_core::{
    Barline, Clef, KeySignature, Measure, MeasureLength, MidMeasureClef, Note, Part, Score, Staff,
    TimeSignature, TimeSymbol, VoltaBracket,
};

pub(crate) const MAX_NOTES: usize = 200_000;
pub(crate) const MAX_MEASURES: usize = 10_000;
#[cfg_attr(
    not(any(feature = "capella", feature = "nwc", feature = "musedata")),
    allow(dead_code)
)]
pub(crate) const MAX_STAVES: usize = 128;

#[cfg_attr(not(feature = "capella"), allow(dead_code))]
pub(crate) enum Bar {
    Single,
    Double,
    Final,
    Dashed,
    RepeatStart,
    RepeatEnd,
    RepeatBoth,
}

#[cfg_attr(not(feature = "nwc"), allow(dead_code))]
pub(crate) enum Item {
    Note(Box<Note>),
    Clef(Clef),
    Key(i8),
    /// `None` is an unmetered passage: only written bar lines end a bar.
    Time(Option<TimeSignature>, Option<TimeSymbol>),
    Bar(Bar),
    Tempo(u16),
    Navigation(&'static str),
    /// An ending starting here, with the passes that play it.
    Volta(Vec<u8>),
}

#[derive(Default)]
pub(crate) struct StreamStaff {
    pub(crate) name: String,
    pub(crate) short_name: String,
    pub(crate) transpose_semitones: i8,
    pub(crate) midi_program: Option<u8>,
    pub(crate) voices: Vec<Vec<Item>>,
}

/// The length of `voice`'s bars, or of the notes of one stream.
fn length(note: &Note) -> Fraction {
    if note.is_grace {
        Fraction::ZERO
    } else {
        Fraction::of(note)
    }
}

fn meter_length(time: &TimeSignature) -> Fraction {
    Fraction::new(time.numerator.into(), time.denominator.max(1).into())
}

/// The first voice decides where the bars end; returns the bars and their lengths.
fn lead(items: Vec<Item>, auto_split: bool) -> (Vec<Measure>, Vec<Fraction>) {
    let mut measures = vec![Measure::default()];
    let mut lengths = vec![Fraction::ZERO];
    let mut meter = Some(TimeSignature::default());
    // Whether the bar before this one is closed, so that a further bar line belongs to it
    // instead of closing an empty bar.
    let mut filled = false;
    let mut volta: Option<Vec<u8>> = None;
    for item in items {
        if measures.len() > MAX_MEASURES {
            break;
        }
        let last = measures.len() - 1;
        let used = lengths[last];
        match item {
            Item::Bar(bar) => {
                if used == Fraction::ZERO && measures[last].voices[0].is_empty() {
                    if last > 0 && filled {
                        match bar {
                            Bar::Single => {}
                            Bar::Double => measures[last - 1].barline_right = Barline::Double,
                            Bar::Final => measures[last - 1].barline_right = Barline::Final,
                            Bar::Dashed => measures[last - 1].barline_right = Barline::Dashed,
                            Bar::RepeatEnd => measures[last - 1].barline_right = Barline::RepeatEnd,
                            Bar::RepeatStart => measures[last].barline_left = Barline::RepeatStart,
                            Bar::RepeatBoth => {
                                measures[last - 1].barline_right = Barline::RepeatEnd;
                                measures[last].barline_left = Barline::RepeatStart;
                            }
                        }
                    } else if matches!(bar, Bar::RepeatStart | Bar::RepeatBoth) {
                        measures[last].barline_left = Barline::RepeatStart;
                    }
                    filled = false;
                    continue;
                }
                let mut next = Measure::default();
                match bar {
                    Bar::Single => {}
                    Bar::Double => measures[last].barline_right = Barline::Double,
                    Bar::Final => measures[last].barline_right = Barline::Final,
                    Bar::Dashed => measures[last].barline_right = Barline::Dashed,
                    Bar::RepeatEnd => measures[last].barline_right = Barline::RepeatEnd,
                    Bar::RepeatStart => next.barline_left = Barline::RepeatStart,
                    Bar::RepeatBoth => {
                        measures[last].barline_right = Barline::RepeatEnd;
                        next.barline_left = Barline::RepeatStart;
                    }
                }
                measures.push(next);
                lengths.push(Fraction::ZERO);
                // A second bar line here adds its mark to the bar just closed.
                filled = true;
            }
            Item::Note(note) => {
                let duration = length(&note);
                if let Some(numbers) = volta.take() {
                    measures[last].volta = Some(VoltaBracket {
                        number: numbers.first().copied().unwrap_or(1),
                        kind: "begin_end".to_string(),
                        numbers: if numbers.len() > 1 {
                            numbers
                        } else {
                            Vec::new()
                        },
                    });
                }
                measures[last].voices[0].push(*note);
                lengths[last] = used.add(duration);
                filled = false;
                let full = meter
                    .as_ref()
                    .is_some_and(|m| !lengths[last].less_than(meter_length(m)));
                if auto_split && full && duration != Fraction::ZERO {
                    measures.push(Measure::default());
                    lengths.push(Fraction::ZERO);
                    filled = true;
                }
            }
            Item::Clef(clef) => {
                if used == Fraction::ZERO {
                    measures[last].clef = Some(clef);
                } else if let Some(offset) = MeasureLength::from_beats(beats(used)) {
                    measures[last]
                        .mid_clefs
                        .push(MidMeasureClef { offset, clef });
                }
            }
            Item::Key(fifths) => {
                measures[last].key_sig = Some(KeySignature {
                    fifths,
                    mode: "major".to_string(),
                });
            }
            Item::Time(time, symbol) => {
                measures[last].time_sig.clone_from(&time);
                measures[last].time_symbol = symbol;
                meter = time;
            }
            Item::Tempo(bpm) => measures[last].tempo = Some(bpm),
            Item::Navigation(name) => measures[last].navigation = Some(name.to_string()),
            Item::Volta(numbers) => volta = Some(numbers),
        }
    }
    // A bar opened after the last full one or the last bar line, with nothing in it.
    if measures.len() > 1
        && measures
            .last()
            .is_some_and(|m| m.voices[0].is_empty() && m.barline_left == Barline::Normal)
    {
        measures.pop();
        lengths.pop();
    }
    (measures, lengths)
}

fn beats(value: Fraction) -> f64 {
    value.num as f64 * 4.0 / value.den as f64
}

/// Put a further voice into the bars the first voice set out.
fn follow(
    items: Vec<Item>,
    voice: usize,
    measures: &mut Vec<Measure>,
    lengths: &mut Vec<Fraction>,
) {
    let mut index = 0;
    let mut used = Fraction::ZERO;
    let mut meter = TimeSignature::default();
    for item in items {
        match item {
            Item::Note(note) => {
                if index >= MAX_MEASURES {
                    break;
                }
                while index >= measures.len() {
                    measures.push(Measure::default());
                    lengths.push(meter_length(&meter));
                }
                used = used.add(length(&note));
                measures[index].voices[voice].push(*note);
                if !used.less_than(lengths[index]) {
                    index += 1;
                    used = Fraction::ZERO;
                }
            }
            Item::Bar(_) if used != Fraction::ZERO => {
                index += 1;
                used = Fraction::ZERO;
            }
            Item::Time(Some(time), _) => meter = time,
            _ => {}
        }
    }
}

/// Assemble a score, one part per stream staff. Returns whether a voice had to be left out.
pub(crate) fn assemble(streams: Vec<StreamStaff>, auto_split: bool) -> (Score, bool) {
    let mut dropped = false;
    let mut score = Score::default();
    score.parts.clear();
    for stream in streams {
        let mut voices = stream.voices.into_iter();
        let (mut measures, mut lengths) = lead(voices.next().unwrap_or_default(), auto_split);
        let mut slot = 1;
        for items in voices {
            if !items.iter().any(|item| matches!(item, Item::Note(_))) {
                continue;
            }
            if slot >= 4 {
                dropped = true;
                break;
            }
            follow(items, slot, &mut measures, &mut lengths);
            slot += 1;
        }
        let clef = measures
            .first()
            .and_then(|m| m.clef.clone())
            .unwrap_or(Clef::Treble);
        let mut staff = Staff::new(clef);
        staff.transpose_semitones = stream.transpose_semitones;
        staff.measures = measures;
        let mut part = Part::new(&stream.name, &stream.short_name);
        if let Some(program) = stream.midi_program {
            part.midi_program = program.min(127);
        }
        part.staves.push(staff);
        score.parts.push(part);
    }
    align(&mut score);
    (score, dropped)
}

/// Give every staff the same bars, numbers and bar-wide marks.
fn align(score: &mut Score) {
    let count = score
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .map(|s| s.measures.len())
        .max()
        .unwrap_or(0);
    for staff in score.parts.iter_mut().flat_map(|p| &mut p.staves) {
        staff.measures.resize_with(count, Measure::default);
        for (index, measure) in staff.measures.iter_mut().enumerate() {
            measure.number = u32::try_from(index + 1).unwrap_or(u32::MAX);
        }
    }
    fit_lengths(score, count);
    for index in 0..count {
        let staves = || score.parts.iter().flat_map(|p| &p.staves);
        let marks = || staves().filter_map(|s| s.measures.get(index));
        let left = marks()
            .map(|m| m.barline_left.clone())
            .find(|b| *b != Barline::Normal);
        let right = marks()
            .map(|m| m.barline_right.clone())
            .find(|b| *b != Barline::Normal);
        let volta = marks().find_map(|m| m.volta.clone());
        let navigation = marks().find_map(|m| m.navigation.clone());
        let tempo = marks().find_map(|m| m.tempo);
        for staff in score.parts.iter_mut().flat_map(|p| &mut p.staves) {
            if let Some(measure) = staff.measures.get_mut(index) {
                if let Some(left) = &left {
                    measure.barline_left = left.clone();
                }
                if let Some(right) = &right {
                    measure.barline_right = right.clone();
                }
                measure.volta.clone_from(&volta);
                measure.navigation.clone_from(&navigation);
                measure.tempo = tempo;
            }
        }
    }
    if let Some(first) = score
        .parts
        .first()
        .and_then(|p| p.staves.first())
        .and_then(|s| s.measures.first())
    {
        if let Some(time) = &first.time_sig {
            score.settings.time_signature = time.clone();
        }
        if let Some(key) = &first.key_sig {
            score.settings.key_signature = key.clone();
        }
        if let Some(bpm) = first.tempo {
            score.settings.tempo_bpm = bpm;
        }
    }
}

//! The implementation against the Lean model in `formal/lean`, which proves the
//! properties of the model. `tests/data/formal_vectors.txt` holds the model's
//! answers, printed by `formal/lean/Vectors.lean`.

use super::chord_plan::BeatFraction;
use super::chordal_pad::emit_rest;
use super::commands::split_beats;
use super::duration::Duration;
use super::notation::Barline;
use super::pitch::{Pitch, Step};
use super::repeat::measure_sequence;
use super::score::{Measure, Score, VoltaBracket};

const VECTORS: &str = include_str!("../../tests/data/formal_vectors.txt");

const DURATIONS: [Duration; 10] = [
    Duration::Longa,
    Duration::Breve,
    Duration::Whole,
    Duration::Half,
    Duration::Quarter,
    Duration::Eighth,
    Duration::Sixteenth,
    Duration::ThirtySecond,
    Duration::SixtyFourth,
    Duration::HundredTwentyEighth,
];

fn joined(values: impl IntoIterator<Item = f64>) -> String {
    let values: Vec<String> = values.into_iter().map(|v| v.to_string()).collect();
    values.join(",")
}

fn number(text: &str) -> u64 {
    text.parse().expect("a number in the vector file")
}

fn fraction(text: &str) -> BeatFraction {
    let (n, d) = text.split_once('/').expect("n/d in the vector file");
    BeatFraction {
        numerator: number(n) as u32,
        denominator: number(d) as u32,
    }
}

fn shown(value: Option<BeatFraction>) -> String {
    value.map_or("none".into(), |f| {
        format!("{}/{}", f.numerator, f.denominator)
    })
}

const STEPS: [Step; 7] = [
    Step::C,
    Step::D,
    Step::E,
    Step::F,
    Step::G,
    Step::A,
    Step::B,
];

fn pitch(text: &str) -> Pitch {
    let mut fields = text
        .split(':')
        .map(|field| field.parse::<i16>().expect("pitch"));
    let mut field = || fields.next().expect("step:octave:alter");
    Pitch::with_alter(
        STEPS[field() as usize].clone(),
        field() as i8,
        field() as i8,
    )
}

/// The bar `kind` stands for in `formal/lean/Vectors.lean`.
fn bar(kind: u64) -> Measure {
    let mut measure = Measure::empty(4, 4);
    let ending = |number: u8, numbers: Vec<u8>, kind: &str| {
        Some(VoltaBracket {
            number,
            kind: kind.into(),
            numbers,
        })
    };
    let navigation = |name: &str| Some(name.to_string());
    match kind {
        1 => measure.barline_left = Barline::RepeatStart,
        2 => measure.barline_right = Barline::RepeatEnd,
        3 => {
            measure.barline_left = Barline::RepeatStart;
            measure.barline_right = Barline::RepeatBoth;
        }
        4 => {
            measure.volta = ending(1, Vec::new(), "begin_end");
            measure.barline_right = Barline::RepeatEnd;
        }
        5 => measure.volta = ending(2, Vec::new(), "begin_end"),
        6 => {
            measure.volta = ending(1, vec![1, 2], "begin_end");
            measure.barline_right = Barline::RepeatEnd;
        }
        7 => measure.volta = ending(3, Vec::new(), "begin"),
        8 => measure.volta = ending(3, Vec::new(), "end"),
        9 => measure.navigation = navigation("DaCapo"),
        10 => measure.navigation = navigation("DaCapoAlFine"),
        11 => measure.navigation = navigation("DaCapoAlCoda"),
        12 => measure.navigation = navigation("DalSegnoAlCoda"),
        13 => measure.navigation = navigation("Segno"),
        14 => measure.navigation = navigation("Coda"),
        15 => measure.navigation = navigation("ToCoda"),
        16 => measure.navigation = navigation("Fine"),
        _ => {}
    }
    measure
}

fn played(kinds: &str) -> String {
    let mut score = Score::new("T", 120, 4, 4, 0, 0);
    score.parts[0].staves[0].measures = kinds.split(',').map(|k| bar(number(k))).collect();
    joined(measure_sequence(&score).into_iter().map(|i| i as f64))
}

fn spelled(p: &Pitch) -> String {
    let step = STEPS.iter().position(|s| *s == p.step).expect("a step");
    format!("{step}:{}:{}", p.octave, p.alter)
}

#[test]
fn agrees_with_the_lean_model() {
    let mut checked = 0;
    for line in VECTORS.lines().filter(|line| !line.starts_with('#')) {
        let words: Vec<&str> = line.split(' ').collect();
        let (actual, expected) = match words[0] {
            "span" => {
                let mut voice = Vec::new();
                assert!(emit_rest(number(words[1]) as u32, &mut voice), "{line}");
                let lengths = voice.iter().map(|note| note.duration.beats(0) * 32.0);
                (joined(lengths), words.get(2).copied().unwrap_or(""))
            }
            "beats" => {
                let parts = split_beats(number(words[1]) as u32);
                let lengths = parts.iter().map(|(d, dots)| d.beats(*dots) * 16.0);
                (joined(lengths), words.get(2).copied().unwrap_or(""))
            }
            "ticks" => {
                let duration = &DURATIONS[number(words[1]) as usize];
                let ticks = duration.to_ticks(number(words[2]) as u8);
                (ticks.to_string(), words[3])
            }
            "new" => {
                let value = BeatFraction::new(number(words[1]), number(words[2]));
                (shown(value), words[3])
            }
            "add" => {
                let value = fraction(words[1]).add(fraction(words[2]));
                (shown(value), words[3])
            }
            "respell" => {
                let original = pitch(words[2]);
                (spelled(&original.respell(words[1] == "1")), words[3])
            }
            "next" => (spelled(&pitch(words[1]).next_enharmonic()), words[2]),
            "sequence" => (played(words[1]), words.get(2).copied().unwrap_or("")),
            other => panic!("unknown vector {other}"),
        };
        assert_eq!(actual, expected, "{line}");
        checked += 1;
    }
    assert!(checked > 6000, "only {checked} vectors");
}

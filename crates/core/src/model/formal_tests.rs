//! The implementation against the Lean model in `formal/lean`, which proves the
//! properties of the model. `tests/data/formal_vectors.txt` holds the model's
//! answers, printed by `formal/lean/Vectors.lean`.

use super::chord_plan::BeatFraction;
use super::chordal_pad::emit_rest;
use super::commands::split_beats;
use super::duration::Duration;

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
            other => panic!("unknown vector {other}"),
        };
        assert_eq!(actual, expected, "{line}");
        checked += 1;
    }
    assert!(checked > 800, "only {checked} vectors");
}

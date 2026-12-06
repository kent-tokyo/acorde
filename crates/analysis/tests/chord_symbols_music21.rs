//! Chord-symbol figures agree with music21 10.5.2's
//! `harmony.chordSymbolFigureFromChord(chord, True)` on every chord of the
//! chord-identity oracle (`scripts/generate_music21_chord_symbol_oracle.py`).
//! music21 raises `IntervalException` on 5 chords whose tones would need more
//! than four sharps or flats; Acorde refuses them.

use acorde_analysis::{SpelledChord, chord_symbol_figure_from_chord};
use acorde_core::{Pitch, Step};

fn pitch(text: &str) -> Pitch {
    let mut chars = text.chars();
    let step = match chars.next().unwrap() {
        'C' => Step::C,
        'D' => Step::D,
        'E' => Step::E,
        'F' => Step::F,
        'G' => Step::G,
        'A' => Step::A,
        'B' => Step::B,
        other => panic!("step {other}"),
    };
    let rest: String = chars.collect();
    let sharps = rest.chars().filter(|c| *c == '#').count() as i8;
    let flats = rest.chars().filter(|c| *c == '-').count() as i8;
    let mut pitch = Pitch::new(step, rest.trim_start_matches(['#', '-']).parse().unwrap());
    pitch.alter = sharps - flats;
    pitch
}

#[test]
fn chord_symbol_figures_match_music21() {
    let oracle = include_str!("fixtures/music21_chord_symbols.tsv");
    let mut rows = 0;
    let mut mismatches = Vec::new();
    for line in oracle.lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let chord = SpelledChord::new(fields[0].split(' ').map(pitch).collect());
        let actual = match chord_symbol_figure_from_chord(&chord) {
            Ok(found) => format!("{}\t{}", found.figure, found.kind),
            Err(_) => "ERROR\tIntervalException".to_string(),
        };
        let expected = format!("{}\t{}", fields[1], fields[2]);
        rows += 1;
        if actual != expected {
            mismatches.push(format!(
                "{}: music21 {expected} / Acorde {actual}",
                fields[0]
            ));
        }
    }
    assert!(rows > 5_000, "{rows} rows");
    assert!(
        mismatches.is_empty(),
        "{} of {rows} chords differ:\n{}",
        mismatches.len(),
        mismatches
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

//! Chord-symbol figures realize as music21 10.5.2's `harmony.ChordSymbol(figure)`
//! realizes them (`scripts/generate_music21_chord_symbol_realization_oracle.py`):
//! pitches in music21's order, root, bass and chord kind, and the same
//! refusals.

use acorde_analysis::realize_chord_symbol;

#[test]
fn chord_symbols_realize_as_music21_does() {
    let oracle = include_str!("fixtures/music21_chord_symbol_realizations.tsv");
    let mut rows = 0;
    let mut mismatches = Vec::new();
    for line in oracle.lines().filter(|l| !l.starts_with("# music21")) {
        let fields: Vec<&str> = line.split('\t').collect();
        let expected = fields[1..].join("\t");
        let actual = match realize_chord_symbol(fields[0]) {
            Err(error) => format!("!{}", error.music21_exception()),
            Ok(cs) => {
                let name = |p: &acorde_core::Pitch| {
                    format!("{}{}", acorde_analysis::pitch_name(p), p.octave)
                };
                [
                    cs.pitch_names().join(" "),
                    name(&cs.root),
                    name(&cs.bass),
                    cs.kind.unwrap_or_default(),
                ]
                .join("\t")
            }
        };
        rows += 1;
        if actual != expected {
            mismatches.push(format!(
                "{}: music21 {expected:?}, Acorde {actual:?}",
                fields[0]
            ));
        }
    }
    assert!(rows > 11_000);
    assert!(
        mismatches.is_empty(),
        "{} of {rows} figures differ:\n{}",
        mismatches.len(),
        mismatches[..mismatches.len().min(40)].join("\n")
    );
}

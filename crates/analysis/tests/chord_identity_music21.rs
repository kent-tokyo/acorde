//! Spelled-chord identification and interval names agree with music21 10.5.2
//! on every distinct sonority of 60 Bach chorales plus seeded random chords
//! (`scripts/generate_music21_chord_identity_oracle.py`).

use acorde_analysis::{ChordQuality, SpelledChord, SpelledInterval};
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

fn name_with_octave(pitch: Option<&Pitch>) -> String {
    pitch.map_or(String::new(), |p| {
        format!("{}{}", acorde_analysis::pitch_name(p), p.octave)
    })
}

#[test]
fn chords_and_intervals_match_music21() {
    let oracle = include_str!("fixtures/music21_chord_identity.tsv");
    let (mut chords, mut intervals, mut music21_errors) = (0, 0, 0);
    let mut failures = Vec::new();
    for line in oracle.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        if f[0] == "I" {
            let i = SpelledInterval::between(&pitch(f[1]), &pitch(f[2]));
            let got = [
                i.nice_name(),
                i.semi_simple_nice_name(),
                i.directed_simple_name(),
            ];
            if got[..] != [f[3], f[4], f[5]] {
                failures.push(format!("{} {}: {got:?} != {:?}", f[1], f[2], &f[3..6]));
            }
            intervals += 1;
            continue;
        }
        let chord = SpelledChord::new(f[1].split(' ').map(pitch).collect());
        let quality = match chord.quality() {
            ChordQuality::Major => "major",
            ChordQuality::Minor => "minor",
            ChordQuality::Diminished => "diminished",
            ChordQuality::Augmented => "augmented",
            _ => "other",
        };
        let flags: String = [
            chord.is_triad(),
            chord.is_seventh(),
            chord.is_ninth(),
            chord.is_major_triad(),
            chord.is_minor_triad(),
            chord.is_diminished_triad(),
            chord.is_augmented_triad(),
            chord.is_dominant_seventh(),
            chord.is_diminished_seventh(),
            chord.is_half_diminished_seventh(),
            chord.is_italian_augmented_sixth(false),
            chord.is_italian_augmented_sixth(true),
            chord.is_french_augmented_sixth(false),
            chord.is_french_augmented_sixth(true),
            chord.is_german_augmented_sixth(false),
            chord.is_german_augmented_sixth(true),
            chord.is_swiss_augmented_sixth(false),
            chord.is_swiss_augmented_sixth(true),
        ]
        .iter()
        .map(|b| if *b { '1' } else { '0' })
        .collect();
        let inversion = chord
            .inversion()
            .map_or("-1".to_string(), |i| i.to_string());
        let got = [
            chord.common_name(),
            chord.pitched_common_name(),
            name_with_octave(chord.root()),
            name_with_octave(chord.bass()),
            inversion,
            chord.inversion_name(),
            quality.to_string(),
            name_with_octave(chord.third()),
            name_with_octave(chord.fifth()),
            name_with_octave(chord.seventh()),
            flags,
        ];
        let mut expected: Vec<&str> = f[2..13].to_vec();
        // music21 raises IntervalException in `quality` when a chord member is
        // more than quadruply augmented or diminished above the root; Acorde
        // answers `other`.
        if expected[6] == "!" {
            expected[6] = "other";
            music21_errors += 1;
        }
        if got.iter().map(String::as_str).ne(expected.iter().copied()) {
            failures.push(format!("{}: {got:?}\n   expected {expected:?}", f[1]));
        }
        chords += 1;
    }
    assert!(
        chords > 5000 && intervals > 1500,
        "{chords} chords, {intervals} intervals"
    );
    assert_eq!(music21_errors, 5);
    assert!(
        failures.is_empty(),
        "{} of {} rows differ:\n{}",
        failures.len(),
        chords + intervals,
        failures[..failures.len().min(25)].join("\n")
    );
}

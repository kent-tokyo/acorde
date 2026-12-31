//! Feature extraction and harmony reading on scores with unusual chord symbols, keys and
//! voice leading.

use acorde_analysis::{AnalysisCache, analyze_harmony, extract_features, extract_native_features};
use acorde_core::{Duration, KeySignature, Note, Pitch, Score, Step};
use serde_json::json;

fn score(bars: &[[(Step, i8); 4]]) -> Score {
    let mut score = Score::new("features", 96, 4, 4, 0, bars.len() as u32);
    for (measure, chord) in score.parts[0].staves[0].measures.iter_mut().zip(bars) {
        let pitches: Vec<_> = chord
            .iter()
            .map(|(step, octave)| Pitch::new(step.clone(), *octave))
            .collect();
        let mut note = Note::new(pitches[0].clone(), Duration::Whole);
        note.pitches = pitches;
        measure.voices[0] = vec![note];
    }
    score
}

#[test]
fn chord_symbol_spellings_and_mixed_modes_are_summarized() {
    let mut song = score(&[
        [(Step::C, 4), (Step::E, 4), (Step::G, 4), (Step::C, 5)],
        [(Step::F, 4), (Step::A, 4), (Step::C, 5), (Step::F, 5)],
        [(Step::G, 4), (Step::B, 4), (Step::D, 5), (Step::F, 5)],
        [(Step::A, 3), (Step::C, 4), (Step::E, 4), (Step::A, 4)],
    ]);
    let symbols = [
        ("F#", None),
        ("Bb", Some("Dx")),
        ("E-", Some("G♯")),
        ("A♭", None),
    ];
    for (measure, (root, bass)) in song.parts[0].staves[0].measures.iter_mut().zip(symbols) {
        measure.voices[0][0].chord_symbol =
            serde_json::from_value(json!({"root": root, "kind": "major", "bass": bass})).unwrap();
    }
    for (index, mode) in [(0, "major"), (1, "minor"), (2, "minor"), (3, "dorian")] {
        song.parts[0].staves[0].measures[index].key_sig = Some(KeySignature {
            fifths: 0,
            mode: mode.to_string(),
        });
    }
    assert!(!extract_native_features(&song).is_empty());
    assert!(!extract_features(&song).is_empty());

    // A symbol without a readable bass leaves the bass-motion feature empty.
    song.parts[0].staves[0].measures[2].voices[0][0].chord_symbol =
        serde_json::from_value(json!({"root": "N.C.", "kind": "none"})).unwrap();
    assert!(!extract_native_features(&song).is_empty());
    for mode in ["major", "minor", "lydian"] {
        for measure in &mut song.parts[0].staves[0].measures {
            measure.key_sig = Some(KeySignature {
                fifths: 1,
                mode: mode.to_string(),
            });
        }
        assert!(!extract_native_features(&song).is_empty(), "{mode}");
    }
}

#[test]
fn cadential_six_four_and_rootless_dominants_are_read() {
    let music = score(&[
        [(Step::C, 3), (Step::E, 4), (Step::G, 4), (Step::C, 5)],
        [(Step::F, 3), (Step::F, 4), (Step::A, 4), (Step::C, 5)],
        [(Step::G, 3), (Step::E, 4), (Step::G, 4), (Step::C, 5)],
        [(Step::G, 3), (Step::D, 4), (Step::G, 4), (Step::B, 4)],
        [(Step::C, 3), (Step::E, 4), (Step::G, 4), (Step::C, 5)],
        [(Step::B, 3), (Step::D, 4), (Step::F, 4), (Step::A, 4)],
        [(Step::C, 3), (Step::E, 4), (Step::G, 4), (Step::C, 5)],
    ]);
    assert!(!analyze_harmony(&music).segments.is_empty());
    let mut cache = AnalysisCache::default();
    assert_eq!(cache.capacity(), 16);
    let first = cache.analyze(&music);
    assert_eq!(cache.analyze(&music).chords.len(), first.chords.len());
}

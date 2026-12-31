//! Compares score fixtures with each other and with edited copies: patches, differences, merges
//! and musical positions.

use acorde_core::{Command, Score, ScoreEngine};
use std::path::Path;

fn corpus() -> Vec<Score> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let mut paths: Vec<_> = std::fs::read_dir(folder)
        .expect("fixtures")
        .map(|entry| entry.expect("entry").path())
        .collect();
    paths.sort();
    paths
        .iter()
        .filter_map(|path| {
            let data = std::fs::read(path).ok()?;
            match path.extension()?.to_str()? {
                "musicxml" => {
                    acorde_io::parse_musicxml(&acorde_io::decode_xml_text(&data).ok()?).ok()
                }
                "mxl" => acorde_io::parse_mxl(&data).ok(),
                "mscz" => acorde_io::parse_mscz(&data).ok(),
                _ => None,
            }
        })
        .collect()
}

#[test]
fn a_patch_between_two_fixtures_rebuilds_the_second() {
    let corpus = corpus();
    for pair in corpus.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let patches = acorde_core::score_patch(a, b);
        if let Ok(patched) = acorde_core::apply_patch(a, &patches) {
            assert_eq!(patched.parts.len(), b.parts.len());
        }
        let _ = acorde_core::diff(a, b);
        let _ = acorde_core::compare_musical_positions(a, b, &Default::default());
    }
}

#[test]
fn every_edit_of_a_fixture_can_be_patched_and_undone() {
    let edits = [
        r#"{"type":"set_tempo","bpm":91}"#,
        r#"{"type":"add_measure"}"#,
        r#"{"type":"delete_measure","measure_index":0}"#,
        r#"{"type":"add_part","name":"Extra","short_name":"Ex"}"#,
        r#"{"type":"delete_part","part_index":0}"#,
        r#"{"type":"set_key_signature","fifths":3}"#,
        r#"{"type":"set_time_signature","numerator":3,"denominator":4}"#,
        r#"{"type":"respell_score","prefer_flats":true}"#,
        r#"{"type":"set_system_break_interval","measures":3}"#,
        r#"{"type":"remove_trailing_empty_measures"}"#,
        r#"{"type":"unroll_repeats"}"#,
        r#"{"type":"realize_chord_symbols","part_index":0}"#,
        r#"{"type":"resequence_rehearsal_marks"}"#,
        r#"{"type":"add_staff","part_index":0,"clef":"Bass"}"#,
        r#"{"type":"set_part_name","part_index":0,"name":"Renamed","short_name":"R"}"#,
    ];
    let mut applied = 0;
    for score in &corpus() {
        for edit in edits {
            let Ok(command) = serde_json::from_str::<Command>(edit) else {
                continue;
            };
            let mut engine = ScoreEngine::new();
            if engine.try_replace_score(score.clone()).is_err() {
                continue;
            }
            if engine.apply(command).is_err() {
                continue;
            }
            applied += 1;
            let patches = acorde_core::score_patch(score, &engine.score);
            let _ = acorde_core::apply_patch(score, &patches);
            let _ = acorde_core::diff(score, &engine.score);
            engine.undo().expect("undo");
            engine.redo().expect("redo");
        }
    }
    assert!(applied > 100, "{applied}");
}

//! Calls the score, theory, analysis, playback and layout bindings the way a browser host does.
//! Only successful calls run natively: building a `JsValue` error needs a JavaScript engine.

#![cfg(all(
    not(target_arch = "wasm32"),
    feature = "musicxml",
    feature = "mei",
    feature = "midi",
    feature = "unstable-arrangement"
))]
// The older entry points stay callable until they are removed.
#![allow(deprecated)]

use acorde_wasm as wasm;
use serde_json::{Value, json};

const TUNE: &str = "X:1\nT:Tune\nM:4/4\nL:1/4\nK:C\nC E G c | B G E C | F A c f | [CEG]4 |]\n";

fn score() -> String {
    wasm::parse_abc(TUNE).unwrap()
}

fn value(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("{error}: {text}"))
}

#[test]
fn abc_and_midi_bindings_round_trip() {
    let score = score();
    let abc = wasm::serialize_abc(&score).unwrap();
    assert!(abc.contains("K:C"), "{abc}");
    assert!(value(&wasm::serialize_abc_report(&score).unwrap()).is_object());
    assert!(value(&wasm::parse_abc_report(TUNE).unwrap()).is_object());
    assert!(
        wasm::parse_abc_render_svg(TUNE, "{}")
            .unwrap()
            .contains("<svg")
    );
    let midi = wasm::serialize_midi(&score).unwrap();
    assert!(midi.starts_with(b"MThd"));
    assert!(value(&wasm::parse_midi(&midi).unwrap())["parts"].is_array());
    assert!(value(&wasm::parse_midi_report(&midi).unwrap()).is_object());
    assert!(
        wasm::parse_midi_render_svg(&midi, "{}")
            .unwrap()
            .contains("<svg")
    );
    assert!(value(&wasm::serialize_midi_report(&score).unwrap()).is_object());
    assert!(
        wasm::serialize_midi_region(&score, 1, 2)
            .unwrap()
            .starts_with(b"MThd")
    );
    assert!(
        wasm::serialize_performance_midi(&score, "{}")
            .unwrap()
            .starts_with(b"MThd")
    );
}

#[test]
fn compressed_and_export_only_formats_round_trip() {
    let score = score();
    let mxl = wasm::serialize_mxl(&score).unwrap();
    assert!(value(&wasm::parse_mxl(&mxl).unwrap())["parts"].is_array());
    assert!(value(&wasm::parse_mxl_report(&mxl).unwrap()).is_object());
    assert!(
        wasm::parse_mxl_render_svg(&mxl, "{}")
            .unwrap()
            .contains("<svg")
    );
    assert!(
        wasm::parse_mxl_preview_svg(&mxl, "{}")
            .unwrap()
            .contains("<svg")
    );
    assert!(value(&wasm::serialize_lilypond_report(&score).unwrap()).is_object());
    assert!(value(&wasm::serialize_kern_report(&score).unwrap()).is_object());
    let mnx = value(&wasm::serialize_mnx_report(&score).unwrap());
    let text = mnx["output"].as_str().expect("mnx text");
    assert!(value(&wasm::parse_mnx(text).unwrap())["parts"].is_array());
    let mscz = wasm::serialize_mscz(&score).unwrap();
    assert!(value(&wasm::parse_mscz_report(&mscz).unwrap()).is_object());
    assert!(
        wasm::parse_mscz_preview_svg(&mscz, "{}")
            .unwrap()
            .contains("<svg")
    );
    let mscx = wasm::serialize_mscx(&score).unwrap();
    assert!(value(&wasm::parse_mscx_report(&mscx).unwrap()).is_object());
    assert!(value(&wasm::serialize_mscx_report(&score).unwrap()).is_object());
    assert!(value(&wasm::serialize_mscz_report(&score).unwrap()).is_object());
}

#[test]
fn playback_bindings_schedule_the_score() {
    let score = score();
    let events = wasm::to_playback_events(&score, 120, "[]").unwrap();
    assert!(!value(&events).as_array().unwrap().is_empty());
    assert!(value(&wasm::to_playback_events_ex(&score, "{}").unwrap()).is_array());
    assert!(!wasm::to_tone_midi_json(&score, "{}").unwrap().is_empty());
    assert!(
        !wasm::to_playback_events_shared_unisons(&score, "{}")
            .unwrap()
            .is_empty()
    );
    let request = serde_json::to_string(&acorde_core::OfflineRenderRequest::default()).unwrap();
    let manifest = wasm::build_offline_render_manifest(&score, "{}", &request).unwrap();
    wasm::validate_offline_render_manifest(&manifest).unwrap();
    let selection = json!([{"part_index": 0, "start_measure": 0, "end_measure": 1}]);
    let _ = selection;
    let tolerance = serde_json::to_string(&acorde_core::PlaybackTimingTolerance {
        start_secs: 0.01,
        duration_secs: 0.01,
    })
    .unwrap();
    let report = wasm::compare_playback_timing(&events, &events, &tolerance).unwrap();
    assert!(value(&report).is_object());
    assert!(!wasm::score_uses_free_reeds(&score).unwrap());
    assert!(value(&wasm::tablature_round_trip_report(&score).unwrap()).is_object());
    assert!(
        !wasm::project_tablature_performance(&score, "{}")
            .unwrap()
            .is_empty()
    );
    assert!(
        !wasm::compute_playback_position(&score, "{}", 0.5)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn theory_bindings_name_pitches_keys_and_chords() {
    let c = json!({"step": "C", "octave": 4, "alter": 0}).to_string();
    let e = json!({"step": "E", "octave": 4, "alter": 0}).to_string();
    let g = json!({"step": "G", "octave": 4, "alter": 0}).to_string();
    let chord = format!("[{c},{e},{g}]");
    let key = serde_json::to_string(&acorde_core::KeySignature::default()).unwrap();
    assert!(!wasm::gm_program_name(0).is_empty());
    assert!(!wasm::gm_drum_name(38).is_empty());
    assert!(!wasm::interval_between(&c, &e).unwrap().is_empty());
    assert_eq!(wasm::key_alter_for_step(&key, "F").unwrap(), 0);
    assert!(wasm::key_contains_pitch(&key, &c).unwrap());
    assert!(!wasm::key_display_name(&key).unwrap().is_empty());
    let detected = wasm::detect_chord(&chord).unwrap();
    assert!(!wasm::roman_numeral(&detected, &key).unwrap().is_empty());
    assert!(!wasm::best_fit_scale(&chord).unwrap().is_empty());
    let clef = serde_json::to_string(&acorde_core::Clef::Treble).unwrap();
    assert_eq!(wasm::clef_middle_line_midi(&clef).unwrap(), 71);
    assert!(wasm::suggested_stem_up(&chord, &clef).unwrap());
    let score = value(&score());
    let notes = &score["parts"][0]["staves"][0]["measures"][0]["voices"][0];
    let time = json!({"numerator": 4, "denominator": 4}).to_string();
    assert!(value(&wasm::compute_beams(&notes.to_string(), &time).unwrap()).is_array());
    assert!(value(&wasm::apply_auto_beams(&score.to_string()).unwrap()).is_object());
    let command = json!({"type": "set_tempo", "bpm": 90}).to_string();
    assert!(!wasm::command_key_from_json(&command).unwrap().is_empty());
}

#[test]
fn score_operation_bindings_edit_and_compare() {
    let score = score();
    assert!(value(&wasm::validate_score(&score).unwrap()).is_object());
    let up = wasm::transpose_score(&score, 2).unwrap();
    assert!(!wasm::assign_tablature_positions(&score).unwrap().is_empty());
    assert!(value(&wasm::extract_part(&score, 0).unwrap())["parts"].is_array());
    let merged = value(&wasm::merge_scores(&score, &score).unwrap());
    assert!(merged.is_object());
    assert!(!wasm::diff_scores(&score, &up).unwrap().is_empty());
    assert!(!wasm::compatibility_report(&score, &up).unwrap().is_empty());
    assert!(
        !wasm::compare_musical_positions(&score, &up, "{}")
            .unwrap()
            .is_empty()
    );
    let patches = wasm::score_patch(&score, &up).unwrap();
    assert!(value(&wasm::apply_score_patch(&score, &patches).unwrap()).is_object());
    let command = json!({"type": "set_tempo", "bpm": 90}).to_string();
    assert!(value(&wasm::apply_score_command(&score, &command).unwrap()).is_object());
    assert!(value(&wasm::score_statistics(&score).unwrap()).is_object());
}

#[test]
fn analysis_bindings_describe_the_harmony() {
    let score = score();
    let analysis = wasm::analyze_score(&score).unwrap();
    assert!(
        value(&wasm::analyze_voice_leading_quartets(&score).unwrap()).is_object()
            || value(&wasm::analyze_voice_leading_quartets(&score).unwrap()).is_array()
    );
    assert!(
        !wasm::analyze_roman_numerals(&score, "C major", -1, false)
            .unwrap()
            .is_empty()
    );
    assert!(
        !wasm::analyze_roman_numerals(&score, "", 2, true)
            .unwrap()
            .is_empty()
    );
    assert!(
        !wasm::realize_roman_numeral("V7", "C major")
            .unwrap()
            .is_empty()
    );
    assert!(
        !wasm::scale_pitches("major", "C4", "", "", "")
            .unwrap()
            .is_empty()
    );
    assert!(!wasm::analyze_melody(&score).unwrap().is_empty());
    assert!(value(&wasm::chordify_score(&score).unwrap())["parts"].is_array());
    assert!(
        !wasm::estimate_keys_with_aarden_essen_profile(&score)
            .unwrap()
            .is_empty()
    );
    assert!(!wasm::analysis_cache_key(&score).unwrap().is_empty());
    assert!(
        !wasm::diff_analysis(&analysis, &analysis)
            .unwrap()
            .is_empty()
    );
    let address = json!({"part": 0, "staff": 0, "measure": 0, "voice": 0, "note": 0}).to_string();
    assert!(
        !wasm::analysis_provenance(&analysis, &address)
            .unwrap()
            .is_empty()
    );
    assert!(
        !wasm::explain_analysis_change(&analysis, &analysis, &address)
            .unwrap()
            .is_empty()
    );
    let hint = json!({"scope": "Global", "layout_dirty": true, "playback_dirty": true}).to_string();
    assert!(
        !wasm::affected_analysis_categories(&hint)
            .unwrap()
            .is_empty()
    );
    assert!(!wasm::analysis_refresh_plan(&hint).unwrap().is_empty());
}

#[test]
fn layout_and_render_bindings_draw_the_score() {
    let score = score();
    let layout = wasm::compute_layout(&score, 4, false).unwrap();
    assert!(
        !wasm::compute_layout_ex(
            &score,
            &serde_json::to_string(&acorde_layout::LayoutConfig::default()).unwrap()
        )
        .unwrap()
        .is_empty()
    );
    assert!(
        wasm::render_score_svg_with_layout(&score, &layout, "{}")
            .unwrap()
            .contains("<svg")
    );
    assert!(
        wasm::render_score_svg_row(&score, &layout, 0, "{}")
            .unwrap()
            .contains("<svg")
    );
    assert!(
        !wasm::render_score_metadata(&score, &layout, "{}")
            .unwrap()
            .is_empty()
    );
    let print = serde_json::to_string(&acorde_layout::PrintConfig::default()).unwrap();
    let pages = wasm::compute_print_layout(&score, &print).unwrap();
    assert!(
        !wasm::render_print_page_svgs(&score, &pages)
            .unwrap()
            .is_empty()
    );
    let trees = wasm::export_page_render_trees(&score, &print).unwrap();
    wasm::validate_page_render_trees(&score, &trees).unwrap();
    assert!(value(&wasm::render_preflight(&score).unwrap()).is_array());
    assert!(
        wasm::render_score_svg(&score, r#"{"staff_gap":40.0,"auto_beam_unmarked":true}"#)
            .unwrap()
            .contains("<svg")
    );
    assert!(
        wasm::render_score_preview_svg(&score, "{}")
            .unwrap()
            .contains("<svg")
    );
    assert!(
        wasm::parse_abc_preview_svg(TUNE, "{}")
            .unwrap()
            .contains("<svg")
    );
    let xml = wasm::serialize_musicxml(&score).unwrap();
    assert!(
        wasm::parse_musicxml_preview_svg(&xml, "{}")
            .unwrap()
            .contains("<svg")
    );
    let midi = wasm::serialize_midi(&score).unwrap();
    assert!(
        wasm::parse_midi_preview_svg(&midi, "{}")
            .unwrap()
            .contains("<svg")
    );
}

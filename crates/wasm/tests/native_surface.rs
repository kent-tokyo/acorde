//! Success paths of bindings that no other native test reaches. Error paths build a
//! `JsValue`, which only exists under wasm, so they are covered by the browser tests.
#![cfg(all(feature = "musicxml", feature = "midi", feature = "soundfont"))]

use acorde_wasm as bindings;
use serde_json::{Value, json};

const XML: &str = include_str!("../../../tests/fixtures/simple.musicxml");
const SOUNDFONT: &[u8] =
    include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2");

fn score_json() -> String {
    bindings::parse_musicxml(XML).expect("fixture parses")
}

fn value(text: String) -> Value {
    serde_json::from_str(&text).expect("JSON")
}

#[test]
fn analysis_bindings_report_the_scores_fingerprint_and_results() {
    let score = score_json();
    let fingerprint = value(bindings::analyze_voice_leading_quartets(&score).expect("quartets"))
        ["score_fingerprint"]
        .clone();
    assert!(fingerprint.is_string());
    for (key, radius) in [("C major", -1), ("", 1), ("", -1)] {
        let report = value(
            bindings::analyze_roman_numerals(&score, key, radius, true).expect("roman numerals"),
        );
        assert_eq!(report["score_fingerprint"], fingerprint);
        assert!(report["roman_numerals"].is_array());
    }
    for report in [
        bindings::analyze_melody(&score).expect("melody"),
        bindings::analyze_harmony(&score).expect("harmony"),
    ] {
        assert_eq!(value(report)["score_fingerprint"], fingerprint);
    }
    assert!(value(bindings::analyze_score(&score).expect("analysis")).is_object());
    assert!(
        value(bindings::estimate_keys_with_aarden_essen_profile(&score).expect("keys")).is_array()
    );
    let selected =
        value(bindings::select_score(&score, r#"{"parts":[0],"voices":[0]}"#).expect("selection"));
    assert_eq!(selected["parts"].as_array().map(Vec::len), Some(1));
    let chordified = value(bindings::chordify_score(&score).expect("chordify"));
    assert!(chordified["parts"].is_array());
    assert!(
        !bindings::analysis_cache_key(&score)
            .expect("key")
            .is_empty()
    );

    let numeral = value(bindings::realize_roman_numeral("V7", "G major").expect("V7"));
    assert_eq!(numeral["pitches"], json!(["D5", "F#5", "A5", "C6"]));
    for direction in ["", "asc", "desc", "bi"] {
        let scale =
            value(bindings::scale_pitches("major", "D4", "D4", "D5", direction).expect("scale"));
        assert_eq!(scale["kind"], "major");
        assert!(scale["pitches"].as_array().is_some_and(|p| p.len() >= 8));
    }
}

#[test]
fn the_analysis_cache_counts_hits_and_reports_edits() {
    let score = score_json();
    let mut cache = bindings::AnalysisCache::new(4).expect("cache");
    assert!(cache.is_empty());
    assert_eq!(cache.capacity(), 4);
    let first = cache.analyze(&score).expect("analyze");
    assert_eq!(cache.analyze(&score).expect("again"), first);
    assert_eq!(cache.len(), 1);
    let batch = format!("[{score},{score}]");
    assert_eq!(
        value(cache.analyze_batch(&batch).expect("batch"))
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    let mut edited: acorde_core::Score = serde_json::from_str(&score).expect("score");
    edited.parts[0].staves[0].measures[0].voices[0].clear();
    let edited = serde_json::to_string(&edited).expect("json");
    let hint = r#"{"scope":"Global","layout_dirty":true,"playback_dirty":true}"#.to_string();
    assert!(value(cache.analyze_after_edit(&score, &edited).expect("edit")).is_object());
    assert!(
        value(
            cache
                .analyze_after_edit_with_diff(&score, &first, &edited)
                .expect("diff")
        )
        .is_object()
    );
    assert!(
        value(
            cache
                .analyze_selected_after_edit(&score, &first, &edited, "[]")
                .expect("selected")
        )
        .is_object()
    );
    assert!(
        value(
            cache
                .analyze_after_edit_with_hint(&score, &first, &edited, &hint)
                .expect("hinted")
        )
        .is_object()
    );
    assert!(value(bindings::affected_analysis_categories(&hint).expect("affected")).is_array());
    assert!(value(bindings::analysis_refresh_plan(&hint).expect("plan")).is_object());
    let address = r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":0}"#;
    assert!(value(bindings::analysis_provenance(&first, address).expect("provenance")).is_array());
    assert!(value(bindings::diff_analysis(&first, &first).expect("diff")).is_object());
    assert!(
        value(bindings::explain_analysis_change(&first, &first, address).expect("explain"))
            .is_object()
    );
    assert!(value(cache.stats().expect("stats")).is_object());
    cache.reset_stats();
    let _ = cache.invalidate(&score).expect("invalidate");
    cache.clear();
    assert!(cache.is_empty());
}

#[test]
fn playback_bindings_schedule_validate_and_synthesize() {
    let score = score_json();
    let events = bindings::to_playback_events_ex(&score, "{}").expect("events");
    let count = value(events.clone())
        .as_array()
        .map(Vec::len)
        .expect("array");
    assert!(count > 0);
    #[allow(deprecated)]
    let legacy = bindings::to_playback_events(&score, 0, "[]").expect("legacy");
    assert_eq!(value(legacy).as_array().map(Vec::len), Some(count));
    assert!(value(bindings::to_tone_midi_json(&score, "{}").expect("tone"))["tracks"].is_array());
    assert!(
        value(bindings::to_playback_events_shared_unisons(&score, "{}").expect("unisons"))
            .is_array()
    );
    let request =
        serde_json::to_string(&acorde_core::OfflineRenderRequest::default()).expect("request");
    let manifest =
        bindings::build_offline_render_manifest(&score, "{}", &request).expect("manifest");
    bindings::validate_offline_render_manifest(&manifest).expect("valid");
    let selections = r#"[{"start":{"part":0,"staff":0,"measure":0,"voice":0,"note":0},"end":{"part":0,"staff":0,"measure":0,"voice":0,"note":0}}]"#;
    let fragment = bindings::extract_score_fragment(&score, selections).expect("fragment");
    assert!(value(fragment).is_object());
    let report = value(
        bindings::compare_playback_timing(
            &events,
            &events,
            r#"{"start_secs":0.0,"duration_secs":0.0}"#,
        )
        .expect("compare"),
    );
    assert_eq!(report["mismatches"], json!([]));
    assert!(value(bindings::project_tablature_performance(&score, "{}").expect("tab")).is_object());
    assert!(value(bindings::tablature_round_trip_report(&score).expect("round trip")).is_object());
    assert!(
        value(bindings::compute_playback_position(&score, "{}", 0.0).expect("at 0")).is_object()
    );
    assert!(
        value(bindings::compute_playback_position(&score, "{}", -1.0).expect("before")).is_null()
    );
    assert!(!bindings::score_uses_free_reeds(&score).expect("reeds"));
    assert!(
        value(bindings::soundfont_preset_snapshot(SOUNDFONT, "test", 0, 0).expect("snapshot"))
            .is_object()
    );

    let mut synth =
        bindings::ScoreSynth::new(&score, r#"{"sound":"dry","reverb":0.2}"#, SOUNDFONT, 22_050)
            .expect("synth");
    assert!(synth.duration_secs() > 1.0);
    assert!(synth.count_in_beats() > 0 && synth.count_in_beat_secs() > 0.0);
    let (mut left, mut right) = (vec![0.0; 512], vec![0.0; 512]);
    assert_eq!(synth.render(&mut left, &mut right), 512);
    assert!(synth.position_secs() > 0.0);
    synth.set_rate(2.0);
    synth.set_looping(true);
    synth.set_range_secs(0.0, 0.5);
    synth.set_range_secs(1.0, 0.0);
    synth.set_part_gain(0, 0.5);
    synth.set_metronome_gain(0.5);
    synth.set_master_volume(0.5);
    synth.seek_secs(0.0);
    assert!(value(synth.sounding_notes_json(0.0)).is_array());
    let rich = bindings::ScoreSynth::new(&score, "", SOUNDFONT, 22_050).expect("rich");
    assert!(rich.duration_secs() > 1.0);
}

#[test]
fn accordion_bindings_return_a_result_object() {
    let score = score_json();
    let solo = serde_json::to_string(&acorde_core::AccordionSoloOptions::default()).expect("json");
    let edition = json!({
        "pattern": "bass-pulse",
        "bass_buttons": 120,
        "selection": {"chords": [], "bass_mode": "standard-bass"},
    })
    .to_string();
    for result in [
        bindings::arrange_accordion_solo(&score, &solo).expect("solo"),
        bindings::arrange_accordion_edition(&score, &edition).expect("edition"),
    ] {
        assert!(value(result).is_object());
    }
}

#[cfg(feature = "export-formats")]
#[test]
fn export_format_bindings_write_reports_and_archives() {
    let score = score_json();
    let mxl = bindings::serialize_mxl(&score).expect("mxl");
    assert!(value(bindings::parse_mxl(&mxl).expect("reopen"))["parts"].is_array());
    assert!(value(bindings::parse_mxl_report(&mxl).expect("report"))["score"].is_object());
    assert!(
        bindings::parse_mxl_preview_svg(&mxl, "{}")
            .expect("preview")
            .contains("<svg")
    );
    for report in [
        bindings::serialize_lilypond_report(&score).expect("lilypond"),
        bindings::serialize_kern_report(&score).expect("kern"),
    ] {
        assert!(value(report)["output"].is_string());
    }
}

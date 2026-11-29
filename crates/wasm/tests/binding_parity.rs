#![cfg(not(all(
    feature = "playback-only",
    not(any(feature = "full", feature = "viewer"))
)))]
//! Bindings return the native result serialized as JSON, so a browser host gets the same
//! answer as a native caller.

#[cfg(feature = "unstable-arrangement")]
use serde_json::Value;
use serde_json::json;

fn score_json() -> String {
    acorde_wasm::parse_abc("X:1\nM:4/4\nL:1/4\nK:C\nC E G2 | z4 | F A c2 | z4 | G B d f | c4 |\n")
        .unwrap()
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn contract_versions_are_the_native_constants() {
    assert_eq!(
        acorde_wasm::svg_contract_version(),
        acorde_render_svg::SVG_CONTRACT_VERSION
    );
    assert_eq!(
        acorde_wasm::glyph_resource_contract_version(),
        u32::from(acorde_layout::GLYPH_RESOURCE_CONTRACT_VERSION)
    );
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn page_turn_plans_match_the_native_plan() {
    let input = score_json();
    let score: acorde_core::Score = serde_json::from_str(&input).unwrap();
    let mut config = serde_json::to_value(acorde_layout::PrintConfig::default()).unwrap();
    config["part_layout"] = json!({"ExtractedPart": {"part_index": 0}});
    let native = acorde_layout::plan_part_page_turns(
        &score,
        &serde_json::from_value(config.clone()).unwrap(),
        90,
        1_500,
    )
    .unwrap();
    let bound = acorde_wasm::plan_part_page_turns(&input, &config.to_string(), 90, 1_500).unwrap();
    assert_eq!(bound, serde_json::to_string(&native).unwrap());
}

#[cfg(feature = "unstable-arrangement")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn readable_standard_bass_sections_match_the_native_arrangement() {
    let input = score_json();
    let score: acorde_core::Score = serde_json::from_str(&input).unwrap();
    let proposals: acorde_core::ChordProposalResult =
        serde_json::from_str(&acorde_wasm::suggest_chord_plans(&input, "{}").unwrap()).unwrap();
    let options = json!({
        "chords": proposals.candidates[0].preset_selection.chords,
        "bass_mode": "standard-bass",
        "default_pattern": "held-bass-chord",
        "sections": []
    });
    let native = acorde_core::arrange_with_sections_readable_standard_bass(
        &score,
        serde_json::from_value(options.clone()).unwrap(),
    );
    let bound: Value = serde_json::from_str(
        &acorde_wasm::arrange_with_sections_readable_standard_bass(&input, &options.to_string())
            .unwrap(),
    )
    .unwrap();
    // Generated scores carry fresh UUIDs; compare everything else.
    let mut native = serde_json::to_value(native).unwrap();
    let mut bound = bound;
    strip_ids(&mut native);
    strip_ids(&mut bound);
    assert_eq!(bound, native);
}

#[cfg(feature = "unstable-arrangement")]
fn strip_ids(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("id");
            map.values_mut().for_each(strip_ids);
        }
        Value::Array(items) => items.iter_mut().for_each(strip_ids),
        _ => {}
    }
}

#[cfg(feature = "measured-print")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn measured_print_pages_match_the_native_engraving() {
    const FONT: &[u8] = include_bytes!("../../render-svg/tests/fixtures/Tuffy.ttf");
    let input = score_json();
    let score: acorde_core::Score = serde_json::from_str(&input).unwrap();
    let config = acorde_layout::PrintConfig::default();
    let native = acorde_render_svg::engrave_print_pages(&score, &config, FONT).unwrap();
    let bound =
        acorde_wasm::engrave_print_pages(&input, &serde_json::to_string(&config).unwrap(), FONT)
            .unwrap();
    // Compare the serialized text: a round trip through `Value` would widen f32 fields.
    assert_eq!(bound, serde_json::to_string(&native).unwrap());
}

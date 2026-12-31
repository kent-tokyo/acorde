//! A print layout that was altered after planning fails validation with a typed reason.

use acorde_core::{Duration, Note, Pitch, Score, Step};
use acorde_layout::{PrintConfig, PrintLayoutResult, compute_print_layout};
use serde_json::{Value, json};

fn layout() -> Value {
    let mut score = Score::new("tamper", 120, 4, 4, 0, 120);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = (0..4)
            .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
            .collect();
    }
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    layout.validate().unwrap();
    assert!(layout.pages.len() > 1);
    serde_json::to_value(&layout).unwrap()
}

#[test]
fn every_altered_field_is_refused() {
    let good = layout();
    let edits: &[(&str, Value)] = &[
        ("/contract_version", json!(999)),
        ("/pages/0/page_index", json!(3)),
        ("/pages/0/width_mm", json!(-1.0)),
        ("/pages/0/height_mm", json!(0.0)),
        ("/pages/0/content_left_mm", json!(-2.0)),
        ("/pages/0/content_width_mm", json!(10_000.0)),
        ("/pages/0/content_height_mm", json!(10_000.0)),
        ("/pages/0/bleed_top_mm", json!(-1.0)),
        ("/pages/0/page_number", json!(0)),
        ("/pages/1/page_number", json!(1)),
        ("/pages/1/page_number", Value::Null),
        ("/pages/0/systems/0/page_index", json!(5)),
        ("/pages/0/systems/0/address/index_on_page", json!(5)),
        ("/pages/0/systems/0/system_index", json!(5)),
        ("/pages/0/systems/0/address/system_index", json!(5)),
    ];
    for (pointer, value) in edits {
        let mut bad = good.clone();
        let Some(slot) = bad.pointer_mut(pointer) else {
            panic!("no field at {pointer}");
        };
        *slot = value.clone();
        let layout: PrintLayoutResult = serde_json::from_value(bad).unwrap();
        assert!(layout.validate().is_err(), "{pointer} = {value}");
    }
}

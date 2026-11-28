#![cfg(not(all(
    feature = "playback-only",
    not(any(feature = "full", feature = "viewer"))
)))]
#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

const SHARED_BASS_STAFF: &str = "X:1\nM:2/4\nL:1/8\n%%score (upper lower)\nK:C\n\
V:upper clef=bass stem=up\n[E,G,C] z [F,A,C] z | E,F,G,A, |]\n\
V:lower clef=bass stem=down\nC, z G,, z | C,D,E,F, |]\n";

fn svg(score: &acorde_core::Score) -> String {
    acorde_wasm::render_score_svg(&serde_json::to_string(score).unwrap(), "{}").unwrap()
}

type NoteKey = (
    Vec<acorde_core::Pitch>,
    acorde_core::Duration,
    bool,
    Option<bool>,
);

fn notes(score: &acorde_core::Score) -> Vec<NoteKey> {
    score.parts[0].staves[0]
        .measures
        .iter()
        .flat_map(|measure| measure.voices.iter().flatten())
        .map(|note| {
            (
                note.pitches.clone(),
                note.duration.clone(),
                note.is_rest,
                note.stem_up,
            )
        })
        .collect()
}

/// Issue #519: `V: stem=up|down` reaches the score model and the SVG in the
/// browser build exactly as it does natively.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn abc_voice_stems_match_native_and_reach_the_svg() {
    let imported: acorde_core::Score =
        serde_json::from_str(&acorde_wasm::parse_abc(SHARED_BASS_STAFF).unwrap()).unwrap();
    let native = acorde_io::parse_abc(SHARED_BASS_STAFF).unwrap();
    assert_eq!(notes(&imported), notes(&native));
    assert!(notes(&imported).iter().any(|note| note.3 == Some(false)));

    let auto_source = SHARED_BASS_STAFF
        .replace(" stem=up", "")
        .replace(" stem=down", "");
    let auto: acorde_core::Score =
        serde_json::from_str(&acorde_wasm::parse_abc(&auto_source).unwrap()).unwrap();
    let mut assigned = auto.clone();
    for measure in &mut assigned.parts[0].staves[0].measures {
        for (voice, notes) in measure.voices.iter_mut().enumerate() {
            for note in notes.iter_mut().filter(|note| !note.is_rest) {
                note.stem_up = Some(voice == 0);
            }
        }
    }

    let imported_svg = svg(&imported);
    assert_eq!(imported_svg, svg(&assigned));
    // Two voices on a staff already default to up/down, so swap them to show that
    // the attribute, not the voice order, decides the drawn direction.
    let swapped = SHARED_BASS_STAFF
        .replace("stem=up", "stem=UP")
        .replace("stem=down", "stem=up")
        .replace("stem=UP", "stem=down");
    let swapped_svg = acorde_wasm::parse_abc_render_svg(&swapped, "{}").unwrap();
    assert_ne!(swapped_svg, svg(&auto), "stem attribute changes the SVG");
    assert_eq!(svg(&auto), imported_svg);
    assert_eq!(
        acorde_wasm::parse_abc_render_svg(SHARED_BASS_STAFF, "{}").unwrap(),
        imported_svg
    );
}

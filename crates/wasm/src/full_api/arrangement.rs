use super::*;

// ── Accordion arrangement ─────────────────────────────────────────────────────

#[cfg(feature = "unstable-arrangement")]
/// Rank a score's non-percussion parts by mean pitch for accordion arrangement.
/// Returns JSON `{ candidates: [{part_index, name, mean_pitch}], ambiguous }`.
/// `ambiguous` is true when the top two candidates' mean pitch is within 3
/// semitones — the caller should offer a right-hand-part picker.
#[wasm_bindgen]
pub fn analyze_for_accordion(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let analysis = acorde_core::analyze_for_accordion(&score);
    serde_json::to_string(&analysis)
        .map_err(|e| js_err(format!("analysis serialization failed: {e}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Arrange a score onto a 2-staff accordion part (treble = right hand,
/// bass = left hand), reassigned to the Accordion GM program and
/// octave-fit to its practical range. Returns JSON `{ score, notes }`
/// where `notes` are human-readable messages about choices made.
///
/// `right_hand_part_index`: pass a non-negative index to force that part
/// onto the treble staff, or `-1` for the automatic mean-pitch ranking
/// from [`analyze_for_accordion`].
#[wasm_bindgen]
pub fn arrange_for_accordion(
    score_json: &str,
    right_hand_part_index: i32,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let override_index = if right_hand_part_index < 0 {
        None
    } else {
        Some(right_hand_part_index as usize)
    };
    let result = acorde_core::arrange_for_accordion(&score, override_index)
        .map_err(|e| js_err(format!("arrangement failed: {e}")))?;
    serde_json::to_string(&result)
        .map_err(|e| js_err(format!("arrange result serialization failed: {e}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Build a two-staff accordion arrangement from a melody and explicit positioned chords.
/// Returns a versioned result with a score on success or structured diagnostics on failure.
#[wasm_bindgen]
pub fn arrange_with_explicit_chords(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::GuidedAccordionOptions =
        parse_json(options_json, "arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_with_explicit_chords(&score, options);
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("arrangement result serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Reduce selected source parts onto two accordion staves using an explicit loss policy.
/// Returns a score or source-located diagnostics with no partial lossless output.
#[wasm_bindgen]
pub fn arrange_for_accordion_with_options(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::AccordionReductionOptions =
        parse_json(options_json, "reduction options", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_for_accordion_with_options(&score, options);
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("reduction result serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Split one polyphonic staff into a lossless free-bass candidate with explicit hand limits.
#[wasm_bindgen]
pub fn split_for_free_bass(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::FreeBassOptions =
        parse_json(options_json, "free-bass options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::split_for_free_bass(&score, options))
        .map_err(|error| js_err(format!("free-bass result serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Create a reviewable simplified arrangement from an explicitly selected melody voice.
#[wasm_bindgen]
pub fn arrange_standard_bass(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::{
        StandardBassArrangementOptions, arrange_standard_bass,
    };
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(
        options_json,
        "standard-bass arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&arrange_standard_bass(&score, &options)).map_err(|error| {
        js_err(format!(
            "standard-bass arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Propose editorial harmony for the selected melody, then arrange; the result is marked as proposed.
#[wasm_bindgen]
pub fn arrange_standard_bass_proposed_harmony(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_proposed::arrange_standard_bass_proposed_harmony;
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(
        options_json,
        "standard-bass arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&arrange_standard_bass_proposed_harmony(&score, &options)).map_err(
        |error| {
            js_err(format!(
                "proposed-harmony arrangement serialization failed: {error}"
            ))
        },
    )
}

#[cfg(feature = "unstable-arrangement")]
/// Arrange with the melody following explicit measure-range voice choices (phrases).
#[wasm_bindgen]
pub fn arrange_standard_bass_with_phrases(
    score_json: &str,
    options_json: &str,
    phrases_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_phrases::{
        MelodyPhrase, arrange_standard_bass_with_phrases,
    };
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(
        options_json,
        "standard-bass arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let phrases: Vec<MelodyPhrase> =
        parse_json(phrases_json, "melody phrases", MAX_SMALL_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_with_phrases(
        &score, &options, &phrases,
    ))
    .map_err(|error| js_err(format!("phrase arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Create a simplified arrangement with explicit melody pitch choices for chords.
#[wasm_bindgen]
pub fn arrange_standard_bass_with_pitch_selection(
    score_json: &str,
    options_json: &str,
    selections_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_pitch_selection::{
        MelodyPitchSelection, arrange_standard_bass_with_pitch_selection,
    };
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(
        options_json,
        "standard-bass arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let selections: Vec<MelodyPitchSelection> = parse_json(
        selections_json,
        "melody pitch selections",
        MAX_SMALL_JSON_BYTES,
    )?;
    serde_json::to_string(&arrange_standard_bass_with_pitch_selection(
        &score,
        &options,
        &selections,
    ))
    .map_err(|error| {
        js_err(format!(
            "pitch-selected arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Generate a standard-bass arrangement and screen button attacks in playback order.
#[wasm_bindgen]
pub fn arrange_standard_bass_screened(
    score_json: &str,
    options_json: &str,
    selections_json: &str,
    policy_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_pitch_selection::MelodyPitchSelection;
    use acorde_core::model::standard_bass_transition::{
        StandardBassTransitionPolicy, arrange_standard_bass_screened,
    };
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(
        options_json,
        "standard-bass arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let selections: Vec<MelodyPitchSelection> = parse_json(
        selections_json,
        "melody pitch selections",
        MAX_SMALL_JSON_BYTES,
    )?;
    let policy: StandardBassTransitionPolicy = parse_json(
        policy_json,
        "standard-bass transition policy",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&arrange_standard_bass_screened(
        &score,
        &options,
        &selections,
        &policy,
    ))
    .map_err(|error| {
        js_err(format!(
            "screened arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Search same-sounding button alternatives and screen playback-order movement.
#[wasm_bindgen]
pub fn arrange_standard_bass_find_buttons(
    score_json: &str,
    options_json: &str,
    selections_json: &str,
    policy_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_button_search::arrange_standard_bass_find_buttons;
    use acorde_core::model::standard_bass_pitch_selection::MelodyPitchSelection;
    use acorde_core::model::standard_bass_transition::StandardBassTransitionPolicy;
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(
        options_json,
        "standard-bass arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let selections: Vec<MelodyPitchSelection> = parse_json(
        selections_json,
        "melody pitch selections",
        MAX_SMALL_JSON_BYTES,
    )?;
    let policy: StandardBassTransitionPolicy = parse_json(
        policy_json,
        "standard-bass transition policy",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&arrange_standard_bass_find_buttons(
        &score,
        &options,
        &selections,
        &policy,
    ))
    .map_err(|error| js_err(format!("button search serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Search alternate button voicings with the same bass and chord pitch classes.
#[wasm_bindgen]
pub fn arrange_standard_bass_find_voicings(
    score_json: &str,
    options_json: &str,
    selections_json: &str,
    policy_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_button_search::arrange_standard_bass_find_voicings;
    use acorde_core::model::standard_bass_pitch_selection::MelodyPitchSelection;
    use acorde_core::model::standard_bass_transition::StandardBassTransitionPolicy;
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(
        options_json,
        "standard-bass arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let selections: Vec<MelodyPitchSelection> = parse_json(
        selections_json,
        "melody pitch selections",
        MAX_SMALL_JSON_BYTES,
    )?;
    let policy: StandardBassTransitionPolicy = parse_json(
        policy_json,
        "standard-bass transition policy",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&arrange_standard_bass_find_voicings(
        &score,
        &options,
        &selections,
        &policy,
    ))
    .map_err(|error| js_err(format!("voicing search serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Validate positioned harmony against an explicit standard-bass profile.
#[wasm_bindgen]
pub fn profile_chord_plan(
    plan_json: &str,
    profile_json: &str,
    allow_omissions: bool,
    allow_additions: bool,
) -> Result<String, JsValue> {
    use acorde_core::model::profiled_chord_plan::profile_chord_plan;
    use acorde_core::model::standard_bass::StandardBassProfile;
    let plan: acorde_core::ChordPlan =
        parse_json(plan_json, "chord plan", MAX_CHORD_PLAN_JSON_BYTES)?;
    let profile: StandardBassProfile = parse_json(
        profile_json,
        "standard-bass profile",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&profile_chord_plan(
        &plan,
        &profile,
        allow_omissions,
        allow_additions,
    ))
    .map_err(|error| js_err(format!("profiled chord plan serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Generate simultaneous standard-bass actions with caller-supplied button labels.
#[wasm_bindgen]
pub fn arrange_standard_bass_with_annotations(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_annotations::arrange_standard_bass_with_annotations;
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(
        options_json,
        "standard-bass arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&arrange_standard_bass_with_annotations(&score, &options)).map_err(
        |error| {
            js_err(format!(
                "annotated standard-bass arrangement serialization failed: {error}"
            ))
        },
    )
}

#[cfg(feature = "unstable-arrangement")]
/// Generate a bass-pulse preset using an explicit standard-bass button profile.
#[wasm_bindgen]
pub fn arrange_profiled_bass_pulse(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_preset::{
        ProfiledBassPulseOptions, arrange_profiled_bass_pulse,
    };
    let score = score_from_json(score_json)?;
    let options: ProfiledBassPulseOptions = parse_json(
        options_json,
        "profiled bass-pulse options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&arrange_profiled_bass_pulse(&score, &options))
        .map_err(|error| js_err(format!("profiled bass-pulse serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Generate a supported accompaniment pattern using an explicit standard-bass button profile.
#[wasm_bindgen]
pub fn arrange_profiled_accompaniment(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_patterns::{
        ProfiledAccompanimentOptions, arrange_profiled_accompaniment,
    };
    let score = score_from_json(score_json)?;
    let options: ProfiledAccompanimentOptions = parse_json(
        options_json,
        "profiled accompaniment options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&arrange_profiled_accompaniment(&score, &options)).map_err(|error| {
        js_err(format!(
            "profiled accompaniment serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Realize an accordion solo or a phrase-sharing duet on the supplied buttons.
#[wasm_bindgen]
pub fn arrange_performer_edition(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::performer_edition::{
        PerformerEditionRequest, arrange_performer_edition,
    };
    let score = score_from_json(score_json)?;
    let options: PerformerEditionRequest = parse_json(
        options_json,
        "performer edition request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = arrange_performer_edition(&score, &options);
    serde_json::to_string(&result)
        .map_err(|e| js_err(format!("performer edition serialization failed: {e}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Apply opt-in display beams, metric ties and polyphonic stem decisions to a score copy.
#[wasm_bindgen]
pub fn engrave_rhythm(score_json: &str, three_two: bool) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let engraved = acorde_core::model::rhythm_engraving::engrave_rhythm(
        &score,
        if three_two { [3, 2] } else { [2, 3] },
    )
    .map_err(js_err)?;
    serde_json::to_string(&engraved).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Patterns, meters and melody layers supported with explicit standard-bass buttons.
#[wasm_bindgen]
pub fn profiled_accompaniment_capabilities() -> Result<String, JsValue> {
    serde_json::to_string(
        &acorde_core::model::standard_bass_patterns::profiled_accompaniment_capabilities(),
    )
    .map_err(|error| {
        js_err(format!(
            "profiled accompaniment capabilities serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Re-arrange a standard-bass edition after transposing its melody and harmony; the profile is unchanged.
#[wasm_bindgen]
pub fn arrange_standard_bass_transposed(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_transposition::{
        TransposedStandardBassOptions, arrange_standard_bass_transposed,
    };
    let score = score_from_json(score_json)?;
    let options: TransposedStandardBassOptions = parse_json(
        options_json,
        "transposed standard-bass options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&arrange_standard_bass_transposed(&score, &options)).map_err(|error| {
        js_err(format!(
            "transposed standard-bass serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Classify a bounded range of transpositions against an unchanged standard-bass profile.
#[wasm_bindgen]
pub fn evaluate_standard_bass_transpositions(
    score_json: &str,
    search_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_transposition::{
        StandardBassTranspositionSearch, evaluate_standard_bass_transpositions,
    };
    let score = score_from_json(score_json)?;
    let search: StandardBassTranspositionSearch = parse_json(
        search_json,
        "standard-bass transposition search",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&evaluate_standard_bass_transpositions(&score, &search)).map_err(
        |error| {
            js_err(format!(
                "transposition search serialization failed: {error}"
            ))
        },
    )
}

#[cfg(feature = "unstable-arrangement")]
/// Generate a simultaneous arrangement using explicit button rows and columns.
#[wasm_bindgen]
pub fn arrange_standard_bass_located(
    score_json: &str,
    options_json: &str,
    instrument_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::{
        StandardBassArrangementOptions, arrange_standard_bass_located,
    };
    use acorde_core::model::standard_bass_button_layout::LocatedStandardBassProfile;
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(
        options_json,
        "standard-bass options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let instrument: LocatedStandardBassProfile = parse_json(
        instrument_json,
        "located standard-bass profile",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&arrange_standard_bass_located(
        &score,
        &options,
        &instrument,
    ))
    .map_err(|error| {
        js_err(format!(
            "located standard-bass arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Generate a located arrangement and screen expanded playback transitions.
#[wasm_bindgen]
pub fn arrange_standard_bass_located_screened(
    score_json: &str,
    options_json: &str,
    instrument_json: &str,
    policy_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_button_layout::LocatedStandardBassProfile;
    use acorde_core::model::standard_bass_transition::{
        StandardBassTransitionPolicy, arrange_standard_bass_located_screened,
    };
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(
        options_json,
        "standard-bass options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let instrument: LocatedStandardBassProfile = parse_json(
        instrument_json,
        "located standard-bass profile",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let policy: StandardBassTransitionPolicy =
        parse_json(policy_json, "transition policy", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_located_screened(
        &score,
        &options,
        &instrument,
        &policy,
    ))
    .map_err(|error| {
        js_err(format!(
            "screened located arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Select melody pitches, use located buttons and screen playback transitions.
#[wasm_bindgen]
pub fn arrange_standard_bass_located_selected_screened(
    score_json: &str,
    options_json: &str,
    selections_json: &str,
    instrument_json: &str,
    policy_json: &str,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_button_layout::LocatedStandardBassProfile;
    use acorde_core::model::standard_bass_pitch_selection::MelodyPitchSelection;
    use acorde_core::model::standard_bass_transition::{
        StandardBassTransitionPolicy, arrange_standard_bass_located_selected_screened,
    };
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(
        options_json,
        "standard-bass options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let selections: Vec<MelodyPitchSelection> = parse_json(
        selections_json,
        "melody pitch selections",
        MAX_SMALL_JSON_BYTES,
    )?;
    let instrument: LocatedStandardBassProfile = parse_json(
        instrument_json,
        "located standard-bass profile",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let policy: StandardBassTransitionPolicy =
        parse_json(policy_json, "transition policy", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_located_selected_screened(
        &score,
        &options,
        &selections,
        &instrument,
        &policy,
    ))
    .map_err(|error| {
        js_err(format!(
            "selected located arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Search located button paths after selecting authored melody pitches.
#[wasm_bindgen]
pub fn find_located_standard_bass_path(
    score_json: &str,
    options_json: &str,
    selections_json: &str,
    instrument_json: &str,
    policy_json: &str,
    allow_voicing_changes: bool,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_button_layout::LocatedStandardBassProfile;
    use acorde_core::model::standard_bass_button_search::find_located_standard_bass_path;
    use acorde_core::model::standard_bass_pitch_selection::MelodyPitchSelection;
    use acorde_core::model::standard_bass_transition::StandardBassTransitionPolicy;
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(
        options_json,
        "standard-bass options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let selections: Vec<MelodyPitchSelection> = parse_json(
        selections_json,
        "melody pitch selections",
        MAX_SMALL_JSON_BYTES,
    )?;
    let instrument: LocatedStandardBassProfile = parse_json(
        instrument_json,
        "located standard-bass profile",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let policy: StandardBassTransitionPolicy =
        parse_json(policy_json, "transition policy", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&find_located_standard_bass_path(
        &score,
        &options,
        &selections,
        &instrument,
        &policy,
        allow_voicing_changes,
    ))
    .map_err(|error| {
        js_err(format!(
            "located button search serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Find simultaneous candidates with caller-supplied button rows and columns.
#[wasm_bindgen]
pub fn located_standard_bass_candidates(
    profile_json: &str,
    chord_json: &str,
    previous_json: &str,
    allow_omissions: bool,
    allow_additions: bool,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_button_layout::{
        LocatedStandardBassProfile, PreviousStandardBassButtons, located_standard_bass_candidates,
    };
    let profile: LocatedStandardBassProfile = parse_json(
        profile_json,
        "located standard-bass profile",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let chord: acorde_core::ChordSymbol =
        parse_json(chord_json, "chord symbol", MAX_OPTIONS_JSON_BYTES)?;
    let previous: Option<PreviousStandardBassButtons> =
        parse_json(previous_json, "previous buttons", MAX_OPTIONS_JSON_BYTES)?;
    let result = located_standard_bass_candidates(
        &profile,
        &chord,
        allow_omissions,
        allow_additions,
        previous.as_ref(),
    )
    .map_err(js_err)?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("located candidate serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Find simultaneous standard-bass button combinations for an explicit chord and instrument profile.
/// Results are reviewable candidates, not a score or a physical-playability guarantee.
#[wasm_bindgen]
pub fn standard_bass_chord_candidates(
    profile_json: &str,
    chord_json: &str,
    allow_omissions: bool,
    allow_additions: bool,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass::{
        StandardBassProfile, standard_bass_candidates, standard_bass_request_for_chord,
    };
    let profile: StandardBassProfile = parse_json(
        profile_json,
        "standard-bass profile",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let chord: acorde_core::ChordSymbol =
        parse_json(chord_json, "chord symbol", MAX_OPTIONS_JSON_BYTES)?;
    let request = standard_bass_request_for_chord(&chord, allow_omissions, allow_additions)
        .map_err(js_err)?;
    let candidates = standard_bass_candidates(&profile, &request).map_err(js_err)?;
    serde_json::to_string(&candidates).map_err(|error| {
        js_err(format!(
            "standard-bass candidate serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Find one bass plus two chord buttons for a chord. Opt-in, capped, and reviewable only.
#[wasm_bindgen]
pub fn standard_bass_double_chord_candidates(
    profile_json: &str,
    chord_json: &str,
    allow_omissions: bool,
    allow_additions: bool,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass::{
        StandardBassProfile, standard_bass_double_chord_candidates, standard_bass_request_for_chord,
    };
    let profile: StandardBassProfile = parse_json(
        profile_json,
        "standard-bass profile",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let chord: acorde_core::ChordSymbol =
        parse_json(chord_json, "chord symbol", MAX_OPTIONS_JSON_BYTES)?;
    let request = standard_bass_request_for_chord(&chord, allow_omissions, allow_additions)
        .map_err(js_err)?;
    let candidates = standard_bass_double_chord_candidates(&profile, &request).map_err(js_err)?;
    serde_json::to_string(&candidates).map_err(|error| {
        js_err(format!(
            "two-chord-button candidate serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// A standard-bass accordion edition of a melody with button notation, fingering, register
/// and bellows marks. Results are proposals that need performer review.
#[wasm_bindgen]
pub fn arrange_accordion_edition(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::AccordionEditionOptions = parse_json(
        options_json,
        "accordion edition options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_accordion_edition(&score, &options);
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("accordion edition serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Any score as an accordion solo. `options_json` may be `{}`; the melody, pattern and
/// key are then chosen from the score. Results are proposals that need performer review.
#[wasm_bindgen]
pub fn arrange_accordion_solo(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::AccordionSoloOptions = parse_json(
        options_json,
        "accordion solo options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_accordion_solo(&score, &options);
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("accordion solo serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Compose typed accompaniment, explicit harmony and melodic-voice layers.
#[wasm_bindgen]
pub fn arrange_with_layers(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::LayeredAccordionOptions = parse_json(
        options_json,
        "layered arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_with_layers(&score, options);
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("layered arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Apply explicit accompaniment and melodic layers to ranges of written measures.
#[wasm_bindgen]
pub fn arrange_accordion_plan(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::AccordionPlanOptions =
        parse_json(options_json, "arrangement plan", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_accordion_plan(&score, options))
        .map_err(|error| js_err(format!("arrangement plan serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a versioned measure-range plan against its matching source score.
#[wasm_bindgen]
pub fn arrange_from_resolved_plan(score_json: &str, config_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_core::AccordionPlanConfig = parse_json(
        config_json,
        "resolved arrangement plan",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_from_resolved_plan(&score, config))
        .map_err(|error| js_err(format!("arrangement plan serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Select one realizable explicit measure-range plan from bounded section choices.
#[wasm_bindgen]
pub fn shuffle_accordion_plan(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::AccordionPlanShuffleRequest = parse_json(
        request_json,
        "arrangement plan shuffle",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::shuffle_accordion_plan(&score, request)).map_err(|error| {
        js_err(format!(
            "arrangement plan shuffle serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Generate accompaniment changes and rests on explicit physical measure ranges.
#[wasm_bindgen]
pub fn arrange_with_sections(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::SectionedAccordionOptions = parse_json(
        options_json,
        "sectioned arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_with_sections(&score, options)).map_err(|error| {
        js_err(format!(
            "sectioned arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Apply measure-specific staff-local dynamics to the generated accompaniment.
#[wasm_bindgen]
pub fn arrange_sections_with_dynamics(
    score_json: &str,
    accompaniment_json: &str,
    dynamics_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let accompaniment: acorde_core::SectionedAccordionOptions = parse_json(
        accompaniment_json,
        "sectioned arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let dynamics: acorde_core::AccordionDynamicSchedule = parse_json(
        dynamics_json,
        "dynamic section options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_sections_with_dynamics(
        &score,
        accompaniment,
        dynamics,
    ))
    .map_err(|error| {
        js_err(format!(
            "dynamic section arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Select accompaniment and melodic harmony independently over written measures.
#[wasm_bindgen]
pub fn arrange_sections_with_melodic_voices(
    score_json: &str,
    accompaniment_json: &str,
    melodic_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let accompaniment: acorde_core::SectionedAccordionOptions = parse_json(
        accompaniment_json,
        "sectioned arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let melodic: acorde_core::AccordionMelodicSchedule = parse_json(
        melodic_json,
        "melodic section options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_sections_with_melodic_voices(
        &score,
        accompaniment,
        melodic,
    ))
    .map_err(|error| {
        js_err(format!(
            "melodic section arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Add caller-selected chord-tone responses inside two-beat melody rests.
#[wasm_bindgen]
pub fn arrange_with_response_fills(
    score_json: &str,
    accompaniment_json: &str,
    response_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let accompaniment: acorde_core::SectionedAccordionOptions = parse_json(
        accompaniment_json,
        "sectioned arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let response: acorde_core::AccordionResponseOptions = parse_json(
        response_json,
        "response fill options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_with_response_fills(
        &score,
        accompaniment,
        response,
    ))
    .map_err(|error| js_err(format!("response fill serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Arrange sections with standard-bass chord and bass notes on separate staves.
#[wasm_bindgen]
pub fn arrange_with_sections_readable_standard_bass(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options = parse_json(
        options_json,
        "sectioned arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_with_sections_readable_standard_bass(
        &score, options,
    ))
    .map_err(|error| {
        js_err(format!(
            "sectioned arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Add selected responses with standard-bass chord and bass notes on separate staves.
#[wasm_bindgen]
pub fn arrange_with_response_fills_readable_standard_bass(
    score_json: &str,
    accompaniment_json: &str,
    response_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let accompaniment = parse_json(
        accompaniment_json,
        "sectioned arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let response = parse_json(
        response_json,
        "response fill options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(
        &acorde_core::arrange_with_response_fills_readable_standard_bass(
            &score,
            accompaniment,
            response,
        ),
    )
    .map_err(|error| js_err(format!("response fill serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Append a chordal accompaniment part to any supported multi-part score.
#[wasm_bindgen]
pub fn arrange_chordal_pad(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::ChordalPadOptions =
        parse_json(options_json, "chordal pad options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_chordal_pad(&score, options))
        .map_err(|error| js_err(format!("chordal pad serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Append an independent bass line to an existing score.
#[wasm_bindgen]
pub fn arrange_bass_line(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::BassLineOptions =
        parse_json(options_json, "bass line options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_bass_line(&score, options))
        .map_err(|error| js_err(format!("bass line serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Unfold visits and choose inner-voice pitches in playback order.
#[wasm_bindgen]
pub fn arrange_inner_voices_performance(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::InnerVoicesRequest = parse_json(
        request_json,
        "inner-voice performance request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_inner_voices_performance(&score, request)
        .map_err(|error| js_err(format!("inner-voice performance failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "inner-voice performance serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild visit-specific inner voices against the saved written source.
#[wasm_bindgen]
pub fn replay_inner_voices_performance(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedInnerVoicesPerformance = parse_json(
        resolved_json,
        "resolved inner-voice performance",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::replay_inner_voices_performance(&score, &resolved)
        .map_err(|error| js_err(format!("inner-voice performance replay failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "inner-voice performance replay serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Add two independently timed, chord-grounded inner voices.
#[wasm_bindgen]
pub fn arrange_inner_voices(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::InnerVoicesRequest =
        parse_json(request_json, "inner voices request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_inner_voices(&score, request)
        .map_err(|error| js_err(format!("inner voices failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("inner voices serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild independently timed inner voices from a source-bound contract.
#[wasm_bindgen]
pub fn replay_inner_voices(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedInnerVoices = parse_json(
        resolved_json,
        "resolved inner voices",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::replay_inner_voices(&score, &resolved)
        .map_err(|error| js_err(format!("inner voices replay failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("inner voices replay serialization failed: {error}")))
}

/// Expand a chord into spelled tones with compound degrees, before voicing.
#[wasm_bindgen]
pub fn expand_harmony(chord_json: &str) -> Result<String, JsValue> {
    let chord: acorde_core::ChordSymbol =
        parse_json(chord_json, "harmony symbol", MAX_OPTIONS_JSON_BYTES)?;
    let expanded = acorde_core::expand_harmony(&chord).map_err(js_err)?;
    serde_json::to_string(&expanded).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Select ordered voices from interval-wide bass/melody context and transition edges.
#[wasm_bindgen]
pub fn plan_harmony_voicings(request_json: &str) -> Result<String, JsValue> {
    let request: acorde_core::HarmonyVoicingRequest = parse_json(
        request_json,
        "harmony voicing request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::plan_harmony_voicings(&request).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Derive bass and melody context from a score and append spelled harmony voices.
#[wasm_bindgen]
pub fn arrange_harmony_voicings(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::HarmonyArrangementRequest = parse_json(
        request_json,
        "harmony arrangement request",
        MAX_CHORD_PLAN_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_harmony_voicings(&score, &request).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a source-bound spelled harmony arrangement.
#[wasm_bindgen]
pub fn replay_harmony_arrangement(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedHarmonyArrangement = parse_json(
        resolved_json,
        "resolved harmony arrangement",
        MAX_HARMONY_REPLAY_JSON_BYTES,
    )?;
    let result = acorde_core::replay_harmony_arrangement(&score, &resolved).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Select distinct plain, colored and rhythmic harmony arrangements.
#[wasm_bindgen]
pub fn suggest_harmony_groove_arrangements(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::HarmonyGrooveRequest = parse_json(
        request_json,
        "harmony groove request",
        MAX_CHORD_PLAN_JSON_BYTES,
    )?;
    let result =
        acorde_core::suggest_harmony_groove_arrangements(&score, &request).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Reproduce a selected groove after revalidating the saved permissions.
#[wasm_bindgen]
pub fn replay_harmony_groove_arrangement(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedHarmonyGrooveArrangement = parse_json(
        resolved_json,
        "resolved harmony groove",
        MAX_HARMONY_REPLAY_JSON_BYTES,
    )?;
    let result =
        acorde_core::replay_harmony_groove_arrangement(&score, &resolved).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a harmony/groove candidate and screen its actual left-hand playback
/// against caller-supplied standard-bass button pitches.
#[wasm_bindgen]
pub fn screen_harmony_groove_standard_bass(
    score_json: &str,
    resolved_json: &str,
    profile_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedHarmonyGrooveArrangement = parse_json(
        resolved_json,
        "resolved harmony groove",
        MAX_HARMONY_REPLAY_JSON_BYTES,
    )?;
    let profile: acorde_core::model::standard_bass::StandardBassProfile = parse_json(
        profile_json,
        "standard bass profile",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::screen_harmony_groove_standard_bass(&score, &resolved, &profile)
        .map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Screen explicit left-hand staves of a score against actual button pitches.
#[wasm_bindgen]
pub fn screen_standard_bass_staves(
    score_json: &str,
    staves_json: &str,
    profile_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let staves: Vec<acorde_core::HarmonyStaffRef> =
        parse_json(staves_json, "left-hand staves", MAX_OPTIONS_JSON_BYTES)?;
    let profile = parse_json(
        profile_json,
        "standard bass profile",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result =
        acorde_core::screen_standard_bass_staves(&score, &staves, &profile).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Generate explicitly voiced legacy accompaniment with written bounds.
#[wasm_bindgen]
pub fn arrange_legacy_accompaniment(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request = parse_json(
        request_json,
        "legacy accompaniment request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_legacy_accompaniment(&score, &request).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a legacy accompaniment only against its original source score.
#[wasm_bindgen]
pub fn replay_legacy_accompaniment(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved = parse_json(
        resolved_json,
        "resolved legacy accompaniment",
        MAX_HARMONY_REPLAY_JSON_BYTES,
    )?;
    let result = acorde_core::replay_legacy_accompaniment(&score, &resolved).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Generate source-bound applied dominants and destination-key progressions.
#[wasm_bindgen]
pub fn suggest_phrase_harmony_targets(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::PhraseHarmonyTargetRequest = parse_json(
        request_json,
        "phrase harmony target request",
        MAX_CHORD_PLAN_JSON_BYTES,
    )?;
    let result = acorde_core::suggest_phrase_harmony_targets(&score, &request).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Replay the selected target-key progression after checking the original permissions.
#[wasm_bindgen]
pub fn replay_phrase_harmony_target(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedPhraseHarmonyTarget = parse_json(
        resolved_json,
        "resolved phrase harmony target",
        MAX_HARMONY_REPLAY_JSON_BYTES,
    )?;
    let result = acorde_core::replay_phrase_harmony_target(&score, &resolved).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Generate an exact shared kick/bass rhythm with saved approach targets.
#[wasm_bindgen]
pub fn arrange_rhythm_section(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::RhythmSectionRequest = parse_json(
        request_json,
        "rhythm section request",
        MAX_CHORD_PLAN_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_rhythm_section(&score, &request).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}
#[cfg(feature = "unstable-arrangement")]
/// Rebuild a source-bound shared rhythm after verifying its saved choices.
#[wasm_bindgen]
pub fn replay_rhythm_section(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedRhythmSection = parse_json(
        resolved_json,
        "resolved rhythm section",
        MAX_HARMONY_REPLAY_JSON_BYTES,
    )?;
    let result = acorde_core::replay_rhythm_section(&score, &resolved).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Compose independently scheduled harmony, bass and countermelody parts.
#[wasm_bindgen]
pub fn arrange_ensemble_roles(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::EnsembleRoleOptions = parse_json(
        options_json,
        "ensemble role options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_ensemble_roles(&score, options))
        .map_err(|error| js_err(format!("ensemble role serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Coordinate section textures, role entrances, phrase endings and dynamics.
#[wasm_bindgen]
pub fn arrange_ensemble_form(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormRequest =
        parse_json(request_json, "ensemble form", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_ensemble_form(&score, &request))
        .map_err(|error| js_err(format!("ensemble form serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay the saved form against its original source and generator version.
#[wasm_bindgen]
pub fn replay_ensemble_form(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedEnsembleForm = parse_json(
        resolved_json,
        "resolved ensemble form",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::replay_ensemble_form(&score, &resolved))
        .map_err(|error| js_err(format!("ensemble form serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Regenerate a region in a source-bound form, keeping specified measures fixed.
#[wasm_bindgen]
pub fn regenerate_ensemble_form_region(
    score_json: &str,
    resolved_json: &str,
    treatment_json: &str,
    locks_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved = parse_json(
        resolved_json,
        "resolved ensemble form",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let treatment = parse_json(treatment_json, "form section", MAX_OPTIONS_JSON_BYTES)?;
    let locks: Vec<usize> = parse_json(locks_json, "locked measures", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::model::ensemble_form::regenerate_ensemble_form_region(
        &score, &resolved, &treatment, &locks,
    );
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Assign named instruments to selected parts after playback-order screening.
#[wasm_bindgen]
pub fn plan_instruments(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::InstrumentPlanRequest =
        parse_json(request_json, "instrument plan", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::plan_instruments(&score, &request)
        .map_err(|error| js_err(format!("instrument plan failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("instrument plan serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Recheck a saved instrument plan against its exact source score.
#[wasm_bindgen]
pub fn replay_instrument_plan(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedInstrumentPlan = parse_json(
        resolved_json,
        "resolved instrument plan",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::replay_instrument_plan(&score, &resolved)
        .map_err(|error| js_err(format!("instrument plan replay failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "instrument plan replay serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Unfold a sectioned inner-voice form for playback and export.
#[wasm_bindgen]
pub fn arrange_form_inner_voices_performance(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::FormInnerVoicesRequest = parse_json(
        request_json,
        "inner-voice form performance request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_form_inner_voices_performance(&score, &request)
        .map_err(|error| js_err(format!("inner-voice form performance failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "inner-voice form performance serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a sectioned performance score against its original source.
#[wasm_bindgen]
pub fn replay_form_inner_voices_performance(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedFormInnerVoicesPerformance = parse_json(
        resolved_json,
        "resolved inner-voice form performance",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result =
        acorde_core::replay_form_inner_voices_performance(&score, &resolved).map_err(|error| {
            js_err(format!(
                "inner-voice form performance replay failed: {error}"
            ))
        })?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "inner-voice form performance replay serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Replace the chordal pad with two sectioned inner voices.
#[wasm_bindgen]
pub fn arrange_form_inner_voices(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::FormInnerVoicesRequest = parse_json(
        request_json,
        "inner-voice form request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_form_inner_voices(&score, &request)
        .map_err(|error| js_err(format!("inner-voice form failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("inner-voice form serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a sectioned inner-voice form against its saved source.
#[wasm_bindgen]
pub fn replay_form_inner_voices(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedFormInnerVoices = parse_json(
        resolved_json,
        "resolved inner-voice form",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::replay_form_inner_voices(&score, &resolved)
        .map_err(|error| js_err(format!("inner-voice form replay failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "inner-voice form replay serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Coordinate a source-rhythm countermelody with every written form section.
#[wasm_bindgen]
pub fn arrange_ensemble_form_development(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormDevelopmentRequest = parse_json(
        request_json,
        "ensemble form development",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_ensemble_form_development(&score, &request)
        .map_err(|error| js_err(format!("ensemble form development failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "ensemble form development serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Develop the form while bounding each adjacent countermelody phrase entry.
#[wasm_bindgen]
pub fn arrange_ensemble_form_development_with_phrase_joins(
    score_json: &str,
    request_json: &str,
    max_leap_semitones: u8,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormDevelopmentRequest = parse_json(
        request_json,
        "ensemble form development",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_ensemble_form_development_with_phrase_joins(
        &score,
        &request,
        max_leap_semitones,
    )
    .map_err(|error| js_err(format!("ensemble form phrase join failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "ensemble form phrase join serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a form with rhythmic countermelody from its source-bound contract.
#[wasm_bindgen]
pub fn replay_ensemble_form_development(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedEnsembleFormDevelopment = parse_json(
        resolved_json,
        "resolved ensemble form development",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::replay_ensemble_form_development(&score, &resolved)
        .map_err(|error| js_err(format!("ensemble form development replay failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "ensemble form development replay serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Suggest distinct whole-piece treatments with section-specific entrances and textures.
#[wasm_bindgen]
pub fn suggest_ensemble_form_proposals(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormProposalRequest = parse_json(
        request_json,
        "ensemble form proposal request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::suggest_ensemble_form_proposals(&score, &request)
        .map_err(|error| js_err(format!("ensemble form proposal failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "ensemble form proposal serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild a selected section-specific proposal from its source-bound contract.
#[wasm_bindgen]
pub fn replay_ensemble_form_proposal(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedFormProposal = parse_json(
        resolved_json,
        "resolved ensemble form proposal",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::replay_ensemble_form_proposal(&score, &resolved)
        .map_err(|error| js_err(format!("ensemble form proposal replay failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "ensemble form proposal replay serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Select complete form variants with distinct source-rhythm treatments.
#[wasm_bindgen]
pub fn suggest_developed_form_proposals(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormProposalRequest = parse_json(
        request_json,
        "developed form proposal request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::suggest_developed_form_proposals(&score, &request)
        .map_err(|error| js_err(format!("developed form proposal failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "developed form proposal serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild a selected form and countermelody treatment from its saved contract.
#[wasm_bindgen]
pub fn replay_developed_form_proposal(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedDevelopedFormProposal = parse_json(
        resolved_json,
        "resolved developed form proposal",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::replay_developed_form_proposal(&score, &resolved)
        .map_err(|error| js_err(format!("developed form proposal replay failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "developed form proposal replay serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Select sectioned arrangements across different locked chord plans.
#[wasm_bindgen]
pub fn suggest_cross_plan_forms(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::CrossPlanFormRequest = parse_json(
        request_json,
        "cross-plan form request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::suggest_cross_plan_forms(&score, &request)
        .map_err(|error| js_err(format!("cross-plan form search failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("cross-plan form serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Recheck a selected chord plan and form against the exact source score.
#[wasm_bindgen]
pub fn replay_cross_plan_form(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedCrossPlanForm = parse_json(
        resolved_json,
        "resolved cross-plan form",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::replay_cross_plan_form(&score, &resolved)
        .map_err(|error| js_err(format!("cross-plan form replay failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "cross-plan form replay serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Realize a later repeat visit with a different generated ensemble texture.
#[wasm_bindgen]
pub fn arrange_ensemble_form_visits(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormVisitsRequest =
        parse_json(request_json, "ensemble form visits", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_ensemble_form_visits(&score, &request)).map_err(
        |error| {
            js_err(format!(
                "ensemble form visits serialization failed: {error}"
            ))
        },
    )
}

#[cfg(feature = "unstable-arrangement")]
/// Replay visit-specific generated events from a saved source-bound contract.
#[wasm_bindgen]
pub fn replay_ensemble_form_visits(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedFormVisits = parse_json(
        resolved_json,
        "resolved form visits",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::replay_ensemble_form_visits(&score, &resolved)).map_err(
        |error| {
            js_err(format!(
                "ensemble form visits serialization failed: {error}"
            ))
        },
    )
}

#[cfg(feature = "unstable-arrangement")]
/// Export a repeat-unfolded score for visit-specific generated performance.
#[wasm_bindgen]
pub fn arrange_ensemble_form_visits_score(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormVisitsRequest = parse_json(
        request_json,
        "ensemble form visits score",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_ensemble_form_visits_score(
        &score, &request,
    ))
    .map_err(|error| {
        js_err(format!(
            "ensemble form visits score serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild an unfolded performance score from its source-bound contract.
#[wasm_bindgen]
pub fn replay_ensemble_form_visits_score(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedFormVisits = parse_json(
        resolved_json,
        "resolved form visits score",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::replay_ensemble_form_visits_score(
        &score, &resolved,
    ))
    .map_err(|error| {
        js_err(format!(
            "ensemble form visits score serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Build a performance copy with independently scheduled source-melody rests.
#[wasm_bindgen]
pub fn arrange_ensemble_with_melody(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleMelodyRequest = parse_json(
        request_json,
        "ensemble melody request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_ensemble_with_melody(&score, request))
        .map_err(|error| js_err(format!("ensemble melody serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Append a motif-derived countermelody part beneath a selected source melody.
#[wasm_bindgen]
pub fn arrange_countermelody(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::CountermelodyOptions = parse_json(
        options_json,
        "countermelody options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_countermelody(&score, options))
        .map_err(|error| js_err(format!("countermelody serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Develop source motif rhythm and contour as imitation, inversion, answer or time scaling.
#[wasm_bindgen]
pub fn arrange_countermelody_development(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::CountermelodyDevelopmentRequest = parse_json(
        request_json,
        "countermelody development request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_countermelody_development(&score, &request)
        .map_err(|error| js_err(format!("countermelody development failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "countermelody development serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild a developed countermelody against the saved source-bound contract.
#[wasm_bindgen]
pub fn replay_countermelody_development(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedCountermelodyDevelopment = parse_json(
        resolved_json,
        "resolved countermelody development",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::replay_countermelody_development(&score, &resolved)
        .map_err(|error| js_err(format!("countermelody development replay failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "countermelody development replay serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Move only explicitly permitted melody notes into preceding rests and develop a countermelody.
#[wasm_bindgen]
pub fn arrange_phrase_melody(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::PhraseMelodyRequest = parse_json(
        request_json,
        "phrase melody request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::arrange_phrase_melody(&score, &request)
        .map_err(|error| js_err(format!("phrase melody failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("phrase melody serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild a phrase melody from its saved source-bound settings.
#[wasm_bindgen]
pub fn replay_phrase_melody(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedPhraseMelody = parse_json(
        resolved_json,
        "resolved phrase melody",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::replay_phrase_melody(&score, &resolved)
        .map_err(|error| js_err(format!("phrase melody replay failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "phrase melody replay serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Select bounded, source-bound arrangements across harmony, rhythm and melody techniques.
#[wasm_bindgen]
pub fn suggest_integrated_arrangements(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::IntegratedArrangementRequest = parse_json(
        request_json,
        "integrated arrangement request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let result = acorde_core::suggest_integrated_arrangements(&score, &request)
        .map_err(|error| js_err(format!("integrated arrangement failed: {error}")))?;
    serde_json::to_string(&result).map_err(|error| {
        js_err(format!(
            "integrated arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Replay one selected integrated arrangement with all source and budget checks.
#[wasm_bindgen]
pub fn replay_integrated_arrangement(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedIntegratedArrangement = parse_json(
        resolved_json,
        "resolved integrated arrangement",
        MAX_HARMONY_REPLAY_JSON_BYTES,
    )?;
    let score = acorde_core::replay_integrated_arrangement(&score, &resolved)
        .map_err(|error| js_err(format!("integrated arrangement replay failed: {error}")))?;
    serde_json::to_string(&score).map_err(|error| {
        js_err(format!(
            "integrated arrangement replay serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Return a bounded set of distinct, replayable whole-score arrangements.
#[wasm_bindgen]
pub fn suggest_arrangement_proposals(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::ArrangementProposalRequest = parse_json(
        request_json,
        "arrangement proposal request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::suggest_arrangement_proposals(
        &score, &request,
    ))
    .map_err(|error| {
        js_err(format!(
            "arrangement proposal serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild one selected proposal from its resolved, source-bound contract.
#[wasm_bindgen]
pub fn replay_arrangement_proposal(
    score_json: &str,
    resolved_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedArrangementProposal = parse_json(
        resolved_json,
        "resolved arrangement proposal",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::replay_arrangement_proposal(&score, &resolved)).map_err(
        |error| {
            js_err(format!(
                "arrangement proposal replay serialization failed: {error}"
            ))
        },
    )
}

#[cfg(feature = "unstable-arrangement")]
/// Replace selected generated measures while preserving source and locks.
#[wasm_bindgen]
pub fn regenerate_arrangement_region(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::ArrangementRegionRequest = parse_json(
        request_json,
        "arrangement region request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::regenerate_arrangement_region(&score, request))
        .map_err(|error| js_err(format!("arrangement region serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Generate accompaniment sections and revoice only their free-bass block chords.
#[wasm_bindgen]
pub fn arrange_sections_with_voice_leading(
    score_json: &str,
    sections_json: &str,
    voicing_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let sections: acorde_core::SectionedAccordionOptions = parse_json(
        sections_json,
        "sectioned arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let voicing: acorde_core::AccordionVoicingOptions = parse_json(
        voicing_json,
        "accompaniment voicing options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_sections_with_voice_leading(
        &score, sections, voicing,
    ))
    .map_err(|error| {
        js_err(format!(
            "voice-led sectioned arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Revoice free-bass block chords while preserving harmony, melody and rhythm.
#[wasm_bindgen]
pub fn arrange_with_voice_leading(
    score_json: &str,
    layers_json: &str,
    voicing_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let layers: acorde_core::LayeredAccordionOptions = parse_json(
        layers_json,
        "layered arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let voicing: acorde_core::AccordionVoicingOptions = parse_json(
        voicing_json,
        "accompaniment voicing options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_with_voice_leading(
        &score, layers, voicing,
    ))
    .map_err(|error| {
        js_err(format!(
            "voice-led arrangement serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Sustain an explicitly selected bass note, with optional chord-based melodic layers.
#[wasm_bindgen]
pub fn arrange_with_drone(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::AccordionDroneOptions = parse_json(
        options_json,
        "drone arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_with_drone(&score, options))
        .map_err(|error| js_err(format!("drone arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Compose arbitrary supported layers and return a versioned, replayable configuration.
#[wasm_bindgen]
pub fn arrange_accordion_layers(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::LayeredAccordionOptions = parse_json(
        options_json,
        "layered arrangement options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_accordion_layers(&score, options))
        .map_err(|error| js_err(format!("layered arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a versioned free layer configuration against the matching source score.
#[wasm_bindgen]
pub fn arrange_from_resolved_layers(
    score_json: &str,
    config_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_core::AccordionLayerConfig =
        parse_json(config_json, "resolved layers", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_from_resolved_layers(&score, config))
        .map_err(|error| js_err(format!("layered arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Select a compatible free layer combination with a decimal u64 seed.
#[wasm_bindgen]
pub fn shuffle_accordion_layers(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::AccordionLayerShuffleOptions = parse_json(
        request_json,
        "layer shuffle request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::shuffle_accordion_layers(&score, request)).map_err(
        |error| {
            js_err(format!(
                "layer shuffle result serialization failed: {error}"
            ))
        },
    )
}

#[cfg(feature = "unstable-arrangement")]
/// Describe stable accordion preset IDs, constraints and contract version.
#[wasm_bindgen]
pub fn accordion_preset_capabilities() -> Result<String, JsValue> {
    serde_json::to_string(&acorde_core::accordion_preset_capabilities())
        .map_err(|error| js_err(format!("preset capabilities serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Arrange a score from a chosen preset ID and explicit chord selection.
/// Deterministically insert conservative passing or neighbor notes into a cloned score.
#[wasm_bindgen]
pub fn insert_melodic_notes(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::MelodicInsertionOptions = parse_json(
        options_json,
        "melodic insertion options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::insert_melodic_notes(&score, options)).map_err(|error| {
        js_err(format!(
            "melodic insertion result serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Evaluate explicit harmony and local keys, then apply the selected melodic insertions.
#[wasm_bindgen]
pub fn insert_melodic_notes_with_context(
    score_json: &str,
    options_json: &str,
    context_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::MelodicInsertionOptions = parse_json(
        options_json,
        "melodic insertion options",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let context: acorde_core::MelodicInsertionContext = parse_json(
        context_json,
        "melodic insertion context",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::insert_melodic_notes_with_context(
        &score, options, &context,
    ))
    .map_err(|error| {
        js_err(format!(
            "contextual melodic insertion serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
#[wasm_bindgen]
pub fn arrange_accordion_preset(
    score_json: &str,
    selection_json: &str,
    preset_id: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let selection: acorde_core::AccordionPresetSelection =
        parse_json(selection_json, "preset selection", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_accordion_preset(
        &score, selection, preset_id,
    ))
    .map_err(|error| js_err(format!("preset result serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Recreate a score from a resolved configuration, without sampling.
#[wasm_bindgen]
pub fn arrange_from_resolved_preset(
    score_json: &str,
    config_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_core::AccordionPresetConfig =
        parse_json(config_json, "resolved preset", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_from_resolved_preset(&score, config))
        .map_err(|error| js_err(format!("preset result serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Choose and arrange an eligible preset with a 64-bit decimal seed.
#[wasm_bindgen]
pub fn shuffle_accordion_preset(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::AccordionShuffleOptions =
        parse_json(request_json, "shuffle request", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::shuffle_accordion_preset(&score, request))
        .map_err(|error| js_err(format!("shuffle result serialization failed: {error}")))
}

/// Return the total duration of a score in seconds (uses score tempo and repeat structure).
#[wasm_bindgen]
pub fn score_duration_secs(score_json: &str) -> Result<f64, JsValue> {
    let score = score_from_json(score_json)?;
    Ok(acorde_core::score_duration_secs(&score))
}

/// Duration in seconds for measures `start_measure..=end_measure` (0-based, inclusive).
///
/// Useful for computing progress-bar lengths when `loop_region` is active.
#[wasm_bindgen]
pub fn score_duration_secs_region(
    score_json: &str,
    start_measure: usize,
    end_measure: usize,
) -> Result<f64, JsValue> {
    let score = score_from_json(score_json)?;
    Ok(acorde_core::score_duration_secs_region(
        &score,
        (start_measure, end_measure),
    ))
}

/// Respell all pitches in a score (no undo). Returns the modified score as a JSON string.
///
/// `prefer_flat`: when `true` uses flat spellings (e.g. Db instead of C#).
#[wasm_bindgen]
pub fn respell_score(score_json: &str, prefer_flat: bool) -> Result<String, JsValue> {
    let mut score = score_from_json(score_json)?;
    acorde_core::respell_score(&mut score, prefer_flat);
    score_to_json(&score)
}

/// Respell all pitches to match the score's key signature (no undo).
///
/// Flat-key signatures use flat spellings; sharp-key and C major use sharps.
#[wasm_bindgen]
pub fn respell_score_to_key(score_json: &str) -> Result<String, JsValue> {
    let mut score = score_from_json(score_json)?;
    acorde_core::respell_score_to_key(&mut score);
    score_to_json(&score)
}

/// Return the number of beats available in a voice before the measure is full (≥ 0.0).
///
/// Correctly accounts for tuplet scaling via `Note::beats()`.
/// Returns an error if any index is out of range.
#[wasm_bindgen]
pub fn measure_beats_remaining(
    score_json: &str,
    part_index: usize,
    staff_index: usize,
    measure_index: usize,
    voice_index: usize,
) -> Result<f64, JsValue> {
    let score = score_from_json(score_json)?;
    acorde_core::measure_beats_remaining(
        &score,
        part_index,
        staff_index,
        measure_index,
        voice_index,
    )
    .map_err(js_err)
}

/// Convert a MIDI note number (0–127) to a `Pitch` JSON object.
///
/// `prefer_flat`: `true` = Db/Eb/Gb/Ab/Bb spelling; `false` = C#/D#/F#/G#/A#.
#[wasm_bindgen]
pub fn pitch_from_midi(midi: u8, prefer_flat: bool) -> Result<String, JsValue> {
    let pitch = acorde_core::Pitch::from_midi(midi, prefer_flat);
    serde_json::to_string(&pitch).map_err(|e| js_err(format!("pitch serialization failed: {e}")))
}

/// Parse scientific pitch notation (`"C4"`, `"F#5"`, `"Bb3"`) into a `Pitch` JSON object.
///
/// Returns an error if the string cannot be parsed.
#[wasm_bindgen]
pub fn pitch_from_str(s: &str) -> Result<String, JsValue> {
    let pitch: acorde_core::Pitch = s
        .parse()
        .map_err(|_| js_err(format!("invalid pitch string: {s}")))?;
    serde_json::to_string(&pitch).map_err(|e| js_err(format!("pitch serialization failed: {e}")))
}

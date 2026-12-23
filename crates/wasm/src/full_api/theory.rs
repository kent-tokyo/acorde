use super::*;

// ── GM lookup ─────────────────────────────────────────────────────────────────

/// Return the General MIDI Level 1 program name for a 0-based program number.
/// Returns `"Unknown"` for values >= 128.
#[wasm_bindgen]
pub fn gm_program_name(program: u8) -> String {
    acorde_core::program_name(program).to_string()
}

/// Return the General MIDI percussion instrument name for a MIDI note number (35–81).
/// Returns `"Unknown Drum"` outside the standard range.
#[wasm_bindgen]
pub fn gm_drum_name(note: u8) -> String {
    acorde_core::drum_name(note).to_string()
}

// ── Theory ────────────────────────────────────────────────────────────────────

/// Compute the signed chromatic interval from `pitch1` to `pitch2`.
///
/// Returns an `Interval` JSON object with fields `semitones` (signed i16) and a
/// `display` string such as `"P5"`, `"M3"`, `"m7"`.
#[wasm_bindgen]
pub fn interval_between(pitch1_json: &str, pitch2_json: &str) -> Result<String, JsValue> {
    let a: acorde_core::Pitch = serde_json::from_str(pitch1_json)
        .map_err(|e| js_err(format!("invalid pitch1 JSON: {e}")))?;
    let b: acorde_core::Pitch = serde_json::from_str(pitch2_json)
        .map_err(|e| js_err(format!("invalid pitch2 JSON: {e}")))?;
    let iv = acorde_core::Interval::between(&a, &b);
    serde_json::to_string(&iv).map_err(|e| js_err(format!("interval serialization failed: {e}")))
}

/// Return the accidental alter (`-1`, `0`, or `+1`) for a diatonic step in a key signature.
///
/// `step_char`: single letter `"C"`, `"D"`, `"E"`, `"F"`, `"G"`, `"A"`, or `"B"` (case-insensitive).
#[wasm_bindgen]
pub fn key_alter_for_step(key_json: &str, step_char: &str) -> Result<i8, JsValue> {
    let key: acorde_core::KeySignature =
        serde_json::from_str(key_json).map_err(|e| js_err(format!("invalid key JSON: {e}")))?;
    let step = acorde_core::Step::from_char(
        step_char
            .chars()
            .next()
            .ok_or_else(|| js_err("empty step_char"))?,
    )
    .ok_or_else(|| js_err(format!("invalid step character: {step_char}")))?;
    Ok(key.alter_for_step(&step))
}

/// True if `pitch` is diatonic to the given key signature (octave-independent).
#[wasm_bindgen]
pub fn key_contains_pitch(key_json: &str, pitch_json: &str) -> Result<bool, JsValue> {
    let key: acorde_core::KeySignature =
        serde_json::from_str(key_json).map_err(|e| js_err(format!("invalid key JSON: {e}")))?;
    let pitch: acorde_core::Pitch =
        serde_json::from_str(pitch_json).map_err(|e| js_err(format!("invalid pitch JSON: {e}")))?;
    Ok(key.contains_pitch(&pitch))
}

/// Human-readable key name: `"C major"`, `"G major"`, `"F# minor"`, `"Bb major"` etc.
#[wasm_bindgen]
pub fn key_display_name(key_json: &str) -> Result<String, JsValue> {
    let key: acorde_core::KeySignature =
        serde_json::from_str(key_json).map_err(|e| js_err(format!("invalid key JSON: {e}")))?;
    Ok(key.display_name())
}

/// Detect the chord name from a JSON array of `Pitch` objects.
///
/// Returns a `ChordSymbol` JSON object, or JSON `null` if fewer than 2 pitches are
/// provided or no template matches.
/// Inversions are detected automatically; slash-chord bass is set when applicable.
#[wasm_bindgen]
pub fn detect_chord(pitches_json: &str) -> Result<String, JsValue> {
    let pitches: Vec<acorde_core::Pitch> = serde_json::from_str(pitches_json)
        .map_err(|e| js_err(format!("invalid pitches JSON: {e}")))?;
    let result = acorde_core::detect_chord(&pitches);
    serde_json::to_string(&result).map_err(|e| js_err(format!("chord serialization failed: {e}")))
}

/// Add display chord symbols backed by actual lower-hand block chords in a source score.
/// Returns JSON with a newly annotated score, source/target note addresses, count and
/// diagnostics. Neither input is modified; an absent source lower staff adds no symbols.
#[wasm_bindgen]
pub fn annotate_authored_chords(
    target_json: &str,
    source_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let target = score_from_json(target_json)?;
    let source = score_from_json(source_json)?;
    let options: acorde_core::AuthoredChordOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::annotate_from_authored_chords(&target, &source, &options);
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("authored chord serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Extract exact source chord positions and a loss-aware preset selection.
#[wasm_bindgen]
pub fn extract_chord_plan(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::ChordPlanExtractionOptions = parse_json(
        options_json,
        "chord plan extraction",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::extract_chord_plan(&score, &options))
        .map_err(|error| js_err(format!("chord plan serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Suggest bounded, explicitly attributed chord plans from a canonical melody.
#[wasm_bindgen]
pub fn suggest_chord_plans(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::ChordProposalRequest =
        parse_json(request_json, "chord proposal", MAX_CHORD_PLAN_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::suggest_chord_plans(&score, &request))
        .map_err(|error| js_err(format!("chord proposals serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Reharmonize while retaining selected zero-based source-plan entry indices.
#[wasm_bindgen]
pub fn suggest_chord_plans_at_positions(
    score_json: &str,
    request_json: &str,
    positions_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::ChordProposalRequest =
        parse_json(request_json, "chord proposal", MAX_CHORD_PLAN_JSON_BYTES)?;
    let positions: Vec<acorde_core::ChordPlanPosition> =
        parse_json(positions_json, "harmonic positions", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::suggest_chord_plans_at_positions(
        &score, &request, &positions,
    ))
    .map_err(|error| {
        js_err(format!(
            "positioned chord proposals serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Reharmonize while retaining selected zero-based source-plan entry indices.
#[wasm_bindgen]
pub fn suggest_chord_plans_with_locks(
    score_json: &str,
    request_json: &str,
    locks_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::ChordProposalRequest =
        parse_json(request_json, "chord proposal", MAX_CHORD_PLAN_JSON_BYTES)?;
    let locks: Vec<usize> = parse_json(locks_json, "chord locks", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::suggest_chord_plans_with_locks(
        &score, &request, &locks,
    ))
    .map_err(|error| {
        js_err(format!(
            "locked chord proposals serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Build harmonic-change positions from caller-authored phrase pacing.
#[wasm_bindgen]
pub fn suggest_phrase_harmony(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::PhraseHarmonyRequest = parse_json(
        request_json,
        "phrase harmony request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::suggest_phrase_harmony(&score, &request))
        .map_err(|error| js_err(format!("phrase harmony serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Assess each proposed harmony against the strict built-in preset engine.
#[wasm_bindgen]
pub fn assess_chord_presets(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::ChordProposalRequest =
        parse_json(request_json, "chord proposal", MAX_CHORD_PLAN_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::assess_chord_presets(&score, &request)).map_err(|error| {
        js_err(format!(
            "chord preset assessment serialization failed: {error}"
        ))
    })
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a persisted chord proposal through an independently selected preset.
#[wasm_bindgen]
pub fn arrange_from_chord_proposal(
    score_json: &str,
    resolved_json: &str,
    preset_id: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedChordProposal = parse_json(
        resolved_json,
        "resolved chord proposal",
        MAX_CHORD_PLAN_JSON_BYTES,
    )?;
    serde_json::to_string(&acorde_core::arrange_from_chord_proposal(
        &score, &resolved, preset_id,
    ))
    .map_err(|error| {
        js_err(format!(
            "proposed arrangement serialization failed: {error}"
        ))
    })
}

/// Return the Roman numeral analysis of a chord in the context of a key.
///
/// `chord_json`: JSON-encoded `ChordSymbol` (e.g. `{"root":"G","kind":"dominant","bass":null}`).
/// `key_json`: JSON-encoded `KeySignature` (e.g. `{"fifths":0,"mode":"major"}`).
/// Returns a JSON string such as `"V7"`, `"ii"`, `"viio"`, or JSON `null` if the chord root
/// falls outside the key's scale.
#[wasm_bindgen]
pub fn roman_numeral(chord_json: &str, key_json: &str) -> Result<String, JsValue> {
    let chord: acorde_core::ChordSymbol =
        serde_json::from_str(chord_json).map_err(|e| js_err(format!("invalid chord JSON: {e}")))?;
    let key: acorde_core::KeySignature =
        serde_json::from_str(key_json).map_err(|e| js_err(format!("invalid key JSON: {e}")))?;
    let result = acorde_core::roman_numeral(&chord, &key);
    serde_json::to_string(&result).map_err(|e| js_err(format!("serialization failed: {e}")))
}

/// Find the scale that best fits a set of pitches.
///
/// `pitches_json`: JSON array of `Pitch` objects.
/// Returns a JSON `Scale` object (`{"root":{…},"kind":"Major"}`) or JSON `null` if the array
/// is empty.
#[wasm_bindgen]
pub fn best_fit_scale(pitches_json: &str) -> Result<String, JsValue> {
    let pitches: Vec<acorde_core::Pitch> = serde_json::from_str(pitches_json)
        .map_err(|e| js_err(format!("invalid pitches JSON: {e}")))?;
    let result = acorde_core::Scale::best_fit(&pitches);
    serde_json::to_string(&result).map_err(|e| js_err(format!("serialization failed: {e}")))
}

/// MIDI note number of the middle staff line for a `Clef` JSON value.
///
/// Used for stem direction heuristics. Treble=71 (B4), Bass=50 (D3), Alto=60 (C4),
/// Tenor=57 (A3), Percussion=71.
#[wasm_bindgen]
pub fn clef_middle_line_midi(clef_json: &str) -> Result<u8, JsValue> {
    let clef: acorde_core::Clef =
        serde_json::from_str(clef_json).map_err(|e| js_err(format!("invalid clef JSON: {e}")))?;
    Ok(clef.middle_line_midi())
}

/// Suggest stem direction for a set of pitches in a given clef.
///
/// Returns `true` if the stem should point up (average MIDI < middle line),
/// `false` for stem down. Empty pitch arrays (rests) always return `true`.
///
/// `pitches_json`: JSON array of `Pitch` objects.
/// `clef_json`: JSON-encoded `Clef` value (e.g. `"\"Treble\""`).
#[wasm_bindgen]
pub fn suggested_stem_up(pitches_json: &str, clef_json: &str) -> Result<bool, JsValue> {
    let pitches: Vec<acorde_core::Pitch> = serde_json::from_str(pitches_json)
        .map_err(|e| js_err(format!("invalid pitches JSON: {e}")))?;
    let clef: acorde_core::Clef =
        serde_json::from_str(clef_json).map_err(|e| js_err(format!("invalid clef JSON: {e}")))?;
    Ok(acorde_core::suggested_stem_up(&pitches, &clef))
}

/// Compute recommended `BeamState` values for a voice's notes.
///
/// Groups beamable notes (eighth or shorter, non-rest) within beat boundaries
/// derived from the time signature. Returns a JSON array of `BeamState` strings.
///
/// `notes_json`: JSON array of `Note` objects (a full voice).
/// `time_sig_json`: JSON-encoded `TimeSignature`.
#[wasm_bindgen]
pub fn compute_beams(notes_json: &str, time_sig_json: &str) -> Result<String, JsValue> {
    let notes: Vec<acorde_core::Note> =
        serde_json::from_str(notes_json).map_err(|e| js_err(format!("invalid notes JSON: {e}")))?;
    let time_sig: acorde_core::TimeSignature = serde_json::from_str(time_sig_json)
        .map_err(|e| js_err(format!("invalid time_sig JSON: {e}")))?;
    let states = acorde_core::compute_beams(&notes, &time_sig);
    serde_json::to_string(&states).map_err(|e| js_err(format!("beam serialization failed: {e}")))
}

/// Write meter-aware beam states into every voice of a score (JSON string) that has no
/// authored beams, and return the updated score JSON.
///
/// Use this for newly composed notes: afterwards `render_score_svg` and
/// `serialize_musicxml` show the same beat-based groups without any display option.
/// Voices that already carry a beam state are left unchanged, and notes marked
/// `explicit_unbeamed` stay flagged. See `acorde_core::Score::apply_auto_beams`.
#[wasm_bindgen]
pub fn apply_auto_beams(score_json: &str) -> Result<String, JsValue> {
    let mut score = score_from_json(score_json)?;
    score.apply_auto_beams();
    score_to_json(&score)
}

/// Return the stable i18n key for a JSON-encoded `Command`.
///
/// Returns strings like `"AddNote"`, `"SetTempo"`, etc.
/// Use this to look up translations without hard-coding English labels.
#[wasm_bindgen]
pub fn command_key_from_json(cmd_json: &str) -> Result<String, JsValue> {
    let cmd: acorde_core::Command =
        serde_json::from_str(cmd_json).map_err(|e| js_err(format!("invalid command JSON: {e}")))?;
    Ok(acorde_core::command_key(&cmd))
}

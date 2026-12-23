use super::*;

// ── Score operations ──────────────────────────────────────────────────────────

/// Validate a score. Returns a JSON `ValidationReport` with `errors` and `warnings` arrays.
#[wasm_bindgen]
pub fn validate_score(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_core::validate(&score);
    serde_json::to_string(&report)
        .map_err(|e| js_err(format!("validation serialization failed: {e}")))
}

/// Transpose all notes in a score by `semitones` (positive = up).
#[wasm_bindgen]
pub fn transpose_score(score_json: &str, semitones: i8) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let transposed = acorde_core::transpose_checked(&score, semitones).map_err(js_err)?;
    score_to_json(&transposed)
}

/// Assign deterministic string/fret positions to eligible tablature notes.
///
/// Existing positions, rests, chords, and notes outside the configured 0–24 fret
/// range are preserved unchanged. Returns the updated score JSON.
#[wasm_bindgen]
pub fn assign_tablature_positions(score_json: &str) -> Result<String, JsValue> {
    let mut score = score_from_json(score_json)?;
    acorde_core::assign_tablature_positions(&mut score);
    score_to_json(&score)
}

/// Select one authored fingering candidate without modifying the score.
///
/// `policy` accepts `source-order`, `lowest`, or `highest`. The result is a
/// JSON number, or `null` when the addressed note has no fingering candidates.
#[wasm_bindgen]
pub fn select_fingering(
    score_json: &str,
    part: usize,
    staff: usize,
    measure: usize,
    voice: usize,
    note: usize,
    policy: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let policy = match policy {
        "source-order" | "source" => acorde_core::FingeringSelectionPolicy::SourceOrder,
        "lowest" | "lowest-number" => acorde_core::FingeringSelectionPolicy::LowestNumber,
        "highest" | "highest-number" => acorde_core::FingeringSelectionPolicy::HighestNumber,
        _ => {
            return Err(js_err(
                "unknown fingering policy; expected source-order, lowest, or highest",
            ));
        }
    };
    let addressed_note = score
        .parts
        .get(part)
        .and_then(|part_value| part_value.staves.get(staff))
        .and_then(|staff_value| staff_value.measures.get(measure))
        .and_then(|measure_value| measure_value.voices.get(voice))
        .and_then(|voice_value| voice_value.get(note))
        .ok_or_else(|| js_err("fingering note address is out of range"))?;
    let selected = addressed_note.select_fingering(policy);
    serde_json::to_string(&selected)
        .map_err(|e| js_err(format!("fingering selection serialization failed: {e}")))
}

/// Extract a single part (0-based) from a score.
#[wasm_bindgen]
pub fn extract_part(score_json: &str, part_index: usize) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let extracted = score
        .extract_part_checked(part_index)
        .map_err(|err| match err {
            acorde_core::Error::PartNotFound(_) => {
                js_err(format!("part index {part_index} out of range"))
            }
            other => js_err(other),
        })?;
    score_to_json(&extracted)
}

/// Merge two scores: append parts of `score_b` into `score_a`.
#[wasm_bindgen]
pub fn merge_scores(score_a_json: &str, score_b_json: &str) -> Result<String, JsValue> {
    let a = score_from_json(score_a_json)?;
    let b = score_from_json(score_b_json)?;
    let merged = a.merge_checked(&b).map_err(js_err)?;
    score_to_json(&merged)
}

/// Compute the diff between two scores. Returns a JSON array of `ScoreChange` objects.
#[wasm_bindgen]
pub fn diff_scores(score_a_json: &str, score_b_json: &str) -> Result<String, JsValue> {
    let a = score_from_json(score_a_json)?;
    let b = score_from_json(score_b_json)?;
    let changes = acorde_core::diff(&a, &b);
    serde_json::to_string(&changes).map_err(|e| js_err(format!("diff serialization failed: {e}")))
}

/// Compare independently parsed scores by written musical position. Returns note addresses,
/// added/removed/modified classifications, changed fields and alignment diagnostics.
/// Existing structural diff and patch operations are unchanged.
#[wasm_bindgen]
pub fn compare_musical_positions(
    reference_json: &str,
    current_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let reference = score_from_json(reference_json)?;
    let current = score_from_json(current_json)?;
    let options: acorde_core::MusicalComparisonOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::compare_musical_positions(&reference, &current, &options);
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("musical comparison serialization failed: {error}")))
}

/// Compare two canonical score JSON values and return score and analysis gate status.
///
/// This is intentionally limited to canonical score inputs. Import/export diagnostics belong
/// to the format-specific `*_report` APIs and are not inferred here.
#[wasm_bindgen]
pub fn compatibility_report(score_a_json: &str, score_b_json: &str) -> Result<String, JsValue> {
    let a = score_from_json(score_a_json)?;
    let b = score_from_json(score_b_json)?;
    let changes = acorde_core::diff(&a, &b);
    let analysis_a = acorde_analysis::analyze_score(&a);
    let analysis_b = acorde_analysis::analyze_score(&b);
    let analysis_diff = acorde_analysis::diff_analysis(&analysis_a, &analysis_b);
    let report = serde_json::json!({
        "schema_version": 1,
        "change_count": changes.len(),
        "semantic_equivalent": changes.is_empty(),
        "analysis_changed_categories": analysis_diff.changed_categories,
        "analysis_equivalent": analysis_diff.is_empty(),
        "lossless": changes.is_empty(),
        "changes": changes,
    });
    serde_json::to_string(&report)
        .map_err(|e| js_err(format!("compatibility report serialization failed: {e}")))
}

/// Compute portable patch operations between two scores. The returned JSON array can be stored,
/// transmitted, and applied later with [`apply_score_patch`].
#[wasm_bindgen]
pub fn score_patch(score_a_json: &str, score_b_json: &str) -> Result<String, JsValue> {
    let a = score_from_json(score_a_json)?;
    let b = score_from_json(score_b_json)?;
    let patches = acorde_core::score_patch(&a, &b);
    serde_json::to_string(&patches).map_err(|e| js_err(format!("patch serialization failed: {e}")))
}

/// Apply a JSON array produced by [`score_patch`] to a score and return the patched score JSON.
/// The input score is never modified.
#[wasm_bindgen]
pub fn apply_score_patch(score_json: &str, patches_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let patches: Vec<acorde_core::ScorePatch> = serde_json::from_str(patches_json)
        .map_err(|e| js_err(format!("invalid score patch JSON: {e}")))?;
    let patched = acorde_core::apply_patch(&score, &patches).map_err(js_err)?;
    score_to_json(&patched)
}

/// Apply one JSON-encoded core command to a validated score without mutating the input.
///
/// The result is `{ "score": <score>, "hint": <change hint> }`, allowing stateless browser
/// adapters to keep their own snapshot/history boundary while reusing the same checked command
/// engine as the stateful [`ScoreEngine`] class. This is intentionally a single-command boundary;
/// callers needing one undo entry for several edits should use the stateful class or a core batch
/// command.
#[wasm_bindgen]
pub fn apply_score_command(score_json: &str, command_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let command: Command = parse_json(command_json, "command", MAX_SMALL_JSON_BYTES)?;
    let mut engine = acorde_core::ScoreEngine::new();
    engine.try_replace_score(score).map_err(js_err)?;
    let hint = engine.apply(command).map_err(js_err)?;
    serde_json::to_string(&serde_json::json!({
        "score": engine.score,
        "hint": hint,
    }))
    .map_err(|e| js_err(format!("command result serialization failed: {e}")))
}

/// Preview a structural command without changing the supplied score.
///
/// The returned `StructuralChangePlan` reports whether the command can apply,
/// affected note addresses, resulting voice structure, and conflict or
/// validation diagnostics. Only score-structural commands are accepted.
#[wasm_bindgen]
pub fn plan_structural_change(score_json: &str, command_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let command: Command = parse_json(command_json, "command", MAX_SMALL_JSON_BYTES)?;
    let plan = acorde_core::plan_structural_change(&score, &command).map_err(js_err)?;
    serde_json::to_string(&plan)
        .map_err(|e| js_err(format!("structural change plan serialization failed: {e}")))
}

/// Compute statistics for a score (JSON string).
///
/// Returns a `ScoreStats` JSON object with fields:
/// `measure_count`, `note_count`, `rest_count`, `part_count`, `estimated_duration_secs`.
#[wasm_bindgen]
pub fn score_statistics(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let stats = score.statistics();
    serde_json::to_string(&stats)
        .map_err(|e| js_err(format!("statistics serialization failed: {e}")))
}

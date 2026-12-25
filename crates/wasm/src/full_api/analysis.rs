use super::*;

// ── Explainable analysis ─────────────────────────────────────────────────────

/// Analyze chord labels, adjacent melodic intervals, and major/minor key candidates.
///
/// Every result includes stable `NoteAddr` evidence and a rule identifier. Key estimation
/// preserves all tied best candidates rather than inventing a single answer.
#[wasm_bindgen]
pub fn analyze_score(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let analysis = acorde_analysis::analyze_score(&score);
    serde_json::to_string(&analysis)
        .map_err(|e| js_err(format!("analysis serialization failed: {e}")))
}

/// Locate written two-voice quartets across parts and bar lines as JSON.
///
/// The result has the same `score_fingerprint` and `quartets` fields as the
/// `acorde analyze-voice-leading` CLI command.
#[wasm_bindgen]
pub fn analyze_voice_leading_quartets(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let report = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "quartets": acorde_analysis::analyze_voice_leading_quartets(&score),
    });
    serde_json::to_string(&report)
        .map_err(|error| js_err(format!("voice-leading serialization failed: {error}")))
}

/// Read every sounding slice as a Roman numeral as JSON.
///
/// `key` is a key name such as `f# minor` (empty for the Aarden-Essen
/// estimate of the whole score); `local_radius` ≥ 0 estimates a key per
/// measure instead and is ignored when `key` is given. The result has the
/// same `score_fingerprint` and `roman_numerals` fields as the
/// `acorde analyze-roman` CLI command.
#[wasm_bindgen]
pub fn analyze_roman_numerals(
    score_json: &str,
    key: &str,
    local_radius: i32,
    prefer_secondary_dominants: bool,
) -> Result<String, JsValue> {
    use acorde_analysis::{RomanKeySource, SpelledKey};
    let source = if !key.trim().is_empty() {
        RomanKeySource::Fixed(
            SpelledKey::parse(key)
                .ok_or_else(|| js_err(format!("unrecognized key name: {key}")))?,
        )
    } else if let Ok(radius) = usize::try_from(local_radius) {
        RomanKeySource::Local(radius)
    } else {
        RomanKeySource::Global
    };
    let score = validated_score_from_json(score_json)?;
    let report = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "roman_numerals": acorde_analysis::analyze_roman_numerals(&score, &source, prefer_secondary_dominants),
    });
    serde_json::to_string(&report)
        .map_err(|error| js_err(format!("roman numeral serialization failed: {error}")))
}

/// Realize a Roman numeral figure (`V65/V`, `It6`) in a key (`C major`,
/// `f# minor`) as JSON with `pitches` (such as `F#5`), `root`,
/// `scale_degree`, `roman_numeral` and `secondary_key`, as music21's
/// `RomanNumeral(figure, key)` does.
#[wasm_bindgen]
pub fn realize_roman_numeral(figure: &str, key: &str) -> Result<String, JsValue> {
    let key = acorde_analysis::SpelledKey::parse(key)
        .ok_or_else(|| js_err(format!("unrecognized key name: {key}")))?;
    let chord = acorde_analysis::roman_numeral_chord(figure, &key)
        .map_err(|error| js_err(format!("cannot read {figure}: {error}")))?;
    let name = |p: &acorde_core::Pitch| format!("{}{}", acorde_analysis::pitch_name(p), p.octave);
    let report = serde_json::json!({
        "figure": chord.figure,
        "key": chord.key.name(),
        "pitches": chord.pitches.iter().map(name).collect::<Vec<_>>(),
        "root": name(&chord.root),
        "scale_degree": chord.scale_degree,
        "roman_numeral": chord.roman_numeral,
        "secondary_key": chord.secondary_key.as_ref().map(acorde_analysis::SpelledKey::name),
    });
    serde_json::to_string(&report)
        .map_err(|error| js_err(format!("roman numeral serialization failed: {error}")))
}

/// Pitches of a scale as JSON (`kind`, `tonic`, `pitches`), as music21's
/// `getPitches(minPitch, maxPitch, direction)`; `min`, `max` and
/// `direction` (`asc`, `desc` or `bi`) may be empty.
#[wasm_bindgen]
pub fn scale_pitches(
    kind: &str,
    tonic: &str,
    min: &str,
    max: &str,
    direction: &str,
) -> Result<String, JsValue> {
    use acorde_analysis::ScaleDirection;
    let pitch = |text: &str| {
        acorde_analysis::parse_pitch_name(text)
            .ok_or_else(|| js_err(format!("unrecognized pitch name: {text}")))
    };
    let optional = |text: &str| (!text.is_empty()).then(|| pitch(text)).transpose();
    let kind = acorde_analysis::ScaleKind::parse(kind)
        .ok_or_else(|| js_err(format!("unknown scale kind: {kind}")))?;
    let direction = match direction {
        "" => None,
        "asc" => Some(ScaleDirection::Ascending),
        "desc" => Some(ScaleDirection::Descending),
        "bi" => Some(ScaleDirection::Bidirectional),
        other => {
            return Err(js_err(format!(
                "direction must be asc, desc or bi, not {other}"
            )));
        }
    };
    let scale = acorde_analysis::ConcreteScale::new(kind, pitch(tonic)?);
    let pitches = scale
        .pitches(optional(min)?.as_ref(), optional(max)?.as_ref(), direction)
        .map_err(|error| js_err(format!("cannot realize the scale: {error}")))?;
    let name = |p: &acorde_core::Pitch| format!("{}{}", acorde_analysis::pitch_name(p), p.octave);
    let report = serde_json::json!({
        "kind": kind.name(),
        "tonic": name(scale.tonic()),
        "pitches": pitches.iter().map(name).collect::<Vec<_>>(),
    });
    serde_json::to_string(&report)
        .map_err(|error| js_err(format!("scale serialization failed: {error}")))
}

/// Melodic profile of every part and staff as JSON, with the same
/// `score_fingerprint` and `melodies` fields as `acorde analyze-melody`.
#[wasm_bindgen]
pub fn analyze_melody(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let report = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "melodies": acorde_analysis::analyze_melody(&score),
    });
    serde_json::to_string(&report)
        .map_err(|error| js_err(format!("melodic profile serialization failed: {error}")))
}

/// Keep only a selection of a score (music21-style `Stream` filtering).
///
/// `selection_json` is a `ScoreSelection` object such as
/// `{"parts":[0],"voices":[0],"measures":[4,11]}` (any field may be left
/// out). Unselected voices are emptied and the shape is kept, so note
/// addresses in any analysis of the returned score JSON name notes of the
/// original score.
#[wasm_bindgen]
pub fn select_score(score_json: &str, selection_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let selection: acorde_analysis::ScoreSelection = serde_json::from_str(selection_json)
        .map_err(|error| js_err(format!("invalid selection: {error}")))?;
    let selected = acorde_analysis::select_score(&score, &selection)
        .map_err(|error| js_err(error.to_string()))?;
    serde_json::to_string(&selected)
        .map_err(|error| js_err(format!("score serialization failed: {error}")))
}

/// The sounding slices of a score written as chords on a grand staff
/// (music21 `Score.chordify()`), as score JSON that can be rendered,
/// exported or analyzed again.
#[wasm_bindgen]
pub fn chordify_score(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    serde_json::to_string(&acorde_analysis::chordify_score(&score))
        .map_err(|error| js_err(format!("score serialization failed: {error}")))
}

/// Authentic and half cadence arrivals from the learned DCML detector, with
/// the same fields as `acorde analyze-cadences --method learned`.
///
/// Throws in builds without the `learned-models` feature (the default).
#[wasm_bindgen]
pub fn analyze_learned_cadences(score_json: &str) -> Result<String, JsValue> {
    #[cfg(feature = "learned-models")]
    {
        let score = validated_score_from_json(score_json)?;
        let report = serde_json::json!({
            "score_fingerprint": acorde_analysis::score_fingerprint(&score),
            "method": "learned",
            "threshold": acorde_analysis::LEARNED_CADENCE_THRESHOLD,
            "learned_cadences": acorde_analysis::analyze_learned_cadences(&score),
        });
        serde_json::to_string(&report)
            .map_err(|error| js_err(format!("cadence serialization failed: {error}")))
    }
    #[cfg(not(feature = "learned-models"))]
    {
        let _ = score_json;
        Err(js_err(NO_LEARNED_MODELS))
    }
}

/// Chords, inversions, local keys and Roman numerals from the learned harmony
/// model, with the same fields as `acorde analyze-harmony`.
///
/// Throws in builds without the `learned-models` feature (the default).
#[wasm_bindgen]
pub fn analyze_harmony(score_json: &str) -> Result<String, JsValue> {
    #[cfg(feature = "learned-models")]
    {
        let score = validated_score_from_json(score_json)?;
        let analysis = acorde_analysis::analyze_harmony(&score);
        let report = serde_json::json!({
            "score_fingerprint": acorde_analysis::score_fingerprint(&score),
            "model_id": analysis.model_id,
            "segments": analysis.segments,
        });
        serde_json::to_string(&report)
            .map_err(|error| js_err(format!("harmony serialization failed: {error}")))
    }
    #[cfg(not(feature = "learned-models"))]
    {
        let _ = score_json;
        Err(js_err(NO_LEARNED_MODELS))
    }
}

#[cfg(not(feature = "learned-models"))]
const NO_LEARNED_MODELS: &str =
    "this build has no learned models; rebuild with --features learned-models";

/// Rank all major/minor keys in a score by the Aarden-Essen profile.
///
/// The returned JSON is an array of `KeyEstimate` objects. This opt-in route
/// leaves the default `analyze_score` contract unchanged.
#[wasm_bindgen]
pub fn estimate_keys_with_aarden_essen_profile(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let estimates = acorde_analysis::estimate_keys_with_aarden_essen_profile(&score);
    serde_json::to_string(&estimates)
        .map_err(|e| js_err(format!("key estimate serialization failed: {e}")))
}

/// Return the schema-versioned analysis cache key for a score JSON string.
#[wasm_bindgen]
pub fn analysis_cache_key(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    Ok(acorde_analysis::analysis_cache_key(&score))
}

/// Compare two serialized analysis results and return a deterministic category-level diff.
#[wasm_bindgen]
pub fn diff_analysis(previous_json: &str, current_json: &str) -> Result<String, JsValue> {
    let previous: acorde_analysis::AnalysisResult =
        parse_json(previous_json, "previous analysis", MAX_SMALL_JSON_BYTES)?;
    let current: acorde_analysis::AnalysisResult =
        parse_json(current_json, "current analysis", MAX_SMALL_JSON_BYTES)?;
    let diff = acorde_analysis::diff_analysis(&previous, &current);
    serde_json::to_string(&diff)
        .map_err(|e| js_err(format!("analysis diff serialization failed: {e}")))
}

/// Return deterministic analysis explanations whose evidence contains a NoteAddr JSON object.
#[wasm_bindgen]
pub fn analysis_provenance(analysis_json: &str, address_json: &str) -> Result<String, JsValue> {
    let analysis: acorde_analysis::AnalysisResult =
        parse_json(analysis_json, "analysis", MAX_SCORE_JSON_BYTES)?;
    let address: acorde_core::NoteAddr =
        parse_json(address_json, "analysis address", MAX_SMALL_JSON_BYTES)?;
    serde_json::to_string(&acorde_analysis::analysis_provenance(&analysis, &address))
        .map_err(|e| js_err(format!("analysis provenance serialization failed: {e}")))
}

/// Compare two analysis results and return the category diff plus before/after explanations.
#[wasm_bindgen]
pub fn explain_analysis_change(
    previous_json: &str,
    current_json: &str,
    address_json: &str,
) -> Result<String, JsValue> {
    let previous: acorde_analysis::AnalysisResult =
        parse_json(previous_json, "previous analysis", MAX_SCORE_JSON_BYTES)?;
    let current: acorde_analysis::AnalysisResult =
        parse_json(current_json, "current analysis", MAX_SCORE_JSON_BYTES)?;
    let address: acorde_core::NoteAddr =
        parse_json(address_json, "analysis address", MAX_SMALL_JSON_BYTES)?;
    serde_json::to_string(&acorde_analysis::explain_analysis_change(
        &previous, &current, &address,
    ))
    .map_err(|e| {
        js_err(format!(
            "analysis change explanation serialization failed: {e}"
        ))
    })
}

/// Return conservative analysis categories affected by a serialized engine change hint.
#[wasm_bindgen]
pub fn affected_analysis_categories(change_hint_json: &str) -> Result<String, JsValue> {
    let hint: acorde_core::ChangeHint =
        parse_json(change_hint_json, "change hint", MAX_SMALL_JSON_BYTES)?;
    let categories = acorde_analysis::affected_categories_for_change_hint(&hint);
    serde_json::to_string(&categories)
        .map_err(|e| js_err(format!("analysis impact serialization failed: {e}")))
}

/// Return a dependency-aware refresh plan for a serialized engine change hint.
#[wasm_bindgen]
pub fn analysis_refresh_plan(change_hint_json: &str) -> Result<String, JsValue> {
    let hint: acorde_core::ChangeHint =
        parse_json(change_hint_json, "change hint", MAX_SMALL_JSON_BYTES)?;
    serde_json::to_string(&acorde_analysis::analysis_refresh_plan(&hint))
        .map_err(|e| js_err(format!("analysis refresh plan serialization failed: {e}")))
}

/// JavaScript-visible bounded cache for deterministic score analysis.
#[wasm_bindgen]
pub struct AnalysisCache {
    inner: acorde_analysis::AnalysisCache,
}

#[wasm_bindgen]
impl AnalysisCache {
    /// Create an analysis cache with a fixed maximum number of score results.
    #[wasm_bindgen(constructor)]
    pub fn new(capacity: usize) -> Result<AnalysisCache, JsValue> {
        let inner = acorde_analysis::AnalysisCache::with_capacity(capacity).map_err(js_err)?;
        Ok(Self { inner })
    }

    /// Analyze one score JSON string, reusing a matching cached result.
    pub fn analyze(&mut self, score_json: &str) -> Result<String, JsValue> {
        let score = validated_score_from_json(score_json)?;
        let result = self.inner.analyze(&score);
        serde_json::to_string(&result)
            .map_err(|e| js_err(format!("analysis serialization failed: {e}")))
    }

    /// Analyze a JSON array of scores, preserving input order and reusing duplicate results.
    pub fn analyze_batch(&mut self, scores_json: &str) -> Result<String, JsValue> {
        let scores: Vec<Score> = parse_json(scores_json, "scores", MAX_SCORE_JSON_BYTES)?;
        if scores
            .iter()
            .any(|score| !acorde_core::validate(score).is_valid())
        {
            return Err(js_err("scores contain a structurally invalid score"));
        }
        let results = self.inner.analyze_batch(&scores);
        serde_json::to_string(&results)
            .map_err(|e| js_err(format!("analysis batch serialization failed: {e}")))
    }

    /// Reclaim a previous score snapshot and analyze its replacement.
    pub fn analyze_after_edit(
        &mut self,
        previous_json: &str,
        current_json: &str,
    ) -> Result<String, JsValue> {
        let previous = validated_score_from_json(previous_json)?;
        let current = validated_score_from_json(current_json)?;
        let result = self.inner.analyze_after_edit(&previous, &current);
        serde_json::to_string(&result)
            .map_err(|e| js_err(format!("analysis serialization failed: {e}")))
    }

    /// Reclaim a previous snapshot, analyze its replacement, and return changed categories.
    pub fn analyze_after_edit_with_diff(
        &mut self,
        previous_score_json: &str,
        previous_result_json: &str,
        current_json: &str,
    ) -> Result<String, JsValue> {
        let previous_score = validated_score_from_json(previous_score_json)?;
        let previous_result: acorde_analysis::AnalysisResult = parse_json(
            previous_result_json,
            "previous analysis",
            MAX_SMALL_JSON_BYTES,
        )?;
        let current = validated_score_from_json(current_json)?;
        let result =
            self.inner
                .analyze_after_edit_with_diff(&previous_score, &previous_result, &current);
        serde_json::to_string(&result)
            .map_err(|e| js_err(format!("analysis edit serialization failed: {e}")))
    }

    /// Recompute selected analysis categories after an edit and return a complete merged result.
    pub fn analyze_selected_after_edit(
        &mut self,
        previous_score_json: &str,
        previous_result_json: &str,
        current_json: &str,
        categories_json: &str,
    ) -> Result<String, JsValue> {
        let previous_score = validated_score_from_json(previous_score_json)?;
        let previous_result: acorde_analysis::AnalysisResult = parse_json(
            previous_result_json,
            "previous analysis",
            MAX_SMALL_JSON_BYTES,
        )?;
        let current = validated_score_from_json(current_json)?;
        let categories: Vec<acorde_analysis::AnalysisCategory> =
            parse_json(categories_json, "analysis categories", MAX_SMALL_JSON_BYTES)?;
        let result = self.inner.analyze_selected_after_edit(
            &previous_score,
            &previous_result,
            &current,
            &categories,
        );
        serde_json::to_string(&result)
            .map_err(|e| js_err(format!("selected analysis serialization failed: {e}")))
    }

    /// Apply a serialized ChangeHint and return the edited analysis plus category diff.
    pub fn analyze_after_edit_with_hint(
        &mut self,
        previous_score_json: &str,
        previous_result_json: &str,
        current_json: &str,
        change_hint_json: &str,
    ) -> Result<String, JsValue> {
        let previous_score = validated_score_from_json(previous_score_json)?;
        let previous_result: acorde_analysis::AnalysisResult = parse_json(
            previous_result_json,
            "previous analysis",
            MAX_SMALL_JSON_BYTES,
        )?;
        let current = validated_score_from_json(current_json)?;
        let hint: acorde_core::ChangeHint =
            parse_json(change_hint_json, "change hint", MAX_SMALL_JSON_BYTES)?;
        let result = self.inner.analyze_after_edit_with_hint(
            &previous_score,
            &previous_result,
            &current,
            &hint,
        );
        serde_json::to_string(&result)
            .map_err(|e| js_err(format!("hinted analysis serialization failed: {e}")))
    }

    /// Invalidate one score snapshot and return whether it was cached.
    pub fn invalidate(&mut self, score_json: &str) -> Result<bool, JsValue> {
        let score = validated_score_from_json(score_json)?;
        Ok(self.inner.invalidate(&score))
    }

    /// Return hit/miss counters as JSON.
    pub fn stats(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.inner.stats())
            .map_err(|e| js_err(format!("analysis cache stats serialization failed: {e}")))
    }

    /// Reset hit/miss counters without removing cached results.
    pub fn reset_stats(&mut self) {
        self.inner.reset_stats();
    }

    /// Remove all cached results.
    pub fn clear(&mut self) {
        self.inner.clear();
    }

    /// Return the number of cached results.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    /// Return the configured maximum number of cached results.
    pub fn capacity(&self) -> usize {
        self.inner.capacity()
    }

    /// Return whether the cache contains no results.
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}

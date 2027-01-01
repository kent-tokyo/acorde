use super::*;

pub(super) fn cmd_analyze(
    input: &Path,
    rank_tied_keys: bool,
    aarden_essen_keys: bool,
    coverage_keys: bool,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let mut analysis = if coverage_keys {
        acorde_analysis::analyze_score(&score)
    } else {
        analyze_summary(&score)
    };
    if aarden_essen_keys {
        analysis.key_estimates = acorde_analysis::estimate_keys_with_aarden_essen_profile(&score);
    } else if rank_tied_keys {
        analysis.key_estimates = acorde_analysis::estimate_keys_with_tonal_profile(&score);
    }
    let json = serde_json::to_string_pretty(&analysis)
        .map_err(|e| format!("analysis serialization failed: {e}"))?;
    println!("{json}");
    Ok(())
}

/// [`acorde_analysis::analyze_score`] with its key candidates replaced by the
/// best three of the Aarden-Essen tonal profile, which names the global key far
/// more often than diatonic coverage does.
pub(super) fn analyze_summary(score: &Score) -> acorde_analysis::AnalysisResult {
    let mut analysis = acorde_analysis::analyze_score(score);
    analysis.key_estimates = acorde_analysis::estimate_keys_with_aarden_essen_profile(score);
    analysis.key_estimates.truncate(3);
    analysis
}

pub(super) fn cmd_analyze_vertical(
    input: &Path,
    infer_key: bool,
    arpeggiated_bars: bool,
) -> Result<(), String> {
    let report = vertical_report(input, infer_key, arpeggiated_bars)?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("vertical analysis serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn vertical_report(
    input: &Path,
    infer_key: bool,
    arpeggiated_bars: bool,
) -> Result<serde_json::Value, String> {
    let score = parse_score(input)?;
    let inferred_key = if infer_key {
        acorde_analysis::estimate_keys_with_aarden_essen_profile(&score)
            .first()
            .map(|candidate| candidate.key.clone())
    } else {
        None
    };
    let analysis = match (inferred_key.as_ref(), arpeggiated_bars) {
        (Some(key), true) => acorde_analysis::analyze_arpeggiated_bars_in_key_report(&score, key),
        (None, true) => acorde_analysis::analyze_arpeggiated_bars_report(&score),
        (Some(key), false) => {
            acorde_analysis::analyze_vertical_sonorities_in_key_report(&score, key)
        }
        (None, false) => acorde_analysis::analyze_vertical_sonorities_report(&score),
    };
    let report = serde_json::json!({
        "schema_version": 3,
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "key_source": if inferred_key.is_some() { "aarden-essen-first-candidate" } else { "written" },
        "global_key": inferred_key,
        "arpeggiated_bars": arpeggiated_bars,
        "sonorities": analysis.sonorities,
        "timeline_issues": analysis.timeline_issues,
    });
    Ok(report)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(super) enum CadenceMethod {
    Vertical,
    Phrase,
    /// Authentic and half cadences from the learned DCML detector
    Learned,
    /// Candidate features of the learned detector, one JSON line per slice (training).
    #[value(hide = true)]
    Features,
}

pub(super) fn cmd_analyze_phrase_cadences(input: &Path, infer_key: bool) -> Result<(), String> {
    if infer_key {
        return Err("--infer-key applies only to --method vertical; the phrase method always uses local keys".into());
    }
    let score = parse_score(input)?;
    let report = serde_json::json!({
        "schema_version": 1,
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "method": "phrase",
        "key_source": "aarden-essen-local-window-radius-4",
        "phrase_cadences": acorde_analysis::analyze_phrase_cadences(&score),
    });
    let json = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("cadence analysis serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn cmd_analyze_cadences(input: &Path, infer_key: bool) -> Result<(), String> {
    let score = parse_score(input)?;
    let inferred_key = if infer_key {
        acorde_analysis::estimate_keys_with_aarden_essen_profile(&score)
            .first()
            .map(|candidate| candidate.key.clone())
    } else {
        None
    };
    let analysis = match inferred_key.as_ref() {
        Some(key) => acorde_analysis::analyze_vertical_cadences_in_key_report(&score, key),
        None => acorde_analysis::analyze_vertical_cadences_report(&score),
    };
    let report = serde_json::json!({
        "schema_version": 1,
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "key_source": if inferred_key.is_some() { "aarden-essen-first-candidate" } else { "written" },
        "global_key": inferred_key,
        "vertical_chord_mode": "arpeggiated-bars",
        "cadence_candidates": analysis.cadence_candidates,
        "timeline_issues": analysis.timeline_issues,
    });
    let json = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("cadence analysis serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn cmd_analyze_voice_leading(input: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let quartets = acorde_analysis::analyze_voice_leading_quartets(&score);
    // The quartets of a large score are many: write them without a `Value` tree first.
    #[derive(serde::Serialize)]
    struct Output<T> {
        score_fingerprint: String,
        quartets: T,
    }
    let json = acorde_analysis::to_sorted_pretty_json(&Output {
        score_fingerprint: acorde_analysis::score_fingerprint(&score),
        quartets,
    })
    .ok_or("voice-leading serialization failed")?;
    println!("{json}");
    Ok(())
}

pub(super) fn cmd_analyze_features(input: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let output = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "features": acorde_analysis::extract_features(&score),
        "native_features": acorde_analysis::extract_native_features(&score),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("feature serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn cmd_analyze_set_classes(input: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let output = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "set_classes": acorde_analysis::analyze_set_classes(&score),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("set-class serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

/// Which parts, staves, voices and bars to analyze (all when omitted).
#[derive(clap::Args, Debug, Clone, Default)]
pub(super) struct SelectionArgs {
    /// Zero-based part indices, e.g. `0,2`
    #[arg(long, value_delimiter = ',')]
    pub(super) parts: Option<Vec<usize>>,
    /// Zero-based `part:staff` pairs, e.g. `0:1`
    #[arg(long, value_delimiter = ',')]
    pub(super) staves: Option<Vec<String>>,
    /// Voice slots 0-3, e.g. `0`
    #[arg(long, value_delimiter = ',')]
    pub(super) voices: Option<Vec<usize>>,
    /// Physical bars, zero-based and inclusive, e.g. `4-11` or `7`
    #[arg(long)]
    pub(super) measures: Option<String>,
}

impl SelectionArgs {
    pub(super) fn selection(&self) -> Result<acorde_analysis::ScoreSelection, String> {
        let mut selection = acorde_analysis::ScoreSelection::new();
        if let Some(parts) = &self.parts {
            selection = selection.with_parts(parts.iter().copied());
        }
        if let Some(staves) = &self.staves {
            let pairs = staves
                .iter()
                .map(|pair| {
                    let (part, staff) = pair
                        .split_once(':')
                        .ok_or_else(|| format!("--staves expects part:staff, got {pair}"))?;
                    Ok((
                        part.trim()
                            .parse()
                            .map_err(|_| format!("invalid part in {pair}"))?,
                        staff
                            .trim()
                            .parse()
                            .map_err(|_| format!("invalid staff in {pair}"))?,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?;
            selection = selection.with_staves(pairs);
        }
        if let Some(voices) = &self.voices {
            selection = selection.with_voices(voices.iter().copied());
        }
        if let Some(range) = &self.measures {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            let first = first
                .trim()
                .parse()
                .map_err(|_| format!("invalid --measures {range}"))?;
            let last = last
                .trim()
                .parse()
                .map_err(|_| format!("invalid --measures {range}"))?;
            selection = selection.with_measures(first, last);
        }
        Ok(selection)
    }

    pub(super) fn select(&self, score: &Score) -> Result<Score, String> {
        acorde_analysis::select_score(score, &self.selection()?).map_err(|error| error.to_string())
    }
}

#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SelectionAnalysis {
    Summary,
    Slices,
    SetClasses,
    Key,
    LocalKeys,
    Roman,
    Cadences,
    LearnedCadences,
    Melody,
    VoiceLeading,
    Features,
}

pub(super) fn selection_report(
    score: &Score,
    selection: &SelectionArgs,
    chordify: bool,
    analyses: &[SelectionAnalysis],
) -> Result<serde_json::Value, String> {
    use acorde_analysis as a;
    let selected = selection.select(score)?;
    let target = if chordify {
        a::chordify_score(&selected)
    } else {
        selected
    };
    let json = |value: Result<serde_json::Value, serde_json::Error>| {
        value.map_err(|error| format!("analysis serialization failed: {error}"))
    };
    let mut results = serde_json::Map::new();
    for analysis in analyses {
        let (name, value) = match analysis {
            SelectionAnalysis::Summary => (
                "summary",
                json(serde_json::to_value(analyze_summary(&target)))?,
            ),
            SelectionAnalysis::Slices => {
                ("slices", json(serde_json::to_value(a::chordify(&target)))?)
            }
            SelectionAnalysis::SetClasses => (
                "set_classes",
                json(serde_json::to_value(a::analyze_set_classes(&target)))?,
            ),
            SelectionAnalysis::Key => (
                "key",
                json(serde_json::to_value(
                    a::estimate_keys_with_aarden_essen_profile(&target)
                        .into_iter()
                        .take(3)
                        .collect::<Vec<_>>(),
                ))?,
            ),
            SelectionAnalysis::LocalKeys => (
                "local_keys",
                json(serde_json::to_value(a::estimate_local_key_regions(&target)))?,
            ),
            SelectionAnalysis::Roman => (
                "roman_numerals",
                json(serde_json::to_value(a::analyze_roman_numerals(
                    &target,
                    &a::RomanKeySource::Global,
                    false,
                )))?,
            ),
            SelectionAnalysis::Cadences => (
                "phrase_cadences",
                json(serde_json::to_value(a::analyze_phrase_cadences(&target)))?,
            ),
            #[cfg(feature = "learned-models")]
            SelectionAnalysis::LearnedCadences => (
                "learned_cadences",
                json(serde_json::to_value(a::analyze_learned_cadences(&target)))?,
            ),
            #[cfg(not(feature = "learned-models"))]
            SelectionAnalysis::LearnedCadences => return Err(crate::NO_LEARNED_MODELS.into()),
            SelectionAnalysis::Melody => (
                "melody",
                json(serde_json::to_value(a::analyze_melody(&target)))?,
            ),
            SelectionAnalysis::VoiceLeading => (
                "voice_leading",
                json(serde_json::to_value(a::analyze_voice_leading_quartets(
                    &target,
                )))?,
            ),
            SelectionAnalysis::Features => (
                "features",
                json(serde_json::to_value(a::extract_features(&target)))?,
            ),
        };
        results.insert(name.to_string(), value);
    }
    Ok(serde_json::json!({
        "schema_version": 1,
        "score_fingerprint": a::score_fingerprint(score),
        "selection": selection.selection()?,
        "chordified": chordify,
        "results": results,
    }))
}

pub(super) fn cmd_analyze_selection(
    input: &Path,
    selection: &SelectionArgs,
    chordify: bool,
    analyses: &[SelectionAnalysis],
) -> Result<(), String> {
    let score = parse_score(input)?;
    let report = selection_report(&score, selection, chordify, analyses)?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("analysis serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn cmd_analyze_roman(
    input: &Path,
    key: Option<&str>,
    local: Option<usize>,
    secondary: bool,
) -> Result<(), String> {
    use acorde_analysis::{RomanKeySource, SpelledKey};
    let source = match (key, local) {
        (Some(name), _) => RomanKeySource::Fixed(
            SpelledKey::parse(name).ok_or_else(|| format!("unrecognized key name: {name}"))?,
        ),
        (None, Some(radius)) => RomanKeySource::Local(radius),
        (None, None) => RomanKeySource::Global,
    };
    let score = parse_score(input)?;
    let output = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "roman_numerals": acorde_analysis::analyze_roman_numerals(&score, &source, secondary),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("roman numeral serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn romantext_chord_json(chord: &acorde_analysis::RomanTextChord) -> serde_json::Value {
    let mut value = serde_json::json!({
        "figure": chord.figure,
        "key": chord.key_name(),
        "pitches": chord.pitch_names(),
    });
    if let Some(pivot) = &chord.pivot {
        value["pivot"] = serde_json::json!({ "figure": pivot.figure, "key": pivot.key_name() });
    }
    value
}

pub(super) fn cmd_read_romantext(input: &Path, rntxt: bool) -> Result<(), String> {
    let bytes = std::fs::read(input).map_err(|error| format!("{}: {error}", input.display()))?;
    // music21 tries UTF-8 first and falls back to Latin-1.
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => error.into_bytes().iter().map(|&b| char::from(b)).collect(),
    };
    let analysis = acorde_analysis::parse_romantext(&text).map_err(|error| error.to_string())?;
    if rntxt {
        print!("{}", acorde_analysis::write_romantext(&analysis));
        return Ok(());
    }
    let measures: Vec<serde_json::Value> = analysis
        .measures
        .iter()
        .map(|measure| {
            let events: Vec<serde_json::Value> = measure
                .events
                .iter()
                .map(|event| {
                    let mut value = match &event.chord {
                        Some(chord) => romantext_chord_json(chord),
                        None => serde_json::json!({ "rest": true }),
                    };
                    value["offset"] = event.offset.into();
                    value["length"] = event.length.into();
                    value
                })
                .collect();
            serde_json::json!({
                "number": measure.number,
                "suffix": measure.suffix,
                "time_signature": measure.time_signature.as_ref().map(|m| m.ratio()),
                "events": events,
            })
        })
        .collect();
    let output = serde_json::json!({
        "metadata": analysis.metadata,
        "measures": measures,
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("RomanText serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn parse_search_pattern(text: &str) -> Result<Vec<acorde_analysis::SearchItem>, String> {
    text.split_whitespace()
        .map(|token| {
            if token == "*" {
                return Ok(acorde_analysis::SearchItem::new(None, None));
            }
            let (name, length) = token.split_once(':').unwrap_or((token, "*"));
            let length = if length == "*" {
                None
            } else {
                Some(match length.split_once('/') {
                    Some((n, d)) => {
                        let n: f64 = n.parse().map_err(|_| format!("invalid length {length}"))?;
                        let d: f64 = d.parse().map_err(|_| format!("invalid length {length}"))?;
                        n / d
                    }
                    None => length
                        .parse()
                        .map_err(|_| format!("invalid length {length}"))?,
                })
            };
            let name = (name != "*").then_some(name);
            Ok(acorde_analysis::SearchItem::new(name, length))
        })
        .collect()
}

pub(super) fn code_points(text: &str) -> Vec<u32> {
    text.chars().map(|c| c as u32).collect()
}

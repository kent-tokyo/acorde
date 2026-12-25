use super::*;

pub(super) fn cmd_segment_similarity(
    inputs: &[PathBuf],
    diatonic: bool,
    length: usize,
    overlap: usize,
    minimum_length: usize,
    threshold: f64,
) -> Result<(), String> {
    use acorde_analysis as a;
    if overlap >= length {
        return Err("--overlap must be smaller than --length".to_string());
    }
    let algorithm = if diatonic {
        a::SegmentAlgorithm::Diatonic
    } else {
        a::SegmentAlgorithm::NoRhythm
    };
    let mut index = Vec::new();
    for input in inputs {
        let score = parse_score(input)?;
        index.push(a::search_segments(&score, algorithm, length, overlap));
    }
    let mut pairs = a::segment_similarity(&index, minimum_length, false);
    pairs.retain(|pair| pair.ratio >= threshold);
    let files: Vec<_> = inputs.iter().map(|p| p.display().to_string()).collect();
    let json = serde_json::to_string_pretty(&serde_json::json!({ "files": files, "pairs": pairs }))
        .map_err(|e| format!("similarity serialization failed: {e}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn cmd_search_melody(
    input: &Path,
    pattern: &str,
    rhythm: bool,
    names: bool,
    part: usize,
    staff: usize,
    encodings: bool,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let events = acorde_analysis::staff_search_events(&score, part, staff);
    let items = parse_search_pattern(pattern)?;
    let found = if items.is_empty() {
        Vec::new()
    } else if rhythm {
        acorde_analysis::rhythmic_search(&events, &items)
    } else if names {
        acorde_analysis::note_name_search(&events, &items)
    } else {
        acorde_analysis::note_name_rhythmic_search(&events, &items)
    };
    let matches: Vec<serde_json::Value> = found
        .iter()
        .map(|&start| {
            serde_json::json!({
                "start": start,
                "measure": events[start].measure,
                "address": events[start].address,
            })
        })
        .collect();
    let mut output = serde_json::json!({ "events": events.len(), "matches": matches });
    if encodings {
        output["encodings"] = serde_json::json!({
            "notes": code_points(&acorde_analysis::translate_stream_to_string(&events)),
            "no_rhythm": code_points(&acorde_analysis::translate_stream_to_string_no_rhythm(&events)),
            "only_rhythm": code_points(&acorde_analysis::translate_stream_to_string_only_rhythm(&events)),
            "diatonic": acorde_analysis::translate_diatonic_stream_to_string(&events),
            "intervals_and_speed": code_points(&acorde_analysis::translate_intervals_and_speed(&events)),
        });
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}

pub(super) fn cmd_count_pitches(input: &Path, attribute: &str) -> Result<(), String> {
    use acorde_analysis::PitchAttribute;
    let attribute = match attribute {
        "name" => PitchAttribute::Name,
        "name-with-octave" => PitchAttribute::NameWithOctave,
        "step" => PitchAttribute::Step,
        "octave" => PitchAttribute::Octave,
        "pitch-class" => PitchAttribute::PitchClass,
        "midi" => PitchAttribute::Midi,
        other => return Err(format!("unknown pitch attribute {other}")),
    };
    let score = parse_score(input)?;
    let counts = acorde_analysis::pitch_attribute_count(&score, attribute);
    println!(
        "{}",
        serde_json::to_string_pretty(&counts).map_err(|e| e.to_string())?
    );
    Ok(())
}

pub(super) fn cmd_count_lengths(input: &Path, part: usize, staff: usize) -> Result<(), String> {
    let score = parse_score(input)?;
    let counts = acorde_analysis::quarter_length_count(&score, part, staff);
    println!(
        "{}",
        serde_json::to_string_pretty(&counts).map_err(|e| e.to_string())?
    );
    Ok(())
}

pub(super) fn cmd_most_common_rhythms(
    input: &Path,
    part: usize,
    staff: usize,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let rhythms = acorde_analysis::most_common_measure_rhythms(&score, part, staff);
    let rows: Vec<serde_json::Value> = rhythms
        .iter()
        .map(|r| {
            serde_json::json!({
                "count": r.count,
                "rhythm": code_points(&r.rhythm_string),
                "measures": r.measures,
            })
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())?
    );
    Ok(())
}

pub(super) fn cmd_similar_melodies(
    query: &Path,
    candidates: &[PathBuf],
    method: &str,
    part: usize,
    staff: usize,
) -> Result<(), String> {
    let method = match method {
        "notes" => acorde_analysis::ApproximateSearch::Notes,
        "no-rhythm" => acorde_analysis::ApproximateSearch::NoRhythm,
        "only-rhythm" => acorde_analysis::ApproximateSearch::OnlyRhythm,
        "weighted" => acorde_analysis::ApproximateSearch::Weighted,
        other => return Err(format!("unknown method {other}")),
    };
    let events = |path: &Path| -> Result<Vec<acorde_analysis::SearchEvent>, String> {
        Ok(acorde_analysis::staff_search_events(
            &parse_score(path)?,
            part,
            staff,
        ))
    };
    let query_events = events(query)?;
    let candidate_events = candidates
        .iter()
        .map(|path| events(path))
        .collect::<Result<Vec<_>, _>>()?;
    let ranked = acorde_analysis::approximate_note_search(&query_events, &candidate_events, method);
    let rows: Vec<serde_json::Value> = ranked
        .iter()
        .map(|&(index, ratio)| {
            serde_json::json!({ "file": candidates[index].display().to_string(), "match_probability": ratio })
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())?
    );
    Ok(())
}

pub(super) fn cmd_read_dcml_harmonies(input: &Path) -> Result<(), String> {
    let text =
        std::fs::read_to_string(input).map_err(|error| format!("{}: {error}", input.display()))?;
    let rows = acorde_analysis::read_dcml_harmonies(&text).map_err(|error| error.to_string())?;
    let rows: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let mut value = serde_json::json!({
                "mn": row.measure_number,
                "volta": row.volta,
                "beat": row.beat,
                "label": row.label,
            });
            match (&row.reading, row.music21_names()) {
                (_, Some((figure, key, pitches))) => {
                    value["figure"] = figure.into();
                    value["key"] = key.into();
                    value["pitches"] = pitches.into();
                }
                (acorde_analysis::DcmlReading::NoChord, None) => {
                    value["no_chord"] = true.into();
                }
                (acorde_analysis::DcmlReading::Unreadable { reason }, None) => {
                    value["error"] = reason.clone().into();
                }
                _ => {}
            }
            value
        })
        .collect();
    let json = serde_json::to_string_pretty(&rows)
        .map_err(|error| format!("DCML serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn cmd_realize_chord_symbol(figure: &str) -> Result<(), String> {
    let chord = acorde_analysis::realize_chord_symbol(figure).map_err(|error| error.to_string())?;
    let name = |p: &acorde_core::Pitch| format!("{}{}", acorde_analysis::pitch_name(p), p.octave);
    let output = serde_json::json!({
        "figure": figure,
        "kind": chord.kind,
        "root": name(&chord.root),
        "bass": name(&chord.bass),
        "pitches": chord.pitch_names(),
        "modifications": chord.modifications,
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("chord symbol serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn figured_bass_rules(
    settings: &[String],
) -> Result<acorde_analysis::FiguredBassRules, String> {
    let mut rules = acorde_analysis::FiguredBassRules::default();
    for setting in settings {
        let (name, value) = setting
            .split_once('=')
            .ok_or_else(|| format!("rule must be name=value: {setting}"))?;
        let flag = || match value {
            "true" | "1" => Ok(true),
            "false" | "0" => Ok(false),
            _ => Err(format!("rule {name} needs true or false, not {value}")),
        };
        match name {
            "forbidIncompletePossibilities" => rules.forbid_incomplete_possibilities = flag()?,
            "forbidVoiceCrossing" => rules.forbid_voice_crossing = flag()?,
            "forbidParallelFifths" => rules.forbid_parallel_fifths = flag()?,
            "forbidParallelOctaves" => rules.forbid_parallel_octaves = flag()?,
            "forbidHiddenFifths" => rules.forbid_hidden_fifths = flag()?,
            "forbidHiddenOctaves" => rules.forbid_hidden_octaves = flag()?,
            "forbidVoiceOverlap" => rules.forbid_voice_overlap = flag()?,
            "upperPartsRemainSame" => rules.upper_parts_remain_same = flag()?,
            "resolveDominantSeventhProperly" => rules.resolve_dominant_seventh_properly = flag()?,
            "resolveDiminishedSeventhProperly" => {
                rules.resolve_diminished_seventh_properly = flag()?
            }
            "resolveAugmentedSixthProperly" => rules.resolve_augmented_sixth_properly = flag()?,
            "doubledRootInDim7" => rules.doubled_root_in_dim7 = flag()?,
            "applySinglePossibRulesToResolution" => {
                rules.apply_single_possib_rules_to_resolution = flag()?
            }
            "restrictDoublingsInItalianA6Resolution" => {
                rules.restrict_doublings_in_italian_a6_resolution = flag()?
            }
            "upperPartsMaxSemitoneSeparation" => {
                rules.upper_parts_max_semitone_separation = match value {
                    "none" => None,
                    number => Some(
                        number
                            .parse()
                            .map_err(|_| format!("{name} needs a number or none"))?,
                    ),
                }
            }
            "partMovementLimits" => {
                rules.part_movement_limits = value
                    .split(',')
                    .map(|pair| {
                        let (part, limit) = pair.split_once(':')?;
                        Some((part.trim().parse().ok()?, limit.trim().parse().ok()?))
                    })
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| format!("{name} needs part:semitones pairs, not {value}"))?
            }
            other => return Err(format!("unknown figured-bass rule: {other}")),
        }
    }
    Ok(rules)
}

pub(super) fn cmd_realize_figured_bass(
    line: &str,
    key: &str,
    mode: &str,
    parts: usize,
    max_pitch: &str,
    limit: usize,
    rules: &[String],
) -> Result<(), String> {
    let tonic = scale_pitch(key)?;
    let mode = scale_kind(mode)?;
    let max = scale_pitch(max_pitch)?;
    let notes = line
        .split_whitespace()
        .map(|item| {
            let (bass, figures) = item.split_once(':').unwrap_or((item, ""));
            Ok(acorde_analysis::FiguredBassNote::new(
                scale_pitch(bass)?,
                figures,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let rules = figured_bass_rules(rules)?;
    let realization =
        acorde_analysis::realize_figured_bass(&tonic, mode, &notes, &rules, parts, &max)
            .map_err(|error| format!("cannot realize the figured bass: {error}"))?;
    let count = realization.solution_count();
    let progressions = realization.progressions((limit > 0).then_some(limit));
    let output = serde_json::json!({
        "key": acorde_analysis::pitch_name(&tonic),
        "mode": mode.name(),
        "pitch_names": realization.pitch_names(),
        "solutions": u64::try_from(count)
            .map(serde_json::Value::from)
            .unwrap_or_else(|_| serde_json::Value::from(count.to_string())),
        "realizations": progressions
            .iter()
            .map(|progression| {
                progression
                    .iter()
                    .map(|possib| possib.iter().map(spelled).collect::<Vec<_>>())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>(),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("figured bass serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn cmd_realize_roman(figure: &str, key: &str) -> Result<(), String> {
    let key = acorde_analysis::SpelledKey::parse(key)
        .ok_or_else(|| format!("unrecognized key name: {key}"))?;
    let chord = acorde_analysis::roman_numeral_chord(figure, &key)
        .map_err(|error| format!("cannot read {figure}: {error}"))?;
    let name = |p: &acorde_core::Pitch| format!("{}{}", acorde_analysis::pitch_name(p), p.octave);
    let output = serde_json::json!({
        "figure": chord.figure,
        "key": chord.key.name(),
        "pitches": chord.pitches.iter().map(name).collect::<Vec<_>>(),
        "root": name(&chord.root),
        "scale_degree": chord.scale_degree,
        "roman_numeral": chord.roman_numeral,
        "secondary_key": chord.secondary_key.as_ref().map(acorde_analysis::SpelledKey::name),
        "common_name": chord.chord().common_name(),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("roman numeral serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn scale_pitch(text: &str) -> Result<acorde_core::Pitch, String> {
    acorde_analysis::parse_pitch_name(text)
        .ok_or_else(|| format!("unrecognized pitch name: {text}"))
}

pub(super) fn scale_kind(text: &str) -> Result<acorde_analysis::ScaleKind, String> {
    acorde_analysis::ScaleKind::parse(text).ok_or_else(|| format!("unknown scale kind: {text}"))
}

pub(super) fn spelled(p: &acorde_core::Pitch) -> String {
    format!("{}{}", acorde_analysis::pitch_name(p), p.octave)
}

pub(super) fn cmd_scale(
    kind: &str,
    tonic: &str,
    min: Option<&str>,
    max: Option<&str>,
    direction: Option<&str>,
) -> Result<(), String> {
    use acorde_analysis::ScaleDirection;
    let scale = acorde_analysis::ConcreteScale::new(scale_kind(kind)?, scale_pitch(tonic)?);
    let min = min.map(scale_pitch).transpose()?;
    let max = max.map(scale_pitch).transpose()?;
    let direction = match direction {
        None => None,
        Some("asc") => Some(ScaleDirection::Ascending),
        Some("desc") => Some(ScaleDirection::Descending),
        Some("bi") => Some(ScaleDirection::Bidirectional),
        Some(other) => return Err(format!("direction must be asc, desc or bi, not {other}")),
    };
    let pitches = scale
        .pitches(min.as_ref(), max.as_ref(), direction)
        .map_err(|error| format!("cannot realize the scale: {error}"))?;
    let output = serde_json::json!({
        "kind": scale.kind().name(),
        "tonic": spelled(scale.tonic()),
        "pitches": pitches.iter().map(spelled).collect::<Vec<_>>(),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("scale serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn cmd_derive_scale(kind: &str, pitches: &[String]) -> Result<(), String> {
    let kind = scale_kind(kind)?;
    let pitches = pitches
        .iter()
        .map(|p| scale_pitch(p))
        .collect::<Result<Vec<_>, _>>()?;
    let scale = acorde_analysis::ConcreteScale::new(kind, scale_pitch("C4")?);
    let failed = |error: acorde_analysis::ScaleError| format!("cannot derive scales: {error}");
    let matches = scale.derive_all(&pitches).map_err(failed)?;
    let ranked = scale.derive_ranked(&pitches, 4).map_err(failed)?;
    let output = serde_json::json!({
        "kind": kind.name(),
        "tonics_holding_all": matches.iter().map(acorde_analysis::pitch_name).collect::<Vec<_>>(),
        "ranked": ranked.iter().map(|(count, tonic)| serde_json::json!({
            "tonic": acorde_analysis::pitch_name(tonic),
            "matched": count,
        })).collect::<Vec<_>>(),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("scale serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn cmd_analyze_melody(input: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let output = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "melodies": acorde_analysis::analyze_melody(&score),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("melodic profile serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(super) enum KeyProfileArg {
    KrumhanslKessler,
    AardenEssen,
    SimpleWeights,
    BellmanBudge,
    TemperleyKostkaPayne,
}

impl From<KeyProfileArg> for acorde_analysis::KeyProfile {
    fn from(arg: KeyProfileArg) -> Self {
        use acorde_analysis::KeyProfile;
        match arg {
            KeyProfileArg::KrumhanslKessler => KeyProfile::KrumhanslKessler,
            KeyProfileArg::AardenEssen => KeyProfile::AardenEssen,
            KeyProfileArg::SimpleWeights => KeyProfile::SimpleWeights,
            KeyProfileArg::BellmanBudge => KeyProfile::BellmanBudge,
            KeyProfileArg::TemperleyKostkaPayne => KeyProfile::TemperleyKostkaPayne,
        }
    }
}

pub(super) fn cmd_analyze_key_profile(
    input: &Path,
    profile: KeyProfileArg,
    window: Option<usize>,
    no_overlap: bool,
    floating_radius: Option<usize>,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let profile = acorde_analysis::KeyProfile::from(profile);
    let distribution = acorde_analysis::pitch_class_durations(&score);
    let mut output = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "profile": profile,
        "pitch_class_durations": distribution,
        "keys": acorde_analysis::correlate_key_profile(&distribution, profile),
    });
    if let Some(size) = window {
        let window_type = if no_overlap {
            acorde_analysis::WindowType::NoOverlap
        } else {
            acorde_analysis::WindowType::Overlap
        };
        output["windows"] = serde_json::json!(acorde_analysis::windowed_key_analysis(
            &score,
            profile,
            size,
            window_type
        ));
    }
    if let Some(radius) = floating_radius {
        output["floating_keys"] =
            serde_json::json!(acorde_analysis::floating_keys(&score, profile, radius));
    }
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("key-profile serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(super) enum LocalKeyMethod {
    Window,
    Path,
    Regions,
}

pub(super) fn cmd_analyze_local_keys(
    input: &Path,
    radius: Option<usize>,
    method: Option<LocalKeyMethod>,
) -> Result<(), String> {
    // An explicit radius only means something to the window method.
    let method = method.unwrap_or(match radius {
        Some(_) => LocalKeyMethod::Window,
        None => LocalKeyMethod::Regions,
    });
    let report = local_keys_report(input, radius.unwrap_or(4), method)?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("local key analysis serialization failed: {e}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn local_keys_report(
    input: &Path,
    radius: usize,
    method: LocalKeyMethod,
) -> Result<serde_json::Value, String> {
    let score = parse_score(input)?;
    let (local_keys, radius, method_name) = match method {
        LocalKeyMethod::Window => (
            acorde_analysis::estimate_local_keys_with_aarden_essen_profile(&score, radius),
            radius,
            "window",
        ),
        LocalKeyMethod::Path => (
            acorde_analysis::estimate_local_key_path_with_aarden_essen_profile(&score),
            acorde_analysis::LOCAL_KEY_PATH_RADIUS_MEASURES,
            "path",
        ),
        LocalKeyMethod::Regions => (
            acorde_analysis::estimate_local_key_regions(&score),
            acorde_analysis::LOCAL_KEY_REGIONS_RADIUS_MEASURES,
            "regions",
        ),
    };
    let report = serde_json::json!({
        "schema_version": 1,
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "method": method_name,
        "radius_measures": radius,
        "unit": "physical-measure",
        "local_keys": local_keys,
    });
    Ok(report)
}

#[cfg(feature = "learned-models")]
pub(super) fn cmd_analyze_harmony(input: &Path, features_out: Option<&Path>) -> Result<(), String> {
    let score = parse_score(input)?;
    let Some(out) = features_out else {
        let json = serde_json::to_string_pretty(&harmony_report(&score))
            .map_err(|e| format!("harmony analysis serialization failed: {e}"))?;
        println!("{json}");
        return Ok(());
    };
    let (slices, width, inputs) = acorde_analysis::harmony_training_inputs(&score);
    let mut data = (width as u32).to_le_bytes().to_vec();
    for (slice, features) in slices.iter().zip(inputs.chunks_exact(width.max(1))) {
        data.extend((slice.measure as u32).to_le_bytes());
        for value in [slice.beat, slice.offset, slice.duration] {
            data.extend(value.to_le_bytes());
        }
        for value in features {
            data.extend(value.to_le_bytes());
        }
    }
    std::fs::write(out, data).map_err(|e| format!("cannot write '{}': {e}", out.display()))
}

#[cfg(not(feature = "learned-models"))]
pub(super) fn cmd_analyze_harmony(_: &Path, _: Option<&Path>) -> Result<(), String> {
    Err(NO_LEARNED_MODELS.into())
}

#[cfg(not(feature = "learned-models"))]
pub(super) const NO_LEARNED_MODELS: &str =
    "this build has no learned models; rebuild with --features learned-models";

#[cfg(feature = "learned-models")]
pub(super) fn harmony_report(score: &Score) -> serde_json::Value {
    let analysis = acorde_analysis::analyze_harmony(score);
    serde_json::json!({
        "schema_version": 1,
        "score_fingerprint": acorde_analysis::score_fingerprint(score),
        "model_id": analysis.model_id,
        "segments": analysis.segments,
    })
}

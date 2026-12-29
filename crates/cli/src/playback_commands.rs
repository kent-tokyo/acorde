use super::*;

pub(super) struct AudioRenderOptions {
    pub(super) sample_rate: u32,
    pub(super) channels: u8,
    pub(super) release_tail_ms: u32,
    pub(super) full_sf2: bool,
    pub(super) basic: bool,
    pub(super) reverb: Option<f32>,
    pub(super) realize_ornaments: bool,
    pub(super) normalize_peak_dbfs: Option<f32>,
}

pub(super) fn cmd_audio_render(
    input: &Path,
    soundfont: &Path,
    output: &Path,
    options: AudioRenderOptions,
) -> Result<(), String> {
    if !output
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"))
    {
        return Err("audio output must use the .wav extension".to_string());
    }
    let target_peak = options
        .normalize_peak_dbfs
        .map(|dbfs| {
            if !dbfs.is_finite() || !(-48.0..=-0.1).contains(&dbfs) {
                return Err("normalize peak must be between -48 and -0.1 dBFS".to_string());
            }
            Ok(10_f32.powf(dbfs / 20.0))
        })
        .transpose()?;
    if options
        .reverb
        .is_some_and(|level| !(0.0..=1.0).contains(&level))
    {
        return Err("reverb level must be between 0 and 1".to_string());
    }
    let score = parse_score(input)?;
    // The synthesizer needs at least 16 kHz; below that only the basic sampler can render.
    let basic = options.basic || (!options.full_sf2 && options.sample_rate < 16_000);
    let request = {
        let mut value = acorde_core::OfflineRenderRequest::default();
        value.sample_rate_hz = options.sample_rate;
        value.channels = options.channels;
        value.release_tail_millis = options.release_tail_ms;
        value.provider_identity = Some(if basic {
            "acorde-native-sf2-v1".to_string()
        } else {
            "acorde-rustysynth-sf2-v1".to_string()
        });
        value
    };
    let playback_options = {
        let mut value = PlaybackOptions::default();
        value.realization_profile = if options.realize_ornaments {
            acorde_core::PlaybackRealizationProfile::OrnamentArpeggioV2
        } else {
            acorde_core::PlaybackRealizationProfile::Authored
        };
        value
    };
    let manifest = acorde_core::build_offline_render_manifest(&score, &playback_options, &request)
        .map_err(|error| format!("cannot schedule audio: {error}"))?;
    let size = std::fs::metadata(soundfont)
        .map_err(|error| format!("cannot inspect '{}': {error}", soundfont.display()))?
        .len();
    if size > acorde_soundfont::MAX_ASSET_BYTES as u64 {
        return Err(format!(
            "SoundFont exceeds {} bytes",
            acorde_soundfont::MAX_ASSET_BYTES
        ));
    }
    let asset = std::fs::read(soundfont)
        .map_err(|error| format!("cannot read '{}': {error}", soundfont.display()))?;
    let mut wav = if basic {
        acorde_soundfont::render_offline_wav(&manifest, &asset)
    } else {
        let mut sound = if options.full_sf2 {
            acorde_soundfont::SynthOptions::dry()
        } else {
            let mut sound = acorde_soundfont::SynthOptions::default();
            sound.swells = acorde_core::note_swells(&score, &manifest.events);
            sound.free_reeds = acorde_core::free_reed_voices(&score, &manifest.events);
            sound
        };
        if let Some(level) = options.reverb {
            sound.reverb_level = level;
        }
        acorde_soundfont::render_offline_wav_with_options(&manifest, &asset, &sound).map(
            |(wav, substitutions)| {
                for substitution in substitutions {
                    eprintln!(
                        "warning: the SoundFont lacks bank {} program {}; played with bank {} program {}",
                        substitution.requested.0,
                        substitution.requested.1,
                        substitution.used.0,
                        substitution.used.1,
                    );
                }
                wav
            },
        )
    }
    .map_err(|error| format!("cannot render WAV: {error}"))?;
    if let Some(target_peak) = target_peak {
        let report = acorde_soundfont::normalize_pcm16_wav_peak(&mut wav, target_peak)
            .map_err(|error| format!("cannot normalize WAV peak: {error}"))?;
        eprintln!(
            "peak leveling: {:.6} -> {:.6}, gain {:+.2} dB, input rail samples {}",
            report.input_peak,
            report.output_peak,
            20.0 * report.gain.log10(),
            report.input_rail_samples,
        );
    }
    std::fs::write(output, wav)
        .map_err(|error| format!("cannot write '{}': {error}", output.display()))?;
    eprintln!(
        "rendered {} events / {} frames at {} Hz to '{}'",
        manifest.events.len(),
        manifest.duration_frames,
        manifest.sample_rate_hz,
        output.display()
    );
    Ok(())
}

pub(super) fn cmd_playback_report(
    input: &Path,
    bpm: Option<u16>,
    fermata_multiplier: Option<f64>,
    loop_start: Option<usize>,
    loop_end: Option<usize>,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let events = playback_report_events(&score, bpm, fermata_multiplier, loop_start, loop_end)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&events)
            .map_err(|e| format!("playback report serialization failed: {e}"))?
    );
    Ok(())
}

pub(super) fn playback_report_events(
    score: &Score,
    bpm: Option<u16>,
    fermata_multiplier: Option<f64>,
    loop_start: Option<usize>,
    loop_end: Option<usize>,
) -> Result<Vec<acorde_core::PlaybackEvent>, String> {
    if let (Some(start), Some(end)) = (loop_start, loop_end)
        && start > end
    {
        return Err("--loop-start must not exceed --loop-end".to_string());
    }
    let mut options = {
        let mut value = PlaybackOptions::default();
        value.bpm_override = bpm;
        value.loop_region = loop_start.zip(loop_end);
        value
    };
    if let Some(multiplier) = fermata_multiplier {
        if !multiplier.is_finite() || !(0.0..=16.0).contains(&multiplier) {
            return Err("--fermata-multiplier must be finite and within 0..=16".to_string());
        }
        options.fermata_multiplier = multiplier;
    }
    acorde_core::to_playback_events_bounded(score, &options)
        .map_err(|e| format!("playback report generation failed: {e}"))
}

pub(super) fn read_playback_events(path: &Path) -> Result<Vec<acorde_core::PlaybackEvent>, String> {
    let metadata =
        std::fs::metadata(path).map_err(|e| format!("cannot inspect '{}': {e}", path.display()))?;
    if metadata.len() > MAX_PLAYBACK_JSON_BYTES as u64 {
        return Err(format!(
            "playback event JSON '{}' exceeds {} bytes",
            path.display(),
            MAX_PLAYBACK_JSON_BYTES
        ));
    }
    let data = std::fs::read(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    if data.len() > MAX_PLAYBACK_JSON_BYTES {
        return Err(format!(
            "playback event JSON '{}' exceeds {} bytes",
            path.display(),
            MAX_PLAYBACK_JSON_BYTES
        ));
    }
    let text = String::from_utf8(data).map_err(|e| {
        format!(
            "invalid UTF-8 in playback event JSON '{}': {e}",
            path.display()
        )
    })?;
    serde_json::from_str(&text)
        .map_err(|e| format!("invalid playback event JSON '{}': {e}", path.display()))
}

pub(super) fn cmd_playback_compare(
    expected_path: &Path,
    actual_path: &Path,
    start_tolerance: f64,
    duration_tolerance: f64,
    fail_on_mismatch: bool,
) -> Result<(), String> {
    let expected = read_playback_events(expected_path)?;
    let actual = read_playback_events(actual_path)?;
    let report =
        playback_comparison_report(&expected, &actual, start_tolerance, duration_tolerance)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report)
            .map_err(|e| format!("playback comparison serialization failed: {e}"))?
    );
    if fail_on_mismatch && !report.within_tolerance {
        return Err(format!(
            "playback comparison found {} mismatch(es)",
            report.mismatches.len()
        ));
    }
    Ok(())
}

pub(super) fn playback_comparison_report(
    expected: &[acorde_core::PlaybackEvent],
    actual: &[acorde_core::PlaybackEvent],
    start_tolerance: f64,
    duration_tolerance: f64,
) -> Result<acorde_core::PlaybackTimingReport, String> {
    let tolerance = acorde_core::PlaybackTimingTolerance {
        start_secs: start_tolerance,
        duration_secs: duration_tolerance,
    };
    acorde_core::compare_playback_timing(expected, actual, &tolerance)
        .map_err(|e| format!("playback comparison failed: {e}"))
}

#[derive(Debug, Serialize)]
pub(super) struct FingeringReportEntry {
    pub(super) part: usize,
    pub(super) staff: usize,
    pub(super) measure: usize,
    pub(super) voice: usize,
    pub(super) note: usize,
    pub(super) candidates: Vec<u8>,
    pub(super) selected: Option<u8>,
}

pub(super) fn parse_fingering_policy(value: &str) -> Result<FingeringSelectionPolicy, String> {
    match value {
        "source-order" | "source" => Ok(FingeringSelectionPolicy::SourceOrder),
        "lowest" | "lowest-number" => Ok(FingeringSelectionPolicy::LowestNumber),
        "highest" | "highest-number" => Ok(FingeringSelectionPolicy::HighestNumber),
        _ => Err(format!(
            "unknown fingering policy '{value}'; expected source-order, lowest, or highest"
        )),
    }
}

pub(super) fn cmd_fingering_report(input: &Path, policy: &str) -> Result<(), String> {
    let score = parse_score(input)?;
    let policy = parse_fingering_policy(policy)?;
    let entries = fingering_report_entries(&score, policy);
    println!(
        "{}",
        serde_json::to_string_pretty(&entries)
            .map_err(|e| format!("fingering report serialization failed: {e}"))?
    );
    Ok(())
}

pub(super) fn fingering_report_entries(
    score: &acorde_core::Score,
    policy: FingeringSelectionPolicy,
) -> Vec<FingeringReportEntry> {
    let mut entries = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        let candidates = if note.fingerings.is_empty() {
                            note.fingering.into_iter().collect()
                        } else {
                            note.fingerings.clone()
                        };
                        if candidates.is_empty() {
                            continue;
                        }
                        entries.push(FingeringReportEntry {
                            part: part_index,
                            staff: staff_index,
                            measure: measure_index,
                            voice: voice_index,
                            note: note_index,
                            candidates,
                            selected: note.select_fingering(policy),
                        });
                    }
                }
            }
        }
    }
    entries
}

pub(super) fn cmd_performer_edition(
    input: &Path,
    request: &Path,
    output: &Path,
) -> Result<(), String> {
    use acorde_core::model::performer_edition::arrange_performer_edition;
    let score = parse_score(input)?;
    let config =
        std::fs::read(request).map_err(|e| format!("cannot read {}: {e}", request.display()))?;
    let options = serde_json::from_slice(&config)
        .map_err(|e| format!("invalid performer edition request: {e}"))?;
    let edition = arrange_performer_edition(&score, &options).map_err(|e| {
        let location = e
            .measure_index
            .map(|m| format!(" at measure {}", m.saturating_add(1)))
            .unwrap_or_default();
        format!("{}{location}: {}", e.code, e.message)
    })?;
    write_score(&edition.score, output)
}

pub(super) fn cmd_accordion_edition(
    input: &Path,
    request: &Path,
    output: &Path,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let config =
        std::fs::read(request).map_err(|e| format!("cannot read {}: {e}", request.display()))?;
    let options = serde_json::from_slice(&config)
        .map_err(|e| format!("invalid accordion edition request: {e}"))?;
    let result = acorde_core::arrange_accordion_edition(&score, &options);
    let Some(edition) = result.score else {
        return Err(result
            .diagnostics
            .iter()
            .map(|d| {
                let location = d
                    .measure_index
                    .map(|m| format!(" at measure {}", m.saturating_add(1)))
                    .unwrap_or_default();
                format!("{}{location}: {}", d.code, d.message)
            })
            .collect::<Vec<_>>()
            .join("; "));
    };
    if !result.octave_moves.is_empty() {
        eprintln!(
            "warning: the melody was moved by octaves in {} bars to fit the keyboard",
            result.octave_moves.len()
        );
    }
    if let Some(bellows) = result.bellows {
        for measure in bellows.overlong_measures {
            eprintln!(
                "warning: no bellows reversal fits at measure {}",
                measure.saturating_add(1)
            );
        }
    }
    write_score(&edition, output)
}

pub(super) fn cmd_accordion_solo(
    input: &Path,
    output: &Path,
    level: &str,
    bass: u16,
    fingering: bool,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let level = serde_json::from_value(level.into())
        .map_err(|_| format!("unknown level '{level}': use easy, standard or full"))?;
    let options = acorde_core::AccordionSoloOptions {
        level,
        bass_buttons: bass,
        fingering,
        ..Default::default()
    };
    let result = acorde_core::arrange_accordion_solo(&score, &options);
    let Some(edition) = result.edition.score else {
        return Err(result
            .edition
            .diagnostics
            .iter()
            .map(|d| format!("{}: {}", d.code, d.message))
            .collect::<Vec<_>>()
            .join("; "));
    };
    write_score(&edition, output)?;
    eprintln!(
        "melody: part {}, staff {}; pattern: {}",
        result.melody.part + 1,
        result.melody.staff + 1,
        result.pattern
    );
    if result.transposed_semitones != 0 {
        eprintln!(
            "warning: transposed by {} semitones to fit the {bass}-bass instrument",
            result.transposed_semitones
        );
    }
    if result.inversions_dropped {
        eprintln!("warning: inversions are played over their roots");
    }
    if !result.edition.substitutions.is_empty() {
        eprintln!(
            "warning: {} chords the instrument lacks are played as near chords",
            result.edition.substitutions.len()
        );
    }
    Ok(())
}

pub(super) fn cmd_extract(input: &Path, output: &Path, part_index: usize) -> Result<(), String> {
    let score = parse_score(input)?;
    let extracted = score.extract_part(part_index).ok_or_else(|| {
        format!(
            "part index {} out of range (score has {} part(s))",
            part_index,
            score.parts.len()
        )
    })?;
    write_score(&extracted, output)?;
    println!("extracted part {} to '{}'", part_index, output.display());
    Ok(())
}

pub(super) fn cmd_transpose(input: &Path, output: &Path, semitones: i8) -> Result<(), String> {
    let score = parse_score(input)?;
    let transposed = acorde_core::transpose(&score, semitones);
    write_score(&transposed, output)?;
    println!(
        "transposed {} semitone(s) to '{}'",
        semitones,
        output.display()
    );
    Ok(())
}

pub(super) fn cmd_normalize(input: &Path, output: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let validation = acorde_core::validate(&score);
    if !validation.errors.is_empty() {
        return Err(format!(
            "cannot normalize structurally invalid score: {} error(s)",
            validation.errors.len()
        ));
    }
    write_score(&score, output)?;
    println!("normalized '{}' to '{}'", input.display(), output.display());
    Ok(())
}

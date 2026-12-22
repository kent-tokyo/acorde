use super::*;

// ── info ──────────────────────────────────────────────────────────────────────

pub(super) fn cmd_info(input: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let stats = score.statistics();
    let ts = &score.settings.time_signature;

    println!("title:    {}", score.metadata.title);
    println!("parts:    {}", stats.part_count);
    println!("measures: {}", stats.measure_count);
    println!(
        "notes:    {} (rests: {})",
        stats.note_count, stats.rest_count
    );
    println!("tempo:    {} BPM", score.settings.tempo_bpm);
    println!("time:     {}/{}", ts.numerator, ts.denominator);
    println!("duration: {:.1}s (estimate)", stats.estimated_duration_secs);
    if !score.metadata.composer.is_empty() {
        println!("composer: {}", score.metadata.composer);
    }
    Ok(())
}

// ── validate ──────────────────────────────────────────────────────────────────

pub(super) fn cmd_validate(input: &Path, strict: bool) -> Result<(), String> {
    let score = if strict {
        parse_score_strict(input)?
    } else {
        parse_score(input)?
    };
    let report = acorde_core::validate(&score);
    for w in &report.warnings {
        eprintln!("warning: {w}");
    }
    if report.errors.is_empty() {
        println!("OK: '{}'", input.display());
        Ok(())
    } else {
        for e in &report.errors {
            eprintln!("{e}");
        }
        std::process::exit(1);
    }
}

/// Parse a MusicXML or MXL file with strict import, printing every rejected construct as
/// `file:line:column: code: reason [path]` and exiting 1 when there are any.
pub(super) fn parse_score_strict(path: &Path) -> Result<Score, String> {
    use acorde_io::musicxml::{MusicXmlParseOptions, parse_musicxml_with_options};
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let data = std::fs::read(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    let options = MusicXmlParseOptions::new().with_strict(true);
    let result = match ext.as_str() {
        "xml" | "musicxml" => {
            let xml = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            parse_musicxml_with_options(&xml, &options)
        }
        "mxl" => acorde_io::musicxml::parse_mxl_with_options(&data, &options),
        _ => return Err("--strict supports MusicXML (.musicxml, .xml, .mxl) input only".into()),
    };
    match result {
        Ok(score) => Ok(score),
        Err(acorde_io::Error::Strict(problems)) => {
            for problem in &problems {
                let position = match (problem.line, problem.column) {
                    (Some(line), Some(column)) => format!(":{line}:{column}"),
                    _ => String::new(),
                };
                eprintln!(
                    "{}{position}: {}: {} [{}]",
                    path.display(),
                    problem.code,
                    problem.loss_reason.as_deref().unwrap_or(""),
                    problem.source_location.as_deref().unwrap_or("")
                );
            }
            std::process::exit(1);
        }
        Err(error) => Err(error.to_string()),
    }
}

// ── extract ───────────────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
pub(super) fn cmd_tab_position(
    input: &Path,
    output: &Path,
    part: usize,
    staff: usize,
    measure: usize,
    voice: usize,
    note: usize,
    string: Option<u8>,
    fret: Option<u8>,
    clear: bool,
) -> Result<(), String> {
    let mut score = parse_score(input)?;
    let position = if clear {
        None
    } else {
        let string = string.ok_or("--string is required unless --clear is used")?;
        let fret = fret.ok_or("--fret is required unless --clear is used")?;
        if string == 0 {
            return Err("--string is one-based and must be at least 1".to_string());
        }
        Some(TabPosition { string, fret })
    };
    let command = Command::SetTabPosition({
        let mut value = SetTabPositionCmd::default();
        value.part_index = part;
        value.staff_index = staff;
        value.measure_index = measure;
        value.voice = voice;
        value.note_index = note;
        value.position = position;
        value
    });
    let mut engine = ScoreEngine::new();
    engine
        .try_replace_score(score)
        .map_err(|e| format!("cannot load score: {e}"))?;
    engine
        .apply(command)
        .map_err(|e| format!("cannot edit score: {e}"))?;
    score = engine.score;
    write_score(&score, output)?;
    println!("updated tablature position in '{}'", output.display());
    Ok(())
}

pub(super) fn cmd_auto_tab(input: &Path, output: &Path) -> Result<(), String> {
    let mut score = parse_score(input)?;
    let assigned = acorde_core::optimize_tablature_positions(&mut score);
    write_score(&score, output)?;
    println!(
        "assigned optimized tablature positions for {} note(s) to '{}'",
        assigned,
        output.display()
    );
    Ok(())
}

#[derive(Debug, Serialize)]
pub(super) struct AutoTabReport {
    pub(super) assigned_notes: usize,
    pub(super) chord_count: usize,
    pub(super) positioned_notes: usize,
    pub(super) unpositioned_notes: usize,
    pub(super) total_fret: u32,
    pub(super) maximum_fret: u8,
    pub(super) output: String,
}

pub(super) fn cmd_auto_tab_report(input: &Path, output: &Path) -> Result<(), String> {
    let mut score = parse_score(input)?;
    let assigned_notes = acorde_core::optimize_tablature_positions(&mut score);
    let mut report = AutoTabReport {
        assigned_notes,
        chord_count: 0,
        positioned_notes: 0,
        unpositioned_notes: 0,
        total_fret: 0,
        maximum_fret: 0,
        output: output.display().to_string(),
    };
    for part in &score.parts {
        for staff in &part.staves {
            if staff.tablature.is_none() {
                continue;
            }
            for measure in &staff.measures {
                for voice in &measure.voices {
                    for note in voice {
                        if note.is_rest || note.pitches.is_empty() {
                            continue;
                        }
                        report.chord_count += if note.pitches.len() > 1 { 1 } else { 0 };
                        let positions = if !note.tab_positions.is_empty() {
                            note.tab_positions.as_slice()
                        } else {
                            note.tab_position.as_slice()
                        };
                        if positions.is_empty() {
                            report.unpositioned_notes += 1;
                        } else {
                            report.positioned_notes += 1;
                            for position in positions {
                                report.total_fret += u32::from(position.fret);
                                report.maximum_fret = report.maximum_fret.max(position.fret);
                            }
                        }
                    }
                }
            }
        }
    }
    write_score(&score, output)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report)
            .map_err(|e| format!("tablature report serialization failed: {e}"))?
    );
    Ok(())
}

pub(super) fn cmd_tab_performance_report(
    input: &Path,
    bpm: Option<u16>,
    fail_on_diagnostics: bool,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let options = {
        let mut value = PlaybackOptions::default();
        value.bpm_override = bpm;
        value
    };
    let report = acorde_core::project_tablature_performance(&score, &options)
        .map_err(|e| format!("tablature performance projection failed: {e}"))?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report)
            .map_err(|e| format!("tablature performance report serialization failed: {e}"))?
    );
    if fail_on_diagnostics && !report.diagnostics.is_empty() {
        return Err(format!(
            "tablature performance report found {} diagnostic(s)",
            report.diagnostics.len()
        ));
    }
    Ok(())
}

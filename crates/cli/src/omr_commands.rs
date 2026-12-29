use super::*;

#[derive(Debug, Serialize)]
pub(super) struct OmrCliReport {
    pub(super) contract_version: u32,
    pub(super) source_path: String,
    pub(super) output_path: String,
    pub(super) recognized_systems: Vec<acorde_omr::DetectedStaffSystem>,
    pub(super) recognition_diagnostics: Vec<acorde_omr::RecognitionDiagnostic>,
    pub(super) proposal_diagnostics: Vec<acorde_core::OmrDiagnostic>,
    pub(super) command_count: usize,
    pub(super) ready: bool,
}

/// A machine-readable OMR outcome when image decoding or staff detection cannot produce a
/// proposal. This deliberately contains no partial score data: callers must not mistake a failed
/// image boundary for an editable draft.
#[derive(Debug, Serialize)]
pub(super) struct OmrCliFailureReport {
    pub(super) contract_version: u32,
    pub(super) source_path: String,
    pub(super) output_path: String,
    pub(super) recognition_error: String,
    pub(super) ready: bool,
}

/// A reproducible, score-level observation for one OMR image/reference pair.
///
/// This is deliberately an observation rather than an accuracy percentage: a caller must keep
/// the source image set, reference scores, and inclusion rules outside the CLI contract.
#[derive(Debug, Serialize)]
pub(super) struct OmrEvaluationReport {
    pub(super) contract_version: u32,
    pub(super) source_path: String,
    pub(super) expected_path: String,
    pub(super) recognized_systems: Vec<acorde_omr::DetectedStaffSystem>,
    pub(super) recognition_diagnostics: Vec<acorde_omr::RecognitionDiagnostic>,
    pub(super) proposal_diagnostics: Vec<acorde_core::OmrDiagnostic>,
    pub(super) command_count: usize,
    pub(super) ready: bool,
    pub(super) compared: bool,
    pub(super) recognition_error: Option<String>,
    pub(super) expected_statistics: Option<acorde_core::ScoreStats>,
    pub(super) recognized_statistics: Option<acorde_core::ScoreStats>,
    pub(super) semantic_change_count: Option<usize>,
    pub(super) semantic_equivalent: Option<bool>,
}

pub(super) fn write_omr_failure_report(
    input: &Path,
    output: &Path,
    report_path: Option<&Path>,
    recognition_error: &str,
) -> Result<(), String> {
    let Some(path) = report_path else {
        return Ok(());
    };
    let report = OmrCliFailureReport {
        contract_version: acorde_core::OMR_PROPOSAL_CONTRACT_VERSION,
        source_path: input.display().to_string(),
        output_path: output.display().to_string(),
        recognition_error: recognition_error.to_string(),
        ready: false,
    };
    let report_json = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("cannot serialize OMR failure report: {error}"))?;
    std::fs::write(path, report_json)
        .map_err(|error| format!("cannot write '{}': {error}", path.display()))
}

#[derive(serde::Serialize)]
struct OmrDraftReport<'a> {
    output_path: String,
    pages: usize,
    measures_to_check: &'a [acorde_omr::page::Doubt],
}

/// Write whatever the page reader got, and say which measures to check.
pub(super) fn cmd_omr_draft(
    input: &Path,
    next_pages: &[std::path::PathBuf],
    output: &Path,
    report_path: Option<&Path>,
) -> Result<(), String> {
    let output_is_mscz = output
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mscz"));
    if !output_is_mscz {
        return Err("OMR output must use the .mscz extension".to_string());
    }
    let mut images = Vec::new();
    for path in std::iter::once(input).chain(next_pages.iter().map(|p| p.as_path())) {
        let size = std::fs::metadata(path)
            .map_err(|error| format!("cannot inspect '{}': {error}", path.display()))?
            .len();
        if size > acorde_omr::MAX_PNG_BYTES as u64 {
            return Err(format!(
                "image exceeds the {}-byte OMR input limit",
                acorde_omr::MAX_PNG_BYTES
            ));
        }
        images.push(
            std::fs::read(path)
                .map_err(|error| format!("cannot read '{}': {error}", path.display()))?,
        );
    }
    let pages: Vec<&[u8]> = images.iter().map(Vec::as_slice).collect();
    let draft = acorde_omr::page::read_pages(&pages)
        .map_err(|error| format!("cannot read the score: {error}"))?;
    let report = OmrDraftReport {
        output_path: output.display().to_string(),
        pages: pages.len(),
        measures_to_check: &draft.doubts,
    };
    let report_json = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("cannot serialize OMR report: {error}"))?;
    if let Some(path) = report_path {
        std::fs::write(path, &report_json)
            .map_err(|error| format!("cannot write '{}': {error}", path.display()))?;
    }
    println!("{report_json}");
    write_score(&draft.score, output)
}

pub(super) fn cmd_omr(
    input: &Path,
    output: &Path,
    minimum_confidence: f32,
    recognition_config: acorde_omr::RecognitionConfig,
    report_path: Option<&Path>,
) -> Result<(), String> {
    let output_is_mscz = output
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mscz"));
    if !output_is_mscz {
        return Err("OMR output must use the .mscz extension".to_string());
    }
    let image_size = std::fs::metadata(input)
        .map_err(|error| format!("cannot inspect '{}': {error}", input.display()))?
        .len();
    if image_size > acorde_omr::MAX_PNG_BYTES as u64 {
        return Err(format!(
            "image exceeds the {}-byte OMR input limit",
            acorde_omr::MAX_PNG_BYTES
        ));
    }
    let image = std::fs::read(input)
        .map_err(|error| format!("cannot read '{}': {error}", input.display()))?;
    let recognition = match acorde_omr::recognize_png(&image, &recognition_config) {
        Ok(recognition) => recognition,
        Err(error) => {
            let message = error.to_string();
            write_omr_failure_report(input, output, report_path, &message)?;
            return Err(format!("cannot recognize '{}': {message}", input.display()));
        }
    };
    let plan = recognition.command_plan(minimum_confidence);
    let ready = plan.is_ready() && recognition.diagnostics.is_empty();
    let output_report = OmrCliReport {
        contract_version: acorde_core::OMR_PROPOSAL_CONTRACT_VERSION,
        source_path: input.display().to_string(),
        output_path: output.display().to_string(),
        recognized_systems: recognition.systems.clone(),
        recognition_diagnostics: recognition.diagnostics.clone(),
        proposal_diagnostics: plan.diagnostics.clone(),
        command_count: plan.commands.len(),
        ready,
    };
    let report_json = serde_json::to_string_pretty(&output_report)
        .map_err(|error| format!("cannot serialize OMR report: {error}"))?;
    if let Some(path) = report_path {
        std::fs::write(path, &report_json)
            .map_err(|error| format!("cannot write '{}': {error}", path.display()))?;
    }
    if !ready {
        println!("{report_json}");
        return Err("OMR result requires review; no .mscz file was written".to_string());
    }
    let mut engine = ScoreEngine::new();
    engine.replace_score(recognition.draft);
    engine
        .batch_apply_labeled(plan.commands, "ApplyOMR")
        .map_err(|error| format!("cannot apply OMR proposal: {error}"))?;
    write_score(&engine.score, output)?;
    println!("{report_json}");
    println!("wrote '{}'", output.display());
    Ok(())
}

pub(super) fn cmd_omr_apply_report(
    input: &Path,
    output: &Path,
    minimum_confidence: f32,
    report_path: Option<&Path>,
) -> Result<(), String> {
    let output_is_mscz = output
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mscz"));
    if !output_is_mscz {
        return Err("OMR output must use the .mscz extension".to_string());
    }
    let report_size = std::fs::metadata(input)
        .map_err(|error| format!("cannot inspect '{}': {error}", input.display()))?
        .len();
    if report_size > MAX_OMR_REPORT_BYTES as u64 {
        return Err(format!(
            "OMR report exceeds the {}-byte input limit",
            MAX_OMR_REPORT_BYTES
        ));
    }
    let source = std::fs::read(input)
        .map_err(|error| format!("cannot read '{}': {error}", input.display()))?;
    let recognition: acorde_omr::RecognitionReport = match serde_json::from_slice(&source) {
        Ok(recognition) => recognition,
        Err(error) => {
            let message = format!("cannot parse OMR report: {error}");
            write_omr_failure_report(input, output, report_path, &message)?;
            return Err(format!("{message} in '{}'", input.display()));
        }
    };
    let plan = recognition.command_plan(minimum_confidence);
    let ready = plan.is_ready() && recognition.diagnostics.is_empty();
    let output_report = OmrCliReport {
        contract_version: acorde_core::OMR_PROPOSAL_CONTRACT_VERSION,
        source_path: input.display().to_string(),
        output_path: output.display().to_string(),
        recognized_systems: recognition.systems.clone(),
        recognition_diagnostics: recognition.diagnostics.clone(),
        proposal_diagnostics: plan.diagnostics.clone(),
        command_count: plan.commands.len(),
        ready,
    };
    let report_json = serde_json::to_string_pretty(&output_report)
        .map_err(|error| format!("cannot serialize OMR application report: {error}"))?;
    if let Some(path) = report_path {
        std::fs::write(path, &report_json)
            .map_err(|error| format!("cannot write '{}': {error}", path.display()))?;
    }
    if !ready {
        println!("{report_json}");
        return Err("OMR report requires review; no .mscz file was written".to_string());
    }
    let mut engine = ScoreEngine::new();
    engine.replace_score(recognition.draft);
    engine
        .batch_apply_labeled(plan.commands, "ApplyOMR")
        .map_err(|error| format!("cannot apply OMR proposal: {error}"))?;
    write_score(&engine.score, output)?;
    println!("{report_json}");
    println!("wrote '{}'", output.display());
    Ok(())
}

pub(super) fn write_omr_evaluation_report(
    report_path: Option<&Path>,
    report: &OmrEvaluationReport,
) -> Result<String, String> {
    let report_json = serde_json::to_string_pretty(report)
        .map_err(|error| format!("cannot serialize OMR evaluation report: {error}"))?;
    if let Some(path) = report_path {
        std::fs::write(path, &report_json)
            .map_err(|error| format!("cannot write '{}': {error}", path.display()))?;
    }
    Ok(report_json)
}

pub(super) fn cmd_omr_evaluate(
    input: &Path,
    expected: &Path,
    minimum_confidence: f32,
    recognition_config: acorde_omr::RecognitionConfig,
    report_path: Option<&Path>,
) -> Result<(), String> {
    let image_size = std::fs::metadata(input)
        .map_err(|error| format!("cannot inspect '{}': {error}", input.display()))?
        .len();
    if image_size > acorde_omr::MAX_PNG_BYTES as u64 {
        return Err(format!(
            "image exceeds the {}-byte OMR input limit",
            acorde_omr::MAX_PNG_BYTES
        ));
    }
    let image = std::fs::read(input)
        .map_err(|error| format!("cannot read '{}': {error}", input.display()))?;
    let recognition = match acorde_omr::recognize_png(&image, &recognition_config) {
        Ok(recognition) => recognition,
        Err(error) => {
            let report = OmrEvaluationReport {
                contract_version: acorde_core::OMR_PROPOSAL_CONTRACT_VERSION,
                source_path: input.display().to_string(),
                expected_path: expected.display().to_string(),
                recognized_systems: Vec::new(),
                recognition_diagnostics: Vec::new(),
                proposal_diagnostics: Vec::new(),
                command_count: 0,
                ready: false,
                compared: false,
                recognition_error: Some(error.to_string()),
                expected_statistics: None,
                recognized_statistics: None,
                semantic_change_count: None,
                semantic_equivalent: None,
            };
            let report_json = write_omr_evaluation_report(report_path, &report)?;
            println!("{report_json}");
            return Err(format!("cannot recognize '{}': {error}", input.display()));
        }
    };

    let plan = recognition.command_plan(minimum_confidence);
    let ready = plan.is_ready() && recognition.diagnostics.is_empty();
    if !ready {
        let report = OmrEvaluationReport {
            contract_version: acorde_core::OMR_PROPOSAL_CONTRACT_VERSION,
            source_path: input.display().to_string(),
            expected_path: expected.display().to_string(),
            recognized_systems: recognition.systems,
            recognition_diagnostics: recognition.diagnostics,
            proposal_diagnostics: plan.diagnostics,
            command_count: plan.commands.len(),
            ready: false,
            compared: false,
            recognition_error: None,
            expected_statistics: None,
            recognized_statistics: None,
            semantic_change_count: None,
            semantic_equivalent: None,
        };
        let report_json = write_omr_evaluation_report(report_path, &report)?;
        println!("{report_json}");
        return Err("OMR result requires review; no score comparison was made".to_string());
    }

    let command_count = plan.commands.len();
    let expected_score = parse_score(expected)?;
    let mut engine = ScoreEngine::new();
    engine.replace_score(recognition.draft);
    engine
        .batch_apply_labeled(plan.commands, "ApplyOMR")
        .map_err(|error| format!("cannot apply OMR proposal: {error}"))?;
    let changes = acorde_core::diff(&expected_score, &engine.score);
    let equivalent = changes.is_empty();
    let report = OmrEvaluationReport {
        contract_version: acorde_core::OMR_PROPOSAL_CONTRACT_VERSION,
        source_path: input.display().to_string(),
        expected_path: expected.display().to_string(),
        recognized_systems: recognition.systems,
        recognition_diagnostics: recognition.diagnostics,
        proposal_diagnostics: plan.diagnostics,
        command_count,
        ready: true,
        compared: true,
        recognition_error: None,
        expected_statistics: Some(expected_score.statistics()),
        recognized_statistics: Some(engine.score.statistics()),
        semantic_change_count: Some(changes.len()),
        semantic_equivalent: Some(equivalent),
    };
    let report_json = write_omr_evaluation_report(report_path, &report)?;
    println!("{report_json}");
    if equivalent {
        Ok(())
    } else {
        Err("OMR recognition differs from the reference score".to_string())
    }
}

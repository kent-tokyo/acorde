use super::*;

#[derive(Debug, Serialize)]
pub(super) struct ExportReportSummary {
    pub(super) schema_version: u32,
    pub(super) format: String,
    pub(super) output_path: String,
    pub(super) byte_count: usize,
    pub(super) warning_count: usize,
    pub(super) error_count: usize,
    pub(super) loss_count: usize,
    pub(super) diagnostics: Vec<acorde_io::Diagnostic>,
}

pub(super) fn cmd_export_report(input: &Path, output: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let summary = export_report(&score, output)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&summary)
            .map_err(|e| format!("report serialization failed: {e}"))?
    );
    Ok(())
}

/// Serializes `score` in the format named by `output`'s extension, writes it, and reports the
/// conversion diagnostics.
pub(super) fn export_report(score: &Score, output: &Path) -> Result<ExportReportSummary, String> {
    let ext = output
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (format, bytes, diagnostics, schema_version) = match ext.as_str() {
        "xml" | "musicxml" => {
            let report =
                acorde_io::serialize_musicxml_with_report(score).map_err(|e| e.to_string())?;
            (
                report.format,
                report.output.into_bytes(),
                report.diagnostics,
                report.schema_version,
            )
        }
        "mid" | "midi" => {
            let report = acorde_io::serialize_midi_with_report(score).map_err(|e| e.to_string())?;
            (
                report.format,
                report.output,
                report.diagnostics,
                report.schema_version,
            )
        }
        "abc" => {
            let report = acorde_io::serialize_abc_with_report(score).map_err(|e| e.to_string())?;
            (
                report.format,
                report.output.into_bytes(),
                report.diagnostics,
                report.schema_version,
            )
        }
        "mei" => {
            let report = acorde_io::serialize_mei_with_report(score).map_err(|e| e.to_string())?;
            (
                report.format,
                report.output.into_bytes(),
                report.diagnostics,
                report.schema_version,
            )
        }
        "mscx" => {
            let report = acorde_io::serialize_mscx_with_report(score).map_err(|e| e.to_string())?;
            (
                report.format,
                report.output.into_bytes(),
                report.diagnostics,
                report.schema_version,
            )
        }
        "mscz" => {
            let report = acorde_io::serialize_mscz_with_report(score).map_err(|e| e.to_string())?;
            (
                report.format,
                report.output,
                report.diagnostics,
                report.schema_version,
            )
        }
        other => return Err(format!("unsupported output format: '.{other}'")),
    };
    let byte_count = bytes.len();
    std::fs::write(output, bytes)
        .map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
    let summary = ExportReportSummary {
        schema_version,
        format,
        output_path: output.display().to_string(),
        warning_count: diagnostics
            .iter()
            .filter(|d| d.severity == acorde_io::DiagnosticSeverity::Warning)
            .count(),
        error_count: diagnostics
            .iter()
            .filter(|d| d.severity == acorde_io::DiagnosticSeverity::Error)
            .count(),
        loss_count: diagnostics.iter().filter(|d| d.is_loss()).count(),
        diagnostics,
        byte_count,
    };
    Ok(summary)
}

/// Version of the machine-readable compatibility-report envelope.
pub(super) const COMPATIBILITY_REPORT_CONTRACT_VERSION: u16 = 1;

#[derive(Debug, Serialize)]
pub(super) struct CompatibilityReport {
    pub(super) contract_version: u16,
    pub(super) tool_version: String,
    pub(super) schema_version: u32,
    pub(super) source_format: String,
    pub(super) candidate_format: String,
    pub(super) source_path: String,
    pub(super) candidate_path: String,
    /// Stable local evidence identifier for the exact source bytes. This is not a
    /// cryptographic publication hash.
    pub(super) source_fingerprint: String,
    /// Stable local evidence identifier for the exact candidate bytes. This is not a
    /// cryptographic publication hash.
    pub(super) candidate_fingerprint: String,
    pub(super) change_count: usize,
    pub(super) semantic_equivalent: bool,
    pub(super) analysis_changed_categories: Vec<acorde_analysis::AnalysisCategory>,
    pub(super) analysis_equivalent: bool,
    pub(super) lossless: bool,
    pub(super) changes: Vec<acorde_core::ScoreChange>,
    pub(super) source_warning_count: usize,
    pub(super) source_error_count: usize,
    pub(super) source_loss_count: usize,
    pub(super) source_diagnostics: Vec<acorde_io::Diagnostic>,
    pub(super) candidate_warning_count: usize,
    pub(super) candidate_error_count: usize,
    pub(super) candidate_loss_count: usize,
    pub(super) candidate_diagnostics: Vec<acorde_io::Diagnostic>,
}

pub(super) fn cmd_compatibility_report(
    source: &Path,
    candidate: &Path,
    fail_on_differences: bool,
    fail_on_loss: bool,
) -> Result<(), String> {
    let report = build_compatibility_report(source, candidate)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report)
            .map_err(|e| format!("compatibility report serialization failed: {e}"))?
    );
    if fail_on_differences && (!report.semantic_equivalent || !report.analysis_equivalent) {
        return Err(format!(
            "compatibility report found {} semantic difference(s) and {} analysis category change(s)",
            report.change_count,
            report.analysis_changed_categories.len()
        ));
    }
    if fail_on_loss && report.source_loss_count + report.candidate_loss_count > 0 {
        return Err(format!(
            "compatibility report found {} information-loss diagnostic(s)",
            report.source_loss_count + report.candidate_loss_count
        ));
    }
    Ok(())
}

pub(super) fn build_compatibility_report(
    source: &Path,
    candidate: &Path,
) -> Result<CompatibilityReport, String> {
    let source_fingerprint = file_fingerprint(source)?;
    let candidate_fingerprint = file_fingerprint(candidate)?;
    let source_report = parse_report(source)?;
    let candidate_report = parse_report(candidate)?;
    let changes = acorde_core::diff(&source_report.score, &candidate_report.score);
    let source_analysis = acorde_analysis::analyze_score(&source_report.score);
    let candidate_analysis = acorde_analysis::analyze_score(&candidate_report.score);
    let analysis_diff = acorde_analysis::diff_analysis(&source_analysis, &candidate_analysis);
    let analysis_equivalent = analysis_diff.is_empty();
    let analysis_changed_categories = analysis_diff.changed_categories;
    Ok(CompatibilityReport {
        contract_version: COMPATIBILITY_REPORT_CONTRACT_VERSION,
        tool_version: env!("CARGO_PKG_VERSION").to_string(),
        schema_version: source_report.schema_version,
        source_format: source_report.format.clone(),
        candidate_format: candidate_report.format.clone(),
        source_path: source.display().to_string(),
        candidate_path: candidate.display().to_string(),
        source_fingerprint,
        candidate_fingerprint,
        change_count: changes.len(),
        semantic_equivalent: changes.is_empty(),
        analysis_changed_categories,
        analysis_equivalent,
        lossless: changes.is_empty()
            && source_report.loss_count() + candidate_report.loss_count() == 0,
        changes,
        source_warning_count: source_report.warning_count(),
        source_error_count: source_report.error_count(),
        source_loss_count: source_report.loss_count(),
        source_diagnostics: source_report.diagnostics,
        candidate_warning_count: candidate_report.warning_count(),
        candidate_error_count: candidate_report.error_count(),
        candidate_loss_count: candidate_report.loss_count(),
        candidate_diagnostics: candidate_report.diagnostics,
    })
}

pub(super) fn file_fingerprint(path: &Path) -> Result<String, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    Ok(bytes_fingerprint(&bytes))
}

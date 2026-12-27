use super::*;

// ── parse ─────────────────────────────────────────────────────────────────────

pub(super) fn parse_score(path: &Path) -> Result<Score, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let data = std::fs::read(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))?;

    match ext.as_str() {
        "xml" | "musicxml" => {
            let xml = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_musicxml(&xml).map_err(|e| e.to_string())
        }
        "mxl" => acorde_io::parse_mxl(&data).map_err(|e| e.to_string()),
        "md" | "musedata" => acorde_io::parse_musedata(&data).map_err(|e| e.to_string()),
        "bww" => acorde_io::parse_bww(&data).map_err(|e| e.to_string()),
        "capx" => acorde_io::parse_capx(&data).map_err(|e| e.to_string()),
        "nwctxt" => acorde_io::parse_nwctxt(&data).map_err(|e| e.to_string()),
        "gp" | "gpx" | "gp3" | "gp4" | "gp5" => {
            acorde_io::parse_gp(&data).map_err(|e| e.to_string())
        }
        "mid" | "midi" => acorde_io::parse_midi(&data).map_err(|e| e.to_string()),
        "abc" => {
            let text = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_abc(&text).map_err(|e| e.to_string())
        }
        "mei" => {
            let text = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_mei(&text).map_err(|e| e.to_string())
        }
        "krn" => {
            let text = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_kern(&text).map_err(|e| e.to_string())
        }
        "pae" => {
            let text = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_pae(&text).map_err(|e| e.to_string())
        }
        "mnx" => {
            let text = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_mnx(&text).map_err(|e| e.to_string())
        }
        "mscz" => acorde_io::parse_mscz(&data).map_err(|e| e.to_string()),
        "mscx" => {
            let xml = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_mscx(&xml).map_err(|e| e.to_string())
        }
        other => Err(format!("unsupported input format: '.{other}'")),
    }
}

pub(super) fn parse_report(path: &Path) -> Result<ImportReport, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let data = std::fs::read(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    match ext.as_str() {
        "xml" | "musicxml" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_musicxml_with_report(&text).map_err(|e| e.to_string())
        }
        "mxl" => acorde_io::parse_mxl_with_report(&data).map_err(|e| e.to_string()),
        "md" | "musedata" => {
            acorde_io::parse_musedata_with_report(&data).map_err(|e| e.to_string())
        }
        "bww" => acorde_io::parse_bww_with_report(&data).map_err(|e| e.to_string()),
        "capx" => acorde_io::parse_capx_with_report(&data).map_err(|e| e.to_string()),
        "nwctxt" => acorde_io::parse_nwctxt_with_report(&data).map_err(|e| e.to_string()),
        "gp" | "gpx" | "gp3" | "gp4" | "gp5" => {
            acorde_io::parse_gp_with_report(&data).map_err(|e| e.to_string())
        }
        "mid" | "midi" => acorde_io::parse_midi_with_report(&data).map_err(|e| e.to_string()),
        "abc" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_abc_with_report(&text).map_err(|e| e.to_string())
        }
        "mei" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_mei_with_report(&text).map_err(|e| e.to_string())
        }
        "krn" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_kern_with_report(&text).map_err(|e| e.to_string())
        }
        "pae" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_pae_with_report(&text).map_err(|e| e.to_string())
        }
        "mnx" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_mnx_with_report(&text).map_err(|e| e.to_string())
        }
        "mscz" => acorde_io::parse_mscz_with_report(&data).map_err(|e| e.to_string()),
        "mscx" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_mscx_with_report(&text).map_err(|e| e.to_string())
        }
        other => Err(format!("unsupported input format: '.{other}'")),
    }
}

pub(super) fn cmd_report(input: &Path) -> Result<(), String> {
    let report = parse_report(input)?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("report serialization failed: {e}"))?;
    println!("{json}");
    Ok(())
}

pub(super) fn cmd_preflight(input: &Path, fail_on_issues: bool) -> Result<(), String> {
    let score = parse_score(input)?;
    let issues = acorde_render_svg::render_preflight(&score);
    serde_json::to_writer_pretty(std::io::stdout(), &issues)
        .map_err(|e| format!("preflight serialization failed: {e}"))?;
    println!();
    if fail_on_issues && !issues.is_empty() {
        return Err(format!(
            "renderer preflight found {} issue(s)",
            issues.len()
        ));
    }
    Ok(())
}

pub(super) fn cmd_render(
    input: &Path,
    output: &Path,
    width: f32,
    staff_size: f32,
    measures_per_system: usize,
    interactive: bool,
    auto_beams: bool,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let options = acorde_render_svg::SvgRenderOptions {
        width,
        staff_size,
        measures_per_system,
        interactive,
    };
    let svg = if auto_beams {
        acorde_render_svg::render_svg_with_config(
            &score,
            &acorde_render_svg::SvgRenderConfig::new(options).with_auto_beams(),
        )
    } else {
        acorde_render_svg::render_svg(&score, &options)
    }
    .map_err(|e| format!("SVG rendering failed: {e}"))?;
    std::fs::write(output, svg).map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
    println!("rendered '{}' to '{}'", input.display(), output.display());
    Ok(())
}

pub(super) struct PreviewArgs {
    pub(super) measures: usize,
    pub(super) width: f32,
    pub(super) staff_size: f32,
    pub(super) measures_per_system: Option<usize>,
    pub(super) title: bool,
    pub(super) interactive: bool,
}

pub(super) fn cmd_preview(input: &Path, output: &Path, args: PreviewArgs) -> Result<(), String> {
    let score = parse_score(input)?;
    let mut options = acorde_render_svg::PreviewOptions::new(args.measures)
        .with_width(args.width)
        .with_staff_size(args.staff_size)
        .with_title(args.title)
        .with_interactive(args.interactive);
    if let Some(measures_per_system) = args.measures_per_system {
        options = options.with_measures_per_system(measures_per_system);
    }
    let svg = acorde_render_svg::render_preview_svg(&score, &options)
        .map_err(|e| format!("SVG preview rendering failed: {e}"))?;
    std::fs::write(output, svg).map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
    println!(
        "rendered preview of '{}' to '{}'",
        input.display(),
        output.display()
    );
    Ok(())
}

#[derive(Debug, Serialize)]
pub(super) struct RenderReportSummary {
    pub(super) render_report_schema_version: u32,
    pub(super) schema_version: u32,
    pub(super) input_format: String,
    pub(super) input_path: String,
    pub(super) output_path: String,
    pub(super) rendered: bool,
    pub(super) svg_byte_count: usize,
    pub(super) svg_fingerprint: Option<String>,
    pub(super) render_error: Option<String>,
    pub(super) import_warning_count: usize,
    pub(super) import_error_count: usize,
    pub(super) import_loss_count: usize,
    pub(super) import_diagnostics: Vec<acorde_io::Diagnostic>,
    pub(super) renderer_issues: Vec<acorde_render_svg::RenderPreflightIssue>,
}

pub(super) fn render_report_summary(
    input: &Path,
    output: &Path,
    width: f32,
    staff_size: f32,
    measures_per_system: usize,
    interactive: bool,
) -> Result<RenderReportSummary, String> {
    let import = parse_report(input)?;
    let renderer_issues = acorde_render_svg::render_preflight(&import.score);
    let options = acorde_render_svg::SvgRenderOptions {
        width,
        staff_size,
        measures_per_system,
        interactive,
    };
    let (rendered, svg_byte_count, svg_fingerprint, render_error) =
        match acorde_render_svg::render_svg(&import.score, &options) {
            Ok(svg) => {
                let byte_count = svg.len();
                let fingerprint = bytes_fingerprint(svg.as_bytes());
                std::fs::write(output, svg)
                    .map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
                (true, byte_count, Some(fingerprint), None)
            }
            Err(error) => (false, 0, None, Some(error.to_string())),
        };
    let import_warning_count = import.warning_count();
    let import_error_count = import.error_count();
    let import_loss_count = import.loss_count();
    Ok(RenderReportSummary {
        render_report_schema_version: RENDER_REPORT_SCHEMA_VERSION,
        schema_version: import.schema_version,
        input_format: import.format,
        input_path: input.display().to_string(),
        output_path: output.display().to_string(),
        rendered,
        svg_byte_count,
        svg_fingerprint,
        render_error,
        import_warning_count,
        import_error_count,
        import_loss_count,
        import_diagnostics: import.diagnostics,
        renderer_issues,
    })
}

pub(super) fn cmd_render_report(
    input: &Path,
    output: &Path,
    width: f32,
    staff_size: f32,
    measures_per_system: usize,
    interactive: bool,
    fail_on_issues: bool,
) -> Result<(), String> {
    let report = render_report_summary(
        input,
        output,
        width,
        staff_size,
        measures_per_system,
        interactive,
    )?;
    let has_issues = !report.import_diagnostics.is_empty()
        || !report.renderer_issues.is_empty()
        || report.render_error.is_some();
    println!(
        "{}",
        serde_json::to_string_pretty(&report)
            .map_err(|e| format!("render report serialization failed: {e}"))?
    );
    if fail_on_issues && has_issues {
        return Err("render report found import or renderer issue(s)".to_string());
    }
    Ok(())
}

pub(super) fn cmd_print_report(
    input: &Path,
    options: PrintReportOptions<'_>,
) -> Result<(), String> {
    let import = parse_report(input)?;
    let config = build_print_config(&options)?;
    let layout = acorde_layout::compute_print_layout(&import.score, &config)
        .map_err(|e| format!("print layout failed: {e}"))?;
    let renderer_issues = acorde_render_svg::render_preflight(&import.score);
    let has_issues = !import.diagnostics.is_empty() || !renderer_issues.is_empty();
    let import_warning_count = import.warning_count();
    let import_error_count = import.error_count();
    let import_loss_count = import.loss_count();
    let report = PrintReportSummary {
        print_report_schema_version: PRINT_REPORT_SCHEMA_VERSION,
        import_report_schema_version: import.schema_version,
        score_schema_version: import.score.schema_version,
        input_format: import.format,
        input_path: input.display().to_string(),
        import_warning_count,
        import_error_count,
        import_loss_count,
        import_diagnostics: import.diagnostics,
        renderer_issues,
        layout,
    };
    serde_json::to_writer_pretty(std::io::stdout(), &report)
        .map_err(|e| format!("print report serialization failed: {e}"))?;
    println!();
    if options.fail_on_issues && has_issues {
        return Err("print report found import or renderer issue(s)".to_string());
    }
    Ok(())
}

pub(super) fn build_print_config(
    options: &PrintReportOptions<'_>,
) -> Result<acorde_layout::PrintConfig, String> {
    let preset = match options.preset {
        PrintPresetArg::A4Score if options.part.is_some() => {
            return Err("--part requires an extracted-part preset".to_string());
        }
        PrintPresetArg::LetterScore if options.part.is_some() => {
            return Err("--part requires an extracted-part preset".to_string());
        }
        PrintPresetArg::A4Score => acorde_layout::PrintPreset::A4Score,
        PrintPresetArg::LetterScore => acorde_layout::PrintPreset::LetterScore,
        PrintPresetArg::A4Part => acorde_layout::PrintPreset::A4Part {
            part_index: options
                .part
                .ok_or("--part is required for --preset a4-part")?,
        },
        PrintPresetArg::LetterPart => acorde_layout::PrintPreset::LetterPart {
            part_index: options
                .part
                .ok_or("--part is required for --preset letter-part")?,
        },
    };
    let mut config = preset.config_with_title_page(options.title_page);
    config.measures_per_system = options.measures_per_system;
    config.systems_per_page = options.systems_per_page;
    config.scale = options.scale;
    config.first_system_measures = options.first_system_measures;
    config.system_height_policy = match options.system_height_policy {
        PrintSystemHeightPolicyArg::StaffAware => acorde_layout::SystemHeightPolicy::StaffAware,
        PrintSystemHeightPolicyArg::Fixed => acorde_layout::SystemHeightPolicy::Fixed,
    };
    config.final_page_policy = match options.final_page_policy {
        PrintFinalPagePolicyArg::AllowSingleSystem => {
            acorde_layout::FinalPagePolicy::AllowSingleSystem
        }
        PrintFinalPagePolicyArg::Balance => acorde_layout::FinalPagePolicy::Balance,
    };
    config.notation_break_policy = match options.notation_break_policy {
        PrintNotationBreakPolicyArg::Preserve => acorde_layout::NotationBreakPolicy::Preserve,
        PrintNotationBreakPolicyArg::KeepVoltaTogether => {
            acorde_layout::NotationBreakPolicy::KeepVoltaTogether
        }
        PrintNotationBreakPolicyArg::KeepRepeatsTogether => {
            acorde_layout::NotationBreakPolicy::KeepRepeatsTogether
        }
    };
    config.pickup_policy = match options.pickup_policy {
        PrintPickupPolicyArg::Auto => acorde_layout::PickupPolicy::Auto,
        PrintPickupPolicyArg::Preserve => acorde_layout::PickupPolicy::Preserve,
        PrintPickupPolicyArg::DetectFirstMeasure => acorde_layout::PickupPolicy::DetectFirstMeasure,
    };
    config.publication.running_title = options.running_title.map(str::to_owned);
    config.publication.header_text = options.header_text.map(str::to_owned);
    config.publication.footer_text = options.footer_text.map(str::to_owned);
    config.publication.page_number_in_footer = options.page_number_in_footer;
    config.publication.show_part_names = options.show_part_names;
    Ok(config)
}

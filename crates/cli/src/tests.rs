use super::*;
use std::process::Command as ProcessCommand;

/// Runs `work` with the same stack as `main`: unoptimized argument parsing and
/// dispatch need more than the 2 MiB that test threads get by default.
fn on_cli_stack<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(CLI_STACK_BYTES)
            .spawn_scoped(scope, work)
            .expect("CLI thread starts")
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

pub(super) fn invoke(args: &[&str]) -> Result<(), String> {
    on_cli_stack(|| {
        let cli = Cli::try_parse_from(std::iter::once("acorde").chain(args.iter().copied()))
            .expect("CLI arguments parse");
        run(&cli)
    })
}

fn set_black(pixels: &mut [u8], width: u32, x: u32, y: u32) {
    pixels[y as usize * width as usize + x as usize] = 0;
}

pub(super) fn write_synthetic_omr_png(path: &Path) {
    let (width, height) = (240, 100);
    let mut pixels = vec![255; width as usize * height as usize];
    for y in [30, 40, 50, 60, 70] {
        for x in 10..=230 {
            set_black(&mut pixels, width, x, y);
        }
    }
    for x in [10, 120, 230] {
        for y in 30..=70 {
            set_black(&mut pixels, width, x, y);
        }
    }
    for (center_x, center_y) in [(65, 55), (175, 55)] {
        for y in center_y - 3..=center_y + 3 {
            for x in center_x - 5..=center_x + 5 {
                let dx = x as i32 - center_x as i32;
                let dy = y as i32 - center_y as i32;
                if dx * dx * 2 + dy * dy * 5 <= 45 {
                    set_black(&mut pixels, width, x, y);
                }
            }
        }
    }
    let file = std::fs::File::create(path).expect("temporary PNG is writable");
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("PNG header is writable");
    writer
        .write_image_data(&pixels)
        .expect("PNG image data is writable");
}

pub(super) fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

#[test]
fn playback_report_is_deterministic_and_respects_measure_range() {
    let score = parse_score(&fixture("simple.musicxml")).expect("fixture parses");
    let all =
        playback_report_events(&score, Some(120), None, None, None).expect("full report succeeds");
    let partial = playback_report_events(&score, Some(120), None, Some(0), Some(0))
        .expect("partial report succeeds");
    let repeated = playback_report_events(&score, Some(120), None, None, None)
        .expect("repeated report succeeds");
    assert_eq!(all, repeated);
    assert!(!all.is_empty());
    assert!(!partial.is_empty());
    assert!(partial.len() <= all.len());
    assert!(partial.iter().all(|event| event.time_beats >= 0.0));
}

#[test]
fn playback_report_can_project_written_onsets_without_fermata_holds() {
    let score = parse_score(&fixture("openscore_lieder_just_for_today.mxl"))
        .expect("lieder fixture parses");
    let first_in_measure_six = |events: &[acorde_core::PlaybackEvent]| {
        events
            .iter()
            .filter(|event| {
                event
                    .source
                    .as_ref()
                    .is_some_and(|source| source.measure == 5)
            })
            .map(|event| event.time_beats)
            .reduce(f64::min)
            .expect("measure six has sounding notes")
    };
    let default_events = playback_report_events(&score, None, None, None, None).unwrap();
    let written_events = playback_report_events(&score, None, Some(1.0), None, None).unwrap();
    assert_eq!(first_in_measure_six(&default_events), 16.0);
    assert_eq!(first_in_measure_six(&written_events), 15.0);
    assert_eq!(default_events.len(), written_events.len());
    assert!(playback_report_events(&score, None, Some(f64::NAN), None, None).is_err());
}

#[test]
fn omr_command_writes_a_reparsable_mscz_only_when_the_plan_is_ready() {
    let stem = format!("acorde-cli-omr-{}", std::process::id());
    let input = std::env::temp_dir().join(format!("{stem}.png"));
    let output = std::env::temp_dir().join(format!("{stem}.mscz"));
    let report = std::env::temp_dir().join(format!("{stem}.json"));
    write_synthetic_omr_png(&input);
    cmd_omr(
        &input,
        &output,
        0.9,
        acorde_omr::RecognitionConfig::default(),
        Some(&report),
    )
    .expect("OMR conversion succeeds");
    let reparsed = acorde_io::parse_mscz(&std::fs::read(&output).expect("MSCZ exists"))
        .expect("OMR MSCZ reparses");
    assert_eq!(reparsed.parts[0].staves[0].measures.len(), 2);
    let report_json = std::fs::read_to_string(&report).expect("OMR report exists");
    assert!(report_json.contains("\"ready\": true"));
    std::fs::remove_file(input).expect("temporary PNG is removable");
    std::fs::remove_file(output).expect("temporary MSCZ is removable");
    std::fs::remove_file(report).expect("temporary report is removable");
}

#[test]
fn omr_command_writes_a_failure_report_without_writing_mscz() {
    let stem = format!("acorde-cli-omr-failure-{}", std::process::id());
    let input = std::env::temp_dir().join(format!("{stem}.png"));
    let output = std::env::temp_dir().join(format!("{stem}.mscz"));
    let report = std::env::temp_dir().join(format!("{stem}.json"));
    let file = std::fs::File::create(&input).expect("temporary PNG is writable");
    let mut encoder = png::Encoder::new(file, 16, 16);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("PNG header is writable");
    writer
        .write_image_data(&vec![255; 16 * 16])
        .expect("PNG image data is writable");
    drop(writer);

    let error = cmd_omr(
        &input,
        &output,
        0.9,
        acorde_omr::RecognitionConfig::default(),
        Some(&report),
    )
    .expect_err("staff-free image must be rejected");
    assert!(error.contains("no five-line staff"), "{error}");
    assert!(!output.exists());
    let report_json = std::fs::read_to_string(&report).expect("failure report exists");
    assert!(report_json.contains("\"ready\": false"));
    assert!(report_json.contains("\"recognition_error\""));
    std::fs::remove_file(input).expect("temporary PNG is removable");
    std::fs::remove_file(report).expect("temporary report is removable");
}

#[test]
fn omr_evaluate_compares_an_accepted_image_with_a_reference_mscz() {
    let stem = format!("acorde-cli-omr-evaluate-{}", std::process::id());
    let input = std::env::temp_dir().join(format!("{stem}.png"));
    let expected = std::env::temp_dir().join(format!("{stem}.mscz"));
    let conversion_report = std::env::temp_dir().join(format!("{stem}-conversion.json"));
    let evaluation_report = std::env::temp_dir().join(format!("{stem}-evaluation.json"));
    write_synthetic_omr_png(&input);
    cmd_omr(
        &input,
        &expected,
        0.9,
        acorde_omr::RecognitionConfig::default(),
        Some(&conversion_report),
    )
    .expect("synthetic OMR conversion succeeds");

    cmd_omr_evaluate(
        &input,
        &expected,
        0.9,
        acorde_omr::RecognitionConfig::default(),
        Some(&evaluation_report),
    )
    .expect("same image and reference are equivalent");
    let report_json =
        std::fs::read_to_string(&evaluation_report).expect("evaluation report exists");
    assert!(report_json.contains("\"compared\": true"));
    assert!(report_json.contains("\"semantic_equivalent\": true"));

    std::fs::remove_file(input).expect("temporary PNG is removable");
    std::fs::remove_file(expected).expect("temporary MSCZ is removable");
    std::fs::remove_file(conversion_report).expect("temporary conversion report is removable");
    std::fs::remove_file(evaluation_report).expect("temporary evaluation report is removable");
}

#[test]
fn omr_apply_report_writes_a_reparsable_mscz_for_a_ready_provider_report() {
    let stem = format!("acorde-cli-omr-apply-report-{}", std::process::id());
    let input = std::env::temp_dir().join(format!("{stem}.png"));
    let provider_report = std::env::temp_dir().join(format!("{stem}-provider.json"));
    let output = std::env::temp_dir().join(format!("{stem}.mscz"));
    let application_report = std::env::temp_dir().join(format!("{stem}-application.json"));
    write_synthetic_omr_png(&input);
    let recognition = acorde_omr::recognize_png(
        &std::fs::read(&input).expect("synthetic PNG is readable"),
        &acorde_omr::RecognitionConfig::default(),
    )
    .expect("synthetic PNG is recognized");
    std::fs::write(
        &provider_report,
        serde_json::to_vec(&recognition).expect("recognition report serializes"),
    )
    .expect("provider report is writable");

    cmd_omr_apply_report(&provider_report, &output, 0.9, Some(&application_report))
        .expect("ready provider report applies");
    acorde_io::parse_mscz(&std::fs::read(&output).expect("MSCZ exists"))
        .expect("provider-applied MSCZ reparses");
    let report_json =
        std::fs::read_to_string(&application_report).expect("application report exists");
    assert!(report_json.contains("\"ready\": true"));

    std::fs::remove_file(input).expect("temporary PNG is removable");
    std::fs::remove_file(provider_report).expect("temporary provider report is removable");
    std::fs::remove_file(output).expect("temporary MSCZ is removable");
    std::fs::remove_file(application_report).expect("temporary application report is removable");
}

#[test]
fn omr_apply_report_records_malformed_json_without_writing_mscz() {
    let stem = format!("acorde-cli-omr-apply-report-invalid-{}", std::process::id());
    let input = std::env::temp_dir().join(format!("{stem}.json"));
    let output = std::env::temp_dir().join(format!("{stem}.mscz"));
    let report = std::env::temp_dir().join(format!("{stem}-application.json"));
    std::fs::write(&input, b"not a recognition report").expect("invalid report is writable");

    let error = cmd_omr_apply_report(&input, &output, 0.9, Some(&report))
        .expect_err("malformed provider report must be rejected");
    assert!(error.contains("cannot parse OMR report"), "{error}");
    assert!(!output.exists());
    let report_json = std::fs::read_to_string(&report).expect("failure report exists");
    assert!(report_json.contains("\"ready\": false"));
    assert!(report_json.contains("\"recognition_error\""));

    std::fs::remove_file(input).expect("temporary input is removable");
    std::fs::remove_file(report).expect("temporary application report is removable");
}

#[test]
#[ignore = "requires MuseScore Studio; set ACORDE_MUSESCORE_BIN to its mscore executable"]
fn omr_output_reopens_in_musescore_and_exports_parseable_musicxml() {
    let musescore = std::env::var_os("ACORDE_MUSESCORE_BIN")
        .map(PathBuf::from)
        .expect("set ACORDE_MUSESCORE_BIN to the MuseScore mscore executable");
    let stem = format!("acorde-cli-omr-musescore-{}", std::process::id());
    let input = std::env::temp_dir().join(format!("{stem}.png"));
    let mscz = std::env::temp_dir().join(format!("{stem}.mscz"));
    let omr_report = std::env::temp_dir().join(format!("{stem}-omr.json"));
    let musicxml = std::env::temp_dir().join(format!("{stem}.musicxml"));
    let muse_home = std::env::temp_dir().join(format!("{stem}-musescore-home"));
    std::fs::create_dir_all(&muse_home).expect("isolated MuseScore home is writable");
    write_synthetic_omr_png(&input);
    cmd_omr(
        &input,
        &mscz,
        0.9,
        acorde_omr::RecognitionConfig::default(),
        Some(&omr_report),
    )
    .expect("synthetic OMR conversion succeeds");

    let status = ProcessCommand::new(&musescore)
        .arg("-F")
        .arg("-o")
        .arg(&musicxml)
        .arg(&mscz)
        .env("HOME", &muse_home)
        .env("XDG_CONFIG_HOME", &muse_home)
        .env("XDG_DATA_HOME", &muse_home)
        .status()
        .expect("MuseScore process starts");
    let reparsed = status.success().then(|| parse_score(&musicxml));

    std::fs::remove_file(input).expect("temporary PNG is removable");
    std::fs::remove_file(mscz).expect("temporary MSCZ is removable");
    std::fs::remove_file(omr_report).expect("temporary OMR report is removable");
    if musicxml.exists() {
        std::fs::remove_file(&musicxml).expect("temporary MusicXML is removable");
    }
    std::fs::remove_dir_all(muse_home).expect("isolated MuseScore home is removable");
    assert!(status.success(), "MuseScore exited with {status}");
    let reparsed = reparsed
        .expect("MuseScore must produce a reparseable output on success")
        .expect("MuseScore MusicXML output reparses");
    assert_eq!(reparsed.parts[0].staves[0].measures.len(), 2);
}

#[test]
fn omr_evaluate_records_a_withheld_image_without_comparing_the_reference() {
    let stem = format!("acorde-cli-omr-evaluate-withheld-{}", std::process::id());
    let input = std::env::temp_dir().join(format!("{stem}.png"));
    let absent_reference = std::env::temp_dir().join(format!("{stem}-missing.mscz"));
    let report = std::env::temp_dir().join(format!("{stem}.json"));
    let file = std::fs::File::create(&input).expect("temporary PNG is writable");
    let mut encoder = png::Encoder::new(file, 16, 16);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("PNG header is writable");
    writer
        .write_image_data(&vec![255; 16 * 16])
        .expect("PNG image data is writable");
    drop(writer);

    let error = cmd_omr_evaluate(
        &input,
        &absent_reference,
        0.9,
        acorde_omr::RecognitionConfig::default(),
        Some(&report),
    )
    .expect_err("staff-free image must be withheld before reference parsing");
    assert!(error.contains("no five-line staff"), "{error}");
    let report_json = std::fs::read_to_string(&report).expect("withheld report exists");
    assert!(report_json.contains("\"ready\": false"));
    assert!(report_json.contains("\"compared\": false"));
    assert!(report_json.contains("\"recognition_error\""));

    std::fs::remove_file(input).expect("temporary PNG is removable");
    std::fs::remove_file(report).expect("temporary report is removable");
}

#[test]
fn omr_evaluate_withholds_a_recognized_image_below_the_confidence_threshold() {
    let stem = format!("acorde-cli-omr-evaluate-review-{}", std::process::id());
    let input = std::env::temp_dir().join(format!("{stem}.png"));
    let absent_reference = std::env::temp_dir().join(format!("{stem}-missing.mscz"));
    let report = std::env::temp_dir().join(format!("{stem}.json"));
    write_synthetic_omr_png(&input);

    // The staff is recognized, but no proposal can meet a perfect-confidence bar, so the
    // reference is never opened (it does not exist) and no comparison is reported.
    let error = cmd_omr_evaluate(
        &input,
        &absent_reference,
        1.0,
        acorde_omr::RecognitionConfig::default(),
        Some(&report),
    )
    .expect_err("a plan below the threshold must be withheld");
    assert!(error.contains("requires review"), "{error}");
    let report_json = std::fs::read_to_string(&report).expect("review report exists");
    assert!(report_json.contains("\"ready\": false"));
    assert!(report_json.contains("\"compared\": false"));
    assert!(report_json.contains("\"recognition_error\": null"));

    std::fs::remove_file(input).expect("temporary PNG is removable");
    std::fs::remove_file(report).expect("temporary report is removable");
}

#[test]
fn playback_report_rejects_reversed_measure_range() {
    let score = parse_score(&fixture("simple.musicxml")).expect("fixture parses");
    let error = playback_report_events(&score, None, None, Some(1), Some(0))
        .expect_err("reversed range must fail");
    assert!(error.contains("--loop-start must not exceed --loop-end"));
}

#[test]
fn render_command_writes_deterministic_interactive_svg() {
    let output = std::env::temp_dir().join(format!("acorde-cli-render-{}.svg", std::process::id()));
    cmd_render(
        &fixture("simple.musicxml"),
        &output,
        900.0,
        24.0,
        4,
        true,
        false,
    )
    .expect("render command succeeds");
    let svg = std::fs::read_to_string(&output).expect("render output exists");
    assert!(svg.starts_with("<svg"));
    assert!(svg.contains("data-note-addr"));
    std::fs::remove_file(output).expect("temporary render output is removable");
}

#[test]
fn preview_command_writes_small_single_system_svg() {
    let output =
        std::env::temp_dir().join(format!("acorde-cli-preview-{}.svg", std::process::id()));
    let args = |measures, measures_per_system| PreviewArgs {
        measures,
        width: 320.0,
        staff_size: 6.0,
        measures_per_system,
        title: false,
        interactive: false,
    };
    cmd_preview(&fixture("simple.musicxml"), &output, args(2, None))
        .expect("preview command succeeds");
    let svg = std::fs::read_to_string(&output).expect("preview output exists");
    assert!(svg.starts_with("<svg"));
    assert!(svg.contains("width=\"320.00\""));
    assert!(svg.contains("1 systems"));
    assert!(!svg.contains("data-note-addr"));
    cmd_preview(&fixture("simple.musicxml"), &output, args(2, Some(1)))
        .expect("wrapped preview succeeds");
    let error = cmd_preview(&fixture("simple.musicxml"), &output, args(0, None))
        .expect_err("zero measures must fail");
    assert!(error.contains("preview measures"));
    std::fs::remove_file(output).expect("temporary preview output is removable");
}

#[test]
fn convert_path_returns_export_loss_diagnostics() {
    let import = parse_report(&fixture("interchange_harm_analysis.mei"))
        .expect("MEI fixture report succeeds");
    let output = std::env::temp_dir().join(format!(
        "acorde-cli-convert-diagnostics-{}.musicxml",
        std::process::id()
    ));
    let diagnostics =
        write_score_with_report(&import.score, &output).expect("MusicXML conversion succeeds");
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "musicxml.export-unsupported-mei-harmony-type")
    );
    std::fs::remove_file(output).expect("temporary conversion output is removable");
}

#[test]
fn render_report_preserves_import_and_renderer_boundaries() {
    let output = std::env::temp_dir().join(format!(
        "acorde-cli-render-report-{}.svg",
        std::process::id()
    ));
    let report = render_report_summary(&fixture("simple.musicxml"), &output, 900.0, 24.0, 4, true)
        .expect("render report succeeds");
    assert_eq!(report.render_report_schema_version, 1);
    assert_eq!(report.input_format, "musicxml");
    assert_eq!(report.import_warning_count, 0);
    assert_eq!(report.import_error_count, 0);
    assert_eq!(report.import_loss_count, 0);
    assert!(report.import_diagnostics.is_empty());
    assert!(report.renderer_issues.is_empty());
    assert!(report.svg_byte_count > 0);
    assert!(report.svg_fingerprint.is_some());
    std::fs::remove_file(output).expect("temporary render report output is removable");
}

#[test]
fn render_report_fingerprint_is_stable_for_same_input_and_options() {
    let first_output = std::env::temp_dir().join(format!(
        "acorde-cli-render-report-fingerprint-first-{}.svg",
        std::process::id()
    ));
    let second_output = std::env::temp_dir().join(format!(
        "acorde-cli-render-report-fingerprint-second-{}.svg",
        std::process::id()
    ));
    let first = render_report_summary(
        &fixture("simple.musicxml"),
        &first_output,
        900.0,
        24.0,
        4,
        true,
    )
    .expect("first render report succeeds");
    let second = render_report_summary(
        &fixture("simple.musicxml"),
        &second_output,
        900.0,
        24.0,
        4,
        true,
    )
    .expect("second render report succeeds");
    assert_eq!(first.svg_byte_count, second.svg_byte_count);
    assert_eq!(first.svg_fingerprint, second.svg_fingerprint);
    std::fs::remove_file(first_output).expect("first temporary output is removable");
    std::fs::remove_file(second_output).expect("second temporary output is removable");
}

#[test]
fn render_report_retains_rejected_renderer_diagnostics() {
    let output = std::env::temp_dir().join(format!(
        "acorde-cli-render-report-rejected-{}.svg",
        std::process::id()
    ));
    let report = render_report_summary(
        &fixture("render_preflight_unsupported.musicxml"),
        &output,
        900.0,
        24.0,
        4,
        true,
    )
    .expect("diagnostic report succeeds even when rendering is rejected");
    assert!(!report.rendered);
    assert_eq!(report.svg_byte_count, 0);
    assert!(report.render_error.is_some());
    assert!(!report.renderer_issues.is_empty());
    assert!(!output.exists());
}

#[test]
fn render_report_covers_declared_local_input_formats() {
    let cases = [
        ("simple.musicxml", "musicxml"),
        ("sample.abc", "abc"),
        ("interchange_subset.mei", "mei"),
        ("interchange_subset.mscx", "mscx"),
        ("4_steps_in_31-et_on_c.mid", "midi"),
        ("chorale_excerpt.krn", "humdrum"),
        ("incipit_compact.pae", "pae"),
    ];
    for (index, (name, format)) in cases.iter().enumerate() {
        let output = std::env::temp_dir().join(format!(
            "acorde-cli-render-format-{}-{}.svg",
            std::process::id(),
            index
        ));
        let report = render_report_summary(&fixture(name), &output, 900.0, 24.0, 4, true)
            .unwrap_or_else(|error| panic!("{name} report failed: {error}"));
        assert_eq!(report.input_format, *format);
        assert!(report.rendered, "{name} should render: {report:?}");
        assert!(report.render_error.is_none());
        assert!(report.svg_byte_count > 0);
        std::fs::remove_file(output).expect("temporary format output is removable");
    }
}

#[test]
fn playback_compare_reports_tolerance_and_rejects_invalid_tolerance() {
    let score = parse_score(&fixture("simple.musicxml")).expect("fixture parses");
    let expected = playback_report_events(&score, Some(120), None, None, None)
        .expect("expected schedule succeeds");
    let mut actual = expected.clone();
    actual[0].time_secs += 0.01;
    let report =
        playback_comparison_report(&expected, &actual, 0.005, 0.005).expect("comparison succeeds");
    assert!(!report.within_tolerance);
    assert_eq!(report.matched_events, expected.len() - 1);
    assert!(playback_comparison_report(&expected, &actual, -0.001, 0.005).is_err());
}

#[test]
fn compatibility_report_records_tool_and_input_evidence() {
    let input = fixture("simple.musicxml");
    let report = build_compatibility_report(&input, &input)
        .expect("identical fixture compatibility report succeeds");
    assert_eq!(
        report.contract_version,
        COMPATIBILITY_REPORT_CONTRACT_VERSION
    );
    assert_eq!(report.tool_version, env!("CARGO_PKG_VERSION"));
    assert!(report.source_fingerprint.starts_with("fnv1a64-"));
    assert_eq!(report.source_fingerprint, report.candidate_fingerprint);
    assert!(report.semantic_equivalent);
}

#[test]
fn print_report_config_preserves_preset_and_publication_policies() {
    let config = build_print_config(&PrintReportOptions {
        preset: PrintPresetArg::LetterPart,
        part: Some(2),
        measures_per_system: 3,
        systems_per_page: Some(4),
        title_page: true,
        running_title: Some("Suite"),
        header_text: Some("Header"),
        footer_text: Some("Footer"),
        page_number_in_footer: true,
        show_part_names: false,
        fail_on_issues: false,
        scale: 1.1,
        first_system_measures: Some(2),
        system_height_policy: PrintSystemHeightPolicyArg::Fixed,
        final_page_policy: PrintFinalPagePolicyArg::Balance,
        notation_break_policy: PrintNotationBreakPolicyArg::KeepVoltaTogether,
        pickup_policy: PrintPickupPolicyArg::Preserve,
    })
    .expect("print config succeeds");
    assert_eq!(config.paper_size, acorde_layout::PaperSize::Letter);
    assert_eq!(
        config.part_layout,
        acorde_layout::PartLayoutPolicy::ExtractedPart { part_index: 2 }
    );
    assert_eq!(config.measures_per_system, 3);
    assert_eq!(config.systems_per_page, Some(4));
    assert_eq!(config.scale, 1.1);
    assert_eq!(config.first_system_measures, Some(2));
    assert_eq!(
        config.system_height_policy,
        acorde_layout::SystemHeightPolicy::Fixed
    );
    assert_eq!(
        config.final_page_policy,
        acorde_layout::FinalPagePolicy::Balance
    );
    assert_eq!(
        config.notation_break_policy,
        acorde_layout::NotationBreakPolicy::KeepVoltaTogether
    );
    assert_eq!(config.pickup_policy, acorde_layout::PickupPolicy::Preserve);
    assert!(config.publication.title_page);
    assert_eq!(config.publication.running_title.as_deref(), Some("Suite"));
    assert_eq!(config.publication.header_text.as_deref(), Some("Header"));
    assert_eq!(config.publication.footer_text.as_deref(), Some("Footer"));
    assert!(config.publication.page_number_in_footer);
    assert!(!config.publication.show_part_names);
}

#[test]
fn print_report_config_rejects_part_on_full_score_preset() {
    let error = build_print_config(&PrintReportOptions {
        preset: PrintPresetArg::A4Score,
        part: Some(0),
        measures_per_system: 4,
        systems_per_page: None,
        title_page: false,
        running_title: None,
        header_text: None,
        footer_text: None,
        page_number_in_footer: false,
        show_part_names: true,
        fail_on_issues: false,
        scale: 1.0,
        first_system_measures: None,
        system_height_policy: PrintSystemHeightPolicyArg::StaffAware,
        final_page_policy: PrintFinalPagePolicyArg::AllowSingleSystem,
        notation_break_policy: PrintNotationBreakPolicyArg::Preserve,
        pickup_policy: PrintPickupPolicyArg::Auto,
    })
    .expect_err("full score must reject part selection");
    assert!(error.contains("requires an extracted-part preset"));
}

#[test]
fn real_five_staff_score_paginates_without_truncating_measures() {
    let import = parse_report(&fixture("openscore_lieder_aloha_oe.mxl"))
        .expect("licensed MusicXML fixture imports");
    assert_eq!(import.error_count(), 0);
    let layout = acorde_layout::compute_print_layout(
        &import.score,
        &acorde_layout::PrintPreset::A4Score.config(),
    )
    .expect("five-staff A4 layout");
    assert_eq!(layout.pages.len(), 3);
    assert_eq!(
        layout
            .pages
            .iter()
            .map(|page| page.systems.len())
            .collect::<Vec<_>>(),
        vec![2, 2, 2]
    );
    assert!(
        layout
            .pages
            .iter()
            .flat_map(|page| &page.systems)
            .all(|system| {
                system.height_mm >= 104.0
                    && system.top_mm >= 16.0
                    && system.top_mm + system.height_mm <= 281.0
            })
    );
    assert_eq!(layout.pages[0].systems[0].measure_indices, vec![0, 1, 2, 3]);
    assert_eq!(layout.pages[2].systems[1].measure_indices.last(), Some(&22));
}

#[test]
fn analysis_benchmark_timing_requires_cpu_label_and_reports_host_metadata() {
    let cases: [acorde_analysis::BenchmarkCase<'_>; 0] = [];
    let report = acorde_analysis::run_benchmark_suite(&cases);
    assert!(measure_benchmark(&cases, &report, 1, None).is_err());
    assert!(measure_benchmark(&cases, &report, 0, Some("test CPU")).is_err());

    let timing =
        measure_benchmark(&cases, &report, 3, Some(" test CPU ")).expect("timing succeeds");
    assert_eq!(timing.repetitions, 3);
    assert_eq!(timing.cpu_label, "test CPU");
    assert_eq!(timing.host_os, std::env::consts::OS);
    assert_eq!(timing.host_arch, std::env::consts::ARCH);
    assert!(timing.min_us <= timing.median_us);
    assert!(timing.median_us <= timing.max_us);
}

#[test]
fn vertical_report_records_key_source_and_window_mode() {
    let input = fixture("chorale_excerpt.krn");
    let written = vertical_report(&input, false, false).expect("vertical analysis succeeds");
    assert_eq!(written["key_source"], "written");
    assert_eq!(written["arpeggiated_bars"], false);
    assert!(written["global_key"].is_null());
    assert!(!written["sonorities"].as_array().unwrap().is_empty());

    let inferred = vertical_report(&input, true, true).expect("inferred analysis succeeds");
    assert_eq!(inferred["key_source"], "aarden-essen-first-candidate");
    assert_eq!(inferred["arpeggiated_bars"], true);
    assert!(!inferred["global_key"].is_null());
    assert_eq!(inferred["score_fingerprint"], written["score_fingerprint"]);
    assert!(vertical_report(&input, true, false).is_ok());
    assert!(vertical_report(&input, false, true).is_ok());
}

#[test]
fn local_keys_report_covers_every_measure_for_both_methods() {
    let input = fixture("chorale_excerpt.krn");
    let score = parse_score(&input).unwrap();
    let measures = score.parts[0].staves[0].measures.len();
    let window = local_keys_report(&input, 1, LocalKeyMethod::Window).expect("window analysis");
    assert_eq!(window["method"], "window");
    assert_eq!(window["radius_measures"], 1);
    assert_eq!(window["local_keys"].as_array().unwrap().len(), measures);
    let path = local_keys_report(&input, 1, LocalKeyMethod::Path).expect("path analysis");
    assert_eq!(path["method"], "path");
    assert_eq!(
        path["radius_measures"],
        acorde_analysis::LOCAL_KEY_PATH_RADIUS_MEASURES
    );
    assert_eq!(path["local_keys"].as_array().unwrap().len(), measures);
    let regions = local_keys_report(&input, 1, LocalKeyMethod::Regions).expect("regions analysis");
    assert_eq!(regions["method"], "regions");
    assert_eq!(regions["radius_measures"], 0);
    assert_eq!(regions["local_keys"].as_array().unwrap().len(), measures);
}

#[test]
fn cli_reads_kern_and_pae_and_runs_remaining_analyses() {
    let kern = fixture("chorale_excerpt.krn");
    let kern = kern.to_str().unwrap();
    let pae = fixture("incipit_fields.pae");
    let pae = pae.to_str().unwrap();
    for args in [
        vec!["info", kern],
        vec!["info", pae],
        vec!["report", pae],
        vec!["analyze", kern, "--rank-tied-keys"],
        vec!["analyze", kern, "--aarden-essen-keys"],
        vec!["analyze", kern, "--coverage-keys"],
        vec!["segment-similarity", kern, kern, "--diatonic"],
        vec!["analyze-vertical", kern, "--infer-key"],
        vec!["analyze-cadences", kern],
        vec!["analyze-cadences", kern, "--infer-key"],
        vec!["analyze-cadences", kern, "--method", "phrase"],
        vec![
            "analyze-selection",
            kern,
            "--parts",
            "0",
            "--staves",
            "0:0",
            "--voices",
            "0,1",
            "--measures",
            "0-1",
            "--analyses",
            "summary,slices,set-classes,key,local-keys,roman,cadences,melody,voice-leading,features",
        ],
        vec!["analyze-selection", kern, "--chordify", "--measures", "1"],
        vec!["analyze-local-keys", kern, "--method", "path"],
        vec!["analyze-local-keys", kern],
        vec!["analyze-local-keys", kern, "--radius", "2"],
        vec!["realize-chord-symbol", "F#m7b5/E"],
        vec!["realize-figured-bass", "C3 A2:6 G2:7 C3", "--limit", "2"],
        vec![
            "realize-figured-bass",
            "A2 E2:7 A2",
            "--key",
            "a",
            "--mode",
            "minor",
            "--parts",
            "3",
            "--max-pitch",
            "G5",
            "--limit",
            "0",
            "--rule",
            "forbidParallelFifths=false",
            "--rule",
            "upperPartsMaxSemitoneSeparation=none",
            "--rule",
            "partMovementLimits=1:4,2:5",
        ],
        vec!["search-melody", kern, "--pattern", "* *:1", "--encodings"],
        vec![
            "search-melody",
            kern,
            "--pattern",
            "C:1 rest:1/2",
            "--rhythm",
        ],
        vec!["search-melody", kern, "--pattern", "*", "--names"],
        vec!["most-common-rhythms", kern],
        vec!["count-lengths", kern],
        vec!["count-pitches", kern, "--attribute", "name-with-octave"],
        vec!["count-pitches", kern, "--attribute", "step"],
        vec!["count-pitches", kern, "--attribute", "octave"],
        vec!["count-pitches", kern, "--attribute", "pitch-class"],
        vec!["count-pitches", kern, "--attribute", "midi"],
        vec!["similar-melodies", kern, kern, pae, "--method", "weighted"],
        vec!["similar-melodies", kern, pae, "--method", "no-rhythm"],
        vec!["similar-melodies", kern, pae, "--method", "only-rhythm"],
    ] {
        invoke(&args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
    }
    invoke(&["analyze-harmony", kern]).unwrap_or_else(|error| panic!("analyze-harmony: {error}"));
    // Without the learned models these report how to build with them.
    for args in [
        vec!["analyze-cadences", kern, "--method", "learned"],
        vec!["analyze-cadences", kern, "--method", "features"],
        vec!["analyze-selection", kern, "--analyses", "learned-cadences"],
    ] {
        let result = invoke(&args);
        if cfg!(feature = "learned-models") {
            assert!(result.is_ok(), "{args:?}: {result:?}");
        } else {
            let error = result.unwrap_err();
            assert!(error.contains("learned-models"), "{args:?}: {error}");
        }
    }
    for args in [
        vec!["realize-chord-symbol", "Bb"],
        vec!["realize-figured-bass", "C3:x"],
        vec![
            "realize-figured-bass",
            "C3",
            "--rule",
            "forbidParallelFifths=maybe",
        ],
        vec![
            "realize-figured-bass",
            "C3",
            "--rule",
            "partMovementLimits=1",
        ],
        vec!["realize-figured-bass", "C3", "--rule", "colour=1"],
        vec!["realize-figured-bass", "C3", "--mode", "lydian"],
        vec!["count-pitches", kern, "--attribute", "colour"],
        vec!["similar-melodies", kern, pae, "--method", "fuzzy"],
        vec!["search-melody", kern, "--pattern", "C:x"],
    ] {
        assert!(invoke(&args).is_err(), "{args:?}");
    }
    assert!(
        invoke(&[
            "analyze-cadences",
            kern,
            "--method",
            "phrase",
            "--infer-key"
        ])
        .unwrap_err()
        .contains("--infer-key")
    );
    #[cfg(feature = "learned-models")]
    assert!(
        invoke(&[
            "analyze-cadences",
            kern,
            "--method",
            "learned",
            "--infer-key"
        ])
        .unwrap_err()
        .contains("--infer-key")
    );
    for (flag, value, message) in [
        ("--staves", "0", "part:staff"),
        ("--staves", "x:0", "invalid part"),
        ("--staves", "0:x", "invalid staff"),
        ("--measures", "a-2", "invalid --measures"),
        ("--measures", "0-b", "invalid --measures"),
        ("--measures", "0-999", "not a range"),
    ] {
        let error = invoke(&["analyze-selection", kern, flag, value]).unwrap_err();
        assert!(error.contains(message), "{flag} {value}: {error}");
    }
    let chordified = std::env::temp_dir().join(format!(
        "acorde-cli-chordify-{}.musicxml",
        std::process::id()
    ));
    invoke(&[
        "chordify",
        kern,
        chordified.to_str().unwrap(),
        "--voices",
        "0",
    ])
    .unwrap();
    let reduced = parse_score(&chordified).unwrap();
    assert_eq!(reduced.parts.len(), 1);
    assert_eq!(reduced.parts[0].staves.len(), 2);
    let _ = std::fs::remove_file(&chordified);
    let unknown = std::env::temp_dir().join(format!(
        "acorde-cli-unknown-input-{}.txt",
        std::process::id()
    ));
    std::fs::write(&unknown, "not a score").unwrap();
    assert!(
        invoke(&["info", unknown.to_str().unwrap()])
            .unwrap_err()
            .contains("unsupported input format")
    );
    let _ = std::fs::remove_file(&unknown);
}

/// Each argument the CLI cannot honor fails before any output is written, with a reason.
#[test]
fn cli_rejects_arguments_it_cannot_honor_with_a_reason() {
    let directory = std::env::temp_dir().join(format!("acorde-cli-rejects-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = |name: &str| directory.join(name).to_string_lossy().into_owned();
    let simple = fixture("simple.musicxml");
    let simple = simple.to_str().unwrap();
    let sf2 = fixture("UprightPianoKW-small-20190703.sf2");
    let sf2 = sf2.to_str().unwrap();
    std::fs::write(path("invalid.json"), [0xff, 0xfe]).unwrap();
    std::fs::write(path("image.png"), b"not a png").unwrap();
    let (wav, mscx, json, invalid, image) = (
        path("out.wav"),
        path("out.mscx"),
        path("out.json"),
        path("invalid.json"),
        path("image.png"),
    );
    for (args, reason) in [
        (vec!["convert", simple, &json], "unsupported output format"),
        (
            vec![
                "print-report",
                simple,
                "--preset",
                "letter-score",
                "--part",
                "0",
            ],
            "--part requires an extracted-part preset",
        ),
        (
            vec![
                "print-report",
                simple,
                "--preset",
                "a4-score",
                "--part",
                "0",
            ],
            "--part requires an extracted-part preset",
        ),
        (
            vec!["print-report", simple, "--preset", "letter-part"],
            "--part is required for --preset letter-part",
        ),
        (
            vec!["audio-render", simple, sf2, &mscx],
            "audio output must use the .wav extension",
        ),
        (
            vec![
                "audio-render",
                simple,
                sf2,
                &wav,
                "--normalize-peak-dbfs=-60",
            ],
            "normalize peak must be between -48 and -0.1 dBFS",
        ),
        (
            vec!["audio-render", simple, sf2, &wav, "--normalize-peak-dbfs=0"],
            "normalize peak must be between -48 and -0.1 dBFS",
        ),
        (
            vec!["omr", &image, &mscx],
            "OMR output must use the .mscz extension",
        ),
        (
            vec!["omr-apply-report", &invalid, &mscx],
            "OMR output must use the .mscz extension",
        ),
        (
            vec!["playback-compare", &invalid, &invalid],
            "invalid UTF-8 in playback event JSON",
        ),
    ] {
        let error = invoke(&args).expect_err(&format!("{args:?} succeeds"));
        assert!(error.contains(reason), "{args:?}: {error}");
    }
    assert!(!directory.join("out.wav").exists() && !directory.join("out.mscx").exists());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn cli_reports_voice_leading_and_print_presets() {
    let motion = fixture("voice_leading_motion.musicxml");
    let motion = motion.to_str().unwrap();
    for args in [
        vec!["analyze-voice-leading", motion],
        vec!["print-report", motion, "--preset", "letter-score"],
        vec![
            "print-report",
            motion,
            "--preset",
            "letter-part",
            "--part",
            "0",
        ],
    ] {
        invoke(&args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
    }
}

/// Each analysis subcommand accepts its options and reports on a real score, and each
/// `--profile` name selects the profile of the same name.
#[test]
fn cli_runs_each_analysis_report_with_its_options() {
    use clap::ValueEnum;
    for arg in KeyProfileArg::value_variants() {
        let name = arg.to_possible_value().unwrap().get_name().to_string();
        let profile = acorde_analysis::KeyProfile::from(*arg);
        assert_eq!(
            serde_json::to_value(profile).unwrap(),
            serde_json::json!(name),
            "{name}"
        );
    }
    let motion = fixture("voice_leading_motion.musicxml");
    let motion = motion.to_str().unwrap();
    for args in [
        vec!["analyze-features", motion],
        vec!["analyze-set-classes", motion],
        vec!["analyze-key-profile", motion, "--profile", "bellman-budge"],
        vec!["analyze-key-profile", motion, "--window", "4"],
        vec![
            "analyze-key-profile",
            motion,
            "--window",
            "4",
            "--no-overlap",
        ],
        vec!["analyze-key-profile", motion, "--floating-radius", "1"],
    ] {
        invoke(&args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
    }
    // Non-overlapping windows need a window size.
    assert!(on_cli_stack(|| Cli::try_parse_from([
        "acorde",
        "analyze-key-profile",
        motion,
        "--no-overlap"
    ])
    .is_err()));
}

#[test]
fn cli_arranges_an_accordion_edition() {
    let directory =
        std::env::temp_dir().join(format!("acorde-cli-accordion-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let source = directory.join("melody.musicxml");
    let mut melody = acorde_core::Score::new("melody", 120, 4, 4, 0, 4);
    for measure in &mut melody.parts[0].staves[0].measures {
        measure.voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::E, 5),
            acorde_core::Duration::Whole,
        )];
    }
    std::fs::write(&source, acorde_io::serialize_musicxml(&melody).unwrap()).unwrap();
    let request = directory.join("request.json");
    std::fs::write(
        &request,
        r#"{"pattern":"alternating-bass","bass_buttons":72,"register":"master",
            "selection":{"bass_mode":"standard-bass","chords":[
              {"measure_index":0,"offset_beats":0,"chord":{"root":"C","kind":"major"}}]}}"#,
    )
    .unwrap();
    let output = directory.join("edition.musicxml");
    let args = [
        "accordion-edition",
        source.to_str().unwrap(),
        request.to_str().unwrap(),
        output.to_str().unwrap(),
    ];
    invoke(&args).unwrap();
    let edition = parse_score(&output).unwrap();
    assert_eq!(edition.parts[0].staves.len(), 2);
    let solo = directory.join("solo.musicxml");
    let solo_args = [
        "accordion-solo",
        source.to_str().unwrap(),
        solo.to_str().unwrap(),
    ];
    invoke(&solo_args).unwrap();
    assert_eq!(parse_score(&solo).unwrap().parts[0].staves.len(), 2);
    let unknown = [&solo_args[..], &["--level", "expert"]].concat();
    assert!(invoke(&unknown).unwrap_err().contains("unknown level"));
    std::fs::write(&request, "{").unwrap();
    assert!(
        invoke(&args)
            .unwrap_err()
            .contains("invalid accordion edition request")
    );
    std::fs::write(
        &request,
        r#"{"pattern":"alternating-bass","bass_buttons":100,
            "selection":{"bass_mode":"standard-bass","chords":[]}}"#,
    )
    .unwrap();
    assert!(
        invoke(&args)
            .unwrap_err()
            .contains("unknown-instrument-size")
    );
    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn cli_engraves_rhythm_and_arranges_performer_editions() {
    let directory =
        std::env::temp_dir().join(format!("acorde-cli-editions-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let editions = fixture("arrangement/editions");
    let source = editions.join("lantern-16.musicxml");
    let source_score = parse_score(&source).unwrap();
    for (request, parts) in [("solo.json", 1), ("duet.json", 2)] {
        let output = directory.join(request.replace(".json", ".musicxml"));
        invoke(&[
            "performer-edition",
            source.to_str().unwrap(),
            editions.join(request).to_str().unwrap(),
            output.to_str().unwrap(),
        ])
        .unwrap_or_else(|error| panic!("{request}: {error}"));
        assert_eq!(parse_score(&output).unwrap().parts.len(), parts);
    }
    let bad_request = directory.join("bad.json");
    std::fs::write(&bad_request, "{").unwrap();
    assert!(
        invoke(&[
            "performer-edition",
            source.to_str().unwrap(),
            bad_request.to_str().unwrap(),
            directory.join("bad.musicxml").to_str().unwrap(),
        ])
        .unwrap_err()
        .contains("invalid performer edition request")
    );

    for three_two in [false, true] {
        let output = directory.join(format!("engraved-{three_two}.musicxml"));
        let mut args = vec![
            "engrave-rhythm",
            source.to_str().unwrap(),
            output.to_str().unwrap(),
        ];
        if three_two {
            args.push("--three-two");
        }
        invoke(&args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
        let engraved = parse_score(&output).unwrap();
        assert_eq!(engraved.parts.len(), source_score.parts.len());
    }
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn cli_read_commands_report_real_scores_and_preflight_failures() {
    let input = fixture("simple.musicxml");
    let input = input.to_str().unwrap();
    for args in [
        vec!["info", input],
        vec!["validate", input],
        vec!["report", input],
        vec!["preflight", input],
        vec!["analyze", input],
        vec!["playback-report", input],
        vec!["fingering-report", input],
        vec!["tab-performance-report", input],
        vec!["print-report", input],
        vec!["compatibility-report", input, input],
    ] {
        invoke(&args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
    }
    let unsupported = fixture("render_preflight_unsupported.musicxml");
    assert!(
        invoke(&[
            "preflight",
            unsupported.to_str().unwrap(),
            "--fail-on-issues",
        ])
        .unwrap_err()
        .contains("issue")
    );
}

#[test]
fn audio_render_can_opt_in_to_realized_turns() {
    use acorde_core::{Articulation, Duration, Note, Pitch, Step};

    let directory =
        std::env::temp_dir().join(format!("acorde-cli-turn-audio-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("turn.musicxml");
    let output = directory.join("turn.wav");
    let soundfont = fixture("UprightPianoKW-small-20190703.sf2");
    let mut score = Score::new("Turn", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.articulations.push(Articulation::Turn);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    std::fs::write(&input, acorde_io::serialize_musicxml(&score).unwrap()).unwrap();
    let args = [
        "audio-render",
        input.to_str().unwrap(),
        soundfont.to_str().unwrap(),
        output.to_str().unwrap(),
        "--full-sf2",
        "--sample-rate",
        "16000",
        "--channels",
        "1",
    ];
    assert!(
        invoke(&args)
            .unwrap_err()
            .contains("unrealized note expression")
    );
    invoke(&[&args[..], &["--realize-ornaments"]].concat()).unwrap();
    assert!(std::fs::metadata(&output).unwrap().len() > 44);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn cli_write_commands_produce_reparsable_outputs_and_diagnostics() {
    let directory = std::env::temp_dir().join(format!(
        "acorde-cli-coverage-{}-{}",
        std::process::id(),
        "write"
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let input = fixture("simple.musicxml");
    let source = input.to_str().unwrap();
    for extension in ["musicxml", "mid", "abc", "mei", "mscx", "mscz"] {
        let output = directory.join(format!("converted.{extension}"));
        invoke(&["convert", source, output.to_str().unwrap()]).unwrap();
        assert!(parse_score(&output).is_ok(), "{extension} output reparses");
    }

    let svg = directory.join("render.svg");
    invoke(&["render", source, svg.to_str().unwrap()]).unwrap();
    assert!(std::fs::read_to_string(&svg).unwrap().contains("<svg"));
    let report_svg = directory.join("render-report.svg");
    invoke(&["render-report", source, report_svg.to_str().unwrap()]).unwrap();
    assert!(report_svg.exists());

    for (command, extension) in [
        ("extract", "musicxml"),
        ("transpose", "musicxml"),
        ("normalize", "mscx"),
        ("export-report", "mei"),
        ("auto-tab", "musicxml"),
        ("auto-tab-report", "musicxml"),
    ] {
        let output = directory.join(format!("{command}.{extension}"));
        let args: Vec<&str> = match command {
            "extract" => vec![command, source, output.to_str().unwrap(), "--part", "0"],
            "transpose" => vec![
                command,
                source,
                output.to_str().unwrap(),
                "--semitones",
                "2",
            ],
            _ => vec![command, source, output.to_str().unwrap()],
        };
        invoke(&args).unwrap_or_else(|error| panic!("{command}: {error}"));
        assert!(parse_score(&output).is_ok(), "{command} output reparses");
    }

    let playback =
        playback_report_events(&parse_score(&input).unwrap(), None, None, None, None).unwrap();
    let events = directory.join("events.json");
    std::fs::write(&events, serde_json::to_vec(&playback).unwrap()).unwrap();
    invoke(&[
        "playback-compare",
        events.to_str().unwrap(),
        events.to_str().unwrap(),
        "--fail-on-mismatch",
    ])
    .unwrap();

    let tab_input = fixture("external_tab.musicxml");
    let tab_output = directory.join("tab-position.musicxml");
    invoke(&[
        "tab-position",
        tab_input.to_str().unwrap(),
        tab_output.to_str().unwrap(),
        "--part",
        "0",
        "--measure",
        "0",
        "--note",
        "0",
        "--string",
        "1",
        "--fret",
        "3",
    ])
    .unwrap();
    assert!(parse_score(&tab_output).is_ok());

    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn export_reports_reopen_each_format_and_auto_tab_handles_real_tablature() {
    let directory =
        std::env::temp_dir().join(format!("acorde-cli-export-formats-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = fixture("simple.musicxml");
    for extension in ["musicxml", "mid", "abc", "mei", "mscx", "mscz"] {
        let output = directory.join(format!("report.{extension}"));
        invoke(&[
            "export-report",
            input.to_str().unwrap(),
            output.to_str().unwrap(),
        ])
        .unwrap_or_else(|error| panic!("{extension}: {error}"));
        assert!(parse_score(&output).is_ok(), "{extension} must reopen");
    }
    let unsupported = directory.join("report.invalid");
    assert!(
        invoke(&[
            "export-report",
            input.to_str().unwrap(),
            unsupported.to_str().unwrap()
        ])
        .is_err()
    );
    assert!(!unsupported.exists());

    let tab = fixture("external_tab.musicxml");
    let output = directory.join("auto-tab.musicxml");
    invoke(&[
        "auto-tab-report",
        tab.to_str().unwrap(),
        output.to_str().unwrap(),
    ])
    .unwrap();
    let score = parse_score(&output).unwrap();
    assert!(
        score
            .parts
            .iter()
            .flat_map(|part| &part.staves)
            .any(|staff| {
                staff.tablature.is_some()
                    && staff
                        .measures
                        .iter()
                        .flat_map(|measure| &measure.voices)
                        .flatten()
                        .any(|note| note.tab_position.is_some() || !note.tab_positions.is_empty())
            })
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn tablature_cli_requires_a_valid_position_and_can_clear_one() {
    let directory =
        std::env::temp_dir().join(format!("acorde-cli-tab-clear-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = fixture("external_tab.musicxml");
    let output = directory.join("cleared.musicxml");
    let source = input.to_str().unwrap();
    let target = output.to_str().unwrap();
    assert!(
        invoke(&[
            "tab-position",
            source,
            target,
            "--part",
            "0",
            "--measure",
            "0",
            "--note",
            "0",
            "--string",
            "0",
            "--fret",
            "3"
        ])
        .unwrap_err()
        .contains("one-based")
    );
    assert!(
        invoke(&[
            "tab-position",
            source,
            target,
            "--part",
            "0",
            "--measure",
            "0",
            "--note",
            "0",
            "--string",
            "1"
        ])
        .unwrap_err()
        .contains("--fret")
    );
    assert!(!output.exists());
    invoke(&[
        "tab-position",
        source,
        target,
        "--part",
        "0",
        "--measure",
        "0",
        "--note",
        "0",
        "--clear",
    ])
    .unwrap();
    let score = parse_score(&output).unwrap();
    let note = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert!(note.tab_position.is_none());
    assert!(note.tab_positions.is_empty());
    assert!(matches!(
        parse_fingering_policy("lowest"),
        Ok(FingeringSelectionPolicy::LowestNumber)
    ));
    assert!(matches!(
        parse_fingering_policy("highest"),
        Ok(FingeringSelectionPolicy::HighestNumber)
    ));
    assert!(parse_fingering_policy("unknown").is_err());
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn cli_benchmark_checks_pinned_corpus_and_timing_metadata() {
    let directory = std::env::temp_dir().join(format!(
        "acorde-cli-coverage-{}-benchmark",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(
        fixture("simple.musicxml"),
        directory.join("simple.musicxml"),
    )
    .unwrap();
    let manifest = BenchmarkManifest {
        schema_version: 1,
        corpus_id: "coverage-fixture".into(),
        corpus_version: "1".into(),
        license: "self-authored".into(),
        cases: vec![BenchmarkManifestCase {
            name: "simple".into(),
            input: PathBuf::from("simple.musicxml"),
            coverage: vec!["plain-notation".into()],
            provenance: "checked-in fixture".into(),
            expected: acorde_analysis::BenchmarkExpectation::default(),
        }],
    };
    let expected = benchmark_fingerprint(&manifest, &directory).unwrap();
    let path = directory.join("benchmark.json");
    std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    invoke(&[
        "benchmark",
        path.to_str().unwrap(),
        "--expected-fingerprint",
        &expected,
        "--timing-repetitions",
        "2",
        "--cpu-label",
        "CI CPU",
    ])
    .unwrap();
    assert!(
        invoke(&[
            "benchmark",
            path.to_str().unwrap(),
            "--expected-fingerprint",
            "fnv1a64-stale",
        ])
        .unwrap_err()
        .contains("fingerprint mismatch")
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn cli_omr_subcommands_share_a_reviewed_image_and_reference() {
    let directory =
        std::env::temp_dir().join(format!("acorde-cli-coverage-{}-omr", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("score.png");
    let expected = directory.join("score.mscz");
    let report = directory.join("recognition.json");
    write_synthetic_omr_png(&input);
    invoke(&[
        "omr",
        input.to_str().unwrap(),
        expected.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
    ])
    .unwrap();
    assert!(parse_score(&expected).is_ok());
    invoke(&[
        "omr-evaluate",
        input.to_str().unwrap(),
        expected.to_str().unwrap(),
    ])
    .unwrap();
    let provider = directory.join("provider.json");
    let recognized = acorde_omr::recognize_png(
        &std::fs::read(&input).unwrap(),
        &acorde_omr::RecognitionConfig::default(),
    )
    .unwrap();
    std::fs::write(&provider, serde_json::to_vec(&recognized).unwrap()).unwrap();
    let applied = directory.join("applied.mscz");
    invoke(&[
        "omr-apply-report",
        provider.to_str().unwrap(),
        applied.to_str().unwrap(),
    ])
    .unwrap();
    assert!(parse_score(&applied).is_ok());
    std::fs::remove_dir_all(directory).unwrap();
}

/// Conversion prints each import and export diagnostic, the fingering report runs under
/// each policy, and a performer edition the source cannot voice names the code and bar.
#[test]
fn cli_reports_conversion_losses_fingerings_and_edition_refusals() {
    let dir = std::env::temp_dir().join(format!("acorde-cli-reports-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rich = fixture("fragment_rich.musicxml");
    let rich = rich.to_str().unwrap();
    let midi = dir.join("rich.mid");
    invoke(&["convert", rich, midi.to_str().unwrap()]).unwrap();
    assert!(!parse_score(&midi).unwrap().parts.is_empty());
    let import = parse_report(Path::new(rich)).unwrap();
    let export = acorde_io::serialize_midi_with_report(&import.score).unwrap();
    assert!(
        !export.diagnostics.is_empty(),
        "MIDI export reports what it drops, so convert prints it"
    );
    for policy in ["source-order", "lowest", "highest"] {
        invoke(&["fingering-report", rich, "--policy", policy]).unwrap();
    }
    // Alternative fingerings are reported with the one each policy selects; a single
    // fingering is its own only candidate, and notes without one are left out.
    let mut fingered = acorde_core::Score::new("fingerings", 120, 4, 4, 0, 1);
    let mut alternatives = acorde_core::Note::new(
        acorde_core::Pitch::from_midi(64, false),
        acorde_core::Duration::Quarter,
    );
    alternatives.fingerings = vec![3, 1, 4];
    let mut single = alternatives.clone();
    single.fingerings.clear();
    single.fingering = Some(2);
    let mut plain = single.clone();
    plain.fingering = None;
    fingered.parts[0].staves[0].measures[0].voices[0] = vec![plain, alternatives, single];
    for (policy, selected) in [
        (FingeringSelectionPolicy::SourceOrder, Some(3)),
        (FingeringSelectionPolicy::LowestNumber, Some(1)),
        (FingeringSelectionPolicy::HighestNumber, Some(4)),
    ] {
        let entries = fingering_report_entries(&fingered, policy);
        let summary: Vec<_> = entries
            .iter()
            .map(|e| (e.note, e.candidates.clone(), e.selected))
            .collect();
        assert_eq!(
            summary,
            [(1, vec![3, 1, 4], selected), (2, vec![2], Some(2))],
            "{policy:?}"
        );
    }
    assert!(
        invoke(&["fingering-report", rich, "--policy", "middle"])
            .unwrap_err()
            .contains("unknown fingering policy 'middle'")
    );

    let editions = fixture("arrangement/editions");
    let mut request: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(editions.join("duet.json")).unwrap())
            .unwrap();
    request["edition"]["partner_measures"] = serde_json::json!([9]);
    let request_path = dir.join("duet.json");
    std::fs::write(&request_path, request.to_string()).unwrap();
    let error = invoke(&[
        "performer-edition",
        editions.join("lantern-16.musicxml").to_str().unwrap(),
        request_path.to_str().unwrap(),
        dir.join("duet.musicxml").to_str().unwrap(),
    ])
    .unwrap_err();
    assert!(error.starts_with("tie-handoff at measure 10: "), "{error}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The `--fail-on-*` switches turn a report that found something into a command failure
/// that says how much it found, and pass when there is nothing to report.
#[test]
fn cli_report_gates_fail_with_the_count_they_found() {
    let dir = std::env::temp_dir().join(format!("acorde-cli-gates-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let simple = fixture("simple.musicxml");
    let simple = simple.to_str().unwrap();
    let other = fixture("voice_leading_motion.musicxml");
    let other = other.to_str().unwrap();

    let error = invoke(&["tab-performance-report", simple, "--fail-on-diagnostics"]).unwrap_err();
    assert!(
        error.starts_with("tablature performance report found "),
        "{error}"
    );
    invoke(&["tab-performance-report", simple]).unwrap();

    let events = |name: &str, path: &str| {
        let score = parse_score(Path::new(path)).unwrap();
        let file = dir.join(name);
        std::fs::write(
            &file,
            serde_json::to_string(&acorde_core::to_playback_events(
                &score,
                &Default::default(),
            ))
            .unwrap(),
        )
        .unwrap();
        file
    };
    let expected = events("expected.json", simple);
    let actual = events("actual.json", other);
    let (expected, actual) = (expected.to_str().unwrap(), actual.to_str().unwrap());
    invoke(&["playback-compare", expected, expected, "--fail-on-mismatch"]).unwrap();
    let error = invoke(&["playback-compare", expected, actual, "--fail-on-mismatch"]).unwrap_err();
    assert!(error.ends_with("mismatch(es)"), "{error}");

    invoke(&[
        "compatibility-report",
        simple,
        simple,
        "--fail-on-differences",
    ])
    .unwrap();
    let error = invoke(&[
        "compatibility-report",
        simple,
        other,
        "--fail-on-differences",
    ])
    .unwrap_err();
    assert!(error.contains("semantic difference(s)"), "{error}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn omr_draft_writes_the_pages_it_was_given() {
    let stem = format!("acorde-cli-omr-draft-{}", std::process::id());
    let input = std::env::temp_dir().join(format!("{stem}.png"));
    let output = std::env::temp_dir().join(format!("{stem}.mscz"));
    let report = std::env::temp_dir().join(format!("{stem}.json"));
    write_synthetic_omr_png(&input);
    cmd_omr_draft(&input, std::slice::from_ref(&input), &output, Some(&report))
        .expect("draft is written");
    acorde_io::parse_mscz(&std::fs::read(&output).expect("MSCZ exists")).expect("draft reparses");
    let report_json = std::fs::read_to_string(&report).expect("report exists");
    assert!(report_json.contains("\"pages\": 2"));
    std::fs::remove_file(input).expect("temporary PNG is removable");
    std::fs::remove_file(output).expect("temporary MSCZ is removable");
    std::fs::remove_file(report).expect("temporary report is removable");
}

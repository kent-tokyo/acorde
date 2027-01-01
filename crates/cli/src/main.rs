use acorde_core::{
    Command, FingeringSelectionPolicy, PlaybackOptions, Score, ScoreEngine, SetTabPositionCmd,
    TabPosition,
};
use acorde_io::{Diagnostic, DiagnosticSeverity, ImportReport};
use clap::{Parser, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;

mod mcp;

mod args;
use args::*;
mod render_commands;
use render_commands::*;
mod analyze_commands;
use analyze_commands::*;
mod music21_commands;
use music21_commands::*;
mod benchmark;
use benchmark::*;
mod convert_commands;
use convert_commands::*;
mod omr_commands;
use omr_commands::*;
mod inspect_commands;
use inspect_commands::*;
mod playback_commands;
use playback_commands::*;
mod report_commands;
use report_commands::*;

const MAX_PLAYBACK_JSON_BYTES: usize = 64 * 1024 * 1024;
const MAX_OMR_REPORT_BYTES: usize = 64 * 1024 * 1024;
const RENDER_REPORT_SCHEMA_VERSION: u32 = 1;
const PRINT_REPORT_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, ValueEnum)]
enum PrintPresetArg {
    /// A4 full score.
    A4Score,
    /// US Letter full score.
    LetterScore,
    /// A4 extracted part; combine with --part.
    A4Part,
    /// US Letter extracted part; combine with --part.
    LetterPart,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum PrintFinalPagePolicyArg {
    /// Keep the configured page capacity.
    AllowSingleSystem,
    /// Redistribute automatic systems across pages.
    Balance,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum PrintSystemHeightPolicyArg {
    /// Reserve clearance for all visible staves.
    StaffAware,
    /// Use the preset system height exactly.
    Fixed,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum PrintNotationBreakPolicyArg {
    /// Preserve ordinary automatic breaks.
    Preserve,
    /// Keep volta endings together when they fit.
    KeepVoltaTogether,
    /// Keep repeat sections together on one page when they fit.
    KeepRepeatsTogether,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum PrintPickupPolicyArg {
    /// Use the default automatic pickup detection.
    Auto,
    /// Do not infer a pickup measure.
    Preserve,
    /// Detect and isolate a partial first measure.
    DetectFirstMeasure,
}

struct PrintReportOptions<'a> {
    preset: PrintPresetArg,
    part: Option<usize>,
    measures_per_system: usize,
    systems_per_page: Option<usize>,
    title_page: bool,
    running_title: Option<&'a str>,
    header_text: Option<&'a str>,
    footer_text: Option<&'a str>,
    page_number_in_footer: bool,
    show_part_names: bool,
    fail_on_issues: bool,
    scale: f32,
    first_system_measures: Option<usize>,
    system_height_policy: PrintSystemHeightPolicyArg,
    final_page_policy: PrintFinalPagePolicyArg,
    notation_break_policy: PrintNotationBreakPolicyArg,
    pickup_policy: PrintPickupPolicyArg,
}

#[derive(Debug, Serialize)]
struct PrintReportSummary {
    print_report_schema_version: u32,
    import_report_schema_version: u32,
    score_schema_version: u32,
    input_format: String,
    input_path: String,
    import_warning_count: usize,
    import_error_count: usize,
    import_loss_count: usize,
    import_diagnostics: Vec<acorde_io::Diagnostic>,
    renderer_issues: Vec<acorde_render_svg::RenderPreflightIssue>,
    layout: acorde_layout::PrintLayoutResult,
}

fn main() {
    let worker = std::thread::Builder::new()
        .name("acorde".into())
        .stack_size(CLI_STACK_BYTES)
        .spawn(|| {
            let cli = Cli::parse();
            run(&cli)
        });
    let outcome = match worker {
        Ok(handle) => handle
            .join()
            .unwrap_or_else(|_| Err("internal error: the CLI thread panicked".into())),
        Err(e) => Err(format!("cannot start the CLI thread: {e}")),
    };
    if let Err(e) = outcome {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(cli: &Cli) -> Result<(), String> {
    match &cli.command {
        Commands::Convert { input, output } => cmd_convert(input, output),
        Commands::PerformanceMidi {
            input,
            output,
            authored_ornaments,
        } => cmd_performance_midi(input, output, *authored_ornaments),
        Commands::Omr {
            input,
            output,
            draft: true,
            next_page,
            report,
            ..
        } => cmd_omr_draft(input, next_page, output, report.as_deref()),
        Commands::Omr {
            input,
            output,
            draft: false,
            next_page: _,
            minimum_confidence,
            darkness_threshold,
            minimum_staff_line_coverage,
            beats_per_measure,
            beat_unit,
            report,
        } => cmd_omr(
            input,
            output,
            *minimum_confidence,
            acorde_omr::RecognitionConfig {
                time_signature: acorde_core::TimeSignature {
                    numerator: *beats_per_measure,
                    denominator: *beat_unit,
                },
                darkness_threshold: *darkness_threshold,
                minimum_staff_line_coverage: *minimum_staff_line_coverage,
                ..acorde_omr::RecognitionConfig::default()
            },
            report.as_deref(),
        ),
        Commands::OmrEvaluate {
            input,
            expected,
            minimum_confidence,
            darkness_threshold,
            minimum_staff_line_coverage,
            beats_per_measure,
            beat_unit,
            report,
        } => cmd_omr_evaluate(
            input,
            expected,
            *minimum_confidence,
            acorde_omr::RecognitionConfig {
                time_signature: acorde_core::TimeSignature {
                    numerator: *beats_per_measure,
                    denominator: *beat_unit,
                },
                darkness_threshold: *darkness_threshold,
                minimum_staff_line_coverage: *minimum_staff_line_coverage,
                ..acorde_omr::RecognitionConfig::default()
            },
            report.as_deref(),
        ),
        Commands::OmrApplyReport {
            input,
            output,
            minimum_confidence,
            report,
        } => cmd_omr_apply_report(input, output, *minimum_confidence, report.as_deref()),
        Commands::Render {
            input,
            output,
            width,
            staff_size,
            measures_per_system,
            no_interactive,
            auto_beams,
        } => cmd_render(
            input,
            output,
            *width,
            *staff_size,
            *measures_per_system,
            !*no_interactive,
            *auto_beams,
        ),
        Commands::Preview {
            input,
            output,
            measures,
            width,
            staff_size,
            measures_per_system,
            title,
            interactive,
        } => cmd_preview(
            input,
            output,
            PreviewArgs {
                measures: *measures,
                width: *width,
                staff_size: *staff_size,
                measures_per_system: *measures_per_system,
                title: *title,
                interactive: *interactive,
            },
        ),
        Commands::RenderReport {
            input,
            output,
            width,
            staff_size,
            measures_per_system,
            no_interactive,
            fail_on_issues,
        } => cmd_render_report(
            input,
            output,
            *width,
            *staff_size,
            *measures_per_system,
            !*no_interactive,
            *fail_on_issues,
        ),
        Commands::PrintReport {
            input,
            preset,
            part,
            measures_per_system,
            systems_per_page,
            title_page,
            running_title,
            header_text,
            footer_text,
            page_number_in_footer,
            no_part_names,
            fail_on_issues,
            scale,
            first_system_measures,
            system_height_policy,
            final_page_policy,
            notation_break_policy,
            pickup_policy,
        } => cmd_print_report(
            input,
            PrintReportOptions {
                preset: *preset,
                part: *part,
                measures_per_system: *measures_per_system,
                systems_per_page: *systems_per_page,
                title_page: *title_page,
                running_title: running_title.as_deref(),
                header_text: header_text.as_deref(),
                footer_text: footer_text.as_deref(),
                page_number_in_footer: *page_number_in_footer,
                show_part_names: !*no_part_names,
                fail_on_issues: *fail_on_issues,
                scale: *scale,
                first_system_measures: *first_system_measures,
                system_height_policy: *system_height_policy,
                final_page_policy: *final_page_policy,
                notation_break_policy: *notation_break_policy,
                pickup_policy: *pickup_policy,
            },
        ),
        Commands::Info { input } => cmd_info(input),
        Commands::Validate { input, strict } => cmd_validate(input, *strict),
        Commands::Report { input } => cmd_report(input),
        Commands::Preflight {
            input,
            fail_on_issues,
        } => cmd_preflight(input, *fail_on_issues),
        Commands::Analyze {
            input,
            rank_tied_keys,
            aarden_essen_keys,
            coverage_keys,
        } => cmd_analyze(input, *rank_tied_keys, *aarden_essen_keys, *coverage_keys),
        Commands::AnalyzeVertical {
            input,
            infer_key,
            arpeggiated_bars,
        } => cmd_analyze_vertical(input, *infer_key, *arpeggiated_bars),
        Commands::AnalyzeCadences {
            input,
            infer_key,
            method,
        } => match method {
            CadenceMethod::Vertical => cmd_analyze_cadences(input, *infer_key),
            CadenceMethod::Phrase => cmd_analyze_phrase_cadences(input, *infer_key),
            #[cfg(feature = "learned-models")]
            CadenceMethod::Learned => {
                if *infer_key {
                    return Err("--infer-key applies only to --method vertical".into());
                }
                let score = parse_score(input)?;
                let report = serde_json::json!({
                    "schema_version": 1,
                    "score_fingerprint": acorde_analysis::score_fingerprint(&score),
                    "method": "learned",
                    "key_source": "bellman-budge-local-key-regions",
                    "threshold": acorde_analysis::LEARNED_CADENCE_THRESHOLD,
                    "learned_cadences": acorde_analysis::analyze_learned_cadences(&score),
                });
                let json = serde_json::to_string_pretty(&report)
                    .map_err(|error| format!("cadence analysis serialization failed: {error}"))?;
                println!("{json}");
                Ok(())
            }
            #[cfg(feature = "learned-models")]
            CadenceMethod::Features => {
                let score = parse_score(input)?;
                for (measure, beat, offset, features) in
                    acorde_analysis::cadence_candidate_features(&score)
                {
                    let probabilities = acorde_analysis::learned_cadence_probabilities(&features);
                    println!(
                        "{}",
                        serde_json::json!({"measure": measure, "beat": beat, "offset": offset, "features": features, "probabilities": probabilities})
                    );
                }
                Ok(())
            }
            #[cfg(not(feature = "learned-models"))]
            CadenceMethod::Learned | CadenceMethod::Features => Err(NO_LEARNED_MODELS.into()),
        },
        Commands::AnalyzeVoiceLeading { input } => cmd_analyze_voice_leading(input),
        Commands::AnalyzeSetClasses { input } => cmd_analyze_set_classes(input),
        Commands::AnalyzeFeatures { input } => cmd_analyze_features(input),
        Commands::AnalyzeSelection {
            input,
            selection,
            chordify,
            analyses,
        } => cmd_analyze_selection(input, selection, *chordify, analyses),
        Commands::Chordify {
            input,
            output,
            selection,
        } => {
            let score = parse_score(input)?;
            let selected = selection.select(&score)?;
            write_score(&acorde_analysis::chordify_score(&selected), output)?;
            eprintln!("wrote '{}'", output.display());
            Ok(())
        }
        Commands::AnalyzeRoman {
            input,
            key,
            local,
            secondary,
        } => cmd_analyze_roman(input, key.as_deref(), *local, *secondary),
        Commands::AnalyzeMelody { input } => cmd_analyze_melody(input),
        Commands::ReadRomantext { input, rntxt } => cmd_read_romantext(input, *rntxt),
        Commands::ReadDcmlHarmonies { input } => cmd_read_dcml_harmonies(input),
        Commands::SearchMelody {
            input,
            pattern,
            rhythm,
            names,
            part,
            staff,
            encodings,
        } => cmd_search_melody(input, pattern, *rhythm, *names, *part, *staff, *encodings),
        Commands::SegmentSimilarity {
            inputs,
            diatonic,
            length,
            overlap,
            minimum_length,
            threshold,
        } => cmd_segment_similarity(
            inputs,
            *diatonic,
            *length,
            *overlap,
            *minimum_length,
            *threshold,
        ),
        Commands::CountPitches { input, attribute } => cmd_count_pitches(input, attribute),
        Commands::CountLengths { input, part, staff } => cmd_count_lengths(input, *part, *staff),
        Commands::MostCommonRhythms { input, part, staff } => {
            cmd_most_common_rhythms(input, *part, *staff)
        }
        Commands::SimilarMelodies {
            query,
            candidates,
            method,
            part,
            staff,
        } => cmd_similar_melodies(query, candidates, method, *part, *staff),
        Commands::RealizeRoman { figure, key } => cmd_realize_roman(figure, key),
        Commands::RealizeChordSymbol { figure } => cmd_realize_chord_symbol(figure),
        Commands::RealizeFiguredBass {
            line,
            key,
            mode,
            parts,
            max_pitch,
            limit,
            rules,
        } => cmd_realize_figured_bass(line, key, mode, *parts, max_pitch, *limit, rules),
        Commands::Scale {
            kind,
            tonic,
            min,
            max,
            direction,
        } => cmd_scale(
            kind,
            tonic,
            min.as_deref(),
            max.as_deref(),
            direction.as_deref(),
        ),
        Commands::DeriveScale { kind, pitches } => cmd_derive_scale(kind, pitches),
        Commands::AnalyzeKeyProfile {
            input,
            profile,
            window,
            no_overlap,
            floating_radius,
        } => cmd_analyze_key_profile(input, *profile, *window, *no_overlap, *floating_radius),
        Commands::AnalyzeLocalKeys {
            input,
            radius,
            method,
        } => cmd_analyze_local_keys(input, *radius, *method),
        Commands::AnalyzeHarmony {
            input,
            features_out,
        } => cmd_analyze_harmony(input, features_out.as_deref()),
        Commands::Benchmark {
            manifest,
            fail_on_mismatch,
            expected_fingerprint,
            timing_repetitions,
            cpu_label,
        } => cmd_benchmark(
            manifest,
            *fail_on_mismatch,
            expected_fingerprint.as_deref(),
            *timing_repetitions,
            cpu_label.as_deref(),
        ),
        Commands::EngraveRhythm {
            input,
            output,
            three_two,
        } => {
            let score = parse_score(input)?;
            let grouping = if *three_two { [3, 2] } else { [2, 3] };
            let engraved = acorde_core::model::rhythm_engraving::engrave_rhythm(&score, grouping)
                .map_err(|e| e.to_string())?;
            write_score(&engraved, output)
        }
        Commands::PerformerEdition {
            input,
            request,
            output,
        } => cmd_performer_edition(input, request, output),
        Commands::AccordionEdition {
            input,
            request,
            output,
        } => cmd_accordion_edition(input, request, output),
        Commands::AccordionSolo {
            input,
            output,
            level,
            bass,
            fingering,
        } => cmd_accordion_solo(input, output, level, *bass, *fingering),
        Commands::Extract {
            input,
            output,
            part,
        } => cmd_extract(input, output, *part),
        Commands::Transpose {
            input,
            output,
            semitones,
        } => cmd_transpose(input, output, *semitones),
        Commands::Normalize { input, output } => cmd_normalize(input, output),
        Commands::TabPosition {
            input,
            output,
            part,
            staff,
            measure,
            voice,
            note,
            string,
            fret,
            clear,
        } => cmd_tab_position(
            input, output, *part, *staff, *measure, *voice, *note, *string, *fret, *clear,
        ),
        Commands::AutoTab { input, output } => cmd_auto_tab(input, output),
        Commands::AutoTabReport { input, output } => cmd_auto_tab_report(input, output),
        Commands::TabPerformanceReport {
            input,
            bpm,
            fail_on_diagnostics,
        } => cmd_tab_performance_report(input, *bpm, *fail_on_diagnostics),
        Commands::PlaybackReport {
            input,
            bpm,
            fermata_multiplier,
            loop_start,
            loop_end,
        } => cmd_playback_report(input, *bpm, *fermata_multiplier, *loop_start, *loop_end),
        Commands::AudioRender {
            input,
            soundfont,
            output,
            sample_rate,
            channels,
            release_tail_ms,
            full_sf2,
            basic,
            reverb,
            realize_ornaments,
            normalize_peak_dbfs,
        } => cmd_audio_render(
            input,
            soundfont,
            output,
            AudioRenderOptions {
                sample_rate: *sample_rate,
                channels: *channels,
                release_tail_ms: *release_tail_ms,
                full_sf2: *full_sf2,
                basic: *basic,
                reverb: *reverb,
                realize_ornaments: *realize_ornaments,
                normalize_peak_dbfs: *normalize_peak_dbfs,
            },
        ),
        Commands::PlaybackCompare {
            expected,
            actual,
            start_tolerance,
            duration_tolerance,
            fail_on_mismatch,
        } => cmd_playback_compare(
            expected,
            actual,
            *start_tolerance,
            *duration_tolerance,
            *fail_on_mismatch,
        ),
        Commands::FingeringReport { input, policy } => cmd_fingering_report(input, policy),
        Commands::ExportReport { input, output } => cmd_export_report(input, output),
        Commands::CompatibilityReport {
            source,
            candidate,
            fail_on_differences,
            fail_on_loss,
        } => cmd_compatibility_report(source, candidate, *fail_on_differences, *fail_on_loss),
        Commands::QualityReport {
            source,
            candidate,
            via,
            min_notation,
            min_playback,
        } => cmd_quality_report(
            source,
            candidate.as_deref(),
            via.as_deref(),
            *min_notation,
            *min_playback,
        ),
        Commands::ScoreDiff {
            reference,
            current,
            svg,
        } => cmd_score_diff(reference, current, svg.as_deref()),
        Commands::Mcp { roots, allow_write } => mcp::serve(roots, *allow_write),
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_commands;

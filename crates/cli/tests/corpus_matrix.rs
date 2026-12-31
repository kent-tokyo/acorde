//! Sends every score fixture through each writer, reads the result back, and runs the layout,
//! SVG, playback and analysis passes on it.

#![allow(clippy::field_reassign_with_default)]

use acorde_core::{PlaybackOptions, Score};
use std::path::Path;

fn read(path: &Path) -> Option<Score> {
    let data = std::fs::read(path).ok()?;
    let text = || acorde_io::decode_xml_text(&data).ok();
    match path.extension()?.to_str()? {
        "musicxml" | "xml" => acorde_io::parse_musicxml(&text()?).ok(),
        "mxl" => acorde_io::parse_mxl(&data).ok(),
        "mid" => acorde_io::parse_midi(&data).ok(),
        "mscz" => acorde_io::parse_mscz(&data).ok(),
        "mscx" => acorde_io::parse_mscx(&text()?).ok(),
        "mei" => acorde_io::parse_mei(&text()?).ok(),
        "abc" => acorde_io::parse_abc(&text()?).ok(),
        "krn" => acorde_io::parse_kern(&text()?).ok(),
        "pae" => acorde_io::parse_pae(&text()?).ok(),
        "gp" | "gpx" => acorde_io::parse_gp(&data).ok(),
        _ => None,
    }
}

fn corpus() -> Vec<(String, Score)> {
    let mut found = Vec::new();
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).expect("fixtures") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                folders.push(path);
            } else if let Some(score) = read(&path) {
                found.push((path.display().to_string(), score));
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

#[test]
fn every_fixture_survives_each_writer_and_reader() {
    let corpus = corpus();
    assert!(corpus.len() > 40, "{}", corpus.len());
    for (name, score) in &corpus {
        let parts = score.parts.len();
        if let Ok(out) = acorde_io::serialize_musicxml_with_report(score) {
            let back = acorde_io::parse_musicxml(&out.output).expect(name);
            assert_eq!(back.parts.len(), parts, "{name}");
        }
        if let Ok(out) = acorde_io::serialize_mei_with_report(score) {
            acorde_io::parse_mei(&out.output).expect(name);
        }
        if let Ok(out) = acorde_io::serialize_mscx_with_report(score) {
            acorde_io::parse_mscx(&out.output).expect(name);
        }
        if let Ok(out) = acorde_io::serialize_midi_with_report(score) {
            // A score of rests alone has no notes to read back.
            let _ = acorde_io::parse_midi(&out.output);
        }
        if let Ok(out) = acorde_io::serialize_abc_with_report(score) {
            let _ = acorde_io::parse_abc(&out.output);
        }
        if let Ok(out) = acorde_io::serialize_mnx_with_report(score) {
            let _ = acorde_io::parse_mnx(&out.output);
        }
        if let Ok(out) = acorde_io::serialize_kern_with_report(score) {
            let _ = acorde_io::parse_kern(&out.output);
        }
        let _ = acorde_io::serialize_lilypond_with_report(score);
        let _ = acorde_io::serialize_performance_midi_with_options(score, &Default::default());
    }
}

#[test]
fn every_fixture_can_be_laid_out_drawn_played_and_analyzed() {
    for (name, score) in &corpus() {
        for per_row in [1, 3] {
            let mut options = acorde_render_svg::SvgRenderOptions::default();
            options.measures_per_system = per_row;
            options.width = 1600.0;
            let _ = acorde_render_svg::render_svg(score, &options);
        }
        let _ = acorde_render_svg::render_preflight(score);
        let print = acorde_layout::PrintConfig::default();
        if let Ok(layout) = acorde_layout::compute_print_layout(score, &print) {
            let _ = layout;
        }
        let _ = acorde_core::to_playback_events_bounded(score, &PlaybackOptions::default());
        let _ = acorde_core::transpose(score, 3);
        let _ = acorde_core::validate(score);
        let chords = acorde_analysis::chordify_score(score);
        assert!(!chords.parts.is_empty(), "{name}");
        let _ = acorde_analysis::analyze_melody(score);
        let _ = acorde_analysis::extract_features(score);
    }
}

#[test]
fn every_fixture_gives_each_analysis_report() {
    use acorde_analysis as analysis;
    let mut previous = None;
    for (name, score) in &corpus() {
        let full = analysis::analyze_score(score);
        assert_eq!(
            analysis::analysis_cache_key(score),
            analysis::analysis_cache_key(score),
            "{name}"
        );
        if let Some(previous) = &previous {
            let _ = analysis::diff_analysis(previous, &full);
        }
        let key = score.settings.key_signature.clone();
        let _ = analysis::analyze_vertical_sonorities_report(score);
        let _ = analysis::analyze_vertical_sonorities_in_key_report(score, &key);
        let _ = analysis::analyze_arpeggiated_bars_report(score);
        let _ = analysis::analyze_arpeggiated_bars_in_key_report(score, &key);
        let _ = analysis::analyze_vertical_cadences_report(score);
        let _ = analysis::analyze_vertical_cadences_in_key_report(score, &key);
        let _ = analysis::analyze_harmony(score);
        let _ = analysis::analyze_phrase_cadences(score);
        let _ = analysis::analyze_set_classes(score);
        let _ = analysis::harmony_training_inputs(score);
        let _ = analysis::extract_native_features(score);
        for (part_index, part) in score.parts.iter().enumerate() {
            for staff in 0..part.staves.len() {
                let _ = analysis::classify_non_chord_tones(score, part_index, staff);
                let events = analysis::staff_search_events(score, part_index, staff);
                let _ = analysis::translate_stream_to_string(&events);
                let _ = analysis::translate_diatonic_stream_to_string(&events);
                let _ = analysis::translate_intervals_and_speed(&events);
                let _ = analysis::most_common_measure_rhythms(score, part_index, staff);
            }
        }
        for local_radius in [None, Some(2)] {
            let source = match local_radius {
                None => analysis::RomanKeySource::Global,
                Some(radius) => analysis::RomanKeySource::Local(radius),
            };
            let _ = analysis::analyze_roman_numerals(score, &source, true);
        }
        let _ = analysis::floating_keys(score, analysis::KeyProfile::AardenEssen, 2);
        previous = Some(full);
    }
}

#[test]
fn every_fixture_can_be_offered_to_the_accordion_arrangers() {
    use acorde_core::{
        AccordionBassMode, AccordionSoloLevel, AccordionSoloOptions, ChordProposalRequest,
    };
    let mut arranged = 0;
    for (_, score) in &corpus() {
        // Keep to short pieces: the arrangers search, so long ones take minutes.
        let bars = score.statistics().measure_count;
        if bars == 0 || bars > 40 {
            continue;
        }
        for (level, bass_buttons) in [
            (AccordionSoloLevel::Easy, 48),
            (AccordionSoloLevel::Standard, 80),
            (AccordionSoloLevel::Full, 120),
        ] {
            let mut options = AccordionSoloOptions::default();
            options.level = level;
            options.bass_buttons = bass_buttons;
            options.fingering = true;
            let result = acorde_core::arrange_accordion_solo(score, &options);
            arranged += usize::from(result.edition.score.is_some());
        }
        for bass_mode in [AccordionBassMode::StandardBass, AccordionBassMode::FreeBass] {
            let mut request = ChordProposalRequest::default();
            request.bass_mode = bass_mode;
            request.allow_jazz_color = true;
            request.contextual_nonchord_tones = true;
            let _ = acorde_core::suggest_chord_plans(score, &request);
            let _ = acorde_core::assess_chord_presets(score, &request);
        }
        let _ = acorde_core::analyze_for_accordion(score);
        let _ = acorde_core::arrange_for_accordion(score, None);
    }
    assert!(arranged > 0);
}

#[test]
fn every_fixture_can_be_drawn_in_print_variants() {
    use acorde_render_svg::{SvgRenderConfig, SvgRenderOptions};
    for (_, score) in &corpus() {
        let mut options = SvgRenderOptions::default();
        options.width = 2400.0;
        options.interactive = true;
        let config = SvgRenderConfig::new(options.clone())
            .with_auto_beams()
            .with_staff_gap(120.0);
        let _ = acorde_render_svg::render_svg_with_config(score, &config);
        let layout = acorde_layout::compute_layout(score, &Default::default());
        let _ = acorde_render_svg::render_svg_metadata(score, &layout, &options);
        for part_index in 0..score.parts.len().min(2) {
            if let Some(part) = score.extract_part(part_index) {
                let _ = acorde_render_svg::render_svg(&part, &options);
            }
        }
        let mut print = serde_json::to_value(acorde_layout::PrintConfig::default()).unwrap();
        print["concert_pitch"] = true.into();
        if let Ok(print) = serde_json::from_value(print) {
            let _ = acorde_layout::compute_print_layout(score, &print);
        }
        let _ = acorde_core::transpose(score, -5);
    }
}

#[test]
fn short_fixtures_engrave_with_measured_text() {
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../render-svg/tests/fixtures/Tuffy.ttf"
    ))
    .expect("font");
    let mut engraved = 0;
    for (_, score) in &corpus() {
        let bars = score.statistics().measure_count;
        if bars == 0 || bars > 40 {
            continue;
        }
        let config = acorde_layout::PrintConfig::default();
        let full = acorde_render_svg::engrave_print_pages(score, &config, &font);
        engraved += usize::from(full.is_ok());
        let mut small = serde_json::to_value(&config).unwrap();
        small["measures_per_system"] = 2.into();
        small["content_scale"] = 0.8.into();
        if let Ok(small) = serde_json::from_value(small) {
            let _ = acorde_render_svg::engrave_print_preview_pages(score, &small, &font, &[]);
        }
    }
    assert!(engraved > 0);
}

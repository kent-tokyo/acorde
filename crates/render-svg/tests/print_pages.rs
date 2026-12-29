use acorde_core::{Score, TimeSignature, TimeSymbol};
#[path = "support/paths.rs"]
mod paths;

use acorde_layout::{
    GlyphResourcePolicy, PrintConfig, PrintSystemBreakStrategy, compute_print_layout,
};
use acorde_render_svg::{PrintRenderError, SvgRenderOptions, render_print_page_svgs, render_svg};

fn staff_line_right_edges(svg: &str) -> Vec<f32> {
    svg.split(r#"class="acorde-staff-line""#)
        .skip(1)
        .map(|line| {
            line.split_once(r#"x2=""#)
                .expect("staff line right edge")
                .1
                .split('"')
                .next()
                .unwrap()
                .parse::<f32>()
                .unwrap()
        })
        .collect()
}

fn svg_attribute_f32(fragment: &str, name: &str) -> f32 {
    fragment
        .split_once(&format!("{name}=\""))
        .expect("SVG attribute")
        .1
        .split('"')
        .next()
        .unwrap()
        .parse::<f32>()
        .unwrap()
}

fn system_barlines(svg: &str, system_index: usize) -> Vec<f32> {
    let mut system_ys = Vec::<f32>::new();
    let barlines = svg
        .split(r#"class="acorde-barline""#)
        .skip(1)
        .map(|line| {
            let coordinate = |name: &str| {
                line.split_once(name)
                    .unwrap()
                    .1
                    .split('"')
                    .next()
                    .unwrap()
                    .parse::<f32>()
                    .unwrap()
            };
            (coordinate(r#"x1=""#), coordinate(r#"y1=""#))
        })
        .collect::<Vec<_>>();
    for (_, y) in &barlines {
        if !system_ys.iter().any(|top| (top - y).abs() < 0.01) {
            system_ys.push(*y);
        }
    }
    let top = system_ys[system_index];
    barlines
        .into_iter()
        .filter(|(_, y)| (*y - top).abs() < 0.01)
        .map(|(x, _)| x)
        .collect()
}

#[test]
fn chord_lyric_and_dynamic_clear_their_neighboring_ink() {
    let score = acorde_io::parse_musicxml(include_str!(
        "../../../tests/fixtures/arrangement/editions/annotation-clearance.musicxml"
    ))
    .unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let svg = &paths::absolute_paths(&pages[0]);
    let element = |class: &str| {
        svg.split_once(&format!("class=\"acorde-{class}\""))
            .unwrap()
            .1
            .split('>')
            .next()
            .unwrap()
    };
    let mut stems = svg.split("class=\"acorde-stem\"").skip(1);
    let upper = svg_attribute_f32(stems.next().unwrap(), "y2");
    let lower = svg_attribute_f32(stems.next().unwrap(), "y2");
    let chord = element("chord-symbol");
    let lyric = element("lyric");
    assert!(svg_attribute_f32(chord, "y") + 0.25 * svg_attribute_f32(chord, "font-size") < upper);
    assert!(svg_attribute_f32(lyric, "y") - svg_attribute_f32(lyric, "font-size") > lower);

    let path_y_bounds = |path: &str| {
        let data = path
            .split_once("d=\"")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap();
        data.split_whitespace()
            .filter_map(|pair| pair.split_once(','))
            .map(|(_, y)| y.parse::<f32>().unwrap())
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), y| {
                (low.min(y), high.max(y))
            })
    };
    let forte = element("dynamic-letter");
    let wedge = element("hairpin");
    let forte_bottom = path_y_bounds(forte).1;
    let wedge_top = path_y_bounds(wedge).0 - 0.5 * svg_attribute_f32(wedge, "stroke-width");
    assert!(forte_bottom < wedge_top);
}

#[test]
fn print_page_keeps_verovio_reference_beam_stems_and_slur_side() {
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/verovio_partial_stem_slur.musicxml"))
            .unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    assert_eq!(pages.len(), 1);
    let svg = &pages[0];
    let stems = svg
        .split(r#"class="acorde-stem" x1=""#)
        .skip(1)
        .map(|stem| svg_attribute_f32(stem, "y2") < svg_attribute_f32(stem, "y1"))
        .collect::<Vec<_>>();
    assert_eq!(stems, vec![true, true]);
    assert!(svg.contains(r#"class="acorde-slur""#));
}

#[test]
fn print_slur_with_mixed_endpoint_stems_bows_above() {
    let score = acorde_io::parse_abc("X:1\nM:3/4\nL:1/4\nK:C\n(C C c) |]\n").unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let svg = &pages[0];
    let heads = svg
        .split(r#"class="acorde-notehead""#)
        .skip(1)
        .map(|head| svg_attribute_f32(head, "cy"))
        .collect::<Vec<_>>();
    let values = svg
        .split(r#"class="acorde-slur" d=""#)
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .split(['M', 'Q', ',', ' '])
        .filter_map(|s| s.parse::<f32>().ok())
        .take(6)
        .collect::<Vec<_>>();
    assert!(values[1] < heads[0] && values[5] < heads[2]);
}

#[test]
fn print_slur_considers_an_interior_down_stem() {
    let score = acorde_io::parse_abc("X:1\nM:3/4\nL:1/4\nK:C\n(C c C) |]\n").unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let svg = &pages[0];
    let heads = svg
        .split(r#"class="acorde-notehead""#)
        .skip(1)
        .map(|head| svg_attribute_f32(head, "cy"))
        .collect::<Vec<_>>();
    let values = svg
        .split(r#"class="acorde-slur" d=""#)
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .split(['M', 'Q', ',', ' '])
        .filter_map(|s| s.parse::<f32>().ok())
        .take(6)
        .collect::<Vec<_>>();
    assert!(values[1] < heads[0] && values[5] < heads[2]);
}

#[test]
fn print_cross_staff_mixed_duration_keeps_backward_hook() {
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/verovio_cross_staff_mixed_durations.musicxml"
    ))
    .unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let svg = &pages[0];
    let beams: Vec<Vec<(f32, f32)>> = svg
        .split(r#"class="acorde-beam" points=""#)
        .skip(1)
        .map(|fragment| {
            fragment
                .split('"')
                .next()
                .unwrap()
                .split_whitespace()
                .map(|point| {
                    let (x, y) = point.split_once(',').unwrap();
                    (x.parse().unwrap(), y.parse().unwrap())
                })
                .collect()
        })
        .collect();
    let lines: Vec<_> = svg
        .split(r#"class="acorde-staff-line""#)
        .skip(1)
        .take(2)
        .map(|line| svg_attribute_f32(line, "y1"))
        .collect();
    assert_eq!(beams.len(), 2);
    let space = (lines[0] - lines[1]).abs();
    assert!((beams[1][1].0 - beams[1][0].0 + 1.25 * space).abs() < 0.02);
}

#[test]
fn print_verovio_cross_staff_sixteenths_keep_parallel_beams() {
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/verovio_cross_staff_sixteenths.musicxml"
    ))
    .unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let svg = &pages[0];
    let tips: Vec<_> = svg
        .split(r#"class="acorde-stem" x1=""#)
        .skip(1)
        .map(|stem| svg_attribute_f32(stem, "y2"))
        .collect();
    let lines: Vec<_> = svg
        .split(r#"class="acorde-staff-line""#)
        .skip(1)
        .take(2)
        .map(|line| svg_attribute_f32(line, "y1"))
        .collect();
    assert_eq!(svg.matches(r#"class="acorde-beam""#).count(), 2);
    assert_eq!(tips.len(), 2);
    let space = (lines[0] - lines[1]).abs();
    assert!((tips[1] - tips[0] + 0.25 * space).abs() < 0.02, "{tips:?}");
}

#[test]
fn print_verovio_cross_staff_musicxml_pair_has_a_sloped_beam() {
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/verovio_cross_staff_pair.musicxml"))
            .unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let svg = &pages[0];
    let tips: Vec<_> = svg
        .split(r#"class="acorde-stem" x1=""#)
        .skip(1)
        .map(|stem| svg_attribute_f32(stem, "y2"))
        .collect();
    let lines: Vec<_> = svg
        .split(r#"class="acorde-staff-line""#)
        .skip(1)
        .take(2)
        .map(|line| svg_attribute_f32(line, "y1"))
        .collect();
    assert_eq!(tips.len(), 2);
    let space = (lines[0] - lines[1]).abs();
    assert!((tips[1] - tips[0] - 0.75 * space).abs() < 0.02, "{tips:?}");
}

#[test]
fn print_cross_staff_chords_clear_the_beam() {
    use acorde_core::{
        BeamState, Clef, CrossStaff, Duration, Measure, Note, Part, Pitch, Staff, Step,
    };
    let mut score = Score::new("cross staff chords", 120, 2, 8, 0, 1);
    let mut upper = Staff::new(Clef::Treble);
    let mut lower = Staff::new(Clef::Bass);
    upper.measures.push(Measure::empty(2, 8));
    lower.measures.push(Measure::empty(2, 8));
    let mut first = Note::new(Pitch::new(Step::C, 5), Duration::Eighth);
    first.pitches.push(Pitch::new(Step::E, 5));
    first.beam = BeamState::Begin;
    let mut second = Note::new(Pitch::new(Step::G, 3), Duration::Eighth);
    second.pitches.push(Pitch::new(Step::B, 3));
    second.beam = BeamState::End;
    second.cross_staff = Some(CrossStaff {
        target_staff: 1,
        target_voice: None,
    });
    upper.measures[0].voices[0] = vec![first, second];
    lower.measures[0].voices[0] = vec![Note::rest(Duration::Quarter)];
    let mut part = Part::new("P", "");
    part.staves = vec![upper, lower];
    score.parts = vec![part];
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let svg = &pages[0];
    let heads: Vec<_> = svg
        .split(r#"class="acorde-notehead""#)
        .skip(1)
        .map(|head| svg_attribute_f32(head, "cy"))
        .collect();
    let tips: Vec<_> = svg
        .split(r#"class="acorde-stem" x1=""#)
        .skip(1)
        .map(|stem| svg_attribute_f32(stem, "y2"))
        .collect();
    assert_eq!(heads.len(), 4);
    assert_eq!(tips.len(), 2);
    assert!(tips[0] > heads[0].max(heads[1]) && tips[1] < heads[2].min(heads[3]));
    let staff_lines: Vec<_> = svg
        .split(r#"class="acorde-staff-line""#)
        .skip(1)
        .take(2)
        .map(|line| svg_attribute_f32(line, "y1"))
        .collect();
    let space = (staff_lines[0] - staff_lines[1]).abs();
    assert!((tips[1] - tips[0] - 0.75 * space).abs() < 0.02, "{tips:?}");
}

#[test]
fn print_two_note_beam_rise_respects_spacing() {
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/verovio_partial_stem_slur.musicxml"))
            .unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let svg = &pages[0];
    let stems: Vec<_> = svg.split(r#"class="acorde-stem" x1=""#).skip(1).collect();
    let lines: Vec<_> = svg
        .split(r#"class="acorde-staff-line""#)
        .skip(1)
        .take(2)
        .map(|line| svg_attribute_f32(line, "y1"))
        .collect();
    assert_eq!(stems.len(), 2);
    let space = (lines[0] - lines[1]).abs();
    let tips = [
        svg_attribute_f32(stems[0], "y2"),
        svg_attribute_f32(stems[1], "y2"),
    ];
    let distance = (svg_attribute_f32(stems[1], "x2") - svg_attribute_f32(stems[0], "x2")).abs();
    let expected = if distance <= 3.0 * space { 0.25 } else { 0.5 };
    assert!(
        (tips[1] - tips[0] + expected * space).abs() < 0.02,
        "{tips:?}"
    );
}

#[test]
fn print_beam_with_an_interior_peak_is_horizontal() {
    use acorde_core::{BeamState, Duration, Note, Pitch, Step};
    let mut score = Score::new("beam contour", 120, 3, 8, 0, 1);
    let mut notes =
        [Step::C, Step::E, Step::D].map(|step| Note::new(Pitch::new(step, 4), Duration::Eighth));
    for (note, beam) in
        notes
            .iter_mut()
            .zip([BeamState::Begin, BeamState::Continue, BeamState::End])
    {
        note.stem_up = Some(true);
        note.beam = beam;
    }
    score.parts[0].staves[0].measures[0].voices[0] = notes.to_vec();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let tips: Vec<_> = pages[0]
        .split(r#"class="acorde-stem" x1=""#)
        .skip(1)
        .map(|stem| svg_attribute_f32(stem, "y2"))
        .collect();
    assert_eq!(tips.len(), 3);
    assert!((tips[0] - tips[2]).abs() < 0.01, "{tips:?}");
}

#[test]
fn print_wide_beamed_leaps_keep_stems_on_the_correct_side() {
    use acorde_core::{BeamState, Duration, Note, Pitch, Step};
    for (octaves, up) in [([4, 6, 4], true), ([6, 4, 6], false)] {
        let mut score = Score::new("wide beamed leap", 120, 3, 8, 0, 1);
        let mut notes =
            octaves.map(|octave| Note::new(Pitch::new(Step::C, octave), Duration::Eighth));
        for (note, beam) in
            notes
                .iter_mut()
                .zip([BeamState::Begin, BeamState::Continue, BeamState::End])
        {
            note.stem_up = Some(up);
            note.beam = beam;
        }
        score.parts[0].staves[0].measures[0].voices[0] = notes.to_vec();
        let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
        let pages = render_print_page_svgs(&score, &layout).unwrap();
        let stems: Vec<_> = pages[0]
            .split(r#"class="acorde-stem" x1=""#)
            .skip(1)
            .map(|stem| {
                let length = svg_attribute_f32(stem, "y2") - svg_attribute_f32(stem, "y1");
                length * if up { -1.0 } else { 1.0 }
            })
            .collect();
        assert_eq!(stems.len(), 3);
        assert!(stems.iter().all(|length| *length > 0.0), "{stems:?}");
    }
}

#[test]
fn print_symmetric_chord_uses_its_inner_note_for_stem_direction() {
    let score = acorde_io::parse_abc("X:1\nM:1/4\nL:1/4\nK:C\n[EfA] |]\n").unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let stem = pages[0]
        .split(r#"class="acorde-stem" x1=""#)
        .nth(1)
        .unwrap();
    assert!(svg_attribute_f32(stem, "y2") < svg_attribute_f32(stem, "y1"));
}

#[test]
fn print_slur_clears_an_off_center_high_note() {
    let score = acorde_io::parse_abc("X:1\nM:5/4\nL:1/4\nK:C\n(c a c c c) |]\n").unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let svg = &pages[0];
    let head = svg.split(r#"class="acorde-notehead""#).nth(2).unwrap();
    let x = svg_attribute_f32(head, "cx");
    let y = svg_attribute_f32(head, "cy");
    let path = svg
        .split(r#"class="acorde-slur" d=""#)
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let values = path
        .split(['M', 'Q', ',', ' '])
        .filter_map(|s| s.parse::<f32>().ok())
        .take(6)
        .collect::<Vec<_>>();
    let t = (x - values[0]) / (values[4] - values[0]);
    let curve_y =
        (1.0 - t).powi(2) * values[1] + 2.0 * (1.0 - t) * t * values[3] + t.powi(2) * values[5];
    let lines = svg
        .split(r#"class="acorde-staff-line""#)
        .skip(1)
        .take(2)
        .map(|line| svg_attribute_f32(line, "y1"))
        .collect::<Vec<_>>();
    assert!(curve_y < y - 0.3 * (lines[0] - lines[1]).abs());
}

#[test]
fn one_short_print_system_keeps_a_natural_width() {
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/verovio_partial_stem_slur.musicxml"))
            .unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let staff = pages[0]
        .split(r#"class="acorde-staff-line""#)
        .nth(1)
        .expect("staff line");
    let staff_width_mm = (svg_attribute_f32(staff, "x2") - svg_attribute_f32(staff, "x1")) / 4.0;
    // Verovio 6.3.0 uses 21.96 mm for this same-input A4 probe. Keep some
    // tolerance for Acorde's smaller staff and different glyph metrics.
    assert!(
        (18.0..38.0).contains(&staff_width_mm),
        "short final staff should not fill the page: {staff_width_mm} mm"
    );
}

#[test]
fn sparse_final_system_with_wide_key_signature_still_renders() {
    let mut score = Score::new("Wide header", 120, 4, 4, 7, 1);
    score.parts[0].staves[0].measures[0].voices[0].push(acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::C, 4),
        acorde_core::Duration::Quarter,
    ));
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    assert!(pages[0].contains(r#"class="acorde-key-sig""#));
    let staff = pages[0]
        .split(r#"class="acorde-staff-line""#)
        .nth(1)
        .unwrap();
    let note = pages[0].split(r#"class="acorde-notehead""#).nth(1).unwrap();
    assert!(svg_attribute_f32(note, "cx") < svg_attribute_f32(staff, "x2"));
}

#[test]
fn short_final_print_system_is_ragged_without_scaling_staff_lines() {
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 4;
        value.systems_per_page = Some(2);
        value
    };
    let five_bars = Score::new("Piano", 120, 4, 4, 0, 5);
    let layout = compute_print_layout(&five_bars, &config).unwrap();
    assert_eq!(layout.pages[0].systems.len(), 2);
    let pages = render_print_page_svgs(&five_bars, &layout).unwrap();
    let ends = staff_line_right_edges(&pages[0]);
    assert_eq!(ends.len(), 10);
    assert!(ends[..5].iter().all(|end| (*end - ends[0]).abs() < 0.01));
    assert!(ends[5..].iter().all(|end| (*end - ends[5]).abs() < 0.01));
    assert!(ends[5] < ends[0] * 0.8);

    let eight_bars = Score::new("Piano", 120, 4, 4, 0, 8);
    let layout = compute_print_layout(&eight_bars, &config).unwrap();
    let pages = render_print_page_svgs(&eight_bars, &layout).unwrap();
    let ends = staff_line_right_edges(&pages[0]);
    assert!((ends[5] - ends[0]).abs() < 0.01);

    // A short final row can still need a full line when its notation is much
    // denser than the preceding four bars.
    let mut dense_final = Score::new("Dense ending", 120, 4, 4, 0, 5);
    dense_final.parts[0].staves[0].measures[4].voices[0] = (0..16)
        .map(|_| {
            acorde_core::Note::new(
                acorde_core::Pitch::new(acorde_core::Step::C, 4),
                acorde_core::Duration::Sixteenth,
            )
        })
        .collect();
    let layout = compute_print_layout(&dense_final, &config).unwrap();
    let pages = render_print_page_svgs(&dense_final, &layout).unwrap();
    let ends = staff_line_right_edges(&pages[0]);
    assert!((ends[5] - ends[0]).abs() < 0.01);
}

#[test]
fn physical_pages_preserve_asymmetric_left_margin_and_page_numbers() {
    let score = Score::new("Piano & Strings", 120, 4, 4, 0, 2);
    let config = {
        let mut value = PrintConfig::default();
        value.margin_left_mm = 20.0;
        value.margin_right_mm = 10.0;
        value.measures_per_system = 1;
        value.systems_per_page = Some(1);
        value
    };
    let layout = compute_print_layout(&score, &config).expect("print layout");
    assert_eq!(layout.pages.len(), 2);
    assert_eq!(layout.pages[0].content_left_mm, 20.0);
    let svgs = render_print_page_svgs(&score, &layout).expect("physical page SVGs");
    assert_eq!(svgs.len(), 2);
    for (index, svg) in svgs.iter().enumerate() {
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains("width=\"210.000mm\" height=\"297.000mm\""));
        assert!(svg.contains("translate(80.000"));
        assert!(svg.contains(&format!(">{}</text>", index + 1)));
        assert!(svg.contains("acorde-print-notation"));
        assert!(svg.contains("acorde-score"));
    }
    assert_eq!(svgs, render_print_page_svgs(&score, &layout).unwrap());
}

#[test]
fn print_rejects_systems_too_short_for_legible_notation() {
    let score = Score::new("Piano", 120, 4, 4, 0, 1);
    let mut layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    layout.pages[0].systems[0].height_mm = 1.0;
    assert!(matches!(
        render_print_page_svgs(&score, &layout),
        Err(PrintRenderError::SystemTooShort { .. })
    ));
}

#[test]
fn print_rejects_host_glyphs_instead_of_silently_dropping_them() {
    let score = Score::new("", 120, 4, 4, 0, 1);
    let mut layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    layout.pages[0].glyph_resources = GlyphResourcePolicy::HostProvided("custom-font".into());
    assert!(matches!(
        render_print_page_svgs(&score, &layout),
        Err(PrintRenderError::UnsupportedResource {
            kind: "glyph resource",
            ..
        })
    ));
}

#[test]
fn openscore_five_staff_score_reserves_space_for_two_lyric_verses() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/openscore_lieder_aloha_oe.mxl"
    );
    let bytes = std::fs::read(fixture).expect("pinned CC0 fixture");
    let import = acorde_io::parse_mxl_with_report(&bytes).expect("MXL import");
    let layout = compute_print_layout(&import.score, &PrintConfig::default()).expect("A4 layout");
    assert_eq!(layout.pages.len(), 3);
    let svgs = render_print_page_svgs(&import.score, &layout).expect("physical page SVGs");
    assert_eq!(svgs.len(), 3);
    for svg in &svgs {
        let mut reader = quick_xml::Reader::from_str(svg);
        loop {
            if reader.read_event().expect("well-formed page SVG") == quick_xml::events::Event::Eof {
                break;
            }
        }
        assert!(svg.contains("acorde-print-notation"));
        assert!(svg.contains("acorde-page-number"));
    }
    assert!(svgs[0].contains("acorde-print-title"));
    assert!(svgs[0].contains("acorde-print-part-label"));
    // Each page carries only its own notation: every notehead appears on exactly one page.
    let heads = svgs
        .iter()
        .map(|svg| svg.matches(r#"class="acorde-notehead""#).count())
        .collect::<Vec<_>>();
    assert!(heads.iter().all(|&count| count > 0), "{heads:?}");
    assert_eq!(heads.iter().sum::<usize>(), 646, "{heads:?}");
    // SVG viewBox units are 4 px/mm. Keep voice lyrics readable on the physical A4 page.
    let first_lyric = svgs[0]
        .split_once("class=\"acorde-lyric\"")
        .expect("voice lyric on first page")
        .1;
    let lyric_size = first_lyric
        .split_once("font-size=\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap()
        .parse::<f32>()
        .unwrap();
    assert!(lyric_size >= 12.0, "lyric font below 3.0 mm: {lyric_size}");
    let screen = render_svg(
        &import.score,
        &SvgRenderOptions {
            staff_size: 4.0,
            ..SvgRenderOptions::default()
        },
    )
    .expect("screen SVG");
    let screen_lyric = screen
        .split_once("class=\"acorde-lyric\"")
        .expect("screen lyric")
        .1;
    let screen_lyric_size = svg_attribute_f32(screen_lyric, "font-size");
    assert!((screen_lyric_size - 6.4).abs() < 0.01);
    let staff_line_ys = svgs[0]
        .split(r#"class="acorde-staff-line""#)
        .skip(1)
        .map(|line| {
            line.split_once(r#"y1=""#)
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap()
                .parse::<f32>()
                .unwrap()
        })
        .collect::<Vec<_>>();
    let tempo = svgs[0]
        .split_once(r#"class="acorde-measure-text acorde-measure-text-generic""#)
        .expect("opening tempo direction")
        .1;
    let tempo_size = svg_attribute_f32(tempo, "font-size");
    let tempo_y = svg_attribute_f32(tempo, "y");
    assert!(tempo_size >= 12.5, "tempo text below 3.1 mm: {tempo_size}");
    assert!(
        staff_line_ys[4] - (tempo_y + 0.25 * tempo_size) >= 16.0,
        "tempo text enters the first staff: {tempo_y}, {staff_line_ys:?}"
    );
    let second_verse_y = svgs[0]
        .split_once(r#"class="acorde-lyric-verse""#)
        .expect("second verse on first page")
        .1
        .split_once(r#"y=""#)
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap()
        .parse::<f32>()
        .unwrap();
    let next_staff_top = staff_line_ys
        .into_iter()
        .filter(|y| *y > second_verse_y)
        .min_by(f32::total_cmp)
        .expect("following staff");
    // The following staff starts well below the second lyric baseline at print scale.
    assert!(
        next_staff_top - second_verse_y >= 16.0,
        "next staff top {}, second verse baseline {}",
        next_staff_top,
        second_verse_y
    );

    let density = compute_print_layout(&import.score, &{
        let mut value = PrintConfig::default();
        value.measures_per_system = 7;
        value.system_break_strategy = PrintSystemBreakStrategy::NotationDensity;
        value
    })
    .expect("A4 density layout");
    assert_eq!(density.pages.len(), 3);
    assert_eq!(
        density
            .pages
            .iter()
            .map(|page| page.systems.len())
            .sum::<usize>(),
        5
    );
    assert_eq!(
        render_print_page_svgs(&import.score, &density)
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn dense_piano_opening_gets_room_for_clef_key_and_meter() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/openscore_lieder_quilter_prelude.mxl"
    );
    let bytes = std::fs::read(fixture).expect("pinned CC0 piano fixture");
    let import = acorde_io::parse_mxl_with_report(&bytes).expect("MXL import");
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 4;
        value.system_break_strategy = PrintSystemBreakStrategy::NotationDensity;
        value
    };
    let layout = compute_print_layout(&import.score, &config).expect("density layout");
    let systems = layout
        .pages
        .iter()
        .flat_map(|page| &page.systems)
        .map(|system| system.measure_indices.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        systems.iter().flatten().copied().collect::<Vec<_>>(),
        (0..10).collect::<Vec<_>>()
    );
    assert_eq!(systems[0], vec![0, 1]);
    assert_eq!(systems[1], vec![2, 3]);
    for authored_start in [2, 4, 7] {
        assert!(
            systems
                .iter()
                .any(|system| system.first() == Some(&authored_start))
        );
    }
    assert!(
        systems
            .iter()
            .all(|system| !system.is_empty() && system.len() <= 4)
    );
    let pages = render_print_page_svgs(&import.score, &layout).unwrap();
    assert!(!pages.is_empty());
    let barlines = system_barlines(&pages[0], 2);
    assert_eq!(
        barlines.len(),
        layout.pages[0].systems[2].measure_indices.len()
    );
    assert!(
        barlines.windows(2).all(|pair| pair[1] > pair[0]),
        "measure widths must remain positive: {barlines:?}"
    );
    let staff_lines = pages[0]
        .split(r#"class="acorde-staff-line""#)
        .skip(1)
        .take(5)
        .map(|line| {
            line.split_once(r#"y1=""#)
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap()
                .parse::<f32>()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert!(
        (staff_lines[1] - staff_lines[0]).abs() >= 6.0,
        "grand-staff space below 1.5 mm: {staff_lines:?}"
    );
    let tempo = pages[0]
        .split_once(r#"class="acorde-measure-text acorde-measure-text-generic""#)
        .expect("opening tempo text")
        .1;
    let tempo_size = svg_attribute_f32(tempo, "font-size");
    let tempo_y = svg_attribute_f32(tempo, "y");
    assert!(tempo_size >= 13.5, "tempo text below 3.4 mm: {tempo_size}");
    assert!(
        staff_lines[4] - (tempo_y + 0.25 * tempo_size) >= 16.0,
        "tempo text too close to first staff: {tempo_y}, {staff_lines:?}"
    );
    let page = paths::absolute_paths(&pages[0]);
    let brace = page
        .split_once(r#"class="acorde-staff-brace""#)
        .expect("grand-staff brace")
        .1;
    assert!(brace.split_once(r#"d=""#).unwrap().1.contains(" C "));
}

#[test]
fn quilter_prints_all_directions_with_clearance_between_grand_staves() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/openscore_lieder_quilter_prelude.mxl"
    );
    let score = acorde_io::parse_mxl(&std::fs::read(fixture).unwrap()).unwrap();
    let layout = compute_print_layout(&score, &{
        let mut value = PrintConfig::default();
        value.measures_per_system = 4;
        value.system_break_strategy = PrintSystemBreakStrategy::NotationDensity;
        value
    })
    .unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    assert!(!pages.is_empty());
    let first_slur = pages[0]
        .split_once(r#"class="acorde-slur" d=""#)
        .expect("opening slur prints")
        .1
        .split('"')
        .next()
        .unwrap();
    let bow = first_slur
        .split(['M', 'Q', 'Z', ',', ' '])
        .filter_map(|value| value.parse::<f32>().ok())
        .take(6)
        .collect::<Vec<_>>();
    assert_eq!(bow.len(), 6);
    assert!(
        bow[3] < bow[1].min(bow[5]),
        "opening slur bows above: {first_slur}"
    );
    assert_eq!(
        first_slur.matches('Q').count(),
        2,
        "filled ribbon has two edges"
    );
    assert!(first_slur.ends_with(" Z"));
    assert_eq!(pages[0].matches(r#"data-symbol="common""#).count(), 2);
    assert_eq!(pages[0].matches(r#"class="acorde-metronome""#).count(), 1);
    assert!(pages[0].contains(r#"data-beat-unit="quarter" data-bpm="69""#));
    let tempo_words = pages[0]
        .split("<text ")
        .find(|fragment| fragment.contains("Moderato tranquillo e con tenerezza"))
        .expect("tempo words print");
    let tempo_x = svg_attribute_f32(tempo_words, "x");
    let tempo_y = svg_attribute_f32(tempo_words, "y");
    let mark = pages[0]
        .split(r#"class="acorde-metronome""#)
        .nth(1)
        .expect("metronome vector prints");
    let mark_x = svg_attribute_f32(mark, "cx");
    let mark_y = svg_attribute_f32(mark, "cy");
    assert!(mark_x > tempo_x + 30.0, "mark follows tempo words");
    assert!((mark_y - tempo_y).abs() < 10.0, "mark shares tempo lane");
    assert_eq!(pages[0].matches(">L.H.</text>").count(), 2);
    let left_hand = pages[0]
        .split("<text ")
        .filter(|fragment| fragment.contains(">L.H.</text>"))
        .map(|fragment| {
            (
                svg_attribute_f32(fragment, "x"),
                svg_attribute_f32(fragment, "y"),
                svg_attribute_f32(fragment, "font-size"),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(left_hand.len(), 2);
    assert!(
        left_hand[1].0 - left_hand[0].0 >= 2.0 * left_hand[0].2,
        "repeated directions should read left to right: {left_hand:?}"
    );
    assert!(
        (left_hand[1].1 - left_hand[0].1).abs() <= 0.5,
        "repeated directions should share a print lane: {left_hand:?}"
    );
    let direction = pages[0]
        .split("<text ")
        .find(|fragment| fragment.contains(">poco cresc.</text>"))
        .expect("expression direction kept in print SVG");
    let baseline = svg_attribute_f32(direction, "y");
    let font_size = svg_attribute_f32(direction, "font-size");
    let staff_lines = pages[0]
        .split(r#"class="acorde-staff-line""#)
        .skip(1)
        .map(|line| svg_attribute_f32(line, "y1"))
        .collect::<Vec<_>>();
    let upper_bottom = staff_lines[10];
    let lower_top = staff_lines[19];
    assert!(
        baseline - upper_bottom >= font_size * 1.5,
        "expression too close to upper staff: {baseline}, {upper_bottom}"
    );
    assert!(
        lower_top - baseline >= font_size * 0.8,
        "expression too close to lower staff: {baseline}, {lower_top}"
    );
    let later_page = pages
        .iter()
        .find(|page| page.contains(">rall.</text>"))
        .expect("later direction page");
    let later_direction = later_page
        .split("<text ")
        .find(|fragment| fragment.contains(">rall.</text>"))
        .expect("later direction kept in print SVG");
    let later_baseline = svg_attribute_f32(later_direction, "y");
    let later_font_size = svg_attribute_f32(later_direction, "font-size");
    let later_staff_lines = later_page
        .split(r#"class="acorde-staff-line""#)
        .skip(1)
        .map(|line| svg_attribute_f32(line, "y1"))
        .collect::<Vec<_>>();
    let later_lower_top = later_staff_lines
        .as_chunks::<10>()
        .0
        .iter()
        .map(|lines| lines[9])
        .find(|&top| top > later_baseline)
        .expect("lower staff after later direction");
    assert!(
        later_lower_top - later_baseline >= later_font_size * 0.6,
        "later direction too close to lower staff: {later_baseline}, {later_lower_top}"
    );

    let later_x = svg_attribute_f32(later_direction, "x");
    let later_width = "rall.".chars().count() as f32 * later_font_size * (0.46 / 0.78);
    let text_top = later_baseline - later_font_size;
    let text_bottom = later_baseline + later_font_size * 0.16;
    let overlapping_heads = later_page
        .split(r#"class="acorde-notehead""#)
        .skip(1)
        .filter(|head| {
            let x = svg_attribute_f32(head, "cx");
            let y = svg_attribute_f32(head, "cy");
            let rx = svg_attribute_f32(head, "rx");
            let ry = svg_attribute_f32(head, "ry");
            x + rx + 2.0 > later_x
                && x - rx - 2.0 < later_x + later_width
                && y + ry + 2.0 > text_top
                && y - ry - 2.0 < text_bottom
        })
        .count();
    assert_eq!(
        overlapping_heads, 0,
        "rall. overlaps noteheads at x={later_x}, y={later_baseline}, width={later_width}"
    );
}

#[test]
fn cut_time_prints_as_vector_symbol_instead_of_numerals() {
    let mut score = Score::new("Cut meter", 120, 2, 2, 0, 1);
    score.parts[0].staves[0].measures[0].time_sig = Some(TimeSignature {
        numerator: 2,
        denominator: 2,
    });
    score.parts[0].staves[0].measures[0].time_symbol = Some(TimeSymbol::Cut);
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    assert_eq!(pages[0].matches(r#"data-symbol="cut""#).count(), 1);
    assert!(pages[0].contains(r#"class="acorde-time-sig acorde-time-symbol""#));
}

#[test]
fn cut_time_change_inside_system_reserves_a_meter_column() {
    let mut score = Score::new("Meter change", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[1].time_sig = Some(TimeSignature {
        numerator: 2,
        denominator: 2,
    });
    score.parts[0].staves[0].measures[1].time_symbol = Some(TimeSymbol::Cut);
    let layout = compute_print_layout(&score, &{
        let mut value = PrintConfig::default();
        value.measures_per_system = 2;
        value
    })
    .unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    assert!(pages[0].contains(r#"class="acorde-time-sig-change""#));
    assert_eq!(pages[0].matches(r#"data-symbol="cut""#).count(), 1);
}

#[test]
fn part_page_turn_keeps_the_tie_and_first_ending_on_both_pages() {
    use acorde_core::{Barline, Duration, Note, Pitch, VoltaBracket};
    use acorde_layout::{PrintPreset, plan_part_page_turns};
    let mut score = Score::new("Part with first and second endings", 96, 4, 4, 0, 4);
    let bars = &mut score.parts[0].staves[0].measures;
    for bar in bars.iter_mut() {
        bar.voices[0] = vec![Note::new(Pitch::from_midi(62, false), Duration::Whole)];
    }
    bars[0].barline_left = Barline::RepeatStart;
    bars[1].volta = Some(VoltaBracket {
        number: 1,
        kind: "begin".into(),
        numbers: vec![],
    });
    bars[1].voices[0][0].tie_start = true;
    bars[1].page_break = true;
    bars[2].voices[0][0].tie_end = true;
    bars[2].volta = Some(VoltaBracket {
        number: 1,
        kind: "end".into(),
        numbers: vec![],
    });
    bars[2].barline_right = Barline::RepeatEnd;
    bars[3].volta = Some(VoltaBracket {
        number: 2,
        kind: "begin_end".into(),
        numbers: vec![],
    });
    let config = PrintPreset::A4Part { part_index: 0 }.config();
    let plan = plan_part_page_turns(&score, &config, 96, 1200).unwrap();
    let pages = render_print_page_svgs(&score, &plan.layout).unwrap();
    assert_eq!(pages.len(), 2);
    for (from, to) in [(1, 2), (2, 0)] {
        assert!(
            plan.turns
                .iter()
                .any(|t| t.from_measure == from && t.to_measure == to && !t.sufficient)
        );
    }
    for page in &pages {
        assert_eq!(page.matches("class=\"acorde-tie\"").count(), 1);
        assert!(page.contains("class=\"acorde-volta\""));
        assert!(page.contains("class=\"acorde-repeat-dots\""));
    }
    assert!(pages[0].contains(">1.</text>"));
    assert!(pages[1].contains(">2.</text>"));
    assert!(!pages[1].contains(">1.</text>"));
}

#[test]
fn long_composer_credit_clears_the_work_title_without_a_movement_title() {
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_lieder_aloha_oe.mxl"
    ))
    .unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let opening = &pages[0];
    let title = opening
        .split_once("class=\"acorde-print-title\"")
        .unwrap()
        .1;
    let composer = opening
        .split_once("class=\"acorde-print-composer\"")
        .unwrap()
        .1;
    assert!(
        svg_attribute_f32(title, "y")
            < svg_attribute_f32(composer, "y") - svg_attribute_f32(composer, "font-size")
    );
}

#[test]
fn print_page_retains_quilter_publication_credits() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/openscore_lieder_quilter_prelude.mxl"
    );
    let bytes = std::fs::read(fixture).expect("pinned CC0 piano fixture");
    let score = acorde_io::parse_mxl(&bytes).expect("MXL import");
    let layout = compute_print_layout(&score, &PrintConfig::default()).expect("A4 layout");
    let pages = render_print_page_svgs(&score, &layout).expect("physical page SVG");
    assert_eq!(pages.len(), 1);
    // This layout keeps bars 8 and 9 on the same system: all eight authored
    // ties print as single segments, including the cross-voice chord members.
    assert!(
        layout.pages[0].systems.iter().any(
            |system| system.measure_indices.contains(&7) && system.measure_indices.contains(&8)
        )
    );
    assert_eq!(pages[0].matches(r#"class="acorde-tie""#).count(), 8);
    assert!(pages[0].contains("class=\"acorde-print-composer\""));
    assert!(pages[0].contains(">Roger Quilter</text>"));
    assert!(pages[0].contains("class=\"acorde-print-movement-title\""));
    assert_eq!(score.metadata.movement_title, "Prelude");
    assert_eq!(score.metadata.print_subtitle, "1. Prelude");
    assert!(pages[0].contains(">1. Prelude</text>"));
    for (class, minimum_px) in [
        ("acorde-print-title", 22.0),
        ("acorde-print-movement-title", 16.0),
        ("acorde-print-composer", 16.0),
    ] {
        let credit = pages[0]
            .split_once(&format!("class=\"{class}\""))
            .expect("publication credit")
            .1;
        assert!(svg_attribute_f32(credit, "font-size") >= minimum_px);
    }
    let title = pages[0]
        .split_once("class=\"acorde-print-title\"")
        .unwrap()
        .1;
    let movement = pages[0]
        .split_once("class=\"acorde-print-movement-title\"")
        .unwrap()
        .1;
    let title_y = svg_attribute_f32(title, "y");
    let movement_y = svg_attribute_f32(movement, "y");
    assert!(layout.pages[0].systems[0].top_mm >= 32.0);
    assert!(
        title_y >= 100.0,
        "opening credit is too close to the paper edge"
    );
    assert!(title_y - svg_attribute_f32(title, "font-size") > 0.0);
    assert!(movement_y - svg_attribute_f32(movement, "font-size") - title_y >= 4.0);
    assert!(movement_y < layout.pages[0].systems[0].top_mm * 4.0);
}

#[test]
fn print_below_hairpin_clears_high_notes_and_stems_on_lower_staff() {
    use acorde_core::{Clef, Duration, HairpinKind, Measure, Note, Pitch, Staff, Step};
    let mut score = Score::new("grand staff wedge", 120, 4, 4, 0, 1);
    let upper = &mut score.parts[0].staves[0].measures[0];
    upper.voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Half),
        Note::new(Pitch::new(Step::D, 4), Duration::Half),
    ];
    upper.voices[0][0].hairpin_start = Some(HairpinKind::Crescendo);
    upper.voices[0][0].hairpin_above = Some(false);
    upper.voices[0][1].hairpin_end = true;
    let mut lower = Staff::new(Clef::Bass);
    let mut bar = Measure::empty(4, 4);
    bar.voices[0] = vec![
        Note::new(Pitch::new(Step::G, 5), Duration::Half),
        Note::new(Pitch::new(Step::A, 5), Duration::Half),
    ];
    lower.measures.push(bar);
    score.parts[0].staves.push(lower);
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let svg = &pages[0];
    let path = svg
        .split(r#"class="acorde-hairpin""#)
        .nth(1)
        .unwrap()
        .split_once(r#"d=""#)
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    let coordinates: Vec<f32> = path
        .split(['M', 'L', ',', ' '])
        .filter_map(|s| s.parse().ok())
        .collect();
    assert_eq!(coordinates.len(), 8);
    let (left, right) = (
        coordinates[0].min(coordinates[2]),
        coordinates[0].max(coordinates[2]),
    );
    let (top, bottom) = (
        coordinates[1]
            .min(coordinates[3])
            .min(coordinates[5])
            .min(coordinates[7]),
        coordinates[1]
            .max(coordinates[3])
            .max(coordinates[5])
            .max(coordinates[7]),
    );
    let stems: Vec<_> = svg
        .split(r#"class="acorde-stem""#)
        .skip(1)
        .map(|tag| {
            (
                svg_attribute_f32(tag, "x1"),
                svg_attribute_f32(tag, "y1"),
                svg_attribute_f32(tag, "y2"),
            )
        })
        .collect();
    assert_eq!(stems.len(), 4);
    let mut checked = 0;
    for &(x, y1, y2) in &stems[2..] {
        if (left..=right).contains(&x) {
            checked += 1;
            assert!(
                y1.max(y2) < top || y1.min(y2) > bottom,
                "lower stem ({x}, {y1}, {y2}) crosses {coordinates:?}"
            );
        }
    }
    assert!(checked > 0);
}

#[test]
fn print_above_hairpin_clears_low_stems_on_upper_staff() {
    use acorde_core::{Clef, Duration, HairpinKind, Measure, Note, Pitch, Staff, Step};
    let mut score = Score::new("above lower staff wedge", 120, 4, 4, 0, 1);
    let upper = &mut score.parts[0].staves[0].measures[0];
    upper.voices[0] = vec![
        Note::new(Pitch::new(Step::C, 3), Duration::Half),
        Note::new(Pitch::new(Step::D, 3), Duration::Half),
    ];
    for note in &mut upper.voices[0] {
        note.stem_up = Some(false);
    }
    let mut lower = Staff::new(Clef::Bass);
    let mut bar = Measure::empty(4, 4);
    bar.voices[0] = vec![
        Note::new(Pitch::new(Step::G, 3), Duration::Half),
        Note::new(Pitch::new(Step::A, 3), Duration::Half),
    ];
    bar.voices[0][0].hairpin_start = Some(HairpinKind::Crescendo);
    bar.voices[0][0].hairpin_above = Some(true);
    bar.voices[0][1].hairpin_end = true;
    lower.measures.push(bar);
    score.parts[0].staves.push(lower);
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let svg = &pages[0];
    let path = svg
        .split(r#"class="acorde-hairpin""#)
        .nth(1)
        .unwrap()
        .split_once(r#"d=""#)
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    let p: Vec<f32> = path
        .split(['M', 'L', ',', ' '])
        .filter_map(|s| s.parse().ok())
        .collect();
    assert_eq!(p.len(), 8);
    let (left, right) = (p[0].min(p[2]), p[0].max(p[2]));
    let (top, bottom) = (
        p[1].min(p[3]).min(p[5]).min(p[7]),
        p[1].max(p[3]).max(p[5]).max(p[7]),
    );
    let stems: Vec<_> = svg
        .split(r#"class="acorde-stem""#)
        .skip(1)
        .map(|tag| {
            (
                svg_attribute_f32(tag, "x1"),
                svg_attribute_f32(tag, "y1"),
                svg_attribute_f32(tag, "y2"),
            )
        })
        .collect();
    assert_eq!(stems.len(), 4);
    let mut checked = 0;
    for &(x, y1, y2) in &stems[..2] {
        if (left..=right).contains(&x) {
            checked += 1;
            assert!(
                y1.max(y2) < top || y1.min(y2) > bottom,
                "upper stem ({x}, {y1}, {y2}) crosses {p:?}"
            );
        }
    }
    assert!(checked > 0);
}

#[test]
fn print_interstaff_hairpin_clearance_crosses_system_breaks() {
    use acorde_core::{Clef, Duration, HairpinKind, Measure, Note, Pitch, Staff, Step};
    let mut score = Score::new("cross-system interstaff wedge", 120, 4, 4, 0, 2);
    for (index, measure) in score.parts[0].staves[0].measures.iter_mut().enumerate() {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
        if index == 0 {
            measure.voices[0][0].hairpin_start = Some(HairpinKind::Crescendo);
        } else {
            measure.voices[0][0].hairpin_end = true;
        }
    }
    let mut lower = Staff::new(Clef::Bass);
    for _ in 0..2 {
        let mut bar = Measure::empty(4, 4);
        bar.voices[0] = vec![Note::new(Pitch::new(Step::G, 5), Duration::Whole)];
        lower.measures.push(bar);
    }
    score.parts[0].staves.push(lower);
    let layout = compute_print_layout(&score, &{
        let mut value = PrintConfig::default();
        value.measures_per_system = 1;
        value
    })
    .unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    let svg = pages.join("");
    let paths: Vec<Vec<f32>> = svg
        .split(r#"class="acorde-hairpin""#)
        .skip(1)
        .map(|tag| {
            tag.split_once(r#"d=""#)
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap()
                .split(['M', 'L', ',', ' '])
                .filter_map(|s| s.parse().ok())
                .collect()
        })
        .collect();
    let heads: Vec<f32> = svg
        .split(r#"class="acorde-notehead""#)
        .skip(1)
        .map(|tag| svg_attribute_f32(tag, "cy"))
        .collect();
    assert_eq!(paths.len(), 2);
    assert_eq!(heads.len(), 4);
    for (row, path) in paths.iter().enumerate() {
        assert_eq!(path.len(), 8);
        let bottom = path[1].max(path[3]).max(path[5]).max(path[7]);
        assert!(
            heads[row * 2 + 1] > bottom,
            "system {row}: lower head {}, wedge {path:?}",
            heads[row * 2 + 1]
        );
    }
}

#[test]
fn part_labels_stay_clear_of_the_paper_edge() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/openscore_lieder_webern_so_ich_traurig_bin.mxl"
    );
    let bytes = std::fs::read(fixture).expect("pinned CC0 fixture");
    let score = acorde_io::parse_mxl(&bytes).expect("MXL import");
    let layout = compute_print_layout(&score, &PrintConfig::default()).expect("A4 layout");
    let pages = render_print_page_svgs(&score, &layout).expect("physical page SVGs");
    // "Gesang\nVoice" prints as two lines rather than one run-on label.
    assert!(pages[0].contains(">Gesang</text>"));
    assert!(pages[0].contains(">Voice</text>"));
    for label in pages[0].split(r#"class="acorde-print-part-label""#).skip(1) {
        let text = label.split_once('>').unwrap().1.split('<').next().unwrap();
        // 4 px/mm; right-aligned text at up to 0.6 em per glyph.
        let left_mm = (svg_attribute_f32(label, "x")
            - 0.6 * svg_attribute_f32(label, "font-size") * text.chars().count() as f32)
            / 4.0;
        assert!(
            left_mm >= 2.99,
            "{text} starts {left_mm} mm from the paper edge"
        );
    }
}

#[test]
fn three_staff_webern_keeps_readable_staff_space_on_two_a4_pages() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/openscore_lieder_webern_so_ich_traurig_bin.mxl"
    );
    let score = acorde_io::parse_mxl(&std::fs::read(fixture).unwrap()).unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.system_break_strategy = PrintSystemBreakStrategy::NotationDensity;
        value
    };
    let layout = compute_print_layout(&score, &config).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    assert_eq!(pages.len(), 2);
    assert!(
        pages
            .iter()
            .any(|page| page.contains("äusserst zart</text>"))
    );
    assert_eq!(
        layout
            .pages
            .iter()
            .map(|page| page.systems.len())
            .sum::<usize>(),
        5
    );
    for page in &pages {
        let staff_lines = page
            .split(r#"class="acorde-staff-line""#)
            .skip(1)
            .take(5)
            .map(|line| svg_attribute_f32(line, "y1"))
            .collect::<Vec<_>>();
        assert_eq!(staff_lines.len(), 5);
        let space_mm = (staff_lines[1] - staff_lines[0]).abs() / 4.0;
        assert!(space_mm >= 1.65, "three-staff space is {space_mm:.2} mm");
    }
}

#[test]
fn five_staff_aloha_does_not_gain_pages_from_three_staff_clearance() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/openscore_lieder_aloha_oe.mxl"
    );
    let score = acorde_io::parse_mxl(&std::fs::read(fixture).unwrap()).unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.system_break_strategy = PrintSystemBreakStrategy::NotationDensity;
        value
    };
    let layout = compute_print_layout(&score, &config).unwrap();
    assert_eq!(layout.pages.len(), 3);
    assert_eq!(
        layout
            .pages
            .iter()
            .map(|page| page.systems.len())
            .sum::<usize>(),
        6
    );
}

#[test]
fn five_staff_omr_without_lyrics_can_use_four_readable_a4_systems() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/openscore_omr_score_1036.mscz"
    );
    let import = acorde_io::parse_mscz_with_report(&std::fs::read(fixture).unwrap()).unwrap();
    assert!(import.diagnostics.is_empty());
    // The fixed Verovio comparison gives both engines this MusicXML conversion.
    let xml = acorde_io::serialize_musicxml(&import.score).unwrap();
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 8;
        value.system_break_strategy = PrintSystemBreakStrategy::NotationDensity;
        value
    };
    let three_systems = {
        let mut value = config.clone();
        value.systems_per_page = Some(3);
        value
    };
    assert!(compute_print_layout(&score, &three_systems).is_ok());
    let layout = compute_print_layout(&score, &config).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    assert_eq!(pages.len(), 2);
    assert_eq!(
        layout
            .pages
            .iter()
            .map(|page| page.systems.len())
            .sum::<usize>(),
        4
    );
    assert_eq!(
        pages
            .iter()
            .map(|page| page.matches(r#"class="acorde-notehead""#).count())
            .sum::<usize>(),
        119
    );
    for page in &pages {
        let staff_lines = page
            .split(r#"class="acorde-staff-line""#)
            .skip(1)
            .take(5)
            .map(|line| svg_attribute_f32(line, "y1"))
            .collect::<Vec<_>>();
        assert_eq!(staff_lines.len(), 5);
        let space_mm = (staff_lines[1] - staff_lines[0]).abs() / 4.0;
        assert!(space_mm >= 1.79, "five-staff space is {space_mm:.2} mm");
    }
    let constrained_labels = pages
        .iter()
        .flat_map(|page| page.split(r#"class="acorde-print-part-label""#).skip(1))
        .filter(|label| label.contains("textLength="))
        .collect::<Vec<_>>();
    assert_eq!(constrained_labels.len(), 6);
    for label in constrained_labels {
        let left_mm =
            (svg_attribute_f32(label, "x") - svg_attribute_f32(label, "textLength")) / 4.0;
        assert!(
            left_mm >= 2.99,
            "part label starts {left_mm} mm from paper edge"
        );
    }
}

#[test]
fn five_staff_lyrics_keep_conservative_density_with_eight_measure_cap() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/openscore_lieder_aloha_oe.mxl"
    );
    let score = acorde_io::parse_mxl(&std::fs::read(fixture).unwrap()).unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 8;
        value.system_break_strategy = PrintSystemBreakStrategy::NotationDensity;
        value
    };
    let layout = compute_print_layout(&score, &config).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    assert!(pages.iter().any(|page| page.contains("solo</text>")));
    assert!(pages.len() <= 3);
    for page in &pages {
        let staff_lines: Vec<_> = page
            .split("class=\"acorde-staff-line\"")
            .skip(1)
            .map(|line| svg_attribute_f32(line, "y1"))
            .collect();
        for class in ["acorde-lyric", "acorde-lyric-verse"] {
            for element in page.split(&format!("class=\"{class}\"")).skip(1) {
                let y = svg_attribute_f32(element, "y");
                let size = svg_attribute_f32(element, "font-size");
                assert!(size >= 12.0, "five-staff lyrics below 3 mm: {size}");
                assert!(
                    staff_lines
                        .iter()
                        .all(|line| *line < y - size || *line > y + size * 0.25),
                    "lyric at {y} crosses a staff line"
                );
            }
        }
    }
    assert_eq!(
        pages
            .iter()
            .map(|page| page.matches(r#"class="acorde-notehead""#).count())
            .sum::<usize>(),
        646
    );
    assert_eq!(
        pages
            .iter()
            .map(|page| page.matches(r#"class="acorde-tie""#).count())
            .sum::<usize>(),
        2
    );
    assert_eq!(
        pages
            .iter()
            .map(|page| {
                page.matches(r#"class="acorde-lyric""#).count()
                    + page.matches(r#"class="acorde-lyric-verse""#).count()
            })
            .sum::<usize>(),
        146
    );
}

/// A page that asks for a print resource the renderer cannot reproduce fails with the page and
/// the resource named, instead of rendering a page that silently lacks it.
#[test]
fn print_resources_without_a_reproducible_renderer_are_refused_by_name() {
    let score =
        acorde_io::parse_musicxml(include_str!("../../../tests/fixtures/simple.musicxml")).unwrap();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let base = serde_json::to_value(&layout).unwrap();
    let image = serde_json::json!({"resource_key": "logo", "alt_text": "logo",
        "x_mm": 1.0, "y_mm": 1.0, "width_mm": 5.0, "height_mm": 5.0});
    let frame = serde_json::json!({"x_mm": 1.0, "y_mm": 1.0, "width_mm": 5.0,
        "height_mm": 5.0, "stroke_width_mm": 0.2});
    let cases: [(&str, &str, serde_json::Value); 6] = [
        (
            "color_policy",
            "color preservation",
            serde_json::json!("Preserve"),
        ),
        (
            "crop_mark_policy",
            "crop marks",
            serde_json::json!("BleedEdges"),
        ),
        (
            "glyph_resources",
            "glyph resource",
            serde_json::json!({"HostProvided": "font"}),
        ),
        (
            "publication/image_resources",
            "image resource",
            serde_json::json!([image]),
        ),
        (
            "publication/frames",
            "publication frame",
            serde_json::json!([frame]),
        ),
        (
            "publication/title",
            "invalid XML publication text",
            serde_json::json!("a\u{1}"),
        ),
    ];
    for (field, message, value) in cases {
        let mut edited = base.clone();
        let pointer = format!("/pages/0/{field}");
        *edited
            .pointer_mut(&pointer)
            .unwrap_or_else(|| panic!("{pointer} missing")) = value;
        let edited: acorde_layout::PrintLayoutResult =
            serde_json::from_value(edited).unwrap_or_else(|error| panic!("{field}: {error}"));
        let error = render_print_page_svgs(&score, &edited).expect_err(field);
        let shown = error.to_string();
        assert!(
            shown.contains(message) && shown.contains("page 0"),
            "{field}: {shown}"
        );
    }
    let mut empty = layout.clone();
    empty.pages.clear();
    let error = render_print_page_svgs(&score, &empty).unwrap_err();
    assert!(error.to_string().contains("page"), "{error}");
}

/// Frame texts have no page position, so pages leave them in the layout data and still render.
#[test]
fn unpositioned_score_text_does_not_fail_the_page() {
    let mut score =
        acorde_io::parse_musicxml(include_str!("../../../tests/fixtures/simple.musicxml")).unwrap();
    score.texts.push(acorde_core::StyledText::new(
        acorde_core::TextStyle::Generic,
        "Frame note".to_string(),
    ));
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    assert_eq!(layout.pages[0].publication.score_texts, score.texts);
    assert!(!render_print_page_svgs(&score, &layout).unwrap().is_empty());
}

/// Each print error names what it refuses, so a host can show it as is.
#[test]
fn each_print_error_message_names_what_it_refuses() {
    use acorde_render_svg::RenderError;
    let cases = [
        (
            PrintRenderError::from(acorde_layout::PrintLayoutError::InvalidPaperDimensions),
            "invalid print layout: ",
        ),
        (
            PrintRenderError::from(RenderError::EmptyScore),
            "score rendering failed: ",
        ),
        (PrintRenderError::EmptyPages, "contains no pages"),
        (
            PrintRenderError::TooManyPages { count: 300 },
            "300 pages; maximum is 256",
        ),
        (
            PrintRenderError::InvalidSystemMeasures,
            "do not cover the score's visual measures",
        ),
        (
            PrintRenderError::SystemTooShort {
                height_mm: 4.0,
                minimum_mm: 12.5,
            },
            "height 4.00 mm cannot fit legible notation; minimum is 12.50 mm",
        ),
        (PrintRenderError::InternalSvg, "unexpected SVG document"),
    ];
    for (error, expected) in cases {
        let message = error.to_string();
        assert!(message.contains(expected), "{error:?}: {message}");
    }
}

/// A first page whose music starts inside the title block, or labelled systems without room
/// for their labels, is refused rather than drawn overlapping.
#[test]
fn print_pages_refuse_titles_and_part_labels_without_room() {
    use acorde_core::{Duration, Note, Pitch, Score, Step};
    let mut score = Score::new("Sonata", 120, 4, 4, 0, 2);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 5), Duration::Whole)];
    }
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    assert!(render_print_page_svgs(&score, &layout).is_ok());

    let mut crowded = layout.clone();
    crowded.pages[0].publication.title = "Sonata".into();
    crowded.pages[0].publication.is_title_page = false;
    crowded.pages[0].systems[0].top_mm = 4.0;
    match render_print_page_svgs(&score, &crowded) {
        Err(PrintRenderError::UnsupportedResource { kind, .. }) => assert_eq!(kind, "title margin"),
        other => panic!("{:?}", other.map(|pages| pages.len())),
    }

    let mut labelled = layout.clone();
    labelled.pages[0].publication.part_labels = vec![
        serde_json::from_value(serde_json::json!({
            "part_index": 0, "name": "Violin", "short_name": "Vn."
        }))
        .unwrap(),
    ];
    labelled.pages[0].content_left_mm = 4.0;
    match render_print_page_svgs(&score, &labelled) {
        Err(PrintRenderError::UnsupportedResource { kind, .. }) => {
            assert_eq!(kind, "part-label margin")
        }
        other => panic!("{:?}", other.map(|pages| pages.len())),
    }
}

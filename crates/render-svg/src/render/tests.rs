#[test]
fn cross_system_ties_use_each_system_edges() {
    use acorde_core::{Duration, Note, Pitch, Score, Step};
    let mut score = Score::new("Tie", 120, 4, 4, 0, 2);
    let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    first.tie_start = true;
    let mut second = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    second.tie_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![first];
    score.parts[0].staves[0].measures[1].voices[0] = vec![second];
    let points = FromIterator::from_iter([
        ((0, 0, 0, 0, 0), (50.0, 40.0, true, 0)),
        ((0, 0, 1, 0, 0), (110.0, 100.0, true, 1)),
    ]);
    let mut svg = String::new();
    super::render_ties(
        &mut svg,
        &score,
        &points,
        &Default::default(),
        &[(10.0, 180.0), (73.0, 200.0)],
        10.0,
    );
    let paths: Vec<_> = svg.split("<path ").skip(1).collect();
    assert_eq!(paths.len(), 2, "{svg}");
    assert!(paths[0].contains("180.00,"), "{svg}");
    assert!(paths[1].contains("M 73.00,"), "{svg}");
}

#[cfg(feature = "font-metrics")]
#[test]
fn cross_system_slur_resumes_after_the_indented_systems_clef() {
    use acorde_core::{Duration, Note, Pitch, Score, Step};
    let mut score = Score::new("Slur", 120, 4, 4, 0, 2);
    let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    first.slur_start = true;
    let mut second = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    second.slur_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![first];
    score.parts[0].staves[0].measures[1].voices[0] = vec![second];
    let layout = acorde_layout::compute_layout(
        &score,
        &acorde_layout::LayoutConfig {
            measures_per_row: 1,
            ..Default::default()
        },
    );
    let placement = super::PrintRowPlacement {
        row_tops_px: &[200.0, 500.0],
        row_width_factors: &[1.0, 0.8],
        row_left_offsets_px: &[0.0, 100.0],
        canvas_height_px: 900.0,
        row_staff_gaps_u: None,
        row_lyric_baselines_u: None,
    };
    let config = crate::SvgRenderConfig::new(crate::SvgRenderOptions::default());
    let (svg, _) =
        super::build_svg_with_metadata_placement(&score, &layout, &config, Some(&placement), None)
            .unwrap();
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let staff_lines = doc
        .descendants()
        .filter(|node| node.attribute("class") == Some("acorde-staff-line"))
        .collect::<Vec<_>>();
    let second_staff_x = staff_lines[5]
        .attribute("x1")
        .unwrap()
        .parse::<f32>()
        .unwrap();
    let slurs = doc
        .descendants()
        .filter(|node| node.attribute("class") == Some("acorde-slur"))
        .collect::<Vec<_>>();
    assert_eq!(slurs.len(), 2);
    let path = slurs[1].attribute("d").unwrap();
    let start_x = path
        .strip_prefix("M ")
        .unwrap()
        .split(',')
        .next()
        .unwrap()
        .parse::<f32>()
        .unwrap();
    // It resumes after the indented system's clef, not across it, and still
    // before the note it ends on.
    let end_x = path
        .split(' ')
        .nth(4)
        .and_then(|point| point.split(',').next())
        .and_then(|x| x.parse::<f32>().ok())
        .unwrap();
    assert!(start_x > second_staff_x + 20.0, "{path} {second_staff_x}");
    assert!(start_x < end_x, "{path}");
}

#[test]
fn repeat_marks_keep_visible_print_gaps_between_ink() {
    use acorde_core::Barline;
    use quick_xml::{Reader, events::Event};
    for kind in [
        Barline::RepeatStart,
        Barline::RepeatEnd,
        Barline::RepeatBoth,
    ] {
        let mut svg = String::new();
        super::write_barline(&mut svg, &kind, 100.0, 0.0, 40.0, &[(0.0, 40.0)], 10.0);
        let mut reader = Reader::from_str(&svg);
        let mut lines = Vec::new();
        let mut dots = Vec::new();
        loop {
            match reader.read_event().unwrap() {
                Event::Empty(element) => {
                    let value = |key: &str| -> f32 {
                        element
                            .attributes()
                            .map(Result::unwrap)
                            .find(|attr| attr.key.as_ref() == key)
                            .unwrap()
                            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                            .unwrap()
                            .parse()
                            .unwrap()
                    };
                    match element.name().as_ref() {
                        "line" => lines.push((value("x1"), value("stroke-width") / 2.0)),
                        "circle" => dots.push((value("cx"), value("r"))),
                        _ => {}
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        assert_eq!(dots.len(), if kind == Barline::RepeatBoth { 4 } else { 2 });
        for &(cx, radius) in &dots {
            assert!(radius >= 1.5);
            for &(x, half_width) in &lines {
                // At 1.8 mm staff space, this leaves at least 0.34 mm of white.
                assert!((cx - x).abs() - radius - half_width >= 1.89);
            }
        }
        for (i, &(x, half_width)) in lines.iter().enumerate() {
            for &(other, other_half) in &lines[i + 1..] {
                assert!((x - other).abs() - half_width - other_half >= 1.9);
            }
        }
    }
}

#[test]
fn text_render_reports_when_no_horizontal_gap_remains() {
    let mut measure = acorde_core::Measure::empty(4, 4);
    measure.texts.push({
        let mut value =
            acorde_core::StyledText::new(acorde_core::TextStyle::Expression, "a long instruction");
        value.placement = Some("above".into());
        value
    });
    let mut svg = String::new();
    let clear = super::render_measure_text(
        &mut svg,
        &measure,
        0,
        0,
        0,
        4.0,
        10.0,
        0.0,
        200.0,
        20.0,
        10.0,
        false,
        1.0,
        &Default::default(),
        &[],
        &[(10.0, 138.0)],
        None,
        &[],
        false,
    )
    .unwrap();
    assert!(!clear);
}

#[test]
fn text_gap_selects_nearest_available_side_and_reports_no_room() {
    assert_eq!(
        super::nearest_text_gap(5.0, 0.0, 12.0, vec![(3.0, 7.0)]),
        Some(3.0)
    );
    assert_eq!(
        super::nearest_text_gap(6.0, 0.0, 12.0, vec![(3.0, 7.0), (6.0, 10.0)]),
        Some(3.0)
    );
    assert_eq!(
        super::nearest_text_gap(8.0, 0.0, 12.0, vec![(3.0, 7.0), (6.0, 10.0)]),
        Some(10.0)
    );
    assert_eq!(
        super::nearest_text_gap(5.0, 0.0, 12.0, vec![(-1.0, 13.0)]),
        None
    );
}
use super::{
    MeasureSemanticAnnotationKinds, Note, OwnedTabTechniqueSegment, accidental_footprint_u,
    build_svg, content_horizontal_margins, measure_text_beat_x, measure_text_width_u,
    note_anchor_y, note_notation_footprint_u, render_articulation,
    render_measure_semantic_annotations, render_measure_text, resolve_adjacent_event_spacing,
    resolve_cross_voice_event_spacing, resolve_span_lane_offsets,
    resolve_tab_technique_lane_offsets, span_lane_baseline, tab_note_y, tab_technique_control_y,
};
use crate::SvgRenderOptions;
use acorde_core::{
    Articulation, ChordSymbol, Duration, Dynamic, GuitarTechnique, HairpinKind, Lyric, Measure,
    NotationSpanner, NotationSpannerKind, NoteAddr, NoteHead, OttavaKind, Pitch, Score, Step,
    StyledText, TabPosition, TablatureConfig, TextStyle,
};
use acorde_layout::{LayoutConfig, SpanMark, compute_layout};
use std::collections::HashMap;

#[test]
fn bowing_signs_remain_upright_above_and_below_the_staff() {
    for dir in [-1.0, 1.0] {
        for (mark, up_bow) in [(Articulation::UpBow, true), (Articulation::DownBow, false)] {
            let mut svg = String::new();
            render_articulation(&mut svg, &mark, 10.0, 20.0, dir, 2.0);
            let doc = roxmltree::Document::parse(&svg).unwrap();
            let points = path_points(doc.root_element().attribute("d").unwrap());
            let low = points.iter().map(|p| p.1).fold(f32::MIN, f32::max);
            // Both signs reach down on their axis (up-bow) or on two legs beside it (down-bow).
            let on_axis = points
                .iter()
                .filter(|p| p.1 > low - 0.2)
                .all(|p| (p.0 - 10.0).abs() < 0.5);
            assert_eq!(on_axis, up_bow, "{mark:?} must stay upright: {points:?}");
        }
    }
}

/// Every coordinate pair of an outline path.
fn path_points(d: &str) -> Vec<(f32, f32)> {
    d.split_whitespace()
        .filter_map(|token| {
            let (x, y) = token.split_once(',')?;
            Some((x.parse().ok()?, y.parse().ok()?))
        })
        .collect()
}

#[test]
fn measured_accidentals_reserve_only_the_left_side_of_the_anchor() {
    let mut score = Score::new("spacing", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Half),
        Note::new(Pitch::new(Step::D, 4), Duration::Half),
    ];
    let empty = HashMap::new();
    let plain = super::measured_columns(&score, 0, 4.0, &empty, &empty);
    let accidental = FromIterator::from_iter([((0, 0, 0, 0, 0, 0), 1)]);
    let marked = super::measured_columns(&score, 0, 4.0, &accidental, &empty);
    // An accidental on the first note increases the opening clearance,
    // while the distance to the following unaltered note stays identical.
    assert!(marked.lead_with_room(0.0) > plain.lead_with_room(0.0));
    assert_eq!(marked.gaps, plain.gaps);
}

#[test]
fn interleaved_staves_share_rhythmic_columns_without_full_head_gaps_between_staves() {
    let mut score = Score::new("polyrhythm", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = (0..4)
        .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
        .collect();
    let mut lower = acorde_core::Staff::new(acorde_core::Clef::Bass);
    let mut bar = Measure::empty(4, 4);
    bar.voices[0] = (0..6)
        .map(|_| {
            let mut n = Note::new(Pitch::new(Step::C, 3), Duration::Quarter);
            n.tuplet = Some(acorde_core::TupletInfo {
                actual_notes: 3,
                normal_notes: 2,
            });
            n
        })
        .collect();
    lower.measures.push(bar);
    score.parts[0].staves.push(lower);
    let empty = HashMap::new();
    let split = super::measured_columns(&score, 0, 4.0, &empty, &empty);
    // Every pair of consecutive notes on either actual staff retains the
    // required head clearance, even with another staff's onset between them.
    for step in [1.0, 2.0 / 3.0] {
        let mut beat = 0.0;
        while beat + step < 4.0 - 1e-8 {
            let gap: f32 = split
                .onsets
                .iter()
                .zip(&split.gaps)
                .filter(|(t, _)| **t >= beat - 1e-8 && **t < beat + step - 1e-8)
                .map(|(_, g)| g.minimum_mm)
                .sum();
            assert!(gap >= 1.47 - 1e-5);
            beat += step;
        }
    }
    let lower = score.parts[0].staves.pop().unwrap();
    score.parts[0].staves[0].measures[0].voices[1] = lower.measures[0].voices[0].clone();
    let combined = super::measured_columns(&score, 0, 4.0, &empty, &empty);
    assert_eq!(split.onsets, combined.onsets);
    assert!(split.spacing().minimum_mm < combined.spacing().minimum_mm);
}

#[test]
fn figured_bass_standalone_accidental_uses_music_symbol() {
    let mut measure = Measure::empty(4, 4);
    measure.figured_bass.push({
        let mut value = acorde_core::FiguredBassFigure::default();
        value.prefix = Some("sharp".into());
        value
    });
    assert_eq!(
        super::figured_bass_display_text(&measure).as_deref(),
        Some("♯")
    );
}

#[test]
fn figured_bass_raised_and_augmented_suffixes_print_as_signs() {
    // Corelli, op. 1 no. 6 (a v28 print holdout failure): MusicXML's
    // `backslash` and `cross` suffixes were printed as the words.
    let mut measure = Measure::empty(4, 4);
    for (number, suffix) in [("6", "backslash"), ("4", "cross"), ("5", "slash")] {
        let mut value = acorde_core::FiguredBassFigure::default();
        value.number = number.into();
        value.suffix = Some(suffix.into());
        measure.figured_bass.push(value);
    }
    assert_eq!(
        super::figured_bass_display_text(&measure).as_deref(),
        Some("6\\ 4+ 5/")
    );
}

#[test]
fn hairpin_gap_does_not_expand_without_an_adjacent_hairpin() {
    let mut score = Score::new("ordinary", 120, 4, 4, 0, 1);
    let mut lower = acorde_core::Staff::new(acorde_core::Clef::Bass);
    let mut bar = Measure::empty(4, 4);
    bar.voices[0] = vec![Note::new(Pitch::new(Step::A, 5), Duration::Half)];
    lower.measures.push(bar);
    score.parts[0].staves.push(lower);
    let layout = compute_layout(&score, &LayoutConfig::default());
    assert_eq!(
        super::required_hairpin_staff_gap(&score, &layout, 10.0),
        10.0
    );
    let notes = &mut score.parts[0].staves[0].measures[0].voices[0];
    *notes = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Half),
        Note::new(Pitch::new(Step::D, 4), Duration::Half),
    ];
    notes[0].hairpin_start = Some(HairpinKind::Crescendo);
    notes[0].hairpin_above = Some(true);
    notes[1].hairpin_end = true;
    let layout = compute_layout(&score, &LayoutConfig::default());
    assert_eq!(
        super::required_hairpin_staff_gap(&score, &layout, 10.0),
        10.0
    );
}

#[test]
fn direction_beat_tracks_reflowed_note_spacing() {
    let mut measure = Measure::empty(4, 4);
    measure.voices[0] = (0..4)
        .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
        .collect();
    let note_points = FromIterator::from_iter([
        ((0, 0, 0, 0, 0), (100.0, 200.0, true, 0)),
        ((0, 0, 0, 0, 1), (142.0, 200.0, true, 0)),
        ((0, 0, 0, 0, 2), (187.0, 200.0, true, 0)),
        ((0, 0, 0, 0, 3), (221.0, 200.0, true, 0)),
    ]);
    assert_eq!(
        measure_text_beat_x(&measure, 0, 0, 0, 1.0, &note_points, None),
        Some(142.0)
    );
    assert_eq!(
        measure_text_beat_x(&measure, 0, 0, 0, 0.5, &note_points, None),
        Some(121.0)
    );
}

#[test]
fn print_direction_uses_beat_anchor_instead_of_measure_start() {
    let mut measure = Measure::empty(4, 4);
    measure.voices[0] = (0..2)
        .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
        .collect();
    measure.texts.push({
        let mut value = StyledText::new(TextStyle::Expression, "L.H.");
        value.position_beats = Some(1.0);
        value.placement = Some("above".into());
        value
    });
    let note_points = FromIterator::from_iter([
        ((0, 0, 0, 0, 0), (100.0, 200.0, true, 0)),
        ((0, 0, 0, 0, 1), (160.0, 200.0, true, 0)),
    ]);
    let mut body = String::new();
    render_measure_text(
        &mut body,
        &measure,
        0,
        0,
        0,
        4.0,
        100.0,
        90.0,
        200.0,
        200.0,
        10.0,
        false,
        3.0,
        &note_points,
        &[],
        &[],
        None,
        &[],
        false,
    )
    .expect("positioned print direction renders");
    let text_x = body
        .split("class=\"acorde-measure-text")
        .nth(1)
        .and_then(|value| value.split(" x=\"").nth(1))
        .and_then(|value| value.split('"').next())
        .and_then(|value| value.parse::<f32>().ok())
        .expect("direction x coordinate");
    assert!((text_x - 160.0).abs() < 0.01, "{body}");
}

#[test]
fn technique_and_ornament_marks_have_visible_svg_geometry() {
    let visible = [
        (Articulation::Tap, "acorde-tap"),
        (Articulation::LeftHandTap, "acorde-left-hand-tap"),
        (Articulation::Vibrato, "acorde-vibrato"),
        (Articulation::Staccato, "acorde-staccato"),
        (Articulation::Staccatissimo, "acorde-staccatissimo"),
        (Articulation::Accent, "acorde-accent"),
        (Articulation::Marcato, "acorde-accent"),
        (Articulation::Tenuto, "acorde-tenuto"),
        (Articulation::BreathMark, "acorde-breath-mark"),
        (Articulation::Caesura, "acorde-caesura"),
        (Articulation::DownBow, "acorde-down-bow"),
        (Articulation::UpBow, "acorde-up-bow"),
        (Articulation::Harmonic, "acorde-harmonic"),
        (Articulation::OpenString, "acorde-open-string"),
        (Articulation::Stopped, "acorde-stopped"),
        (Articulation::SnapPizzicato, "acorde-snap-pizzicato"),
        (Articulation::Fermata, "acorde-fermata"),
        (Articulation::Mordent, "acorde-mordent"),
        (Articulation::InvertedMordent, "acorde-inverted-mordent"),
        (Articulation::Shake, "acorde-shake"),
        (Articulation::Turn, "acorde-turn"),
        (Articulation::InvertedTurn, "acorde-inverted-turn"),
        (Articulation::Trill, "acorde-trill"),
        (Articulation::Tremolo(3), "acorde-tremolo"),
    ];
    for (mark, class) in visible {
        let mut svg = String::new();
        render_articulation(&mut svg, &mark, 100.0, 50.0, -1.0, 10.0);
        assert!(svg.contains(class), "{mark:?} lost its SVG class: {svg}");
        assert!(
            !svg.contains("NaN") && !svg.contains("inf"),
            "{mark:?}: {svg}"
        );
    }

    for mark in [
        Articulation::Scoop,
        Articulation::Plop,
        Articulation::Doit,
        Articulation::Falloff,
    ] {
        let mut svg = String::new();
        render_articulation(&mut svg, &mark, 100.0, 50.0, -1.0, 10.0);
        assert!(svg.is_empty(), "{mark:?} must be drawn by chord lines");
    }
}

#[test]
fn an_accent_is_a_wedge_opening_to_the_left() {
    // German, "My Song Is of the Sturdy North" (v81 print holdout): accents were
    // drawn as upright carets, which read as marcato marks.
    for dir in [-1.0, 1.0] {
        let mut svg = String::new();
        render_articulation(&mut svg, &Articulation::Accent, 100.0, 50.0, dir, 10.0);
        let d = svg.split("d=\"").nth(1).and_then(|d| d.split('"').next());
        let points = path_points(d.expect("the accent is a path"));
        let edge = |f: fn(f32, f32) -> f32| points.iter().map(|p| p.0).reduce(f).unwrap();
        let (left, right) = (edge(f32::min), edge(f32::max));
        let near = |x: f32| {
            let ys = || points.iter().filter(|p| (p.0 - x).abs() < 1.5).map(|p| p.1);
            (
                ys().reduce(f32::min).unwrap(),
                ys().reduce(f32::max).unwrap(),
            )
        };
        let ((left_top, left_bottom), (right_top, right_bottom)) = (near(left), near(right));
        assert!(
            left_bottom - left_top > 3.0 * (right_bottom - right_top),
            "the accent's point must face right: {svg}"
        );
        assert!(
            (left_top + left_bottom - right_top - right_bottom).abs() < 0.5,
            "the accent's arms must open evenly to the left: {svg}"
        );
    }
}

#[test]
fn fermata_and_tremolo_render_above_and_below_with_bounded_strokes() {
    let mut above = String::new();
    let mut below = String::new();
    render_articulation(&mut above, &Articulation::Fermata, 100.0, 50.0, -1.0, 10.0);
    render_articulation(&mut below, &Articulation::Fermata, 100.0, 50.0, 1.0, 10.0);
    assert_ne!(above, below);
    assert!(above.contains("acorde-fermata") && below.contains("acorde-fermata"));

    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.articulations.push(Articulation::Tremolo(9));
    let mut strokes = String::new();
    super::write_stem_tremolo(&mut strokes, &note, 100.0, 50.0, true, 10.0);
    assert!(strokes.contains("data-strokes=\"4\""));
    assert_eq!(strokes.matches(" Z").count(), 4);
}

#[test]
fn adjacent_event_spacing_is_pitch_aware_and_atomic() {
    let notes = vec![
        Note::new(Pitch::with_alter(Step::C, 5, 1), Duration::Quarter),
        Note::new(Pitch::with_alter(Step::D, 5, -1), Duration::Quarter),
    ];

    let mut positions = [0.0, 1.0];
    resolve_adjacent_event_spacing(&notes, &mut positions, 0.0, 30.0, 10.0);
    assert!(positions[1] > 1.0);

    let mut tight_positions = [0.0, 1.0];
    resolve_adjacent_event_spacing(&notes, &mut tight_positions, 0.0, 1.1, 10.0);
    assert_eq!(tight_positions, [0.0, 1.0]);
}

#[test]
fn shared_lyric_lane_moves_overlapping_voice_text_downward() {
    let mut measure = Measure::empty(4, 4);
    for voice in measure.voices.iter_mut().take(2) {
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        note.lyric = Some(Lyric {
            placement_above: None,
            text: "same lyric".into(),
            syllabic: "single".into(),
            extend: false,
        });
        *voice = vec![note];
    }
    let mut note_points = super::NotePointMap::default();
    note_points.insert((0, 0, 0, 0, 0), (100.0, 200.0, true, 0));
    note_points.insert((0, 0, 0, 1, 0), (100.0, 200.0, false, 0));
    assert_eq!(measure.voices[1].len(), 1);
    assert!(measure.voices[1][0].lyric.is_some());
    assert!(note_points.contains_key(&(0, 0, 0, 1, 0)));
    let mut body = String::new();
    render_measure_semantic_annotations(
        &mut body,
        &measure,
        0,
        0,
        0,
        &note_points,
        24.0,
        MeasureSemanticAnnotationKinds {
            lyrics: true,
            dynamics_and_chords: false,
            articulations: false,
        },
    )
    .expect("shared lyrics render");
    let lyric_ys = body
        .match_indices("class=\"acorde-lyric\"")
        .map(|(index, _)| {
            body[index..]
                .split(" y=\"")
                .nth(1)
                .and_then(|value| value.split('"').next())
                .and_then(|value| value.parse::<f32>().ok())
                .expect("lyric y")
        })
        .collect::<Vec<_>>();
    assert_eq!(lyric_ys.len(), 2, "{body}");
    assert!((lyric_ys[0] - lyric_ys[1]).abs() >= 23.0);
}

#[test]
fn shared_dynamic_and_chord_lanes_separate_overlapping_voice_text() {
    let mut measure = Measure::empty(4, 4);
    for voice in measure.voices.iter_mut().take(2) {
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        note.dynamic = Some(Dynamic::Mf);
        note.chord_symbol = Some({
            let mut value = ChordSymbol::default();
            value.root = "C".into();
            value.kind = "major".into();
            value
        });
        *voice = vec![note];
    }
    let mut note_points = super::NotePointMap::default();
    note_points.insert((0, 0, 0, 0, 0), (100.0, 200.0, true, 0));
    note_points.insert((0, 0, 0, 1, 0), (100.0, 200.0, true, 0));
    let mut body = String::new();
    render_measure_semantic_annotations(
        &mut body,
        &measure,
        0,
        0,
        0,
        &note_points,
        24.0,
        MeasureSemanticAnnotationKinds {
            lyrics: false,
            dynamics_and_chords: true,
            articulations: false,
        },
    )
    .expect("shared dynamic/chord render");
    for class in ["acorde-dynamic", "acorde-chord-symbol"] {
        let ys = body
            .match_indices(&format!("class=\"{class}\""))
            .map(|(index, _)| {
                body[index..]
                    .split(" y=\"")
                    .nth(1)
                    .and_then(|value| value.split('\"').next())
                    .and_then(|value| value.parse::<f32>().ok())
                    .expect("annotation y")
            })
            .collect::<Vec<_>>();
        assert_eq!(ys.len(), 2, "{body}");
        assert!((ys[0] - ys[1]).abs() >= 23.0, "{class}: {body}");
    }
}

#[test]
fn shared_semantic_lane_separates_dynamic_and_articulation() {
    let mut measure = Measure::empty(4, 4);
    let mut dynamic = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    dynamic.dynamic = Some(Dynamic::Mf);
    measure.voices[0] = vec![dynamic];
    let mut articulation = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    articulation.articulations.push(Articulation::Staccato);
    measure.voices[1] = vec![articulation];

    let note_points = FromIterator::from_iter([
        ((0, 0, 0, 0, 0), (100.0, 200.0, true, 0)),
        ((0, 0, 0, 1, 0), (100.0, 132.8, true, 0)),
    ]);
    let mut body = String::new();
    render_measure_semantic_annotations(
        &mut body,
        &measure,
        0,
        0,
        0,
        &note_points,
        24.0,
        MeasureSemanticAnnotationKinds::ALL,
    )
    .expect("shared semantic annotations render");

    let dynamic_y = body
        .split("class=\"acorde-dynamic\"")
        .nth(1)
        .and_then(|value| value.split(" y=\"").nth(1))
        .and_then(|value| value.split('"').next())
        .and_then(|value| value.parse::<f32>().ok())
        .expect("dynamic y");
    let articulation_y = body
        .split("class=\"acorde-articulation")
        .nth(1)
        .and_then(|value| value.split(" cy=\"").nth(1))
        .and_then(|value| value.split('"').next())
        .and_then(|value| value.parse::<f32>().ok())
        .expect("articulation y");
    assert!((dynamic_y - articulation_y).abs() >= 23.0, "{body}");
}

#[test]
fn measure_text_escapes_resolved_annotation_obstacle() {
    let mut measure = Measure::empty(4, 4);
    measure
        .texts
        .push(StyledText::new(TextStyle::Expression, "dolce"));
    let obstacle = {
        let mut value = acorde_layout::GlyphPlacement::default();
        value.resource_key = "resolved-dynamic".into();
        value.metrics = {
            let mut value = acorde_layout::GlyphMetrics::default();
            value.advance_mm = 0.0;
            value.left_mm = 0.0;
            value.top_mm = -18.72;
            value.width_mm = 60.0;
            value.height_mm = 21.6;
            value
        };
        value.x_mm = 10.0;
        value.y_mm = 51.2;
        value.priority = 1;
        value
    };
    let mut body = String::new();
    render_measure_text(
        &mut body,
        &measure,
        0,
        0,
        0,
        4.0,
        10.0,
        0.0,
        200.0,
        100.0,
        24.0,
        false,
        1.0,
        &Default::default(),
        &[obstacle],
        &[],
        None,
        &[],
        false,
    )
    .expect("measure text renders");
    let text_y = body
        .split("class=\"acorde-measure-text")
        .nth(1)
        .and_then(|value| value.split(" y=\"").nth(1))
        .and_then(|value| value.split('"').next())
        .and_then(|value| value.parse::<f32>().ok())
        .expect("measure text y");
    assert!(text_y < 51.2, "{body}");
}

#[test]
fn shared_articulation_lane_separates_overlapping_voice_marks() {
    let mut measure = Measure::empty(4, 4);
    for voice in measure.voices.iter_mut().take(2) {
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        note.articulations.push(Articulation::Staccato);
        *voice = vec![note];
    }
    let mut note_points = super::NotePointMap::default();
    note_points.insert((0, 0, 0, 0, 0), (100.0, 200.0, true, 0));
    note_points.insert((0, 0, 0, 1, 0), (100.0, 200.0, true, 0));
    let mut body = String::new();
    render_measure_semantic_annotations(
        &mut body,
        &measure,
        0,
        0,
        0,
        &note_points,
        24.0,
        MeasureSemanticAnnotationKinds {
            lyrics: false,
            dynamics_and_chords: false,
            articulations: true,
        },
    )
    .expect("shared articulation render");
    let articulation_ys = body
        .match_indices("class=\"acorde-articulation")
        .map(|(index, _)| {
            body[index..]
                .split(" cy=\"")
                .nth(1)
                .and_then(|value| value.split('\"').next())
                .and_then(|value| value.parse::<f32>().ok())
                .expect("articulation y")
        })
        .collect::<Vec<_>>();
    assert_eq!(articulation_ys.len(), 2, "{body}");
    assert!((articulation_ys[0] - articulation_ys[1]).abs() >= 23.0);
}

#[test]
fn tab_technique_curves_use_distinct_directions() {
    use acorde_core::GuitarTechnique;

    let hammer = tab_technique_control_y(&GuitarTechnique::HammerOn, 10.0, 12.0, 2.0);
    let pull = tab_technique_control_y(&GuitarTechnique::PullOff, 10.0, 12.0, 2.0);
    assert_eq!(hammer, 8.0);
    assert_eq!(pull, 14.0);
}

#[test]
fn note_anchor_y_applies_authored_vertical_offset_once() {
    let mut note = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    let baseline = note_anchor_y(&note, 0, true, 100.0, 10.0, None);
    note.offset_y = Some(20.0);
    let shifted = note_anchor_y(&note, 0, true, 100.0, 10.0, None);
    assert_eq!(shifted - baseline, 20.0);
}

#[test]
fn tab_anchor_uses_the_first_authored_multi_string_position() {
    let mut note = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    note.tab_positions = vec![
        TabPosition { string: 4, fret: 5 },
        TabPosition { string: 2, fret: 7 },
    ];
    let tab = TablatureConfig {
        lines: 6,
        tuning_midi: vec![64, 59, 55, 50, 45, 40],
        capo: 0,
    };
    assert_eq!(tab_note_y(&note, &tab, 100.0, 10.0), 80.0);
}

#[test]
fn adjacent_accidental_columns_expand_left_content_margin() {
    let mut score = Score::default();
    let refs = vec![(0, 0)];
    score.parts[0].short_name.clear();
    let empty = HashMap::new();
    let plain = content_horizontal_margins(&score, &refs, &empty, &empty, None).0;
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    let mut note = Note::new(Pitch::with_alter(Step::C, 5, 1), Duration::Quarter);
    note.pitches.push(Pitch::with_alter(Step::D, 5, 1));
    voice.push(note);
    let expanded = content_horizontal_margins(&score, &refs, &empty, &empty, None).0;
    assert!(expanded > plain);
}

#[test]
fn measure_text_width_estimate_is_deterministic_and_bounded() {
    assert_eq!(measure_text_width_u("tempo"), 2.8);
    assert_eq!(measure_text_width_u(&"x".repeat(1_000)), 64.0);
}

#[test]
fn wide_noteheads_receive_a_larger_clearance_footprint() {
    let normal = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    let mut cross = normal.clone();
    cross.note_head = NoteHead::Cross;
    let mut normal_positions = [0.0, 1.0];
    resolve_adjacent_event_spacing(
        &[normal.clone(), normal],
        &mut normal_positions,
        0.0,
        30.0,
        10.0,
    );
    let mut cross_positions = [0.0, 1.0];
    resolve_adjacent_event_spacing(
        &[cross.clone(), cross],
        &mut cross_positions,
        0.0,
        30.0,
        10.0,
    );
    assert!(cross_positions[1] > normal_positions[1]);
}

#[test]
fn long_note_annotations_receive_a_larger_clearance_footprint() {
    let plain = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    let mut annotated = plain.clone();
    annotated.lyric = Some(Lyric {
        placement_above: None,
        text: "long-syllable".to_owned(),
        syllabic: "single".to_owned(),
        extend: false,
    });
    let mut plain_positions = [0.0, 1.0];
    resolve_adjacent_event_spacing(
        &[plain.clone(), plain.clone()],
        &mut plain_positions,
        0.0,
        100.0,
        10.0,
    );
    let mut annotated_positions = [0.0, 1.0];
    resolve_adjacent_event_spacing(
        &[annotated, plain],
        &mut annotated_positions,
        0.0,
        100.0,
        10.0,
    );
    assert!(annotated_positions[1] > plain_positions[1]);
}

#[test]
fn multi_string_tab_positions_receive_a_larger_clearance_footprint() {
    use acorde_core::TabPosition;

    let plain = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    let mut tabbed = plain.clone();
    tabbed.tab_positions = vec![
        TabPosition {
            string: 1,
            fret: 12,
        },
        TabPosition {
            string: 2,
            fret: 10,
        },
    ];
    let mut plain_positions = [0.0, 1.0];
    resolve_adjacent_event_spacing(
        &[plain.clone(), plain.clone()],
        &mut plain_positions,
        0.0,
        100.0,
        10.0,
    );
    let mut tab_positions = [0.0, 1.0];
    resolve_adjacent_event_spacing(&[tabbed, plain], &mut tab_positions, 0.0, 100.0, 10.0);
    assert!(tab_positions[1] > plain_positions[1]);
}

#[test]
fn cross_voice_annotation_spacing_is_atomic() {
    let prior = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    let mut current = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
    current.lyric = Some(Lyric {
        placement_above: None,
        text: "a wide lyric".into(),
        syllabic: "single".into(),
        extend: false,
    });
    let prior_events = [(0.0, &prior, 0.0)];

    let mut positions = [1.0];
    resolve_cross_voice_event_spacing(
        &[current.clone()],
        &mut positions,
        &prior_events,
        0.0,
        30.0,
        1.0,
        true,
    );
    assert!(positions[0] > 1.0);

    let mut tight_positions = [1.0];
    resolve_cross_voice_event_spacing(
        &[current],
        &mut tight_positions,
        &prior_events,
        0.0,
        1.1,
        1.0,
        true,
    );
    assert_eq!(tight_positions, [1.0]);
}

#[test]
fn unpitched_display_alter_does_not_reserve_pitched_accidental_width() {
    let mut pitched = Note::new(Pitch::with_alter(Step::C, 5, 1), Duration::Quarter);
    let mut unpitched = pitched.clone();
    unpitched.is_unpitched = true;
    assert!(note_notation_footprint_u(&pitched) > note_notation_footprint_u(&unpitched));
    pitched.is_unpitched = true;
    assert_eq!(
        note_notation_footprint_u(&pitched),
        note_notation_footprint_u(&unpitched)
    );
}

#[test]
fn chord_accidentals_reserve_each_visible_column() {
    let single = Note::new(Pitch::with_alter(Step::C, 5, 1), Duration::Quarter);
    let mut chord = single.clone();
    chord.pitches.push(Pitch::with_alter(Step::D, 5, -1));
    assert!(accidental_footprint_u(&chord) > accidental_footprint_u(&single));

    let mut single_positions = [0.0, 1.0];
    resolve_adjacent_event_spacing(
        &[single.clone(), single.clone()],
        &mut single_positions,
        0.0,
        100.0,
        10.0,
    );
    let mut chord_positions = [0.0, 1.0];
    resolve_adjacent_event_spacing(&[chord, single], &mut chord_positions, 0.0, 100.0, 10.0);
    assert!(chord_positions[1] > single_positions[1]);
}

#[test]
fn interactive_svg_exposes_typed_spanner_stable_identity() {
    let mut score = Score::new("Spanner", 120, 2, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
    ];
    score.spanners.push({
        let mut value = NotationSpanner::new(
            "svg-slur-2".to_string(),
            NotationSpannerKind::Slur,
            NoteAddr {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 0,
                note: 0,
            },
            NoteAddr {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 0,
                note: 1,
            },
        );
        value.number = Some(2);
        value
    });
    let layout = compute_layout(&score, &LayoutConfig::default());
    let svg = build_svg(&score, &layout, &SvgRenderOptions::default()).expect("renders");
    assert!(svg.contains("data-acorde-span-id=\"svg-slur-2\""));
    assert!(svg.contains("data-acorde-span=\"slur\""));
}

#[test]
fn overlapping_span_segments_receive_stable_separate_collision_lanes() {
    let mut score = Score::new("Span lanes", 120, 2, 4, 0, 1);
    let mut start = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    start.hairpin_start = Some(HairpinKind::Crescendo);
    start.pedal_start = true;
    let mut end = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    end.hairpin_end = true;
    end.pedal_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![start, end];
    let layout = compute_layout(&score, &LayoutConfig::default());
    assert_eq!(layout.spans.len(), 2);

    let points = FromIterator::from_iter([
        ((0, 0, 0, 0, 0), (30.0, 100.0, true, 0)),
        ((0, 0, 0, 0, 1), (90.0, 100.0, true, 0)),
    ]);
    let offsets = resolve_span_lane_offsets(&layout, &points, 200.0, 1.0, 1.0, 10.0, &[]);
    assert_eq!(offsets.len(), 2);
    assert_ne!(offsets[&(0, 0)], offsets[&(1, 0)]);
}

#[test]
fn span_lane_escapes_resolved_annotation_obstacle() {
    let mut score = Score::new("Span obstacle", 120, 2, 4, 0, 1);
    let mut start = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    start.hairpin_start = Some(HairpinKind::Crescendo);
    let mut end = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    end.hairpin_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![start, end];
    let layout = compute_layout(&score, &LayoutConfig::default());
    let points = FromIterator::from_iter([
        ((0, 0, 0, 0, 0), (30.0, 100.0, true, 0)),
        ((0, 0, 0, 0, 1), (90.0, 100.0, true, 0)),
    ]);
    let obstacle = {
        let mut value = acorde_layout::GlyphPlacement::default();
        value.resource_key = "resolved-dynamic".into();
        value.metrics = {
            let mut value = acorde_layout::GlyphMetrics::default();
            value.advance_mm = 0.0;
            value.left_mm = 30.0;
            value.top_mm = -4.0;
            value.width_mm = 60.0;
            value.height_mm = 8.0;
            value
        };
        value.x_mm = 0.0;
        value.y_mm = 120.0;
        value.priority = 1;
        value
    };
    let offsets = resolve_span_lane_offsets(&layout, &points, 200.0, 1.0, 1.0, 10.0, &[obstacle]);
    assert_ne!(offsets[&(0, 0)], 0.0);
}

#[test]
fn ottava_span_lane_scales_with_staff_size() {
    let addr = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let span = SpanMark::Ottava {
        kind: OttavaKind::Va8,
        start: addr.clone(),
        end: addr,
    };

    assert_eq!(span_lane_baseline(&span, 100.0, true, 10.0), (42.0, true));
}

#[test]
fn overlapping_tab_connections_receive_stable_separate_collision_lanes() {
    let segments = vec![
        OwnedTabTechniqueSegment {
            technique: GuitarTechnique::Slide,
            string: 2,
            start_addr: "0:0:0:0:0".to_owned(),
            end_addr: "0:0:0:0:1".to_owned(),
            start: 30.0,
            y1: 100.0,
            end: 90.0,
            y2: 100.0,
        },
        OwnedTabTechniqueSegment {
            technique: GuitarTechnique::HammerOn,
            string: 2,
            start_addr: "0:0:0:1:0".to_owned(),
            end_addr: "0:0:0:1:1".to_owned(),
            start: 30.0,
            y1: 100.0,
            end: 90.0,
            y2: 100.0,
        },
    ];
    let offsets = resolve_tab_technique_lane_offsets(&segments, 10.0, &[]).expect("lanes resolve");
    assert_eq!(offsets.len(), 2);
    assert_ne!(offsets[0], offsets[1]);
}

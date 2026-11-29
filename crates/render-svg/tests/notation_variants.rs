//! Less common notation renders as written: key signatures under outer-line C clefs stay on the
//! staff, dashed and dotted barlines keep their dash pattern, and tablature hammer-ons and
//! pull-offs draw their arcs.

use acorde_core::{Barline, Clef, Duration, GuitarTechnique, Note, Pitch, Score, Step};
use acorde_render_svg::{SvgRenderOptions, render_svg};

fn attribute_values(svg: &str, marker: &str, name: &str) -> Vec<f32> {
    svg.split(marker)
        .skip(1)
        .map(|rest| {
            let value = rest.split_once(&format!("{name}=\"")).unwrap().1;
            value[..value.find('"').unwrap()].parse().unwrap()
        })
        .collect()
}

#[test]
fn key_signatures_under_outer_line_c_clefs_stay_on_the_staff() {
    for fifths in [7, -7] {
        let mut layouts = Vec::new();
        for clef in [
            Clef::Treble,
            Clef::Soprano,
            Clef::MezzoSoprano,
            Clef::Baritone,
        ] {
            let mut score = Score::new("Keys", 120, 4, 4, fifths, 1);
            score.parts[0].staves[0].clef = clef.clone();
            score.parts[0].staves[0].measures[0].voices[0] = vec![Note::rest(Duration::Whole)];
            let svg = render_svg(&score, &SvgRenderOptions::default()).unwrap();
            let lines = attribute_values(&svg, r#"class="acorde-staff-line""#, "y1");
            let top = lines[..5].iter().copied().fold(f32::INFINITY, f32::min);
            let bottom = lines[..5].iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let space = (bottom - top) / 4.0;
            let ys = attribute_values(&svg, r#"<g class="acorde-accidental"#, "data-y");
            assert_eq!(ys.len(), 7, "{clef:?} {fifths}");
            assert!(
                ys.iter()
                    .all(|y| *y >= top - space - 0.01 && *y <= bottom + space + 0.01),
                "{clef:?} {fifths}: {ys:?} outside {top}..{bottom}"
            );
            layouts.push(ys);
        }
        for (index, layout) in layouts.iter().enumerate().skip(1) {
            assert_ne!(
                layout, &layouts[0],
                "clef {index} reuses the treble pattern"
            );
        }
    }
}

#[test]
fn dashed_and_dotted_barlines_keep_their_dash_pattern() {
    for (barline, dash) in [(Barline::Dashed, "6,4"), (Barline::Dotted, "1.5,3")] {
        let mut score = Score::new("Bars", 120, 4, 4, 0, 2);
        for measure in &mut score.parts[0].staves[0].measures {
            measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 5), Duration::Whole)];
        }
        score.parts[0].staves[0].measures[0].barline_right = barline;
        let svg = render_svg(&score, &SvgRenderOptions::default()).unwrap();
        let ratio = format!(r#"stroke-dasharray="{dash}""#);
        assert_eq!(svg.matches(&ratio).count(), 1, "{dash}");
    }
}

#[test]
fn tablature_hammer_ons_and_pull_offs_draw_arcs_to_the_next_fret() {
    let mut score = Score::new("Tab", 120, 4, 4, 0, 1);
    let staff = &mut score.parts[0].staves[0];
    staff.tablature = Some(
        serde_json::from_value(serde_json::json!({
            "lines": 6, "tuning_midi": [64, 59, 55, 50, 45, 40]
        }))
        .unwrap(),
    );
    // A connection is drawn into the note that carries the technique.
    let frets = [
        (5, None),
        (7, Some(GuitarTechnique::HammerOn)),
        (5, Some(GuitarTechnique::PullOff)),
    ];
    staff.measures[0].voices[0] = frets
        .into_iter()
        .map(|(fret, technique)| {
            let mut note = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
            note.tab_position = Some(
                serde_json::from_value(serde_json::json!({"string": 2, "fret": fret})).unwrap(),
            );
            note.guitar_technique = technique;
            note
        })
        .chain([Note::rest(Duration::Quarter)])
        .collect();
    let svg = render_svg(&score, &SvgRenderOptions::default()).unwrap();
    for technique in ["hammer-on", "pull-off"] {
        let marker = format!(
            r#"<path class="acorde-tab-technique-connection acorde-tab-{technique}" data-technique="{technique}" data-string="2""#
        );
        assert_eq!(svg.matches(&marker).count(), 1, "{technique}");
    }
    for (technique, from, to) in [("hammer-on", 0, 1), ("pull-off", 1, 2)] {
        let addresses = format!(
            r#"data-technique="{technique}" data-string="2" data-start-note-addr="0:0:0:0:{from}" data-end-note-addr="0:0:0:0:{to}""#
        );
        assert!(svg.contains(&addresses), "{technique}");
    }
}

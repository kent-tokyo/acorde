//! A span that starts on one system and ends on a later one is drawn on every system it
//! crosses: a start segment, one continuation per middle system and an end segment.

#[path = "support/paths.rs"]
mod paths;

use acorde_core::{Duration, HairpinKind, Note, OttavaKind, Pitch, Score, Step};
use acorde_render_svg::{SvgRenderOptions, render_svg};

/// Six one-note measures, two per system, with `mark` connecting measure 1 to measure 6.
fn spanning(mark: impl Fn(&mut Note, &mut Note)) -> String {
    let mut score = Score::new("Spans", 120, 4, 4, 0, 6);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::G, 4), Duration::Whole)];
    }
    let measures = &mut score.parts[0].staves[0].measures;
    let (head, tail) = measures.split_at_mut(5);
    mark(&mut head[0].voices[0][0], &mut tail[0].voices[0][0]);
    render_svg(
        &score,
        &SvgRenderOptions {
            width: 700.0,
            staff_size: 24.0,
            measures_per_system: 2,
            interactive: false,
        },
    )
    .unwrap()
}

#[test]
fn spans_crossing_systems_are_drawn_on_each_system() {
    type Mark = fn(&mut Note, &mut Note);
    let cases: [(&str, &str, Mark); 7] = [
        ("slur", "class=\"acorde-slur\"", |a, b| {
            a.slur_start = true;
            b.slur_end = true;
        }),
        ("crescendo", "data-continuation", |a, b| {
            a.hairpin_start = Some(HairpinKind::Crescendo);
            b.hairpin_end = true;
        }),
        ("decrescendo", "data-continuation", |a, b| {
            a.hairpin_start = Some(HairpinKind::Decrescendo);
            b.hairpin_end = true;
        }),
        ("trill line", "class=\"acorde-trill-line\"", |a, b| {
            a.trill_line_start = true;
            b.trill_line_end = true;
        }),
        ("glissando", "class=\"acorde-glissando\"", |a, b| {
            a.glissando_start = true;
            b.glissando_end = true;
        }),
        (
            "pedal",
            // The first segment is labeled "Ped."; later ones continue the line.
            "class=\"acorde-pedal\"",
            |a, b| {
                a.pedal_start = true;
                b.pedal_end = true;
            },
        ),
        (
            "ottava",
            // The first segment is labeled "8vb"; later ones continue the line.
            "class=\"acorde-ottava\"",
            |a, b| {
                a.ottava_start = Some(OttavaKind::Vb8);
                b.ottava_end = true;
            },
        ),
    ];
    let pedal = spanning(|a, b| {
        a.pedal_start = true;
        b.pedal_end = true;
    });
    assert_eq!(pedal.matches(">Ped.</text>").count(), 1);
    assert_eq!(
        pedal
            .matches("class=\"acorde-pedal\" data-continuation")
            .count(),
        2
    );
    for (label, marker, mark) in cases {
        // Three systems: the start, the middle one and the end each get a segment.
        assert_eq!(spanning(mark).matches(marker).count(), 3, "{label}");
        assert_eq!(spanning(|_, _| {}).matches(marker).count(), 0, "{label}");
    }
}

/// Two half notes in one measure joined by `mark`, at the given pitch.
fn same_row(step: Step, octave: i8, mark: fn(&mut Note, &mut Note)) -> String {
    let mut score = Score::new("Same row", 120, 4, 4, 0, 1);
    let mut first = Note::new(Pitch::new(step.clone(), octave), Duration::Half);
    let mut second = Note::new(Pitch::new(step, octave), Duration::Half);
    mark(&mut first, &mut second);
    score.parts[0].staves[0].measures[0].voices[0] = vec![first, second];
    render_svg(&score, &SvgRenderOptions::default()).unwrap()
}

/// The `M x1,y1 Q cx,cy x2,y2` path of the element with `class`, as numbers.
fn curve(svg: &str, class: &str) -> [f32; 6] {
    let start = svg
        .find(&format!(r#"class="{class}" d="M "#))
        .unwrap_or_else(|| panic!("{class} drawn"));
    let rest = &svg[start + class.len() + 13..];
    let numbers: Vec<f32> = rest[..rest.find('"').unwrap()]
        .split([' ', ','])
        .filter_map(|token| token.parse().ok())
        .collect();
    numbers.try_into().unwrap()
}

#[test]
fn same_row_glissandi_bow_away_from_the_stems() {
    type Mark = fn(&mut Note, &mut Note);
    let cases: [(&str, Mark); 1] = [("acorde-glissando", |a, b| {
        a.glissando_start = true;
        b.glissando_end = true;
    })];
    for (class, mark) in cases {
        // Low notes have stems up, so the line bows above them; high notes bow below.
        let [x1, y1, cx, cy, x2, y2] = curve(&same_row(Step::E, 4, mark), class);
        assert!(x1 < cx && cx < x2 && cy < y1.min(y2), "{class} above");
        let [_, y1, _, cy, _, y2] = curve(&same_row(Step::A, 5, mark), class);
        assert!(cy > y1.max(y2), "{class} below");
    }
}

#[test]
fn a_trill_line_is_a_level_wave_over_the_staff_and_its_notes() {
    for (step, octave) in [(Step::E, 4), (Step::C, 6)] {
        let svg = same_row(step, octave, |a, b| {
            a.articulations.push(acorde_core::Articulation::Trill);
            a.trill_line_start = true;
            b.trill_line_end = true;
        });
        let svg = paths::absolute_paths(&svg);
        let points = |class: &str| -> Vec<(f32, f32)> {
            let rest = svg.split(&format!(r#"class="{class}""#)).nth(1).unwrap();
            let d = rest.split(" d=\"").nth(1).unwrap();
            d[..d.find('"').unwrap()]
                .split(' ')
                .filter_map(|token| token.split_once(','))
                .map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap()))
                .collect()
        };
        let ys = |points: &[(f32, f32)]| {
            let low = points.iter().map(|p| p.1).fold(f32::MIN, f32::max);
            (points.iter().map(|p| p.1).fold(f32::MAX, f32::min), low)
        };
        let (line, trill) = (
            points("acorde-trill-line"),
            points("acorde-articulation acorde-trill"),
        );
        let space = SvgRenderOptions::default().staff_size;
        let (top, bottom) = ys(&line);
        assert!(bottom - top < space, "the wave is level: {top}..{bottom}");
        let (trill_top, trill_bottom) = ys(&trill);
        assert!(
            top > trill_top && bottom < trill_bottom,
            "level with its tr"
        );
        let trill_right = trill.iter().map(|p| p.0).fold(f32::MIN, f32::max);
        let line_left = line.iter().map(|p| p.0).fold(f32::MAX, f32::min);
        assert!(line_left > trill_right - 0.3 * space, "after its tr");
        let staff_top: f32 = svg
            .split(r#"y1=""#)
            .skip(1)
            .filter_map(|rest| rest.split('"').next()?.parse().ok())
            .fold(f32::MAX, f32::min);
        assert!(bottom < staff_top, "over the staff: {bottom} {staff_top}");
        let head_top = svg
            .split(r#"class="acorde-notehead""#)
            .skip(1)
            .filter_map(|rest| {
                rest.split(r#" cy=""#)
                    .nth(1)?
                    .split('"')
                    .next()?
                    .parse()
                    .ok()
            })
            .fold(f32::MAX, f32::min)
            - 0.5 * space;
        assert!(bottom < head_top, "over the notes: {bottom} {head_top}");
    }
}

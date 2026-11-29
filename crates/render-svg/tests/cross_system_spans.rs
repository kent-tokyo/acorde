//! A span that starts on one system and ends on a later one is drawn on every system it
//! crosses: a start segment, one continuation per middle system and an end segment.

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
fn same_row_trill_lines_and_glissandi_bow_away_from_the_stems() {
    type Mark = fn(&mut Note, &mut Note);
    let cases: [(&str, Mark); 2] = [
        ("acorde-trill-line", |a, b| {
            a.trill_line_start = true;
            b.trill_line_end = true;
        }),
        ("acorde-glissando", |a, b| {
            a.glissando_start = true;
            b.glissando_end = true;
        }),
    ];
    for (class, mark) in cases {
        // Low notes have stems up, so the line bows above them; high notes bow below.
        let [x1, y1, cx, cy, x2, y2] = curve(&same_row(Step::E, 4, mark), class);
        assert!(x1 < cx && cx < x2 && cy < y1.min(y2), "{class} above");
        let [_, y1, _, cy, _, y2] = curve(&same_row(Step::A, 5, mark), class);
        assert!(cy > y1.max(y2), "{class} below");
    }
}

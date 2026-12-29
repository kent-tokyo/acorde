#![cfg(feature = "font-metrics")]

use acorde_core::{Clef, Duration, Lyric, Measure, Note, Part, Pitch, Score, Staff, Step};
use acorde_layout::PrintConfig;
use acorde_render_svg::{MeasuredEngravingError, MeasuredPrintOutput, PrintRenderError, TextFont};

#[path = "support/paths.rs"]
mod paths;
use paths::absolute_paths;

const FONT: &[u8] = include_bytes!("fixtures/Tuffy.ttf");

// The engravers, with the compact outline paths written out: these tests measure ink.
fn engrave_print_pages(
    score: &Score,
    config: &PrintConfig,
    font: &[u8],
) -> Result<MeasuredPrintOutput, MeasuredEngravingError> {
    let mut output = acorde_render_svg::engrave_print_pages(score, config, font)?;
    for page in &mut output.pages {
        *page = absolute_paths(page);
    }
    Ok(output)
}

fn engrave_print_preview_pages(
    score: &Score,
    config: &PrintConfig,
    font: &[u8],
    fallbacks: &[&[u8]],
) -> Result<MeasuredPrintOutput, MeasuredEngravingError> {
    let mut output =
        acorde_render_svg::engrave_print_preview_pages(score, config, font, fallbacks)?;
    for page in &mut output.pages {
        *page = absolute_paths(page);
    }
    Ok(output)
}

fn render_print_page_svgs(
    score: &Score,
    layout: &acorde_layout::PrintLayoutResult,
) -> Result<Vec<String>, PrintRenderError> {
    let pages = acorde_render_svg::render_print_page_svgs(score, layout)?;
    Ok(pages.iter().map(|page| absolute_paths(page)).collect())
}

#[test]
fn aloha_measured_print_has_two_pages_and_preserves_second_verse() {
    // Voice, women's and men's choir and piano: after the first system the
    // choir staves rest until the chorus and are left out, so the song takes
    // two pages rather than three.
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_lieder_aloha_oe.mxl"
    ))
    .unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 8;
        value
    };
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    assert_eq!(output.pages.len(), 2);
    assert!(
        output
            .pages
            .iter()
            .any(|page| page.contains("acorde-lyric-extender\" data-verse=\"2\""))
    );
}

#[test]
fn explicit_lyric_sides_are_drawn_outside_their_staff() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type><lyric number="1" placement="above"><text>Above</text></lyric><lyric number="2" placement="below"><text>Below</text></lyric></note></measure></part></score-partwise>"#;
    let mut score = acorde_io::parse_musicxml(xml).unwrap();
    score.parts[0].staves[0].measures[0].voices[0]
        .push(Note::new(Pitch::new(Step::C, 7), Duration::Quarter));
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let mut ys: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse().unwrap())
        .collect();
    ys.sort_by(f32::total_cmp);
    let bounds = |word: &str| {
        let text = doc
            .descendants()
            .find(|n| n.attribute("data-text") == Some(word))
            .unwrap();
        let size: f32 = text.attribute("data-font-size").unwrap().parse().unwrap();
        let path = text.children().find(|n| n.has_tag_name("path")).unwrap();
        let baseline: f32 = path
            .attribute("transform")
            .unwrap()
            .trim_end_matches(')')
            .split_whitespace()
            .last()
            .unwrap()
            .parse()
            .unwrap();
        let ink = TextFont::new(FONT, 0).unwrap().measure(word, size).unwrap();
        (baseline + ink.top_mm, baseline + ink.bottom_mm)
    };
    assert!(bounds("Above").1 < ys[0]);
    assert!(bounds("Below").0 > *ys.last().unwrap());
    // Exterior text may use up to 6 mm of the 16 mm top margin; staff lines may not.
    assert!(bounds("Above").0 >= 10.0 * 4.0 - 0.1);
    assert!(ys[0] >= 16.0 * 4.0 - 0.1);
    let highest_head = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-notehead"))
        .map(|n| {
            n.attribute("cy").unwrap().parse::<f32>().unwrap()
                - n.attribute("ry").unwrap().parse::<f32>().unwrap()
        })
        .fold(f32::INFINITY, f32::min);
    assert!(bounds("Above").1 < highest_head);
}

#[test]
fn above_lyric_extender_stays_above_across_systems() {
    let mut score = vocal_score("unused", 2);
    for bar in &mut score.parts[0].staves[0].measures {
        for note in &mut bar.voices[0] {
            note.lyric = None;
        }
    }
    let first = &mut score.parts[0].staves[0].measures[0];
    first.system_break = true;
    first.voices[0][0].lyric = Some(Lyric {
        placement_above: Some(true),
        text: "Hold".into(),
        syllabic: "begin".into(),
        extend: true,
    });
    score.parts[0].staves[0].measures[1].voices[0][3].lyric = Some(Lyric {
        placement_above: Some(true),
        text: "end".into(),
        syllabic: "end".into(),
        extend: false,
    });
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let staves: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff"))
        .collect();
    assert!(staves.len() >= 2);
    let lines: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric-extender"))
        .collect();
    assert!(lines.len() >= 2);
    let hyphens: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric-hyphen"))
        .collect();
    assert!(!hyphens.is_empty());
    for line in lines.into_iter().chain(hyphens) {
        let row: usize = line.attribute("data-row").unwrap().parse().unwrap();
        let top = staves[row]
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
            .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap())
            .fold(f32::INFINITY, f32::min);
        let y: f32 = line.attribute("y1").unwrap().parse().unwrap();
        assert!(y < top, "row {row}: extender {y}, staff top {top}");
    }
}

#[test]
fn cross_staff_above_lyric_extender_follows_written_staff_across_pages() {
    let mut score = vocal_score("unused", 2);
    for bar in &mut score.parts[0].staves[0].measures {
        for note in &mut bar.voices[0] {
            note.lyric = None;
            note.cross_staff = Some(acorde_core::CrossStaff {
                target_staff: 1,
                target_voice: None,
            });
        }
    }
    score.parts[0].staves[0].measures[0].page_break = true;
    score.parts[0].staves[0].measures[0].voices[0][0].lyric = Some(Lyric {
        placement_above: Some(true),
        text: "Hold".into(),
        syllabic: "single".into(),
        extend: true,
    });
    let mut lower = Staff::new(Clef::Bass);
    lower.measures = vec![Measure::empty(4, 4), Measure::empty(4, 4)];
    score.parts[0].staves.push(lower);
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert_eq!(output.pages.len(), 2);
    for (page_index, svg) in output.pages.iter().enumerate() {
        let doc = roxmltree::Document::parse(svg).unwrap();
        let staves: Vec<_> = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff"))
            .collect();
        let edge = |index: usize, choose: fn(f32, f32) -> f32, initial: f32| {
            staves[index]
                .descendants()
                .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
                .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap())
                .fold(initial, choose)
        };
        let upper_bottom = edge(0, f32::max, f32::NEG_INFINITY);
        let lower_top = edge(1, f32::min, f32::INFINITY);
        let extender = doc
            .descendants()
            .find(|n| n.attribute("class") == Some("acorde-lyric-extender"))
            .unwrap();
        let y: f32 = extender.attribute("y1").unwrap().parse().unwrap();
        assert_eq!(extender.attribute("data-print-staff"), Some("1"));
        if page_index == 0 {
            let text = doc
                .descendants()
                .find(|n| n.attribute("data-text") == Some("Hold"))
                .unwrap();
            let size: f32 = text.attribute("data-font-size").unwrap().parse().unwrap();
            let baseline: f32 = text
                .children()
                .find(|n| n.has_tag_name("path"))
                .unwrap()
                .attribute("transform")
                .unwrap()
                .trim_end_matches(')')
                .split_whitespace()
                .last()
                .unwrap()
                .parse()
                .unwrap();
            let ink = TextFont::new(FONT, 0)
                .unwrap()
                .measure("Hold", size)
                .unwrap();
            assert!(
                upper_bottom < baseline + ink.top_mm && baseline + ink.bottom_mm < lower_top,
                "lyric ink {}..{}, staff bounds {upper_bottom}..{lower_top}",
                baseline + ink.top_mm,
                baseline + ink.bottom_mm
            );
            assert!(
                (baseline - y).abs() < 0.1,
                "lyric baseline {baseline}, extender {y}"
            );
        }
        assert!(
            upper_bottom < y && y < lower_top,
            "extender {y}, staff bounds {upper_bottom}..{lower_top}"
        );
    }
}

#[test]
fn above_lyric_extender_changes_staff_at_cross_staff_notes() {
    let mut score = vocal_score("unused", 1);
    let notes = &mut score.parts[0].staves[0].measures[0].voices[0];
    for note in notes.iter_mut() {
        note.lyric = None;
    }
    notes[0].lyric = Some(Lyric {
        placement_above: Some(true),
        text: "Hold".into(),
        syllabic: "single".into(),
        extend: true,
    });
    for note in &mut notes[2..] {
        note.cross_staff = Some(acorde_core::CrossStaff {
            target_staff: 1,
            target_voice: None,
        });
    }
    let mut lower = Staff::new(Clef::Bass);
    lower.measures = vec![Measure::empty(4, 4)];
    score.parts[0].staves.push(lower);
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lines: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric-extender"))
        .collect();
    assert_eq!(lines.len(), 2, "each written staff needs its own segment");
    assert_eq!(lines[0].attribute("data-print-staff"), Some("0"));
    assert_eq!(lines[1].attribute("data-print-staff"), Some("1"));
    let staves: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff"))
        .collect();
    let upper_bottom = staves[0]
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap())
        .fold(f32::NEG_INFINITY, f32::max);
    let lower_y: f32 = lines[1].attribute("y1").unwrap().parse().unwrap();
    assert!(
        lower_y > upper_bottom,
        "lower extender {lower_y} overlaps upper staff ending at {upper_bottom}"
    );
    let first_end: f32 = lines[0].attribute("x2").unwrap().parse().unwrap();
    let second_start: f32 = lines[1].attribute("x1").unwrap().parse().unwrap();
    assert!((first_end - second_start).abs() < 0.01);
    for (line, staff) in lines.iter().zip(staves) {
        let top = staff
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
            .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap())
            .fold(f32::INFINITY, f32::min);
        let y: f32 = line.attribute("y1").unwrap().parse().unwrap();
        assert!(
            y < top - 1.0,
            "extender {y} is not clear of staff top {top}"
        );
    }
}

#[test]
fn imported_print_break_starts_the_containing_measure_on_the_next_page() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure><measure number="2"><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure><measure number="3"><print new-page="yes"><system-layout/></print><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure><measure number="4"><note><pitch><step>F</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert_eq!(output.layout.pages.len(), 2);
    let indices = |page: usize| {
        output.layout.pages[page]
            .systems
            .iter()
            .flat_map(|s| s.measure_indices.iter().copied())
            .collect::<Vec<_>>()
    };
    assert_eq!(indices(0), [0, 1]);
    assert_eq!(indices(1), [2, 3]);
}

#[test]
fn displaced_opening_voices_clear_the_measure_barline() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>D</step><octave>5</octave></pitch><duration>3</duration><voice>1</voice><type>quarter</type><dot/></note><backup><duration>3</duration></backup><forward><duration>3</duration></forward><note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><voice>2</voice><type>eighth</type></note><backup><duration>4</duration></backup><note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>eighth</type></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let result = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&result.pages[0]).unwrap();
    let measure = doc
        .descendants()
        .find(|n| n.attribute("data-acorde-kind") == Some("measure"))
        .unwrap();
    let left: f32 = measure
        .attribute("data-print-measure-left")
        .unwrap()
        .parse()
        .unwrap();
    let head = measure
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-notehead"))
        .unwrap();
    let x: f32 = head.attribute("cx").unwrap().parse().unwrap();
    let rx: f32 = head.attribute("rx").unwrap().parse().unwrap();
    assert!(x - rx > left + 0.2, "head left={}, barline={left}", x - rx);
}

#[test]
fn connected_barlines_skip_cutaway_staff_repeat_dots() {
    use acorde_core::Barline;
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Organ</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>3</staves></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let mut score = acorde_io::parse_musicxml(xml).unwrap();
    score.parts[0].staves[1].presentation.cutaway = true;
    for staff in &mut score.parts[0].staves {
        staff.measures[0].barline_right = Barline::RepeatEnd;
    }
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    assert_eq!(
        doc.descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff"))
            .count(),
        2
    );
    assert_eq!(
        doc.descendants()
            .filter(|n| n.attribute("class") == Some("acorde-barline"))
            .count(),
        2
    );
    assert_eq!(
        doc.descendants()
            .filter(|n| n.attribute("class") == Some("acorde-repeat-dots"))
            .count(),
        2
    );
}

#[test]
fn part_group_connects_only_matching_barline_styles() {
    use acorde_core::Barline;
    let xml = r#"<score-partwise version="4.0"><part-list><part-group type="start"><group-symbol>bracket</group-symbol><group-barline>yes</group-barline></part-group><score-part id="P1"><part-name>Flute</part-name></score-part><score-part id="P2"><part-name>Oboe</part-name></score-part><part-group type="stop"/></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note><barline location="right"><repeat direction="backward"/></barline></measure></part><part id="P2"><measure number="1"><attributes><divisions>1</divisions></attributes><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let mut score = acorde_io::parse_musicxml(xml).unwrap();
    let count = |score: &Score| {
        let output = engrave_print_pages(score, &PrintConfig::default(), FONT).unwrap();
        let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
        (
            doc.descendants()
                .filter(|n| n.attribute("class") == Some("acorde-barline"))
                .count(),
            doc.descendants()
                .filter(|n| n.attribute("class") == Some("acorde-repeat-dots"))
                .count(),
        )
    };
    assert_eq!(count(&score), (3, 1));
    score.parts[1].staves[0].measures[0].barline_right = Barline::RepeatEnd;
    assert_eq!(count(&score), (2, 2));
    score.part_groups[0].barlines_connect = false;
    assert_eq!(count(&score), (4, 2));
}

#[test]
fn barlines_respect_partial_staff_group_and_repeat_dot_ownership() {
    use acorde_core::Barline;
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Organ</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>3</staves><part-symbol top-staff="1" bottom-staff="2">square</part-symbol></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let mut score = acorde_io::parse_musicxml(xml).unwrap();
    for staff in &mut score.parts[0].staves {
        staff.measures[0].barline_right = Barline::RepeatEnd;
    }
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let staves: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff"))
        .collect();
    let edges = |staff: roxmltree::Node<'_, '_>| -> (f32, f32) {
        let lines: Vec<f32> = staff
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
            .map(|n| n.attribute("y1").unwrap().parse().unwrap())
            .collect();
        (
            lines.iter().copied().fold(f32::INFINITY, f32::min),
            lines.iter().copied().fold(f32::NEG_INFINITY, f32::max),
        )
    };
    let bars: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-barline"))
        .map(|n| {
            (
                n.attribute("y1").unwrap().parse::<f32>().unwrap(),
                n.attribute("y2").unwrap().parse::<f32>().unwrap(),
            )
        })
        .collect();
    assert_eq!(bars.len(), 4);
    assert_eq!(
        doc.descendants()
            .filter(|n| n.attribute("class") == Some("acorde-repeat-dots"))
            .count(),
        3
    );
    for &(top, bottom) in &bars[..2] {
        assert!((top - edges(staves[0]).0).abs() < 0.1);
        assert!((bottom - edges(staves[1]).1).abs() < 0.1);
    }
    for &(top, bottom) in &bars[2..] {
        assert!((top - edges(staves[2]).0).abs() < 0.1);
        assert!((bottom - edges(staves[2]).1).abs() < 0.1);
    }
    score.parts[0].staff_groups[0].barlines_connect = false;
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    assert_eq!(
        doc.descendants()
            .filter(|n| n.attribute("class") == Some("acorde-barline"))
            .count(),
        6
    );
    assert_eq!(
        doc.descendants()
            .filter(|n| n.attribute("class") == Some("acorde-repeat-dots"))
            .count(),
        3
    );
}

#[test]
fn imported_part_symbol_controls_connector_and_staff_range() {
    let make_score = |name: &str, count: usize, symbol: &str| {
        let xml = format!(
            r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>{name}</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>{count}</staves>{symbol}</attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#
        );
        acorde_io::parse_musicxml(&xml).unwrap()
    };
    let organ = make_score(
        "Organ",
        3,
        r#"<part-symbol top-staff="1" bottom-staff="2">square</part-symbol>"#,
    );
    let result = engrave_print_pages(&organ, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&result.pages[0]).unwrap();
    let square = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-staff-square"))
        .unwrap();
    let staves: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff"))
        .collect();
    assert_eq!(staves.len(), 3);
    let edges = |staff: roxmltree::Node<'_, '_>| -> (f32, f32) {
        let lines: Vec<f32> = staff
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
            .map(|n| n.attribute("y1").unwrap().parse().unwrap())
            .collect();
        (
            lines.iter().copied().fold(f32::INFINITY, f32::min),
            lines.iter().copied().fold(f32::NEG_INFINITY, f32::max),
        )
    };
    let nums: Vec<f32> = square
        .attribute("d")
        .unwrap()
        .split(|c: char| c.is_ascii_alphabetic() || c == ',' || c.is_whitespace())
        .filter_map(|v| v.parse().ok())
        .collect();
    assert!((nums[1] - edges(staves[0]).0).abs() < 0.1);
    assert!((nums[5] - edges(staves[1]).1).abs() < 0.1);
    let no_brace = make_score("Piano", 2, "<part-symbol>none</part-symbol>");
    let page = &engrave_print_pages(&no_brace, &PrintConfig::default(), FONT)
        .unwrap()
        .pages[0];
    assert!(!page.contains("acorde-staff-brace"));
    let default_organ = make_score("Organ", 3, "");
    let page = &engrave_print_pages(&default_organ, &PrintConfig::default(), FONT)
        .unwrap()
        .pages[0];
    assert!(page.contains("acorde-staff-brace"));
}

#[test]
fn hidden_part_name_does_not_require_a_glyph() {
    let mut score = Score::new("Work", 120, 4, 4, 0, 1);
    score.parts[0].name = "𠀀".into();
    score.parts[0].name_hidden = true;
    score.parts[0].short_name_hidden = true;
    assert!(engrave_print_pages(&score, &PrintConfig::default(), FONT).is_ok());
}

#[test]
fn hidden_abbreviation_does_not_hide_the_full_name() {
    let mut score = Score::new("Work", 120, 4, 4, 0, 4);
    score.parts[0].name = "Piano".into();
    score.parts[0].short_name = "Pno.".into();
    score.parts[0].short_name_hidden = true;
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 1;
        value
    };
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    assert!(
        output
            .pages
            .iter()
            .any(|page| page.contains("data-text=\"Piano\""))
    );
    assert!(
        output
            .pages
            .iter()
            .all(|page| !page.contains("data-text=\"Pno.\""))
    );
}

#[test]
fn printed_credit_title_is_measured_against_composer() {
    let mut score = Score::new("Short", 120, 4, 4, 0, 1);
    score.metadata.print_title =
        "A considerable title requiring substantial horizontal space".into();
    score.metadata.composer = "A Considerably Long Composer Name".into();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let baseline = |class: &str| -> f32 {
        let group = doc
            .descendants()
            .find(|n| n.attribute("class") == Some(class))
            .unwrap();
        let path = group
            .descendants()
            .find(|n| n.has_tag_name("path"))
            .unwrap();
        let matrix = path
            .attribute("transform")
            .unwrap()
            .trim_start_matches("matrix(")
            .trim_end_matches(')');
        matrix.split_whitespace().nth(5).unwrap().parse().unwrap()
    };
    assert!(baseline("acorde-print-composer") > baseline("acorde-print-title"));
}

#[test]
fn lyricist_prints_at_the_left_margin_on_the_composer_line() {
    let mut score = Score::new("Song", 120, 4, 4, 0, 1);
    score.metadata.composer = "Composer".into();
    score.metadata.lyricist = "Poet".into();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let origin = |class: &str| -> (f32, f32) {
        let group = doc
            .descendants()
            .find(|n| n.attribute("class") == Some(class))
            .unwrap_or_else(|| panic!("{class} is drawn"));
        let path = group
            .descendants()
            .find(|n| n.has_tag_name("path"))
            .unwrap();
        let values = path
            .attribute("transform")
            .unwrap()
            .trim_start_matches("matrix(")
            .trim_end_matches(')')
            .split_whitespace()
            .map(|value| value.parse::<f32>().unwrap())
            .collect::<Vec<_>>();
        (values[4], values[5])
    };
    let (lyricist_x, lyricist_y) = origin("acorde-print-lyricist");
    let (composer_x, composer_y) = origin("acorde-print-composer");
    assert!((lyricist_y - composer_y).abs() < 0.5);
    assert!(lyricist_x < composer_x);
    assert!(
        output
            .pages
            .iter()
            .filter(|page| page.contains("data-text=\"Poet\""))
            .count()
            == 1
    );
}

#[test]
fn lyricist_written_over_lines_prints_each_line() {
    let mut score = Score::new("Song", 120, 4, 4, 0, 1);
    score.metadata.composer = "Composer".into();
    score.metadata.lyricist = "Words from\nSummer Songs".into();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert!(output.pages[0].contains("data-text=\"Words from\""));
    assert!(output.pages[0].contains("data-text=\"Summer Songs\""));
}

#[test]
fn a_long_lyricist_credit_clears_the_composer_and_the_paper_edge() {
    // Zumsteeg, "Des Kaufmanns Liebeswerbung" (v97 print holdout): a source note
    // written as the lyricist ran over the composer's name and off the page.
    let xml = r#"<score-partwise><work><work-title>5 Lieder</work-title></work><movement-title>Des Kaufmanns Liebeswerbung</movement-title><identification><creator type="composer">Emilie Zumsteeg</creator><creator type="lyricist">Possibly by Conradi? (poem 'Der Kaufmann' is credited to Conradi in "Universal-Liederbuch weltlicher Liederschatz für Deutschlands Gesangfreunde" publ. Reutlingen 1841 - Druck und Verlag von Fleischauer und Spahn)</creator></identification><part-list><score-part id="P1"><part-name>V</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let boxes = |class: &str| {
        doc.descendants()
            .filter(|n| n.attribute("class") == Some(class))
            .map(outlined_text_box)
            .collect::<Vec<_>>()
    };
    let composer = boxes("acorde-print-composer")[0];
    let movement = boxes("acorde-print-movement-title")[0];
    let lyricist = boxes("acorde-print-lyricist");
    assert!(!lyricist.is_empty());
    for line in lyricist {
        for other in [composer, movement] {
            let overlap_x = line.0 < other.1 && other.0 < line.1;
            let overlap_y = line.2 < other.3 && other.2 < line.3;
            assert!(
                !(overlap_x && overlap_y),
                "the lyricist line {line:?} overprints {other:?}"
            );
        }
        assert!(
            line.1 <= composer.1,
            "the lyricist line {line:?} runs off the page"
        );
    }
}

#[test]
fn dedication_prints_above_the_title() {
    let mut score = Score::new("Song", 120, 4, 4, 0, 1);
    score.metadata.print_title = "Rondel".into();
    score.metadata.print_dedication = "To a friend".into();
    score.metadata.composer = "Composer".into();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let baseline = |class: &str| -> f32 {
        let group = doc
            .descendants()
            .find(|n| n.attribute("class") == Some(class))
            .unwrap_or_else(|| panic!("{class} is drawn"));
        let path = group
            .descendants()
            .find(|n| n.has_tag_name("path"))
            .unwrap();
        path.attribute("transform")
            .unwrap()
            .trim_start_matches("matrix(")
            .trim_end_matches(')')
            .split_whitespace()
            .nth(5)
            .unwrap()
            .parse()
            .unwrap()
    };
    let dedication = baseline("acorde-print-dedication");
    assert!(dedication > 0.0, "dedication stays on the paper");
    assert!(dedication < baseline("acorde-print-title"));
}

#[test]
fn hidden_part_names_and_empty_group_symbol_do_not_draw() {
    let xml = r#"<score-partwise version="4.0"><part-list><part-group type="start"><group-symbol>none</group-symbol></part-group><score-part id="P1"><part-name print-object="no">Piano</part-name><part-abbreviation print-object="no">Pno.</part-abbreviation></score-part><part-group type="stop"/></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><backup><duration>1</duration></backup><note><pitch><step>C</step><octave>3</octave></pitch><duration>1</duration><voice>2</voice><type>quarter</type><staff>2</staff></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let screen =
        acorde_render_svg::render_svg(&score, &acorde_render_svg::SvgRenderOptions::default())
            .unwrap();
    assert!(!screen.contains("acorde-part-bracket"));
    assert!(!screen.contains(">Pno.</text>"));
    assert!(screen.contains("acorde-staff-brace"));
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    assert!(
        !doc.descendants()
            .any(|n| n.attribute("data-text") == Some("Piano")
                || n.attribute("data-text") == Some("Pno."))
    );
    assert!(
        !doc.descendants()
            .any(|n| n.attribute("class") == Some("acorde-part-bracket"))
    );
    assert!(
        doc.descendants()
            .any(|n| n.attribute("class") == Some("acorde-staff-brace"))
    );
}

#[test]
fn authored_multiline_print_title_and_subtitle_are_rendered_as_lines() {
    let mut score = Score::new("Work title", 120, 4, 4, 0, 1);
    score.metadata.movement_title = "Metadata movement".into();
    score.metadata.print_title = "Fantasia\nWq.117/11".into();
    score.metadata.print_subtitle = "Allegro".into();
    score.metadata.composer = "Bach".into();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let content: Vec<_> = doc
        .descendants()
        .filter_map(|n| n.attribute("data-text"))
        .collect();
    assert!(content.contains(&"Fantasia"));
    assert!(content.contains(&"Wq.117/11"));
    assert!(content.contains(&"Allegro"));
    assert!(!content.contains(&"Work title"));
    assert!(!content.contains(&"Metadata movement"));
    let mut config = PrintConfig::default();
    config.publication.title_page = true;
    let title_page = engrave_print_pages(&score, &config, FONT).unwrap();
    let doc = roxmltree::Document::parse(&title_page.pages[0]).unwrap();
    let content: Vec<_> = doc
        .descendants()
        .filter_map(|n| n.attribute("data-text"))
        .collect();
    assert!(content.contains(&"Fantasia"));
    assert!(content.contains(&"Wq.117/11"));
    assert!(content.contains(&"Allegro"));
}

#[test]
fn lower_staff_direction_stays_between_the_two_staves() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Harpsichord</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><direction placement="above"><direction-type><words>upper</words></direction-type><staff>1</staff></direction><direction placement="above"><direction-type><words>lower</words></direction-type><staff>2</staff></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><backup><duration>1</duration></backup><note><pitch><step>C</step><octave>3</octave></pitch><duration>1</duration><voice>2</voice><type>quarter</type><staff>2</staff></note></measure></part></score-partwise>"#;
    let parsed = acorde_io::parse_musicxml(xml).unwrap();
    let score =
        acorde_io::parse_musicxml(&acorde_io::serialize_musicxml(&parsed).unwrap()).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let staves: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff"))
        .collect();
    assert_eq!(staves.len(), 2);
    let edges = |staff: roxmltree::Node<'_, '_>| -> (f32, f32) {
        let lines: Vec<f32> = staff
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
            .map(|n| n.attribute("y1").unwrap().parse().unwrap())
            .collect();
        (
            lines.iter().copied().fold(f32::INFINITY, f32::min),
            lines.iter().copied().fold(f32::NEG_INFINITY, f32::max),
        )
    };
    let label = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("lower"))
        .unwrap();
    let path = label
        .descendants()
        .find(|n| n.has_tag_name("path"))
        .unwrap();
    let matrix = path
        .attribute("transform")
        .unwrap()
        .trim_start_matches("matrix(")
        .trim_end_matches(')');
    let values: Vec<f32> = matrix
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    let mut x = values[4];
    let mut baseline = values[5];
    for ancestor in label.ancestors() {
        if ancestor
            .attribute("class")
            .is_some_and(|c| c.contains("acorde-print-notation"))
        {
            break;
        }
        if let Some(value) = ancestor
            .attribute("transform")
            .and_then(|s| s.strip_prefix("translate("))
            .and_then(|s| s.strip_suffix(')'))
        {
            let coordinates: Vec<f32> = value
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|s| !s.is_empty())
                .map(|s| s.parse().unwrap())
                .collect();
            if coordinates.len() == 2 {
                x += coordinates[0];
                baseline += coordinates[1];
            }
        }
    }
    assert!(
        baseline > edges(staves[0]).1 && baseline < edges(staves[1]).0,
        "lower label baseline {baseline}, staff edges {:?} and {:?}",
        edges(staves[0]),
        edges(staves[1])
    );
    let size: f32 = label.attribute("data-font-size").unwrap().parse().unwrap();
    let ink = TextFont::new(FONT, 0)
        .unwrap()
        .measure("lower", size)
        .unwrap();
    let left = x + ink.left_mm + (-0.212_556_56 * ink.top_mm).min(-0.212_556_56 * ink.bottom_mm);
    let right = x + ink.right_mm + (-0.212_556_56 * ink.top_mm).max(-0.212_556_56 * ink.bottom_mm);
    for stem in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-stem"))
    {
        let number = |name| stem.attribute(name).unwrap().parse::<f32>().unwrap();
        let sx = number("x1");
        let y1 = number("y1");
        let y2 = number("y2");
        assert!(
            sx < left
                || sx > right
                || y1.max(y2) < baseline + ink.top_mm
                || y1.min(y2) > baseline + ink.bottom_mm,
            "lower text overlaps a stem"
        );
    }
}

#[test]
fn harpsichord_two_staff_musicxml_prints_a_brace() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Harpsichord</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><backup><duration>1</duration></backup><note><pitch><step>C</step><octave>3</octave></pitch><duration>1</duration><voice>2</voice><type>quarter</type><staff>2</staff></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    assert!(
        doc.descendants()
            .any(|n| n.attribute("class") == Some("acorde-staff-brace"))
    );
}

#[test]
fn measured_part_names_keep_readable_size_and_paper_clearance() {
    let mut score = Score::template(acorde_core::ScoreTemplate::Piano);
    score.parts[0].name = "Violoncello".into();
    score.parts[0].short_name.clear();
    let config = PrintConfig::default();
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let label = doc
        .descendants()
        .find(|node| {
            node.attribute("class") == Some("acorde-print-part-label")
                && node.attribute("data-text") == Some("Violoncello")
        })
        .unwrap();
    let size: f32 = label.attribute("data-font-size").unwrap().parse().unwrap();
    assert!(size / 4.0 >= 2.7, "label size {} mm", size / 4.0);
    let path = label
        .children()
        .find(|node| node.has_tag_name("path"))
        .unwrap();
    let values = path
        .attribute("transform")
        .unwrap()
        .trim_start_matches("matrix(")
        .trim_end_matches(')')
        .split_whitespace()
        .map(|value| value.parse::<f32>().unwrap())
        .collect::<Vec<_>>();
    let ink_left = values[4]
        + TextFont::new(FONT, 0)
            .unwrap()
            .measure("Violoncello", size)
            .unwrap()
            .left_mm;
    assert!(
        ink_left / 4.0 >= config.margin_left_mm - 0.05,
        "left edge {} mm, required margin {} mm",
        ink_left / 4.0,
        config.margin_left_mm
    );
    assert_eq!(
        output.layout.pages[0].content_left_mm,
        config.margin_left_mm
    );
    assert!(output.first_system_inset_mm > 0.0);

    score.parts[0].name = "Piano".into();
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    assert_eq!(
        output.layout.pages[0].content_left_mm,
        config.margin_left_mm
    );

    let mut no_labels = config.clone();
    no_labels.publication.show_part_names = false;
    let output = engrave_print_pages(&score, &no_labels, FONT).unwrap();
    assert_eq!(output.first_system_inset_mm, 0.0);
    assert_eq!(
        output.layout.pages[0].content_left_mm,
        config.margin_left_mm
    );
}

#[test]
fn opening_long_name_indents_only_the_first_system() {
    let mut score = Score::new("Names", 120, 4, 4, 0, 4);
    score.parts[0].name = "Harpsichord".into();
    score.parts[0].short_name = "Hch.".into();
    score.parts[0].staves[0].measures[2].system_break = true;
    let config = PrintConfig::default();
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    assert_eq!(
        output.layout.pages[0].content_left_mm,
        config.margin_left_mm
    );
    assert!(output.first_system_inset_mm > 0.0);
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lines = doc
        .descendants()
        .filter(|node| node.attribute("class") == Some("acorde-staff-line"))
        .collect::<Vec<_>>();
    assert!(lines.len() >= 10, "expected at least two systems");
    let x = |node: roxmltree::Node<'_, '_>| node.attribute("x1").unwrap().parse::<f32>().unwrap();
    let first = x(lines[0]);
    let second = x(lines[5]);
    assert!((first - second - output.first_system_inset_mm * 4.0).abs() < 0.03);
    let label = doc
        .descendants()
        .find(|node| {
            node.attribute("class") == Some("acorde-print-part-label")
                && node.attribute("data-text") == Some("Harpsichord")
        })
        .unwrap();
    let size = label
        .attribute("data-font-size")
        .unwrap()
        .parse::<f32>()
        .unwrap();
    assert!(size / 4.0 >= 2.7);
}

#[test]
fn repeated_long_part_name_only_indents_page_start_systems() {
    let mut score = Score::new("Page labels", 120, 4, 4, 0, 8);
    score.parts[0].name = "Violoncello".into();
    score.parts[0].short_name = "Violoncello".into();
    for index in [1, 3, 5] {
        score.parts[0].staves[0].measures[index].system_break = true;
    }
    score.parts[0].staves[0].measures[3].page_break = true;
    let config = {
        let mut value = PrintConfig::default();
        value.margin_left_mm = 20.0;
        value.safe_left_mm = 2.0;
        value
    };
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    assert!(output.layout.pages.len() >= 2);
    assert_eq!(
        output.system_insets_mm.len(),
        output
            .layout
            .pages
            .iter()
            .map(|page| page.systems.len())
            .sum::<usize>()
    );
    let mut found_unindented = false;
    for (page, svg) in output.layout.pages.iter().zip(&output.pages) {
        if page.systems.is_empty() {
            continue;
        }
        let doc = roxmltree::Document::parse(svg).unwrap();
        let label = doc
            .descendants()
            .find(|node| node.attribute("class") == Some("acorde-print-part-label"))
            .unwrap();
        assert!(
            label
                .attribute("data-font-size")
                .unwrap()
                .parse::<f32>()
                .unwrap()
                / 4.0
                >= 2.7
        );
        let size: f32 = label.attribute("data-font-size").unwrap().parse().unwrap();
        let transform = label
            .children()
            .find(|n| n.has_tag_name("path"))
            .unwrap()
            .attribute("transform")
            .unwrap();
        let values: Vec<f32> = transform
            .trim_start_matches("matrix(")
            .trim_end_matches(')')
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        let ink_left = values[4]
            + TextFont::new(FONT, 0)
                .unwrap()
                .measure(label.attribute("data-text").unwrap(), size)
                .unwrap()
                .left_mm;
        assert!(ink_left / 4.0 >= config.margin_left_mm + config.safe_left_mm - 0.05);
        for (index, system) in page.systems.iter().enumerate() {
            let inset = output.system_insets_mm[system.system_index];
            if index == 0 {
                assert!(inset > 0.0);
            } else {
                assert_eq!(inset, 0.0);
                found_unindented = true;
            }
        }
    }
    assert!(found_unindented);
}

#[test]
fn lyric_clears_the_next_staff_beam_after_label_reflow() {
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_lieder_just_for_today.mxl"
    ))
    .unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 8;
        value
    };
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    let page = output
        .pages
        .iter()
        .find(|page| page.contains("data-text=\"guide\""))
        .unwrap();
    let doc = roxmltree::Document::parse(page).unwrap();
    let lyric = doc
        .descendants()
        .find(|n| {
            n.attribute("class") == Some("acorde-lyric")
                && n.attribute("data-text") == Some("guide")
        })
        .unwrap();
    let size: f32 = lyric.attribute("data-font-size").unwrap().parse().unwrap();
    let transform = lyric
        .children()
        .find(|n| n.has_tag_name("path"))
        .unwrap()
        .attribute("transform")
        .unwrap();
    let values: Vec<f32> = transform
        .trim_start_matches("matrix(")
        .trim_end_matches(')')
        .split_whitespace()
        .map(|s| s.parse().unwrap())
        .collect();
    let previous = doc
        .descendants()
        .find(|n| n.attribute("data-print-note-addr") == Some("0:0:37:0:2"))
        .unwrap()
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-lyric"))
        .unwrap();
    let previous_transform = previous
        .children()
        .find(|n| n.has_tag_name("path"))
        .unwrap()
        .attribute("transform")
        .unwrap();
    let previous_values: Vec<f32> = previous_transform
        .trim_start_matches("matrix(")
        .trim_end_matches(')')
        .split_whitespace()
        .map(|s| s.parse().unwrap())
        .collect();
    assert!(
        (values[5] - previous_values[5]).abs() < 0.05,
        "adjacent syllables have different baselines: {} and {}",
        previous_values[5],
        values[5]
    );
    let ink = TextFont::new(FONT, 0)
        .unwrap()
        .measure("guide", size)
        .unwrap();
    let lyric_bounds = (
        values[4] + ink.left_mm,
        values[4] + ink.right_mm,
        values[5] + ink.bottom_mm,
    );
    let beams = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-beam"));
    let mut found = false;
    for beam in beams {
        let numbers: Vec<f32> = beam
            .attribute("points")
            .unwrap()
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|s| s.parse().ok())
            .collect();
        let left = numbers
            .iter()
            .step_by(2)
            .copied()
            .fold(f32::INFINITY, f32::min);
        let right = numbers
            .iter()
            .step_by(2)
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        let top = numbers
            .iter()
            .skip(1)
            .step_by(2)
            .copied()
            .fold(f32::INFINITY, f32::min);
        if left < lyric_bounds.1 && right > lyric_bounds.0 && top > values[5] - 20.0 {
            found = true;
            assert!(
                top > lyric_bounds.2 + 0.2,
                "beam top={top}, lyric bottom={}",
                lyric_bounds.2
            );
        }
    }
    assert!(found, "expected a beam under the lyric");
}

#[test]
fn authored_pizzicato_text_clears_the_spanning_barline() {
    // Wolf, Italian Serenade, measures 636–643, OpenScore/StringQuartets, CC0.
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/wolf_italian_serenade_pizz_excerpt.musicxml"
    ))
    .unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 8;
        value
    };
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let text = doc
        .descendants()
        .find(|n| {
            n.attribute("data-text") == Some("pizz.")
                && n.ancestors().any(|parent| {
                    parent.attribute("data-acorde-kind") == Some("measure")
                        && parent.attribute("data-part") == Some("2")
                        && parent.attribute("data-measure") == Some("1")
                })
        })
        .unwrap();
    let path = text.children().find(|n| n.has_tag_name("path")).unwrap();
    let matrix = path
        .attribute("transform")
        .unwrap()
        .strip_prefix("matrix(")
        .unwrap()
        .trim_end_matches(')')
        .split_whitespace()
        .map(|v| v.parse::<f32>().unwrap())
        .collect::<Vec<_>>();
    let size = text
        .attribute("data-font-size")
        .unwrap()
        .parse::<f32>()
        .unwrap();
    let metrics = TextFont::new(FONT, 0)
        .unwrap()
        .measure("pizz.", size)
        .unwrap();
    let shift = text
        .ancestors()
        .take_while(|n| n.attribute("data-acorde-kind") != Some("measure"))
        .find_map(|n| {
            n.attribute("transform")
                .and_then(|t| t.strip_prefix("translate("))
                .and_then(|t| t.strip_suffix(')'))
                .and_then(|t| t.split_whitespace().next())
                .and_then(|v| v.parse::<f32>().ok())
        })
        .unwrap_or(0.0);
    let ink_right = matrix[4]
        + shift
        + metrics.right_mm
        + (matrix[2] * metrics.top_mm).max(matrix[2] * metrics.bottom_mm);
    let line_x = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-barline"))
        .filter_map(|n| n.attribute("x1")?.parse::<f32>().ok())
        .filter(|&x| x > matrix[4] && x < matrix[4] + 50.0)
        .min_by(f32::total_cmp)
        .unwrap();
    let enclosure = text
        .children()
        .find(|n| n.attribute("class") == Some("acorde-text-enclosure"))
        .expect("MusicXML rectangle must be drawn");
    let number = |name| enclosure.attribute(name).unwrap().parse::<f32>().unwrap();
    let frame_left = number("x") - number("stroke-width") / 2.0 + shift;
    assert!(
        frame_left > line_x + 0.33,
        "frame left={frame_left}, barline={line_x}"
    );
    assert!(ink_right > line_x, "pizz. must be in its owning measure");
}

#[test]
fn musicxml_text_enclosure_survives_score_json_and_musicxml_roundtrip() {
    let source = include_str!("fixtures/wolf_italian_serenade_pizz_excerpt.musicxml");
    let score = acorde_io::parse_musicxml(source).unwrap();
    let styled = &score.parts[2].staves[0].measures[1].texts;
    assert!(
        styled
            .iter()
            .any(|t| t.text == "pizz." && t.enclosure.as_deref() == Some("rectangle"))
    );
    let screen =
        acorde_render_svg::render_svg(&score, &acorde_render_svg::SvgRenderOptions::default())
            .unwrap();
    assert!(screen.contains("class=\"acorde-text-enclosure\""));
    let json = serde_json::to_string(&score).unwrap();
    let decoded: Score = serde_json::from_str(&json).unwrap();
    let xml = acorde_io::serialize_musicxml(&decoded).unwrap();
    assert!(xml.contains("enclosure=\"rectangle\""));
    let reimported = acorde_io::parse_musicxml(&xml).unwrap();
    assert!(
        reimported.parts[2].staves[0].measures[1]
            .texts
            .iter()
            .any(|t| t.text == "pizz." && t.enclosure.as_deref() == Some("rectangle"))
    );
    let legacy: acorde_core::StyledText =
        serde_json::from_value(serde_json::json!({"style":"Expression", "text":"pizz."})).unwrap();
    assert_eq!(legacy.enclosure, None);
}

#[test]
fn unsupported_text_enclosure_roundtrips_but_rendering_reports_it() {
    let mut score = acorde_io::parse_musicxml(include_str!(
        "fixtures/wolf_italian_serenade_pizz_excerpt.musicxml"
    ))
    .unwrap();
    let text = score.parts[2].staves[0].measures[1]
        .texts
        .iter_mut()
        .find(|t| t.text == "pizz.")
        .unwrap();
    text.enclosure = Some("oval".to_string());
    let xml = acorde_io::serialize_musicxml(&score).unwrap();
    let parsed = acorde_io::parse_musicxml(&xml).unwrap();
    assert!(
        parsed.parts[2].staves[0].measures[1]
            .texts
            .iter()
            .any(|t| t.enclosure.as_deref() == Some("oval"))
    );
    let error = engrave_print_pages(&parsed, &PrintConfig::default(), FONT).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("unsupported text enclosure: oval"),
        "{error}"
    );
}

#[test]
fn rehearsal_enclosure_defaults_to_square_and_respects_explicit_none() {
    let direction = |label: &str, attr: &str| {
        format!(
            r#"<measure number="{label}"><direction><direction-type><rehearsal{attr}>{label}</rehearsal></direction-type></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note></measure>"#
        )
    };
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Part</part-name></score-part></part-list><part id="P1">{}{}{}{}</part></score-partwise>"#,
        direction("A", ""),
        direction("B", r#" enclosure="none""#),
        direction("C", r#" enclosure="square""#),
        direction("D", r#" enclosure="rectangle""#)
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].texts[0].enclosure,
        None
    );
    let roundtrip = acorde_io::serialize_musicxml(&score).unwrap();
    let reread = acorde_io::parse_musicxml(&roundtrip).unwrap();
    assert_eq!(
        reread.parts[0].staves[0].measures[0].texts[0].enclosure,
        None
    );
    assert_eq!(
        reread.parts[0].staves[0].measures[1].texts[0]
            .enclosure
            .as_deref(),
        Some("none")
    );
    let screen =
        acorde_render_svg::render_svg(&reread, &acorde_render_svg::SvgRenderOptions::default())
            .unwrap();
    assert_eq!(screen.matches("class=\"acorde-text-enclosure\"").count(), 3);
    let output = engrave_print_pages(&reread, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    for (label, boxed, square) in [
        ("A", true, true),
        ("B", false, false),
        ("C", true, true),
        ("D", true, false),
    ] {
        let text = doc
            .descendants()
            .find(|n| {
                n.attribute("data-text") == Some(label)
                    && n.attribute("class")
                        .is_some_and(|c| c.contains("acorde-measure-text-rehearsal-mark"))
            })
            .unwrap();
        let frame = text
            .children()
            .find(|n| n.attribute("class") == Some("acorde-text-enclosure"));
        assert_eq!(frame.is_some(), boxed, "{label}");
        if square {
            let frame = frame.unwrap();
            let width = frame.attribute("width").unwrap().parse::<f32>().unwrap();
            let height = frame.attribute("height").unwrap().parse::<f32>().unwrap();
            assert!((width - height).abs() < 0.01, "{label}: {width} x {height}");
        }
    }
}

#[test]
fn repeated_rehearsal_directions_are_all_printed() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Part</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><direction><direction-type><rehearsal>A</rehearsal></direction-type></direction><direction><direction-type><rehearsal enclosure="none">B</rehearsal></direction-type><offset>1</offset></direction><direction><direction-type><rehearsal>A</rehearsal></direction-type><offset>2</offset></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let score = acorde_io::parse_musicxml(&acorde_io::serialize_musicxml(&score).unwrap()).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let marks: Vec<_> = doc
        .descendants()
        .filter(|n| {
            n.attribute("class")
                .is_some_and(|c| c.contains("acorde-measure-text-rehearsal-mark"))
        })
        .collect();
    assert_eq!(
        marks
            .iter()
            .filter(|n| n.attribute("data-text") == Some("A"))
            .count(),
        2
    );
    assert_eq!(
        marks
            .iter()
            .filter(|n| n.attribute("data-text") == Some("B"))
            .count(),
        1
    );
    assert_eq!(
        marks
            .iter()
            .filter(|n| n
                .children()
                .any(|c| c.attribute("class") == Some("acorde-text-enclosure")))
            .count(),
        2
    );
}

#[test]
fn continued_volta_stays_within_exterior_ink_limit_on_each_page() {
    use acorde_core::VoltaBracket;
    let mut score = Score::new("Volta", 120, 4, 4, 0, 8);
    let measures = &mut score.parts[0].staves[0].measures;
    for measure in measures.iter_mut() {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 6), Duration::Whole)];
    }
    measures[0].volta = Some(VoltaBracket {
        number: 1,
        kind: "begin".into(),
        numbers: Vec::new(),
    });
    measures[7].volta = Some(VoltaBracket {
        number: 1,
        kind: "end".into(),
        numbers: Vec::new(),
    });
    let output = engrave_print_pages(
        &score,
        &{
            let mut value = PrintConfig::default();
            value.measures_per_system = 2;
            value.systems_per_page = Some(1);
            value
        },
        FONT,
    )
    .unwrap();
    assert!(output.pages.len() > 1);
    for (index, page) in output.pages.iter().enumerate() {
        let doc = roxmltree::Document::parse(page).unwrap();
        let bracket = doc
            .descendants()
            .find(|node| node.attribute("class") == Some("acorde-volta"))
            .unwrap();
        let values = bracket
            .attribute("d")
            .unwrap()
            .split(|ch: char| ch == ',' || ch.is_whitespace())
            .filter_map(|s| s.parse::<f32>().ok())
            .collect::<Vec<_>>();
        let top = values
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| pair[1])
            .fold(f32::INFINITY, f32::min);
        let page_top = index as f32 * 297.0 * 4.0;
        // 16 mm margin less the 6 mm allowed for ink outside the staves.
        assert!(
            top - page_top >= 10.0 * 4.0,
            "page {}, bracket top {}",
            index + 1,
            (top - page_top) / 4.0
        );
    }
}

#[test]
fn lower_staff_articulation_clears_upper_staff_lyric() {
    // MuseScore export of the CC0 OpenScore OMR 1003 source fixture.
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/openscore_omr_1003_export.musicxml"))
            .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lyric = doc
        .descendants()
        .find(|node| node.attribute("data-text") == Some("'No!'"))
        .unwrap();
    let path = lyric
        .children()
        .find(|node| node.has_tag_name("path"))
        .unwrap();
    let baseline: f32 = path
        .attribute("transform")
        .unwrap()
        .split_whitespace()
        .last()
        .unwrap()
        .trim_end_matches(')')
        .parse()
        .unwrap();
    let size: f32 = lyric.attribute("data-font-size").unwrap().parse().unwrap();
    let bottom = baseline
        + TextFont::new(FONT, 0)
            .unwrap()
            .measure("'No!'", size)
            .unwrap()
            .bottom_mm;
    let mark = doc
        .descendants()
        .find(|node| {
            node.attribute("data-print-note-addr") == Some("0:1:2:0:0")
                && node.descendants().any(|child| {
                    child.attribute("class") == Some("acorde-articulation acorde-staccato")
                })
        })
        .unwrap();
    let top: f32 = mark.attribute("data-print-top").unwrap().parse().unwrap();
    assert!(
        top > bottom,
        "lyric bottom {bottom}, articulation top {top}"
    );
}

#[test]
fn timed_dynamics_follow_their_positions_inside_a_sustained_note() {
    use acorde_core::{Dynamic, TimedDynamicDirection};
    let mut score = Score::new("Timed dynamics", 120, 4, 4, 0, 1);
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    measure.timed_dynamics = [1.0, 3.0]
        .into_iter()
        .map(|position_beats| TimedDynamicDirection {
            position_beats,
            dynamic: Dynamic::P,
            above: Some(false),
            components: Vec::new(),
        })
        .collect();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let positions = doc
        .descendants()
        .filter(|node| node.attribute("class") == Some("acorde-dynamic"))
        .map(|node| node.attribute("data-x").unwrap().parse::<f32>().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(positions.len(), 2);
    assert!(positions[1] > positions[0] + 1.0, "{positions:?}");
}

#[test]
fn composite_dynamic_is_printed_in_source_order() {
    use acorde_core::{Dynamic, DynamicDirectionComponent as C, TimedDynamicDirection};
    let mut score = Score::new("Composite dynamic", 120, 4, 4, 0, 1);
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    measure.timed_dynamics.push(TimedDynamicDirection {
        position_beats: 0.0,
        dynamic: Dynamic::Pp,
        above: Some(false),
        components: vec![
            C::Dynamic(Dynamic::P),
            C::Text("Das zweite mal".into()),
            C::Dynamic(Dynamic::Pp),
        ],
    });
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let group = doc
        .descendants()
        .find(|node| node.attribute("data-text") == Some("p Das zweite mal pp"))
        .unwrap();
    assert!(group.descendants().any(|node| node.has_tag_name("path")));
}

#[test]
fn measured_cutaway_keeps_timed_dynamic_on_rest() {
    use acorde_core::{Dynamic, TimedDynamicDirection};
    let mut score = Score::template(acorde_core::ScoreTemplate::Piano);
    score.parts[0].staves[1].presentation.cutaway = true;
    score.parts[0].staves[1].measures[0]
        .timed_dynamics
        .push(TimedDynamicDirection {
            position_beats: 0.0,
            dynamic: Dynamic::P,
            above: Some(false),
            components: Vec::new(),
        });
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let dynamic = doc
        .descendants()
        .find(|node| node.attribute("class") == Some("acorde-dynamic"))
        .unwrap();
    assert!(
        dynamic
            .ancestors()
            .any(|node| node.attribute("data-acorde-kind") == Some("measure")
                && node.attribute("data-staff") == Some("1"))
    );
}

#[test]
fn simultaneous_typed_hairpins_print_on_opposite_sides() {
    use acorde_core::{NotationSpanner, NotationSpannerKind, NoteAddr};
    let mut score = Score::new("Two wedges", 120, 2, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
    ];
    let start = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let end = NoteAddr {
        note: 1,
        ..start.clone()
    };
    score.spanners = ["above", "below"]
        .into_iter()
        .enumerate()
        .map(|(index, side)| {
            let mut value = NotationSpanner::new(
                format!("wedge-{index}"),
                NotationSpannerKind::HairpinCrescendo,
                start.clone(),
                end.clone(),
            );
            value.number = Some(index as u16 + 1);
            value.placement = Some(side.to_string());
            value
        })
        .collect();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let baselines = doc
        .descendants()
        .filter(|node| node.attribute("class") == Some("acorde-hairpin"))
        .map(|node| {
            let values = node
                .attribute("d")
                .unwrap()
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter_map(|value| value.parse::<f32>().ok())
                .collect::<Vec<_>>();
            (values[1] + values[5]) / 2.0
        })
        .collect::<Vec<_>>();
    assert_eq!(baselines.len(), 2);
    assert!(
        baselines[0] < baselines[1],
        "hairpins must straddle the staff: {baselines:?}"
    );
    let staff_lines = doc
        .descendants()
        .filter(|node| node.attribute("class") == Some("acorde-staff-line"))
        .filter_map(|node| {
            node.attribute("y1")
                .and_then(|value| value.parse::<f32>().ok())
        })
        .collect::<Vec<_>>();
    let top = staff_lines.iter().copied().fold(f32::INFINITY, f32::min);
    let bottom = staff_lines
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        baselines[0] < top && baselines[1] > bottom,
        "{baselines:?} versus staff {top}..{bottom}"
    );
}

#[test]
fn extracted_part_keeps_its_label_and_canonical_layout_identity_on_letter() {
    let mut score = vocal_score("word", 4);
    score.parts[0].name = "Voice".into();
    let mut second = score.parts[0].clone();
    second.name = "Viola".into();
    second.short_name = "Vla.".into();
    score.parts.push(second);
    let output = engrave_print_pages(
        &score,
        &{
            let mut value = PrintConfig::default();
            value.paper_size = acorde_layout::PaperSize::Letter;
            value.part_layout = acorde_layout::PartLayoutPolicy::ExtractedPart { part_index: 1 };
            value
        },
        FONT,
    )
    .unwrap();
    assert_eq!(output.layout.pages[0].width_mm, 215.9);
    assert_eq!(output.layout.pages[0].height_mm, 279.4);
    assert_eq!(
        output.layout.pages[0].publication.part_labels[0].part_index,
        1
    );
    assert!(output.pages[0].contains("data-text=\"Viola\""));
    assert!(!output.pages[0].contains("data-text=\"Voice\""));
    assert_eq!(output.staff_space_mm, 1.8);
}

#[test]
fn numbered_slurs_keep_their_sides_without_bowing_over_a_distant_voice() {
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_lieder_just_for_today.mxl"
    ))
    .unwrap();
    let output = engrave_print_pages(
        &score,
        &{
            let mut value = PrintConfig::default();
            value.measures_per_system = 8;
            value
        },
        FONT,
    )
    .unwrap();
    let mut treble_sides = Vec::new();
    let mut bass_count = 0;
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        for owner in doc
            .descendants()
            .filter(|n| n.attribute("data-print-slur") == Some("true"))
        {
            let address = owner.attribute("data-start-note-addr").unwrap();
            if address != "1:0:38:1:1" && address != "1:1:38:1:2" {
                continue;
            }
            let curve = owner
                .children()
                .find(|n| n.attribute("class") == Some("acorde-slur"))
                .unwrap();
            let values: Vec<f32> = curve
                .attribute("d")
                .unwrap()
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter_map(|s| s.parse().ok())
                .collect();
            let chord = (values[1] + values[5]) / 2.0;
            if address == "1:0:38:1:1" {
                treble_sides.push(values[3] < chord);
            } else {
                bass_count += 1;
                assert!(values[3] < chord);
                assert!(
                    chord - values[3] < 4.0 * 7.2,
                    "slur makes an excessive bow: {values:?}"
                );
            }
        }
    }
    assert_eq!(treble_sides.len(), 2);
    assert!(treble_sides.contains(&true) && treble_sides.contains(&false));
    assert_eq!(bass_count, 1);
}

#[test]
fn lyrics_clear_the_final_below_staff_tuplet_brackets_and_digits() {
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_lieder_webern_so_ich_traurig_bin.mxl"
    ))
    .unwrap();
    let output = engrave_print_pages(
        &score,
        &{
            let mut value = PrintConfig::default();
            value.measures_per_system = 8;
            value
        },
        FONT,
    )
    .unwrap();
    let font = TextFont::new(FONT, 0).unwrap();
    let mut checked = 0;
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        for (word, measure) in [("dir", "7"), ("singt", "14")] {
            let Some(text) = doc
                .descendants()
                .find(|n| n.attribute("data-text") == Some(word))
            else {
                continue;
            };
            let path = text.children().find(|n| n.has_tag_name("path")).unwrap();
            let baseline: f32 = path
                .attribute("transform")
                .unwrap()
                .split_whitespace()
                .last()
                .unwrap()
                .trim_end_matches(')')
                .parse()
                .unwrap();
            let size: f32 = text.attribute("data-font-size").unwrap().parse().unwrap();
            let ink_top = baseline + font.measure(word, size).unwrap().top_mm;
            let brackets: Vec<_> = doc
                .descendants()
                .filter(|n| {
                    n.attribute("data-print-tuplet") == Some("true")
                        && n.attribute("data-part") == Some("0")
                        && n.attribute("data-measure") == Some(measure)
                })
                .collect();
            assert!(!brackets.is_empty());
            for bracket in brackets {
                let bottom: f32 = bracket
                    .attribute("data-print-bottom")
                    .unwrap()
                    .parse()
                    .unwrap();
                assert!(ink_top > bottom + 0.2 * 7.2);
                checked += 1;
            }
        }
    }
    assert!(checked >= 2);
}

#[test]
fn second_verse_hyphens_and_extenders_use_their_own_lane_across_rows() {
    let mut score = vocal_score("la", 2);
    let make = |text: &str, syllabic: &str, extend| {
        serde_json::from_value(serde_json::json!({
            "verse":2,"lyric":{"text":text,"syllabic":syllabic,"extend":extend}
        }))
        .unwrap()
    };
    let bars = &mut score.parts[0].staves[0].measures;
    bars[0].voices[0][0]
        .additional_lyrics
        .push(make("sea", "begin", false));
    bars[0].voices[0][1]
        .additional_lyrics
        .push(make("son", "end", false));
    bars[0].voices[0][2]
        .additional_lyrics
        .push(make("hold", "single", true));
    bars[1].voices[0][1]
        .additional_lyrics
        .push(make("release", "single", false));
    let output = engrave_print_pages(
        &score,
        &{
            let mut value = PrintConfig::default();
            value.measures_per_system = 1;
            value
        },
        FONT,
    )
    .unwrap();
    let svg = output.pages.concat();
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let hyphens: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric-hyphen"))
        .collect();
    assert!(!hyphens.is_empty());
    assert!(hyphens.iter().all(|n| {
        n.attribute("data-verse") == Some("2")
            && n.attribute("data-start-note-addr") == Some("0:0:0:0:0")
            && n.attribute("data-end-note-addr") == Some("0:0:0:0:1")
    }));
    let lines: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric-extender"))
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].attribute("data-row"), Some("0"));
    assert_eq!(lines[1].attribute("data-row"), Some("1"));
    assert!(lines.iter().all(|n| n.attribute("data-verse") == Some("2")));
    let baseline = |label| {
        let text = doc
            .descendants()
            .find(|n| n.attribute("data-text") == Some(label))
            .unwrap();
        let path = text.children().find(|n| n.has_tag_name("path")).unwrap();
        path.attribute("transform")
            .unwrap()
            .split_whitespace()
            .last()
            .unwrap()
            .trim_end_matches(')')
            .parse::<f32>()
            .unwrap()
    };
    let y: f32 = lines[0].attribute("y1").unwrap().parse().unwrap();
    assert!((y - baseline("hold")).abs() < 0.02);
    let y: f32 = lines[1].attribute("y1").unwrap().parse().unwrap();
    assert!((y - baseline("release")).abs() < 0.02);
}

#[test]
fn arpeggio_numbers_join_matching_staves_and_keep_separate_rolls_separate() {
    let mut score = vocal_score("", 1);
    score.parts[0].name = "Piano".into();
    let mut bass = Staff::new(Clef::Bass);
    let mut lower = Measure::empty(4, 4);
    lower.voices[0] = vec![Note::new(Pitch::new(Step::C, 3), Duration::Whole)];
    bass.measures.push(lower);
    score.parts[0].staves.push(bass);
    for staff in &mut score.parts[0].staves {
        let note = &mut staff.measures[0].voices[0][0];
        note.lyric = None;
        note.arpeggiate = Some(true);
        note.arpeggio_number = Some(2);
    }
    let joined = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&joined.pages[0]).unwrap();
    let rolls: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-arpeggio"))
        .collect();
    assert_eq!(rolls.len(), 1);
    let numbers: Vec<f32> = rolls[0]
        .attribute("d")
        .unwrap()
        .split_whitespace()
        .filter_map(|s| s.parse().ok())
        .collect();
    let top = numbers[1];
    let bottom = *numbers.last().unwrap();
    let heads: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-notehead"))
        .filter_map(|n| n.attribute("cy"))
        .map(|s| s.parse().unwrap())
        .collect();
    assert!(top < *heads.first().unwrap() && bottom > *heads.last().unwrap());
    score.parts[0].staves[1].measures[0].voices[0][0].arpeggio_number = Some(3);
    let separate = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert_eq!(
        separate.pages[0]
            .matches("class=\"acorde-arpeggio\"")
            .count(),
        2
    );
}

#[test]
fn caption_wider_than_its_bars_crosses_barlines_instead_of_failing() {
    // Stanford, Op. 68 No. 9, measures 1-5 (OpenScore Lieder, CC0), issue #521.
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/openscore_lieder_stanford_ask_me_no_more_m1-5.musicxml"
    ))
    .unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 8;
        value
    };
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    let captions = output
        .pages
        .iter()
        .map(|page| page.matches("data-text=\"Andante espressivo").count())
        .sum::<usize>();
    assert_eq!(captions, 2, "choir and piano captions are both drawn");
}

#[test]
fn opening_tempo_spans_bars_without_widening_the_opening_measure() {
    let mut score = vocal_score("la", 4);
    let plain = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    score.parts[0].staves[0].measures[0].tempo_text = Some("Sehr fliessend und zart".into());
    let caption = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert_eq!(caption.measurements.measures, plain.measurements.measures);
    assert!(caption.pages[0].contains("data-text=\"Sehr fliessend und zart\""));
    score.parts[0].staves[0].measures[0].tempo_text = Some("Very long direction ".repeat(40));
    assert!(matches!(
        engrave_print_pages(&score, &PrintConfig::default(), FONT),
        Err(MeasuredEngravingError::DirectionTooWide)
    ));
}

#[test]
fn unit_only_metronome_keeps_words_on_either_side_of_its_note() {
    let mut score = vocal_score("la", 1);
    let bar = &mut score.parts[0].staves[0].measures[0];
    bar.tempo_text = Some("Sehr zart ( ca 112)".into());
    bar.metronome_mark = Some({
        let mut value = acorde_core::MetronomeMark::new(Duration::Eighth, 0);
        value.beat_unit_dots = 0;
        value.written = Some(acorde_core::MetronomeText {
            per_minute: String::new(),
            before: "Sehr zart (".into(),
            after: "ca 112)".into(),
        });
        value
    });
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let prefix = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("Sehr zart ("))
        .unwrap();
    let mark = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-metronome"))
        .unwrap();
    let suffix = mark
        .descendants()
        .find(|n| n.attribute("data-text") == Some("ca 112)"))
        .unwrap();
    assert!(prefix.range().start < mark.range().start && mark.range().start < suffix.range().start);
    assert_eq!(mark.attribute("data-beat-unit"), Some("eighth"));
    assert_eq!(
        mark.descendants()
            .filter(|n| n.has_tag_name("ellipse"))
            .count(),
        1
    );
    assert!(!mark.descendants().any(|n| {
        n.attribute("data-text")
            .is_some_and(|s| s.contains('=') || s.contains("=0"))
    }));
}

fn vocal_score(text: &str, measures: usize) -> Score {
    let mut score = Score::default();
    let mut staff = Staff::new(Clef::Treble);
    for index in 0..measures {
        let mut bar = Measure::empty(4, 4);
        bar.number = (index + 1) as u32;
        bar.voices[0] = [Step::C, Step::E, Step::G, Step::C]
            .into_iter()
            .map(|step| {
                let mut note = Note::new(Pitch::new(step, 4), Duration::Quarter);
                note.stem_up = Some(true);
                note.lyric = Some(Lyric {
                    placement_above: None,
                    text: text.into(),
                    syllabic: "single".into(),
                    extend: false,
                });
                note
            })
            .collect();
        staff.measures.push(bar);
    }
    let mut part = Part::new("Voice", "V.");
    part.staves = vec![staff];
    score.parts = vec![part];
    score
}

#[test]
fn measured_text_reflows_by_real_font_width_and_keeps_physical_size() {
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 8;
        value
    };
    let thin = engrave_print_pages(&vocal_score("iii", 8), &config, FONT).unwrap();
    let wide = engrave_print_pages(&vocal_score("WWW", 8), &config, FONT).unwrap();
    assert!(wide.measurements.measures[0].minimum_mm > thin.measurements.measures[0].minimum_mm);
    assert!(
        wide.layout
            .pages
            .iter()
            .map(|p| p.systems.len())
            .sum::<usize>()
            > thin
                .layout
                .pages
                .iter()
                .map(|p| p.systems.len())
                .sum::<usize>()
    );
    assert_eq!(wide.staff_space_mm, 1.8);
    let mut count = 0;
    for svg in &wide.pages {
        let document = roxmltree::Document::parse(svg).unwrap();
        assert!(!document.descendants().any(|n| n.has_tag_name("text")));
        for lyric in document
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-lyric"))
        {
            count += 1;
            let size: f32 = lyric.attribute("data-font-size").unwrap().parse().unwrap();
            assert!((size / 4.0 - 4.05).abs() < 0.001);
            assert!(lyric.children().any(|n| n.has_tag_name("path")));
        }
    }
    assert_eq!(count, 32);
    wide.layout.validate().unwrap();
}

#[test]
fn lyrics_share_a_baseline_and_legacy_render_scope_is_restored() {
    let score = vocal_score("word", 2);
    let original = serde_json::to_string(&score).unwrap();
    let config = PrintConfig::default();
    let legacy_layout = acorde_layout::compute_print_layout(&score, &config).unwrap();
    let before = render_print_page_svgs(&score, &legacy_layout).unwrap();
    let measured = engrave_print_pages(&score, &config, FONT).unwrap();
    let document = roxmltree::Document::parse(&measured.pages[0]).unwrap();
    let baselines = document
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric"))
        .map(|n| {
            n.children()
                .find(|child| child.has_tag_name("path"))
                .unwrap()
                .attribute("transform")
                .unwrap()
                .split_whitespace()
                .last()
                .unwrap()
                .trim_end_matches(')')
                .parse::<f32>()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(baselines.len(), 8);
    assert!(baselines.iter().all(|y| (*y - baselines[0]).abs() < 0.001));
    assert_eq!(
        before,
        render_print_page_svgs(&score, &legacy_layout).unwrap()
    );
    assert_eq!(original, serde_json::to_string(&score).unwrap());
    assert!(matches!(
        engrave_print_pages(&vocal_score("\u{10ffff}", 1), &config, FONT),
        Err(MeasuredEngravingError::Font(_))
    ));
    assert_eq!(
        before,
        render_print_page_svgs(&score, &legacy_layout).unwrap()
    );
}

#[test]
fn shaped_outlines_preserve_combining_marks_and_reject_missing_glyphs() {
    let font = TextFont::new(FONT, 0).unwrap();
    assert_eq!(
        font.outline("ä", 4.05).unwrap(),
        font.outline("a\u{308}", 4.05).unwrap()
    );
    assert!(font.outline("O", 4.05).unwrap().contains('Q'));
    assert_eq!(font.outline("  ", 4.05).unwrap(), "");
    assert!(font.outline("\u{10ffff}", 4.05).is_err());
}

#[test]
fn final_slur_geometry_clears_lyrics_on_the_previous_staff() {
    let mut score = vocal_score("word", 3);
    let mut piano = score.parts[0].clone();
    piano.name = "Piano".into();
    for bar in &mut piano.staves[0].measures {
        for note in &mut bar.voices[0] {
            note.lyric = None;
            note.pitches = vec![Pitch::new(Step::C, 5)];
            note.stem_up = Some(true);
        }
    }
    piano.staves[0].measures[0].voices[0][0].slur_start = true;
    piano.staves[0].measures[2].voices[0][3].slur_end = true;
    score.parts.push(piano);
    let output = engrave_print_pages(
        &score,
        &{
            let mut value = PrintConfig::default();
            value.measures_per_system = 8;
            value
        },
        FONT,
    )
    .unwrap();
    assert_eq!(output.layout.pages[0].systems.len(), 1);
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let font = TextFont::new(FONT, 0).unwrap();
    let lowest_lyric = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric"))
        .map(|n| {
            let path = n.children().find(|c| c.has_tag_name("path")).unwrap();
            let baseline: f32 = path
                .attribute("transform")
                .unwrap()
                .split_whitespace()
                .last()
                .unwrap()
                .trim_end_matches(')')
                .parse()
                .unwrap();
            baseline
                + font
                    .measure(
                        n.attribute("data-text").unwrap(),
                        n.attribute("data-font-size").unwrap().parse().unwrap(),
                    )
                    .unwrap()
                    .bottom_mm
        })
        .fold(f32::NEG_INFINITY, f32::max);
    let slur = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-slur"))
        .unwrap();
    let v: Vec<f32> = slur
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|v| v.parse().ok())
        .collect();
    for step in 0..=100 {
        let t = step as f32 / 100.0;
        let y = (1.0 - t).powi(2) * v[1] + 2.0 * t * (1.0 - t) * v[3] + t * t * v[5];
        assert!(
            y > lowest_lyric + 2.0,
            "slur {y} crosses lyric ink ending at {lowest_lyric}"
        );
    }
}

#[test]
fn slur_over_ledger_notes_clears_the_lyrics_of_the_part_above() {
    // Schubert, "Greisengesang" D. 778 (v15 holdout): a piano slur over ledger-line
    // notes ended nearer the voice staff than its own, so it was taken for a connector
    // between the two parts, reserved no room and was drawn through the word "nach."
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_lieder_schubert_greisengesang.mxl"
    ))
    .unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 8;
        value
    };
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    let font = TextFont::new(FONT, 0).unwrap();
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        let lyrics: Vec<[f32; 4]> = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-lyric"))
            .map(|n| {
                let path = n.children().find(|c| c.has_tag_name("path")).unwrap();
                let matrix: Vec<f32> = path
                    .attribute("transform")
                    .unwrap()
                    .trim_start_matches("matrix(")
                    .trim_end_matches(')')
                    .split_whitespace()
                    .map(|v| v.parse().unwrap())
                    .collect();
                let ink = font
                    .measure(
                        n.attribute("data-text").unwrap(),
                        n.attribute("data-font-size").unwrap().parse().unwrap(),
                    )
                    .unwrap();
                let dy = translated_y(n);
                [
                    matrix[4] + ink.left_mm,
                    matrix[4] + ink.right_mm,
                    matrix[5] + dy + ink.top_mm,
                    matrix[5] + dy + ink.bottom_mm,
                ]
            })
            .collect();
        for slur in doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-slur"))
        {
            let v: Vec<f32> = slur
                .attribute("d")
                .unwrap()
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter_map(|v| v.parse().ok())
                .collect();
            let dy = translated_y(slur);
            for step in 0..=100 {
                let t = step as f32 / 100.0;
                let x = (1.0 - t).powi(2) * v[0] + 2.0 * t * (1.0 - t) * v[2] + t * t * v[4];
                let y = (1.0 - t).powi(2) * v[1] + 2.0 * t * (1.0 - t) * v[3] + t * t * v[5] + dy;
                for [l, r, top, bottom] in &lyrics {
                    assert!(
                        !(x > *l && x < *r && y > *top && y < *bottom),
                        "slur point ({x}, {y}) inside lyric ink {l}..{r} x {top}..{bottom}"
                    );
                }
            }
        }
    }
}

#[test]
fn hidden_notation_layers_are_absent_from_print_but_keep_visible_slurs() {
    let score = acorde_io::parse_musicxml(include_str!(
        "../../../tests/fixtures/musicxml_hidden_notations.musicxml"
    ))
    .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let count = |class| {
        doc.descendants()
            .filter(|n| {
                n.attribute("class")
                    .is_some_and(|classes| classes.split_whitespace().any(|c| c == class))
            })
            .count()
    };
    assert_eq!(count("acorde-tuplet-number"), 0);
    assert_eq!(count("acorde-tuplet-bracket"), 0);
    assert_eq!(count("acorde-slur"), 1);
    assert_eq!(count("acorde-articulation"), 1);
    assert_eq!(count("acorde-notehead"), 3);
}

#[test]
fn unmatched_outgoing_chord_ties_keep_each_pitch_without_joining_the_next_note() {
    let mut score = Score::new("open ties", 120, 4, 4, 0, 1);
    let mut chord = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    chord.pitches.push(Pitch::new(Step::E, 5));
    chord.tie_start = true;
    chord.pitch_tie_starts = vec![true, true];
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![chord, Note::new(Pitch::new(Step::G, 5), Duration::Quarter)];
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let next = doc
        .descendants()
        .find(|n| n.attribute("data-note-addr") == Some("0:0:0:0:1"))
        .unwrap();
    let next_x: f32 = next
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-notehead"))
        .unwrap()
        .attribute("cx")
        .unwrap()
        .parse()
        .unwrap();
    let ties: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-tie"))
        .collect();
    assert_eq!(ties.len(), 2);
    for tie in ties {
        let coordinates: Vec<f32> = tie
            .attribute("d")
            .unwrap()
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|s| s.parse().ok())
            .collect();
        assert!(coordinates[6] < next_x - 0.1 * 7.2);
    }
}

#[test]
fn tie_can_continue_in_another_voice_without_a_same_voice_match() {
    let mut score = Score::new("tie changes voice", 120, 4, 4, 0, 1);
    let mut start = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    start.tie_start = true;
    let mut destination = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    destination.tie_end = true;
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0] = vec![start, Note::new(Pitch::new(Step::G, 5), Duration::Quarter)];
    measure.voices[1] = vec![Note::rest(Duration::Quarter), destination];
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let tie = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-tie"))
        .unwrap();
    let coordinates: Vec<f32> = tie
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|s| s.parse().ok())
        .collect();
    let head = doc
        .descendants()
        .find(|n| n.attribute("data-note-addr") == Some("0:0:0:1:1"))
        .unwrap()
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-notehead"))
        .unwrap();
    let target_x: f32 = head.attribute("cx").unwrap().parse().unwrap();
    assert!(
        (coordinates[6] - (target_x - 4.03)).abs() < 0.2,
        "tie must reach destination, got {} and {target_x}",
        coordinates[6]
    );
    score.parts[0].staves[0].measures[0].voices[1][1].tie_end = false;
    let without_end = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&without_end.pages[0]).unwrap();
    let tie = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-tie"))
        .unwrap();
    let coordinates: Vec<f32> = tie
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|s| s.parse().ok())
        .collect();
    assert!(
        coordinates[6] < target_x - 8.0,
        "a note without a tie end must not be connected"
    );
}

#[test]
fn tie_can_change_voice_when_source_voice_becomes_a_rest() {
    let mut score = Score::new("tie changes voice at rest", 120, 4, 4, 0, 1);
    let mut start = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    start.tie_start = true;
    let mut destination = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    destination.tie_end = true;
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0] = vec![start, Note::rest(Duration::Quarter)];
    measure.voices[1] = vec![Note::rest(Duration::Quarter), destination];
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let tie = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-tie"))
        .unwrap();
    let coordinates: Vec<f32> = tie
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|s| s.parse().ok())
        .collect();
    let target = doc
        .descendants()
        .find(|n| n.attribute("data-note-addr") == Some("0:0:0:1:1"))
        .unwrap()
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-notehead"))
        .unwrap();
    let x: f32 = target.attribute("cx").unwrap().parse().unwrap();
    assert!(
        (coordinates[6] - (x - 4.03)).abs() < 0.2,
        "tie ends at {}, target at {x}",
        coordinates[6]
    );
    // A later tied note of the same pitch is not the continuation at this beat.
    score.parts[0].staves[0].measures[0].voices[1].insert(1, Note::rest(Duration::Quarter));
    let later = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&later.pages[0]).unwrap();
    let tie = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-tie"))
        .unwrap();
    let coordinates: Vec<f32> = tie
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|s| s.parse().ok())
        .collect();
    let target = doc
        .descendants()
        .find(|n| n.attribute("data-note-addr") == Some("0:0:0:1:2"))
        .unwrap()
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-notehead"))
        .unwrap();
    let later_x: f32 = target.attribute("cx").unwrap().parse().unwrap();
    assert!(
        coordinates[6] < later_x - 8.0,
        "tie must not reach a later onset"
    );
}

#[test]
fn tie_changes_voice_at_a_rest_across_a_page_break() {
    let mut score = Score::new("tie changes voice across page", 120, 4, 4, 0, 1);
    let mut start = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
    start.tie_start = true;
    let first = &mut score.parts[0].staves[0].measures[0];
    first.page_break = true;
    first.voices[0] = vec![start];
    let mut destination = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
    destination.tie_end = true;
    let mut second = Measure::empty(4, 4);
    second.voices[0] = vec![Note::rest(Duration::Whole)];
    second.voices[1] = vec![destination];
    score.parts[0].staves[0].measures.push(second);
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert_eq!(output.pages.len(), 2);
    for svg in &output.pages {
        let doc = roxmltree::Document::parse(svg).unwrap();
        assert_eq!(
            doc.descendants()
                .filter(|n| n.attribute("class") == Some("acorde-tie"))
                .count(),
            1
        );
    }
}

#[test]
fn tie_changes_voice_when_original_voice_has_no_following_event() {
    let mut score = Score::new("tie changes voice at voice end", 120, 4, 4, 0, 1);
    let mut start = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    start.tie_start = true;
    let mut destination = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    destination.tie_end = true;
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0] = vec![start];
    measure.voices[1] = vec![Note::rest(Duration::Quarter), destination];
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let tie = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-tie"))
        .unwrap();
    let coordinates: Vec<f32> = tie
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|s| s.parse().ok())
        .collect();
    let target = doc
        .descendants()
        .find(|n| n.attribute("data-note-addr") == Some("0:0:0:1:1"))
        .unwrap()
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-notehead"))
        .unwrap();
    let x: f32 = target.attribute("cx").unwrap().parse().unwrap();
    assert!(
        (coordinates[6] - (x - 4.03)).abs() < 0.2,
        "tie ends at {}, target at {x}",
        coordinates[6]
    );
    score.parts[0].staves[0].measures[0].voices[1][1].tie_end = false;
    let result = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&result.pages[0]).unwrap();
    let tie = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-tie"))
        .unwrap();
    let values: Vec<f32> = tie
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|s| s.parse().ok())
        .collect();
    assert!(
        values[6] < x - 8.0,
        "an unmarked note must not become the tie endpoint"
    );
}

#[test]
fn tie_changes_voice_after_bar_without_a_source_voice_event() {
    let mut score = Score::new("tie changes voice at bar", 120, 4, 4, 0, 1);
    let mut start = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
    start.tie_start = true;
    let first = &mut score.parts[0].staves[0].measures[0];
    first.page_break = true;
    first.voices[0] = vec![start];
    let mut destination = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
    destination.tie_end = true;
    let mut second = Measure::empty(4, 4);
    second.voices[0].clear();
    second.voices[1] = vec![destination];
    score.parts[0].staves[0].measures.push(second);
    let result = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert_eq!(result.pages.len(), 2);
    for svg in result.pages {
        let doc = roxmltree::Document::parse(&svg).unwrap();
        assert_eq!(
            doc.descendants()
                .filter(|n| n.attribute("class") == Some("acorde-tie"))
                .count(),
            1
        );
    }
}

#[test]
fn tie_does_not_jump_from_an_incomplete_voice_to_the_next_bar() {
    let mut score = Score::new("tie does not skip beats", 120, 4, 4, 0, 1);
    let mut start = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    start.tie_start = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![start];
    let mut destination = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    destination.tie_end = true;
    let mut second = Measure::empty(4, 4);
    second.voices[0] = vec![destination];
    score.parts[0].staves[0].measures.push(second);
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let tie = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-tie"))
        .unwrap();
    let values: Vec<f32> = tie
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|s| s.parse().ok())
        .collect();
    let target = doc
        .descendants()
        .find(|n| n.attribute("data-note-addr") == Some("0:0:1:0:0"))
        .unwrap()
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-notehead"))
        .unwrap();
    let target_x: f32 = target.attribute("cx").unwrap().parse().unwrap();
    assert!(
        values[6] < target_x - 8.0,
        "tie must not skip the remaining beats"
    );
}

#[test]
fn unmatched_outgoing_tie_remains_visible_before_a_system_break() {
    let mut score = Score::new("open tie across system", 120, 4, 4, 0, 1);
    let mut start = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
    start.tie_start = true;
    let first = &mut score.parts[0].staves[0].measures[0];
    first.system_break = true;
    first.voices[0] = vec![start];
    let mut next = Measure::empty(4, 4);
    next.voices[0] = vec![Note::new(Pitch::new(Step::D, 5), Duration::Whole)];
    score.parts[0].staves[0].measures.push(next);
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let count: usize = output
        .pages
        .iter()
        .map(|svg| {
            let doc = roxmltree::Document::parse(svg).unwrap();
            doc.descendants()
                .filter(|n| n.attribute("class") == Some("acorde-tie"))
                .count()
        })
        .sum();
    assert_eq!(
        count, 1,
        "the unmatched start must leave an open arc on the first system"
    );
}

#[test]
fn outgoing_tie_at_the_end_of_a_voice_has_a_short_visible_stub() {
    let mut score = Score::new("ending tie", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
    note.tie_start = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    assert_eq!(
        doc.descendants()
            .filter(|n| n.attribute("class") == Some("acorde-tie"))
            .count(),
        1
    );
}

#[test]
fn gossec_grace_slur_ends_at_notehead_before_the_stem() {
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_gossec_quartet_rh189.mxl"
    ))
    .unwrap();
    let output = engrave_print_pages(
        &score,
        &{
            let mut value = PrintConfig::default();
            value.measures_per_system = 8;
            value
        },
        FONT,
    )
    .unwrap();
    let first_page = roxmltree::Document::parse(&output.pages[0]).unwrap();
    // In this score the initial crowded draft reserves excessive space between
    // the second violin and viola. The final curves and fingerings must remain
    // clear without retaining that obsolete reservation.
    let staff_lines = first_page
        .descendants()
        .filter(|node| node.attribute("class") == Some("acorde-staff-line"))
        .collect::<Vec<_>>();
    let staff_top = |index: usize| {
        staff_lines[index * 5]
            .attribute("y1")
            .unwrap()
            .parse::<f32>()
            .unwrap()
    };
    let upper_staff_distance_mm = (staff_top(2) - staff_top(1)) / 4.0;
    assert!(
        upper_staff_distance_mm < 21.0,
        "second violin to viola: {upper_staff_distance_mm} mm"
    );

    let principal = first_page
        .descendants()
        .find(|n| n.attribute("data-note-addr") == Some("0:0:1:0:2"))
        .unwrap();
    let head = principal
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-notehead"))
        .unwrap();
    let stem = principal
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-stem"))
        .unwrap();
    let head_y: f32 = head.attribute("cy").unwrap().parse().unwrap();
    let stem_x: f32 = stem.attribute("x1").unwrap().parse().unwrap();
    let connector = first_page
        .descendants()
        .find(|n| {
            n.attribute("data-start-note-addr") == Some("0:0:1:0:0")
                && n.attribute("data-end-note-addr") == Some("0:0:1:0:2")
        })
        .unwrap();
    let path = connector
        .children()
        .find(|n| n.has_tag_name("path"))
        .unwrap();
    let coordinates: Vec<f32> = path
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|s| s.parse().ok())
        .collect();
    assert!(coordinates[4] < stem_x - 0.1 * 7.2);
    assert!(coordinates[5] > head_y && coordinates[5] < head_y + 7.2);
    assert!(coordinates[3] > (coordinates[1] + coordinates[5]) / 2.0);
    let outer = first_page
        .descendants()
        .find(|n| {
            n.attribute("data-start-note-addr") == Some("0:0:1:0:0")
                && n.attribute("data-end-note-addr") == Some("0:0:1:0:3")
        })
        .unwrap();
    let outer_path = outer.children().find(|n| n.has_tag_name("path")).unwrap();
    let outer_coordinates: Vec<f32> = outer_path
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|s| s.parse().ok())
        .collect();
    assert!(
        outer_coordinates[3] < (outer_coordinates[1] + outer_coordinates[5]) / 2.0,
        "authored outer phrase must remain above: {outer_coordinates:?}"
    );
    assert!(
        (outer_coordinates[1] + outer_coordinates[5]) / 2.0 - outer_coordinates[3] < 4.0 * 7.2,
        "grace stem must not force an oversized bow: {outer_coordinates:?}"
    );
    let grace = first_page
        .descendants()
        .find(|n| n.attribute("data-note-addr") == Some("0:0:1:0:1"))
        .unwrap()
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-notehead"))
        .unwrap();
    let number = |name| grace.attribute(name).unwrap().parse::<f32>().unwrap();
    let (head_x, head_y, head_radius_y) = (number("cx"), number("cy"), number("ry"));
    let t = (head_x - outer_coordinates[0]) / (outer_coordinates[4] - outer_coordinates[0]);
    assert!((0.0..1.0).contains(&t));
    let curve_y = (1.0 - t).powi(2) * outer_coordinates[1]
        + 2.0 * t * (1.0 - t) * outer_coordinates[3]
        + t.powi(2) * outer_coordinates[5];
    assert!(
        curve_y < head_y - head_radius_y,
        "slur crosses grace notehead"
    );
}

#[test]
fn gossec_fingerings_remain_nearer_their_own_staff_than_the_previous_violin() {
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_gossec_quartet_rh189.mxl"
    ))
    .unwrap();
    let output = engrave_print_pages(
        &score,
        &{
            let mut value = PrintConfig::default();
            value.measures_per_system = 8;
            value
        },
        FONT,
    )
    .unwrap();
    let font = TextFont::new(FONT, 0).unwrap();
    let mut checked = 0;
    for (svg, page) in output.pages.iter().zip(&output.layout.pages) {
        let Some(row) = page
            .systems
            .iter()
            .position(|system| system.measure_indices.contains(&75))
        else {
            continue;
        };
        let doc = roxmltree::Document::parse(svg).unwrap();
        let staff_edges: Vec<(f32, f32)> = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff"))
            .map(|staff| {
                staff
                    .children()
                    .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
                    .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap())
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), y| {
                        (a.min(y), b.max(y))
                    })
            })
            .collect();
        let previous_bottom = staff_edges[row * 4].1;
        let own_top = staff_edges[row * 4 + 1].0;
        for mark in doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-fingering"))
        {
            let owner = mark
                .ancestors()
                .find(|n| n.attribute("data-note-addr").is_some())
                .unwrap();
            if owner.attribute("data-measure") != Some("75") {
                continue;
            }
            assert_eq!(owner.attribute("data-part"), Some("1"));
            let glyph = mark.children().find(|n| n.has_tag_name("path")).unwrap();
            let matrix: Vec<f32> = glyph
                .attribute("transform")
                .unwrap()
                .trim_start_matches("matrix(")
                .trim_end_matches(')')
                .split_whitespace()
                .map(|s| s.parse().unwrap())
                .collect();
            let shift: f32 = mark
                .ancestors()
                .take_while(|n| n.attribute("class") != Some("acorde-print-notation acorde-score"))
                .filter_map(|n| n.attribute("transform"))
                .map(|s| {
                    s.trim_start_matches("translate(")
                        .trim_end_matches(')')
                        .split_whitespace()
                        .nth(1)
                        .unwrap()
                        .parse::<f32>()
                        .unwrap()
                })
                .sum();
            let metrics = font
                .measure(
                    "3",
                    mark.attribute("data-font-size").unwrap().parse().unwrap(),
                )
                .unwrap();
            let top = matrix[5] + shift + metrics.top_mm;
            let bottom = matrix[5] + shift + metrics.bottom_mm;
            assert!(top > previous_bottom && bottom < own_top);
            assert!(
                own_top - bottom < top - previous_bottom,
                "second-violin fingering reads as previous-staff notation: {top}..{bottom} between {previous_bottom} and {own_top}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 3);
}

#[test]
fn authored_dynamic_side_takes_precedence_over_the_lyric_policy() {
    for has_lyrics in [false, true] {
        for above in [false, true] {
            let mut score = vocal_score("word", 1);
            for note in &mut score.parts[0].staves[0].measures[0].voices[0] {
                if !has_lyrics {
                    note.lyric = None;
                }
            }
            let note = &mut score.parts[0].staves[0].measures[0].voices[0][0];
            note.dynamic = Some(acorde_core::Dynamic::P);
            note.dynamic_above = Some(above);
            let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
            let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
            let dynamic = doc
                .descendants()
                .find(|n| n.attribute("class") == Some("acorde-dynamic"))
                .unwrap();
            let translate: f32 = dynamic
                .ancestors()
                .filter_map(|n| n.attribute("transform"))
                .filter_map(|s| {
                    s.strip_prefix("translate(0 ")
                        .and_then(|s| s.strip_suffix(')'))
                })
                .map(|s| s.parse::<f32>().unwrap())
                .sum();
            let top = dynamic
                .attribute("data-print-top")
                .unwrap()
                .parse::<f32>()
                .unwrap()
                + translate;
            let bottom = dynamic
                .attribute("data-print-bottom")
                .unwrap()
                .parse::<f32>()
                .unwrap()
                + translate;
            let staff_lines: Vec<f32> = doc
                .descendants()
                .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
                .map(|n| n.attribute("y1").unwrap().parse().unwrap())
                .collect();
            let staff_top = staff_lines.iter().copied().fold(f32::INFINITY, f32::min);
            let staff_bottom = staff_lines
                .iter()
                .copied()
                .fold(f32::NEG_INFINITY, f32::max);
            assert!(
                if above {
                    bottom < staff_top
                } else {
                    top > staff_bottom
                },
                "authored above={above}, lyrics={has_lyrics}, dynamic={top}..{bottom}, staff={staff_top}..{staff_bottom}"
            );
        }
    }
}

#[test]
fn dynamic_authored_under_a_sung_staff_sits_above_one_lyric_line() {
    let mut score = vocal_score("word", 1);
    let note = &mut score.parts[0].staves[0].measures[0].voices[0][1];
    note.dynamic = Some(acorde_core::Dynamic::F);
    note.dynamic_above = Some(false);
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let shift = |node: roxmltree::Node| -> f32 {
        node.ancestors()
            .filter_map(|n| n.attribute("transform"))
            .filter_map(|s| s.strip_prefix("translate(")?.strip_suffix(')'))
            .map(|s| {
                s.split_whitespace()
                    .nth(1)
                    .map_or(0.0, |y| y.parse().unwrap())
            })
            .sum()
    };
    let baselines: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric"))
        .map(|n| {
            let path = n.descendants().find(|c| c.has_tag_name("path")).unwrap();
            let matrix: Vec<f32> = path
                .attribute("transform")
                .unwrap()
                .trim_start_matches("matrix(")
                .trim_end_matches(')')
                .split_whitespace()
                .map(|v| v.parse().unwrap())
                .collect();
            matrix[5] + shift(n)
        })
        .collect();
    assert_eq!(baselines.len(), 4);
    assert!(
        baselines.iter().all(|y| (y - baselines[0]).abs() < 0.01),
        "one lyric line: {baselines:?}"
    );
    let dynamic = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-dynamic"))
        .unwrap();
    let bottom = dynamic
        .attribute("data-print-bottom")
        .unwrap()
        .parse::<f32>()
        .unwrap()
        + shift(dynamic);
    let staff_bottom = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap())
        .fold(f32::NEG_INFINITY, f32::max);
    let lyric_top = baselines[0] - 2.0 * 7.2;
    assert!(
        bottom > staff_bottom && bottom < lyric_top,
        "dynamic bottom {bottom} between staff {staff_bottom} and lyric top {lyric_top}"
    );
}

#[test]
fn grand_staff_expression_defaults_preserve_explicit_sides_and_lyric_space() {
    for (placement, lyrics, below) in [
        (None, false, true),
        (Some("above"), false, false),
        (Some("below"), false, true),
        (None, true, false),
    ] {
        let mut score = vocal_score("word", 1);
        let bar = &mut score.parts[0].staves[0].measures[0];
        if !lyrics {
            for note in &mut bar.voices[0] {
                note.lyric = None;
            }
        }
        bar.texts.push(
            serde_json::from_value(
                serde_json::json!({"style":"Expression", "text":"legato", "placement": placement}),
            )
            .unwrap(),
        );
        let mut bass = Staff::new(Clef::Bass);
        bass.measures.push(Measure::empty(4, 4));
        score.parts[0].staves.push(bass);
        let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
        let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
        let text = doc
            .descendants()
            .find(|n| n.attribute("data-text") == Some("legato"))
            .unwrap();
        let matrix = text
            .children()
            .find_map(|n| n.attribute("transform"))
            .unwrap();
        let y: f32 = matrix
            .strip_prefix("matrix(")
            .unwrap()
            .trim_end_matches(')')
            .split_whitespace()
            .last()
            .unwrap()
            .parse()
            .unwrap();
        let shift: f32 = text
            .ancestors()
            .filter_map(|n| n.attribute("transform"))
            .filter_map(|s| {
                s.strip_prefix("translate(0 ")
                    .and_then(|s| s.strip_suffix(')'))
            })
            .map(|s| s.parse::<f32>().unwrap())
            .sum();
        let staff = doc
            .descendants()
            .find(|n| n.attribute("class") == Some("acorde-staff"))
            .unwrap();
        let lines: Vec<f32> = staff
            .children()
            .filter(|n| n.has_tag_name("line"))
            .map(|n| n.attribute("y1").unwrap().parse().unwrap())
            .collect();
        let top = lines.iter().copied().fold(f32::INFINITY, f32::min);
        let bottom = lines.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            if below {
                y + shift > bottom
            } else {
                y + shift < top
            },
            "placement={placement:?}, lyrics={lyrics}, baseline={}, staff={top}..{bottom}",
            y + shift
        );
        assert_eq!(
            score.parts[0].staves[0].measures[0].texts[0]
                .placement
                .as_deref(),
            placement
        );
    }
}

#[test]
fn cross_staff_dynamic_is_placed_against_its_written_staff() {
    let mut score = vocal_score("word", 1);
    let mut note = Note::new(Pitch::new(Step::F, 3), Duration::Whole);
    note.cross_staff = Some(acorde_core::CrossStaff {
        target_staff: 1,
        target_voice: None,
    });
    note.dynamic = Some(acorde_core::Dynamic::P);
    note.dynamic_above = Some(true);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let mut bass = Staff::new(Clef::Bass);
    bass.measures.push(Measure::empty(4, 4));
    score.parts[0].staves.push(bass);
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let dynamic = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-dynamic"))
        .unwrap();
    let translate: f32 = dynamic
        .ancestors()
        .filter_map(|n| n.attribute("transform"))
        .filter_map(|s| {
            s.strip_prefix("translate(0 ")
                .and_then(|s| s.strip_suffix(')'))
        })
        .map(|s| s.parse::<f32>().unwrap())
        .sum();
    let top = dynamic
        .attribute("data-print-top")
        .unwrap()
        .parse::<f32>()
        .unwrap()
        + translate;
    let bottom = dynamic
        .attribute("data-print-bottom")
        .unwrap()
        .parse::<f32>()
        .unwrap()
        + translate;
    let staff_edge = |staff: usize, upper: bool| {
        let group = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff"))
            .nth(staff)
            .unwrap();
        group
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
            .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap())
            .fold(
                if upper {
                    f32::INFINITY
                } else {
                    f32::NEG_INFINITY
                },
                |a, b| if upper { a.min(b) } else { a.max(b) },
            )
    };
    assert!(
        top > staff_edge(0, false),
        "dynamic moved above its voice's source staff: {top}"
    );
    assert!(
        bottom < staff_edge(1, true),
        "dynamic is not above its written staff: {bottom}"
    );
}

#[test]
fn cross_staff_notes_do_not_push_a_direction_below_the_neighboring_staff() {
    let mut score = vocal_score("word", 3);
    score.parts[0].name = "Piano".into();
    let mut bass = Staff::new(Clef::Bass);
    for bar in &mut score.parts[0].staves[0].measures {
        for note in &mut bar.voices[0] {
            note.lyric = None;
        }
        let mut lower = Measure::empty(4, 4);
        lower.voices[0] = vec![Note::new(Pitch::new(Step::C, 3), Duration::Whole)];
        bass.measures.push(lower);
    }
    score.parts[0].staves.push(bass);
    let bar = &mut score.parts[0].staves[0].measures[0];
    bar.texts.push(
        serde_json::from_value(
            serde_json::json!({"style":"Expression","text":"rall.","placement":"below"}),
        )
        .unwrap(),
    );
    let note = &mut bar.voices[0][0];
    note.cross_staff = Some(acorde_core::CrossStaff {
        target_staff: 1,
        target_voice: None,
    });
    note.pitches = vec![Pitch::new(Step::F, 3)];
    note.dynamic = Some(acorde_core::Dynamic::Mp);
    note.slur_start = true;
    score.parts[0].staves[0].measures[2].voices[0][3].slur_end = true;
    let output = engrave_print_pages(
        &score,
        &{
            let mut value = PrintConfig::default();
            value.measures_per_system = 8;
            value
        },
        FONT,
    )
    .unwrap();
    assert_eq!(output.pages.len(), 1);
    assert!(output.layout.pages[0].systems[0].height_mm < 150.0);
    assert!(output.pages[0].contains("data-print-slur=\"true\""));
    assert!(output.pages[0].contains("data-text=\"rall.\""));
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let dynamic = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-dynamic"))
        .unwrap();
    let translate: f32 = dynamic
        .ancestors()
        .filter_map(|n| n.attribute("transform"))
        .filter_map(|s| {
            s.strip_prefix("translate(0 ")
                .and_then(|s| s.strip_suffix(')'))
        })
        .map(|s| s.parse::<f32>().unwrap())
        .sum();
    let top = dynamic
        .attribute("data-print-top")
        .unwrap()
        .parse::<f32>()
        .unwrap()
        + translate;
    let bottom = dynamic
        .attribute("data-print-bottom")
        .unwrap()
        .parse::<f32>()
        .unwrap()
        + translate;
    for staff in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff"))
    {
        for line in staff.children().filter(|n| n.has_tag_name("line")) {
            let y = line.attribute("y1").unwrap().parse::<f32>().unwrap();
            assert!(
                y < top || y > bottom,
                "dynamic crosses staff line at {y}: {top}..{bottom}"
            );
        }
    }
}

#[test]
fn authored_cross_staff_tuplets_do_not_inflate_staff_spacing_or_reappear_when_hidden() {
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_lieder_brahms_gestillte_sehnsucht.mxl"
    ))
    .unwrap();
    let output = engrave_print_pages(
        &score,
        &{
            let mut value = PrintConfig::default();
            value.measures_per_system = 8;
            value
        },
        FONT,
    )
    .unwrap();
    assert_eq!(output.staff_space_mm, 1.8);
    assert!(
        output
            .layout
            .pages
            .iter()
            .flat_map(|p| &p.systems)
            .all(|s| s.height_mm < 180.0)
    );
    let visible_starts = score
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .flat_map(|s| &s.measures)
        .flat_map(|m| &m.voices)
        .flatten()
        .filter(|n| {
            n.tuplet_display
                .as_ref()
                .is_some_and(|d| d.number != acorde_core::TupletNumberDisplay::None)
        })
        .count();
    let printed = output
        .pages
        .iter()
        .map(|p| {
            roxmltree::Document::parse(p)
                .unwrap()
                .descendants()
                .filter(|n| n.attribute("class") == Some("acorde-tuplet-number"))
                .count()
        })
        .sum::<usize>();
    assert_eq!(printed, visible_starts);
    let first = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let head_x = |address| {
        first
            .descendants()
            .find(|n| n.attribute("data-note-addr") == Some(address))
            .unwrap()
            .descendants()
            .find(|n| n.attribute("class") == Some("acorde-notehead"))
            .unwrap()
            .attribute("cx")
            .unwrap()
            .parse::<f32>()
            .unwrap()
    };
    assert_eq!(
        head_x("2:0:1:0:1"),
        head_x("2:0:1:1:1"),
        "opposite stems on a shared filled unison must share the head"
    );
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        for tuplet in doc
            .descendants()
            .filter(|n| n.attribute("data-print-tuplet") == Some("true"))
        {
            let number = |name| tuplet.attribute(name).unwrap().parse::<f32>().unwrap();
            let shift: f32 = tuplet
                .ancestors()
                .filter_map(|n| n.attribute("data-print-tuplet-shift"))
                .map(|v| v.parse::<f32>().unwrap())
                .sum();
            let (left, right, top, bottom) = (
                number("data-print-left"),
                number("data-print-right"),
                number("data-print-top") + shift,
                number("data-print-bottom") + shift,
            );
            for slur in doc
                .descendants()
                .filter(|n| n.attribute("class") == Some("acorde-slur"))
            {
                let p = slur
                    .attribute("d")
                    .unwrap()
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter_map(|v| v.parse::<f32>().ok())
                    .collect::<Vec<_>>();
                if p.len() != 10 {
                    continue;
                }
                for step in 0..=200 {
                    let t = step as f32 / 200.0;
                    let x = (1.0 - t).powi(2) * p[0] + 2.0 * (1.0 - t) * t * p[2] + t * t * p[4];
                    let y = (1.0 - t).powi(2) * p[1] + 2.0 * (1.0 - t) * t * p[3] + t * t * p[5];
                    assert!(
                        !(left < x && x < right && top < y && y < bottom),
                        "slur crosses visible tuplet at measure {:?}",
                        tuplet.attribute("data-measure")
                    );
                }
            }
        }
    }
}

#[test]
fn measured_systems_share_room_between_staggered_ink() {
    // Four staves (voice, viola, piano). Before systems were spaced from their
    // ink skylines this fixture needed 15 pages at four measures per system.
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_lieder_brahms_gestillte_sehnsucht.mxl"
    ))
    .unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 4;
        value
    };
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    assert!(output.pages.len() <= 13, "{} pages", output.pages.len());
    assert!(
        output
            .layout
            .pages
            .iter()
            .any(|page| page.systems.len() >= 3)
    );
    let space = 1.8 * 4.0;
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        let mut ys: Vec<f32> = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
            .map(|n| n.attribute("y1").unwrap().parse().unwrap())
            .collect();
        ys.sort_by(f32::total_cmp);
        ys.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        // Five lines per staff and four staves per system.
        let systems: Vec<_> = ys.chunks(20).map(|s| (s[0], s[s.len() - 1])).collect();
        for pair in systems.windows(2) {
            let distance = pair[1].0 - pair[0].1;
            assert!(
                distance >= 7.0 * space - 0.05,
                "systems {distance} units apart"
            );
        }
    }
}

#[test]
fn offset_direction_does_not_indent_its_system() {
    // One direction drawn far left of its measure must not widen the left margin of
    // its system: measured print keeps a beat-anchored word inside its measure, so
    // indenting the system for the authored offset only wastes the line (Handel,
    // "The Harmonious Blacksmith" Aria: a tempo word at relative-x -155.8).
    let score = |offset: &str| {
        let mut measures = String::new();
        for number in 1..=24 {
            let attributes = if number == 1 {
                "<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"
            } else {
                ""
            };
            let direction = if number == 20 {
                format!(
                    r#"<direction placement="above"><direction-type><words default-x="{offset}">rit.</words></direction-type></direction>"#
                )
            } else {
                String::new()
            };
            let notes = r#"<note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><type>quarter</type></note>"#.repeat(4);
            measures.push_str(&format!(
                r#"<measure number="{number}">{attributes}{direction}{notes}</measure>"#
            ));
        }
        let xml = format!(
            r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{measures}</part></score-partwise>"#
        );
        acorde_io::parse_musicxml(&xml).unwrap()
    };
    let mut config = PrintConfig::default();
    config.measures_per_system = 8;
    let plain = engrave_print_pages(&score("0"), &config, FONT).unwrap();
    let offset = engrave_print_pages(&score("-150"), &config, FONT).unwrap();
    let headers = &offset.measurements.headers_mm;
    for (offset, plain) in headers.iter().zip(&plain.measurements.headers_mm) {
        assert!((offset - plain).abs() < 0.01, "{headers:?}");
    }
    let first_staff_x = |output: &acorde_render_svg::MeasuredPrintOutput| {
        let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
        doc.descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
            .map(|n| n.attribute("x1").unwrap().parse::<f32>().unwrap())
            .fold(f32::INFINITY, f32::min)
    };
    assert!((first_staff_x(&plain) - first_staff_x(&offset)).abs() < 0.01);
    let systems = |output: &acorde_render_svg::MeasuredPrintOutput| {
        output
            .layout
            .pages
            .iter()
            .map(|p| p.systems.len())
            .sum::<usize>()
    };
    assert_eq!(systems(&plain), systems(&offset));
}

#[test]
fn separate_voices_share_rhythmic_columns_in_measured_widths() {
    // Two voices far apart on one staff share each rhythmic column, so the
    // measured minimum width matches the single-voice measure even when the key
    // signature alters their pitches.
    let measure = |second_voice: bool| {
        let note = |step: &str, octave: u8, voice: u8, stem: &str| {
            format!(
                r#"<note><pitch><step>{step}</step><alter>-1</alter><octave>{octave}</octave></pitch><duration>1</duration><voice>{voice}</voice><type>eighth</type><stem>{stem}</stem></note>"#
            )
        };
        let upper = note("B", 5, 1, "up").repeat(8);
        let lower = if second_voice {
            format!(
                r#"<backup><duration>8</duration></backup>{}"#,
                note("B", 3, 2, "down").repeat(8)
            )
        } else {
            String::new()
        };
        let xml = format!(
            r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><key><fifths>-2</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{upper}{lower}</measure></part></score-partwise>"#
        );
        let score = acorde_io::parse_musicxml(&xml).unwrap();
        engrave_print_pages(&score, &PrintConfig::default(), FONT)
            .unwrap()
            .measurements
            .measures[0]
            .minimum_mm
    };
    let single = measure(false);
    let double = measure(true);
    assert!((double - single).abs() < 0.01, "{single} {double}");
}

#[test]
fn lyric_and_high_notes_in_different_measures_share_one_staff_gap() {
    // The lyric sits under measure 1 and the high stem-up note over measure 2,
    // so the gap needs room for the larger of them, not their sum.
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>Voice</part-name></score-part><score-part id="P2"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type><lyric number="1"><text>Long</text></lyric></note></measure><measure number="2"><note><rest/><duration>4</duration><type>whole</type></note></measure></part><part id="P2"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><rest/><duration>4</duration><type>whole</type></note></measure><measure number="2"><note><pitch><step>C</step><octave>6</octave></pitch><duration>2</duration><type>half</type><stem>up</stem></note><note><pitch><step>C</step><octave>6</octave></pitch><duration>2</duration><type>half</type><stem>up</stem></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let mut ys: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse().unwrap())
        .collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let space = ys[1] - ys[0];
    let gap = (ys[5] - ys[4]) / space;
    // The lyric lane alone needs about 5 spaces and the stem about 6.
    assert!(
        gap < 8.5,
        "staff gap {gap} spaces stacks lyric and stem room"
    );
}

#[test]
fn cross_staff_tuplets_and_slurs_keep_their_staff_in_measured_print() {
    // Chaminade, "Chanson de neige": the piano's right-hand voice starts its triplets on
    // the left-hand staff. Their numbers and a left-hand slur used to be reserved against
    // the wrong staff, so every reflow pass widened the grand staff until a system no longer
    // fit on the page (InvalidSystemHeight).
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_lieder_chaminade_chanson_de_neige.mxl"
    ))
    .unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 8;
        value
    };
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    assert!(output.pages.len() <= 6, "{} pages", output.pages.len());
}

#[test]
fn an_editorial_footnote_longer_than_a_system_wraps_instead_of_failing() {
    let note = "N.B. In the edition used for this transcription, staccato dots are entered \
                inconsistently in this movement. Research suggests that the quaver triplets \
                should generally be played staccato, except when slurred, and that the \
                accents in the second violin belong to the first violin as well.";
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Violin</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><direction placement="below"><direction-type><words>{note}</words></direction-type></direction><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure><measure number="2"><note><pitch><step>D</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lines: Vec<_> = doc
        .descendants()
        .filter_map(|n| n.attribute("data-text"))
        .filter(|text| note.contains(text) && text.len() > 10)
        .collect();
    assert!(lines.len() >= 3, "{lines:?}");
    assert_eq!(
        lines.join(" "),
        note.split_whitespace().collect::<Vec<_>>().join(" ")
    );
}

#[test]
fn word_dynamics_and_chord_names_meet_the_print_text_floor() {
    // The print floor for expression text and chord names is 3.24 mm. A dynamic
    // with words has no engraved letter shapes and is set as text.
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>Violin</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><harmony><root><root-step>C</root-step></root><kind>major</kind></harmony><direction placement="below"><direction-type><dynamics><other-dynamics>sempre </other-dynamics><pp/></dynamics></direction-type></direction><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    for class in ["acorde-dynamic", "acorde-chord-symbol"] {
        let text = doc
            .descendants()
            .find(|n| {
                n.attribute("class") == Some(class) && n.attribute("data-font-size").is_some()
            })
            .unwrap_or_else(|| panic!("no {class} text"));
        let size: f32 = text.attribute("data-font-size").unwrap().parse().unwrap();
        // Page units are quarter millimetres.
        assert!(size / 4.0 >= 3.24 - 0.001, "{class} is {size}");
    }
}

#[test]
fn direction_without_a_lane_beside_a_cross_staff_slur_clears_it_vertically() {
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/wolf_die_nacht_piano_m1-2.musicxml"))
            .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert!(
        output
            .pages
            .iter()
            .any(|page| page.contains("data-text=\"zart und ausdrucksvoll\""))
    );
}

/// The print baseline of outlined text, including every translate up to the notation group.
fn outlined_text_baseline(label: roxmltree::Node<'_, '_>) -> f32 {
    let path = label
        .descendants()
        .find(|n| n.has_tag_name("path"))
        .unwrap();
    let values: Vec<f32> = path
        .attribute("transform")
        .unwrap()
        .trim_start_matches("matrix(")
        .trim_end_matches(')')
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    let mut baseline = values[5];
    for ancestor in label.ancestors() {
        if ancestor
            .attribute("class")
            .is_some_and(|c| c.contains("acorde-print-notation"))
        {
            break;
        }
        if let Some(value) = ancestor
            .attribute("transform")
            .and_then(|s| s.strip_prefix("translate("))
            .and_then(|s| s.strip_suffix(')'))
        {
            let coordinates: Vec<f32> = value
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|s| !s.is_empty())
                .map(|s| s.parse().unwrap())
                .collect();
            if coordinates.len() == 2 {
                baseline += coordinates[1];
            }
        }
    }
    baseline
}

#[test]
fn piano_pedal_marks_sit_under_the_lowest_staff_clear_of_its_notes() {
    // A pedal anchored on the upper staff of a grand staff, as some exports write it.
    let staff = |clef: Clef, octave: i8, pedal: bool| {
        let mut staff = Staff::new(clef);
        let mut bar = Measure::empty(4, 4);
        bar.voices[0] = [Step::C, Step::D, Step::E, Step::F]
            .into_iter()
            .map(|step| Note::new(Pitch::new(step, octave), Duration::Quarter))
            .collect();
        if pedal {
            bar.voices[0][0].pedal_start = true;
            bar.voices[0][2].pedal_end = true;
        }
        staff.measures.push(bar);
        staff
    };
    let mut part = Part::new("Piano", "Pno.");
    part.staves = vec![staff(Clef::Treble, 4, true), staff(Clef::Bass, 2, false)];
    let mut score = Score::default();
    score.parts = vec![part];
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lowest_ink = doc
        .descendants()
        .filter(|n| {
            n.attribute("class")
                .is_some_and(|c| c == "acorde-staff-line" || c == "acorde-stem")
        })
        .map(|n| {
            let y = |name| n.attribute(name).unwrap().parse::<f32>().unwrap();
            y("y1").max(y("y2"))
        })
        .fold(f32::NEG_INFINITY, f32::max);
    let labels: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("data-text") == Some("Ped."))
        .collect();
    assert!(!labels.is_empty(), "no pedal label was printed");
    for label in labels {
        let baseline = outlined_text_baseline(label);
        let size: f32 = label.attribute("data-font-size").unwrap().parse().unwrap();
        let ink = TextFont::new(FONT, 0)
            .unwrap()
            .measure("Ped.", size)
            .unwrap();
        assert!(
            baseline + ink.top_mm > lowest_ink,
            "pedal label top {} reaches the lower staff's ink at {lowest_ink}",
            baseline + ink.top_mm
        );
    }
}

#[test]
fn dynamic_words_with_an_authored_line_break_print_on_one_line() {
    let xml = "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>Viola</part-name></score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions><clef><sign>C</sign><line>3</line></clef></attributes><direction placement=\"below\"><direction-type><dynamics><p/><other-dynamics>  teskně - malinconico\n    (jako v pláči)</other-dynamics></dynamics></direction-type></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type></note></measure></part></score-partwise>";
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert!(
        output.pages[0].contains("p teskně - malinconico (jako v pláči)"),
        "the dynamic text should print as one line"
    );
}

/// A legacy symbol-font character entered as direction words (here U+F054 in
/// the Opus font, as in the v11 Koželuch sonata) has no glyph in the print fonts
/// and no standard meaning. It is left out instead of failing the score.
#[test]
fn private_use_words_without_a_glyph_do_not_fail_the_score() {
    let xml = "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>Piano</part-name></score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions><clef><sign>G</sign><line>2</line></clef></attributes><direction placement=\"above\"><direction-type><words font-family=\"Opus\">\u{f054}</words></direction-type></direction><direction placement=\"below\"><direction-type><words>dolce</words></direction-type></direction><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type></note></measure></part></score-partwise>";
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert!(output.pages[0].contains("dolce"));
    assert!(!output.pages[0].contains('\u{f054}'));
}

/// A superscript letter in an abbreviated direction ("Mouvᵗ", U+1D57, as in the
/// v49 Debussy prelude "Minstrels") has no glyph in the text font; it prints as
/// its plain letter instead of failing the score.
#[test]
fn superscript_letter_words_print_as_the_plain_letter() {
    let xml = "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>Piano</part-name></score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions><clef><sign>G</sign><line>2</line></clef></attributes><direction placement=\"above\"><direction-type><words>Mouv\u{1d57}</words></direction-type></direction><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type></note></measure></part></score-partwise>";
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert!(output.pages[0].contains("Mouvt"));
    assert!(!output.pages[0].contains('\u{1d57}'));
}

/// An elision tie entered as direction words (U+035C, as in the v12 quartet
/// part sq7224846) has no glyph in the text font; it prints as the SMuFL
/// lyric elision instead of failing the score.
#[test]
fn elision_tie_words_print_as_the_smufl_elision() {
    let xml = "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>Violin</part-name></score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions><clef><sign>G</sign><line>2</line></clef></attributes><direction><direction-type><words>\u{35c}</words></direction-type></direction><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type></note></measure></part></score-partwise>";
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert!(output.pages[0].contains('\u{e551}'));
}

/// An overtie entered alone as direction words (U+0361, as in Debussy's "Danseuses de
/// Delphes", a v23 holdout input) has no glyph in the text font; it is left out instead
/// of failing the score.
#[test]
fn overtie_words_without_a_glyph_are_left_out() {
    let xml = "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>Piano</part-name></score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions><clef><sign>G</sign><line>2</line></clef></attributes><direction><direction-type><words>\u{361}</words></direction-type></direction><direction><direction-type><words>dolce</words></direction-type></direction><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type></note></measure></part></score-partwise>";
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert!(output.pages[0].contains("dolce"));
    assert!(!output.pages[0].contains('\u{361}'));
}

#[test]
fn a_restated_unchanged_meter_is_not_repeated_at_system_starts() {
    // Debussy, "La terrasse des audiences du clair de lune": the source restates 6/8 in
    // bars that do not change the meter. Only the opening and a real change print it.
    let mut score = vocal_score("la", 12);
    for bar in &mut score.parts[0].staves[0].measures {
        bar.time_sig = Some(acorde_core::TimeSignature {
            numerator: 4,
            denominator: 4,
        });
    }
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 4;
        value
    };
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    let meters: usize = output
        .pages
        .iter()
        .map(|page| {
            roxmltree::Document::parse(page)
                .unwrap()
                .descendants()
                .filter(|n| {
                    n.attribute("class")
                        .is_some_and(|c| c.split_whitespace().any(|c| c == "acorde-time-sig"))
                })
                .count()
        })
        .sum();
    assert_eq!(meters, 1);
}

fn translated_y(node: roxmltree::Node<'_, '_>) -> f32 {
    node.ancestors()
        .filter_map(|n| n.attribute("transform"))
        .filter_map(|s| s.strip_prefix("translate(")?.strip_suffix(')'))
        .map(|s| {
            s.split(|c: char| c == ',' || c.is_whitespace())
                .filter(|v| !v.is_empty())
                .nth(1)
                .map_or(0.0, |y| y.parse().unwrap())
        })
        .sum()
}

#[test]
fn hairpin_above_high_beamed_lower_staff_notes_clears_the_beams() {
    // Ravel, "Oiseaux tristes" m. 13: a crescendo above the lower staff of a piano, over
    // a run of high beamed notes, was held near that staff and drawn through the beams.
    use acorde_core::{NotationSpanner, NotationSpannerKind, NoteAddr};
    let mut score = Score::new("Wedge over beams", 120, 2, 4, 0, 1);
    let upper = score.parts[0].staves[0].clone();
    score.parts[0].staves.push(upper);
    score.parts[0].staves[1].measures[0].voices[0] = [Step::E, Step::F, Step::G, Step::A]
        .into_iter()
        .cycle()
        .take(8)
        .enumerate()
        .map(|(index, step)| {
            let mut note = Note::new(Pitch::new(step, 6), Duration::Sixteenth);
            note.stem_up = Some(true);
            note.beam = match index % 4 {
                0 => acorde_core::BeamState::Begin,
                3 => acorde_core::BeamState::End,
                _ => acorde_core::BeamState::Continue,
            };
            note
        })
        .collect();
    let start = NoteAddr {
        part: 0,
        staff: 1,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let end = NoteAddr {
        note: 7,
        ..start.clone()
    };
    let mut wedge = NotationSpanner::new(
        "wedge".to_string(),
        NotationSpannerKind::HairpinCrescendo,
        start,
        end,
    );
    wedge.placement = Some("above".to_string());
    score.spanners = vec![wedge];
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let numbers = |node: roxmltree::Node, attribute: &str| -> Vec<f32> {
        node.attribute(attribute)
            .unwrap()
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|value| value.parse::<f32>().ok())
            .collect()
    };
    let beam_top = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-beam"))
        .flat_map(|n| {
            let dy = translated_y(n);
            numbers(n, "points")
                .chunks(2)
                .map(|p| p[1] + dy)
                .collect::<Vec<_>>()
        })
        .fold(f32::INFINITY, f32::min);
    assert!(beam_top.is_finite(), "beams drawn");
    let hairpin = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-hairpin"))
        .unwrap();
    let dy = translated_y(hairpin);
    let hairpin_bottom = numbers(hairpin, "d")
        .chunks(2)
        .map(|p| p[1] + dy)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        hairpin_bottom < beam_top,
        "hairpin bottom {hairpin_bottom} must clear beam top {beam_top}"
    );
}

#[test]
fn tuplet_numbers_over_high_lower_staff_notes_stay_between_the_staves() {
    // Ravel, "Oiseaux tristes" m. 13: triplets on the lower staff of a piano, with stems
    // up into the gap, had their numbers carried above the upper staff.
    use acorde_core::{BeamState, TupletBoundary, TupletInfo};
    let mut score = Score::new("Triplets in the gap", 120, 2, 4, 0, 1);
    let upper = score.parts[0].staves[0].clone();
    score.parts[0].staves.push(upper);
    score.parts[0].staves[1].measures[0].voices[0] = [Step::C, Step::G, Step::A]
        .into_iter()
        .cycle()
        .take(6)
        .enumerate()
        .map(|(index, step)| {
            let mut note = Note::new(Pitch::new(step, 5), Duration::Eighth);
            note.stem_up = Some(true);
            note.tuplet = Some(TupletInfo {
                actual_notes: 3,
                normal_notes: 2,
            });
            (note.beam, note.tuplet_boundary) = match index % 3 {
                0 => (BeamState::Begin, Some(TupletBoundary::Start)),
                2 => (BeamState::End, Some(TupletBoundary::Stop)),
                _ => (BeamState::Continue, None),
            };
            note
        })
        .collect();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let mut lines: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap() + translated_y(n))
        .collect();
    lines.sort_by(f32::total_cmp);
    assert_eq!(lines.len(), 10);
    let (upper_bottom, lower_top) = (lines[4], lines[5]);
    let numbers: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-tuplet-number"))
        .map(|n| {
            let dy = translated_y(n);
            let ys: Vec<f32> = n
                .descendants()
                .filter_map(|p| p.attribute("d"))
                .flat_map(|d| {
                    d.split(|c: char| c == ',' || c.is_whitespace() || c.is_ascii_alphabetic())
                        .filter_map(|v| v.parse::<f32>().ok())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
                .chunks(2)
                .map(|p| p[1] + dy)
                .collect();
            ys.iter().sum::<f32>() / ys.len() as f32
        })
        .collect();
    assert_eq!(numbers.len(), 2);
    for y in numbers {
        assert!(
            y > upper_bottom && y < lower_top,
            "tuplet number at {y} outside the gap {upper_bottom}..{lower_top}"
        );
    }
}

#[test]
fn part_group_bracket_does_not_repeat_a_tiny_first_part_abbreviation() {
    // Paradis, "Erinnerung ans Schicksal": a bracketed group printed the violin's
    // abbreviation "Vln." beside the bracket at 1.26 mm, under the 2.7 mm text floor,
    // although print already labels every part.
    use acorde_core::{PartGroup, PartGroupSymbol, ScoreTemplate};
    let mut score = Score::template(ScoreTemplate::StringQuartet);
    score.part_groups.push(PartGroup {
        first_part: 0,
        last_part: 3,
        symbol: PartGroupSymbol::Bracket,
        barlines_connect: true,
    });
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    assert!(
        doc.descendants()
            .any(|n| n.attribute("class") == Some("acorde-part-bracket"))
    );
    assert!(
        !doc.descendants()
            .any(|n| n.attribute("class") == Some("acorde-part-label"))
    );
}

#[test]
fn ottava_over_a_rising_slur_is_lifted_clear_of_the_curve() {
    // Debussy, "Feux d'artifice": an 8va label and line held at their lane over the
    // notes were crossed by a slur that bowed higher above the same notes.
    use acorde_core::{NotationSpanner, NotationSpannerKind, NoteAddr, OttavaKind};
    let mut score = Score::new("Ottava over slur", 120, 4, 4, 0, 1);
    let upper = score.parts[0].staves[0].clone();
    score.parts[0].staves.push(upper);
    let staff = |octave: i8| {
        [(Step::C, 0_i8), (Step::E, 0), (Step::G, 0), (Step::C, 2)]
            .into_iter()
            .map(|(step, raise)| {
                let mut note = Note::new(Pitch::new(step, octave + raise), Duration::Quarter);
                note.stem_up = Some(false);
                note
            })
            .collect::<Vec<_>>()
    };
    score.parts[0].staves[0].measures[0].voices[0] = staff(5);
    score.parts[0].staves[1].measures[0].voices[0] = staff(4);
    let notes = &mut score.parts[0].staves[0].measures[0].voices[0];
    notes[2].ottava_start = Some(OttavaKind::Va8);
    notes[3].ottava_end = true;
    // A slur rising from the lower staff to the top note of the upper one.
    let address = |staff, note| NoteAddr {
        part: 0,
        staff,
        measure: 0,
        voice: 0,
        note,
    };
    let mut slur = NotationSpanner::new(
        "rising",
        NotationSpannerKind::Slur,
        address(1, 0),
        address(0, 3),
    );
    slur.placement = Some("above".into());
    score.spanners.push(slur);
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let slur = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-slur"))
        .unwrap();
    let v: Vec<f32> = slur
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|v| v.parse().ok())
        .collect();
    let slur_dy = translated_y(slur);
    let ottava = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-ottava"))
        .unwrap();
    let dy = translated_y(ottava);
    let label = ottava
        .descendants()
        .find(|n| n.attribute("data-text") == Some("8va"))
        .unwrap();
    let advance: f32 = label
        .attribute("data-text-advance")
        .unwrap()
        .parse()
        .unwrap();
    let origin: Vec<f32> = label
        .descendants()
        .find_map(|n| n.attribute("transform"))
        .unwrap()
        .trim_start_matches("matrix(")
        .trim_end_matches(')')
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    let (x1, x2, baseline) = (origin[4], origin[4] + advance, origin[5] + dy);
    // The slur's upper edge, wherever it runs under the ottava label.
    let slur_top = (0..=200)
        .map(|step| {
            let t = step as f32 / 200.0;
            let at = |a: usize, b: usize, c: usize| {
                (1.0 - t).powi(2) * v[a] + 2.0 * t * (1.0 - t) * v[b] + t * t * v[c]
            };
            (at(0, 2, 4), at(1, 3, 5) + slur_dy)
        })
        .filter(|&(x, _)| x >= x1 && x <= x2)
        .map(|(_, y)| y)
        .fold(f32::INFINITY, f32::min);
    assert!(slur_top.is_finite(), "slur runs under the ottava label");
    assert!(
        baseline < slur_top,
        "ottava label baseline {baseline} must clear slur top {slur_top}"
    );
}

#[test]
fn opening_words_over_a_bass_key_signature_clear_its_sharps() {
    // Chaminade, "Auprès de ma mie" (v16 holdout): "col Ped.", set beside "dolce."
    // at the piano's first note, moved left over the lower staff's key signature
    // and through its high sharps.
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_lieder_chaminade_aupres_de_ma_mie.mxl"
    ))
    .unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 8;
        value.system_break_strategy = acorde_layout::PrintSystemBreakStrategy::NotationDensity;
        value
    };
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let label = doc
        .descendants()
        .find(|n| {
            n.attribute("data-text")
                .is_some_and(|t| t.starts_with("col"))
        })
        .unwrap();
    let origin: Vec<f32> = label
        .descendants()
        .find_map(|n| n.attribute("transform"))
        .unwrap()
        .trim_start_matches("matrix(")
        .trim_end_matches(')')
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    let size: f32 = label.attribute("data-font-size").unwrap().parse().unwrap();
    let ink = TextFont::new(FONT, 0)
        .unwrap()
        .measure(label.attribute("data-text").unwrap(), size)
        .unwrap();
    // The label may be moved sideways as well as up or down.
    let dx: f32 = label
        .ancestors()
        .filter_map(|n| n.attribute("transform"))
        .filter_map(|s| s.strip_prefix("translate(")?.strip_suffix(')'))
        .filter_map(|s| {
            s.split(|c: char| c == ',' || c.is_whitespace())
                .find(|v| !v.is_empty())
                .map(|x| x.parse::<f32>().unwrap())
        })
        .sum();
    let (x, y) = (origin[4] + dx, origin[5] + translated_y(label));
    let (left, right) = (x + ink.left_mm - 0.5, x + ink.right_mm + 0.5);
    let (top, bottom) = (y + ink.top_mm, y + ink.bottom_mm);
    let sharps: Vec<(f32, f32, f32, f32)> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-key-sig"))
        .flat_map(|n| n.descendants())
        .filter(|n| n.has_tag_name("path"))
        .map(|path| {
            // The signature sits in the system's indented group.
            let shift: f32 = path
                .ancestors()
                .filter_map(|n| n.attribute("transform"))
                .filter_map(|s| s.strip_prefix("translate(")?.strip_suffix(')'))
                .filter_map(|s| {
                    s.split(|c: char| c == ',' || c.is_whitespace())
                        .find(|v| !v.is_empty())
                        .map(|x| x.parse::<f32>().unwrap())
                })
                .sum();
            let (dy, path) = (translated_y(path), path);
            let values: Vec<f32> = path
                .attribute("d")
                .unwrap()
                .split(|c: char| c == ',' || c.is_whitespace() || c.is_ascii_alphabetic())
                .filter_map(|v| v.parse().ok())
                .collect();
            let pairs = values.chunks(2).filter(|p| p.len() == 2);
            let (l, r, t, b) = pairs.fold(
                (
                    f32::INFINITY,
                    f32::NEG_INFINITY,
                    f32::INFINITY,
                    f32::NEG_INFINITY,
                ),
                |(l, r, t, b), p| (l.min(p[0]), r.max(p[0]), t.min(p[1]), b.max(p[1])),
            );
            (l + shift, r + shift, t + dy, b + dy)
        })
        .collect();
    assert!(!sharps.is_empty());
    for (l, r, t, b) in sharps {
        assert!(
            r < left || l > right || bottom < t || top > b,
            "words {top}..{bottom} over {left}..{right} touch a sharp {t}..{b} over {l}..{r}"
        );
    }
}

#[test]
fn words_over_a_lower_staff_clear_its_rising_slur() {
    // Brahms, "Heimweh III" (v18 holdout): "dolce", written for the piano's
    // lower staff and set above it, touched the end of a short slur that rose
    // over that staff's top line.
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_lieder_brahms_heimweh_iii.mxl"
    ))
    .unwrap();
    let config = {
        let mut value = PrintConfig::default();
        value.measures_per_system = 8;
        value.system_break_strategy = acorde_layout::PrintSystemBreakStrategy::NotationDensity;
        value
    };
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let shift_x = |node: roxmltree::Node<'_, '_>| -> f32 {
        node.ancestors()
            .filter_map(|n| n.attribute("transform"))
            .filter_map(|s| s.strip_prefix("translate(")?.strip_suffix(')'))
            .filter_map(|s| {
                s.split(|c: char| c == ',' || c.is_whitespace())
                    .find(|v| !v.is_empty())
                    .map(|x| x.parse::<f32>().unwrap())
            })
            .sum()
    };
    let label = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("dolce"))
        .unwrap();
    let origin: Vec<f32> = label
        .descendants()
        .find_map(|n| n.attribute("transform"))
        .unwrap()
        .trim_start_matches("matrix(")
        .trim_end_matches(')')
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    let size: f32 = label.attribute("data-font-size").unwrap().parse().unwrap();
    let ink = TextFont::new(FONT, 0)
        .unwrap()
        .measure("dolce", size)
        .unwrap();
    let (x, y) = (origin[4] + shift_x(label), origin[5] + translated_y(label));
    let (left, right) = (x + ink.left_mm, x + ink.right_mm);
    let (top, bottom) = (y + ink.top_mm, y + ink.bottom_mm);
    let mut checked = 0;
    for slur in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-slur"))
    {
        let v: Vec<f32> = slur
            .attribute("d")
            .unwrap()
            .split(|c: char| c == ',' || c.is_whitespace() || c.is_ascii_alphabetic())
            .filter_map(|v| v.parse().ok())
            .collect();
        let (dx, dy) = (shift_x(slur), translated_y(slur));
        // Both edges of the crescent: start, control, end, then back.
        for [x0, y0, cx, cy, x2, y2] in [
            [v[0], v[1], v[2], v[3], v[4], v[5]],
            [v[4], v[5], v[6], v[7], v[0], v[1]],
        ] {
            for i in 0..=64 {
                let t = i as f32 / 64.0;
                let px = (1.0 - t).powi(2) * x0 + 2.0 * t * (1.0 - t) * cx + t * t * x2 + dx;
                let py = (1.0 - t).powi(2) * y0 + 2.0 * t * (1.0 - t) * cy + t * t * y2 + dy;
                if px > left && px < right {
                    checked += 1;
                    assert!(
                        py < top || py > bottom,
                        "a slur at ({px}, {py}) touches \"dolce\" {left}..{right} x {top}..{bottom}"
                    );
                }
            }
        }
    }
    assert!(checked > 0, "no slur passes under \"dolce\"");
}

#[test]
fn marks_between_staves_clear_a_beam_joining_them() {
    // A kneed beam moves by half of any change in the gap between the staves it
    // joins. The gap must grow until the ottava hung over it clears the upper
    // staff, and the wedge under it clears the beam, without moving them off it.
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/cross_staff_gap_marks.musicxml")).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let upper_bottom = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-staff"))
        .unwrap()
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap())
        .fold(f32::NEG_INFINITY, f32::max);
    let space = 1.8 * 4.0;
    let beams: Vec<(f32, f32, f32, f32)> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-beam"))
        .map(|beam| {
            let v: Vec<f32> = beam
                .attribute("points")
                .unwrap()
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter_map(|v| v.parse().ok())
                .collect();
            let dy = translated_y(beam);
            let (xs, ys): (Vec<f32>, Vec<f32>) = v.chunks(2).map(|p| (p[0], p[1] + dy)).unzip();
            (
                xs.iter().copied().fold(f32::INFINITY, f32::min),
                xs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
                ys.iter().copied().fold(f32::INFINITY, f32::min),
                ys.iter().copied().fold(f32::NEG_INFINITY, f32::max),
            )
        })
        .collect();
    assert!(!beams.is_empty());
    for &(.., top, _) in &beams {
        assert!(
            top > upper_bottom + 0.5 * space,
            "a beam at {top} touches the upper staff ending at {upper_bottom}"
        );
    }
    let label = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("8va"))
        .unwrap();
    let origin: Vec<f32> = label
        .descendants()
        .find_map(|n| n.attribute("transform"))
        .unwrap()
        .trim_start_matches("matrix(")
        .trim_end_matches(')')
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    let size: f32 = label.attribute("data-font-size").unwrap().parse().unwrap();
    let ink = TextFont::new(FONT, 0)
        .unwrap()
        .measure("8va", size)
        .unwrap();
    let (x, y) = (origin[4], origin[5] + translated_y(label));
    let (left, right, top, bottom) = (
        x + ink.left_mm,
        x + ink.right_mm,
        y + ink.top_mm,
        y + ink.bottom_mm,
    );
    assert!(
        top > upper_bottom + 0.25 * space,
        "the ottava label at {top} touches the upper staff ending at {upper_bottom}"
    );
    for &(l, r, beam_top, _) in &beams {
        if l < right && r > left {
            assert!(
                bottom < beam_top,
                "the ottava label reaching {bottom} overlaps a beam at {beam_top}"
            );
        }
    }
    let hairpin = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-hairpin"))
        .unwrap();
    let v: Vec<f32> = hairpin
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace() || c.is_ascii_alphabetic())
        .filter_map(|v| v.parse().ok())
        .collect();
    let dy = translated_y(hairpin);
    let (xs, ys): (Vec<f32>, Vec<f32>) = v.chunks(2).map(|p| (p[0], p[1] + dy)).unzip();
    let (left, right) = (
        xs.iter().copied().fold(f32::INFINITY, f32::min),
        xs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
    );
    let (top, bottom) = (
        ys.iter().copied().fold(f32::INFINITY, f32::min),
        ys.iter().copied().fold(f32::NEG_INFINITY, f32::max),
    );
    for &(l, r, beam_top, beam_bottom) in &beams {
        if l < right && r > left {
            assert!(
                bottom < beam_top || top > beam_bottom,
                "the wedge {top}..{bottom} crosses a beam {beam_top}..{beam_bottom}"
            );
        }
    }
}

#[test]
fn long_cross_staff_slur_clears_the_notes_it_climbs_over() {
    // Debussy, Étude "pour les huit doigts" bar 34: a slur from a lower-staff note over
    // a run that climbs above the upper staff was held to a short bow and drawn through
    // the high noteheads.
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/cross_staff_long_slur.musicxml")).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let slur = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-slur"))
        .expect("the slur is drawn");
    let dy = translated_y(slur);
    let v: Vec<f32> = slur
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|v| v.parse().ok())
        .collect();
    let ((x0, y0), (cx, cy), (x2, y2)) = ((v[0], v[1] + dy), (v[2], v[3] + dy), (v[4], v[5] + dy));
    assert!((cx - (x0 + x2) / 2.0).abs() < 0.01);
    let curve_at = |x: f32| {
        let t = (x - x0) / (x2 - x0);
        (1.0 - t).powi(2) * y0 + 2.0 * t * (1.0 - t) * cy + t * t * y2
    };
    let mut checked = 0;
    for head in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-notehead"))
    {
        let attr = |name: &str| head.attribute(name).unwrap().parse::<f32>().unwrap();
        let (x, y, rx, ry) = (
            attr("cx"),
            attr("cy") + translated_y(head),
            attr("rx"),
            attr("ry"),
        );
        if x - rx <= x0 || x + rx >= x2 {
            continue;
        }
        checked += 1;
        for edge in [x - rx, x, x + rx] {
            assert!(
                curve_at(edge) < y - ry,
                "the slur at {edge} (y {}) crosses the notehead at ({x}, {y})",
                curve_at(edge)
            );
        }
    }
    assert!(checked >= 6, "only {checked} noteheads lie under the slur");
}

#[test]
fn dashed_continuation_follows_its_word_clear_of_the_notes() {
    // Handel, "The Harmonious Blacksmith" variation 5 bar 4: "cresc. - - -" was moved
    // below the notes while its dashes stayed at the start note's depth, through the
    // noteheads and the slur of a falling run.
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/dashes_after_words.musicxml")).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let line = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-dashes"))
        .expect("the dashes are drawn");
    let attr = |node: roxmltree::Node<'_, '_>, name: &str| {
        node.attribute(name).unwrap().parse::<f32>().unwrap()
    };
    let (x1, x2) = (attr(line, "x1"), attr(line, "x2"));
    let y = attr(line, "y1") + translated_y(line);
    let word = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("cresc."))
        .unwrap();
    let origin: Vec<f32> = word
        .descendants()
        .find_map(|n| n.attribute("transform"))
        .unwrap()
        .trim_start_matches("matrix(")
        .trim_end_matches(')')
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    let size: f32 = word.attribute("data-font-size").unwrap().parse().unwrap();
    let ink = TextFont::new(FONT, 0)
        .unwrap()
        .measure("cresc.", size)
        .unwrap();
    let word_y = origin[5] + translated_y(word);
    assert!(
        x1 > origin[4] + ink.right_mm,
        "the dashes start inside the word"
    );
    assert!(
        y > word_y + ink.top_mm && y < word_y + ink.bottom_mm + 1.0,
        "the dashes at {y} are not level with the word ({}..{})",
        word_y + ink.top_mm,
        word_y + ink.bottom_mm
    );
    for head in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-notehead"))
    {
        let (x, rx) = (attr(head, "cx"), attr(head, "rx"));
        if x + rx < x1 || x - rx > x2 {
            continue;
        }
        let bottom = attr(head, "cy") + translated_y(head) + attr(head, "ry");
        assert!(
            y > bottom,
            "the dashes at {y} cross a notehead reaching {bottom}"
        );
    }
}

#[test]
fn dashed_continuation_breaks_around_stems_it_would_cross() {
    // Handel, "The Harmonious Blacksmith" Aria bar 6: "cresc. - - -" under the treble staff
    // ran through the down-stems and flags of the lower voice. It stays level with its word
    // and leaves a gap at each stem instead.
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/dashes_across_stems.musicxml")).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let attr = |node: roxmltree::Node<'_, '_>, name: &str| {
        node.attribute(name).unwrap().parse::<f32>().unwrap()
    };
    let segments: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-dashes"))
        .map(|line| {
            (
                attr(line, "x1"),
                attr(line, "x2"),
                attr(line, "y1") + translated_y(line),
            )
        })
        .collect();
    assert!(
        segments.len() > 1,
        "the dashes are not interrupted: {segments:?}"
    );
    let y = segments[0].2;
    assert!(segments.iter().all(|s| (s.2 - y).abs() < 0.01));
    let mut crossed = 0;
    for stem in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-stem"))
    {
        let dy = translated_y(stem);
        let (x, top, bottom) = (
            attr(stem, "x1"),
            attr(stem, "y1").min(attr(stem, "y2")) + dy,
            attr(stem, "y1").max(attr(stem, "y2")) + dy,
        );
        if top < y && bottom > y && x > segments[0].0 && x < segments.last().unwrap().1 {
            crossed += 1;
            assert!(
                segments.iter().all(|s| x < s.0 || x > s.1),
                "a dash segment runs through the stem at {x}: {segments:?}"
            );
        }
    }
    assert!(crossed >= 2, "only {crossed} stems reach the dashes");
}

#[test]
fn dashed_continuation_on_later_systems_passes_under_staccato_notes() {
    // Beethoven, Sonata no. 13 bars 48-53: "cresc. - - -" under the treble staff continued
    // onto the next system at the depth of its end note, through low staccato notes. A
    // continuation keeps to the word's side of the staff and passes under their dots.
    let mut measures = String::new();
    for number in 1..=16 {
        let start = if number == 1 {
            r#"<direction placement="below"><direction-type><words font-style="italic">cresc.</words></direction-type><direction-type><dashes type="start" number="1"/></direction-type></direction>"#
        } else {
            ""
        };
        let stop = if number == 16 {
            r#"<direction placement="below"><direction-type><dashes type="stop" number="1"/></direction-type></direction>"#
        } else {
            ""
        };
        let attributes = if number == 1 {
            "<attributes><divisions>1</divisions><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"
        } else {
            ""
        };
        measures.push_str(&format!(
            r#"<measure number="{number}">{attributes}{start}<note><rest/><duration>1</duration><voice>1</voice><type>quarter</type></note>{stop}<note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><stem>up</stem><notations><articulations><staccato placement="below"/></articulations></notations></note><note><rest/><duration>1</duration><voice>1</voice><type>quarter</type></note></measure>"#
        ));
    }
    let xml = format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1">{measures}</part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let attr = |node: roxmltree::Node<'_, '_>, name: &str| {
        node.attribute(name).unwrap().parse::<f32>().unwrap()
    };
    let lines: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-dashes"))
        .map(|line| {
            (
                attr(line, "x1"),
                attr(line, "x2"),
                attr(line, "y1") + translated_y(line),
            )
        })
        .collect();
    let dots: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("data-print-articulation") == Some("true"))
        .map(|mark| {
            let dy = translated_y(mark);
            (
                attr(mark, "data-print-left"),
                attr(mark, "data-print-right"),
                attr(mark, "data-print-top") + dy,
                attr(mark, "data-print-bottom") + dy,
            )
        })
        .collect();
    assert!(lines.len() > 1, "the dashes do not continue: {lines:?}");
    assert!(dots.len() >= 16, "staccato marks not found: {dots:?}");
    let mut passed = 0;
    for &(left, right, top, bottom) in &dots {
        for &(x1, x2, y) in &lines {
            if right > x1 && left < x2 && y > top - 15.0 && y < bottom + 15.0 {
                passed += 1;
                assert!(
                    y > bottom,
                    "a dash line at {y} runs through a staccato dot {top}..{bottom}"
                );
            }
        }
    }
    assert!(
        passed > 0,
        "no dash line passes the dots: {lines:?} {dots:?}"
    );
}

#[test]
fn slur_joining_two_staves_does_not_dive_around_a_distant_bass() {
    // Satie, "Tendrement" bars 71-74: a slur from a right-hand note to a left-hand
    // note was let bow by most of its length to clear low bass notes of the left hand,
    // and hung far below the system. Only a slur whose own line crosses the staves may
    // bow that far.
    let note = |step: &str, octave: u8, staff: u8, slur: &str| {
        let notations = if slur.is_empty() {
            String::new()
        } else {
            format!(
                "<notations><slur type=\"{slur}\" number=\"1\" placement=\"below\"/></notations>"
            )
        };
        format!(
            "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>1</duration><voice>{staff}</voice><type>quarter</type><stem>up</stem><staff>{staff}</staff>{notations}</note>"
        )
    };
    let rest = "<note><rest/><duration>3</duration><voice>1</voice><staff>1</staff></note>";
    let full_rest = "<note><rest/><duration>4</duration><voice>1</voice><staff>1</staff></note>";
    let xml = format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes>{}{rest}<backup><duration>4</duration></backup>{}{}{}{}</measure><measure number="2">{full_rest}<backup><duration>4</duration></backup>{}{}{}{}</measure></part></score-partwise>"#,
        note("B", 3, 1, "start"),
        note("C", 2, 2, ""),
        note("E", 2, 2, ""),
        note("G", 2, 2, ""),
        note("E", 2, 2, ""),
        note("G", 2, 2, ""),
        note("E", 2, 2, ""),
        note("G", 2, 2, ""),
        note("D", 3, 2, "stop"),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let slur = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-slur"))
        .expect("the slur is drawn");
    let v: Vec<f32> = slur
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|v| v.parse().ok())
        .collect();
    let (y0, cy, y2) = (v[1], v[3], v[5]);
    let space = 1.8 * 4.0;
    let bow = if cy < y0.min(y2) {
        y0.min(y2) - cy
    } else {
        cy - y0.max(y2)
    };
    // The control point may pass the lowest bass note's own clearance by the usual
    // 8 staff spaces at most; bowing with the slur's length took it past 25.
    assert!(
        bow <= 22.0 * space,
        "the slur's control point lies {} staff spaces beyond its ends",
        bow / space
    );
}

#[test]
fn cue_member_of_a_chord_stands_in_its_column_and_keeps_its_tie() {
    // Chaminade, "Fleur jetée" bars 32-33: a cue G4 over the voice's tied G3 was printed full
    // size; as its own cue note it must stay in the chord's column and keep its tie.
    let note = |cue: bool, octave: u8, kind: &str, duration: u32, tie: &str| {
        format!(
            "<note>{}{}<pitch><step>G</step><octave>{octave}</octave></pitch><duration>{duration}</duration><voice>1</voice><type>{kind}</type><stem>up</stem><notations><tied type=\"{tie}\"/></notations></note>",
            if cue { "<cue/>" } else { "" },
            if cue { "<chord/>" } else { "" },
        )
    };
    let xml = format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{}{}</measure><measure number="2">{}{}<note><rest/><duration>6</duration><voice>1</voice></note></measure></part></score-partwise>"#,
        note(false, 3, "whole", 8, "start"),
        note(true, 4, "whole", 8, "start"),
        note(false, 3, "quarter", 2, "stop"),
        note(true, 4, "quarter", 2, "stop"),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    for measure in ["0", "1"] {
        let heads: Vec<(bool, f32)> = doc
            .descendants()
            .filter(|n| {
                n.attribute("data-acorde-kind") == Some("note")
                    && n.attribute("data-measure") == Some(measure)
            })
            .map(|n| {
                let head = n
                    .descendants()
                    .find(|h| h.attribute("class") == Some("acorde-notehead"))
                    .unwrap();
                (
                    n.attribute("class").unwrap().contains("acorde-cue"),
                    head.attribute("cx").unwrap().parse().unwrap(),
                )
            })
            .collect();
        assert_eq!(heads.len(), 2, "bar {measure}: {heads:?}");
        assert_ne!(heads[0].0, heads[1].0, "one full and one cue head");
        assert!(
            (heads[0].1 - heads[1].1).abs() < 0.01,
            "bar {measure}: the cue head stands apart from its chord: {heads:?}"
        );
    }
    assert_eq!(
        output.pages[0].matches(r#"class="acorde-tie""#).count(),
        2,
        "both ties are drawn"
    );
}

#[test]
fn slur_joining_two_staves_ignores_the_other_staffs_same_numbered_voice() {
    // Guy d'Hardelot, "In 1822" bars 57-58: a slur from a left-hand arpeggio to a
    // right-hand note climbed over the right hand's tied chords, because those
    // chords were the first voice of their staff, as the arpeggio was of its own.
    let chord = |tie: &str| {
        ["E", "G", "C"]
            .iter()
            .zip([5u8, 5, 6])
            .enumerate()
            .map(|(i, (step, octave))| {
                format!(
                    "<note>{}<pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>8</duration><voice>1</voice><type>whole</type><staff>1</staff><notations><tied type=\"{tie}\"/></notations></note>",
                    if i > 0 { "<chord/>" } else { "" }
                )
            })
            .collect::<String>()
    };
    let arpeggio: String = [("C", 2), ("G", 2), ("C", 3), ("E", 3), ("G", 3), ("C", 4), ("E", 4), ("G", 4)]
        .iter()
        .enumerate()
        .map(|(i, (step, octave))| {
            let beam = match i {
                0 | 4 => "begin",
                3 | 7 => "end",
                _ => "continue",
            };
            let slur = if i == 0 {
                "<notations><slur type=\"start\" number=\"1\"/></notations>"
            } else {
                ""
            };
            format!(
                "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>1</duration><voice>5</voice><type>eighth</type><staff>2</staff><beam number=\"1\">{beam}</beam>{slur}</note>"
            )
        })
        .collect();
    let xml = format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes>{}<backup><duration>8</duration></backup>{arpeggio}</measure><measure number="2">{}<backup><duration>8</duration></backup><note><pitch><step>G</step><octave>4</octave></pitch><duration>8</duration><voice>5</voice><type>whole</type><staff>1</staff><notations><slur type="stop" number="1"/></notations></note><backup><duration>8</duration></backup><note><rest/><duration>8</duration><voice>5</voice><staff>2</staff></note></measure></part></score-partwise>"#,
        chord("start"),
        chord("stop"),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let slur = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-slur"))
        .expect("the slur is drawn");
    let v: Vec<f32> = slur
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|v| v.parse().ok())
        .collect();
    let (y0, cy, y2) = (v[1], v[3], v[5]);
    let space = 1.8 * 4.0;
    let bow = y0.min(y2) - cy;
    assert!(
        bow <= 8.0 * space,
        "the slur's control point lies {} staff spaces beyond its ends",
        bow / space
    );
}

#[test]
fn slur_from_a_bass_note_to_a_rising_arpeggio_arches_over_the_climb() {
    // Chaminade, "Les Rêves" bar 7: a slur from a bass half note to the top of
    // a sixteenth arpeggio climbing into the right hand hung far below the
    // system and cut through the arpeggio's beams and heads.
    let sixteenth = |step: &str, octave: u8, staff: u8, beam: &str, slur: &str| {
        format!(
            "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>1</duration><voice>1</voice><type>16th</type><staff>{staff}</staff><beam number=\"1\">{beam}</beam><beam number=\"2\">{beam}</beam>{slur}</note>"
        )
    };
    let arpeggio = [
        sixteenth("D", 2, 2, "begin", ""),
        sixteenth("A", 2, 2, "continue", ""),
        sixteenth("F", 3, 2, "end", ""),
        sixteenth("A", 3, 1, "begin", ""),
        sixteenth("D", 4, 1, "continue", ""),
        sixteenth("F", 4, 1, "continue", ""),
        sixteenth("A", 4, 1, "continue", ""),
        sixteenth("D", 5, 1, "end", ""),
    ]
    .concat();
    let xml = format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>3</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes>{arpeggio}<note><pitch><step>A</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>quarter</type><staff>1</staff><notations><slur type="stop" number="1"/></notations></note><backup><duration>12</duration></backup><note><pitch><step>D</step><octave>2</octave></pitch><duration>8</duration><voice>2</voice><type>half</type><stem>down</stem><staff>2</staff><notations><slur type="start" number="1"/></notations></note><note><rest/><duration>4</duration><voice>2</voice><type>quarter</type><staff>2</staff></note></measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let slur = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-slur"))
        .expect("the slur is drawn");
    let v: Vec<f32> = slur
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|v| v.parse().ok())
        .collect();
    let ((x0, y0), (cx, cy), (x2, y2)) = ((v[0], v[1]), (v[2], v[3]), (v[4], v[5]));
    assert!(cy < y0.min(y2), "the slur arches over the climb: {v:?}");
    let curve_at = |x: f32| {
        // Solve x(t) for the quadratic, then evaluate y(t).
        let (a, b, c) = (x0 - 2.0 * cx + x2, 2.0 * (cx - x0), x0 - x);
        let t = if a.abs() < 1e-4 {
            -c / b
        } else {
            (-b + (b * b - 4.0 * a * c).sqrt()) / (2.0 * a)
        };
        (1.0 - t).powi(2) * y0 + 2.0 * t * (1.0 - t) * cy + t * t * y2
    };
    let space = 1.8 * 4.0;
    for head in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-notehead"))
    {
        let x: f32 = head.attribute("cx").unwrap().parse().unwrap();
        let y: f32 = head.attribute("cy").unwrap().parse().unwrap();
        if x > x0 + space && x < x2 - space {
            assert!(
                curve_at(x) < y - 0.5 * space,
                "the slur cuts the head at ({x}, {y}): {v:?}"
            );
        }
    }
}

#[test]
fn directions_on_a_staff_without_notes_follow_the_bar_beats() {
    // Debussy, "Poissons d'or" bar 101: the middle staff's notes are all written
    // from the lower staff, so the bar has no note of its own there. Its forte at
    // the downbeat was drawn at the end of the bar and its "dim." near the start.
    let eighth = |step: &str| {
        format!(
            "<note><pitch><step>{step}</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>eighth</type><staff>1</staff></note>"
        )
    };
    let notes: String = ["C", "D", "E", "F", "G", "A", "B", "C"]
        .iter()
        .map(|step| eighth(step))
        .collect();
    let lower: String = ["C", "D", "E", "F", "G", "A", "B", "C"]
        .iter()
        .map(|step| {
            format!(
                "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>2</duration><voice>5</voice><type>eighth</type><staff>3</staff></note>"
            )
        })
        .collect();
    let xml = format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>4</beats><beat-type>4</beat-type></time><staves>3</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>G</sign><line>2</line></clef><clef number="3"><sign>G</sign><line>2</line></clef></attributes>{notes}<backup><duration>16</duration></backup><direction placement="below"><direction-type><dynamics><f/></dynamics></direction-type><staff>2</staff></direction><forward><duration>14</duration></forward><direction placement="below"><direction-type><words font-style="italic">dim.</words></direction-type><staff>2</staff></direction><backup><duration>14</duration></backup>{lower}</measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    assert!(
        score.parts[0].staves[1].measures[0]
            .voices
            .iter()
            .all(|voice| voice.is_empty()),
        "the middle staff has no notes of its own"
    );
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let head_xs: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-notehead"))
        .filter_map(|n| n.attribute("cx")?.parse().ok())
        .collect();
    let first = head_xs.iter().copied().fold(f32::INFINITY, f32::min);
    let last = head_xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let forte: f32 = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-dynamic"))
        .and_then(|n| n.attribute("data-x")?.parse().ok())
        .expect("the forte is drawn");
    let space = 1.8 * 4.0;
    assert!(
        (forte - first).abs() < 2.0 * space,
        "the forte stands at the downbeat ({forte} against {first})"
    );
    let dim = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("dim."))
        .expect("the dim. is drawn");
    let dim_x: f32 = dim
        .descendants()
        .find_map(|n| {
            n.attribute("transform")?
                .strip_prefix("matrix(")?
                .split(' ')
                .nth(4)?
                .parse()
                .ok()
        })
        .expect("the dim. is placed");
    assert!(
        (dim_x - last).abs() < 2.0 * space,
        "the dim. stands at the bar's last eighth ({dim_x} against {last})"
    );
}

#[test]
fn slur_ending_on_an_unprinted_rest_stays_level_with_its_start() {
    // Pergolesi, "Quis est homo" (piano part) bar 48: the lower voice's slur
    // ends on an unprinted rest, whose nominal height inside the staff made
    // the slur sag far below the system through a cautionary accidental.
    let upper = r#"<note><pitch><step>A</step><alter>-1</alter><octave>4</octave></pitch><duration>12</duration><voice>1</voice><type>quarter</type><dot/><stem>up</stem><staff>1</staff></note><note><pitch><step>A</step><alter>-1</alter><octave>4</octave></pitch><duration>4</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>1</staff><beam number="1">begin</beam></note><note><pitch><step>G</step><octave>4</octave></pitch><duration>4</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>1</staff><beam number="1">continue</beam></note><note><pitch><step>B</step><octave>3</octave></pitch><duration>4</duration><voice>1</voice><type>eighth</type><accidental parentheses="yes">natural</accidental><stem>up</stem><staff>1</staff><beam number="1">end</beam></note>"#;
    let lower = r#"<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><voice>2</voice><type>eighth</type><stem>down</stem><staff>1</staff><beam number="1">begin</beam><notations><slur type="start" placement="below" number="1"/></notations></note><note><pitch><step>D</step><octave>4</octave></pitch><duration>4</duration><voice>2</voice><type>eighth</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam></note><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><voice>2</voice><type>eighth</type><stem>down</stem><staff>1</staff><beam number="1">end</beam></note><note><pitch><step>B</step><octave>3</octave></pitch><duration>8</duration><voice>2</voice><type>quarter</type><accidental>natural</accidental><stem>down</stem><staff>1</staff></note><note print-object="no"><rest/><duration>4</duration><voice>2</voice><type>eighth</type><staff>1</staff><notations><slur type="stop" number="1"/></notations></note>"#;
    let xml = format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>8</divisions><key><fifths>-3</fifths></key><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{upper}<backup><duration>24</duration></backup>{lower}</measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let slur = doc
        .descendants()
        .find(|n| {
            n.attribute("data-print-slur") == Some("true")
                && n.attribute("data-start-note-addr")
                    .is_some_and(|a| a.ends_with(":1:0"))
        })
        .and_then(|n| {
            n.children()
                .find(|c| c.attribute("class") == Some("acorde-slur"))
        })
        .expect("the lower voice's slur is drawn");
    let v: Vec<f32> = slur
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|v| v.parse().ok())
        .collect();
    let (y0, cy, y2) = (v[1], v[3], v[5]);
    let space = 1.8 * 4.0;
    assert!(
        (y2 - y0).abs() < 0.5 * space,
        "the slur ends level with its start: {v:?}"
    );
    let apex = (y0 + 2.0 * cy + y2) / 4.0;
    assert!(
        apex - y0.max(y2) < 1.5 * space,
        "the slur does not sag far below its ends: {v:?}"
    );
}

#[test]
fn short_slur_climbing_from_a_bass_chord_keeps_a_gentle_bow() {
    // Debussy, "Pour les notes répétées" bar 51: a slur from a left-hand chord
    // to a right-hand note one eighth later passes a cross-staff note standing
    // right beside the chord. Its bow rose into a narrow spike far above the
    // treble staff instead of the inner end rising with the climb.
    let sixteenths: String = (0..8)
        .map(|i| {
            let beam = match i % 4 {
                0 => "begin",
                3 => "end",
                _ => "continue",
            };
            format!(
                "<note><pitch><step>B</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number=\"1\">{beam}</beam><beam number=\"2\">{beam}</beam></note>"
            )
        })
        .collect();
    let xml = format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><rest/><duration>2</duration><voice>1</voice><type>eighth</type><staff>1</staff></note><note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>2</staff><beam number="1">begin</beam></note><note><pitch><step>D</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>eighth</type><stem>down</stem><staff>1</staff><beam number="1">end</beam></note><note><pitch><step>E</step><alter>-1</alter><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>1</staff><notations><slur type="stop" number="1"/></notations></note>{sixteenths}<backup><duration>16</duration></backup><note><rest/><duration>2</duration><voice>5</voice><type>eighth</type><staff>2</staff></note><note><pitch><step>F</step><octave>3</octave></pitch><duration>6</duration><voice>5</voice><type>quarter</type><dot/><stem>down</stem><staff>2</staff><notations><slur type="start" placement="above" number="1"/></notations></note><note><chord/><pitch><step>C</step><octave>4</octave></pitch><duration>6</duration><voice>5</voice><type>quarter</type><dot/><stem>down</stem><staff>2</staff></note><note><rest/><duration>8</duration><voice>5</voice><type>half</type><staff>2</staff></note></measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let slur = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-slur"))
        .expect("the slur is drawn");
    let v: Vec<f32> = slur
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|v| v.parse().ok())
        .collect();
    let ((x0, y0), (_, cy), (x2, y2)) = ((v[0], v[1]), (v[2], v[3]), (v[4], v[5]));
    let space = 1.8 * 4.0;
    let apex = (y0 + 2.0 * cy + y2) / 4.0;
    let bow = y0.min(y2) - apex;
    assert!(
        bow < (0.4 * (x2 - x0)).max(1.5 * space),
        "the slur bows {bow} over a {} wide climb: {v:?}",
        x2 - x0
    );
}

#[test]
fn dashed_continuation_stops_before_an_upper_staffs_lyrics() {
    // Pergolesi, Stabat Mater "Quando corpus morietur" bar 14: the alto's "cresc. - - -"
    // shared the height of the soprano's lyrics and its dashes ran over a hyphen; a later
    // system's continuation ran through whole syllables.
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/dashes_beside_upper_lyrics.musicxml"))
            .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let attr = |node: roxmltree::Node<'_, '_>, name: &str| {
        node.attribute(name).unwrap().parse::<f32>().unwrap()
    };
    let lines: Vec<(f32, f32, f32)> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-dashes"))
        .map(|n| {
            (
                attr(n, "x1"),
                attr(n, "x2"),
                attr(n, "y1") + translated_y(n),
            )
        })
        .collect();
    assert!(!lines.is_empty(), "the dashes are drawn");
    let font = TextFont::new(FONT, 0).unwrap();
    let mut syllables = 0;
    for text in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric"))
    {
        let word = text.attribute("data-text").unwrap();
        let ink = font.measure(word, attr(text, "data-font-size")).unwrap();
        let origin: Vec<f32> = text
            .descendants()
            .find_map(|n| n.attribute("transform"))
            .unwrap()
            .trim_start_matches("matrix(")
            .trim_end_matches(')')
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        let y = origin[5] + translated_y(text);
        let (left, right, top, bottom) = (
            origin[4] + ink.left_mm,
            origin[4] + ink.right_mm,
            y + ink.top_mm,
            y + ink.bottom_mm,
        );
        syllables += 1;
        for &(x1, x2, ly) in &lines {
            assert!(
                !(ly > top && ly < bottom && x1.min(x2) < right && x1.max(x2) > left),
                "the dashes at y {ly} from {x1} to {x2} cross the syllable {word:?}"
            );
        }
    }
    assert_eq!(syllables, 4);
}

fn translated_x(node: roxmltree::Node<'_, '_>) -> f32 {
    node.ancestors()
        .filter_map(|n| n.attribute("transform"))
        .filter_map(|s| s.strip_prefix("translate(")?.strip_suffix(')'))
        .filter_map(|s| {
            s.split(|c: char| c == ',' || c.is_whitespace())
                .find(|v| !v.is_empty())
                .map(|x| x.parse::<f32>().unwrap())
        })
        .sum()
}

/// Ink box of an outlined text group: (left, right, top, bottom) on the page.
fn outlined_text_box(text: roxmltree::Node<'_, '_>) -> (f32, f32, f32, f32) {
    let shift_x = translated_x(text);
    let word = text.attribute("data-text").unwrap();
    let size: f32 = text.attribute("data-font-size").unwrap().parse().unwrap();
    // The text font has no accidentals; the letters they stand for are as large.
    let word = word.replace('♭', "b").replace('♯', "#");
    let ink = TextFont::new(FONT, 0)
        .unwrap()
        .measure(&word, size)
        .unwrap();
    let origin: Vec<f32> = text
        .descendants()
        .find_map(|n| n.attribute("transform"))
        .unwrap()
        .trim_start_matches("matrix(")
        .trim_end_matches(')')
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    let (x, y) = (origin[4] + shift_x, origin[5] + translated_y(text));
    (
        x + ink.left_mm,
        x + ink.right_mm,
        y + ink.top_mm,
        y + ink.bottom_mm,
    )
}

#[test]
fn chord_symbols_under_an_upper_staff_slur_stay_clear_of_it() {
    // Tchaikovsky, "The Seasons" op. 37a no. 6 bars 84-85 (v35 holdout): a long slur
    // under the upper staff's lower voice sagged into the lane of the lower staff's
    // harmony labels and ran through "i-V(64)".
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/label_under_upper_staff_slur.musicxml"
    ))
    .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let labels: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-chord-symbol"))
        .map(|n| (n.attribute("data-text").unwrap(), outlined_text_box(n)))
        .collect();
    assert!(labels.len() >= 8);
    let mut checked = 0;
    for slur in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-slur"))
    {
        let v: Vec<f32> = slur
            .attribute("d")
            .unwrap()
            .split(|c: char| c == ',' || c.is_whitespace() || c.is_ascii_alphabetic())
            .filter_map(|v| v.parse().ok())
            .collect();
        let (dx, dy) = (translated_x(slur), translated_y(slur));
        for [x0, y0, cx, cy, x2, y2] in [
            [v[0], v[1], v[2], v[3], v[4], v[5]],
            [v[4], v[5], v[6], v[7], v[0], v[1]],
        ] {
            for i in 0..=64 {
                let t = i as f32 / 64.0;
                let px = (1.0 - t).powi(2) * x0 + 2.0 * t * (1.0 - t) * cx + t * t * x2 + dx;
                let py = (1.0 - t).powi(2) * y0 + 2.0 * t * (1.0 - t) * cy + t * t * y2 + dy;
                for &(word, (left, right, top, bottom)) in &labels {
                    if px > left && px < right {
                        checked += 1;
                        assert!(
                            py < top || py > bottom,
                            "a slur at ({px}, {py}) runs through {word:?}"
                        );
                    }
                }
            }
        }
    }
    assert!(checked > 0, "no slur passes over a label");
}

#[test]
fn melisma_line_stops_before_another_voices_syllable() {
    // OpenScore Lieder lc4999332 bar 5 (v35 holdout): the second verse's "full,"
    // held over a tie drew its melisma line through "the", sung by the staff's
    // other voice before the first voice's next syllable.
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/extender_before_other_voice_syllable.musicxml"
    ))
    .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let the = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("the"))
        .expect("the syllable is drawn");
    let (left, ..) = outlined_text_box(the);
    let line = doc
        .descendants()
        .find(|n| {
            n.attribute("class") == Some("acorde-lyric-extender")
                && n.attribute("data-verse") == Some("2")
        })
        .expect("the melisma line is drawn");
    let x2 = line.attribute("x2").unwrap().parse::<f32>().unwrap() + translated_x(line);
    assert!(
        x2 < left,
        "the melisma line ends at {x2}, past \"the\" at {left}"
    );
}

#[test]
fn dynamic_and_label_between_staves_stay_apart_in_the_gap() {
    // Pergolesi, "Eja mater fons amoris" bar 6 (v36 holdout): the lower staff's "p",
    // written above that staff, and the "i6" label at the same beat were placed for
    // different staves and drawn over each other; a lane too narrow for both sent
    // the "p" over the upper staff instead of widening the gap.
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/dynamic_beside_label_between_staves.musicxml"
    ))
    .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lines: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .take(10)
        .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap() + translated_y(n))
        .collect();
    let upper_bottom = lines[..5].iter().copied().fold(f32::MIN, f32::max);
    let lower_top = lines[5..].iter().copied().fold(f32::MAX, f32::min);
    let labels: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("data-text") == Some("i6"))
        .map(outlined_text_box)
        .collect();
    let dynamics: Vec<_> = doc
        .descendants()
        .filter(|n| {
            n.attribute("class") == Some("acorde-dynamic") && n.attribute("data-text") == Some("p")
        })
        .collect();
    assert_eq!(dynamics.len(), 2);
    for dynamic in dynamics {
        let value = |name: &str| dynamic.attribute(name).unwrap().parse::<f32>().unwrap();
        let shift = translated_y(dynamic);
        let (left, right) = (
            value("data-print-left") + translated_x(dynamic),
            value("data-print-right") + translated_x(dynamic),
        );
        let (top, bottom) = (
            value("data-print-top") + shift,
            value("data-print-bottom") + shift,
        );
        assert!(
            top > upper_bottom && bottom < lower_top,
            "the p at {top}..{bottom} left the gap {upper_bottom}..{lower_top}"
        );
        for &(l, r, t, b) in &labels {
            assert!(
                r <= left || l >= right || b <= top || t >= bottom,
                "the p at {left}..{right}, {top}..{bottom} meets i6 at {l}..{r}, {t}..{b}"
            );
        }
    }
}

#[test]
fn tie_and_slur_resume_after_the_next_systems_clef() {
    // Schütz, "Eins bitte ich vom Herren" (v36 holdout): a slur carried over a system
    // break restarted at the staff's edge and ran through the tenor clef's "8".
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/tie_and_slur_across_tenor_clef_break.musicxml"
    ))
    .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let numbers = |d: &str| -> Vec<f32> {
        d.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter(|v| !v.is_empty())
            .map(|v| v.parse().unwrap())
            .collect()
    };
    // The second system's clef: its right edge and vertical extent on the page.
    let clef = doc
        .descendants()
        .rfind(|n| n.attribute("class") == Some("acorde-clef acorde-clef-treble"))
        .expect("the second system draws its clef");
    let points = numbers(clef.children().find_map(|n| n.attribute("d")).unwrap());
    // Notation shares the staff's frame, so the drawn coordinates compare directly.
    let clef_right = points.iter().step_by(2).copied().fold(f32::MIN, f32::max);
    let ys: Vec<f32> = points.iter().skip(1).step_by(2).copied().collect();
    let (clef_top, clef_bottom) = (
        ys.iter().copied().fold(f32::MAX, f32::min),
        ys.iter().copied().fold(f32::MIN, f32::max),
    );
    for class in ["acorde-tie", "acorde-slur"] {
        let starts: Vec<f32> = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some(class))
            .filter_map(|n| {
                let start = numbers(n.attribute("d")?);
                let (x, y) = (start[0], start[1]);
                (y > clef_top && y < clef_bottom + 10.0).then_some(x)
            })
            .collect();
        assert_eq!(starts.len(), 1, "{class}");
        assert!(
            starts[0] > clef_right,
            "the continued {class} starts at {} inside the clef ending at {clef_right}",
            starts[0]
        );
    }
}

#[test]
fn pedal_marks_clear_a_long_slur_under_the_staff() {
    // Debussy, "Ondine" bars 49–52 (v37 holdout): a slur over two bars of the lowest
    // staff sagged through the pedal labels and lines drawn under it.
    let bar = |slur_start: bool, slur_end: bool| {
        let mut bar = Measure::empty(4, 4);
        bar.voices[0] = (0..16)
            .map(|index| {
                let pitch = if index % 4 == 0 {
                    Pitch::new(Step::C, 2)
                } else {
                    Pitch::new(Step::A, 3)
                };
                let mut note = Note::new(pitch, Duration::Sixteenth);
                note.stem_up = Some(true);
                note.pedal_start = index % 8 == 0;
                note.pedal_end = index % 8 == 7;
                note.slur_start = slur_start && index == 0;
                note.slur_end = slur_end && index == 15;
                note
            })
            .collect();
        bar
    };
    let mut treble = Staff::new(Clef::Treble);
    let mut bass = Staff::new(Clef::Bass);
    for index in 0..4 {
        let mut upper = Measure::empty(4, 4);
        upper.voices[0] = vec![Note::new(Pitch::new(Step::E, 5), Duration::Whole)];
        treble.measures.push(upper);
        bass.measures.push(bar(index % 2 == 0, index % 2 == 1));
    }
    let mut part = Part::new("Piano", "Pno.");
    part.staves = vec![treble, bass];
    let mut score = Score::default();
    score.parts = vec![part];
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        // The slur's outer edge as a quadratic: (x0, y0), control, (x1, y1).
        let slurs: Vec<[f32; 6]> = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-slur"))
            .map(|n| {
                let v: Vec<f32> = n
                    .attribute("d")
                    .unwrap()
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter_map(|v| v.parse().ok())
                    .collect();
                let (dx, dy) = (translated_x(n), translated_y(n));
                [
                    v[0] + dx,
                    v[1] + dy,
                    v[2] + dx,
                    v[3] + dy,
                    v[4] + dx,
                    v[5] + dy,
                ]
            })
            .collect();
        let crosses = |left: f32, right: f32, top: f32, bottom: f32| {
            slurs.iter().any(|&[x0, y0, cx, cy, x1, y1]| {
                (0..=64).any(|i| {
                    let t = i as f32 / 64.0;
                    let x = (1.0 - t) * (1.0 - t) * x0 + 2.0 * t * (1.0 - t) * cx + t * t * x1;
                    let y = (1.0 - t) * (1.0 - t) * y0 + 2.0 * t * (1.0 - t) * cy + t * t * y1;
                    x > left && x < right && y > top && y < bottom
                })
            })
        };
        let mut checked = 0;
        for pedal in doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-pedal"))
        {
            for label in pedal
                .descendants()
                .filter(|n| n.attribute("data-text") == Some("Ped."))
            {
                let (left, right, top, bottom) = outlined_text_box(label);
                assert!(
                    !crosses(left, right, top, bottom),
                    "a slur runs through the pedal label at {left}..{right}, {top}..{bottom}"
                );
                checked += 1;
            }
            for line in pedal.descendants().filter(|n| n.has_tag_name("line")) {
                let value = |name: &str| line.attribute(name).unwrap().parse::<f32>().unwrap();
                let (dx, dy) = (translated_x(line), translated_y(line));
                let (x1, x2, y) = (value("x1") + dx, value("x2") + dx, value("y1") + dy);
                assert!(
                    !crosses(x1.min(x2), x1.max(x2), y - 0.5, y + 0.5),
                    "a slur crosses the pedal line at {x1}..{x2}, {y}"
                );
            }
        }
        assert!(checked > 0, "no pedal label was printed");
    }
}

#[test]
fn expression_text_clears_lyric_melisma_lines_and_hyphens() {
    // Franz, "Frage nicht" op. 14 no. 6 (v38 print holdout): a "cresc." under the voice
    // was set at the height of the first verse, over the melisma line of "Dein," before
    // the next syllable.
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/cresc_beside_melisma_line.musicxml"))
            .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let mut texts = 0;
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        let attr = |node: roxmltree::Node<'_, '_>, name: &str| {
            node.attribute(name).unwrap().parse::<f32>().unwrap()
        };
        let lines: Vec<(f32, f32, f32)> = doc
            .descendants()
            .filter(|n| {
                matches!(
                    n.attribute("class"),
                    Some("acorde-lyric-extender" | "acorde-lyric-hyphen")
                )
            })
            .map(|n| {
                let (dx, dy) = (translated_x(n), translated_y(n));
                (attr(n, "x1") + dx, attr(n, "x2") + dx, attr(n, "y1") + dy)
            })
            .collect();
        for text in doc
            .descendants()
            .filter(|n| n.attribute("data-text") == Some("cresc."))
        {
            texts += 1;
            let (left, right, top, bottom) = outlined_text_box(text);
            for &(x1, x2, y) in &lines {
                assert!(
                    !(y > top && y < bottom && x1.min(x2) < right && x1.max(x2) > left),
                    "\"cresc.\" at ({left}, {top})-({right}, {bottom}) crosses the lyric line \
                     at y {y} from {x1} to {x2}"
                );
            }
        }
    }
    assert!(texts > 0, "the cresc. marks are drawn");
}

#[test]
fn measure_text_does_not_move_sideways_into_the_next_bar() {
    // Lehmann, "When Love is Kind" (v39 print holdout): a "rit:" between the piano staves,
    // crowded out by the stems after its beat, moved over the barline into the next bar
    // and ran into that bar's "p dolce". Two words side by side keep a word space.
    const SPACE: f32 = 7.2;
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/rit_before_next_bars_dynamic.musicxml"
    ))
    .unwrap();
    let mut config = PrintConfig::default();
    config.measures_per_system = 8;
    config.system_break_strategy = acorde_layout::PrintSystemBreakStrategy::NotationDensity;
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    let mut rits = 0;
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        let boxes: Vec<_> = doc
            .descendants()
            .filter(|n| n.attribute("data-acorde-outlined-text") == Some("true"))
            .map(|n| (n.attribute("data-text").unwrap(), outlined_text_box(n)))
            .collect();
        for &(_, (left, right, top, bottom)) in boxes.iter().filter(|(t, _)| *t == "rit:") {
            rits += 1;
            for &(other, (l, r, t, b)) in boxes.iter().filter(|(t, _)| *t != "rit:") {
                assert!(
                    !(t < bottom && b > top && l < right + SPACE && r > left - SPACE),
                    "\"rit:\" at {left}..{right} runs into {other:?} at {l}..{r}"
                );
            }
        }
    }
    assert!(rits > 0, "the rit. marks are drawn");
}

#[test]
fn slur_from_a_grace_note_passes_under_its_principals_stem_without_a_spike() {
    // Couperin, Concert Royal no. 4, Sarabande, bar 9 (v41 print holdout): a slur below
    // the notes from a grace note to a later sixteenth had to clear the down-stem of the
    // grace note's principal, standing right beside its start, and dived several spaces.
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/grace_slur_past_principal_stem.musicxml"
    ))
    .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lines: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse().unwrap())
        .collect();
    let space = (lines[0] - lines[1]).abs();
    let stem_tip = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-stem"))
        .map(|n| {
            let y1: f32 = n.attribute("y1").unwrap().parse().unwrap();
            let y2: f32 = n.attribute("y2").unwrap().parse().unwrap();
            y1.max(y2)
        })
        .fold(f32::MIN, f32::max);
    let slur = doc
        .descendants()
        .find(|n| n.attribute("data-start-note-addr") == Some("0:0:0:0:1"))
        .unwrap();
    let path = slur
        .descendants()
        .find(|n| n.has_tag_name("path"))
        .unwrap()
        .attribute("d")
        .unwrap();
    let numbers: Vec<f32> = path
        .split([' ', ','])
        .filter_map(|s| s.parse().ok())
        .collect();
    let (start_y, control_y, end_y) = (numbers[1], numbers[3], numbers[5]);
    let apex = 0.25 * start_y + 0.5 * control_y + 0.25 * end_y;
    assert!(
        apex > stem_tip,
        "the slur at {apex} must pass under the stems ending at {stem_tip}"
    );
    assert!(
        apex - stem_tip < 2.0 * space,
        "the slur dives to {apex}, {} spaces under the stems ending at {stem_tip}",
        (apex - stem_tip) / space
    );
}

#[test]
fn a_sentence_long_movement_title_stays_inside_the_margins() {
    // Couperin, "Le Parnasse" (v42 print holdout): a scene description written as the
    // movement title ran from one edge of the paper to the other.
    let score =
        acorde_io::parse_musicxml(include_str!("fixtures/long_movement_title.musicxml")).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    // The composer credit is set flush with the right edge of the content area.
    let staff_right = outlined_text_box(
        doc.descendants()
            .find(|n| n.attribute("class") == Some("acorde-print-composer"))
            .unwrap(),
    )
    .1;
    let page_width: f32 = doc
        .root_element()
        .attribute("viewBox")
        .unwrap()
        .split_whitespace()
        .nth(2)
        .unwrap()
        .parse()
        .unwrap();
    let title = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-print-movement-title"))
        .unwrap();
    let (left, right, _, _) = outlined_text_box(title);
    assert!(
        left >= page_width - staff_right - 0.5 && right <= staff_right + 0.5,
        "the movement title spans {left}..{right}; the margins are at {} and {staff_right}",
        page_width - staff_right
    );
}

#[test]
fn a_bar_number_beside_a_labelled_system_stays_off_the_clef() {
    // Schütz, "Das Blut Jesu Christi" SWV 298 (v43 print holdout): on a system indented
    // for part abbreviations, the bar number set in the margin beside the first staff
    // was pulled in to the indent and printed on the treble clef.
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/bar_number_beside_labelled_system.musicxml"
    ))
    .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let mut beside = 0;
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        let lines: Vec<(f32, f32)> = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
            .map(|n| {
                let v = |a: &str| n.attribute(a).unwrap().parse::<f32>().unwrap();
                (v("x1") + translated_x(n), v("y1") + translated_y(n))
            })
            .collect();
        for number in doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-measure-number"))
        {
            let (_, right, _, bottom) = outlined_text_box(number);
            // The top line of the staff the number stands over.
            let (staff_left, staff_top) = lines
                .iter()
                .copied()
                .filter(|&(_, y)| y > bottom)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            let space = lines
                .iter()
                .map(|&(_, y)| y - staff_top)
                .filter(|&d| d > 0.1)
                .fold(f32::MAX, f32::min);
            // The clef rises about two spaces over the staff, just right of its start.
            let over_clef = right > staff_left && bottom > staff_top - 2.0 * space;
            assert!(
                !over_clef,
                "bar number {} ends at {right}, {bottom} over the clef of the staff at {staff_left}, {staff_top}",
                number.attribute("data-text").unwrap()
            );
            beside += usize::from(right <= staff_left);
        }
    }
    assert!(beside > 0, "no bar number was set beside a labelled system");
}

#[test]
fn an_inner_voice_slur_with_one_end_under_an_upper_stem_does_not_spike() {
    // Grieg, Valse melancolique, bar 16 (v61 print holdout): the lower voice's slur,
    // placed above, starts under the upper voice's stem and ends where no upper stem
    // stands. It rose from beside its notehead over that stem in a narrow arch.
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/inner_voice_slur_one_end_under_upper_stem.musicxml"
    ))
    .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lines: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse().unwrap())
        .collect();
    let space = (lines[0] - lines[1]).abs();
    let slur = doc
        .descendants()
        .find(|n| n.attribute("data-start-note-addr") == Some("0:0:0:1:0"))
        .unwrap();
    let path = slur
        .descendants()
        .find(|n| n.has_tag_name("path"))
        .unwrap()
        .attribute("d")
        .unwrap();
    let numbers: Vec<f32> = path
        .split([' ', ','])
        .filter_map(|s| s.parse().ok())
        .collect();
    let (start_y, control_y, end_y) = (numbers[1], numbers[3], numbers[5]);
    let apex = 0.25 * start_y + 0.5 * control_y + 0.25 * end_y;
    let rise = start_y.min(end_y) - apex;
    assert!(
        rise < 2.0 * space,
        "the slur rises {} spaces over its ends",
        rise / space
    );
}

#[test]
fn an_inner_voice_slur_above_the_upper_voice_stems_does_not_spike() {
    // W. F. Bach, Keyboard Sonata in D major, Vivace, bar 16 (v44 print holdout): the
    // lower voice's slur, placed above while both voices' stems point up, rose from
    // beside its noteheads over the upper voice's stems in a narrow spike.
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/inner_voice_slur_above_upper_stems.musicxml"
    ))
    .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lines: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse().unwrap())
        .collect();
    let space = (lines[0] - lines[1]).abs();
    let slur = doc
        .descendants()
        .find(|n| n.attribute("data-start-note-addr") == Some("0:0:0:1:0"))
        .unwrap();
    let path = slur
        .descendants()
        .find(|n| n.has_tag_name("path"))
        .unwrap()
        .attribute("d")
        .unwrap();
    let numbers: Vec<f32> = path
        .split([' ', ','])
        .filter_map(|s| s.parse().ok())
        .collect();
    let (start_y, control_y, end_y) = (numbers[1], numbers[3], numbers[5]);
    let apex = 0.25 * start_y + 0.5 * control_y + 0.25 * end_y;
    let rise = start_y.min(end_y) - apex;
    assert!(
        rise < 1.5 * space,
        "the slur rises {} spaces over its ends",
        rise / space
    );
}

#[test]
fn a_system_bar_number_does_not_share_a_line_with_the_previous_figures() {
    // Schütz, "Ich beuge meine Knie" SWV 319 (v44 print holdout): the bar number of a
    // system stood on the same line as the figures under the continuo of the system
    // above and read as one of them ("16 3 4 3").
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/bar_number_under_figured_bass.musicxml"
    ))
    .unwrap();
    let mut config = PrintConfig::default();
    config.measures_per_system = 8;
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    let mut numbers = 0;
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        let lines: Vec<f32> = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
            .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap())
            .collect();
        let space = (lines[0] - lines[1]).abs();
        let figures: Vec<_> = doc
            .descendants()
            .filter(|n| {
                n.attribute("data-acorde-outlined-text").is_some()
                    && n.attribute("class") != Some("acorde-measure-number")
            })
            .map(outlined_text_box)
            .collect();
        for number in doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-measure-number"))
        {
            numbers += 1;
            let (left, right, top, bottom) = outlined_text_box(number);
            for &(f_left, _, f_top, f_bottom) in &figures {
                // A figure starting just right of the number, ending less than half
                // a space above it, reads as one line with it.
                let beside = f_left > left && f_left < right + 4.0 * space;
                assert!(
                    !(beside && f_top < bottom && f_bottom > top - 0.5 * space),
                    "bar number {} at {left}..{right}, {top}..{bottom} shares a line with a figure at {f_left}, {f_top}..{f_bottom}",
                    number.attribute("data-text").unwrap()
                );
            }
        }
    }
    assert!(numbers > 1);
}

#[test]
fn slur_from_a_bass_first_voice_to_a_treble_first_voice_arches_over_the_climb() {
    // Horrocks, "The Bird and the Rose" bar 1: a slur from a stem-up bass
    // note to the last of three treble eighths joins the first voice of each
    // staff. It dipped under the bass beam and rose through the treble
    // crescendo instead of arching over the climb.
    let xml = r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>12</divisions><key><fifths>-1</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><rest/><duration>24</duration><voice>1</voice><type>half</type><staff>1</staff></note><note><rest/><duration>6</duration><voice>1</voice><type>eighth</type><staff>1</staff></note><direction placement="below"><direction-type><wedge type="crescendo" number="1"/></direction-type><staff>1</staff></direction><note><pitch><step>F</step><octave>4</octave></pitch><duration>6</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>1</staff><beam number="1">begin</beam></note><note><pitch><step>G</step><octave>4</octave></pitch><duration>6</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>1</staff><beam number="1">continue</beam></note><note><pitch><step>A</step><octave>4</octave></pitch><duration>6</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>1</staff><beam number="1">end</beam><notations><slur type="stop" number="1"/></notations></note><backup><duration>48</duration></backup><note><pitch><step>F</step><octave>2</octave></pitch><duration>12</duration><voice>5</voice><type>quarter</type><stem>up</stem><staff>2</staff><notations><slur type="start" number="1"/></notations></note><note><pitch><step>C</step><octave>3</octave></pitch><duration>6</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff><beam number="1">begin</beam></note><note><pitch><step>F</step><octave>3</octave></pitch><duration>6</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff><beam number="1">end</beam></note><note><pitch><step>A</step><octave>3</octave></pitch><duration>12</duration><voice>5</voice><type>quarter</type><stem>down</stem><staff>2</staff></note><note><rest/><duration>12</duration><voice>5</voice><type>quarter</type><staff>2</staff></note><direction placement="below"><direction-type><wedge type="stop" number="1"/></direction-type><staff>1</staff></direction></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let slur = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-slur"))
        .expect("the slur is drawn");
    let v: Vec<f32> = slur
        .attribute("d")
        .unwrap()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|v| v.parse().ok())
        .collect();
    let (y0, cy, y2) = (v[1], v[3], v[5]);
    assert!(cy < y0.min(y2), "the slur arches over the climb: {v:?}");
}

#[test]
fn second_lyric_line_clears_a_tie_over_a_high_chord_on_the_staff_below() {
    // Synthetic reduction of the v46 holdout finding (bar 53 of Berlioz's
    // "Absence"): the piano's upper voice holds a ledger-line dyad tied on
    // into the next system, and the voice above sings two lyric lines. The
    // ties stood in the gap under the voice and ran through the second line.
    let note = |step: &str,
                octave: u8,
                duration: u8,
                kind: &str,
                voice: u8,
                staff: u8,
                extra: &str| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>{duration}</duration>{extra}<voice>{voice}</voice><type>{kind}</type><staff>{staff}</staff></note>"#
        )
    };
    let rest = |duration: u8, kind: &str, voice: u8, staff: u8| {
        format!(
            r#"<note><rest/><duration>{duration}</duration><voice>{voice}</voice><type>{kind}</type><staff>{staff}</staff></note>"#
        )
    };
    let chord = |pitches: &[(&str, u8)], voice: u8, staff: u8| {
        pitches
            .iter()
            .enumerate()
            .map(|(i, (step, octave))| {
                let tie = r#"<tie type="start"/>"#;
                let mut text = note(step, *octave, 8, "half", voice, staff, tie);
                if i > 0 {
                    text = text.replacen("<note>", "<note><chord/>", 1);
                }
                text.replacen(
                    "</note>",
                    r#"<notations><tied type="start"/></notations></note>"#,
                    1,
                )
            })
            .collect::<String>()
    };
    let sung = |syllable: &str, duration: u8, kind: &str| {
        note("C", 5, duration, kind, 1, 1, "").replacen(
            "</note>",
            &format!(
                r#"<lyric number="1"><syllabic>single</syllabic><text>{syllable}</text></lyric><lyric number="2"><syllabic>single</syllabic><text>{syllable}</text></lyric></note>"#
            ),
            1,
        )
    };
    let voice = format!(
        "{}{}{}{}{}",
        rest(4, "quarter", 1, 1),
        rest(2, "eighth", 1, 1),
        sung("Re", 2, "eighth"),
        sung("turn,", 2, "eighth"),
        sung("re", 2, "eighth"),
    );
    let piano = format!(
        "{}{}<backup><duration>12</duration></backup>{}{}<backup><duration>12</duration></backup>{}{}",
        rest(4, "quarter", 1, 1),
        chord(&[("C", 6), ("A", 6)], 1, 1),
        rest(4, "quarter", 2, 1),
        chord(&[("F", 4), ("A", 4), ("C", 5), ("F", 5)], 2, 1),
        rest(4, "quarter", 5, 2),
        chord(&[("F", 3), ("A", 3), ("C", 4)], 5, 2),
    );
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Voice</part-name></score-part><score-part id="P2"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><key><fifths>5</fifths></key><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{voice}</measure></part><part id="P2"><measure number="1"><attributes><divisions>4</divisions><key><fifths>5</fifths></key><time><beats>3</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes>{piano}</measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let font = TextFont::new(FONT, 0).unwrap();
    let lyric_bottom = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric"))
        .map(|lyric| {
            let baseline: f32 = lyric
                .children()
                .find(|node| node.has_tag_name("path"))
                .unwrap()
                .attribute("transform")
                .unwrap()
                .split_whitespace()
                .last()
                .unwrap()
                .trim_end_matches(')')
                .parse()
                .unwrap();
            let size: f32 = lyric.attribute("data-font-size").unwrap().parse().unwrap();
            let text = lyric.attribute("data-text").unwrap();
            baseline + font.measure(text, size).unwrap().bottom_mm
        })
        .fold(f32::NEG_INFINITY, f32::max);
    let tie_top = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-tie"))
        .flat_map(|tie| {
            tie.attribute("d")
                .unwrap()
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter_map(|v| v.parse::<f32>().ok())
                .collect::<Vec<_>>()
                .chunks(2)
                .map(|pair| pair[1])
                .collect::<Vec<_>>()
        })
        .fold(f32::INFINITY, f32::min);
    assert!(tie_top.is_finite(), "expected ties");
    assert!(
        tie_top > lyric_bottom,
        "lyric bottom {lyric_bottom}, tie top {tie_top}"
    );
}

#[test]
fn ottava_line_below_clears_the_tuplet_digit_under_its_beam() {
    // Synthetic reduction of the v47 holdout finding (Faltis, "Zeig mir dein
    // wahres Bild", bar 12): an 8vb line started on one voice's note ran
    // through the digit under another voice's stem-down triplet.
    let note = |step: &str, octave: u8, chord: bool, beam: &str, tuplet: &str| {
        format!(
            r#"<note>{}<pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>2</duration><voice>2</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><stem>down</stem>{}<notations>{tuplet}</notations></note>"#,
            if chord { "<chord/>" } else { "" },
            if beam.is_empty() {
                String::new()
            } else {
                format!(r#"<beam number="1">{beam}</beam>"#)
            },
        )
    };
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>3</divisions><time><beats>1</beats><beat-type>4</beat-type></time><clef><sign>F</sign><line>4</line></clef></attributes><direction placement="below"><direction-type><octave-shift type="up" size="8" number="1"/></direction-type></direction><note><pitch><step>E</step><octave>2</octave></pitch><duration>3</duration><voice>1</voice><type>quarter</type><stem>up</stem></note><backup><duration>3</duration></backup>{}{}{}{}{}{}</measure><measure number="2"><note><pitch><step>E</step><octave>2</octave></pitch><duration>3</duration><voice>1</voice><type>quarter</type><stem>up</stem></note><direction placement="below"><direction-type><octave-shift type="stop" size="8" number="1"/></direction-type></direction></measure></part></score-partwise>"#,
        note(
            "B",
            1,
            false,
            "begin",
            r#"<tuplet type="start" bracket="no"/>"#
        ),
        note("B", 2, true, "", ""),
        note("A", 1, false, "continue", ""),
        note("A", 2, true, "", ""),
        note("G", 1, false, "end", r#"<tuplet type="stop"/>"#),
        note("G", 2, true, "", ""),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let offset = |node: roxmltree::Node| -> f32 {
        node.ancestors()
            .filter_map(|n| n.attribute("transform"))
            .filter_map(|t| t.strip_prefix("translate(0 "))
            .filter_map(|t| t.trim_end_matches(')').parse::<f32>().ok())
            .sum()
    };
    let tuplet = doc
        .descendants()
        .find(|n| n.attribute("data-print-tuplet") == Some("true"))
        .expect("a tuplet");
    let tuplet_bottom: f32 = tuplet
        .attribute("data-print-bottom")
        .unwrap()
        .parse::<f32>()
        .unwrap()
        + offset(tuplet)
        - tuplet
            .attribute("transform")
            .and_then(|t| t.strip_prefix("translate(0 "))
            .and_then(|t| t.trim_end_matches(')').parse::<f32>().ok())
            .unwrap_or(0.0);
    let line = doc
        .descendants()
        .find(|n| {
            n.has_tag_name("line")
                && n.parent().and_then(|p| p.attribute("class")) == Some("acorde-ottava")
        })
        .expect("an ottava line");
    let line_y = line.attribute("y1").unwrap().parse::<f32>().unwrap() + offset(line);
    assert!(
        line_y > tuplet_bottom,
        "tuplet bottom {tuplet_bottom}, ottava line {line_y}"
    );
}

#[test]
fn grace_notes_ending_a_measure_stand_after_its_last_note() {
    // Synthetic reduction of the v48 holdout finding (Bishop, "Home, Sweet Home",
    // bar 32): four grace notes after the measure's last eighth were drawn on top
    // of it and of each other instead of after it.
    let grace = |step: &str, alter: i8, accidental: &str| {
        format!(
            r#"<note><grace/><pitch><step>{step}</step>{}<octave>4</octave></pitch><voice>1</voice><type>16th</type><stem>up</stem>{}</note>"#,
            if alter == 0 {
                String::new()
            } else {
                format!("<alter>{alter}</alter>")
            },
            if accidental.is_empty() {
                String::new()
            } else {
                format!("<accidental>{accidental}</accidental>")
            },
        )
    };
    let eighth = |step: &str| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>up</stem></note>"#
        )
    };
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>3</beats><beat-type>8</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{}{}{}{}{}{}{}</measure><measure number="2"><note><pitch><step>E</step><octave>4</octave></pitch><duration>3</duration><voice>1</voice><type>quarter</type><dot/></note></measure></part></score-partwise>"#,
        eighth("B"),
        eighth("A"),
        eighth("F"),
        grace("E", 1, "sharp"),
        grace("G", 0, ""),
        grace("F", 0, ""),
        grace("E", 0, "natural"),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let head = |note: roxmltree::Node| {
        let ellipse = note
            .descendants()
            .find(|n| n.attribute("class") == Some("acorde-notehead"))
            .unwrap();
        let number = |name| ellipse.attribute(name).unwrap().parse::<f32>().unwrap();
        (number("cx"), number("rx"))
    };
    let notes: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("data-measure") == Some("0") && n.attribute("data-note").is_some())
        .collect();
    let principal = head(
        *notes
            .iter()
            .find(|n| n.attribute("data-note") == Some("2"))
            .unwrap(),
    );
    let graces: Vec<_> = notes
        .iter()
        .filter(|n| n.attribute("class") == Some("acorde-note acorde-grace"))
        .map(|n| head(*n))
        .collect();
    assert_eq!(graces.len(), 4);
    let mut right = principal.0 + principal.1;
    for (cx, rx) in graces {
        let left = cx - rx * 0.68;
        assert!(
            left > right,
            "grace head at {cx} overlaps ink ending at {right}"
        );
        right = cx + rx * 0.68;
    }
}

#[test]
fn a_system_taller_than_the_page_leaves_out_its_empty_staves() {
    // Synthetic reduction of the v50 holdout finding (Peri, Euridice, scene 5):
    // seventeen parts made one system taller than the page, and the print layout
    // stopped with InvalidSystemHeight. Such a score is now printed condensed:
    // each system keeps only the staves it has something for, and names them.
    let parts = 20;
    let part_list: String = (0..parts)
        .map(|p| format!(r#"<score-part id="P{p}"><part-name>Role{p}</part-name></score-part>"#))
        .collect();
    let body: String = (0..parts)
        .map(|p| {
            let measures: String = (1..=8)
                .map(|m| {
                    let attributes = if m == 1 {
                        "<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"
                    } else {
                        ""
                    };
                    // Role 0 sings throughout, role 1 only in the last bar.
                    let note = if p == 0 || (p == 1 && m == 8) {
                        r#"<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type></note>"#
                    } else {
                        r#"<note><rest measure="yes"/><duration>4</duration><voice>1</voice></note>"#
                    };
                    format!(r#"<measure number="{m}">{attributes}{note}</measure>"#)
                })
                .collect();
            format!(r#"<part id="P{p}">{measures}</part>"#)
        })
        .collect();
    let xml =
        format!(r#"<score-partwise><part-list>{part_list}</part-list>{body}</score-partwise>"#);
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let all = output.pages.join("");
    assert!(
        all.contains("<title>Role0</title>"),
        "the singing role is named"
    );
    assert!(
        all.contains("<title>Role1</title>"),
        "the role entering in the last bar is named"
    );
    assert!(
        !all.contains("<title>Role7</title>"),
        "a role silent throughout is left out of every system"
    );
}

#[test]
fn a_heading_above_the_pickup_does_not_widen_it_and_no_placeholder_title_prints() {
    // Synthetic reduction of the v51 holdout finding (Bach chorales, e.g. "Ein
    // feste Burg ist unser Gott"): the chorale's number and name, written as
    // directions above its one-beat pickup, made that bar as wide as two full
    // bars, and the untitled score printed the placeholder "Untitled Score".
    let bar = |number: u32, beats: u32, extra: &str| {
        let notes: String = (0..beats)
            .map(|_| r#"<note><pitch><step>D</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note>"#)
            .collect();
        format!(r#"<measure number="{number}">{extra}{notes}</measure>"#)
    };
    let xml = format!(
        r#"<score-partwise><identification><creator type="composer">J. S. Bach</creator></identification><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{}{}{}</part></score-partwise>"#,
        bar(
            0,
            1,
            r#"<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><direction placement="above"><direction-type><words>020 Ein feste Burg ist unser Gott</words></direction-type></direction><direction placement="above"><direction-type><words>(BWV 302; R 074)</words></direction-type></direction>"#
        ),
        bar(1, 4, ""),
        bar(2, 4, ""),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let page = &output.pages[0];
    assert!(
        !page.contains("Untitled"),
        "a placeholder title was printed"
    );
    let doc = roxmltree::Document::parse(page).unwrap();
    // Without the title line, the composer still keeps its own lane inside the
    // top margin instead of moving up to the paper's edge.
    let composer = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-print-composer"))
        .expect("composer credit");
    let baseline_px: f32 = composer
        .descendants()
        .find_map(|n| {
            n.attribute("transform")?
                .strip_prefix("matrix(1 0 0 1 ")?
                .strip_suffix(')')?
                .split(' ')
                .nth(1)?
                .parse()
                .ok()
        })
        .expect("composer baseline");
    // Ink may use 6 mm of the top margin; the 4 mm composer's capitals
    // (about 0.7 of its size) must stay below that limit.
    let ink_limit_px = (PrintConfig::default().margin_top_mm - 6.0) * 4.0;
    let capital_top_px = baseline_px - 0.7 * 4.0 * 4.0;
    assert!(
        capital_top_px >= ink_limit_px,
        "composer capitals at {capital_top_px} above the {ink_limit_px} ink limit"
    );
    let lefts: Vec<f32> = doc
        .descendants()
        .filter(|n| {
            n.attribute("class") == Some("acorde-measure") && n.attribute("data-staff") == Some("0")
        })
        .filter_map(|n| n.attribute("data-print-measure-left")?.parse().ok())
        .collect();
    assert!(lefts.len() >= 3, "{lefts:?}");
    let pickup = lefts[1] - lefts[0];
    let full = lefts[2] - lefts[1];
    assert!(
        pickup < full * 0.6,
        "pickup {pickup} against a full bar {full}"
    );
}

#[test]
fn an_incipit_bar_without_a_meter_prints_no_time_signature_and_a_soprano_clef_on_the_bottom_line() {
    // Synthetic reduction of the v52 holdout finding (Peri, Euridice,
    // prologue): an opening bar that shows only the original soprano clef
    // (C on the first line) and no meter printed an assumed 4/4, and the C
    // clef's bars stayed inside the staff while its brackets met on the
    // bottom line.
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="0" implicit="yes"><attributes><divisions>2</divisions><key><fifths>-1</fifths></key><clef><sign>C</sign><line>1</line></clef></attributes><note print-object="no"><rest/><duration>8</duration><voice>1</voice></note><barline location="right"><bar-style>none</bar-style></barline></measure><measure number="1"><attributes><time><beats>4</beats><beat-type>2</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>A</step><octave>4</octave></pitch><duration>16</duration><voice>1</voice><type>breve</type></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let meters = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-time-sig"))
        .count();
    assert_eq!(meters, 1, "only the 4/2 of bar 1 is printed");
    let bottom_line = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .filter_map(|n| n.attribute("y1")?.parse::<f32>().ok())
        .fold(f32::NEG_INFINITY, f32::max);
    let clef = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-clef acorde-clef-c"))
        .expect("C clef");
    let bar_bottom = clef
        .children()
        .filter_map(|n| n.attribute("d"))
        .flat_map(str::split_whitespace)
        .filter_map(|point| point.split_once(',')?.1.parse::<f32>().ok())
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        bar_bottom > bottom_line + 1.0,
        "soprano clef bars end at {bar_bottom}, the bottom line is at {bottom_line}"
    );
}

#[test]
fn a_long_direction_over_a_bar_of_rests_runs_on_instead_of_widening_it() {
    // Synthetic reduction of the v53 holdout finding (Liszt, Gondoliera): a
    // song title written as words over a bar of rests made that bar as wide
    // as the text, most of the system.
    let rest = r#"<note><rest/><duration>1</duration><voice>1</voice><type>quarter</type></note>"#;
    let note = r#"<note><pitch><step>E</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note>"#;
    let bar = |number: u32, extra: &str, body: &str| {
        format!(
            r#"<measure number="{number}">{extra}{}</measure>"#,
            body.repeat(3)
        )
    };
    let words = |text: &str| {
        format!(
            r#"<direction placement="above"><direction-type><words>{text}</words></direction-type></direction>"#
        )
    };
    let mut bars = String::new();
    bars += &bar(
        1,
        r#"<attributes><divisions>1</divisions><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"#,
        note,
    );
    bars += &bar(
        2,
        &words("(La Biondina in Gondoletta) CANZONE del Cavaliere PERUCHINI"),
        rest,
    );
    bars += &bar(3, &words("sempre dolcissimo"), note);
    for number in 4..=8 {
        bars += &bar(number, "", note);
    }
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{bars}</part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lefts: Vec<f32> = doc
        .descendants()
        .filter(|n| {
            n.attribute("class") == Some("acorde-measure") && n.attribute("data-staff") == Some("0")
        })
        .filter_map(|n| n.attribute("data-print-measure-left")?.parse().ok())
        .collect();
    assert!(lefts.len() >= 4, "{lefts:?}");
    let rests = lefts[2] - lefts[1];
    let notes = lefts[3] - lefts[2];
    assert!(
        rests < notes * 2.0,
        "the bar of rests is {rests} wide against {notes} for a bar of notes"
    );
}

#[test]
fn successive_metronome_marks_in_a_bar_print_as_one_range_without_stray_decimals() {
    // Synthetic reduction of the v54 holdout finding (Debussy, Les collines
    // d'Anacapri): an accelerando written as a metronome mark on each eighth,
    // the decimals as words (".7"), kept one mark per bar and printed the other
    // decimals as loose words beside the chords.
    let note = r#"<note><pitch><step>E</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type></note>"#;
    let mark = |bpm: u32, decimal: &str| {
        let words = if decimal.is_empty() {
            String::new()
        } else {
            format!(
                r#"<direction-type><words font-weight="bold">{decimal}</words></direction-type>"#
            )
        };
        format!(
            r#"<direction placement="above"><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>{bpm}</per-minute></metronome></direction-type>{words}<sound tempo="{bpm}{decimal}"/></direction>"#
        )
    };
    let bar = format!(
        "{}{note}{}{note}{}{note}{}{note}",
        mark(46, ".7"),
        mark(53, ".3"),
        mark(60, ""),
        mark(66, ".7")
    );
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{bar}</measure><measure number="2">{note}{note}{note}{note}</measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let bar = &score.parts[0].staves[0].measures[0];
    assert_eq!(bar.metronome_mark.as_ref().map(|m| m.per_minute), Some(46));
    assert_eq!(
        bar.texts
            .iter()
            .filter_map(|t| t.metronome.as_ref().map(|m| m.per_minute))
            .collect::<Vec<_>>(),
        [53, 60, 66]
    );
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let page = &output.pages[0];
    assert_eq!(page.matches(r#"class="acorde-metronome""#).count(), 1);
    assert!(page.contains(r#"data-text="= 46.7–66.7""#), "{page}");
    for stray in [".3", ".7"] {
        assert!(
            !page.contains(&format!(r#"data-text="{stray}""#)),
            "{stray} printed on its own"
        );
    }
    // The later marks survive a MusicXML round trip.
    let again = acorde_io::parse_musicxml(&acorde_io::serialize_musicxml(&score).unwrap()).unwrap();
    assert_eq!(
        again.parts[0].staves[0].measures[0]
            .texts
            .iter()
            .filter(|t| t.metronome.is_some())
            .count(),
        3
    );
}

#[test]
fn a_cresc_line_under_the_staff_keeps_under_it_and_clear_of_beams_on_every_system() {
    // Synthetic reduction of the v55 holdout finding (Liszt, Les cloches de
    // Genève): a "cresc. - - -" line written under the staff ran at the height
    // of an "accel." over the same bar, and on the next system through the
    // sixteenth-note beams hanging below the staff.
    let sixteenths = r#"<note><pitch><step>B</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>16th</type><stem>down</stem><beam number="1">begin</beam><beam number="2">begin</beam></note><note><pitch><step>A</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>16th</type><stem>down</stem><beam number="1">continue</beam><beam number="2">continue</beam></note><note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>16th</type><stem>down</stem><beam number="1">continue</beam><beam number="2">continue</beam></note><note><pitch><step>F</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>16th</type><stem>down</stem><beam number="1">end</beam><beam number="2">end</beam></note>"#;
    let body = sixteenths.repeat(2);
    let mut bars = format!(
        r#"<measure number="1"><attributes><divisions>4</divisions><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><direction placement="above"><direction-type><words>accel.</words></direction-type></direction><direction placement="below"><direction-type><words>cresc.</words></direction-type><direction-type><dashes type="start" number="1"/></direction-type></direction>{body}</measure>"#
    );
    for number in 2..=11 {
        bars += &format!(r#"<measure number="{number}">{body}</measure>"#);
    }
    bars += &format!(
        r#"<measure number="12">{sixteenths}<direction placement="below"><direction-type><dashes type="stop" number="1"/></direction-type></direction>{sixteenths}</measure>"#
    );
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{bars}</part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let mut config = PrintConfig::default();
    config.measures_per_system = 6;
    let output = engrave_print_pages(&score, &config, FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let number =
        |n: roxmltree::Node, name: &str| -> f32 { n.attribute(name).unwrap().parse().unwrap() };
    let staff_lines: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| number(n, "y1"))
        .collect();
    let beams: Vec<(f32, f32, f32, f32)> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-beam"))
        .map(|n| {
            let points: Vec<(f32, f32)> = n
                .attribute("points")
                .unwrap()
                .split_whitespace()
                .map(|p| {
                    let (x, y) = p.split_once(',').unwrap();
                    (x.parse().unwrap(), y.parse().unwrap())
                })
                .collect();
            let xs = points.iter().map(|p| p.0);
            let ys = points.iter().map(|p| p.1);
            (
                xs.clone().fold(f32::MAX, f32::min),
                xs.fold(f32::MIN, f32::max),
                ys.clone().fold(f32::MAX, f32::min),
                ys.fold(f32::MIN, f32::max),
            )
        })
        .collect();
    let dashes: Vec<(f32, f32, f32)> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-dashes"))
        .map(|n| (number(n, "x1"), number(n, "x2"), number(n, "y1")))
        .collect();
    let rows: std::collections::BTreeSet<i32> =
        dashes.iter().map(|d| (d.2 / 10.0) as i32).collect();
    assert!(
        rows.len() >= 2,
        "the line continues on a second system: {dashes:?}"
    );
    for &(x1, x2, y) in &dashes {
        // The staff whose lines lie nearest above the dashes is the one they belong
        // under: no staff line may lie between the line and its staff's bottom line.
        let bottom = staff_lines
            .iter()
            .copied()
            .filter(|&line| line < y)
            .fold(f32::MIN, f32::max);
        assert!(
            y - bottom < 40.0,
            "dashes at {y} are not under their staff (nearest line above at {bottom})"
        );
        for &(l, h, t, b) in &beams {
            assert!(
                !(x1 < h && x2 > l && y > t - 0.5 && y < b + 0.5),
                "dashes {x1}-{x2} at {y} cross a beam {l}-{h}, {t}-{b}"
            );
        }
    }
}

#[test]
fn analysis_labels_do_not_share_a_line_with_tuplet_digits() {
    // Synthetic reduction of the v56 holdout finding (a J. C. Bach Presto with
    // Roman-numeral analysis): the lower staff's harmony labels sat on the line of
    // the upper staff's triplet digits hanging under its beams, so "viio6 3"
    // read as "viio63".
    let pitches = ["G4", "B4", "D5", "B4", "D5", "F5", "D5", "G4", "B4"];
    let labels = ["IV", "viio6", "V65/IV"];
    let mut bars = String::new();
    for number in 1..=8 {
        let mut upper = String::new();
        for (i, p) in pitches.iter().enumerate() {
            let (step, octave) = p.split_at(1);
            let beam = match i % 3 {
                0 => "begin",
                1 => "continue",
                _ => "end",
            };
            let tuplet = match i % 3 {
                0 => r#"<notations><tuplet type="start" placement="below"/></notations>"#,
                2 => r#"<notations><tuplet type="stop"/></notations>"#,
                _ => "",
            };
            upper += &format!(
                r#"<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>2</duration><voice>1</voice><type>16th</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><stem>down</stem><staff>1</staff><beam number="1">{beam}</beam><beam number="2">{beam}</beam>{tuplet}</note>"#
            );
        }
        let mut lower = String::new();
        for label in labels {
            lower += &format!(
                r#"<harmony print-frame="no"><root><root-step text="">C</root-step></root><kind text="{label}">none</kind><staff>2</staff></harmony><note><pitch><step>A</step><octave>3</octave></pitch><duration>6</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note>"#
            );
        }
        let attributes = if number == 1 {
            r#"<attributes><divisions>12</divisions><key><fifths>3</fifths></key><time><beats>3</beats><beat-type>8</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes>"#
        } else {
            ""
        };
        bars += &format!(
            r#"<measure number="{number}">{attributes}{upper}<backup><duration>18</duration></backup>{lower}</measure>"#
        );
    }
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{bars}</part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let space = 1.8 * 4.0;
    let mut checked = 0;
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        let labels: Vec<_> = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-chord-symbol"))
            .map(|n| (n.attribute("data-text").unwrap(), outlined_text_box(n)))
            .collect();
        let digits: Vec<(f32, f32, f32, f32)> = doc
            .descendants()
            .filter(|n| n.attribute("data-print-tuplet") == Some("true"))
            .map(|n| {
                let value = |name: &str| -> f32 { n.attribute(name).unwrap().parse().unwrap() };
                let dy = translated_y(n);
                (
                    value("data-print-left"),
                    value("data-print-right"),
                    value("data-print-top") + dy,
                    value("data-print-bottom") + dy,
                )
            })
            .collect();
        for &(word, (left, right, top, bottom)) in &labels {
            for &(l, h, t, b) in &digits {
                if left < h + space && right > l - space {
                    checked += 1;
                    assert!(
                        top > b || bottom < t,
                        "{word:?} at {left}-{right}, {top}-{bottom} shares a line with a tuplet digit at {l}-{h}, {t}-{b}"
                    );
                }
            }
        }
    }
    assert!(checked > 0, "no label stands beside a tuplet digit");
}

#[test]
fn a_segno_prints_as_its_sign_and_a_bar_keeps_both_fine_and_d_s() {
    // Synthetic reduction of the v57 holdout finding (C. P. E. Bach, Sonata in B
    // minor Wq 55/3; Shield, The Maid of Lodi): a <segno/> printed as the word
    // "Segno", and of a last bar's "Fine" and "D.S." only "Fine" was kept.
    let note = r#"<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>quarter</type></note>"#;
    let bar = note.repeat(2);
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{bar}</measure><measure number="2"><direction placement="above"><direction-type><segno/></direction-type><sound segno="segno"/></direction>{bar}</measure><measure number="3">{bar}<direction placement="below"><direction-type><words>Fine</words></direction-type><sound fine="yes"/></direction><direction placement="above"><direction-type><words>D.S.</words></direction-type><sound dalsegno="segno"/></direction></measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let page = output.pages.concat();
    assert!(
        !page.contains(r#"data-text="Segno""#),
        "the segno printed as a word"
    );
    assert_eq!(
        page.matches(r#"class="acorde-navigation-sign" data-sign="segno""#)
            .count(),
        1
    );
    assert!(page.contains(r#"data-text="Fine""#));
    assert!(page.contains(r#"data-text="D.S.""#), "the D.S. was dropped");
}

#[test]
fn a_system_ending_before_a_clef_change_shows_a_courtesy_clef() {
    // Synthetic reduction of the v58 holdout finding (Rachmaninoff, Variations on a
    // Theme of Corelli, Var. 19): a system ending before a change to the treble clef
    // had no courtesy clef at its end, which Verovio and engraved editions print.
    let note = r#"<note><pitch><step>C</step><octave>3</octave></pitch><duration>4</duration><voice>1</voice><type>quarter</type></note>"#;
    let bar = note.repeat(2);
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>F</sign><line>4</line></clef></attributes>{bar}</measure><measure number="2"><print new-system="yes"/><attributes><clef><sign>G</sign><line>2</line></clef></attributes>{bar}</measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let page = output.pages.concat();
    assert_eq!(
        page.matches("acorde-courtesy-clef").count(),
        1,
        "no courtesy clef before the system break"
    );
}

#[test]
fn a_system_ending_before_a_key_change_shows_a_courtesy_key() {
    let note = r#"<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>quarter</type></note>"#;
    let bar = note.repeat(2);
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><key><fifths>2</fifths></key><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{bar}</measure><measure number="2"><print new-system="yes"/><attributes><key><fifths>-1</fifths></key></attributes>{bar}</measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let page = output.pages.concat();
    assert_eq!(page.matches("acorde-courtesy-key").count(), 1);
    // The signature follows the first system's last barline.
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let courtesy = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-courtesy-key"))
        .unwrap();
    assert_eq!(
        courtesy
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-key-sig acorde-key-cancellation"))
            .count(),
        1,
        "the two sharps are cancelled"
    );
}

#[test]
fn words_level_with_a_chord_symbol_keep_a_gap_from_it() {
    // Grieg, Valse melancolique, bar 16 (v61 print holdout): "cresc." below the
    // upper staff was set on the line of the analysis label "V/VII" and touched it,
    // reading as one word "V/VIIcresc.".
    let score = acorde_io::parse_musicxml(include_str!(
        "fixtures/words_level_with_chord_symbol.musicxml"
    ))
    .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lines: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse().unwrap())
        .collect();
    let space = (lines[0] - lines[1]).abs();
    let placed = |text: &str| -> Vec<(f32, f32, f32)> {
        doc.descendants()
            .filter(|n| n.attribute("data-text") == Some(text))
            .map(|n| {
                let advance: f32 = n.attribute("data-text-advance").unwrap().parse().unwrap();
                let transform = n
                    .children()
                    .find(|c| c.has_tag_name("path"))
                    .unwrap()
                    .attribute("transform")
                    .unwrap();
                let numbers: Vec<f32> = transform
                    .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
                    .filter_map(|s| s.parse().ok())
                    .collect();
                let (x, y) = (numbers[numbers.len() - 2], numbers[numbers.len() - 1]);
                (x, x + advance, y)
            })
            .collect()
    };
    let words = placed("cresc.");
    let labels = placed("V/VII");
    assert_eq!((words.len(), labels.len()), (1, 1));
    let ((w0, w1, wy), (l0, l1, ly)) = (words[0], labels[0]);
    let level = (wy - ly).abs() < 1.2 * space;
    let gap = (w0 - l1).max(l0 - w1);
    assert!(
        !level || gap >= 0.4 * space,
        "cresc. sits {:.2} spaces from V/VII on its line",
        gap / space
    );
}

#[test]
fn a_word_away_from_any_dynamic_sits_near_the_staff() {
    // Synthetic reduction of the v59 holdout finding (Sullivan, "The Long Day
    // Closes"): "cresc." in a bar with no dynamic was lifted to a fixed lane four
    // spaces over the staff, above the dynamics lane, so every staff gap of a
    // choral system grew and the song took ten pages against Verovio's seven.
    let note = r#"<note><pitch><step>B</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note>"#;
    let bar = note.repeat(3);
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><direction placement="above"><direction-type><dynamics><p/></dynamics></direction-type></direction>{bar}</measure><measure number="2">{bar}</measure><measure number="3">{note}<direction placement="above"><direction-type><words font-style="italic">cresc.</words></direction-type></direction>{note}{note}</measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lines: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse().unwrap())
        .collect();
    let top = lines.iter().copied().fold(f32::INFINITY, f32::min);
    let space = (lines.iter().copied().fold(f32::NEG_INFINITY, f32::max) - top) / 4.0;
    let word = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("cresc."))
        .unwrap();
    let baseline: f32 = word
        .children()
        .find(|n| n.has_tag_name("path"))
        .unwrap()
        .attribute("transform")
        .unwrap()
        .trim_end_matches(')')
        .split_whitespace()
        .last()
        .unwrap()
        .parse()
        .unwrap();
    let height = (top - baseline) / space;
    assert!(
        (1.0..3.0).contains(&height),
        "cresc. baseline {height:.2} spaces over the staff"
    );
}

#[test]
fn a_hyphen_stops_at_a_syllable_sung_by_another_voice() {
    // Synthetic reduction of the v60 holdout finding (Louisa Gray, "Sleep on, and
    // dream of me"): verse 2 begins a word in voice 1 and continues it in voice 2.
    // The hyphen ran on to voice 1's next syllable and was drawn through the
    // syllable of voice 2 between them.
    let note = |step: &str, kind: &str, duration: u32, voice: u32, lyric: &str| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>{duration}</duration><voice>{voice}</voice><type>{kind}</type>{lyric}</note>"#
        )
    };
    let verse2 = |syllabic: &str, text: &str| {
        format!(r#"<lyric number="2"><syllabic>{syllabic}</syllabic><text>{text}</text></lyric>"#)
    };
    let bar1 = format!(
        "{}{}<backup><duration>4</duration></backup>{}{}",
        note("C", "half", 2, 1, &verse2("begin", "Heav'n")),
        note("B", "half", 2, 1, ""),
        note("C", "half", 2, 2, ""),
        note("B", "half", 2, 2, &verse2("single", "for")),
    );
    let bar2 = note("A", "whole", 4, 1, &verse2("single", "thee"));
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{bar1}</measure><measure number="2">{bar2}</measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let word = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("for"))
        .unwrap();
    let advance: f32 = word
        .attribute("data-text-advance")
        .unwrap()
        .parse()
        .unwrap();
    let left: f32 = word
        .children()
        .find(|n| n.has_tag_name("path"))
        .unwrap()
        .attribute("transform")
        .unwrap()
        .trim_start_matches("matrix(")
        .split_whitespace()
        .nth(4)
        .unwrap()
        .parse()
        .unwrap();
    let hyphens: Vec<(f32, f32)> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric-hyphen"))
        .map(|n| {
            (
                n.attribute("x1").unwrap().parse().unwrap(),
                n.attribute("x2").unwrap().parse().unwrap(),
            )
        })
        .collect();
    assert!(!hyphens.is_empty(), "the begun word has no hyphen");
    for (x1, x2) in hyphens {
        assert!(
            x2 <= left || x1 >= left + advance,
            "hyphen {x1:.1}..{x2:.1} crosses \"for\" at {left:.1}..{:.1}",
            left + advance
        );
    }
}

#[test]
fn a_staccato_above_a_chord_stays_at_its_note_under_an_analysis_label() {
    // Kozeluch, Sonata op. 30 no. 2, bar 130 (v62 print holdout): the lower
    // staff's down-stem chords reach above the staff and carry staccatos, and an
    // analysis label sits over the same beat. The label kept its line and the dots
    // were pushed up over it, so the text came between each dot and its chord.
    let chord = |label: &str| {
        format!(
            r#"<harmony print-frame="no" placement="above"><root><root-step text="">C</root-step></root><kind text="{label}">none</kind><staff>2</staff></harmony><note><pitch><step>B</step><alter>-1</alter><octave>3</octave></pitch><duration>1</duration><voice>2</voice><type>quarter</type><stem>down</stem><staff>2</staff><notations><articulations><staccato/></articulations></notations></note><note><chord/><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>2</voice><type>quarter</type><stem>down</stem><staff>2</staff></note>"#
        )
    };
    let upper = r#"<note><pitch><step>A</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><stem>up</stem><staff>1</staff></note>"#;
    let bar = format!(
        "{}<backup><duration>3</duration></backup><note><rest/><duration>1</duration><voice>2</voice><type>quarter</type><staff>2</staff></note>{}{}",
        upper.repeat(3),
        chord("viio43"),
        chord("viio6")
    );
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>3</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes>{bar}</measure><measure number="2">{bar}</measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lines: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse().unwrap())
        .collect();
    let space = (lines[0] - lines[1]).abs();
    let mut checked = 0;
    for mark in doc
        .descendants()
        .filter(|n| n.attribute("data-print-articulation") == Some("true"))
    {
        let address = mark.attribute("data-print-note-addr").unwrap();
        let note = doc
            .descendants()
            .find(|n| n.attribute("data-note-addr") == Some(address))
            .unwrap();
        let head_top = note
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-notehead"))
            .map(|n| n.attribute("cy").unwrap().parse::<f32>().unwrap())
            .fold(f32::INFINITY, f32::min);
        let dot: f32 = mark
            .descendants()
            .find(|n| n.has_tag_name("circle"))
            .unwrap()
            .attribute("cy")
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            head_top - dot < 2.0 * space,
            "the staccato of {address} sits {:.2} spaces over its chord",
            (head_top - dot) / space
        );
        checked += 1;
    }
    assert_eq!(checked, 4);
}

#[test]
fn a_pair_under_a_one_note_octave_line_keeps_its_stems() {
    // Mozart, K. 457/i, bars 177-181 (v62 print holdout): each beamed pair puts an
    // 8vb line over its first note only, so both notes show the same written pitch
    // while their authored stems point up and down. The kneed beam between them ran
    // through the noteheads with no stems at all, and each one-note octave line drew
    // its dashes back through its own "8vb" label.
    let pair = r#"<note><rest/><duration>1</duration><voice>1</voice><type>eighth</type></note><direction placement="above"><direction-type><octave-shift type="up" size="8" number="1"/></direction-type></direction><note><pitch><step>A</step><alter>-1</alter><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>up</stem><beam number="1">begin</beam></note><direction placement="above"><direction-type><octave-shift type="stop" size="8" number="1"/></direction-type></direction><note><pitch><step>A</step><alter>-1</alter><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>down</stem><beam number="1">end</beam></note>"#;
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><key><fifths>-3</fifths></key><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{}</measure></part></score-partwise>"#,
        pair.repeat(2)
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lines: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse().unwrap())
        .collect();
    let space = (lines[0] - lines[1]).abs();
    let number =
        |n: roxmltree::Node, name: &str| -> f32 { n.attribute(name).unwrap().parse().unwrap() };
    let stems: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-stem"))
        .map(|n| (number(n, "y2") - number(n, "y1")).abs())
        .collect();
    assert_eq!(stems.len(), 4);
    for stem in stems {
        assert!(
            stem > 2.5 * space,
            "a beamed stem is {:.2} spaces long",
            stem / space
        );
    }
    for line in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-ottava"))
        .flat_map(|n| {
            n.descendants()
                .filter(|c| c.has_tag_name("line"))
                .collect::<Vec<_>>()
        })
    {
        assert!(
            number(line, "x2") > number(line, "x1"),
            "an octave line runs backwards"
        );
    }
}

/// The first page of a measured print of `xml`, with its staff line heights (top to
/// bottom, per staff) and staff space.
fn engraved_page(xml: &str) -> (String, Vec<Vec<f32>>, f32) {
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let page = output.pages[0].clone();
    let doc = roxmltree::Document::parse(&page).unwrap();
    let staves: Vec<Vec<f32>> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff"))
        .map(|staff| {
            let mut lines: Vec<f32> = staff
                .descendants()
                .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
                .map(|n| n.attribute("y1").unwrap().parse().unwrap())
                .collect();
            lines.sort_by(f32::total_cmp);
            lines
        })
        .collect();
    let space = staves[0][1] - staves[0][0];
    (page, staves, space)
}

/// The origin (x, baseline) of an outlined text, with the translations around it.
fn outlined_text_origin(label: roxmltree::Node<'_, '_>) -> (f32, f32) {
    let path = label
        .descendants()
        .find(|n| n.has_tag_name("path"))
        .unwrap();
    let values: Vec<f32> = path
        .attribute("transform")
        .unwrap()
        .trim_start_matches("matrix(")
        .trim_end_matches(')')
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    let (mut x, mut baseline) = (values[4], values[5]);
    for ancestor in label.ancestors().skip(1) {
        if let Some(value) = ancestor
            .attribute("transform")
            .and_then(|s| s.strip_prefix("translate("))
            .and_then(|s| s.strip_suffix(')'))
        {
            let coordinates: Vec<f32> = value
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|s| !s.is_empty())
                .map(|s| s.parse().unwrap())
                .collect();
            if coordinates.len() == 2 {
                x += coordinates[0];
                baseline += coordinates[1];
            }
        }
    }
    (x, baseline)
}

/// The numbers of an SVG path's data, in order.
fn path_numbers(d: &str) -> Vec<f32> {
    d.split(|c: char| c == ',' || c.is_whitespace() || c.is_ascii_alphabetic())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap())
        .collect()
}

#[test]
fn a_slur_set_over_a_high_melody_near_its_start_keeps_a_bounded_bow() {
    // Schumann, "Bittendes Kind" (v64 print holdout), bar 11: a slur from an inner voice
    // of the upper staff to the bass is set above, with the melody climbing high just
    // after its start. Clearing those notes with a quadratic from its low start lifted
    // the bow twenty spaces toward the page edge.
    let (page, _, space) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>2</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>F</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>16th</type><stem>up</stem><staff>1</staff><beam number="1">begin</beam><beam number="2">begin</beam><notations><slur type="start" placement="above" number="1"/></notations></note><note><pitch><step>C</step><octave>7</octave></pitch><duration>1</duration><voice>1</voice><type>16th</type><stem>up</stem><staff>1</staff><beam number="1">continue</beam><beam number="2">continue</beam></note><note><pitch><step>A</step><octave>6</octave></pitch><duration>1</duration><voice>1</voice><type>16th</type><stem>up</stem><staff>1</staff><beam number="1">continue</beam><beam number="2">continue</beam></note><note><pitch><step>F</step><octave>6</octave></pitch><duration>1</duration><voice>1</voice><type>16th</type><stem>up</stem><staff>1</staff><beam number="1">end</beam><beam number="2">end</beam></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>4</duration><voice>1</voice><type>quarter</type><stem>up</stem><staff>1</staff></note><backup><duration>8</duration></backup><note><pitch><step>D</step><octave>3</octave></pitch><duration>8</duration><voice>5</voice><type>half</type><staff>2</staff></note></measure><measure number="2"><note><pitch><step>E</step><octave>4</octave></pitch><duration>8</duration><voice>1</voice><type>half</type><staff>1</staff></note><backup><duration>8</duration></backup><note><pitch><step>D</step><octave>3</octave></pitch><duration>8</duration><voice>5</voice><type>half</type><staff>2</staff></note></measure><measure number="3"><note><pitch><step>D</step><octave>4</octave></pitch><duration>8</duration><voice>1</voice><type>half</type><staff>1</staff></note><backup><duration>8</duration></backup><note><pitch><step>C</step><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>quarter</type><stem>up</stem><staff>2</staff><notations><slur type="stop" number="1"/></notations></note><note><pitch><step>B</step><octave>2</octave></pitch><duration>4</duration><voice>5</voice><type>quarter</type><staff>2</staff></note></measure></part></score-partwise>"#,
    );
    let doc = roxmltree::Document::parse(&page).unwrap();
    let slurs: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-slur"))
        .collect();
    assert_eq!(slurs.len(), 1);
    let numbers = path_numbers(slurs[0].attribute("d").unwrap());
    let apex = ((numbers[1] + numbers[5]) / 2.0 - numbers[3]).abs() / 2.0;
    assert!(
        apex <= 6.5 * space,
        "the slur bows {:.1} spaces from its ends",
        apex / space
    );
}

#[test]
fn a_word_beside_a_pedal_sign_keeps_a_word_gap() {
    // Medtner, op. 35 no. 3 (v64 print holdout), bar 65: "tenuto" and a pedal line start
    // together under the bass. The word was set flush against "Ped." and read as
    // "tenutoPed.".
    let (page, _, space) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>2</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>half</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>C</step><octave>3</octave></pitch><duration>2</duration><voice>5</voice><type>quarter</type><staff>2</staff></note><direction placement="below"><direction-type><words font-style="italic">tenuto</words></direction-type><staff>2</staff></direction><direction placement="below"><direction-type><pedal type="start" line="yes"/></direction-type><staff>2</staff></direction><note><pitch><step>E</step><octave>3</octave></pitch><duration>2</duration><voice>5</voice><type>quarter</type><staff>2</staff></note></measure><measure number="2"><note><pitch><step>D</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>half</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>G</step><octave>2</octave></pitch><duration>4</duration><voice>5</voice><type>half</type><staff>2</staff></note><direction placement="below"><direction-type><pedal type="stop" line="yes"/></direction-type><staff>2</staff></direction></measure></part></score-partwise>"#,
    );
    let doc = roxmltree::Document::parse(&page).unwrap();
    let text = |name: &str| {
        let node = doc
            .descendants()
            .find(|n| n.attribute("data-text") == Some(name))
            .unwrap();
        let (x, y) = outlined_text_origin(node);
        let advance: f32 = node
            .attribute("data-text-advance")
            .unwrap()
            .parse()
            .unwrap();
        (x, x + advance, y)
    };
    let (word_left, word_right, word_y) = text("tenuto");
    let (pedal_left, pedal_right, pedal_y) = text("Ped.");
    if (word_y - pedal_y).abs() < 1.5 * space {
        let gap = (pedal_left - word_right).max(word_left - pedal_right);
        assert!(
            gap >= 0.4 * space,
            "\"tenuto\" and \"Ped.\" stand {:.2} spaces apart on one line",
            gap / space
        );
    }
}

#[test]
fn rests_of_two_voices_at_one_beat_stand_apart() {
    // Tchaikovsky, op. 62 no. 4 (v63 print holdout): both voices of the piano's lower
    // staff end each bar with an eighth rest; the two were drawn at one height, side by
    // side, and read as one blotted rest.
    let (page, _, space) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>3</beats><beat-type>8</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>C</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>eighth</type><stem>up</stem></note><note><pitch><step>D</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>eighth</type><stem>up</stem></note><note><rest/><duration>2</duration><voice>1</voice><type>eighth</type></note><backup><duration>6</duration></backup><note><pitch><step>A</step><octave>3</octave></pitch><duration>2</duration><voice>2</voice><type>eighth</type><stem>down</stem></note><note><pitch><step>G</step><octave>3</octave></pitch><duration>2</duration><voice>2</voice><type>eighth</type><stem>down</stem></note><note><rest/><duration>2</duration><voice>2</voice><type>eighth</type></note></measure></part></score-partwise>"#,
    );
    let doc = roxmltree::Document::parse(&page).unwrap();
    let heights: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-rest"))
        .map(|rest| {
            let path = rest.descendants().find(|n| n.has_tag_name("path")).unwrap();
            path_numbers(path.attribute("d").unwrap())[1]
        })
        .collect();
    assert_eq!(heights.len(), 2);
    assert!(
        (heights[0] - heights[1]).abs() >= 2.0 * space,
        "the voices' rests stand {:.2} spaces apart",
        (heights[0] - heights[1]).abs() / space
    );
}

#[test]
fn pedal_signs_written_for_the_upper_staff_print_under_the_lowest() {
    // Ferrari, "Lontan dagli occhi" (v63 print holdout), writes its "Ped." and "*"
    // signs below the piano's right hand. Between the staves they drifted off their
    // beats among both hands' notes, some escaping under the bass.
    let (page, staves, _) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>3</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><direction placement="below"><direction-type><pedal type="start" line="no" sign="yes"/></direction-type><staff>1</staff></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><note><pitch><step>G</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><direction placement="below"><direction-type><pedal type="stop" line="no" sign="yes"/></direction-type><staff>1</staff></direction><backup><duration>6</duration></backup><note><pitch><step>C</step><octave>3</octave></pitch><duration>6</duration><voice>5</voice><type>half</type><dot/><staff>2</staff></note></measure><measure number="2"><direction placement="below"><direction-type><pedal type="start" line="no" sign="yes"/></direction-type><staff>1</staff></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><note><pitch><step>G</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><direction placement="below"><direction-type><pedal type="stop" line="no" sign="yes"/></direction-type><staff>1</staff></direction><backup><duration>6</duration></backup><note><pitch><step>C</step><octave>3</octave></pitch><duration>6</duration><voice>5</voice><type>half</type><dot/><staff>2</staff></note></measure></part></score-partwise>"#,
    );
    let doc = roxmltree::Document::parse(&page).unwrap();
    let bottom = *staves[1].last().unwrap();
    let signs: Vec<_> = doc
        .descendants()
        .filter(|n| matches!(n.attribute("data-text"), Some("Ped." | "*" | "* Ped.")))
        .collect();
    // The release at the barline and the next press are one pedal change.
    assert_eq!(signs.len(), 3);
    for sign in signs {
        let (_, baseline) = outlined_text_origin(sign);
        assert!(
            baseline > bottom,
            "a pedal sign sits at {baseline}, above the bass staff's bottom line {bottom}"
        );
    }
}

#[test]
fn a_word_nudged_up_without_a_placement_stays_over_its_staff() {
    // Grieg, op. 12 no. 2 (v63 print holdout): "Allegro moderato", written for the
    // upper staff without a placement and nudged up from it, was set under the bass.
    let (page, staves, _) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>3</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><direction><direction-type><words relative-y="30">Allegro moderato</words></direction-type><staff>1</staff></direction><note><pitch><step>C</step><octave>5</octave></pitch><duration>6</duration><voice>1</voice><type>half</type><dot/><staff>1</staff></note><backup><duration>6</duration></backup><note><pitch><step>C</step><octave>3</octave></pitch><duration>6</duration><voice>5</voice><type>half</type><dot/><staff>2</staff></note></measure></part></score-partwise>"#,
    );
    let doc = roxmltree::Document::parse(&page).unwrap();
    let word = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("Allegro moderato"))
        .unwrap();
    let (_, baseline) = outlined_text_origin(word);
    assert!(
        baseline < staves[0][0],
        "the tempo word's baseline {baseline} is not over the top line {}",
        staves[0][0]
    );
}

#[test]
fn a_hairpin_into_a_chord_set_beside_another_voice_reaches_its_end() {
    // Faisst, "Viel tausend Blümlein" (v63 print holdout), bar 25: a crescendo over
    // the half-bar chord stops with the bar, but the other voice's chord, set beside
    // it for their second, ended the hairpin at once as a tick.
    let (page, _, space) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>E</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><stem>up</stem></note><note><pitch><step>D</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><stem>up</stem></note><direction placement="below"><direction-type><wedge type="crescendo" number="1"/></direction-type></direction><note><pitch><step>B</step><octave>4</octave></pitch><duration>4</duration><voice>1</voice><type>half</type><stem>up</stem></note><note><chord/><pitch><step>D</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>half</type><stem>up</stem></note><direction placement="below"><direction-type><wedge type="stop" number="1"/></direction-type></direction><backup><duration>8</duration></backup><note><pitch><step>A</step><octave>4</octave></pitch><duration>4</duration><voice>2</voice><type>half</type><stem>down</stem></note><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>2</voice><type>half</type><stem>down</stem></note></measure></part></score-partwise>"#,
    );
    let doc = roxmltree::Document::parse(&page).unwrap();
    let hairpin = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-hairpin"))
        .unwrap();
    let numbers = path_numbers(hairpin.attribute("d").unwrap());
    let length = (numbers[2] - numbers[0]).abs();
    assert!(
        length > 3.0 * space,
        "the hairpin is {:.2} spaces long",
        length / space
    );
}

#[test]
fn a_lower_voice_trill_keeps_to_its_staff_in_a_narrow_gap() {
    // Bach, French Suite no. 1, Gigue, bar 2 (v63 print holdout): the lower voice's
    // trill, with no room between the staves, was set under the bass staff.
    let (page, staves, _) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>3</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>G</step><octave>4</octave></pitch><duration>6</duration><voice>1</voice><type>half</type><dot/><stem>up</stem><staff>1</staff></note><backup><duration>6</duration></backup><note><pitch><step>C</step><octave>4</octave></pitch><duration>6</duration><voice>2</voice><type>half</type><dot/><stem>down</stem><staff>1</staff><notations><ornaments><trill-mark placement="below"/></ornaments></notations></note><backup><duration>6</duration></backup><note><pitch><step>C</step><octave>4</octave></pitch><duration>6</duration><voice>5</voice><type>half</type><dot/><stem>up</stem><staff>2</staff></note></measure></part></score-partwise>"#,
    );
    let doc = roxmltree::Document::parse(&page).unwrap();
    let trill = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-articulation acorde-trill"))
        .unwrap();
    let baseline = trill
        .attribute("data-baseline")
        .unwrap()
        .parse::<f32>()
        .unwrap()
        + translated_y(trill);
    assert!(
        baseline > *staves[0].last().unwrap() && baseline < staves[1][0],
        "the trill's baseline {baseline} is not between the staves {:?}",
        staves
    );
}

#[test]
fn a_pedal_line_timed_by_hidden_pedal_events_is_drawn() {
    // Grieg, op. 12 no. 2 (v63 print holdout): a drawn pedal line's stop is also
    // imported as a hidden timed pedal; that hidden event suppressed the line, and the
    // closing "Ped.___" was lost.
    let (page, _, _) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>3</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><rest/><duration>3</duration><voice>1</voice><type>half</type><staff>1</staff></note><backup><duration>3</duration></backup><direction placement="below"><direction-type><pedal type="start" line="yes"/></direction-type><staff>2</staff></direction><note><pitch><step>A</step><octave>2</octave></pitch><duration>3</duration><voice>5</voice><type>half</type><dot/><staff>2</staff></note></measure><measure number="2"><note><rest/><duration>3</duration><voice>1</voice><type>half</type><staff>1</staff></note><backup><duration>3</duration></backup><note><pitch><step>A</step><octave>1</octave></pitch><duration>1</duration><voice>5</voice><type>quarter</type><staff>2</staff></note><note><rest/><duration>1</duration><voice>5</voice><type>quarter</type><staff>2</staff></note><note><rest/><duration>1</duration><voice>5</voice><type>quarter</type><staff>2</staff></note><direction placement="below"><direction-type><pedal type="stop" line="yes"/></direction-type><staff>2</staff></direction></measure></part></score-partwise>"#,
    );
    assert!(page.contains(r#"class="acorde-pedal""#));
}

#[test]
fn a_pedal_line_with_its_sign_hidden_draws_no_ped() {
    // Warlock, "Whenas the rye reach to the chin" (v96 print holdout): pedal lines
    // written with sign="no" mark a passage, as brackets; each was printed with a
    // "Ped." the source hides.
    let (page, _, _) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>3</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><rest/><duration>3</duration><voice>1</voice><type>half</type><staff>1</staff></note><backup><duration>3</duration></backup><direction placement="below"><direction-type><pedal type="start" line="yes" sign="no"/></direction-type><staff>2</staff></direction><note><pitch><step>A</step><octave>2</octave></pitch><duration>3</duration><voice>5</voice><type>half</type><dot/><staff>2</staff></note></measure><measure number="2"><note><rest/><duration>3</duration><voice>1</voice><type>half</type><staff>1</staff></note><backup><duration>3</duration></backup><note><pitch><step>A</step><octave>1</octave></pitch><duration>1</duration><voice>5</voice><type>quarter</type><staff>2</staff></note><note><rest/><duration>1</duration><voice>5</voice><type>quarter</type><staff>2</staff></note><note><rest/><duration>1</duration><voice>5</voice><type>quarter</type><staff>2</staff></note><direction placement="below"><direction-type><pedal type="stop" line="yes"/></direction-type><staff>2</staff></direction></measure></part></score-partwise>"#,
    );
    assert!(page.contains(r#"class="acorde-pedal" data-sign="false""#));
    assert!(!page.contains("Ped."));
}

#[test]
fn a_pedal_sign_stays_at_its_beat_beside_a_beam() {
    // Hensel, "Nachtwanderer" (v98 print holdout), bar 13: a beam under the bass
    // staff closed the first "Ped." lane, and it was carried two beats on, past
    // the release, to stack under the next press: "* Ped. Ped." for
    // "Ped. * Ped. *".
    let (page, _, _) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>8</divisions><key><fifths>-1</fifths></key><time><beats>9</beats><beat-type>8</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><rest/><duration>36</duration><voice>1</voice><staff>1</staff></note><backup><duration>36</duration></backup><direction placement="below"><direction-type><pedal type="start" line="no" sign="yes"/></direction-type><staff>2</staff></direction><note><pitch><step>B</step><alter>-1</alter><octave>2</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff><beam number="1">begin</beam></note><note><pitch><step>F</step><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff><beam number="1">continue</beam></note><note><chord/><pitch><step>B</step><alter>-1</alter><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><note><chord/><pitch><step>D</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><note><pitch><step>F</step><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff><beam number="1">end</beam></note><note><chord/><pitch><step>B</step><alter>-1</alter><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><note><chord/><pitch><step>D</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><note><pitch><step>F</step><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff><beam number="1">begin</beam></note><note><chord/><pitch><step>B</step><alter>-1</alter><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><note><chord/><pitch><step>D</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><note><pitch><step>F</step><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff><beam number="1">continue</beam></note><note><chord/><pitch><step>B</step><alter>-1</alter><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><note><chord/><pitch><step>D</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><direction placement="below"><direction-type><pedal type="stop" line="no" sign="yes"/></direction-type><staff>2</staff></direction><note><pitch><step>F</step><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff><beam number="1">end</beam></note><note><chord/><pitch><step>B</step><alter>-1</alter><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><note><chord/><pitch><step>D</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><direction placement="below"><direction-type><pedal type="start" line="no" sign="yes"/></direction-type><staff>2</staff></direction><note><pitch><step>E</step><octave>2</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff><beam number="1">begin</beam></note><note><chord/><pitch><step>E</step><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><note><pitch><step>G</step><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff><beam number="1">continue</beam></note><note><chord/><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><note><chord/><pitch><step>G</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><note><pitch><step>G</step><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff><beam number="1">end</beam></note><note><chord/><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><note><chord/><pitch><step>G</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note><direction placement="below"><direction-type><pedal type="stop" line="no" sign="yes"/></direction-type><staff>2</staff></direction></measure></part></score-partwise>"#,
    );
    let doc = roxmltree::Document::parse(&page).unwrap();
    let mut signs: Vec<(f32, &str)> = doc
        .descendants()
        .filter_map(|n| {
            let text = n.attribute("data-text")?;
            matches!(text, "Ped." | "*").then(|| (outlined_text_origin(n).0, text))
        })
        .collect();
    signs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let order: Vec<&str> = signs.iter().map(|&(_, text)| text).collect();
    assert_eq!(order, ["Ped.", "*", "Ped.", "*"], "{signs:?}");
}

#[test]
fn a_gap_dynamic_at_a_cross_staff_stem_stays_in_the_gap() {
    // Schoenberg, op. 15 no. 9 (v99 print holdout), bar 20: a bass "p" written
    // above the lower staff at a sixteenth beamed from the treble down to the
    // bass. The stem spans the gap, so clearing it vertically set the "p" on
    // the treble note, and the reservation for it grew the gap between the
    // piano staves on every pass until the system filled a page.
    let (page, staves, space) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>3</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><rest/><duration>12</duration><voice>1</voice><staff>1</staff></note><backup><duration>12</duration></backup><note><rest/><duration>2</duration><voice>5</voice><type>eighth</type><staff>2</staff></note><direction placement="above"><direction-type><dynamics><p/></dynamics></direction-type><staff>2</staff></direction><note><pitch><step>B</step><alter>-1</alter><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">begin</beam><beam number="2">begin</beam></note><note><pitch><step>B</step><octave>3</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>2</staff><beam number="1">end</beam><beam number="2">end</beam></note><note><rest/><duration>8</duration><voice>5</voice><type>half</type><staff>2</staff></note></measure></part></score-partwise>"#,
    );
    let gap = staves[1][0] - staves[0][4];
    assert!(gap < 12.0 * space, "gap {gap} for space {space}");
    let doc = roxmltree::Document::parse(&page).unwrap();
    let dynamic = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-dynamic"))
        .unwrap();
    let edge =
        |name| dynamic.attribute(name).unwrap().parse::<f32>().unwrap() + translated_y(dynamic);
    // Between the staves: under the treble staff, over the bass staff.
    let (top, bottom) = (edge("data-print-top"), edge("data-print-bottom"));
    assert!(top > staves[0][4], "{top} {staves:?}");
    assert!(bottom < staves[1][0], "{bottom} {staves:?}");
}

#[test]
fn a_chord_label_at_the_system_start_clears_the_clef() {
    // Mozart, K. 533 (v65 print holdout), bar 81: a label on the bass staff's first
    // beat at a system start found no room between the staves, crowded by both hands'
    // stems, nor over the slurs above. Moved left to the system start, it was set on
    // the treble clef.
    let (page, _, space) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><key><fifths>-1</fifths></key><time><beats>2</beats><beat-type>2</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>D</step><octave>5</octave></pitch><duration>8</duration><tie type="start"/><voice>1</voice><type>whole</type><staff>1</staff><notations><tied type="start"/></notations></note><backup><duration>8</duration></backup><note><pitch><step>G</step><octave>3</octave></pitch><duration>8</duration><voice>5</voice><type>whole</type><staff>2</staff></note></measure><measure number="2"><print new-system="yes"/><note><pitch><step>D</step><octave>5</octave></pitch><duration>1</duration><tie type="stop"/><voice>1</voice><type>eighth</type><stem>down</stem><staff>1</staff><beam number="1">begin</beam><notations><tied type="stop"/><slur type="start" placement="above" number="1"/></notations></note><note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam></note><note><pitch><step>D</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam></note><note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>down</stem><staff>1</staff><beam number="1">end</beam><notations><slur type="stop" number="1"/></notations></note><note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>1</staff><beam number="1">begin</beam><notations><slur type="start" placement="below" number="1"/></notations></note><note><pitch><step>F</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>1</staff><beam number="1">continue</beam></note><note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>1</staff><beam number="1">continue</beam></note><note><pitch><step>B</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>1</staff><beam number="1">end</beam><notations><slur type="stop" number="1"/></notations></note><backup><duration>8</duration></backup><harmony print-frame="no"><root><root-step text="">C</root-step></root><kind text="V(64)">none</kind></harmony><note><pitch><step>E</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>half</type><stem>up</stem><staff>2</staff></note><harmony print-frame="no"><root><root-step text="">C</root-step></root><kind text="V">none</kind></harmony><note><pitch><step>D</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>half</type><stem>up</stem><staff>2</staff></note><backup><duration>8</duration></backup><note><pitch><step>G</step><octave>3</octave></pitch><duration>8</duration><voice>6</voice><type>whole</type><staff>2</staff></note></measure></part></score-partwise>"#,
    );
    let doc = roxmltree::Document::parse(&page).unwrap();
    let numbers = |d: &str| -> Vec<f32> {
        d.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter(|v| !v.is_empty())
            .map(|v| v.parse().unwrap())
            .collect()
    };
    // Every staff's opening clef and key signature.
    let mut boxes = Vec::new();
    for sign in doc.descendants().filter(|n| {
        n.attribute("class").is_some_and(|c| {
            c == "acorde-key-sig" || (c.starts_with("acorde-clef ") && n.has_tag_name("g"))
        })
    }) {
        for path in sign.descendants().filter(|n| n.has_tag_name("path")) {
            // The drawn frame: the sum of the translations around the path.
            let (dx, dy) = path
                .ancestors()
                .filter_map(|n| {
                    let inner = n
                        .attribute("transform")?
                        .strip_prefix("translate(")?
                        .strip_suffix(')')?;
                    let v = numbers(inner);
                    (v.len() == 2).then(|| (v[0], v[1]))
                })
                .fold((0.0, 0.0), |(x, y), (a, b)| (x + a, y + b));
            let points = numbers(path.attribute("d").unwrap());
            let xs = points.iter().step_by(2).map(|x| x + dx);
            let ys: Vec<f32> = points.iter().skip(1).step_by(2).map(|y| y + dy).collect();
            let (top, bottom) = (
                ys.iter().copied().fold(f32::MAX, f32::min),
                ys.iter().copied().fold(f32::MIN, f32::max),
            );
            let (left, right) = xs.fold((f32::MAX, f32::MIN), |(l, r), x| (l.min(x), r.max(x)));
            boxes.push((left, right, top, bottom));
        }
    }
    assert!(!boxes.is_empty());
    let labels: Vec<_> = doc
        .descendants()
        .filter(|n| matches!(n.attribute("data-text"), Some("V(64)")))
        .collect();
    assert!(!labels.is_empty());
    for node in labels {
        let text = node.attribute("data-text").unwrap();
        let (x, baseline) = outlined_text_origin(node);
        let advance: f32 = node
            .attribute("data-text-advance")
            .unwrap()
            .parse()
            .unwrap();
        let (left, right, top) = (x, x + advance, baseline - 1.5 * space);
        for &(l, r, t, b) in &boxes {
            assert!(
                right <= l || left >= r || baseline <= t || top >= b,
                "{text} at {left}..{right}, {top}..{baseline} lies on a sign at {l}..{r}, {t}..{b}"
            );
        }
    }
}

#[test]
fn lines_close_up_slightly_when_that_saves_a_page() {
    // Chaminade, "Colette" (v66 print holdout): the last five bars overran one
    // system by about one per cent, so the song took a sixth page against
    // Verovio's five. A line may close up a little below its measured minimums
    // when that alone saves a page.
    let words = ["a", "grands", "i", "bois", "tout", "par", "son", "des"];
    let steps = ["C", "D", "E", "F", "G", "A", "B"];
    let bars: String = (0..9)
        .map(|bar| {
            let attributes = if bar == 0 {
                r#"<attributes><divisions>2</divisions><time><beats>4</beats><beat-type>4</beat-type></time><staves>3</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef><clef number="3"><sign>G</sign><line>2</line></clef></attributes>"#
            } else {
                ""
            };
            let notes: String = (0..8)
                .map(|i| {
                    let word = words[(bar * 8 + i) % words.len()];
                    let step = steps[(bar + i) % steps.len()];
                    format!(
                        r#"<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><staff>1</staff><lyric number="1"><syllabic>single</syllabic><text>{word}</text></lyric><lyric number="2"><syllabic>single</syllabic><text>{word}</text></lyric></note>"#
                    )
                })
                .collect();
            format!(
                r#"<measure number="{}">{attributes}{notes}<backup><duration>8</duration></backup><note><pitch><step>C</step><octave>2</octave></pitch><duration>8</duration><voice>5</voice><type>whole</type><staff>2</staff></note><backup><duration>8</duration></backup><note><pitch><step>C</step><octave>6</octave></pitch><duration>8</duration><voice>9</voice><type>whole</type><staff>3</staff></note></measure>"#,
                bar + 1
            )
        })
        .collect();
    let score = acorde_io::parse_musicxml(&format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{bars}</part></score-partwise>"#
    ))
    .unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert_eq!(output.pages.len(), 1);
}

#[test]
fn a_word_below_a_sung_staff_stays_out_of_the_lyric_lines() {
    // Chaminade, "L'absente" (v67 print holdout): "a tempo" and "cresc.", written
    // below the voice, were set in a gap between two syllables of the first verse.
    let note = |step: &str, duration: u32, kind: &str, first: &str, second: &str| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>{duration}</duration><voice>1</voice><type>{kind}</type><lyric number="1"><syllabic>single</syllabic><text>{first}</text></lyric><lyric number="2"><syllabic>single</syllabic><text>{second}</text></lyric></note>"#
        )
    };
    let mut voice = String::new();
    let mut piano = String::new();
    for bar in 0..4 {
        let attributes = if bar == 0 {
            r#"<attributes><divisions>2</divisions><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"#
        } else {
            r#"<print new-system="yes"/>"#
        };
        voice.push_str(&format!(
            r#"<measure number="{}">{attributes}<direction placement="below"><direction-type><words>a tempo</words></direction-type></direction>{}{}{}</measure>"#,
            bar + 1,
            note("B", 2, "quarter", "dant", "care"),
            note("A", 1, "eighth", "si", "less"),
            note("B", 1, "eighth", "pres", "to"),
        ));
        piano.push_str(&format!(
            r#"<measure number="{}">{attributes}<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><voice>1</voice><type>half</type></note></measure>"#,
            bar + 1
        ));
    }
    let (page, _, _) = engraved_page(&format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part><score-part id="P2"><part-name></part-name></score-part></part-list><part id="P1">{voice}</part><part id="P2">{piano}</part></score-partwise>"#
    ));
    let doc = roxmltree::Document::parse(&page).unwrap();
    let lyrics: Vec<f32> = doc
        .descendants()
        .filter(|n| {
            n.attribute("class")
                .is_some_and(|class| class.contains("acorde-lyric"))
                && n.attribute("data-text").is_some()
        })
        .map(outlined_text_baseline)
        .collect();
    assert!(!lyrics.is_empty(), "no lyrics found");
    let words: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("data-text") == Some("a tempo"))
        .map(|word| outlined_text_origin(word).1)
        .collect();
    assert_eq!(words.len(), 4);
    for baseline in words {
        // The lyric lines of the word's own system lie within a few lines of it.
        let lowest = lyrics
            .iter()
            .copied()
            .filter(|lyric| (lyric - baseline).abs() < 60.0)
            .fold(f32::MIN, f32::max);
        assert!(
            baseline > lowest + 5.0,
            "\"a tempo\" at {baseline} sits in the lyric lines (lowest at {lowest})"
        );
    }
}

/// The ink box (left, right, top, bottom) a measured-print group records, moved
/// by the translations around it.
fn print_box(node: roxmltree::Node<'_, '_>) -> (f32, f32, f32, f32) {
    let value = |name: &str| node.attribute(name).unwrap().parse::<f32>().unwrap();
    let (dx, dy) = (translated_x(node), translated_y(node));
    (
        value("data-print-left") + dx,
        value("data-print-right") + dx,
        value("data-print-top") + dy,
        value("data-print-bottom") + dy,
    )
}

fn boxes_overlap(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    a.0 < b.1 && b.0 < a.1 && a.2 < b.3 && b.2 < a.3
}

#[test]
fn a_fermata_in_a_tuplet_stands_clear_of_its_digit() {
    // Liszt, Sonetto 123 (v68 print holdout), bar 14: a fermata over the middle
    // note of a beamed triplet, stems up, was set on the "3" over the beam.
    let note = |step: &str, fermata: bool| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>{}</octave></pitch><duration>2</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><stem>up</stem>{}<notations>{}{}</notations></note>"#,
            if step == "B" { 5 } else { 6 },
            match step {
                "C" => "<beam number=\"1\">begin</beam>",
                "B" => "<beam number=\"1\">end</beam>",
                _ => "<beam number=\"1\">continue</beam>",
            },
            match step {
                "C" => r#"<tuplet type="start" bracket="no"/>"#,
                "B" => r#"<tuplet type="stop"/>"#,
                _ => "",
            },
            if fermata { "<fermata/>" } else { "" },
        )
    };
    let bars: String = (0..2)
        .map(|bar| {
            format!(
                r#"<measure number="{}">{}{}{}{}<note><rest/><duration>6</duration><voice>1</voice><type>half</type></note></measure>"#,
                bar + 1,
                if bar == 0 {
                    r#"<attributes><divisions>3</divisions><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"#
                } else {
                    ""
                },
                note("C", false),
                note("D", true),
                note("B", false),
            )
        })
        .collect();
    let (page, _, _) = engraved_page(&format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{bars}</part></score-partwise>"#
    ));
    let doc = roxmltree::Document::parse(&page).unwrap();
    let digits: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("data-print-tuplet") == Some("true"))
        .map(print_box)
        .collect();
    let fermatas: Vec<_> = doc
        .descendants()
        .filter(|n| {
            n.attribute("data-print-articulation") == Some("true")
                && n.descendants().any(|c| {
                    c.attribute("class")
                        .is_some_and(|c| c.contains("acorde-fermata"))
                })
        })
        .map(print_box)
        .collect();
    assert_eq!((digits.len(), fermatas.len()), (2, 2));
    for fermata in &fermatas {
        for digit in &digits {
            assert!(
                !boxes_overlap(*fermata, *digit),
                "fermata {fermata:?} is set on the tuplet digit {digit:?}"
            );
        }
    }
}

#[test]
fn an_ottava_clears_a_tuplet_digit_lifted_over_a_slur() {
    // Medtner, op. 35 no. 4 (v68 print holdout), bar 75: the "3" of a triplet
    // under a slur moved above the slur, onto the "8va" set over the beams.
    let note = |step: &str, octave: u8, beam: &str, extra: &str| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>2</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><stem>up</stem><beam number="1">{beam}</beam><notations>{extra}</notations></note>"#
        )
    };
    let group = |first: &str, last: &str| {
        [
            note(
                "E",
                5,
                "begin",
                &format!(r#"<tuplet type="start" bracket="no"/>{first}"#),
            ),
            note("G", 5, "continue", ""),
            note("C", 6, "end", &format!(r#"<tuplet type="stop"/>{last}"#)),
        ]
        .concat()
    };
    let bar = format!(
        r#"<measure number="1"><attributes><divisions>3</divisions><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><direction placement="above"><direction-type><octave-shift type="down" size="8"/></direction-type></direction>{}{}<direction placement="above"><direction-type><octave-shift type="stop" size="8"/></direction-type></direction></measure>"#,
        group(r#"<slur type="start" placement="above"/>"#, ""),
        group(r#"<slur type="stop"/>"#, ""),
    );
    let (page, _, _) = engraved_page(&format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{bar}</part></score-partwise>"#
    ));
    let doc = roxmltree::Document::parse(&page).unwrap();
    let digits: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("data-print-tuplet") == Some("true"))
        .map(print_box)
        .collect();
    assert_eq!(digits.len(), 2);
    let label = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("8va"))
        .map(outlined_text_box)
        .expect("no ottava label");
    let line = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-ottava"))
        .flat_map(|n| n.descendants())
        .find(|n| n.has_tag_name("line"))
        .map(|n| {
            let value = |name: &str| n.attribute(name).unwrap().parse::<f32>().unwrap();
            let (dx, dy) = (translated_x(n), translated_y(n));
            (
                value("x1").min(value("x2")) + dx,
                value("x1").max(value("x2")) + dx,
                value("y1") + dy - 0.2,
                value("y1") + dy + 0.2,
            )
        })
        .expect("no ottava line");
    for digit in &digits {
        for mark in [label, line] {
            assert!(
                !boxes_overlap(mark, *digit),
                "the ottava {mark:?} runs through the tuplet digit {digit:?}"
            );
        }
    }
}

#[test]
fn an_ottava_below_continuing_on_the_next_system_stays_off_the_staff_below() {
    // Medtner, op. 35 no. 4 (v68 print holdout), bars 115-116: an "8vb" under the
    // middle staff, continuing on the next system, was drawn through the staff
    // below, and its continuation ran through that staff's key signature.
    let bar = |number: usize| {
        format!(
            r#"<measure number="{number}">{}{}<note><rest/><duration>1</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><note><pitch><step>B</step><octave>1</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><note><pitch><step>B</step><octave>1</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><note><pitch><step>B</step><octave>1</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><staff>1</staff></note>{}<backup><duration>4</duration></backup><note><pitch><step>C</step><octave>1</octave></pitch><duration>4</duration><voice>2</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><rest/><duration>4</duration><voice>5</voice><type>whole</type><staff>2</staff></note></measure>"#,
            if number == 1 {
                r#"<attributes><divisions>1</divisions><key><fifths>4</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>F</sign><line>4</line></clef><clef number="2"><sign>G</sign><line>2</line></clef></attributes>"#
            } else {
                r#"<print new-system="yes"/>"#
            },
            match number {
                1 =>
                    r#"<direction placement="below"><direction-type><octave-shift type="up" size="8" default-y="-121.90"/></direction-type><staff>1</staff></direction>"#,
                _ => "",
            },
            match number {
                2 =>
                    r#"<direction placement="below"><direction-type><octave-shift type="stop" size="8"/></direction-type><staff>1</staff></direction>"#,
                _ => "",
            },
        )
    };
    let (page, staves, space) = engraved_page(&format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{}{}{}</part></score-partwise>"#,
        bar(1),
        bar(2),
        bar(3),
    ));
    let doc = roxmltree::Document::parse(&page).unwrap();
    // Each system's lower staff top, by system.
    let lower_tops: Vec<f32> = staves.iter().skip(1).step_by(2).map(|s| s[0]).collect();
    assert!(lower_tops.len() >= 2, "expected two systems");
    let mut marks: Vec<(f32, f32, f32, f32)> = Vec::new();
    for mark in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-ottava"))
    {
        for line in mark.descendants().filter(|n| n.has_tag_name("line")) {
            let value = |name: &str| line.attribute(name).unwrap().parse::<f32>().unwrap();
            let (dx, dy) = (translated_x(line), translated_y(line));
            marks.push((
                value("x1").min(value("x2")) + dx,
                value("x1").max(value("x2")) + dx,
                value("y1") + dy - 0.2,
                value("y1") + dy + 0.2,
            ));
        }
        for label in mark
            .descendants()
            .filter(|n| n.attribute("data-text") == Some("8vb"))
        {
            marks.push(outlined_text_box(label));
        }
    }
    assert!(marks.len() >= 3, "label, line and continuation: {marks:?}");
    let sharps: Vec<(f32, f32, f32, f32)> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-key-sig"))
        .flat_map(|n| n.descendants())
        .filter(|n| n.has_tag_name("path"))
        .map(|path| {
            let values = path_numbers(path.attribute("d").unwrap());
            let (dx, dy) = (translated_x(path), translated_y(path));
            let xs = values.iter().step_by(2);
            let ys = values.iter().skip(1).step_by(2);
            (
                xs.clone().copied().fold(f32::INFINITY, f32::min) + dx,
                xs.copied().fold(f32::NEG_INFINITY, f32::max) + dx,
                ys.clone().copied().fold(f32::INFINITY, f32::min) + dy,
                ys.copied().fold(f32::NEG_INFINITY, f32::max) + dy,
            )
        })
        .collect();
    assert!(!sharps.is_empty());
    for mark in &marks {
        let below = lower_tops
            .iter()
            .copied()
            .filter(|top| *top > mark.3 - 4.0 * space)
            .fold(f32::INFINITY, f32::min);
        assert!(
            mark.3 < below,
            "the ottava {mark:?} reaches into the staff below (top {below})"
        );
        for sharp in &sharps {
            assert!(
                !boxes_overlap(*mark, *sharp),
                "the ottava {mark:?} runs through the key signature {sharp:?}"
            );
        }
    }
}

#[test]
fn verses_are_spaced_by_their_own_syllables_not_each_others() {
    // Synthetic reduction of the v69 holdout finding (Arne, "Rule, Britannia!",
    // six verses under one melody): the widest syllable after a note was paired
    // with the widest syllable at that note, though they belonged to different
    // verses and never met, and the song took a fourth page.
    let verse_two = |text: &str| -> acorde_core::VerseLyric {
        serde_json::from_value(serde_json::json!({
            "verse":2,"lyric":{"text":text,"syllabic":"single","extend":false}
        }))
        .unwrap()
    };
    let width = |crossing: bool| {
        let mut score = vocal_score("Wonderful", 1);
        for (index, note) in score.parts[0].staves[0].measures[0].voices[0]
            .iter_mut()
            .enumerate()
        {
            // Verse 1 alternates a long and a short syllable and verse 2 the
            // other way round, so each verse line sets long beside short.
            if crossing {
                let (one, two) = if index % 2 == 0 {
                    ("Wonderful", "la")
                } else {
                    ("la", "Wonderful")
                };
                note.lyric.as_mut().unwrap().text = one.into();
                note.additional_lyrics.push(verse_two(two));
            }
        }
        engrave_print_pages(&score, &PrintConfig::default(), FONT)
            .unwrap()
            .measurements
            .measures[0]
            .minimum_mm
    };
    // Pairing across verses set every neighbour as two long syllables, as wide as
    // one verse of long syllables only.
    let (crossing, long) = (width(true), width(false));
    assert!(
        crossing < long * 0.85,
        "crossing verses need {crossing} mm against {long} mm for long syllables only"
    );
}

#[test]
fn a_direction_wider_than_its_bar_runs_on_over_the_next_bars() {
    // Synthetic reduction of the v69 holdout finding (Arne, "Rule, Britannia!"):
    // "Chorus to be sung after each verse" over the chorus's first bar widened
    // that bar to the text's width rather than running on over the next bars.
    let mut score = vocal_score("song", 5);
    score.parts[0].staves[0].measures[1].texts.push(
        serde_json::from_value(serde_json::json!({
            "style":"Expression", "text":"Chorus to be sung after each verse", "placement":"above"
        }))
        .unwrap(),
    );
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let measures = &output.measurements.measures;
    assert!(
        measures[1].minimum_mm < measures[2].minimum_mm * 1.2,
        "the bar under the words is {} mm against {} mm",
        measures[1].minimum_mm,
        measures[2].minimum_mm
    );
}

/// One 4/4 bar of four sung quarters (voice 1), with an optional voice 2 that
/// holds only hidden rests around one cue sixteenth on the last sixteenth of
/// beat two, carrying a verse 1 syllable unless the text is empty.
fn cue_syllable_score(cue: Option<&str>) -> Score {
    let sung = |text: &str| {
        format!(
            r#"<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>quarter</type><stem>up</stem><lyric number="1"><syllabic>single</syllabic><text>{text}</text></lyric></note>"#
        )
    };
    let hidden = |duration: u32| {
        format!(
            r#"<note print-object="no"><rest/><duration>{duration}</duration><voice>2</voice></note>"#
        )
    };
    let mut body = ["Schatz", "ist", "Jäger", "min"].map(sung).concat();
    if let Some(text) = cue {
        body += r#"<backup><duration>16</duration></backup>"#;
        body += &hidden(7);
        let lyric = if text.is_empty() {
            String::new()
        } else {
            format!(r#"<lyric number="1"><syllabic>single</syllabic><text>{text}</text></lyric>"#)
        };
        body += &format!(
            r#"<note><cue/><pitch><step>A</step><octave>4</octave></pitch><duration>1</duration><voice>2</voice><type>16th</type><stem>down</stem>{lyric}</note>"#
        );
        body += &hidden(8);
    }
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{body}</measure></part></score-partwise>"#
    );
    acorde_io::parse_musicxml(&xml).unwrap()
}

#[test]
fn a_cue_note_syllable_stays_on_its_verse_line_clear_of_the_next_syllable() {
    // Synthetic reduction of the v70 holdout finding (Greger, "Min Schatz is en
    // Jäger"): a second voice of hidden rests and cue notes sang "un" just before
    // the first voice's next syllable of the same verse. The bar was spaced for
    // each voice's syllables alone, so "un" met that syllable and was set below
    // the last verse, deepening the system.
    let output = engrave_print_pages(
        &cue_syllable_score(Some("un")),
        &PrintConfig::default(),
        FONT,
    )
    .unwrap();
    let svg = output.pages.concat();
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let text = |label: &str| {
        let node = doc
            .descendants()
            .find(|n| n.attribute("data-text") == Some(label))
            .unwrap_or_else(|| panic!("{label} is drawn"));
        let advance: f32 = node
            .attribute("data-text-advance")
            .unwrap()
            .parse()
            .unwrap();
        let matrix = node
            .children()
            .find_map(|n| n.attribute("transform"))
            .unwrap();
        let numbers: Vec<f32> = matrix
            .trim_start_matches("matrix(")
            .trim_end_matches(')')
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        (numbers[4], numbers[4] + advance, numbers[5])
    };
    let (cue, next) = (text("un"), text("Jäger"));
    assert!(
        (cue.2 - next.2).abs() < 0.01,
        "\"un\" is set at {} under a verse line at {}",
        cue.2,
        next.2
    );
    assert!(
        cue.1 < next.0,
        "\"un\" {cue:?} runs into \"Jäger\" {next:?}"
    );
}

#[test]
fn a_voice_of_hidden_rests_does_not_push_the_sung_voice_aside() {
    // In the same song, the hidden rest standing in for the cue voice on the
    // downbeat counted as a note beside the sung one, so the sung note was set
    // aside to clear it and its bar grew. The cue sixteenth's own column still
    // takes some room.
    let width = |cue| {
        engrave_print_pages(&cue_syllable_score(cue), &PrintConfig::default(), FONT)
            .unwrap()
            .measurements
            .measures[0]
            .minimum_mm
    };
    let (with_cue, without) = (width(Some("")), width(None));
    assert!(
        with_cue < without + 3.0,
        "the bar with a cue voice needs {with_cue} mm against {without} mm"
    );
}

#[test]
fn an_analysis_label_clears_a_rest_raised_over_the_staff() {
    // Synthetic reduction of the v71 holdout finding (Grieg, Lyric Pieces op. 57
    // no. 2): the lower staff's Roman-numeral labels left the gap, held by a
    // diminuendo, for the space over the upper staff, where the upper voice's
    // quarter rest stood raised over the staff. Drawn rests were no obstacle to
    // text, so a label was set on the rest.
    let label = |text: &str| {
        format!(
            r#"<harmony print-frame="no"><root><root-step text="">C</root-step></root><kind text="{text}">none</kind><staff>2</staff></harmony>"#
        )
    };
    let note = |pitch: &str, duration: u32, voice: u32, kind: &str, staff: u32, chord: bool| {
        let (step, octave) = pitch.split_at(1);
        let chord = if chord { "<chord/>" } else { "" };
        format!(
            r#"<note>{chord}<pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>{duration}</duration><voice>{voice}</voice><type>{kind}</type><staff>{staff}</staff></note>"#
        )
    };
    let rest = |duration: u32, voice: u32, kind: &str| {
        format!(
            r#"<note><rest/><duration>{duration}</duration><voice>{voice}</voice><type>{kind}</type><staff>1</staff></note>"#
        )
    };
    let wedge = |kind: &str| {
        format!(
            r#"<direction placement="below"><direction-type><wedge type="{kind}"/></direction-type><staff>1</staff></direction>"#
        )
    };
    let chords = (0..4)
        .map(|_| {
            rest(1, 1, "eighth")
                + &note("A3", 1, 1, "eighth", 1, false)
                + &note("C4", 1, 1, "eighth", 1, true)
                + &note("E4", 1, 1, "eighth", 1, true)
        })
        .collect::<String>();
    let fading = format!("{}{chords}{}", wedge("diminuendo"), wedge("stop"));
    let back = "<backup><duration>8</duration></backup>";
    let attributes = r#"<attributes><divisions>2</divisions><time><beats>2</beats><beat-type>2</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes>"#;
    let first = format!(
        r#"<measure number="1">{attributes}{fading}{back}{}{}{}{}</measure>"#,
        label("V/V[#vii%43/V/V"),
        note("A2", 4, 5, "half", 2, false),
        label("V7(11b9)/V]"),
        note("F3", 4, 5, "half", 2, false),
    );
    let second = format!(
        r#"<measure number="2">{fading}{back}{}{}{}{}</measure>"#,
        label("V7(11b9)/V]"),
        note("F3", 4, 5, "half", 2, false),
        label("I/V|PAC}"),
        note("E3", 4, 5, "half", 2, false),
    );
    let third = format!(
        r#"<measure number="3">{}{}{}{}{}{back}{}{}{}{}{}{back}{}{}</measure>"#,
        rest(2, 1, "quarter"),
        note("D4", 1, 1, "eighth", 1, false),
        note("E4", 1, 1, "eighth", 1, false),
        note("F4", 2, 1, "quarter", 1, false),
        note("D4", 2, 1, "quarter", 1, false),
        rest(1, 2, "eighth"),
        note("A3", 2, 2, "quarter", 1, false),
        note("A3", 2, 2, "quarter", 1, false),
        note("A3", 2, 2, "quarter", 1, false),
        note("A3", 1, 2, "eighth", 1, false),
        label("V[ii7{"),
        note("E2", 8, 5, "whole", 2, false),
    );
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{first}{second}{third}</part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let mut checked = 0;
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        let rests: Vec<(f32, f32, f32, f32)> = doc
            .descendants()
            .filter(|n| {
                n.attribute("class") == Some("acorde-rest")
                    && n.attribute("data-voice") == Some("0")
            })
            .map(|rest| {
                let (dx, dy) = (translated_x(rest), translated_y(rest));
                let values: Vec<f32> = rest
                    .descendants()
                    .filter_map(|n| n.attribute("d"))
                    .flat_map(|d| {
                        d.split(|c: char| c == ',' || c.is_whitespace() || c.is_ascii_alphabetic())
                            .filter_map(|v| v.parse::<f32>().ok())
                            .collect::<Vec<_>>()
                    })
                    .collect();
                values.as_chunks::<2>().0.iter().fold(
                    (
                        f32::INFINITY,
                        f32::NEG_INFINITY,
                        f32::INFINITY,
                        f32::NEG_INFINITY,
                    ),
                    |(l, r, t, b), p| {
                        (
                            l.min(p[0] + dx),
                            r.max(p[0] + dx),
                            t.min(p[1] + dy),
                            b.max(p[1] + dy),
                        )
                    },
                )
            })
            .collect();
        for label in doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-chord-symbol"))
        {
            let (left, right, top, bottom) = outlined_text_box(label);
            for &(l, r, t, b) in &rests {
                if left < r && right > l {
                    checked += 1;
                    assert!(
                        bottom < t || top > b,
                        "the label at {left}-{right}, {top}-{bottom} is set on the rest at {l}-{r}, {t}-{b}"
                    );
                }
            }
        }
    }
    assert!(checked > 0, "no label stands over a raised rest");
}

#[test]
fn an_extender_ending_at_a_rest_stops_before_a_wide_next_word() {
    // Synthetic reduction of the v72 holdout finding (a French song, "e, ___
    // L'ombre"): a melisma ended at a rest, so its extender ran to just before
    // the rest, but the next word, centred on the short note after the rest,
    // reached back past the rest and the extender ran into it.
    let sung = |pitch: &str, kind: &str, duration: u32, lyric: &str| {
        let (step, octave) = pitch.split_at(1);
        format!(
            r#"<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>{duration}</duration><voice>1</voice><type>{kind}</type>{lyric}</note>"#
        )
    };
    let word = |text: &str, extend: bool| {
        let extend = if extend { "<extend/>" } else { "" };
        format!(
            r#"<lyric number="1"><syllabic>single</syllabic><text>{text}</text>{extend}</lyric>"#
        )
    };
    let mut bars = String::new();
    for number in 1..=4 {
        let attributes = if number == 1 {
            r#"<attributes><divisions>2</divisions><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"#
        } else {
            ""
        };
        bars += &format!(
            r#"<measure number="{number}">{attributes}{}{}<note><rest/><duration>1</duration><voice>1</voice><type>eighth</type></note>{}{}</measure>"#,
            sung("D5", "quarter", 2, &word("e,", true)),
            sung("D5", "eighth", 1, ""),
            sung("D5", "eighth", 1, &word("L'ombreuse", false)),
            sung("D5", "quarter", 2, &word("chè", false)),
        );
    }
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{bars}</part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let mut checked = 0;
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        let words: Vec<_> = doc
            .descendants()
            .filter(|n| n.attribute("data-text") == Some("L'ombreuse"))
            .map(outlined_text_box)
            .collect();
        for line in doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-lyric-extender"))
        {
            let value = |name: &str| -> f32 { line.attribute(name).unwrap().parse().unwrap() };
            let (x1, x2) = (
                value("x1") + translated_x(line),
                value("x2") + translated_x(line),
            );
            let y = value("y1") + translated_y(line);
            for &(left, right, top, bottom) in &words {
                if x1 < right && y > top - 2.0 && y < bottom + 2.0 {
                    checked += 1;
                    assert!(
                        x2 < left,
                        "the extender {x1}-{x2} at {y} runs into the word at {left}-{right}"
                    );
                }
            }
        }
    }
    assert!(checked > 0, "no extender stands before the wide word");
}

#[test]
fn long_tempo_words_around_a_metronome_mark_print_once() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>2</beats><beat-type>8</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><direction placement="above"><direction-type><words font-weight="bold">Andante (</words></direction-type><direction-type><metronome parentheses="no"><beat-unit>eighth</beat-unit><per-minute>104</per-minute></metronome></direction-type><direction-type><words font-weight="bold">)</words><words font-style="italic">very gently and tranquilly, but not dragging</words></direction-type><sound tempo="52"/></direction><note><rest measure="yes"/><duration>4</duration><voice>1</voice></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let texts: Vec<String> = output
        .pages
        .iter()
        .flat_map(|page| {
            let doc = roxmltree::Document::parse(page).unwrap();
            doc.descendants()
                .filter_map(|n| n.attribute("data-text").map(str::to_owned))
                .collect::<Vec<_>>()
        })
        .collect();
    let printed = texts.iter().filter(|t| t.contains("dragging")).count();
    assert_eq!(printed, 1, "tempo words printed {printed} times: {texts:?}");
    assert!(
        texts.iter().all(|t| !t.contains("( )")),
        "the words lost their metronome mark: {texts:?}"
    );
}

#[test]
fn repeated_tempo_words_print_their_metronome_mark_once() {
    let words = |tempo: u32| {
        format!(
            r#"<direction placement="above"><direction-type><words font-weight="bold">Modéré</words></direction-type><sound tempo="{tempo}"/></direction>"#
        )
    };
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{}{}<direction placement="above"><direction-type><metronome parentheses="no"><beat-unit>quarter</beat-unit><per-minute>80</per-minute></metronome></direction-type><sound tempo="80"/></direction><note><rest measure="yes"/><duration>2</duration><voice>1</voice></note></measure></part></score-partwise>"#,
        words(58),
        words(80)
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let marks = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-metronome"))
        .count();
    assert_eq!(marks, 1, "the one metronome mark printed {marks} times");
}

#[test]
fn cross_staff_tie_does_not_widen_the_gap_it_spans() {
    let xml = |tie: bool| {
        let (start, stop) = if tie {
            (r#"<tie type="start"/>"#, r#"<tie type="stop"/>"#)
        } else {
            ("", "")
        };
        let (tied_start, tied_stop) = if tie {
            (
                r#"<notations><tied type="start"/></notations>"#,
                r#"<notations><tied type="stop"/></notations>"#,
            )
        } else {
            ("", "")
        };
        let eighth = |step: &str, octave: u8, extra: &str, notations: &str| {
            format!(
                r#"<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>2</duration>{extra}<voice>1</voice><type>eighth</type><staff>2</staff>{notations}</note>"#
            )
        };
        format!(
            r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><rest/><duration>8</duration><voice>1</voice><type>half</type><staff>1</staff></note>{}{}{}{}<note><pitch><step>D</step><octave>4</octave></pitch><duration>8</duration>{stop}<voice>1</voice><type>half</type><staff>1</staff>{tied_stop}</note><backup><duration>16</duration></backup><note><pitch><step>D</step><octave>2</octave></pitch><duration>16</duration><voice>5</voice><type>whole</type><staff>2</staff></note></measure></part></score-partwise>"#,
            eighth("F", 3, "", ""),
            eighth("A", 3, "", ""),
            eighth("C", 4, "", ""),
            eighth("D", 4, start, tied_start),
        )
    };
    let gap = |tie: bool| -> f32 {
        let score = acorde_io::parse_musicxml(&xml(tie)).unwrap();
        let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
        let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
        if tie {
            assert!(
                doc.descendants()
                    .any(|n| n.attribute("class") == Some("acorde-tie")),
                "the cross-staff tie is not drawn"
            );
        }
        let tops: Vec<f32> = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff"))
            .map(|staff| {
                staff
                    .descendants()
                    .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
                    .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap())
                    .fold(f32::INFINITY, f32::min)
            })
            .collect();
        tops[1] - tops[0]
    };
    let (plain, tied) = (gap(false), gap(true));
    assert!(
        tied <= plain + 0.5,
        "the tie widened the staff gap from {plain} to {tied}"
    );
}

#[test]
fn cross_staff_notes_read_the_target_staffs_new_clef() {
    // The lower staff turns to bass clef in bar 2; the upper staff's voice crosses
    // to it there, so B3, E3 and D3 sit just above and inside the bass staff.
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>3</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>G</sign><line>2</line></clef></attributes><note><rest/><duration>12</duration><voice>1</voice><staff>1</staff></note><backup><duration>12</duration></backup><note><rest/><duration>12</duration><voice>5</voice><staff>2</staff></note></measure><measure number="2"><note><rest/><duration>12</duration><voice>1</voice><staff>1</staff></note><backup><duration>12</duration></backup><note><pitch><step>G</step><octave>5</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">begin</beam><beam number="2">begin</beam></note><note><pitch><step>E</step><octave>5</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam><beam number="2">continue</beam></note><note><pitch><step>D</step><octave>5</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam><beam number="2">end</beam></note><note><pitch><step>A</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam><beam number="2">begin</beam></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam><beam number="2">continue</beam></note><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam><beam number="2">end</beam></note><attributes><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>B</step><octave>3</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>up</stem><staff>2</staff><beam number="1">continue</beam><beam number="2">begin</beam></note><note><pitch><step>E</step><octave>3</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>up</stem><staff>2</staff><beam number="1">continue</beam><beam number="2">continue</beam></note><note><pitch><step>D</step><octave>3</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>up</stem><staff>2</staff><beam number="1">end</beam><beam number="2">end</beam></note><note><rest/><duration>3</duration><voice>5</voice><staff>2</staff></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lower: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff"))
        .nth(1)
        .unwrap()
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap() + translated_y(n))
        .collect();
    let (top, bottom) = (
        lower.iter().copied().fold(f32::INFINITY, f32::min),
        lower.iter().copied().fold(f32::NEG_INFINITY, f32::max),
    );
    let space = (bottom - top) / 4.0;
    let head = |index: usize| -> f32 {
        let note = doc
            .descendants()
            .find(|n| n.attribute("data-note-addr") == Some(&format!("0:0:1:1:{index}")))
            .unwrap();
        let head = note
            .descendants()
            .find(|n| n.attribute("class") == Some("acorde-notehead"))
            .unwrap();
        head.attribute("cy").unwrap().parse::<f32>().unwrap() + translated_y(head)
    };
    for (index, expected) in [
        (6, top - 0.5 * space),
        (7, top + 1.5 * space),
        (8, top + 2.0 * space),
    ] {
        let y = head(index);
        assert!(
            (y - expected).abs() < 0.3 * space,
            "note {index} drawn at {y}, expected {expected} on the bass staff {top}-{bottom}"
        );
    }
}

#[test]
fn cross_staff_notes_after_a_mid_bar_clef_read_it_and_follow_it() {
    // The lower staff holds a dotted quarter of its own in treble clef, then turns to bass
    // clef at beat 1.5, where the upper staff's voice crosses to it: B3 sits just above the
    // bass staff, and the small clef stands before it.
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>3</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>G</sign><line>2</line></clef></attributes><note><rest/><duration>12</duration><voice>1</voice><staff>1</staff></note><backup><duration>12</duration></backup><note><rest/><duration>12</duration><voice>5</voice><staff>2</staff></note></measure><measure number="2"><note><rest/><duration>12</duration><voice>1</voice><staff>1</staff></note><backup><duration>12</duration></backup><note><pitch><step>G</step><octave>4</octave></pitch><duration>6</duration><voice>2</voice><type>quarter</type><dot/><stem>down</stem><staff>2</staff></note><forward><duration>6</duration><voice>2</voice><staff>2</staff></forward><backup><duration>12</duration></backup><note><pitch><step>G</step><octave>5</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">begin</beam><beam number="2">begin</beam></note><note><pitch><step>E</step><octave>5</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam><beam number="2">continue</beam></note><note><pitch><step>D</step><octave>5</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam><beam number="2">end</beam></note><note><pitch><step>A</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam><beam number="2">begin</beam></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam><beam number="2">continue</beam></note><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam><beam number="2">end</beam></note><attributes><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>B</step><octave>3</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>up</stem><staff>2</staff><beam number="1">continue</beam><beam number="2">begin</beam></note><note><pitch><step>E</step><octave>3</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>up</stem><staff>2</staff><beam number="1">continue</beam><beam number="2">continue</beam></note><note><pitch><step>D</step><octave>3</octave></pitch><duration>1</duration><voice>5</voice><type>16th</type><stem>up</stem><staff>2</staff><beam number="1">end</beam><beam number="2">end</beam></note><note><rest/><duration>3</duration><voice>5</voice><staff>2</staff></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lower: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff"))
        .nth(1)
        .unwrap()
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap() + translated_y(n))
        .collect();
    let top = lower.iter().copied().fold(f32::INFINITY, f32::min);
    let space = (lower.iter().copied().fold(f32::NEG_INFINITY, f32::max) - top) / 4.0;
    let note = doc
        .descendants()
        .find(|n| n.attribute("data-note-addr") == Some("0:0:1:1:6"))
        .unwrap();
    let head = note
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-notehead"))
        .unwrap();
    let y = head.attribute("cy").unwrap().parse::<f32>().unwrap() + translated_y(head);
    let x = head.attribute("cx").unwrap().parse::<f32>().unwrap() + translated_x(head);
    assert!(
        (y - (top - 0.5 * space)).abs() < 0.3 * space,
        "B3 drawn at {y}, the bass staff's top line is {top}"
    );
    let clef = doc
        .descendants()
        .find(|n| {
            n.attribute("class")
                .is_some_and(|c| c.contains("acorde-mid-clef"))
        })
        .unwrap();
    let clef_x: f32 = clef
        .attribute("transform")
        .unwrap()
        .trim_start_matches("translate(")
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        clef_x + translated_x(clef.parent().unwrap()) < x - space,
        "the mid-bar clef at {clef_x} does not stand before B3 at {x}"
    );
}

#[test]
fn a_short_slur_stays_on_its_notes_beside_dynamics() {
    // Mozart, K. 464/ii, violin 2, bar 1 (v80 print holdout): an "f" under the first note
    // and a "p" under the second pushed the slur joining them into an escape lane, and
    // it hung beneath the dynamics, detached from both notes.
    let xml = |dynamics: bool| {
        let dynamic = |mark: &str| {
            if dynamics {
                format!(
                    r#"<direction placement="below"><direction-type><dynamics><{mark}/></dynamics></direction-type></direction>"#
                )
            } else {
                String::new()
            }
        };
        format!(
            r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><key><fifths>3</fifths></key><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{}<note><pitch><step>A</step><octave>3</octave></pitch><duration>2</duration><voice>1</voice><type>half</type><stem>up</stem><notations><slur type="start" placement="below" number="1"/></notations></note>{}<note><pitch><step>C</step><alter>1</alter><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><stem>up</stem><notations><slur type="stop" number="1"/></notations></note></measure><measure number="2"><note><pitch><step>E</step><octave>4</octave></pitch><duration>3</duration><voice>1</voice><type>half</type><dot/></note></measure></part></score-partwise>"#,
            dynamic("f"),
            dynamic("p"),
        )
    };
    // The slur's start below the first notehead.
    let drop = |dynamics: bool| -> f32 {
        let score = acorde_io::parse_musicxml(&xml(dynamics)).unwrap();
        let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
        let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
        let head: f32 = doc
            .descendants()
            .find(|n| n.attribute("class") == Some("acorde-notehead"))
            .unwrap()
            .attribute("cy")
            .unwrap()
            .parse()
            .unwrap();
        let slur = doc
            .descendants()
            .find(|n| n.attribute("class") == Some("acorde-slur"))
            .expect("the slur is drawn");
        let numbers: Vec<f32> = slur
            .attribute("d")
            .unwrap()
            .split([' ', ','])
            .filter_map(|s| s.parse().ok())
            .collect();
        numbers[1] + translated_y(slur) - head
    };
    let (plain, marked) = (drop(false), drop(true));
    assert!(
        (marked - plain).abs() < 0.5,
        "the dynamics moved the slur's start from {plain} to {marked} below its note"
    );
}

#[test]
fn a_movement_title_clears_a_long_composer_credit_beside_a_lyricist() {
    // Kinkel, "Wunsch" (v80 print holdout): the lyricist's width was never measured, so
    // the header could not tell that the long composer credit reached the centre, and
    // the movement title was printed on the composer's baseline over it.
    let xml = r#"<score-partwise><work><work-title>6 Lieder, Op.7</work-title></work><movement-title>Wunsch</movement-title><identification><creator type="composer">Johanna Kinkel (originally published under the name J. Mathieux)</creator><creator type="lyricist">August Kopisch</creator></identification><part-list><score-part id="P1"><part-name>V</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let text_box = |class: &str| {
        outlined_text_box(
            doc.descendants()
                .find(|n| n.attribute("class") == Some(class))
                .unwrap(),
        )
    };
    let movement = text_box("acorde-print-movement-title");
    let composer = text_box("acorde-print-composer");
    let overlap_x = movement.0 < composer.1 && composer.0 < movement.1;
    let overlap_y = movement.2 < composer.3 && composer.2 < movement.3;
    assert!(
        !(overlap_x && overlap_y),
        "the movement title {movement:?} overprints the composer credit {composer:?}"
    );
}

#[test]
fn a_slur_passes_outside_the_staccato_dots_of_its_notes() {
    // Liszt, "Le mal du pays", bar 12: once slurs stopped escaping into lanes away
    // from all text, a slur over staccato chords must still clear their dots itself.
    let note = |step: &str, octave: u8, slur: &str| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><stem>up</stem><notations><articulations><staccato placement="below"/></articulations>{slur}</notations></note>"#
        )
    };
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{}{}{}{}</measure></part></score-partwise>"#,
        note(
            "G",
            4,
            r#"<slur type="start" placement="below" number="1"/>"#
        ),
        note("D", 4, ""),
        note("C", 4, ""),
        note("G", 4, r#"<slur type="stop" number="1"/>"#),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let slur = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-slur"))
        .expect("the slur is drawn");
    let v: Vec<f32> = slur
        .attribute("d")
        .unwrap()
        .split([' ', ','])
        .filter_map(|s| s.parse().ok())
        .collect();
    let dy = translated_y(slur);
    let (x0, y0, cy, x2, y2) = (v[0], v[1] + dy, v[3] + dy, v[4], v[5] + dy);
    let dots: Vec<(f32, f32)> = doc
        .descendants()
        .filter(|n| {
            n.attribute("class")
                .is_some_and(|c| c.contains("acorde-staccato"))
        })
        .map(|n| {
            let x: f32 = n.attribute("cx").unwrap().parse().unwrap();
            let y: f32 = n.attribute("cy").unwrap().parse().unwrap();
            let r: f32 = n.attribute("r").unwrap().parse().unwrap();
            (x, y + r + translated_y(n))
        })
        .collect();
    assert_eq!(dots.len(), 4, "every note keeps its staccato dot");
    for (x, bottom) in dots {
        let t = ((x - x0) / (x2 - x0)).clamp(0.0, 1.0);
        let curve = (1.0 - t).powi(2) * y0 + 2.0 * t * (1.0 - t) * cy + t * t * y2;
        assert!(
            curve > bottom,
            "the slur at {curve} crosses the staccato dot reaching {bottom} at x {x}"
        );
    }
}

#[test]
fn a_dynamic_between_piano_staves_stays_below_the_upper_staff() {
    // Beethoven, Sonata no. 1, finale, bar 1: a bass "p" written above its
    // staff, crowded in the gap under a resting treble staff by high notes and
    // an analysis label, was set over the treble staff beside the tempo word.
    // It stays in the gap, which opens for it.
    let high = r#"<note><pitch><step>A</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff></note>"#.repeat(8);
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><direction placement="above"><direction-type><words>Presto</words></direction-type><staff>1</staff></direction><note><rest/><duration>8</duration><voice>1</voice><staff>1</staff></note><backup><duration>8</duration></backup><direction placement="above"><direction-type><dynamics><p/></dynamics></direction-type><staff>2</staff></direction><harmony print-frame="no"><root><root-step text="">C</root-step></root><kind text="f.i{{">none</kind></harmony>{high}</measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let mut lines: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap() + translated_y(n))
        .collect();
    lines.sort_by(f32::total_cmp);
    lines.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    assert_eq!(lines.len(), 10, "{lines:?}");
    let dynamic = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-dynamic"))
        .expect("the dynamic is drawn");
    let top = dynamic
        .attribute("data-print-top")
        .unwrap()
        .parse::<f32>()
        .unwrap()
        + translated_y(dynamic);
    assert!(
        top > lines[4] && top < lines[5],
        "the dynamic top {top} is not between the staves {} and {}",
        lines[4],
        lines[5]
    );
}

#[test]
fn a_slur_continued_on_the_next_system_keeps_a_gentle_bow() {
    // Butterworth, "The lads in their hundreds", bar 7: a slur from a stem-up
    // note carried to the next system rose fourteen spaces over its notes,
    // because its own first stem tip lay a fraction of a space past its anchor.
    let note = |step: &str, octave: u8, extra: &str| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>2</duration><voice>1</voice><type>half</type><stem>up</stem>{extra}</note>"#
        )
    };
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{}{}</measure><measure number="2">{}{}</measure><measure number="3"><print new-system="yes"/>{}{}</measure><measure number="4">{}{}</measure></part></score-partwise>"#,
        note(
            "D",
            5,
            r#"<notations><slur type="start" placement="above" number="1"/></notations>"#
        ),
        note("A", 4, ""),
        note("G", 4, ""),
        note("A", 4, ""),
        note("G", 4, ""),
        note("A", 4, ""),
        note(
            "E",
            4,
            r#"<notations><slur type="stop" number="1"/></notations>"#
        ),
        note("A", 4, ""),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let slurs: Vec<Vec<f32>> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-slur"))
        .map(|n| {
            n.attribute("d")
                .unwrap()
                .split([' ', ','])
                .filter_map(|s| s.parse().ok())
                .collect()
        })
        .collect();
    assert_eq!(slurs.len(), 2, "one slur segment on each system");
    for v in slurs {
        let (y0, cy, y2) = (v[1], v[3], v[5]);
        let bow = ((y0 + y2) / 2.0 - cy).abs() / 2.0;
        assert!(bow < 3.0 * 7.2, "the slur segment bows {bow} past its ends");
    }
}

#[test]
fn a_staccato_under_a_low_note_stays_above_its_syllable() {
    // Mahler, "Gieng heut morgen übers Feld", bar 2: the staccato under a low
    // A collided with its syllable and was pushed beneath the lyric line, away
    // from its note. The lyric line moves down past it instead.
    let note = |step: &str, octave: u8, extra: &str, text: &str| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><stem>up</stem>{extra}<lyric number="1"><syllabic>single</syllabic><text>{text}</text></lyric></note>"#
        )
    };
    let staccato = "<notations><articulations><staccato/></articulations></notations>";
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><key><fifths>2</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{}{}{}{}</measure></part></score-partwise>"#,
        note("D", 4, staccato, "Gieng"),
        note("A", 3, staccato, "heut"),
        note("D", 4, staccato, "Mor"),
        note("E", 4, staccato, "gen"),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lyric_tops: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric"))
        .map(outlined_text_baseline)
        .collect();
    assert_eq!(lyric_tops.len(), 4, "{lyric_tops:?}");
    assert!(
        lyric_tops.iter().all(|t| (t - lyric_tops[0]).abs() < 0.01),
        "the syllables share one line: {lyric_tops:?}"
    );
    let lyric_tops: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric"))
        .map(|n| outlined_text_box(n).2)
        .collect();
    let marks: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("data-print-articulation") == Some("true"))
        .map(|n| {
            n.attribute("data-print-bottom")
                .unwrap()
                .parse::<f32>()
                .unwrap()
                + translated_y(n)
        })
        .collect();
    assert_eq!(marks.len(), 4, "{marks:?}");
    for bottom in marks {
        assert!(
            lyric_tops.iter().all(|&top| bottom < top),
            "a staccato reaching {bottom} lies in or under the lyric line at {lyric_tops:?}"
        );
    }
}

#[test]
fn two_verses_under_stems_sit_close_without_touching() {
    // Franz, "Und die Rosen, die prangen": each verse line was set a whole font
    // size below the stem tips and 2.9 spaces below the line above, so a
    // three-system page held two systems and the song took three pages where
    // Verovio took two. The words now start at their tallest letters and the
    // verses sit 2.5 spaces apart, still clear of the stems and of each other.
    let note = |verse1: &str, verse2: &str| {
        format!(
            r#"<note><pitch><step>B</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><stem>down</stem><lyric number="1"><syllabic>single</syllabic><text>{verse1}</text></lyric><lyric number="2"><syllabic>single</syllabic><text>{verse2}</text></lyric></note>"#
        )
    };
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{}{}{}{}</measure></part></score-partwise>"#,
        note("Und", "And"),
        note("die", "the"),
        note("Lust", "joy"),
        note("blüht", "grows"),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let space = 1.8 * 4.0;
    let boxes = |class: &str| -> Vec<(f32, f32, f32, f32)> {
        doc.descendants()
            .filter(|n| n.attribute("class") == Some(class))
            .map(outlined_text_box)
            .collect()
    };
    let baselines = |class: &str| -> Vec<f32> {
        doc.descendants()
            .filter(|n| n.attribute("class") == Some(class))
            .map(outlined_text_baseline)
            .collect()
    };
    let (first, second) = (baselines("acorde-lyric"), baselines("acorde-lyric-verse"));
    assert_eq!((first.len(), second.len()), (4, 4), "{first:?} {second:?}");
    let spacing = (second[0] - first[0]) / space;
    assert!(
        (spacing - 2.5).abs() < 0.05,
        "verse 2 sits {spacing} spaces below verse 1"
    );
    let stem_tips = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-stem"))
        .map(|n| {
            n.attribute("y1")
                .unwrap()
                .parse::<f32>()
                .unwrap()
                .max(n.attribute("y2").unwrap().parse::<f32>().unwrap())
                + translated_y(n)
        })
        .fold(f32::MIN, f32::max);
    let staff_bottom = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| n.attribute("y1").unwrap().parse::<f32>().unwrap() + translated_y(n))
        .fold(f32::MIN, f32::max);
    assert!(
        (first[0] - staff_bottom) / space < 4.0,
        "verse 1 sits {} spaces under the staff",
        (first[0] - staff_bottom) / space
    );
    let (upper, lower) = (boxes("acorde-lyric"), boxes("acorde-lyric-verse"));
    for (a, b) in upper.iter().zip(&lower) {
        assert!(
            a.2 > stem_tips,
            "{a:?} reaches the stem tips at {stem_tips}"
        );
        assert!(a.3 < b.2, "verse lines touch: {a:?} {b:?}");
    }
}

#[test]
fn an_unstopped_ending_closes_at_its_repeat_and_a_hidden_one_is_not_drawn() {
    // Grandval, "Les clochettes": a first ending with no stop ran over every
    // later system to the end of the song, and a second ending marked
    // print-object="no" was printed. The first closes at its repeat; the
    // second stays unprinted.
    let bar = |number: u32, extra: &str| {
        format!(
            r#"<measure number="{number}">{extra}<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type></note></measure>"#
        )
    };
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{}{}{}{}{}{}</part></score-partwise>"#,
        bar(
            1,
            r#"<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><barline location="left"><repeat direction="forward"/></barline>"#
        ),
        bar(2, r#"<barline location="left"><ending number="1" type="start">1.</ending></barline>"#),
        bar(3, ""),
        bar(4, "").replace(
            "</measure>",
            r#"<barline location="right"><bar-style>light-heavy</bar-style><repeat direction="backward"/></barline></measure>"#,
        ),
        bar(
            5,
            r#"<print new-system="yes"/><barline location="left"><ending number="2" type="start" print-object="no">2.</ending></barline>"#
        ),
        bar(6, ""),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let brackets = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-volta"))
        .count();
    let labels: Vec<String> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-volta-number"))
        .map(|n| {
            n.descendants()
                .filter_map(|c| c.text())
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .collect();
    assert_eq!(
        brackets, 1,
        "only the first ending is drawn, on its own system"
    );
    assert_eq!(labels.len(), 1, "{labels:?}");
    assert!(labels[0].starts_with("1."), "{labels:?}");
}

#[test]
fn breath_mark_is_a_comma_over_the_staff_after_its_note() {
    // Warlock, "My gostly fader": a breath mark was drawn as a thin stroke over
    // the notehead, slanting like a tick. It is a filled comma above the staff,
    // between its note and the next.
    let note = |breath: bool| {
        format!(
            r#"<note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type>{}</note>"#,
            if breath {
                "<notations><articulations><breath-mark>comma</breath-mark></articulations></notations>"
            } else {
                ""
            }
        )
    };
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{}{}{}{}</measure></part></score-partwise>"#,
        note(false),
        note(true),
        note(false),
        note(false),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let marks: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-articulation acorde-breath-mark"))
        .collect();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].attribute("fill"), Some("black"));
    let value =
        |n: roxmltree::Node<'_, '_>, a: &str| n.attribute(a).unwrap().parse::<f32>().unwrap();
    let points: Vec<(f32, f32)> = marks[0]
        .attribute("d")
        .unwrap()
        .split_whitespace()
        .filter_map(|token| token.split_once(','))
        .map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap()))
        .collect();
    let bounds = |axis: fn(&(f32, f32)) -> f32, shift: f32| {
        let values = || points.iter().map(axis);
        let low = values().fold(f32::MAX, f32::min);
        let high = values().fold(f32::MIN, f32::max);
        ((low + high) / 2.0 + shift, (high - low) / 2.0)
    };
    let (cx, r) = bounds(|p| p.0, translated_x(marks[0]));
    let (cy, half_height) = bounds(|p| p.1, translated_y(marks[0]));
    assert!(half_height > r, "a comma is taller than wide");
    let heads: Vec<(f32, f32)> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-notehead"))
        .map(|n| (value(n, "cx") + translated_x(n), value(n, "rx")))
        .collect();
    assert_eq!(heads.len(), 4);
    assert!(
        cx - r > heads[1].0 + heads[1].1 && cx + r < heads[2].0 - heads[2].1,
        "comma at {cx} is not between notes at {:?}",
        heads
    );
    let staff_top = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-staff-line"))
        .map(|n| value(n, "y1") + translated_y(n))
        .fold(f32::MAX, f32::min);
    assert!(
        cy + half_height < staff_top,
        "comma at {cy} is not over the staff top {staff_top}"
    );
}

#[test]
fn many_staff_score_leaves_out_empty_staves_after_its_first_system() {
    // Stanford, "Sailing at Dawn": solo, four choir staves and piano printed every
    // empty choir staff in every system and took 22 pages against Verovio's 15.
    // After the first system, which names every staff, a system of a score with
    // five or more staves leaves out the staves it has nothing for.
    let bar = |notes: bool| {
        if notes {
            r#"<note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note>"#.repeat(4)
        } else {
            r#"<note><rest measure="yes"/><duration>4</duration><voice>1</voice></note>"#.to_owned()
        }
    };
    let attributes = r#"<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"#;
    let mut part_list = String::new();
    let mut parts = String::new();
    for index in 1..=5 {
        part_list.push_str(&format!(
            r#"<score-part id="P{index}"><part-name>Part {index}</part-name></score-part>"#
        ));
        parts.push_str(&format!(r#"<part id="P{index}">"#));
        for measure in 1..=24 {
            let notes = index < 5 || measure == 1;
            parts.push_str(&format!(
                r#"<measure number="{measure}">{}{}</measure>"#,
                if measure == 1 { attributes } else { "" },
                bar(notes)
            ));
        }
        parts.push_str("</part>");
    }
    let xml =
        format!(r#"<score-partwise><part-list>{part_list}</part-list>{parts}</score-partwise>"#);
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let (mut staves, mut systems) = (0, 0);
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        staves += doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-staff"))
            .count();
        systems += doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-system-barline"))
            .count();
    }
    assert!(systems > 1, "{systems} systems");
    assert_eq!(
        staves,
        5 + 4 * (systems - 1),
        "{staves} staves in {systems} systems"
    );
}

/// A bar of Holmès's "Sérénade d'hiver" (v90 print holdout): sixteenths over a
/// bass that starts each bar in the bass clef, changes to the treble clef for two
/// rolled chords, and changes back at the barline, with the pedal changed on the
/// beat.
fn clef_changing_piano_bar(first: bool) -> String {
    let sixteenth = r#"<note><pitch><step>G</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>16th</type><staff>1</staff></note>"#;
    let chord = |arpeggio: bool, chord: bool, step: &str| {
        format!(
            r#"<note>{}<pitch><step>{step}</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>quarter</type><staff>2</staff>{}</note>"#,
            if chord { "<chord/>" } else { "" },
            if arpeggio {
                "<notations><arpeggiate/></notations>"
            } else {
                ""
            }
        )
    };
    let rolled = format!(
        "{}{}{}",
        chord(true, false, "C"),
        chord(true, true, "E"),
        chord(true, true, "G")
    );
    let pedal = |kind: &str| {
        format!(
            r#"<direction placement="below"><direction-type><pedal type="{kind}" line="no"/></direction-type><staff>2</staff></direction>"#
        )
    };
    format!(
        r#"<attributes>{}<clef number="2"><sign>F</sign><line>4</line></clef></attributes>{}{}<backup><duration>12</duration></backup>{}<note><pitch><step>G</step><octave>2</octave></pitch><duration>4</duration><voice>5</voice><type>quarter</type><staff>2</staff></note><attributes><clef number="2"><sign>G</sign><line>2</line></clef></attributes>{rolled}{rolled}"#,
        if first {
            r#"<divisions>4</divisions><key><fifths>0</fifths></key><time><beats>3</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef>"#
        } else {
            ""
        },
        sixteenth.repeat(12),
        "",
        if first {
            pedal("start")
        } else {
            format!("{}{}", pedal("stop"), pedal("start"))
        },
    )
}

fn clef_changing_piano_score(bars: usize) -> acorde_core::Score {
    let measures: String = (0..bars)
        .map(|i| {
            format!(
                r#"<measure number="{}">{}</measure>"#,
                i + 1,
                clef_changing_piano_bar(i == 0)
            )
        })
        .collect();
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1">{measures}</part></score-partwise>"#
    );
    acorde_io::parse_musicxml(&xml).unwrap()
}

#[test]
fn clef_change_at_a_barline_is_drawn_before_it_inside_a_system() {
    // Holmès, "Sérénade d'hiver" (v90): each bar reserved room for a courtesy clef
    // before its barline and drew the clef again after it, paying twice for one
    // clef in every bar; the song took six pages where Verovio sets five.
    let score = clef_changing_piano_score(12);
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let mut before_barline = 0;
    let mut after_barline = 0;
    for page in &output.pages {
        let doc = roxmltree::Document::parse(page).unwrap();
        for n in doc.descendants() {
            match n.attribute("class") {
                Some("acorde-clef-change acorde-courtesy-clef") => before_barline += 1,
                Some("acorde-clef-change") => after_barline += 1,
                _ => {}
            }
        }
    }
    assert_eq!(after_barline, 0, "no clef is drawn after a barline");
    assert_eq!(before_barline, 11, "each change back to the bass clef");
}

#[test]
fn mid_bar_clef_clears_the_rolled_chord_it_precedes() {
    // Holmès (v90): the small treble clef was set against the chord's noteheads,
    // over the wavy line of its roll.
    let score = clef_changing_piano_score(2);
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let numbers = |d: &str| -> Vec<f32> {
        d.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter(|s| !s.is_empty() && *s != "-")
            .map(|s| s.parse::<f32>().unwrap())
            .collect()
    };
    let arpeggios: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-arpeggio"))
        .map(|n| {
            numbers(n.attribute("d").unwrap())
                .iter()
                .step_by(2)
                .copied()
                .fold(f32::INFINITY, f32::min)
                + translated_x(n)
        })
        .collect();
    let clefs: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-clef-change acorde-mid-clef"))
        .map(|n| {
            let transform = n.attribute("transform").unwrap();
            let values = numbers(transform);
            let (x, scale) = (values[0], values[2]);
            let right = n
                .descendants()
                .filter_map(|p| p.attribute("d"))
                .flat_map(|d| numbers(d).into_iter().step_by(2).collect::<Vec<_>>())
                .fold(f32::NEG_INFINITY, f32::max);
            x + right * scale + translated_x(n) - x
        })
        .collect();
    assert_eq!(clefs.len(), 2);
    for clef_right in clefs {
        let next = arpeggios
            .iter()
            .copied()
            .filter(|&a| a > clef_right - 20.0)
            .fold(f32::INFINITY, f32::min);
        assert!(
            clef_right < next,
            "clef ends at {clef_right}, its chord's roll starts at {next} ({arpeggios:?})"
        );
    }
}

#[test]
fn pedal_change_on_one_beat_reads_as_one_sign() {
    // Holmès (v90), Fauré's "Green" (v87): a release and the next press on one
    // beat were stacked on two lines below the staff.
    let score = clef_changing_piano_score(2);
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let page = &output.pages[0];
    assert!(
        page.contains(r#"data-text="* Ped.""#),
        "a pedal change is one sign"
    );
}

#[test]
fn unison_of_a_second_voice_under_a_sung_note_shares_its_notehead() {
    // Lang, "Rausche, rausche, froher Bach!" (v91 print holdout): a second voice in
    // unison under the sung melody was set beside it, drawing each unison twice and
    // widening its bars, because the sung note carried words.
    let note = |voice: u8, stem: &str, lyric: &str| {
        format!(
            r#"<note><pitch><step>B</step><octave>4</octave></pitch><duration>1</duration><voice>{voice}</voice><type>16th</type><stem>{stem}</stem>{lyric}</note>"#
        )
    };
    let sung: String = ["nie", "der", "schwan", "ken"]
        .iter()
        .map(|word| {
            note(
                1,
                "up",
                &format!("<lyric><syllabic>single</syllabic><text>{word}</text></lyric>"),
            )
        })
        .collect();
    let under: String = (0..4).map(|_| note(2, "down", "")).collect();
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>1</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{sung}<backup><duration>4</duration></backup>{under}</measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let mut xs: Vec<f32> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-notehead"))
        .map(|n| n.attribute("cx").unwrap().parse::<f32>().unwrap() + translated_x(n))
        .collect();
    assert_eq!(xs.len(), 8);
    xs.sort_by(f32::total_cmp);
    for pair in xs.chunks(2) {
        assert!(
            (pair[0] - pair[1]).abs() < 0.01,
            "unison heads at {pair:?} stand apart ({xs:?})"
        );
    }
}

#[test]
fn lower_staff_tuplet_digit_keeps_out_of_the_lyric_line_above() {
    // A sung line over a piano triplet under a long slur: the slur lifts the
    // digit into the gap, where it once stood in the line of words ("dorman3").
    let sung = |step: &str, octave: u8, kind: &str, text: &str, syllabic: &str| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>{}</duration><voice>1</voice><type>{kind}</type><lyric number="1"><syllabic>{syllabic}</syllabic><text>{text}</text></lyric></note>"#,
            if kind == "quarter" { 6 } else { 3 }
        )
    };
    let voice_bar = [
        sung("C", 5, "quarter", "te", "single"),
        sung("C", 5, "eighth", "dor", "begin"),
        sung("B", 4, "eighth", "man", "middle"),
        sung("D", 5, "eighth", "tes", "middle"),
        sung("B", 4, "eighth", "ques", "end"),
        sung("B", 4, "quarter", "la", "single"),
    ]
    .concat();
    let triplet = |step: &str, kind: &str| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><notations>{kind}</notations></note>"#
        )
    };
    let piano_bar = format!(
        r#"<note><pitch><step>C</step><octave>5</octave></pitch><duration>6</duration><voice>1</voice><type>quarter</type><notations><slur type="start" placement="above"/></notations></note>{}{}{}<note><pitch><step>C</step><octave>5</octave></pitch><duration>12</duration><voice>1</voice><type>half</type><notations><slur type="stop"/></notations></note>"#,
        triplet(
            "A",
            r#"<tuplet type="start" bracket="no" placement="above"/>"#
        ),
        triplet("G", ""),
        triplet("A", r#"<tuplet type="stop"/>"#),
    );
    let attributes = r#"<attributes><divisions>6</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"#;
    let measures = |bar: &str| {
        (1..=4)
            .map(|n| {
                format!(
                    r#"<measure number="{n}">{}{bar}</measure>"#,
                    if n == 1 { attributes } else { "" }
                )
            })
            .collect::<String>()
    };
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Voice</part-name></score-part><score-part id="P2"><part-name>Piano</part-name></score-part></part-list><part id="P1">{}</part><part id="P2">{}</part></score-partwise>"#,
        measures(&voice_bar),
        measures(&piano_bar)
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let font = TextFont::new(FONT, 0).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let words: Vec<(f32, f32, f32, f32)> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-lyric"))
        .filter_map(|word| {
            let text = word.attribute("data-text")?;
            let size: f32 = word.attribute("data-font-size")?.parse().ok()?;
            let advance: f32 = word.attribute("data-text-advance")?.parse().ok()?;
            let transform = word
                .children()
                .find(|n| n.has_tag_name("path"))?
                .attribute("transform")?;
            let mut values = transform
                .trim_start_matches("matrix(")
                .trim_end_matches(')')
                .split_whitespace()
                .map(|v| v.parse::<f32>().unwrap());
            let (x, y) = (values.nth(4)?, values.next()?);
            let ink = font.measure(text, size).unwrap();
            Some((x, x + advance, y + ink.top_mm, y + ink.bottom_mm))
        })
        .collect();
    assert!(!words.is_empty());
    let mut checked = 0;
    for tuplet in doc
        .descendants()
        .filter(|n| n.attribute("data-print-tuplet") == Some("true"))
    {
        let number = |name| tuplet.attribute(name).unwrap().parse::<f32>().unwrap();
        let shift = tuplet
            .parent()
            .and_then(|p| p.attribute("data-print-tuplet-shift"))
            .map_or(0.0, |v| v.parse::<f32>().unwrap());
        let (left, right) = (number("data-print-left"), number("data-print-right"));
        let (top, bottom) = (
            number("data-print-top") + shift,
            number("data-print-bottom") + shift,
        );
        for &(l, r, t, b) in &words {
            let beside = left < r + 7.2 && right > l - 7.2;
            assert!(
                !beside || top > b || bottom < t,
                "digit {left}..{right} x {top}..{bottom} stands in the words {l}..{r} x {t}..{b}"
            );
        }
        checked += 1;
    }
    assert!(checked >= 4);
}

#[test]
fn a_first_syllable_reaches_back_under_an_inline_time_signature() {
    // Warlock, "Sweet Content" (v100 print holdout), changes meter in many sung
    // bars. Each bar paid for its new signature and then again for half its first
    // syllable, set wholly after it, and the song took a fifth page where Verovio
    // sets four. Below the staff the syllable may reach back under the signature.
    let (page, _, space) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>G</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><lyric><syllabic>single</syllabic><text>Art</text></lyric></note><note><rest/><duration>2</duration><voice>1</voice><type>quarter</type></note></measure><measure number="2"><attributes><time><beats>3</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>A</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><lyric><syllabic>single</syllabic><text>Wonderful</text></lyric></note><note><pitch><step>B</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><lyric><syllabic>single</syllabic><text>is</text></lyric></note><note><pitch><step>C</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><lyric><syllabic>single</syllabic><text>it</text></lyric></note></measure></part></score-partwise>"#,
    );
    let doc = roxmltree::Document::parse(&page).unwrap();
    let numbers = |d: &str| -> Vec<f32> {
        d.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter(|v| !v.is_empty())
            .map(|v| v.parse().unwrap())
            .collect()
    };
    let signature_right = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-time-sig-change"))
        .flat_map(|n| n.descendants().filter(|p| p.has_tag_name("path")))
        .flat_map(|p| numbers(p.attribute("d").unwrap()).into_iter().step_by(2))
        .fold(f32::MIN, f32::max);
    assert!(signature_right > f32::MIN, "no inline time signature");
    let barline = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-barline"))
        .map(|n| n.attribute("x1").unwrap().parse::<f32>().unwrap())
        .fold(f32::MAX, f32::min);
    let lyric = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("Wonderful"))
        .unwrap();
    let path = lyric
        .descendants()
        .find(|n| n.has_tag_name("path"))
        .unwrap();
    let left = numbers(path.attribute("transform").unwrap())[4];
    assert!(
        left < signature_right - 0.5 * space,
        "{left} {signature_right}"
    );
    assert!(left > barline + 0.3 * space, "{left} {barline}");
}

#[test]
fn a_syllable_clears_the_sharp_under_a_low_note() {
    // Jaëll, "En ramant" (v101 print holdout), bar 8: the sharp of a low C sharp
    // with its stem up hangs almost a space below the notehead and touched the
    // first letter of "Sans" under it.
    let (page, _, space) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><key><fifths>1</fifths></key><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><rest/><duration>4</duration><voice>1</voice><type>quarter</type></note><note><pitch><step>C</step><alter>1</alter><octave>4</octave></pitch><duration>4</duration><voice>1</voice><type>quarter</type><accidental>sharp</accidental><stem>up</stem><lyric><syllabic>single</syllabic><text>Sans</text></lyric></note></measure></part></score-partwise>"#,
    );
    let doc = roxmltree::Document::parse(&page).unwrap();
    let numbers = |d: &str| -> Vec<f32> {
        d.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter(|v| !v.is_empty())
            .map(|v| v.parse().unwrap())
            .collect()
    };
    let sharp_bottom = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-accidental acorde-sharp"))
        .filter(|n| {
            !n.ancestors()
                .any(|a| a.attribute("class") == Some("acorde-key-sig"))
        })
        .flat_map(|n| n.descendants().filter(|p| p.has_tag_name("path")))
        .flat_map(|p| {
            numbers(p.attribute("d").unwrap())
                .into_iter()
                .skip(1)
                .step_by(2)
        })
        .fold(f32::MIN, f32::max);
    assert!(sharp_bottom > f32::MIN, "no sharp drawn");
    let lyric = doc
        .descendants()
        .find(|n| n.attribute("data-text") == Some("Sans"))
        .unwrap();
    let path = lyric
        .descendants()
        .find(|n| n.has_tag_name("path"))
        .unwrap();
    let baseline = numbers(path.attribute("transform").unwrap())[5];
    let top = baseline
        + numbers(path.attribute("d").unwrap())
            .into_iter()
            .skip(1)
            .step_by(2)
            .fold(f32::MAX, f32::min);
    assert!(top > sharp_bottom + 0.2 * space, "{top} {sharp_bottom}");
}

#[test]
fn a_steep_slur_keeps_its_thickness() {
    // Brahms, "Mein wundes Herz" (v102 print holdout), bars 20-22: each slur runs
    // from a bass note, stem up to a beam between the staves, to the next note of
    // its voice on the treble staff. The ribbon's inner edge was offset straight
    // down from the outer one, and these steep slurs thinned to hairlines.
    let (page, _, space) = engraved_page(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><key><fifths>1</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><rest/><duration>1</duration><voice>1</voice><type>eighth</type><staff>1</staff></note><note><pitch><step>B</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>2</staff><beam number="1">begin</beam><notations><slur type="start" number="1"/></notations></note><note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam><notations><slur type="stop" number="1"/></notations></note><note><pitch><step>G</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>2</staff><beam number="1">end</beam><notations><slur type="start" number="1"/></notations></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>down</stem><staff>1</staff><beam number="1">begin</beam><notations><slur type="stop" number="1"/></notations></note><note><pitch><step>F</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>2</staff><beam number="1">continue</beam><notations><slur type="start" number="1"/></notations></note><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>down</stem><staff>1</staff><beam number="1">continue</beam><notations><slur type="stop" number="1"/></notations></note><note><pitch><step>E</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>2</staff><beam number="1">end</beam></note><backup><duration>8</duration></backup><note><pitch><step>G</step><octave>2</octave></pitch><duration>8</duration><voice>5</voice><type>whole</type><staff>2</staff></note></measure></part></score-partwise>"#,
    );
    let doc = roxmltree::Document::parse(&page).unwrap();
    let mut count = 0;
    for slur in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-slur"))
    {
        let v: Vec<f32> = slur
            .attribute("d")
            .unwrap()
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter(|v| !v.is_empty())
            .map(|v| v.parse().unwrap())
            .collect();
        // M x1,y1 Q cx,cy x2,y2 Q ix,iy x1,y1
        let (x1, y1, cx, cy, x2, y2, ix, iy) = (v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7]);
        let length = (x2 - x1).hypot(y2 - y1);
        let (nx, ny) = (-(y2 - y1) / length, (x2 - x1) / length);
        // Thickness across the chord at the middle of the ribbon.
        let thickness = 0.5 * ((cx - ix) * nx + (cy - iy) * ny).abs();
        assert!(thickness > 0.15 * space, "{thickness} {space} {v:?}");
        count += 1;
    }
    assert_eq!(count, 3);
}

#[test]
fn an_unbeamed_flag_clears_the_rest_after_it() {
    let pair = r#"<note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>16th</type><stem>up</stem></note><note><rest/><duration>1</duration><voice>1</voice><type>16th</type></note>"#;
    let bar = |n: usize| {
        let attributes = if n == 1 {
            r#"<attributes><divisions>4</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"#
        } else {
            ""
        };
        format!(
            r#"<measure number="{n}">{attributes}{}</measure>"#,
            pair.repeat(8)
        )
    };
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1">{}</part></score-partwise>"#,
        (1..=24).map(bar).collect::<String>()
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let xs = |d: &str| -> Vec<f32> {
        d.split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|v| v.parse().ok())
            .step_by(2)
            .collect()
    };
    let address = |n: roxmltree::Node| -> Option<(String, usize)> {
        let owner = n.ancestors().find_map(|a| a.attribute("data-note-addr"))?;
        let (bar, note) = owner.rsplit_once(':')?;
        Some((bar.to_owned(), note.parse().ok()?))
    };
    let mut flag_right = std::collections::HashMap::new();
    for n in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-flag"))
    {
        let right = xs(n.attribute("d").unwrap())
            .into_iter()
            .fold(f32::MIN, f32::max);
        let entry = flag_right.entry(address(n).unwrap()).or_insert(f32::MIN);
        *entry = right.max(*entry);
    }
    let mut checked = 0;
    for n in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-rest-short"))
    {
        let (bar, note) = address(n).unwrap();
        let left = xs(n.attribute("d").unwrap())
            .into_iter()
            .fold(f32::MAX, f32::min);
        if let Some(&right) = flag_right.get(&(bar.clone(), note - 1)) {
            checked += 1;
            assert!(
                left > right,
                "bar {bar}: a flag ending at {right} runs into the rest at {left}"
            );
        }
    }
    assert!(checked > 32, "only {checked} flag and rest pairs found");
}

#[test]
fn a_long_text_block_runs_on_across_the_system() {
    let verse = (1..=80)
        .map(|n| format!("<words>la la la verse {n}\n</words>"))
        .collect::<String>();
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><direction><direction-type>{verse}</direction-type></direction><note><rest measure="yes"/><duration>4</duration><voice>1</voice></note></measure><measure number="2"><note><rest measure="yes"/><duration>4</duration><voice>1</voice></note></measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    // Eighty lines stacked over the bar made a system taller than the page.
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert_eq!(output.pages.len(), 1);
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let lines = doc
        .descendants()
        .filter(|n| {
            n.attribute("class")
                .is_some_and(|c| c.split(' ').any(|c| c == "acorde-measure-text"))
        })
        .count();
    assert!(
        (1..=20).contains(&lines),
        "the verse block printed {lines} lines"
    );
}

#[test]
fn fallback_fonts_print_what_the_text_font_lacks() {
    const BRAVURA: &[u8] =
        include_bytes!("../../render-svg/fonts/bravura-text/AcordeMusicText.otf");
    let xml = r#"<score-partwise><work><work-title>Lied &#x2669; Lied</work-title></work><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><rest measure="yes"/><duration>4</duration><voice>1</voice></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let engrave = |fallbacks: &[&[u8]]| {
        acorde_render_svg::engrave_print_pages_with_fallback_fonts(
            &score,
            &PrintConfig::default(),
            FONT,
            fallbacks,
        )
    };
    // The text font has no quarter-note sign: a title that needs it cannot be set
    // from it alone, and is set with a fallback font that has it.
    assert!(engrave(&[]).is_err());
    let output = engrave(&[BRAVURA]).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    assert!(
        doc.descendants()
            .any(|n| n.attribute("class") == Some("acorde-print-title"))
    );
}

#[test]
fn a_text_moved_to_the_source_page_foot_stays_by_its_staff() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><direction><direction-type><words relative-y="-2000">Choir of the town</words></direction-type></direction><note><rest measure="yes"/><duration>4</duration><voice>1</voice></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    // Two hundred spaces below the staff made a system taller than the page.
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert_eq!(output.pages.len(), 1);
}

#[test]
fn a_left_out_piano_leaves_no_brace_behind() {
    // Byrd, "Teach me, O Lord" (v107 print holdout): in a system the choir sings
    // alone, the empty piano staves were left out but their brace was still drawn,
    // a stray curl under the system. A connector joins only the staves kept.
    let bar = |notes: bool, staff: Option<u8>| {
        let staff = staff.map_or(String::new(), |s| format!("<staff>{s}</staff>"));
        if notes {
            format!(r#"<note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type>{staff}</note>"#).repeat(4)
        } else {
            format!(
                r#"<note><rest measure="yes"/><duration>4</duration><voice>1</voice>{staff}</note>"#
            )
        }
    };
    let mut part_list = String::new();
    let mut parts = String::new();
    for index in 1..=5 {
        let name = if index == 5 {
            "Piano".to_owned()
        } else {
            format!("Voice {index}")
        };
        part_list.push_str(&format!(
            r#"<score-part id="P{index}"><part-name>{name}</part-name></score-part>"#
        ));
        parts.push_str(&format!(r#"<part id="P{index}">"#));
        for measure in 1..=24 {
            let notes = index < 5 || measure == 1;
            let body = if index == 5 {
                format!(
                    "{}<backup><duration>4</duration></backup>{}",
                    bar(notes, Some(1)),
                    bar(notes, Some(2))
                )
            } else {
                bar(notes, None)
            };
            let attributes = match (measure, index) {
                (1, 5) => {
                    r#"<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes>"#
                }
                (1, _) => {
                    r#"<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"#
                }
                _ => "",
            };
            parts.push_str(&format!(
                r#"<measure number="{measure}">{attributes}{body}</measure>"#
            ));
        }
        parts.push_str("</part>");
    }
    let xml =
        format!(r#"<score-partwise><part-list>{part_list}</part-list>{parts}</score-partwise>"#);
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let (mut braces, mut systems) = (0, 0);
    for page in &output.pages {
        braces += page.matches("acorde-staff-brace").count();
        systems += page.matches("acorde-system-barline").count();
    }
    assert!(systems > 1, "{systems} systems");
    assert_eq!(braces, 1, "{braces} braces in {systems} systems");
}

#[test]
fn composer_written_over_lines_prints_each_line() {
    // Stanford, "The Blue Bird" (v109 print holdout): a composer credit written
    // over two lines could not be measured as one string and the score did not
    // print. Each line is measured and drawn on its own.
    let mut score = Score::new("Song", 120, 4, 4, 0, 1);
    score.metadata.composer = "C. V. Stanford\nOp. 119, No. 3".into();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert_eq!(output.pages[0].matches("acorde-print-composer").count(), 2);
    assert!(output.pages[0].contains("Op. 119, No. 3"));
}

#[test]
fn a_slur_across_a_condensed_system_stays_over_its_staff() {
    // Nielsen, wind quintet op. 43 (v109 print holdout): a slur running through a
    // system that leaves out the other, silent staves was moved by the systems' top
    // difference, not by its own staff's. It floated in a gap that grew to clear it
    // on every pass, until the system no longer fit a page.
    let bar = |notes: bool, slur: &str| {
        if notes {
            let note = |n: &str| {
                format!(
                    r#"<note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type>{n}</note>"#
                )
            };
            format!("{}{}", note(slur), note("").repeat(3))
        } else {
            r#"<note><rest measure="yes"/><duration>4</duration><voice>1</voice></note>"#.to_owned()
        }
    };
    let mut part_list = String::new();
    let mut parts = String::new();
    for index in 1..=5 {
        part_list.push_str(&format!(
            r#"<score-part id="P{index}"><part-name>Wind {index}</part-name></score-part>"#
        ));
        parts.push_str(&format!(r#"<part id="P{index}">"#));
        for measure in 1..=40 {
            let attributes = if measure == 1 {
                r#"<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"#
            } else {
                ""
            };
            let body = match (index, measure) {
                (5, 4) => bar(
                    true,
                    r#"<notations><slurs><slur type="start" number="1"/></slurs></notations>"#,
                ),
                (5, 36) => bar(
                    true,
                    r#"<notations><slurs><slur type="stop" number="1"/></slurs></notations>"#,
                ),
                (5, _) => bar(true, ""),
                (_, m) => bar(m <= 2 || m >= 38, ""),
            };
            parts.push_str(&format!(
                r#"<measure number="{measure}">{attributes}{body}</measure>"#
            ));
        }
        parts.push_str("</part>");
    }
    let xml =
        format!(r#"<score-partwise><part-list>{part_list}</part-list>{parts}</score-partwise>"#);
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert!(output.pages.len() <= 2, "{} pages", output.pages.len());
}

#[test]
fn a_dashed_line_follows_its_word_below_the_lower_staff() {
    // Lutkin, "The Lord bless you and keep you" (v110 print holdout): "dim. poco a
    // poco e rit." written under the treble had no room above the bass notes and was
    // set under the bass staff, but its dashed line stayed between the staves and ran
    // into the stems there, on this system and the next.
    let treble = |direction: &str, stop: &str| {
        format!(
            r#"{direction}<note><pitch><step>C</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>half</type><stem>up</stem><staff>1</staff></note><note><pitch><step>C</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>half</type><stem>up</stem><staff>1</staff></note>{stop}<backup><duration>4</duration></backup><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>2</voice><type>quarter</type><stem>down</stem><staff>1</staff></note><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>2</voice><type>quarter</type><stem>down</stem><staff>1</staff></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>2</voice><type>quarter</type><stem>down</stem><staff>1</staff></note><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>2</voice><type>quarter</type><stem>down</stem><staff>1</staff></note><backup><duration>4</duration></backup>"#
        )
    };
    let bass = r#"<note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>quarter</type><stem>up</stem><staff>2</staff></note><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>quarter</type><stem>up</stem><staff>2</staff></note><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>quarter</type><stem>up</stem><staff>2</staff></note><note><pitch><step>B</step><octave>3</octave></pitch><duration>1</duration><voice>5</voice><type>quarter</type><stem>up</stem><staff>2</staff></note>"#;
    let mut measures = String::new();
    for measure in 1..=16 {
        let attributes = if measure == 1 {
            r#"<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes>"#
        } else {
            ""
        };
        let (direction, stop) = match measure {
            2 => (
                r#"<direction placement="below"><direction-type><words default-y="-95" font-style="italic">dim. poco a poco e rit.</words></direction-type><direction-type><dashes type="start" number="1" default-y="-95"/></direction-type><staff>1</staff></direction>"#,
                "",
            ),
            15 => (
                "",
                r#"<direction placement="below"><direction-type><dashes type="stop" number="1"/></direction-type><staff>1</staff></direction>"#,
            ),
            _ => ("", ""),
        };
        measures.push_str(&format!(
            r#"<measure number="{measure}">{attributes}{}{bass}</measure>"#,
            treble(direction, stop)
        ));
    }
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1">{measures}</part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let attribute = |element: &str, name: &str| -> f32 {
        let start = element.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
        element[start..].split('"').next().unwrap().parse().unwrap()
    };
    let mut dashes = 0;
    for page in &output.pages {
        let lines: Vec<f32> = page
            .split("<line class=\"acorde-staff-line\"")
            .skip(1)
            .map(|line| attribute(line, "y1"))
            .collect();
        let staves: Vec<(f32, f32)> = lines.chunks(5).map(|c| (c[0], c[4])).collect();
        for line in page.split("<line class=\"acorde-dashes\"").skip(1) {
            dashes += 1;
            let y = attribute(line, "y1");
            for pair in staves.chunks(2) {
                if let [(_, treble_bottom), (bass_top, _)] = pair {
                    assert!(
                        !(y > *treble_bottom && y < *bass_top),
                        "dashes at {y} between staves {treble_bottom}..{bass_top}"
                    );
                }
            }
        }
    }
    assert!(dashes >= 2, "{dashes} dashed lines");
}

#[test]
fn a_styled_letter_no_face_has_prints_as_its_plain_letter() {
    // Weill, "Youkali" (v112 print holdout): a dynamic typed as the words "m𝒇", with
    // MATHEMATICAL BOLD ITALIC SMALL F, stopped the score with a missing glyph.
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><direction placement="below"><direction-type><words>m&#x1D487;</words></direction-type></direction><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    assert!(output.pages[0].contains("data-text=\"mf\""));
}

#[test]
fn a_wedge_starting_on_a_dynamic_follows_it_on_its_line() {
    // Morricone, "The Mission", double bass (v113 print holdout): the wedge
    // started under the "pp" of its note, and the "pp" was pushed below it,
    // nearer the next system than its own staff.
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>V</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><direction placement="below"><direction-type><dynamics><p/></dynamics></direction-type></direction><direction placement="below"><direction-type><wedge type="crescendo" number="1"/></direction-type></direction><note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><note><pitch><step>A</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><note><pitch><step>B</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><direction placement="below"><direction-type><wedge type="stop" number="1"/></direction-type></direction><note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let page = &output.pages[0];
    let number_after = |text: &str, key: &str| -> f32 {
        let at = text.find(key).unwrap() + key.len();
        let rest = &text[at..];
        let end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .unwrap();
        rest[..end].parse().unwrap()
    };
    let dynamic = &page[page
        .find("<g class=\"acorde-dynamic\" data-text=\"p\"")
        .unwrap()..];
    let (dynamic_right, dynamic_top, dynamic_bottom) = (
        number_after(dynamic, "data-print-right=\""),
        number_after(dynamic, "data-print-top=\""),
        number_after(dynamic, "data-print-bottom=\""),
    );
    // Nothing moved the letters.
    let before = &page[..page.find("<g class=\"acorde-dynamic\"").unwrap()];
    let wrapper = &before[before.rfind('<').unwrap()..];
    assert!(!wrapper.contains("translate"), "dynamic moved: {wrapper}");
    let hairpin_at = page.find("<path class=\"acorde-hairpin\"").unwrap();
    let hairpin = &page[hairpin_at..];
    let shift = page[..hairpin_at]
        .rfind("data-print-hairpin-shift=\"")
        .filter(|&at| !page[at..hairpin_at].contains("</g>"))
        .map_or(0.0, |at| {
            number_after(&page[at..], "data-print-hairpin-shift=\"")
        });
    let left = number_after(hairpin, " d=\"M ");
    let y = number_after(hairpin, &format!("d=\"M {left:.2},")) + shift;
    assert!(
        left > dynamic_right,
        "wedge {left} starts under the dynamic ending {dynamic_right}"
    );
    assert!(
        y > dynamic_top && y < dynamic_bottom,
        "wedge at {y} is not level with the dynamic {dynamic_top}..{dynamic_bottom}"
    );
}

#[test]
fn dashed_word_passes_beyond_the_tuplet_brackets_in_its_gap() {
    // Villa-Lobos, Bachianas Brasileiras no. 4, Prelude bar 34 (v114 print holdout): a divisi
    // violin's "cresc. - - -" under its upper staff stood level with that staff's triplet
    // bracket, so the bracket read as part of the line, and once past it the line met the
    // lower staff's bracket over its triplet. The word and its line go beyond both.
    let triplet = |staff: u8, steps: [(&str, u8); 3], stem: &str, placement: &str| {
        let note = |(step, octave): (&str, u8), kind: &str| {
            format!(
                r#"<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>2</duration><voice>{staff}</voice><type>quarter</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><stem>{stem}</stem><staff>{staff}</staff>{kind}</note>"#
            )
        };
        format!(
            "{}{}{}",
            note(
                steps[0],
                &format!(
                    r#"<notations><tuplet type="start" bracket="yes" placement="{placement}"/></notations>"#
                )
            ),
            note(steps[1], ""),
            note(steps[2], r#"<notations><tuplet type="stop"/></notations>"#),
        )
    };
    let half = |staff: u8, step: &str| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>6</duration><voice>{staff}</voice><type>half</type><stem>up</stem><staff>{staff}</staff></note>"#
        )
    };
    let whole = |staff: u8, step: &str| {
        format!(
            r#"<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>18</duration><voice>{staff}</voice><type>whole</type><dot/><staff>{staff}</staff></note>"#
        )
    };
    let bar = |number: u8, start: &str, stop: &str, upper: &str, lower: &str| {
        format!(
            r#"<measure number="{number}">{start}{upper}{stop}<backup><duration>18</duration></backup>{lower}</measure>"#
        )
    };
    let attributes = r#"<attributes><divisions>3</divisions><time><beats>6</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>G</sign><line>2</line></clef></attributes>"#;
    let start = r#"<direction placement="below"><direction-type><words font-style="italic">cresc.</words></direction-type><direction-type><dashes type="start" number="1"/></direction-type><staff>1</staff></direction>"#;
    let stop = r#"<direction placement="below"><direction-type><dashes type="stop" number="1"/></direction-type><staff>1</staff></direction>"#;
    let upper = format!(
        "{start}{}{}{}",
        half(1, "B"),
        half(1, "B"),
        triplet(1, [("B", 4), ("D", 5), ("F", 5)], "down", "below")
    );
    let lower = format!(
        "{}{}{}",
        half(2, "G"),
        half(2, "G"),
        triplet(2, [("G", 4), ("B", 4), ("D", 5)], "down", "above")
    );
    let xml = format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Violin I</part-name></score-part></part-list><part id="P1">{}{}{}</part></score-partwise>"#,
        bar(1, attributes, "", &whole(1, "B"), &whole(2, "G")),
        bar(2, "", "", &upper, &lower),
        bar(3, "", stop, &whole(1, "B"), &whole(2, "G")),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let attr = |node: roxmltree::Node<'_, '_>, name: &str| {
        node.attribute(name).unwrap().parse::<f32>().unwrap()
    };
    let lines: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-dashes"))
        .map(|line| {
            (
                attr(line, "x1"),
                attr(line, "x2"),
                attr(line, "y1") + translated_y(line),
            )
        })
        .collect();
    let brackets: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("data-print-tuplet") == Some("true"))
        .map(|mark| {
            let dy = translated_y(mark);
            (
                attr(mark, "data-print-left"),
                attr(mark, "data-print-right"),
                attr(mark, "data-print-top") + dy,
                attr(mark, "data-print-bottom") + dy,
            )
        })
        .collect();
    assert!(!lines.is_empty(), "the dashes are not drawn");
    assert!(
        brackets.len() >= 2,
        "tuplet brackets not found: {brackets:?}"
    );
    let first_bracket = brackets.iter().map(|b| b.0).fold(f32::INFINITY, f32::min);
    assert!(
        lines.iter().any(|&(x1, ..)| x1 < first_bracket),
        "the line does not run on from its word: {lines:?} {brackets:?}"
    );
    for &(x1, x2, y) in &lines {
        for &(left, right, top, bottom) in &brackets {
            assert!(
                !(right > x1 && left < x2 && y > top - 1.0 && y < bottom + 1.0),
                "a dash line at {y} meets a tuplet bracket {top}..{bottom}: {lines:?} {brackets:?}"
            );
        }
    }
}

#[test]
fn wedge_over_a_rising_arpeggio_clears_its_slur() {
    // Grieg, Lyric Pieces op. 38 no. 3, bar 11 (v114 print holdout): a diminuendo over the
    // bass staff of a piano, above a bass arpeggio rising to a high ledger note under a
    // slur, was held at the notes' height while the slur's arch rose past them, so the
    // slur crossed the wedge's end. The wedge clears the slur.
    let steps = [
        ("E", 2),
        ("B", 2),
        ("E", 3),
        ("G", 3),
        ("B", 3),
        ("E", 4),
        ("G", 4),
        ("B", 4),
    ];
    let mut bass = String::new();
    for (index, (step, octave)) in steps.iter().enumerate() {
        if index == 0 {
            bass.push_str(r#"<direction placement="above"><direction-type><wedge type="diminuendo" number="1"/></direction-type><staff>2</staff></direction>"#);
        }
        let beam = match index % 4 {
            0 => "begin",
            3 => "end",
            _ => "continue",
        };
        let slur = match index {
            0 => r#"<notations><slur type="start" number="1"/></notations>"#,
            7 => r#"<notations><slur type="stop" number="1"/></notations>"#,
            _ => "",
        };
        bass.push_str(&format!(
            r#"<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>1</duration><voice>5</voice><type>eighth</type><stem>down</stem><staff>2</staff><beam number="1">{beam}</beam>{slur}</note>"#
        ));
        if index == 7 {
            bass.push_str(r#"<direction placement="above"><direction-type><wedge type="stop" number="1"/></direction-type><staff>2</staff></direction>"#);
        }
    }
    let xml = format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><rest measure="yes"/><duration>8</duration><voice>1</voice><staff>1</staff></note><backup><duration>8</duration></backup>{bass}</measure></part></score-partwise>"#
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let output = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let doc = roxmltree::Document::parse(&output.pages[0]).unwrap();
    let numbers = |node: roxmltree::Node, attribute: &str| -> Vec<f32> {
        node.attribute(attribute)
            .unwrap()
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|value| value.parse::<f32>().ok())
            .collect()
    };
    let hairpin = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-hairpin"))
        .expect("the wedge is drawn");
    let dy = translated_y(hairpin);
    let wedge = numbers(hairpin, "d");
    let (left, right) = (wedge[0].min(wedge[2]), wedge[0].max(wedge[2]));
    let wedge_bottom = wedge
        .chunks(2)
        .map(|p| p[1] + dy)
        .fold(f32::NEG_INFINITY, f32::max);
    let slur = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("acorde-slur"))
        .expect("the slur is drawn");
    let sy = translated_y(slur);
    let p = numbers(slur, "d");
    let slur_top_under_wedge = (0..=64)
        .map(|i| i as f32 / 64.0)
        .map(|t| {
            let x = (1.0 - t).powi(2) * p[0] + 2.0 * t * (1.0 - t) * p[2] + t * t * p[4];
            let y = (1.0 - t).powi(2) * p[1] + 2.0 * t * (1.0 - t) * p[3] + t * t * p[5];
            (x, y + sy)
        })
        .filter(|&(x, _)| x > left && x < right)
        .map(|(_, y)| y)
        .fold(f32::INFINITY, f32::min);
    assert!(
        slur_top_under_wedge.is_finite(),
        "the slur passes under the wedge"
    );
    assert!(
        wedge_bottom < slur_top_under_wedge,
        "the wedge (bottom {wedge_bottom}) crosses the slur (top {slur_top_under_wedge})"
    );
}

#[test]
fn preview_engraving_matches_the_full_one_for_a_single_system() {
    let score = acorde_core::Score::new("preview", 120, 4, 4, 0, 2);
    let full = engrave_print_pages(&score, &PrintConfig::default(), FONT).unwrap();
    let preview = engrave_print_preview_pages(&score, &PrintConfig::default(), FONT, &[]).unwrap();
    assert_eq!(preview.pages, full.pages);
    assert_eq!(preview.layout, full.layout);
}

#[test]
fn a_fingering_and_a_dynamic_moved_by_hand_are_drawn_where_they_were_put() {
    use acorde_core::{Note, Pitch, Score, Step};
    let mut score = Score::new("offsets", 100, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
    note.fingering = Some(3);
    note.fingerings = vec![3];
    note.dynamic = Some(acorde_core::Dynamic::P);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let positions = |score: &Score| {
        let page = engrave_print_pages(score, &PrintConfig::default(), FONT)
            .unwrap()
            .pages
            .remove(0);
        let doc = roxmltree::Document::parse(&page).unwrap();
        ["acorde-fingering", "acorde-dynamic"].map(|class| {
            let node = doc
                .descendants()
                .find(|n| n.attribute("class") == Some(class))
                .unwrap();
            page[node.range()].to_string()
        })
    };
    let before = positions(&score);
    let note = &mut score.parts[0].staves[0].measures[0].voices[0][0];
    note.fingering_offsets = vec![Some((2.0, -1.0))];
    note.dynamic_offset = Some((2.0, 1.0));
    let after = positions(&score);
    assert_ne!(before[0], after[0]);
    assert_ne!(before[1], after[1]);
}

//! Reduced-size engraving for scores too tall for the paper.
#![cfg(feature = "font-metrics")]

use acorde_core::Score;
use acorde_layout::PrintConfig;
use acorde_render_svg::engrave_print_pages;

const FONT: &[u8] = include_bytes!("fixtures/Tuffy.ttf");

fn parts(count: usize) -> Score {
    let note = "<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note>";
    let list: String = (0..count)
        .map(|i| format!("<score-part id=\"P{i}\"><part-name>P</part-name></score-part>"))
        .collect();
    let body: String = (0..count)
        .map(|i| {
            format!(
                "<part id=\"P{i}\"><measure number=\"1\"><attributes><divisions>1</divisions></attributes>{note}</measure></part>"
            )
        })
        .collect();
    acorde_io::parse_musicxml(&format!(
        "<score-partwise version=\"4.0\"><part-list>{list}</part-list>{body}</score-partwise>"
    ))
    .expect("valid fixture")
}

#[test]
fn a_score_too_tall_for_the_paper_prints_at_a_reduced_scale() {
    let score = parts(30);
    let mut config = PrintConfig::default();
    assert!(engrave_print_pages(&score, &config, FONT).is_err());
    config.scale = 0.5;
    let output = engrave_print_pages(&score, &config, FONT).expect("prints at half size");
    output.layout.validate().expect("valid layout");
    let page = &output.layout.pages[0];
    assert!((page.width_mm - 210.0).abs() < 0.01 && (page.height_mm - 297.0).abs() < 0.01);
    assert!(output.pages[0].contains("width=\"210.000mm\" height=\"297.000mm\""));
    assert!((output.staff_space_mm - 0.9).abs() < 1e-3);
    let system = &page.systems[0];
    assert!(system.top_mm + system.height_mm <= page.height_mm);
}

#[test]
fn a_scale_outside_the_supported_range_is_refused() {
    for scale in [0.1, 1.5, f32::NAN] {
        let mut config = PrintConfig::default();
        config.scale = scale;
        assert!(engrave_print_pages(&parts(1), &config, FONT).is_err());
    }
}

//! Every score fixture in the workspace must render on screen, on print pages and through
//! measured engraving (or fail with a typed error) without ever emitting non-finite geometry.

#![cfg(feature = "font-metrics")]

use acorde_core::Score;
use acorde_layout::{PrintPreset, compute_print_layout};
use acorde_render_svg::{
    SvgRenderOptions, engrave_print_pages, render_print_page_svgs, render_svg,
};

const FONT: &[u8] = include_bytes!("fixtures/Tuffy.ttf");

fn fixtures() -> Vec<(String, Score)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| {
            let bytes = std::fs::read(&path).unwrap();
            let text = || std::str::from_utf8(&bytes).ok();
            let score = match path.extension()?.to_str()? {
                "musicxml" => acorde_io::parse_musicxml(text()?).ok(),
                "mxl" => acorde_io::parse_mxl(&bytes).ok(),
                "mscz" => acorde_io::parse_mscz(&bytes).ok(),
                "mscx" => acorde_io::parse_mscx(text()?).ok(),
                "abc" => acorde_io::parse_abc(text()?).ok(),
                _ => None,
            }?;
            Some((path.file_name()?.to_string_lossy().into_owned(), score))
        })
        .collect()
}

fn assert_finite(name: &str, pages: &[String]) {
    for page in pages {
        // Attribute values only: titles and lyrics may legitimately contain these letters.
        for bad in ["=\"NaN", "=\"inf", "=\"-inf", " NaN,", ",NaN "] {
            assert!(!page.contains(bad), "{name}: {bad}");
        }
    }
}

#[test]
fn every_score_fixture_renders_with_finite_geometry() {
    let fixtures = fixtures();
    assert!(fixtures.len() > 20, "fixtures found: {}", fixtures.len());
    let mut engraved = 0;
    for (name, score) in &fixtures {
        if let Ok(svg) = render_svg(score, &SvgRenderOptions::default()) {
            assert_finite(name, &[svg]);
        }
        let mut configs = vec![
            PrintPreset::A4Score.config(),
            PrintPreset::LetterScore.config(),
        ];
        if score.parts.len() > 1 {
            configs.push(PrintPreset::A4Part { part_index: 0 }.config());
        }
        for config in &configs {
            if let Ok(layout) = compute_print_layout(score, config)
                && let Ok(pages) = render_print_page_svgs(score, &layout)
            {
                assert_finite(name, &pages);
            }
            // Measured engraving is the slow path: keep it to scores of modest length.
            let measures = score
                .parts
                .first()
                .map_or(0, |p| p.staves[0].measures.len());
            if measures <= 80
                && let Ok(output) = engrave_print_pages(score, config, FONT)
            {
                assert_finite(name, &output.pages);
                engraved += 1;
            }
        }
    }
    assert!(engraved > 10, "engraved: {engraved}");
}

//! The SVG adapter flattens every path command and refuses geometry it cannot draw.

use acorde_pdf::{
    PdfError, PdfRenderOptions, SvgPdfPage, export_svg_pages_pdf, export_svg_pdf,
    normalize_svg_for_harumi,
};

const FONT: &[u8] = &[];

fn path(d: &str) -> String {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"{d}\"/></svg>")
}

fn refused(d: &str, expected: &str) {
    let error = normalize_svg_for_harumi(&path(d))
        .expect_err(expected)
        .to_string();
    assert!(error.contains(expected), "{d}: {error}");
}

#[test]
fn every_path_command_is_flattened() {
    let normalized = normalize_svg_for_harumi(&path(
        "M0 0 H10 h5 V10 v5 L1 1 l1 1 C1 2 3 4 5 6 c1 1 2 2 3 3 S4 4 5 5 s1 1 2 2 \
         Q1 2 3 4 q1 1 2 2 T5 5 t1 1 A5 5 0 0 1 10 10 a5 5 30 1 0 3 3 Z m2 2 l1 1 z",
    ))
    .expect("flattened");
    assert!(normalized.contains("<polygon"), "{normalized}");
    assert!(!normalized.contains("<path"), "{normalized}");
}

#[test]
fn broken_paths_are_refused_by_cause() {
    refused("10 10 L1 1", "move");
    refused("Z", "move");
    refused("M", "incomplete");
    refused("M0 0 L", "incomplete");
    refused("M0 0 L1", "incomplete");
    refused("M0 0 X1 1", "unsupported");
    refused("M0 0 A5 5 0 2 1 10 10", "arc flags");
    refused("M0 0 L1e99 1", "non-finite");
    refused("M0 0 L- 1", "invalid numeric");
}

#[test]
fn hidden_source_marks_are_left_out() {
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\"><g class=\"acorde-hidden\" visibility=\"hidden\"><rect width=\"1\"/></g><rect width=\"2\"/></svg>";
    let normalized = normalize_svg_for_harumi(svg).expect("normalized");
    assert!(!normalized.contains("width=\"1\""), "{normalized}");
    assert!(normalized.contains("width=\"2\""));
}

#[test]
fn page_requests_are_validated_before_conversion() {
    let options = |size| PdfRenderOptions {
        font_bytes: FONT,
        page_size_pt: size,
        svg: Default::default(),
    };
    for size in [[0.0, 10.0], [10.0, f32::NAN], [-1.0, 10.0]] {
        assert!(matches!(
            export_svg_pdf("<svg/>", &options(Some(size))),
            Err(PdfError::InvalidPageSize)
        ));
    }
    assert!(export_svg_pages_pdf(&[], FONT).is_err());
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>";
    let bad = [SvgPdfPage {
        svg,
        page_size_pt: [0.0, 1.0],
    }];
    assert!(export_svg_pages_pdf(&bad, FONT).is_err());
    let music_font = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"><text>\u{E050}</text></svg>";
    assert!(matches!(
        export_svg_pdf(music_font, &options(None)),
        Err(PdfError::MusicFontText)
    ));
}

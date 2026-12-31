//! Odd or hostile SVG input is refused by name, and the path dialect is normalized.

use acorde_pdf::{
    MAX_SVG_BYTES, PdfError, PdfRenderOptions, SvgPdfPage, export_svg_pages_pdf, export_svg_pdf,
    normalize_svg_for_harumi,
};

const FONT: &[u8] = include_bytes!("../../render-svg/tests/fixtures/Tuffy.ttf");

fn svg(body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">{body}</svg>"#
    )
}

#[test]
fn oversized_and_unusable_pages_are_refused() {
    let [width, height] = PdfRenderOptions::a4_portrait_pt();
    assert!(width < height);
    let huge = " ".repeat(MAX_SVG_BYTES + 1);
    let options = PdfRenderOptions::new(FONT);
    assert!(matches!(
        export_svg_pdf(&huge, &options),
        Err(PdfError::SvgTooLarge { .. })
    ));
    assert!(matches!(
        normalize_svg_for_harumi(&huge),
        Err(PdfError::SvgTooLarge { .. })
    ));
    let mut bad_size = PdfRenderOptions::new(FONT);
    bad_size.page_size_pt = Some([0.0, f32::NAN]);
    assert!(matches!(
        export_svg_pdf(&svg(""), &bad_size),
        Err(PdfError::InvalidPageSize)
    ));
    assert!(export_svg_pages_pdf(&[], FONT).is_err());
    let page = |svg| SvgPdfPage {
        svg,
        page_size_pt: [100.0, 100.0],
    };
    let small = svg("");
    let many = vec![page(small.as_str()); 257];
    assert!(export_svg_pages_pdf(&many, FONT).is_err());
    assert!(export_svg_pages_pdf(&[page(huge.as_str())], FONT).is_err());
    assert!(export_svg_pages_pdf(&[page(small.as_str()), page("<svg")], FONT).is_err());
}

#[test]
fn every_path_command_is_flattened_or_refused() {
    let drawn = svg(concat!(
        "<!-- comment -->",
        r#"<g class="acorde-hidden" visibility="hidden"><path d="M0 0L1 1"/></g>"#,
        r#"<path d="M1 1 H9 V9 h-4 v-4 l1 1 L2 2 C1 2 3 4 5 6 c1 1 2 2 3 3 S1 2 3 4 s1 1 2 2"/>"#,
        r#"<path d="m1 1 Q2 3 4 5 q1 1 2 2 T8 8 t1 1 A5 5 0 0 1 20 20 a3 4 30 1 0 5 5 Z z"/>"#,
        r#"<ellipse cx="5" cy="5" rx="2" ry="1" transform="rotate(20)"/>"#,
        r#"<ellipse cx="5" cy="5" rx="2" ry="1" transform="rotate(20 5 5)"/>"#,
        r#"<text x="1" y="9">&lt;a&gt; &amp; &quot;</text>"#,
        r#"<g data-acorde-outlined-text="true"><path fill="black" style="stroke:none" "#,
        r#"d="M1 1 L9 1 L9 9 Z M3 3 L5 3 L5 5 Z"/></g>"#,
    ));
    let flat = normalize_svg_for_harumi(&drawn).expect("normalized");
    assert!(!flat.contains("acorde-hidden"));
    for data in [
        "",
        "L1 1",
        "M1",
        "M1 1 L2",
        "M a b",
        "M1 1 X2 2",
        "M1 1 L1e999 0",
        "M1 1 A1 1 0 2 0 3 3",
        "M1 1 L1.2.3.4 - 1",
        "M1 1 Z 5",
    ] {
        let _ = normalize_svg_for_harumi(&svg(&format!(r#"<path d="{data}"/>"#)));
    }
    for transform in [
        "rotate(a)",
        "rotate(1 2)",
        "scale(2)",
        "rotate(1e999)",
        "rotate(1",
    ] {
        let _ = normalize_svg_for_harumi(&svg(&format!(
            r#"<ellipse cx="1" cy="1" rx="1" ry="1" transform="{transform}"/>"#
        )));
    }
    for ellipse in [
        "<ellipse rx='x'/>",
        "<ellipse rx='1e999' ry='1'/>",
        "<ellipse/>",
    ] {
        let _ = normalize_svg_for_harumi(&svg(ellipse));
    }
    let many = "L1 1 ".repeat(100_001);
    let long = format!(r#"<path d="M0 0 {many}"/>"#);
    assert!(normalize_svg_for_harumi(&svg(&long)).is_err());
}

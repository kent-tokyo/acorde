//! Every renderer capability boundary that preflight reports also stops `render_svg`, and the
//! error names the same field, so a host can check a score without rendering it.

use acorde_core::{Duration, Note, Pitch, Score, Step};
use acorde_render_svg::{RenderPreflightKind, SvgRenderOptions, render_preflight, render_svg};

fn one_note(edit: impl FnOnce(&mut Score, &mut Note)) -> Score {
    let mut score = Score::new("preflight", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    edit(&mut score, &mut note);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    score
}

fn chord(root: &str) -> acorde_core::ChordSymbol {
    serde_json::from_value(serde_json::json!({"root": root, "kind": "major", "bass": null}))
        .unwrap()
}

fn text(text: &str) -> acorde_core::StyledText {
    serde_json::from_value(serde_json::json!({"style": "Expression", "text": text})).unwrap()
}

#[test]
fn preflight_issues_predict_the_render_error() {
    let long = "x".repeat(64 * 1024);
    let cases: Vec<(Score, RenderPreflightKind, &str, &str)> = vec![
        (
            one_note(|_, note| note.offset_x = Some(f64::NAN)),
            RenderPreflightKind::InvalidNotePlacement,
            "/note/1/default-x",
            "note placement offset",
        ),
        (
            one_note(|_, note| note.relative_y = Some(1e300)),
            RenderPreflightKind::InvalidNotePlacement,
            "/note/1/relative-y",
            "note placement offset",
        ),
        (
            one_note(|score, _| {
                let mut styled = text("dolce");
                styled.offset_y = Some(f64::INFINITY);
                score.parts[0].staves[0].measures[0].texts.push(styled);
            }),
            RenderPreflightKind::InvalidMeasureTextOffset,
            "/measure/1/text/1/offset_y",
            "measure-level text offset",
        ),
        (
            one_note(|_, note| note.technique_text = Some("a\u{1}b".into())),
            RenderPreflightKind::InvalidXmlCharacter,
            "/note/1/technique-text",
            "U+0001",
        ),
        (
            one_note(|_, note| note.chord_symbol = Some(chord("C\u{8}"))),
            RenderPreflightKind::InvalidXmlCharacter,
            "/note/1/chord-symbol",
            "U+0008",
        ),
        (
            one_note(|score, _| {
                score.parts[0].staves[0].measures[0].texts.push(text(&long));
            }),
            RenderPreflightKind::MeasureTextTooLarge,
            "/measure/1/text/1",
            "bytes",
        ),
    ];
    for (score, kind, location, message) in cases {
        let issues = render_preflight(&score);
        assert!(
            issues
                .iter()
                .any(|issue| issue.kind == kind && issue.source_location.ends_with(location)),
            "{location}: {issues:?}"
        );
        let error = render_svg(&score, &SvgRenderOptions::default())
            .expect_err(&format!("{location} renders"));
        assert!(error.to_string().contains(message), "{location}: {error}");
    }
}

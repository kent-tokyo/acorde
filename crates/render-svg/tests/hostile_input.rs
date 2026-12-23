//! Regressions for imported values that used to panic the layout or renderer.

use acorde_core::Score;
use acorde_render_svg::{SvgRenderOptions, render_svg};

#[test]
fn key_signature_beyond_seven_accidentals_renders() {
    for fifths in [i8::MIN, -20, 8, i8::MAX] {
        let mut score = Score::new("T", 120, 4, 4, fifths, 2);
        score.parts[0].staves[0].measures[0].voices[0] =
            acorde_io::parse_abc("X:1\nM:4/4\nL:1/1\nK:C\nF|\n")
                .unwrap()
                .parts[0]
                .staves[0]
                .measures[0]
                .voices[0]
                .clone();
        render_svg(&score, &SvgRenderOptions::default()).unwrap();
        let _ = score.settings.key_signature.tonic();
    }
}

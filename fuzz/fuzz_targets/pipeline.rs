#![no_main]

//! Everything a host does after a successful import: validate, play, render and export.
//! The first byte selects the input format; the rest is the document.

use acorde_core::{PlaybackOptions, Score, to_playback_events, validate};
use acorde_render_svg::{SvgRenderOptions, render_preflight, render_svg};
use libfuzzer_sys::fuzz_target;

fn parse(selector: u8, body: &[u8]) -> Option<Score> {
    let text = || std::str::from_utf8(body).ok();
    match selector % 10 {
        0 => acorde_io::parse_musicxml(text()?).ok(),
        1 => acorde_io::parse_abc(text()?).ok(),
        2 => acorde_io::parse_mei(text()?).ok(),
        3 => acorde_io::parse_mscx(text()?).ok(),
        4 => acorde_io::parse_kern(text()?).ok(),
        5 => acorde_io::parse_pae(text()?).ok(),
        6 => acorde_io::parse_midi(body).ok(),
        7 => acorde_io::parse_gp(body).ok(),
        8 => acorde_io::parse_mxl(body).ok(),
        _ => serde_json::from_slice(body).ok(),
    }
}

fuzz_target!(|input: &[u8]| {
    let Some((selector, body)) = input.split_first() else {
        return;
    };
    let Some(score) = parse(*selector, body) else {
        return;
    };
    let _ = render_preflight(&score);
    if !validate(&score).is_valid() {
        return;
    }
    let _ = to_playback_events(&score, &PlaybackOptions::default());
    let _ = render_svg(&score, &SvgRenderOptions::default());
    let _ = acorde_io::serialize_musicxml(&score);
    let _ = acorde_io::serialize_midi(&score);
    let _ = acorde_io::serialize_abc(&score);
    let _ = acorde_io::serialize_mei(&score);
    let _ = acorde_io::serialize_mscx(&score);
});

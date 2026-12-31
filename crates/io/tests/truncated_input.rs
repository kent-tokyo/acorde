//! Cut-off and damaged documents are answered with an error or a score, never a panic.

#![cfg(all(
    feature = "abc",
    feature = "humdrum",
    feature = "mei",
    feature = "mnx",
    feature = "mscz"
))]

use acorde_io::*;

const ENSEMBLE: &str = include_str!("../../cli/tests/data/ensemble_marks.musicxml");

fn cuts(length: usize) -> impl Iterator<Item = usize> {
    (0..length).step_by((length / 200).max(1))
}

#[test]
fn truncated_documents_do_not_panic() {
    let score = parse_musicxml(ENSEMBLE).expect("source");
    let mei = serialize_mei(&score).expect("mei");
    for cut in cuts(mei.len()) {
        let _ = parse_mei(mei.get(..cut).unwrap_or_default());
    }
    for (from, to) in [
        ("pname=\"", "pname=\"z"),
        ("oct=\"", "oct=\"z"),
        ("dur=\"", "dur=\"z"),
        ("accid=\"", "accid=\"z"),
        ("meter.count=\"", "meter.count=\"z"),
        ("shape=\"", "shape=\"z"),
        (
            "<measure",
            "<note pname=\"c\" oct=\"4\" dur=\"4\"/><measure",
        ),
        ("<note ", "<note grace=\"zz\" "),
        ("<mei", "<!DOCTYPE mei><mei"),
    ] {
        let _ = parse_mei(&mei.replace(from, to));
    }
    let midi = serialize_midi(&score).expect("midi");
    for cut in cuts(midi.len()) {
        let _ = parse_midi(&midi[..cut]);
        let mut damaged = midi.clone();
        damaged[cut] = 0xff;
        let _ = parse_midi(&damaged);
    }
    assert!(parse_mei("").is_err());
}

/// Every prefix, plus the text with each number or word replaced by nonsense.
fn abuse(text: &str, parse: impl Fn(&str)) {
    for cut in cuts(text.len()) {
        let _ = text.get(..cut).map(&parse);
    }
    let bytes = text.as_bytes();
    for at in cuts(text.len()) {
        if bytes[at].is_ascii_digit() {
            for value in ["0", "-1", "999999999999", "x"] {
                parse(&format!("{}{value}{}", &text[..at], &text[at + 1..]));
            }
        }
    }
}

#[test]
fn damaged_text_formats_do_not_panic() {
    let score = parse_musicxml(ENSEMBLE).expect("source");
    abuse(&serialize_mscx(&score).expect("mscx"), |text| {
        let _ = parse_mscx(text);
    });
    abuse(&serialize_abc(&score).expect("abc"), |text| {
        let _ = parse_abc(text);
    });
    abuse(&serialize_kern(&score).expect("kern"), |text| {
        let _ = parse_kern(text);
    });
    abuse(&serialize_mnx(&score).expect("mnx"), |text| {
        let _ = parse_mnx(text);
    });
    abuse(&serialize_mei(&score).expect("mei"), |text| {
        let _ = parse_mei(text);
    });
    abuse(ENSEMBLE, |text| {
        let _ = parse_musicxml(text);
    });
}

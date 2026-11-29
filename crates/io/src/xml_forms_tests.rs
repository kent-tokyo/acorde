//! XML allows an empty element as `<a/>` or `<a></a>`, and quick-xml reports the two forms as
//! different events. Every XML reader must treat them alike, whichever form a file uses.

use std::path::{Path, PathBuf};

/// Rewrite every self-closing tag `<name …/>` as `<name …></name>`, leaving comments,
/// declarations and quoted attribute values untouched.
fn expand_empty_elements(xml: &str) -> String {
    let bytes = xml.as_bytes();
    let mut out = String::with_capacity(xml.len() * 2);
    let mut index = 0;
    while let Some(offset) = xml[index..].find('<') {
        let start = index + offset;
        out.push_str(&xml[index..start]);
        if xml[start..].starts_with("<!--") {
            let end = start + xml[start..].find("-->").expect("closed comment") + 3;
            out.push_str(&xml[start..end]);
            index = end;
            continue;
        }
        // Find the tag's closing '>' outside quoted attribute values.
        let mut cursor = start + 1;
        let mut quote = None;
        while cursor < bytes.len() {
            match (quote, bytes[cursor]) {
                (None, b'>') => break,
                (None, q @ (b'"' | b'\'')) => quote = Some(q),
                (Some(q), c) if c == q => quote = None,
                _ => {}
            }
            cursor += 1;
        }
        let tag = &xml[start..=cursor];
        let is_element = bytes
            .get(start + 1)
            .is_some_and(|byte| byte.is_ascii_alphabetic());
        if is_element && tag.ends_with("/>") {
            let inner = &tag[1..tag.len() - 2];
            let name = inner
                .split(|c: char| c.is_ascii_whitespace())
                .next()
                .unwrap_or_default();
            out.push('<');
            out.push_str(inner.trim_end());
            out.push_str("></");
            out.push_str(name);
            out.push('>');
        } else {
            out.push_str(tag);
        }
        index = cursor + 1;
    }
    out.push_str(&xml[index..]);
    out
}

fn fixtures() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let mut paths: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .chain(std::fs::read_dir(root.join("arrangement/editions")).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .collect();
    paths.sort();
    paths
}

/// The score as JSON without the random UUIDs each parse assigns to the score and its parts.
fn content(score: &acorde_core::Score) -> serde_json::Value {
    fn strip_uuids(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                if map
                    .get("id")
                    .and_then(|id| id.as_str())
                    .is_some_and(|id| id.len() == 36 && id.matches('-').count() == 4)
                {
                    map.remove("id");
                }
                map.values_mut().for_each(strip_uuids);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip_uuids),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(score).unwrap();
    strip_uuids(&mut value);
    value
}

#[test]
fn expansion_rewrites_only_self_closing_elements() {
    assert_eq!(
        expand_empty_elements(r#"<?xml version="1.0"?><!-- <x/> --><a b="1/>"><c d='>'/><e/></a>"#),
        r#"<?xml version="1.0"?><!-- <x/> --><a b="1/>"><c d='>'></c><e></e></a>"#
    );
}

/// Each fixture's own XML, and acorde's export of it to each XML format, reads to the same
/// score with every empty element written out as an open/close pair.
#[test]
fn readers_treat_both_empty_element_forms_alike() {
    type Reader = fn(&str) -> Result<acorde_core::Score, crate::Error>;
    let readers: [(&str, Reader); 3] = [
        ("musicxml", crate::parse_musicxml),
        ("mei", crate::parse_mei),
        ("mscx", crate::parse_mscx),
    ];
    let mut checked = 0;
    let mut differ = Vec::new();
    let mut check = |label: String, read: Reader, xml: &str| {
        let Ok(compact) = read(xml) else {
            return;
        };
        let expanded = read(&expand_empty_elements(xml))
            .unwrap_or_else(|error| panic!("{label}: expanded form fails: {error}"));
        checked += 1;
        if let Some(difference) =
            first_difference(&content(&compact), &content(&expanded), String::new())
        {
            differ.push(format!("{label}: {difference}"));
        }
    };
    for path in fixtures() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let data = std::fs::read(&path).unwrap();
        let (source, score) = match path.extension().and_then(|e| e.to_str()) {
            Some("musicxml") => {
                let text = String::from_utf8(data).unwrap();
                (
                    Some(("musicxml", text.clone())),
                    crate::parse_musicxml(&text).ok(),
                )
            }
            Some("mxl") => {
                let text = crate::musicxml::mxl::read_mxl_score(&data).unwrap();
                (
                    Some(("musicxml", text.clone())),
                    crate::parse_musicxml(&text).ok(),
                )
            }
            Some("mei") => {
                let text = String::from_utf8(data).unwrap();
                (Some(("mei", text.clone())), crate::parse_mei(&text).ok())
            }
            Some("mscx") => {
                let text = String::from_utf8(data).unwrap();
                (Some(("mscx", text.clone())), crate::parse_mscx(&text).ok())
            }
            Some("mscz") => {
                let text = crate::mscz::extract_mscx_bytes(&data).unwrap();
                (Some(("mscx", text.clone())), crate::parse_mscx(&text).ok())
            }
            _ => (None, None),
        };
        if let Some((format, text)) = source {
            let read = readers.iter().find(|(name, _)| *name == format).unwrap().1;
            check(format!("{name} as written"), read, &text);
        }
        let Some(score) = score else {
            continue;
        };
        let exports = [
            ("musicxml", crate::serialize_musicxml(&score).ok()),
            ("mei", crate::serialize_mei(&score).ok()),
            ("mscx", crate::serialize_mscx(&score).ok()),
        ];
        for ((format, text), (_, read)) in exports.into_iter().zip(readers) {
            if let Some(text) = text {
                check(format!("{name} exported to {format}"), read, &text);
            }
        }
    }
    assert!(checked > 60, "only {checked} documents checked");
    assert!(
        differ.is_empty(),
        "the two forms read differently: {differ:#?}"
    );
}

fn first_difference(a: &serde_json::Value, b: &serde_json::Value, path: String) -> Option<String> {
    use serde_json::Value;
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) => {
                        if let Some(d) = first_difference(v, w, format!("{path}/{k}")) {
                            return Some(d);
                        }
                    }
                    None => return Some(format!("{path}/{k} missing")),
                }
            }
            None
        }
        (Value::Array(x), Value::Array(y)) => {
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                if let Some(d) = first_difference(v, w, format!("{path}/{i}")) {
                    return Some(d);
                }
            }
            (x.len() != y.len()).then(|| format!("{path} len {} vs {}", x.len(), y.len()))
        }
        _ => (a != b).then(|| format!("{path}: {a} vs {b}")),
    }
}

#[test]
fn an_empty_measure_pair_stays_a_measure() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>1</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration></note></measure><measure number="2"></measure><measure number="3"><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration></note></measure></part></score-partwise>"#;
    let score = crate::parse_musicxml(xml).unwrap();
    assert_eq!(score.parts[0].staves[0].measures.len(), 3);
}

/// A two-note MusicXML measure with `first` and `second` inside each note's `<notations>`, and
/// `style` inside the second, whole-rest measure's `<measure-style>`.
fn two_notes(first: &str, second: &str, style: &str) -> String {
    let note = |step: &str, notations: &str| {
        format!(
            "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>2</duration>\
             <type>half</type><notations>{notations}</notations></note>"
        )
    };
    format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>{}{}</measure><measure number="2"><attributes><measure-style>{style}</measure-style></attributes><note><rest measure="yes"/><duration>4</duration></note></measure></part></score-partwise>"#,
        note("C", first),
        note("D", second)
    )
}

/// MusicXML lets these marks carry display text (`<hammer-on>H</hammer-on>`) or none; the text
/// is only a label, so both read to the same mark.
#[test]
fn marks_with_and_without_display_text_read_alike() {
    use acorde_core::GuitarTechnique;
    for (label, text) in [("empty", None), ("labelled", Some("x"))] {
        let mark = |name: &str, attributes: &str| match text {
            None => format!("<{name} {attributes}/>"),
            Some(text) => format!("<{name} {attributes}>{text}</{name}>"),
        };
        let cases = [
            ("glissando", false, GuitarTechnique::Slide),
            ("slide", false, GuitarTechnique::Slide),
            ("hammer-on", true, GuitarTechnique::HammerOn),
            ("pull-off", true, GuitarTechnique::PullOff),
        ];
        for (name, technical, technique) in cases {
            let wrap = |inner: String| {
                if technical {
                    format!("<technical>{inner}</technical>")
                } else {
                    inner
                }
            };
            let xml = two_notes(
                &wrap(mark(name, r#"type="start" number="1""#)),
                &wrap(mark(name, r#"type="stop" number="1""#)),
                "",
            );
            let score = crate::parse_musicxml(&xml).unwrap_or_else(|e| panic!("{name}: {e}"));
            let notes = &score.parts[0].staves[0].measures[0].voices[0];
            if name == "glissando" {
                assert!(notes[0].glissando_start, "{label} {name}");
            } else {
                assert_eq!(notes[0].guitar_technique, Some(technique), "{label} {name}");
            }
        }
        // The text of a measure repeat is its length; an empty one repeats one measure.
        let repeat = match text {
            None => r#"<measure-repeat type="start"/>"#.to_string(),
            Some(_) => r#"<measure-repeat type="start">1</measure-repeat>"#.to_string(),
        };
        let score = crate::parse_musicxml(&two_notes("", "", &repeat)).unwrap();
        assert_eq!(
            score.parts[0].staves[0].measures[1].measure_repeat,
            Some(1),
            "{label} measure-repeat"
        );
    }
}

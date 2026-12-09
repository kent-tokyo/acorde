mod attributes;
pub(crate) mod mxl;
mod parser;
mod serializer;
mod strict;

pub use mxl::parse_mxl;
pub(crate) use mxl::read_mxl_score;
pub use parser::parse_musicxml;
pub(crate) use parser::parse_musicxml_collecting;
pub use serializer::{serialize_musicxml, serialize_musicxml_with_auto_beams};
pub use strict::MusicXmlParseOptions;

/// Parse MusicXML text with options. With default options this is [`parse_musicxml`]; with
/// [`MusicXmlParseOptions::strict`] it fails with [`Error::Strict`](crate::Error::Strict),
/// listing every unsupported element, lossy construct, and malformed value with its line and
/// column, instead of importing what it can.
///
/// ```
/// use acorde_io::{Error, musicxml::{MusicXmlParseOptions, parse_musicxml_with_options}};
///
/// let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1">
///   <part-name>P</part-name></score-part></part-list><part id="P1"><measure number="1">
///   <attributes><divisions>1</divisions></attributes>
///   <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration>
///   <type>whole</type><notehead-text>x</notehead-text></note></measure></part></score-partwise>"#;
///
/// assert!(parse_musicxml_with_options(xml, &MusicXmlParseOptions::default()).is_ok());
/// let options = MusicXmlParseOptions::new().with_strict(true);
/// let Err(Error::Strict(problems)) = parse_musicxml_with_options(xml, &options) else {
///     panic!("strict import must reject <notehead-text>");
/// };
/// assert_eq!(problems[0].code, "musicxml.unsupported-element");
/// assert_eq!((problems[0].line, problems[0].column), (Some(5), Some(21)));
/// ```
pub fn parse_musicxml_with_options(
    xml: &str,
    options: &MusicXmlParseOptions,
) -> Result<acorde_core::Score, crate::Error> {
    if !options.strict {
        return parse_musicxml(xml);
    }
    if xml.len() > parser::MAX_MUSICXML_BYTES {
        return Err(crate::Error::TooLarge(xml.len()));
    }
    let mut problems = strict::scan_diagnostics(xml);
    if problems
        .iter()
        .any(|problem| problem.code == "musicxml.malformed-xml")
    {
        return Err(crate::Error::Strict(problems));
    }
    problems.extend(loss_diagnostics(xml));
    let mut tolerated = Vec::new();
    match parse_musicxml_collecting(xml, &mut tolerated) {
        Ok(score) => {
            problems.extend(tolerated);
            problems.extend(deferred_tie_diagnostics(&score));
            strict::reject(problems)?;
            Ok(score)
        }
        // Unsupported content usually explains why the import failed, so report it first.
        Err(error) => {
            strict::reject(problems)?;
            Err(error)
        }
    }
}

/// Parse a compressed MusicXML (`.mxl`) archive with options; see
/// [`parse_musicxml_with_options`]. Line and column refer to the score document inside the
/// archive.
pub fn parse_mxl_with_options(
    data: &[u8],
    options: &MusicXmlParseOptions,
) -> Result<acorde_core::Score, crate::Error> {
    if !options.strict {
        return parse_mxl(data);
    }
    parse_musicxml_with_options(&read_mxl_score(data)?, options)
}

// MusicXML stores initial mix settings as percentages and degrees. MIDI CC7/CC10
// are seven-bit, so the conversion is intentionally quantized at the I/O edge.
fn volume_to_cc(value: &str) -> Option<u8> {
    let value = value.parse::<f64>().ok()?;
    (value.is_finite() && (0.0..=100.0).contains(&value))
        .then(|| (value * 127.0 / 100.0).round() as u8)
}

fn pan_to_cc(value: &str) -> Option<u8> {
    let value = value.parse::<f64>().ok()?;
    // MIDI pan cannot represent MusicXML's rear hemisphere (up to +/-180 degrees).
    (value.is_finite() && (-90.0..=90.0).contains(&value))
        .then(|| ((value + 90.0) * 127.0 / 180.0).round() as u8)
}

fn initial_mix_controller(part: &acorde_core::Part, controller: u8) -> Option<(usize, u8)> {
    part.midi_control_changes
        .iter()
        .enumerate()
        .filter(|(_, event)| {
            event.tick == 0 && event.channel == part.midi_channel && event.controller == controller
        })
        .map(|(index, event)| (index, event.value))
        .next_back()
}

/// Report MusicXML elements that are currently outside the canonical score subset.
pub fn loss_diagnostics(xml: &str) -> Vec<crate::Diagnostic> {
    let mut reader = quick_xml::reader::Reader::from_str(xml);
    let mut path = Vec::new();
    let mut diagnostics = Vec::new();
    let mut figured_bass: Option<(Vec<String>, bool, bool)> = None;
    let mut figured_bass_groups_in_measure = 0usize;
    let mut degree_context: Option<(Vec<String>, Option<String>, Option<String>)> = None;
    // Staff count declared by `<staves>` for the current part, if any.
    let mut declared_staves: Option<u16> = None;
    let lines = strict::LineIndex::new(xml);
    // The model keeps one key per measure, so a key change after a note in it is lost.
    let mut measure_has_note = false;
    loop {
        let offset = reader.buffer_position();
        let before = diagnostics.len();
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(event)) => {
                let name = String::from_utf8_lossy(event.name().as_ref()).into_owned();
                path.push(name.clone());
                if name == "part" {
                    declared_staves = None;
                }
                if name == "measure" {
                    figured_bass_groups_in_measure = 0;
                    measure_has_note = false;
                }
                if name == "note" {
                    measure_has_note = true;
                }
                if name == "key" && measure_has_note {
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.mid-measure-key",
                        "a key change after the first note of a measure replaces that measure's key; the earlier key of the measure is lost",
                    );
                    diagnostic.source_location = Some(format!("/{}", path.join("/")));
                    diagnostics.push(diagnostic);
                }
                if name == "figured-bass" {
                    figured_bass_groups_in_measure += 1;
                    if figured_bass_groups_in_measure > 1 {
                        let mut diagnostic = crate::Diagnostic::warning(
                            "musicxml.unsupported-detail.multiple-figured-bass-groups",
                            "Multiple figured-bass groups may lose positioning or extender details in unsupported exports",
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostics.push(diagnostic);
                    }
                    figured_bass = Some((path.clone(), false, false));
                } else if let Some((_, has_number, has_unsupported_child)) = figured_bass.as_mut() {
                    if name == "figure-number" {
                        *has_number = true;
                    } else if !matches!(
                        name.as_str(),
                        "figure" | "figure-alter" | "prefix" | "suffix"
                    ) {
                        *has_unsupported_child = true;
                    }
                }
                if name == "degree" {
                    degree_context = Some((path.clone(), None, None));
                }
                push_technique_detail_diagnostic(&name, &event, &path, &mut diagnostics);
                push_advanced_attribute_diagnostics(&event, &path, &mut diagnostics);
                push_unsupported_notation_diagnostic(&path, &mut diagnostics);
            }
            Ok(quick_xml::events::Event::Empty(event)) => {
                let name = String::from_utf8_lossy(event.name().as_ref()).into_owned();
                if let Some((_, has_number, has_unsupported_child)) = figured_bass.as_mut() {
                    if name == "figure-number" {
                        *has_number = true;
                    } else if !matches!(
                        name.as_str(),
                        "figure" | "figure-alter" | "prefix" | "suffix"
                    ) {
                        *has_unsupported_child = true;
                    }
                }
                if name == "figured-bass" {
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.unsupported-detail.figured-bass",
                        "MusicXML figured-bass is empty and has no displayable figure-number text",
                    );
                    let mut element_path = path.clone();
                    element_path.push(name.clone());
                    diagnostic.source_location = Some(format!("/{}", element_path.join("/")));
                    diagnostics.push(diagnostic);
                }
                push_technique_detail_diagnostic(&name, &event, &path, &mut diagnostics);
                let mut element_path = path.clone();
                element_path.push(name);
                push_advanced_attribute_diagnostics(&event, &element_path, &mut diagnostics);
                push_unsupported_notation_diagnostic(&element_path, &mut diagnostics);
            }
            Ok(quick_xml::events::Event::End(event)) => {
                if event.name().as_ref() == b"figured-bass"
                    && let Some((element_path, has_number, has_unsupported_child)) =
                        figured_bass.take()
                    && (!has_number || has_unsupported_child)
                {
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.unsupported-detail.figured-bass",
                        "MusicXML figured-bass contains structure outside the display-text subset",
                    );
                    diagnostic.source_location = Some(format!("/{}", element_path.join("/")));
                    diagnostics.push(diagnostic);
                }
                if event.name().as_ref() == b"degree"
                    && let Some((degree_path, value, degree_type)) = degree_context.take()
                {
                    if value.as_deref().is_none_or(|value| {
                        value
                            .parse::<u8>()
                            .ok()
                            .filter(|number| *number > 0)
                            .is_none()
                    }) {
                        let mut diagnostic = crate::Diagnostic::warning(
                            "musicxml.invalid-degree-value",
                            "MusicXML degree-value must be a positive integer representable by acorde",
                        );
                        diagnostic.source_location = Some(format!("/{}", degree_path.join("/")));
                        diagnostic.preserved_value = value;
                        diagnostics.push(diagnostic);
                    }
                    if let Some(degree_type) = degree_type
                        && !matches!(degree_type.as_str(), "add" | "alter" | "subtract")
                    {
                        let mut diagnostic = crate::Diagnostic::warning(
                            "musicxml.unsupported-degree-type",
                            "MusicXML degree-type is outside acorde's supported add/alter/subtract subset",
                        );
                        diagnostic.source_location = Some(format!("/{}", degree_path.join("/")));
                        diagnostic.preserved_value = Some(degree_type);
                        diagnostics.push(diagnostic);
                    }
                }
                path.pop();
            }
            Ok(quick_xml::events::Event::Text(event)) => {
                let value = String::from_utf8_lossy(event.as_ref());
                push_invalid_numeric_value_diagnostic(&path, value.trim(), &mut diagnostics);
                if value.trim() == "maxima"
                    && path.last().map(String::as_str) == Some("type")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("note")
                {
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.unsupported-note-type",
                        "a maxima is imported as a longa, half its length",
                    );
                    diagnostic.source_location = Some(format!("/{}", path.join("/")));
                    diagnostic.preserved_value = Some("maxima".to_string());
                    diagnostics.push(diagnostic);
                }
                if path.last().map(String::as_str) == Some("measure-repeat")
                    && value.trim().parse::<u8>().is_ok_and(|count| count > 1)
                {
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.unsupported-multi-measure-repeat",
                        "multi-measure repeat content is imported as written notes without the repeat sign",
                    );
                    diagnostic.source_location = Some(format!("/{}", path.join("/")));
                    diagnostic.preserved_value = Some(value.trim().to_string());
                    diagnostics.push(diagnostic);
                }
                push_staff_reference_diagnostic(
                    &path,
                    value.trim(),
                    &mut declared_staves,
                    &mut diagnostics,
                );
                if let Some(field @ ("string" | "fret")) = path.last().map(String::as_str) {
                    push_tablature_value_diagnostic(field, value.trim(), &path, &mut diagnostics);
                }
                if path.iter().rev().nth(1).map(String::as_str) == Some("midi-instrument") {
                    let (field, supported) = match path.last().map(String::as_str) {
                        Some("volume") => ("volume", volume_to_cc(value.trim()).is_some()),
                        Some("pan") => ("pan", pan_to_cc(value.trim()).is_some()),
                        _ => ("", true),
                    };
                    if !supported {
                        let mut diagnostic = crate::Diagnostic::warning(
                            "musicxml.unsupported-midi-mix-value",
                            format!(
                                "MusicXML midi-instrument {field} cannot be represented by MIDI CC"
                            ),
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.trim().to_string());
                        diagnostics.push(diagnostic);
                    }
                }
                if path.last().map(String::as_str) == Some("alter")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("pitch")
                {
                    let value = String::from_utf8_lossy(event.as_ref());
                    push_pitch_alter_diagnostic(value.trim(), &path, &mut diagnostics);
                }
                if path.last().map(String::as_str) == Some("function")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("harmony")
                    && String::from_utf8_lossy(event.as_ref()).trim().is_empty()
                {
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.invalid-harmony-function",
                        "MusicXML harmony function must not be empty",
                    );
                    diagnostic.source_location = Some(format!("/{}", path.join("/")));
                    diagnostic.preserved_value = Some(String::new());
                    diagnostics.push(diagnostic);
                }
                if let Some((_, value, degree_type)) = degree_context.as_mut() {
                    match path.last().map(String::as_str) {
                        Some("degree-value") => {
                            *value = Some(String::from_utf8_lossy(event.as_ref()).into_owned())
                        }
                        Some("degree-type") => {
                            *degree_type =
                                Some(String::from_utf8_lossy(event.as_ref()).into_owned())
                        }
                        _ => {}
                    }
                }
            }
            Ok(quick_xml::events::Event::Eof) | Err(_) => break,
            _ => {}
        }
        lines.stamp(&mut diagnostics[before..], offset);
    }
    diagnostics
}

/// Report ties whose written stop follows a gap. Playback intentionally does not
/// merge such ties without an explicit deferred-tie representation.
pub(crate) fn deferred_tie_diagnostics(score: &acorde_core::Score) -> Vec<crate::Diagnostic> {
    use std::collections::HashMap;
    let mut diagnostics = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for voice_index in 0..4 {
                let mut pending: HashMap<i32, (f64, String)> = HashMap::new();
                let mut measure_start = 0.0;
                for (measure_index, measure) in staff.measures.iter().enumerate() {
                    let mut onset = measure_start;
                    for (note_index, note) in measure.voices[voice_index].iter().enumerate() {
                        if note.is_grace || note.is_cue {
                            continue;
                        }
                        for (pitch_index, pitch) in note.pitches.iter().enumerate() {
                            let key = pitch.to_midi_cents();
                            let previous = pending.remove(&key);
                            if note.pitch_tie_end(pitch_index)
                                && let Some((expected, start)) = previous
                                && onset > expected + 1e-7
                                && diagnostics.len() < 1024
                            {
                                let mut diagnostic = crate::Diagnostic::warning(
                                    "musicxml.noncontiguous-tie",
                                    "the tie has intervening time; playback keeps separate attacks unless a deferred tie is represented explicitly",
                                );
                                diagnostic.source_location = Some(start);
                                diagnostic.preserved_value = Some(format!(
                                    "stop=/score/part/{}/staff/{}/measure/{}/voice/{}/note/{}",
                                    part_index + 1,
                                    staff_index + 1,
                                    measure_index + 1,
                                    voice_index + 1,
                                    note_index + 1
                                ));
                                diagnostics.push(diagnostic);
                            }
                            if note.pitch_tie_start(pitch_index) {
                                pending.insert(
                                    key,
                                    (
                                        onset + note.beats(),
                                        format!(
                                            "/score/part/{}/staff/{}/measure/{}/voice/{}/note/{}",
                                            part_index + 1,
                                            staff_index + 1,
                                            measure_index + 1,
                                            voice_index + 1,
                                            note_index + 1
                                        ),
                                    ),
                                );
                            }
                        }
                        onset += note.beats();
                    }
                    measure_start += score.playback_measure_beats(measure_index);
                }
            }
        }
    }
    diagnostics
}

/// Report notation that the parser does not model instead of dropping it silently: measure and
/// beat repeats and slash notation (their measures would otherwise read as rests), lyric extender
/// lines and elisions, dashed text lines and brackets, non-arpeggio brackets, and chord-diagram
/// frames. `path` ends with the element itself.
fn push_unsupported_notation_diagnostic(path: &[String], diagnostics: &mut Vec<crate::Diagnostic>) {
    let [.., parent, name] = path else {
        return;
    };
    let unsupported = matches!(
        (parent.as_str(), name.as_str()),
        ("measure-style", "beat-repeat" | "slash")
            | ("direction-type", "bracket")
            | ("notations", "non-arpeggiate")
            | ("harmony", "frame")
            | (
                "articulations",
                "detached-legato" | "spiccato" | "stress" | "unstress" | "soft-accent"
            )
            | (
                "harmonic",
                "artificial" | "base-pitch" | "touching-pitch" | "sounding-pitch"
            )
    );
    // Dynamics beyond the model's range are imported as the nearest supported one.
    let clamped = match (parent.as_str(), name.as_str()) {
        ("dynamics", "ppppp" | "pppppp") => Some("pppp"),
        ("dynamics", "fffff" | "ffffff") => Some("ffff"),
        ("dynamics", "rf") => Some("rfz"),
        _ => None,
    };
    if let Some(nearest) = clamped {
        let mut diagnostic = crate::Diagnostic::warning(
            "musicxml.approximated-dynamic",
            format!("MusicXML dynamic '{name}' is imported as '{nearest}'"),
        );
        diagnostic.source_location = Some(format!("/{}", path.join("/")));
        diagnostic.preserved_value = Some(name.clone());
        diagnostics.push(diagnostic);
    }
    if unsupported {
        let mut diagnostic = crate::Diagnostic::warning(
            format!("musicxml.unsupported-element.{name}"),
            format!("MusicXML element '{name}' is outside acorde's supported subset"),
        );
        diagnostic.source_location = Some(format!("/{}", path.join("/")));
        diagnostics.push(diagnostic);
    }
}

/// Record a part's `<staves>` declaration and diagnose note staff references beyond it. Without a
/// declaration, a note on an undeclared staff keeps the legacy cross-staff placement path.
fn push_staff_reference_diagnostic(
    path: &[String],
    value: &str,
    declared_staves: &mut Option<u16>,
    diagnostics: &mut Vec<crate::Diagnostic>,
) {
    let parent = path.iter().rev().nth(1).map(String::as_str);
    match (path.last().map(String::as_str), parent) {
        (Some("staves"), Some("attributes")) => {
            if let Ok(count) = value.parse::<u16>()
                && (1..=32).contains(&count)
            {
                *declared_staves = Some(count);
            }
        }
        (Some("staff"), Some("note")) => {
            let (Some(declared), Ok(staff)) = (*declared_staves, value.parse::<u16>()) else {
                return;
            };
            if staff > declared {
                let mut diagnostic = crate::Diagnostic::warning(
                    "musicxml.undeclared-staff-reference",
                    format!(
                        "MusicXML note references staff {staff}, but the part declares {declared} staves"
                    ),
                );
                diagnostic.source_location = Some(format!("/{}", path.join("/")));
                diagnostic.preserved_value = Some(value.to_string());
                diagnostics.push(diagnostic);
            }
        }
        _ => {}
    }
}

fn push_invalid_numeric_value_diagnostic(
    path: &[String],
    value: &str,
    diagnostics: &mut Vec<crate::Diagnostic>,
) {
    let Some(field) = path.last().map(String::as_str) else {
        return;
    };
    let valid = match field {
        // A zero-length <forward>/<backup> moves nothing and loses nothing.
        "duration"
            if matches!(
                path.iter().rev().nth(1).map(String::as_str),
                Some("forward" | "backup")
            ) =>
        {
            value.parse::<u32>().is_ok()
        }
        "divisions" | "duration" => value.parse::<u32>().is_ok_and(|number| number > 0),
        // A voice name that is not a number is imported (`musicxml.named-voice`).
        "voice" => value.parse::<i64>().map_or(!value.is_empty(), |number| {
            (1..=1_000_000).contains(&number)
        }),
        "staff" | "staves" => value
            .parse::<u16>()
            .is_ok_and(|number| (1..=32).contains(&number)),
        "octave" | "tuning-octave" => value.parse::<i8>().is_ok(),
        "tuning-alter" => value
            .parse::<i8>()
            .is_ok_and(|alter| (-2..=2).contains(&alter)),
        "multiple-rest" => value.parse::<u16>().is_ok_and(|number| number > 0),
        "capo" => value.parse::<u8>().is_ok(),
        _ => true,
    };
    if valid {
        return;
    }
    let mut diagnostic = crate::Diagnostic::warning(
        "musicxml.invalid-numeric-value",
        format!("MusicXML {field} value cannot be represented by the canonical parser"),
    );
    diagnostic.source_location = Some(format!("/{}", path.join("/")));
    diagnostic.preserved_value = Some(value.to_string());
    diagnostics.push(diagnostic);
}

fn push_technique_detail_diagnostic<'a>(
    name: &str,
    event: &quick_xml::events::BytesStart<'a>,
    path: &[String],
    diagnostics: &mut Vec<crate::Diagnostic>,
) {
    let Some(technique) = matches!(name, "slide" | "hammer-on" | "pull-off").then_some(name) else {
        return;
    };
    let Some((attribute, value)) = event.attributes().flatten().find_map(|attribute| {
        (attribute.key.as_ref() == b"type").then(|| {
            (
                "type",
                String::from_utf8_lossy(attribute.value.as_ref()).into_owned(),
            )
        })
    }) else {
        return;
    };
    if value == "start" {
        return;
    }
    let mut diagnostic = crate::Diagnostic::warning(
        format!("musicxml.unsupported-detail.{technique}-{attribute}"),
        format!(
            "MusicXML {technique} type '{value}' is not represented by the canonical guitar technique model"
        ),
    );
    let mut element_path = path.to_vec();
    if element_path.last().map(String::as_str) != Some(name) {
        element_path.push(name.to_string());
    }
    diagnostic.source_location = Some(format!("/{}", element_path.join("/")));
    diagnostic.preserved_value = Some(value);
    diagnostics.push(diagnostic);
}

fn push_advanced_attribute_diagnostics(
    event: &quick_xml::events::BytesStart<'_>,
    path: &[String],
    diagnostics: &mut Vec<crate::Diagnostic>,
) {
    for attribute in event.attributes().flatten() {
        let key = String::from_utf8_lossy(attribute.key.as_ref());
        if key.starts_with("xmlns") {
            continue;
        }
        let value = String::from_utf8_lossy(attribute.value.as_ref()).into_owned();
        let (code, message) = match key.as_ref() {
            "placement" if path.last().map(String::as_str) == Some("direction") => {
                if matches!(value.as_str(), "above" | "below") {
                    continue;
                }
                (
                    "musicxml.invalid-direction-placement",
                    "MusicXML direction placement is not above or below; the original value is preserved",
                )
            }
            "placement" if path.last().map(String::as_str) == Some("lyric") => {
                if value == "below" {
                    continue;
                }
                if value == "above" {
                    (
                        "musicxml.lyric-above-rendering-unsupported",
                        "the above placement is retained in the score and MusicXML; measured print support is partial, and other SVG rendering still places lyrics below",
                    )
                } else {
                    (
                        "musicxml.invalid-lyric-placement",
                        "MusicXML lyric placement must be above or below; the value cannot be preserved",
                    )
                }
            }
            "default-x" | "default-y" | "relative-x" | "relative-y"
                if path.last().map(String::as_str) == Some("note") =>
            {
                if value.parse::<f64>().is_ok_and(|number| number.is_finite()) {
                    continue;
                }
                (
                    "musicxml.invalid-note-placement",
                    "MusicXML note placement is not a finite number; the value cannot be applied",
                )
            }
            "print-object" if path.last().map(String::as_str) == Some("time") => {
                if matches!(value.as_str(), "yes" | "no") {
                    continue;
                }
                (
                    "musicxml.invalid-time-visibility",
                    "MusicXML time print-object must be yes or no; the value cannot be preserved",
                )
            }
            "default-x" | "default-y" | "relative-x" | "relative-y" => (
                "musicxml.unsupported-placement-attribute",
                "MusicXML placement attribute is outside the canonical score model",
            ),
            "font-family" | "font-style" | "font-size" | "font-weight" | "color"
            | "print-object" | "print-spacing" => (
                "musicxml.unsupported-render-attribute",
                "MusicXML rendering attribute is outside the canonical score model",
            ),
            _ if key.contains(':') => (
                "musicxml.unsupported-vendor-attribute",
                "MusicXML namespaced vendor attribute is outside the canonical score model",
            ),
            _ => continue,
        };
        let mut diagnostic = crate::Diagnostic::warning(code, message);
        diagnostic.source_location = Some(format!("/{}@{}", path.join("/"), key));
        diagnostic.preserved_value = Some(value);
        diagnostics.push(diagnostic);
    }
}

fn push_tablature_value_diagnostic(
    field: &str,
    value: &str,
    path: &[String],
    diagnostics: &mut Vec<crate::Diagnostic>,
) {
    if !path.iter().any(|element| element == "technical") {
        return;
    }
    let valid = match field {
        "string" => value.parse::<u8>().is_ok_and(|string| string > 0),
        "fret" => value.parse::<u8>().is_ok(),
        _ => true,
    };
    if valid {
        return;
    }
    let mut diagnostic = crate::Diagnostic::warning(
        "musicxml.invalid-tablature-position",
        format!("MusicXML technical {field} is outside the supported tablature value range"),
    );
    diagnostic.source_location = Some(format!("/{}", path.join("/")));
    diagnostic.preserved_value = Some(value.to_string());
    diagnostics.push(diagnostic);
}

fn push_pitch_alter_diagnostic(
    value: &str,
    path: &[String],
    diagnostics: &mut Vec<crate::Diagnostic>,
) {
    let representable = value.parse::<f64>().ok().is_some_and(|alter| {
        alter.is_finite() && (-127.0..=127.0).contains(&alter) && {
            let semitones = alter.trunc();
            let cents = ((alter - semitones) * 100.0).round();
            (-99.0..=99.0).contains(&cents) && (semitones + cents / 100.0 - alter).abs() < 1.0e-9
        }
    });
    if representable {
        return;
    }
    let mut diagnostic = crate::Diagnostic::warning(
        "musicxml.lossy-pitch-alter",
        "MusicXML pitch alter is invalid or cannot be represented exactly by integer semitones plus cents",
    );
    diagnostic.source_location = Some(format!("/{}", path.join("/")));
    diagnostic.preserved_value = Some(value.to_string());
    diagnostics.push(diagnostic);
}

/// Report canonical score fields that the MusicXML serializer cannot represent.
pub fn export_loss_diagnostics(score: &acorde_core::Score) -> Vec<crate::Diagnostic> {
    let mut diagnostics = Vec::new();
    // With an opening tempo mark the serializer writes only the mark, and import takes the
    // default tempo solely from a bare first-bar `<sound tempo>`, so a non-default value is lost.
    let opening_mark = score.parts.iter().any(|part| {
        part.staves
            .first()
            .and_then(|staff| staff.measures.first())
            .is_some_and(|measure| measure.tempo.is_some() || measure.metronome_mark.is_some())
    });
    let default_tempo = acorde_core::ScoreSettings::default().tempo_bpm;
    if opening_mark && score.settings.tempo_bpm != default_tempo {
        let mut diagnostic = crate::Diagnostic::warning(
            "musicxml.export-shadowed-default-tempo",
            "the score default tempo is not written when the first measure has its own tempo mark; it re-imports as the default",
        );
        diagnostic.source_location = Some("/score/settings/tempo_bpm".to_string());
        diagnostic.preserved_value = Some(score.settings.tempo_bpm.to_string());
        diagnostics.push(diagnostic);
    }
    for (view_index, view) in score.views.iter().enumerate() {
        let mut diagnostic = crate::Diagnostic::warning(
            "musicxml.export-unsupported-score-view",
            "linked score views are retained in acorde JSON but MusicXML export contains shared score content only",
        );
        diagnostic.source_location = Some(format!("/score/views/{}", view_index + 1));
        diagnostic.preserved_value = Some(format!("id={};name={}", view.id, view.name));
        diagnostics.push(diagnostic);
    }
    for (override_index, override_) in score.object_style_overrides.iter().enumerate() {
        let mut diagnostic = crate::Diagnostic::warning(
            "musicxml.export-unsupported-object-style-override",
            "object-attached typed style overrides are retained in acorde JSON but not represented by MusicXML export",
        );
        diagnostic.source_location = Some(format!(
            "/score/object-style-overrides/{}",
            override_index + 1
        ));
        diagnostic.preserved_value = Some(format!(
            "target={:?};property={:?};value={}",
            override_.target, override_.property, override_.value
        ));
        diagnostics.push(diagnostic);
    }
    for (definition_index, definition) in score.chord_definitions.iter().enumerate() {
        let mut diagnostic = crate::Diagnostic::warning(
            "musicxml.export-unsupported-mei-chord-definition",
            "MEI chord definition is not represented by MusicXML export",
        );
        diagnostic.source_location =
            Some(format!("/score/chord-definitions/{}", definition_index + 1));
        diagnostic.preserved_value = definition
            .id
            .clone()
            .or_else(|| definition.label.clone())
            .or_else(|| Some("present".to_string()));
        diagnostics.push(diagnostic);
    }
    for (part_index, part) in score.parts.iter().enumerate() {
        if let Some(last) = part.staves.first().and_then(|staff| staff.measures.last())
            && (last.system_break || last.page_break)
        {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.export-trailing-print-break",
                "a break after the final measure has no following MusicXML measure on which to write a print directive",
            );
            diagnostic.source_location =
                Some(format!("/score/part/{}/final-measure", part_index + 1));
            diagnostic.preserved_value = Some(format!(
                "system={};page={}",
                last.system_break, last.page_break
            ));
            diagnostics.push(diagnostic);
        }
        if part.staff_groups.len() > 1
            || part
                .staff_groups
                .first()
                .is_some_and(|g| !g.barlines_connect)
        {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.export-part-staff-groups-incomplete",
                "only the first staff connector is exported; its independent barline setting is not represented",
            );
            diagnostic.source_location =
                Some(format!("/score/part/{}/staff-groups", part_index + 1));
            diagnostic.preserved_value = Some(format!("groups={}", part.staff_groups.len()));
            diagnostics.push(diagnostic);
        }
        let partial_count = part
            .staves
            .iter()
            .flat_map(|staff| &staff.measures)
            .flat_map(|measure| &measure.voices)
            .flatten()
            .flat_map(|note| &note.pitch_incoming_partial_ties)
            .filter(|&&incoming| incoming)
            .count();
        if partial_count > 0 {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.export-unsupported-incoming-partial-tie",
                "MusicXML export does not preserve incoming partial ties across jumps",
            );
            diagnostic.source_location = Some(format!(
                "/score/part/{}/incoming-partial-ties",
                part_index + 1
            ));
            diagnostic.preserved_value = Some(partial_count.to_string());
            diagnostics.push(diagnostic);
        }
        let switch_count: usize = part
            .staves
            .iter()
            .flat_map(|staff| &staff.measures)
            .map(|measure| measure.channel_switches.len())
            .sum();
        if !part.named_channels.is_empty() || switch_count > 0 {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.export-unsupported-named-channels",
                "MusicXML export does not preserve named instrument channels or voice switches",
            );
            diagnostic.source_location =
                Some(format!("/score/part/{}/named-channels", part_index + 1));
            diagnostic.preserved_value = Some(format!(
                "channels={},switches={switch_count}",
                part.named_channels.len()
            ));
            diagnostics.push(diagnostic);
        }
        for (instrument_index, instrument) in part.percussion_instruments.iter().enumerate() {
            let mut preserved = Vec::new();
            if let Some(position) = instrument.staff_position {
                preserved.push(format!("staff_position={position}"));
            }
            if let Some(notehead) = &instrument.notehead {
                preserved.push(format!("notehead={notehead:?}"));
            }
            if let Some(voice) = instrument.preferred_voice {
                preserved.push(format!("preferred_voice={voice}"));
            }
            if !instrument.techniques.is_empty() {
                preserved.push(format!("techniques={}", instrument.techniques.join(",")));
            }
            if !preserved.is_empty() {
                let mut diagnostic = crate::Diagnostic::warning(
                    "musicxml.export-unsupported-percussion-kit-notation",
                    "percussion-kit notation defaults are retained in acorde JSON but not represented by MusicXML score-instrument export",
                );
                diagnostic.source_location = Some(format!(
                    "/score/part/{}/percussion-instrument/{}/notation",
                    part_index + 1,
                    instrument_index + 1
                ));
                diagnostic.preserved_value = Some(preserved.join(";"));
                diagnostics.push(diagnostic);
            }
        }
        for (staff_index, staff) in part.staves.iter().enumerate() {
            if staff.presentation.tablature_fret_mark_style
                != acorde_core::TablatureFretMarkStyle::Arabic
            {
                let mut diagnostic = crate::Diagnostic::warning(
                    "musicxml.export-unsupported-tablature-fret-mark-style",
                    "non-Arabic tablature fret-mark styles are retained in acorde JSON but not represented by MusicXML export",
                );
                diagnostic.source_location = Some(format!(
                    "/score/part/{}/staff/{}/presentation/tablature-fret-mark-style",
                    part_index + 1,
                    staff_index + 1
                ));
                diagnostic.preserved_value = Some(format!(
                    "{:?}",
                    staff.presentation.tablature_fret_mark_style
                ));
                diagnostics.push(diagnostic);
            }
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (figure_index, figure) in measure
                    .figured_bass
                    .iter()
                    .enumerate()
                    // Positioned groups carry their own extend types into the export.
                    .filter(|(_, figure)| figure.extender && measure.figured_bass_groups.is_empty())
                {
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.export-unsupported-figured-bass-extender",
                        "figured-bass extender is not represented by MusicXML export",
                    );
                    diagnostic.source_location = Some(format!(
                        "/score/part/{}/staff/{}/measure/{}/figured-bass/{}",
                        part_index + 1,
                        staff_index + 1,
                        measure_index + 1,
                        figure_index + 1
                    ));
                    diagnostic.preserved_value = Some(figure.number.clone());
                    diagnostics.push(diagnostic);
                }
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        if let Some(end) = note
                            .chord_symbol
                            .as_ref()
                            .and_then(|chord| chord.range_end.as_ref())
                        {
                            let mut diagnostic = crate::Diagnostic::warning(
                                "musicxml.export-unsupported-harmony-range",
                                "harmony range endpoint is not represented by MusicXML export",
                            );
                            diagnostic.source_location = Some(format!(
                                "/score/part/{}/staff/{}/measure/{}/voice/{}/note/{}/chord-symbol/harm@end",
                                part_index + 1,
                                staff_index + 1,
                                measure_index + 1,
                                voice_index + 1,
                                note_index + 1
                            ));
                            diagnostic.preserved_value = Some(format!(
                                "{}:{}:{}:{}:{}",
                                end.part, end.staff, end.measure, end.voice, end.note
                            ));
                            diagnostics.push(diagnostic);
                        }
                        if let Some(harmony_type) = note
                            .chord_symbol
                            .as_ref()
                            .and_then(|chord| chord.harmony_type.as_ref())
                        {
                            let mut diagnostic = crate::Diagnostic::warning(
                                "musicxml.export-unsupported-mei-harmony-type",
                                "MEI harm@type is not represented by MusicXML export",
                            );
                            diagnostic.source_location = Some(format!(
                                "/score/part/{}/staff/{}/measure/{}/voice/{}/note/{}/chord-symbol/harm@type",
                                part_index + 1,
                                staff_index + 1,
                                measure_index + 1,
                                voice_index + 1,
                                note_index + 1
                            ));
                            diagnostic.preserved_value = Some(harmony_type.clone());
                            diagnostics.push(diagnostic);
                        }
                        let Some(chord_ref) = note
                            .chord_symbol
                            .as_ref()
                            .and_then(|chord| chord.chord_ref.as_ref())
                        else {
                            continue;
                        };
                        let mut diagnostic = crate::Diagnostic::warning(
                            "musicxml.export-unsupported-mei-chordref",
                            "MEI harm@chordref is not represented by MusicXML export",
                        );
                        diagnostic.source_location = Some(format!(
                            "/score/part/{}/staff/{}/measure/{}/voice/{}/note/{}/chord-symbol/harm@chordref",
                            part_index + 1,
                            staff_index + 1,
                            measure_index + 1,
                            voice_index + 1,
                            note_index + 1
                        ));
                        diagnostic.preserved_value = Some(chord_ref.clone());
                        diagnostics.push(diagnostic);
                    }
                }
            }
        }
        for (bend_index, bend) in part.midi_pitch_bends.iter().enumerate() {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.export-unsupported-midi-pitch-bend",
                "MIDI pitch-bend is not represented by MusicXML export",
            );
            diagnostic.source_location = Some(format!(
                "/score/part/{}/midi-pitch-bend/{}",
                part_index + 1,
                bend_index + 1
            ));
            diagnostic.preserved_value = Some(format!(
                "tick={},channel={},value={}",
                bend.tick, bend.channel, bend.value
            ));
            diagnostics.push(diagnostic);
        }
        for (event_index, event) in part.midi_control_changes.iter().enumerate() {
            if matches!(event.controller, 7 | 10)
                && initial_mix_controller(part, event.controller)
                    .is_some_and(|(index, _)| index == event_index)
            {
                continue;
            }
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.export-unsupported-midi-control-change",
                "MIDI control-change is not represented by MusicXML export",
            );
            diagnostic.source_location = Some(format!(
                "/score/part/{}/midi-control-change/{}",
                part_index + 1,
                event_index + 1
            ));
            diagnostic.preserved_value = Some(format!(
                "tick={},channel={},controller={},value={}",
                event.tick, event.channel, event.controller, event.value
            ));
            diagnostics.push(diagnostic);
        }
        for (event_index, event) in part.midi_program_changes.iter().enumerate() {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.export-unsupported-midi-program-change",
                "MIDI program-change event is not represented by MusicXML export",
            );
            diagnostic.source_location = Some(format!(
                "/score/part/{}/midi-program-change/{}",
                part_index + 1,
                event_index + 1
            ));
            diagnostic.preserved_value = Some(format!(
                "tick={},channel={},program={}",
                event.tick, event.channel, event.program
            ));
            diagnostics.push(diagnostic);
        }
        for (event_index, event) in part.midi_aftertouch.iter().enumerate() {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.export-unsupported-midi-aftertouch",
                "MIDI aftertouch is not represented by MusicXML export",
            );
            diagnostic.source_location = Some(format!(
                "/score/part/{}/midi-aftertouch/{}",
                part_index + 1,
                event_index + 1
            ));
            diagnostic.preserved_value = Some(format!(
                "tick={},channel={},key={:?},value={}",
                event.tick, event.channel, event.key, event.value
            ));
            diagnostics.push(diagnostic);
        }
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        if note.guitar_bend_curve.is_empty() {
                            continue;
                        }
                        let mut diagnostic = crate::Diagnostic::warning(
                            "musicxml.export-unsupported-guitar-bend-curve",
                            "multi-point guitar bend curves are retained in acorde JSON but cannot be represented by the MusicXML bend subset",
                        );
                        diagnostic.source_location = Some(format!(
                            "/score/part/{}/staff/{}/measure/{}/voice/{}/note/{}/guitar-bend-curve",
                            part_index + 1,
                            staff_index + 1,
                            measure_index + 1,
                            voice_index + 1,
                            note_index + 1
                        ));
                        diagnostic.preserved_value = Some(format!("{:?}", note.guitar_bend_curve));
                        diagnostics.push(diagnostic);
                    }
                }
                if let Some(target_bpm) = measure.tempo_ramp_to {
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.export-unsupported-tempo-ramp",
                        "measure-local tempo ramps are retained in acorde JSON but not represented by MusicXML export",
                    );
                    diagnostic.source_location = Some(format!(
                        "/score/part/{}/staff/{}/measure/{}/tempo-ramp-to",
                        part_index + 1,
                        staff_index + 1,
                        measure_index + 1
                    ));
                    diagnostic.preserved_value = Some(target_bpm.to_string());
                    diagnostics.push(diagnostic);
                }
            }
        }
    }
    diagnostics
}

#[cfg(test)]
mod tests {
    use super::{export_loss_diagnostics, loss_diagnostics};
    use acorde_core::{Score, ScoreView};

    #[test]
    fn export_loss_report_flags_default_tempo_shadowed_by_opening_mark() {
        let code = "musicxml.export-shadowed-default-tempo";
        let mut score = Score::new("Tempo", 97, 4, 4, 0, 1);
        let has_code = |score: &Score| {
            export_loss_diagnostics(score)
                .iter()
                .any(|diagnostic| diagnostic.code == code)
        };
        assert!(!has_code(&score), "a bare default tempo is written");
        score.parts[0].staves[0].measures[0].tempo = Some(80);
        assert!(has_code(&score));
        let xml = crate::serialize_musicxml(&score).expect("serialize");
        let reopened = crate::parse_musicxml(&xml).expect("parse");
        assert_ne!(
            reopened.settings.tempo_bpm, 97,
            "the reported value is really lost"
        );
        score.settings.tempo_bpm = 120;
        assert!(!has_code(&score), "the default re-imports unchanged");
    }

    #[test]
    fn export_loss_report_locates_linked_score_views() {
        let mut score = Score::new("Views", 120, 4, 4, 0, 1);
        score
            .views
            .push(ScoreView::linked_part("piano", "Piano", 0));
        let diagnostic = export_loss_diagnostics(&score)
            .into_iter()
            .find(|diagnostic| diagnostic.code == "musicxml.export-unsupported-score-view")
            .expect("linked-view diagnostic");
        assert_eq!(
            diagnostic.source_location.as_deref(),
            Some("/score/views/1")
        );
        assert_eq!(
            diagnostic.preserved_value.as_deref(),
            Some("id=piano;name=Piano")
        );
    }

    #[test]
    fn note_staff_beyond_declared_staves_is_source_diagnosed() {
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>2</staves></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type><staff>3</staff></note></measure></part></score-partwise>"#;
        let diagnostics = loss_diagnostics(xml);
        let diagnostic = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == "musicxml.undeclared-staff-reference")
            .expect("undeclared staff reference is diagnosed");
        assert_eq!(diagnostic.preserved_value.as_deref(), Some("3"));
        assert_eq!(
            diagnostic.source_location.as_deref(),
            Some("/score-partwise/part/measure/note/staff")
        );

        let undeclared = xml.replace("<staves>2</staves>", "");
        assert!(
            !loss_diagnostics(&undeclared)
                .iter()
                .any(|diagnostic| diagnostic.code == "musicxml.undeclared-staff-reference")
        );
        let invalid = xml.replace("<staves>2</staves>", "<staves>0</staves>");
        assert!(loss_diagnostics(&invalid).iter().any(|diagnostic| {
            diagnostic.code == "musicxml.invalid-numeric-value"
                && diagnostic.preserved_value.as_deref() == Some("0")
        }));
    }

    #[test]
    fn fractional_pitch_alter_is_diagnosed_when_not_exactly_representable() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><note><pitch><step>C</step><alter>0.255</alter><octave>4</octave></pitch><duration>1</duration></note></measure></part></score-partwise>"#;
        let diagnostics = loss_diagnostics(xml);
        assert!(diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "musicxml.lossy-pitch-alter"
                && diagnostic.preserved_value.as_deref() == Some("0.255")
        }));
    }

    #[test]
    fn integer_and_cent_pitch_alter_is_not_diagnosed() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><note><pitch><step>C</step><alter>-1.25</alter><octave>4</octave></pitch><duration>1</duration></note></measure></part></score-partwise>"#;
        assert!(
            !loss_diagnostics(xml)
                .iter()
                .any(|diagnostic| diagnostic.code == "musicxml.lossy-pitch-alter")
        );
    }

    #[test]
    fn empty_harmony_function_is_source_diagnosed() {
        let xml = r#"<score-partwise><part><measure><harmony><function> </function></harmony></measure></part></score-partwise>"#;
        let diagnostics = loss_diagnostics(xml);
        assert!(diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "musicxml.invalid-harmony-function"
                && diagnostic
                    .source_location
                    .as_deref()
                    .is_some_and(|path| path.ends_with("/harmony/function"))
        }));
    }

    #[test]
    fn invalid_numeric_parser_defaults_are_source_diagnosed() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure><attributes><divisions>0</divisions></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>bad</duration><voice>1000001</voice></note></measure></part></score-partwise>"#;
        let diagnostics = loss_diagnostics(xml);
        for (field, value) in [
            ("divisions", "0"),
            ("duration", "bad"),
            ("voice", "1000001"),
        ] {
            assert!(
                diagnostics.iter().any(|diagnostic| {
                    diagnostic.code == "musicxml.invalid-numeric-value"
                        && diagnostic.preserved_value.as_deref() == Some(value)
                        && diagnostic
                            .source_location
                            .as_deref()
                            .is_some_and(|path| path.ends_with(field))
                }),
                "missing diagnostic for {field}"
            );
        }
    }

    #[test]
    fn advanced_placement_render_and_vendor_attributes_are_source_diagnosed() {
        let xml = r#"<score-partwise xmlns:vendor="urn:vendor"><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><note default-x="12.5" print-object="no" vendor:foo="bar"><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration></note></measure></part></score-partwise>"#;
        let diagnostics = loss_diagnostics(xml);
        for (code, suffix, value) in [
            (
                "musicxml.unsupported-render-attribute",
                "note@print-object",
                "no",
            ),
            (
                "musicxml.unsupported-vendor-attribute",
                "note@vendor:foo",
                "bar",
            ),
        ] {
            assert!(
                diagnostics.iter().any(|diagnostic| {
                    diagnostic.code == code
                        && diagnostic
                            .source_location
                            .as_deref()
                            .is_some_and(|path| path.ends_with(suffix))
                        && diagnostic.preserved_value.as_deref() == Some(value)
                }),
                "missing value/path for {code}"
            );
        }
        assert!(!diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "musicxml.unsupported-placement-attribute"
                && diagnostic
                    .source_location
                    .as_deref()
                    .is_some_and(|path| path.ends_with("note@default-x"))
        }));
    }

    #[test]
    fn invalid_note_placement_is_source_diagnosed() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><note default-y="NaN"><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration></note></measure></part></score-partwise>"#;
        let diagnostics = loss_diagnostics(xml);
        assert!(diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "musicxml.invalid-note-placement"
                && diagnostic
                    .source_location
                    .as_deref()
                    .is_some_and(|path| path.ends_with("note@default-y"))
                && diagnostic.preserved_value.as_deref() == Some("NaN")
        }));
    }

    #[test]
    fn invalid_direction_placement_is_source_diagnosed_without_rejecting_input() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><direction placement="sideways"><direction-type><words>dolce</words></direction-type></direction></measure></part></score-partwise>"#;
        let diagnostics = loss_diagnostics(xml);
        assert!(diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "musicxml.invalid-direction-placement"
                && diagnostic.source_location.as_deref()
                    == Some("/score-partwise/part/measure/direction@placement")
                && diagnostic.preserved_value.as_deref() == Some("sideways")
        }));
    }

    #[test]
    fn percussion_kit_notation_defaults_are_export_diagnosed() {
        let mut score = acorde_core::Score::new("Kit", 120, 4, 4, 0, 1);
        score.parts[0].percussion_instruments.push({
            let mut value = acorde_core::PercussionInstrument::default();
            value.id = "snare".to_string();
            value.name = Some("Acoustic Snare".to_string());
            value.midi_unpitched = Some(38);
            value.staff_position = Some(0);
            value.notehead = Some(acorde_core::NoteHead::Cross);
            value.preferred_voice = Some(1);
            value.techniques = vec!["rim-shot".to_string()];
            value
        });

        let diagnostics = export_loss_diagnostics(&score);
        assert!(diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "musicxml.export-unsupported-percussion-kit-notation"
                && diagnostic
                    .source_location
                    .as_deref()
                    .is_some_and(|path| path.ends_with("/percussion-instrument/1/notation"))
                && diagnostic
                    .preserved_value
                    .as_deref()
                    .is_some_and(|value| value.contains("staff_position=0"))
        }));
    }

    #[test]
    fn tempo_ramp_is_export_diagnosed() {
        let mut score = acorde_core::Score::new("Ramp", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].tempo_ramp_to = Some(72);
        assert!(export_loss_diagnostics(&score).iter().any(|diagnostic| {
            diagnostic.code == "musicxml.export-unsupported-tempo-ramp"
                && diagnostic
                    .source_location
                    .as_deref()
                    .is_some_and(|path| path.ends_with("/measure/1/tempo-ramp-to"))
                && diagnostic.preserved_value.as_deref() == Some("72")
        }));
    }

    #[test]
    fn object_style_override_is_export_diagnosed() {
        use acorde_core::{
            ObjectStyleOverride, ObjectStyleTarget, StyledText, TextStyle, ViewStyleProperty,
        };

        let mut score = acorde_core::Score::new("Styled", 120, 4, 4, 0, 1);
        score
            .texts
            .push(StyledText::new(TextStyle::Expression, "dolce"));
        score.object_style_overrides.push(ObjectStyleOverride {
            target: ObjectStyleTarget::ScoreText { text_index: 0 },
            property: ViewStyleProperty::TextScale,
            value: 1.25,
            provenance: None,
        });

        assert!(export_loss_diagnostics(&score).iter().any(|diagnostic| {
            diagnostic.code == "musicxml.export-unsupported-object-style-override"
                && diagnostic.source_location.as_deref() == Some("/score/object-style-overrides/1")
                && diagnostic
                    .preserved_value
                    .as_deref()
                    .is_some_and(|value| value.contains("TextScale"))
        }));
    }
}

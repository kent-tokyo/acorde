use super::*;

pub(super) fn loss_diagnostics(text: &str) -> Vec<Diagnostic> {
    let mut reader = Reader::from_str(text);
    let note_ids = collect_mei_note_ids(text);
    let chord_member_ids = collect_mei_chord_member_ids(text);
    let known_chord_definition_ids = collect_mei_chord_definition_ids(text);
    let note_scopes = collect_mei_note_scopes(text);
    let mut diagnostics = Vec::new();
    let mut path = Vec::new();
    let mut ornament_path: Option<Vec<String>> = None;
    let mut ornament_text = String::new();
    let mut harm_path: Option<Vec<String>> = None;
    let mut harm_text = String::new();
    let mut harm_start_id: Option<String> = None;
    let mut figured_bass_path: Option<Vec<String>> = None;
    let mut figure_path: Option<Vec<String>> = None;
    let mut figure_text = String::new();
    let mut chord_definition_ids = HashSet::new();
    let mut mei_ids = HashSet::new();
    let mut truncated = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                let name = String::from_utf8_lossy(event.name().as_ref()).into_owned();
                path.push(name.clone());
                if name == "ornam" {
                    ornament_path = Some(path.clone());
                    ornament_text.clear();
                }
                if name == "harm" {
                    harm_path = Some(path.clone());
                    harm_text.clear();
                    harm_start_id = attr(&event, b"startid");
                }
                if name == "fb" {
                    figured_bass_path = Some(path.clone());
                } else if name == "f" && figured_bass_path.is_some() {
                    figure_path = Some(path.clone());
                    figure_text.clear();
                    for attribute in event.attributes().flatten() {
                        if attribute.key.as_ref() != b"xml:id"
                            && attribute.key.as_ref() != b"extender"
                        {
                            let mut attribute_path = path.clone();
                            attribute_path
                                .push(String::from_utf8_lossy(attribute.key.as_ref()).into_owned());
                            push_unsupported_detail_diagnostic(
                                &mut diagnostics,
                                &attribute_path,
                                "figured-bass-figure-attribute",
                                "MEI figured-bass <f> attribute is outside the canonical text subset",
                                &mut truncated,
                            );
                        }
                    }
                } else if figure_path.is_some() {
                    push_unsupported_detail_diagnostic(
                        &mut diagnostics,
                        &path,
                        "figured-bass-figure",
                        "MEI figured-bass <f> contains an unsupported child element",
                        &mut truncated,
                    );
                }
                if UNSUPPORTED_ELEMENTS.contains(&name.as_str())
                    && !(name == "pedal" && pedal_has_supported_scope(&event, &note_scopes))
                {
                    if name == "pedal" {
                        push_pedal_loss_diagnostic(&mut diagnostics, &path, &event, &mut truncated);
                    } else {
                        push_loss_diagnostic(&mut diagnostics, &path, &name, &mut truncated);
                    }
                }
                if name == "octave" && parse_ottava(&event).is_none() {
                    push_unsupported_detail_diagnostic(
                        &mut diagnostics,
                        &path,
                        "octave",
                        "MEI octave attributes are outside the note-addressed dis/dis.place subset",
                        &mut truncated,
                    );
                }
                push_flattening_diagnostic(&mut diagnostics, &path, &name, &event, &mut truncated);
                push_attribute_diagnostics(&mut diagnostics, &path, &name, &event, &mut truncated);
                push_editorial_attribute_diagnostics(
                    &mut diagnostics,
                    &path,
                    &event,
                    &mut truncated,
                );
                push_value_diagnostics(&mut diagnostics, &path, &name, &event, &mut truncated);
                if matches!(name.as_str(), "chordDef" | "chordMember") {
                    push_duplicate_chord_id_diagnostic(
                        &mut diagnostics,
                        &path,
                        &name,
                        &event,
                        &mut chord_definition_ids,
                        &mut truncated,
                    );
                } else {
                    push_duplicate_mei_id_diagnostic(
                        &mut diagnostics,
                        &path,
                        &name,
                        &event,
                        &mut mei_ids,
                        &mut truncated,
                    );
                }
                if name == "barre" {
                    push_unresolved_barre_references(
                        &mut diagnostics,
                        &path,
                        &event,
                        &chord_member_ids,
                        &mut truncated,
                    );
                }
                if name == "harm" {
                    push_unresolved_chord_reference(
                        &mut diagnostics,
                        &path,
                        &event,
                        &known_chord_definition_ids,
                        &mut truncated,
                    );
                }
            }
            Ok(Event::Empty(event)) => {
                let name = String::from_utf8_lossy(event.name().as_ref()).into_owned();
                if UNSUPPORTED_ELEMENTS.contains(&name.as_str())
                    && !(name == "pedal" && pedal_has_supported_scope(&event, &note_scopes))
                {
                    let mut element_path = path.clone();
                    element_path.push(name.clone());
                    if name == "pedal" {
                        push_pedal_loss_diagnostic(
                            &mut diagnostics,
                            &element_path,
                            &event,
                            &mut truncated,
                        );
                    } else {
                        push_loss_diagnostic(
                            &mut diagnostics,
                            &element_path,
                            &name,
                            &mut truncated,
                        );
                    }
                }
                let mut element_path = path.clone();
                element_path.push(name.clone());
                if name == "harm" {
                    push_unsupported_detail_diagnostic(
                        &mut diagnostics,
                        &element_path,
                        "harm",
                        "MEI harm has no chord label text for the canonical model",
                        &mut truncated,
                    );
                }
                if name == "f" && figured_bass_path.is_some() {
                    push_unsupported_detail_diagnostic(
                        &mut diagnostics,
                        &element_path,
                        "figured-bass-figure",
                        "MEI figured-bass <f> has no text figure value",
                        &mut truncated,
                    );
                }
                if name == "octave" && parse_ottava(&event).is_none() {
                    push_unsupported_detail_diagnostic(
                        &mut diagnostics,
                        &element_path,
                        "octave",
                        "MEI octave attributes are outside the note-addressed dis/dis.place subset",
                        &mut truncated,
                    );
                }
                push_flattening_diagnostic(
                    &mut diagnostics,
                    &element_path,
                    &name,
                    &event,
                    &mut truncated,
                );
                push_attribute_diagnostics(
                    &mut diagnostics,
                    &element_path,
                    &name,
                    &event,
                    &mut truncated,
                );
                push_editorial_attribute_diagnostics(
                    &mut diagnostics,
                    &element_path,
                    &event,
                    &mut truncated,
                );
                push_value_diagnostics(
                    &mut diagnostics,
                    &element_path,
                    &name,
                    &event,
                    &mut truncated,
                );
                if matches!(name.as_str(), "chordDef" | "chordMember") {
                    push_duplicate_chord_id_diagnostic(
                        &mut diagnostics,
                        &element_path,
                        &name,
                        &event,
                        &mut chord_definition_ids,
                        &mut truncated,
                    );
                } else {
                    push_duplicate_mei_id_diagnostic(
                        &mut diagnostics,
                        &element_path,
                        &name,
                        &event,
                        &mut mei_ids,
                        &mut truncated,
                    );
                }
                if name == "barre" {
                    push_unresolved_barre_references(
                        &mut diagnostics,
                        &element_path,
                        &event,
                        &chord_member_ids,
                        &mut truncated,
                    );
                }
                if name == "harm" {
                    push_unresolved_chord_reference(
                        &mut diagnostics,
                        &element_path,
                        &event,
                        &known_chord_definition_ids,
                        &mut truncated,
                    );
                }
            }
            Ok(Event::Text(event)) if ornament_path.is_some() => {
                ornament_text.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::Text(event)) if harm_path.is_some() => {
                harm_text.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::Text(event)) if figure_path.is_some() => {
                figure_text.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::End(event)) => {
                if event.name().as_ref() == b"ornam" {
                    if parse_ornament(&ornament_text).is_none() {
                        if let Some(ornament_path) = ornament_path.take() {
                            push_loss_diagnostic(
                                &mut diagnostics,
                                &ornament_path,
                                "ornam",
                                &mut truncated,
                            );
                        }
                    } else {
                        ornament_path = None;
                    }
                    ornament_text.clear();
                }
                if event.name().as_ref() == b"harm" {
                    if harm_text.trim().is_empty() {
                        if let Some(harm_path) = harm_path.take() {
                            push_unsupported_detail_diagnostic(
                                &mut diagnostics,
                                &harm_path,
                                "harm",
                                "MEI harm has no chord label text for the canonical model",
                                &mut truncated,
                            );
                        }
                        harm_start_id = None;
                    } else if let Some(start_id) = harm_start_id.take() {
                        let id = start_id.trim_start_matches('#');
                        if parse_chord_label(&harm_text).is_none() || !note_ids.contains(id) {
                            if let Some(harm_path) = harm_path.take() {
                                push_unsupported_detail_diagnostic(
                                    &mut diagnostics,
                                    &harm_path,
                                    "harm",
                                    "MEI attached harm label is not a supported chord label or its startid does not resolve to a note",
                                    &mut truncated,
                                );
                            }
                        } else {
                            harm_path = None;
                        }
                    } else {
                        harm_path = None;
                    }
                    harm_text.clear();
                }
                if event.name().as_ref() == b"f" {
                    if figure_text.trim().is_empty() {
                        if let Some(figure_path) = figure_path.take() {
                            push_unsupported_detail_diagnostic(
                                &mut diagnostics,
                                &figure_path,
                                "figured-bass-figure",
                                "MEI figured-bass <f> has no text figure value",
                                &mut truncated,
                            );
                        }
                    } else {
                        figure_path = None;
                    }
                    figure_text.clear();
                }
                if event.name().as_ref() == b"fb" {
                    figured_bass_path = None;
                }
                path.pop();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    diagnostics
}

pub(super) fn push_loss_diagnostic(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    name: &str,
    truncated: &mut bool,
) {
    if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
        let mut diagnostic = Diagnostic::warning(
            format!("mei.unsupported-element.{name}"),
            format!("MEI element '{name}' is outside acorde's supported subset"),
        );
        diagnostic.source_location = Some(format!("/{}", path.join("/")));
        diagnostics.push(diagnostic);
    } else if !*truncated {
        push_truncation_diagnostic(diagnostics, path, truncated);
    }
}

pub(super) fn push_pedal_loss_diagnostic(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    event: &BytesStart<'_>,
    truncated: &mut bool,
) {
    if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
        let mut diagnostic = Diagnostic::warning(
            "mei.unsupported-detail.pedal",
            "MEI pedal requires a same-measure/layer startid/endid down-span for the canonical model",
        );
        diagnostic.source_location = Some(format!("/{}", path.join("/")));
        let preserved = [
            ("dir", attr(event, b"dir")),
            ("startid", attr(event, b"startid")),
            ("endid", attr(event, b"endid")),
            ("tstamp", attr(event, b"tstamp")),
            ("tstamp2", attr(event, b"tstamp2")),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| format!("{key}={value}")))
        .collect::<Vec<_>>();
        if !preserved.is_empty() {
            diagnostic.preserved_value = Some(preserved.join(","));
        }
        diagnostics.push(diagnostic);
    } else if !*truncated {
        push_truncation_diagnostic(diagnostics, path, truncated);
    }
}

pub(super) fn push_unknown_chord_attribute_diagnostics(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    element: &str,
    event: &BytesStart<'_>,
    truncated: &mut bool,
) {
    if matches!(element, "chordMember" | "barre") && !path.iter().any(|name| name == "chordDef") {
        push_unsupported_detail_diagnostic(
            diagnostics,
            path,
            "orphan-chord-definition-element",
            format!("MEI {element} is outside a chordDef and cannot be attached to a canonical chord definition").as_str(),
            truncated,
        );
        return;
    }
    let allowed: &[&str] = match element {
        "chordDef" => &[
            "xml:id",
            "id",
            "label",
            "type",
            "tab.pos",
            "pos",
            "tab.strings",
            "tab.courses",
        ],
        "chordMember" => &[
            "xml:id",
            "id",
            "pname",
            "oct",
            "accid",
            "accid.ges",
            "tab.string",
            "tab.course",
            "tab.fret",
            "tab.fing",
        ],
        "barre" => &["startid", "endid", "fret", "tab.fret", "label", "type"],
        _ => return,
    };
    for attribute in event.attributes().flatten() {
        let name = String::from_utf8_lossy(attribute.key.as_ref());
        if allowed.iter().any(|allowed_name| *allowed_name == name) {
            continue;
        }
        if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
            let mut diagnostic = Diagnostic::warning(
                format!("mei.unsupported-attribute.{element}.chord-definition"),
                format!(
                    "MEI {element} attribute '{name}' is outside the bounded chord-definition subset"
                ),
            );
            diagnostic.source_location = Some(format!("/{}/@{name}", path.join("/")));
            diagnostic.preserved_value = String::from_utf8(attribute.value.to_vec()).ok();
            diagnostics.push(diagnostic);
        } else if !*truncated {
            push_truncation_diagnostic(diagnostics, path, truncated);
        }
    }
}

pub(super) fn push_duplicate_chord_id_diagnostic(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    element: &str,
    event: &BytesStart<'_>,
    seen_ids: &mut HashSet<String>,
    truncated: &mut bool,
) {
    let Some((attribute, value)) = ["xml:id", "id"]
        .into_iter()
        .find_map(|attribute| attr(event, attribute.as_bytes()).map(|value| (attribute, value)))
    else {
        return;
    };
    let normalized = value.trim_start_matches('#').to_string();
    if seen_ids.insert(normalized) {
        return;
    }
    if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
        let mut diagnostic = Diagnostic::warning(
            "mei.duplicate-id.chord-definition",
            format!(
                "MEI {element}@{attribute} is duplicated; chord-definition references are not unique"
            ),
        );
        diagnostic.source_location = Some(format!("/{}/@{attribute}", path.join("/")));
        diagnostic.preserved_value = Some(value);
        diagnostics.push(diagnostic);
    } else if !*truncated {
        push_truncation_diagnostic(diagnostics, path, truncated);
    }
}

pub(super) fn push_duplicate_mei_id_diagnostic(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    element: &str,
    event: &BytesStart<'_>,
    seen_ids: &mut HashSet<String>,
    truncated: &mut bool,
) {
    let Some((attribute, value)) = ["xml:id", "id"]
        .into_iter()
        .find_map(|attribute| attr(event, attribute.as_bytes()).map(|value| (attribute, value)))
    else {
        return;
    };
    if seen_ids.insert(value.trim_start_matches('#').to_string()) {
        return;
    }
    if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
        let mut diagnostic = Diagnostic::warning(
            "mei.duplicate-id",
            format!("MEI {element}@{attribute} is duplicated; ID-based references are not unique"),
        );
        diagnostic.source_location = Some(format!("/{}/@{attribute}", path.join("/")));
        diagnostic.preserved_value = Some(value);
        diagnostics.push(diagnostic);
    } else if !*truncated {
        push_truncation_diagnostic(diagnostics, path, truncated);
    }
}

pub(super) fn push_truncation_diagnostic(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    truncated: &mut bool,
) {
    let mut diagnostic = Diagnostic::warning(
        "mei.unsupported-elements.truncated",
        "MEI unsupported-element diagnostics exceeded the reporting limit",
    );
    diagnostic.source_location = Some(format!("/{}", path.join("/")));
    diagnostics.push(diagnostic);
    *truncated = true;
}

pub(super) fn push_unsupported_detail_diagnostic(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    name: &str,
    reason: &str,
    truncated: &mut bool,
) {
    if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
        let mut diagnostic = Diagnostic::warning(format!("mei.unsupported-detail.{name}"), reason);
        diagnostic.source_location = Some(format!("/{}", path.join("/")));
        diagnostics.push(diagnostic);
    } else if !*truncated {
        push_truncation_diagnostic(diagnostics, path, truncated);
    }
}

pub(super) fn push_flattening_diagnostic(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    name: &str,
    event: &BytesStart<'_>,
    truncated: &mut bool,
) {
    let Some(value) = attr(event, b"n") else {
        return;
    };
    let supported = match name {
        "staff" => value
            .parse::<usize>()
            .is_ok_and(|number| (1..=MAX_MEI_STAVES).contains(&number)),
        "layer" => value
            .parse::<usize>()
            .is_ok_and(|number| (1..=4).contains(&number)),
        _ => return,
    };
    if supported {
        return;
    }
    if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
        let mut diagnostic = Diagnostic::warning(
            format!("mei.flattened-{name}"),
            format!("MEI {name} '{value}' is flattened into the canonical {name} 1"),
        );
        diagnostic.source_location = Some(format!("/{}", path.join("/")));
        diagnostic.preserved_value = Some(value);
        diagnostics.push(diagnostic);
    } else if !*truncated {
        push_truncation_diagnostic(diagnostics, path, truncated);
    }
}

pub(super) fn push_attribute_diagnostics(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    element: &str,
    event: &BytesStart<'_>,
    truncated: &mut bool,
) {
    for &(expected_element, attribute, label) in UNSUPPORTED_ATTRIBUTES {
        if expected_element != element {
            continue;
        }
        let Some(value) = attr(event, attribute.as_bytes()) else {
            continue;
        };
        if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
            let mut diagnostic = Diagnostic::warning(
                format!("mei.unsupported-attribute.{element}.{label}"),
                format!("MEI attribute '{attribute}' is not represented by the canonical model"),
            );
            diagnostic.source_location = Some(format!("/{}@{attribute}", path.join("/")));
            diagnostic.preserved_value = Some(value);
            diagnostics.push(diagnostic);
        } else if !*truncated {
            push_truncation_diagnostic(diagnostics, path, truncated);
        }
    }
    if element == "harm" && attr(event, b"startid").is_none() {
        if let Some(value) = attr(event, b"deg") {
            if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
                let mut diagnostic = Diagnostic::warning(
                    "mei.unsupported-attribute.harm.deg",
                    "MEI harm@deg requires an attached ChordSymbol in the canonical model",
                );
                diagnostic.source_location = Some(format!("/{}@deg", path.join("/")));
                diagnostic.preserved_value = Some(value);
                diagnostics.push(diagnostic);
            } else if !*truncated {
                push_truncation_diagnostic(diagnostics, path, truncated);
            }
        }
        if let Some(value) = attr(event, b"chordref") {
            if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
                let mut diagnostic = Diagnostic::warning(
                    "mei.unsupported-attribute.harm.chordref",
                    "MEI harm@chordref requires an attached canonical ChordSymbol",
                );
                diagnostic.source_location = Some(format!("/{}@chordref", path.join("/")));
                diagnostic.preserved_value = Some(value);
                diagnostics.push(diagnostic);
            } else if !*truncated {
                push_truncation_diagnostic(diagnostics, path, truncated);
            }
        }
        if let Some(value) = attr(event, b"func") {
            if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
                let mut diagnostic = Diagnostic::warning(
                    "mei.unsupported-attribute.harm.func",
                    "MEI harm@func requires an attached ChordSymbol in the canonical model",
                );
                diagnostic.source_location = Some(format!("/{}@func", path.join("/")));
                diagnostic.preserved_value = Some(value);
                diagnostics.push(diagnostic);
            } else if !*truncated {
                push_truncation_diagnostic(diagnostics, path, truncated);
            }
        }
    }
    if element == "chordDef" {
        for attribute in ["tab.pos", "pos"] {
            if let Some(value) = attr(event, attribute.as_bytes())
                && (value.parse::<u32>().is_err() || value == "0")
            {
                push_unsupported_detail_diagnostic(
                    diagnostics,
                    path,
                    "chord-definition-value",
                    "MEI chordDef tab position is not a positive integer",
                    truncated,
                );
            }
        }
    }
    if element == "chordMember" {
        if let Some(value) = attr(event, b"accid.ges")
            && !matches!(
                value.as_str(),
                "s" | "f" | "ss" | "ff" | "qs" | "qf" | "1qs" | "3qs" | "1qf" | "3qf"
            )
        {
            push_unsupported_detail_diagnostic(
                diagnostics,
                path,
                "chord-member-value",
                "MEI chordMember accid.ges is outside the supported accidental subset",
                truncated,
            );
        }
        for attribute in ["tab.string", "tab.course"] {
            if let Some(value) = attr(event, attribute.as_bytes())
                && (value.parse::<u8>().is_err() || value == "0")
            {
                push_unsupported_detail_diagnostic(
                    diagnostics,
                    path,
                    "chord-member-value",
                    "MEI chordMember string/course is not an unsigned integer",
                    truncated,
                );
            }
        }
        if let Some(value) = attr(event, b"tab.fret")
            && value.parse::<u16>().is_err()
        {
            push_unsupported_detail_diagnostic(
                diagnostics,
                path,
                "chord-member-value",
                "MEI chordMember fret is not an unsigned integer",
                truncated,
            );
        }
        if let Some(value) = attr(event, b"tab.fing")
            && value.parse::<u8>().is_err()
        {
            push_unsupported_detail_diagnostic(
                diagnostics,
                path,
                "chord-member-value",
                "MEI chordMember fingering is not an unsigned integer",
                truncated,
            );
        }
        let has_pname = attr(event, b"pname").is_some();
        let has_oct = attr(event, b"oct").is_some();
        if has_pname != has_oct {
            push_unsupported_detail_diagnostic(
                diagnostics,
                path,
                "chord-member-value",
                "MEI chordMember pitch requires both pname and oct",
                truncated,
            );
        }
    }
    if element == "barre"
        && let Some(value) = attr(event, b"fret").or_else(|| attr(event, b"tab.fret"))
        && (value.parse::<u16>().is_err() || value == "0")
    {
        push_unsupported_detail_diagnostic(
            diagnostics,
            path,
            "chord-barre-value",
            "MEI barre fret is not a positive integer",
            truncated,
        );
    }
    push_unknown_chord_attribute_diagnostics(diagnostics, path, element, event, truncated);
}

pub(super) fn push_editorial_attribute_diagnostics(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    event: &BytesStart<'_>,
    truncated: &mut bool,
) {
    for attribute in event.attributes().flatten() {
        let name = String::from_utf8_lossy(attribute.key.as_ref());
        if !EDITORIAL_ATTRIBUTES.contains(&name.as_ref()) {
            continue;
        }
        if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
            let mut diagnostic = Diagnostic::warning(
                format!("mei.unsupported-editorial-attribute.{name}"),
                format!(
                    "MEI editorial attribute '{name}' is not represented by the canonical model"
                ),
            );
            diagnostic.source_location = Some(format!("/{}/@{name}", path.join("/")));
            diagnostic.preserved_value = String::from_utf8(attribute.value.to_vec()).ok();
            diagnostics.push(diagnostic);
        } else if !*truncated {
            push_truncation_diagnostic(diagnostics, path, truncated);
        }
    }
}

pub(super) fn push_invalid_value_diagnostic(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    element: &str,
    attribute: &str,
    value: String,
    reason: &str,
    truncated: &mut bool,
) {
    if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
        let mut diagnostic = Diagnostic::warning(
            format!("mei.invalid-value.{element}.{attribute}"),
            format!("MEI {element}@{attribute} {reason}"),
        );
        diagnostic.source_location = Some(format!("/{}/@{attribute}", path.join("/")));
        diagnostic.preserved_value = Some(value);
        diagnostics.push(diagnostic);
    } else if !*truncated {
        push_truncation_diagnostic(diagnostics, path, truncated);
    }
}

pub(super) fn push_value_diagnostics(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    element: &str,
    event: &BytesStart<'_>,
    truncated: &mut bool,
) {
    if element == "measure"
        && let Some(value) = attr(event, b"n")
        && value.parse::<u32>().is_err()
    {
        push_invalid_value_diagnostic(
            diagnostics,
            path,
            element,
            "n",
            value,
            "is not a positive integer; the canonical measure number uses a fallback",
            truncated,
        );
    }
    if matches!(element, "scoreDef" | "measure") {
        if let Some(value) = attr(event, b"meter.count")
            && (value.parse::<u8>().is_err() || value == "0")
        {
            push_invalid_value_diagnostic(
                diagnostics,
                path,
                element,
                "meter.count",
                value,
                "is not a positive integer; the canonical time signature uses a fallback",
                truncated,
            );
        }
        if let Some(value) = attr(event, b"meter.unit")
            && (value.parse::<u8>().is_err()
                || value == "0"
                || !value
                    .parse::<u8>()
                    .is_ok_and(|denominator| denominator.is_power_of_two()))
        {
            push_invalid_value_diagnostic(
                diagnostics,
                path,
                element,
                "meter.unit",
                value,
                "is not a positive power-of-two integer; the canonical time signature uses a fallback",
                truncated,
            );
        }
    }
    if element == "tempo"
        && let Some(value) = attr(event, b"mm")
        && !value
            .parse::<u16>()
            .is_ok_and(|tempo| (1..=999).contains(&tempo))
    {
        push_invalid_value_diagnostic(
            diagnostics,
            path,
            element,
            "mm",
            value,
            "is outside the supported 1..=999 BPM range; tempo is not imported",
            truncated,
        );
    }
    if matches!(element, "mRest" | "multiRest")
        && element == "multiRest"
        && let Some(value) = attr(event, b"num")
        && !value.parse::<u8>().is_ok_and(|count| count > 0)
    {
        push_invalid_value_diagnostic(
            diagnostics,
            path,
            element,
            "num",
            value,
            "is not a positive integer; the canonical multi-rest count uses one",
            truncated,
        );
    }
    if element == "harm"
        && let Some(value) = attr(event, b"tstamp")
        && parse_mei_timestamp(&value).is_none()
    {
        push_invalid_value_diagnostic(
            diagnostics,
            path,
            element,
            "tstamp",
            value,
            "is not a finite beat position greater than or equal to 1",
            truncated,
        );
    }
    if element == "harm"
        && let Some(value) = attr(event, b"tstamp2")
        && parse_mei_timestamp2(&value).is_none()
    {
        push_invalid_value_diagnostic(
            diagnostics,
            path,
            element,
            "tstamp2",
            value,
            "is not a supported measure-offset and beat position",
            truncated,
        );
    }
}

pub(super) struct PendingHarmSymbol {
    pub(super) start_id: Option<String>,
    pub(super) end_id: Option<String>,
    pub(super) timestamp: Option<f64>,
    pub(super) end_timestamp: Option<String>,
    pub(super) chord: ChordSymbol,
    pub(super) label: String,
    pub(super) staff: usize,
    pub(super) measure: usize,
}

/// Parse the supported MEI subset into the canonical score model.
pub(super) struct MeiNoteContext<'a> {
    pub(super) score: &'a mut Score,
    pub(super) current_staff: usize,
    pub(super) current_measure: Option<usize>,
    pub(super) current_layer: usize,
    pub(super) note_count: &'a mut usize,
    pub(super) pending_dynamic: &'a mut Option<Dynamic>,
    pub(super) pending_lyric: &'a mut Option<acorde_core::Lyric>,
    pub(super) pending_articulations: &'a mut Vec<Articulation>,
    pub(super) current_tuplet: &'a Option<TupletInfo>,
    pub(super) note_ids: &'a mut HashMap<String, (usize, usize, usize, usize)>,
    /// `<note>` ids inside a chord, with the index of their pitch, for per-pitch `<tie>`s.
    pub(super) pitch_ids: &'a mut HashMap<String, usize>,
    /// The enclosing `<chord>` start tag, whose timing attributes the member notes inherit.
    pub(super) chord: Option<&'a BytesStart<'static>>,
    /// True once the enclosing chord already produced its note; later members add pitches.
    pub(super) chord_started: bool,
    /// `@ppq` declared for the current staff, used to recover tuplets from `@dur.ppq`.
    pub(super) ppq: Option<u32>,
}

pub(super) fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

/// A note's pitch and tablature position. Tablature notes (`<tabGrp>` members) may carry only
/// `@tab.course`/`@tab.fret`; their pitch then comes from the staff's `<tuning>`.
pub(super) fn parse_mei_tab_note(
    event: &BytesStart<'_>,
    tuning: Option<&[i16]>,
) -> Result<(Pitch, Option<acorde_core::TabPosition>), Error> {
    // MEI counts courses from the highest string; acorde's string 1 and tuning[0] are the
    // lowest string, so convert when the tuning (and hence the course count) is known.
    let lines = tuning.map(|tuning| tuning.len() as u8);
    let tab = match (
        attr(event, b"tab.course").and_then(|value| value.parse::<u8>().ok()),
        attr(event, b"tab.fret").and_then(|value| value.parse::<u8>().ok()),
    ) {
        (Some(course), Some(fret)) if course > 0 => Some(acorde_core::TabPosition {
            string: match lines {
                Some(lines) if course <= lines => lines + 1 - course,
                _ => course,
            },
            fret,
        }),
        _ => None,
    };
    if attr(event, b"pname").is_some() {
        return Ok((parse_mei_pitch(event)?, tab));
    }
    let midi = tab.as_ref().and_then(|tab| {
        let open = *tuning?.get(usize::from(tab.string) - 1)?;
        u8::try_from(open + i16::from(tab.fret))
            .ok()
            .filter(|midi| *midi <= 127)
    });
    match midi {
        Some(midi) => Ok((Pitch::from_midi(midi, false), tab)),
        None => parse_mei_pitch(event).map(|pitch| (pitch, tab)),
    }
}

/// The display position of an unpitched note (percussion): no `@pname`, only `@loc`, the staff
/// step counted from the bottom line, which MusicXML calls E4.
pub(super) fn mei_unpitched_position(event: &BytesStart<'_>) -> Option<Pitch> {
    if attr(event, b"pname").is_some() {
        return None;
    }
    let loc: i16 = attr(event, b"loc")?.trim().parse().ok()?;
    let diatonic = loc.clamp(-64, 64) + 30;
    let name = ["c", "d", "e", "f", "g", "a", "b"][diatonic.rem_euclid(7) as usize];
    Some(Pitch::new(step(name)?, diatonic.div_euclid(7) as i8))
}

pub(super) fn parse_mei_pitch(event: &BytesStart<'_>) -> Result<Pitch, Error> {
    if let Some(position) = mei_unpitched_position(event) {
        return Ok(position);
    }
    let pitch_step = attr(event, b"pname")
        .as_deref()
        .and_then(step)
        .ok_or_else(|| Error::Xml("MEI note is missing pname".into()))?;
    let octave = attr(event, b"oct")
        .and_then(|value| value.parse::<i8>().ok())
        .ok_or_else(|| Error::Xml("MEI note is missing oct".into()))?;
    let (alter, microtone_cents) = match attr(event, b"accid.ges")
        .or_else(|| attr(event, b"accid"))
        .as_deref()
    {
        Some("s") => (1, 0),
        Some("f") => (-1, 0),
        Some("ss") | Some("x") => (2, 0),
        Some("ff") => (-2, 0),
        Some("n") | None => (0, 0),
        Some("qs") => (0, 50),
        Some("qf") => (0, -50),
        Some(value) => {
            return Err(Error::Xml(format!("unsupported MEI accid '{value}'")));
        }
    };
    Ok(Pitch::with_microtone(
        pitch_step,
        octave,
        alter,
        microtone_cents,
    ))
}

use super::*;

/// MuseScore's `createMultiMeasureRests` style: runs of two or more bars that are empty in every
/// staff draw as one multi-measure rest. A run breaks where a bar carries anything to read — a
/// signature, tempo, rehearsal mark, text, special barline, repeat, volta or navigation mark.
pub(super) fn mark_multi_measure_rests(score: &mut Score) {
    let count = score.measure_count();
    let quiet = |measure_index: usize, first: bool| -> bool {
        score
            .parts
            .iter()
            .flat_map(|part| part.staves.iter())
            .all(|staff| {
                let Some(measure) = staff.measures.get(measure_index) else {
                    return false;
                };
                let rests_only = measure
                    .voices
                    .iter()
                    .flatten()
                    .all(|note| note.is_rest && note.articulations.is_empty());
                let plain = measure.rehearsal.is_none()
                    && measure.navigation.is_none()
                    && measure.texts.is_empty()
                    && measure.tempo.is_none()
                    && measure.tempo_text.is_none()
                    && measure.expression_text.is_none()
                    && measure.volta.is_none()
                    && measure.clef.is_none()
                    && matches!(measure.barline_right, Barline::Normal);
                // A new key, meter or left repeat may open a run but not sit inside one.
                let opening = measure.key_sig.is_none()
                    && measure.time_sig.is_none()
                    && matches!(measure.barline_left, Barline::Normal);
                rests_only && plain && (first || opening)
            })
    };
    let mut runs = Vec::new();
    let mut index = 0;
    while index < count {
        if !quiet(index, true) {
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < count && quiet(end, false) {
            end += 1;
        }
        // A multi-measure rest counts at most 255 bars; a longer run continues in the next.
        let mut start = index;
        while end - start >= 2 {
            let length = (end - start).min(usize::from(u8::MAX));
            runs.push((start, length as u8));
            start += length;
        }
        index = end;
    }
    for (start, length) in runs {
        for staff in score
            .parts
            .iter_mut()
            .flat_map(|part| part.staves.iter_mut())
        {
            if let Some(measure) = staff.measures.get_mut(start) {
                measure.multi_rest_count = Some(length);
            }
        }
    }
}

pub(super) fn push_invalid_numeric_diagnostic(
    diagnostics: &mut Vec<Diagnostic>,
    code: &str,
    reason: &str,
    path: &[String],
    value: String,
) {
    let mut diagnostic = Diagnostic::warning(code, reason);
    diagnostic.source_location = Some(format!("/{}", path.join("/")));
    diagnostic.preserved_value = Some(value);
    diagnostics.push(diagnostic);
}

/// Report known MSCX elements that are not represented by the canonical score model.
pub fn loss_diagnostics(xml: &str) -> Vec<Diagnostic> {
    let mut reader = Reader::from_str(xml);
    let mut path: Vec<String> = Vec::new();
    let mut main_score_seen = false;
    let mut in_note_tie_spanner = false;
    let mut ignored_score_depth = None;
    let mut diagnostics = Vec::new();
    let mut harmony_context: Option<(String, bool, bool, bool)> = None;
    let mut harmony_function_path: Option<Vec<String>> = None;
    let mut harmony_function_text = String::new();
    let mut figured_bass_context: Option<(String, Option<String>, bool)> = None;
    let mut declared_staff_paths: HashMap<String, String> = HashMap::new();
    let mut referenced_staff_ids = HashSet::new();
    let mut declared_staff_order = Vec::new();
    let mut anonymous_part_staff_count = 0usize;
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                let name = local_name_str(event.local_name().as_ref());
                path.push(name.clone());
                if name == "Score" && ignored_score_depth.is_none() {
                    if main_score_seen {
                        ignored_score_depth = Some(path.len());
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.unimported-excerpt",
                            "nested MuseScore excerpt is omitted from the main score",
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostics.push(diagnostic);
                    } else {
                        main_score_seen = true;
                    }
                }
                if ignored_score_depth.is_some() {
                    continue;
                }
                if name == "Spanner" && path.iter().any(|element| element == "Note") {
                    in_note_tie_spanner = attr_str(&event, "type").as_deref() == Some("Tie");
                }
                if matches!(name.as_str(), "Harmony" | "harmonyInfo") {
                    push_harmony_attribute_diagnostics(&mut diagnostics, &path, &event, &name);
                }
                if name == "Staff" {
                    let location = format!("/{}", path.join("/"));
                    if path.iter().any(|element| element == "Part") {
                        if let Some(id) = attr_str(&event, "id") {
                            referenced_staff_ids.insert(id);
                        } else {
                            anonymous_part_staff_count += 1;
                        }
                    } else {
                        if let Some(id) = attr_str(&event, "id") {
                            declared_staff_order.push(id.clone());
                            declared_staff_paths.insert(id, location);
                        }
                    }
                }
                if name == "Harmony" {
                    harmony_context = Some((format!("/{}", path.join("/")), false, false, false));
                } else if let Some((_, has_name, has_root, has_unsupported_child)) =
                    harmony_context.as_mut()
                {
                    if name == "name" {
                        *has_name = true;
                    } else if name == "root" {
                        *has_root = true;
                    } else if !matches!(
                        name.as_str(),
                        "harmonyInfo" | "eid" | "base" | "bass" | "placement" | "function"
                    ) {
                        *has_unsupported_child = true;
                    }
                    if name == "function" {
                        harmony_function_path = Some(path.clone());
                        harmony_function_text.clear();
                    }
                }
                if name == "FiguredBass" {
                    figured_bass_context = Some((format!("/{}", path.join("/")), None, false));
                } else if let Some((_, unsupported, _)) = figured_bass_context.as_mut()
                    && !matches!(
                        name.as_str(),
                        "FiguredBassItem" | "digit" | "prefix" | "suffix" | "continuationLine"
                    )
                {
                    *unsupported = Some(name.clone());
                }
                if name == "channelSwitch" && path.iter().any(|element| element == "StaffText") {
                    let mut diagnostic = Diagnostic::warning(
                        "mscx.unsupported-channel-switch",
                        "MuseScore voice channel switch is preserved; some export and routing cases are not yet supported",
                    );
                    diagnostic.source_location = Some(format!("/{}", path.join("/")));
                    diagnostic.preserved_value = Some(format!(
                        "voice={},name={}",
                        attr_str(&event, "voice").unwrap_or_else(|| "0".into()),
                        attr_str(&event, "name").unwrap_or_default()
                    ));
                    diagnostics.push(diagnostic);
                }
            }
            Ok(Event::Text(event))
                if ignored_score_depth.is_none() && harmony_function_path.is_some() =>
            {
                harmony_function_text.push_str(event.as_ref());
            }
            Ok(Event::Empty(event)) => {
                if ignored_score_depth.is_some() {
                    continue;
                }
                let name = local_name_str(event.local_name().as_ref());
                let mut element_path = path.clone();
                element_path.push(name.clone());
                if matches!(name.as_str(), "Harmony" | "harmonyInfo") {
                    push_harmony_attribute_diagnostics(
                        &mut diagnostics,
                        &element_path,
                        &event,
                        &name,
                    );
                }
                if name == "Staff" {
                    let location = format!("/{}", element_path.join("/"));
                    if path.iter().any(|element| element == "Part") {
                        if let Some(id) = attr_str(&event, "id") {
                            referenced_staff_ids.insert(id);
                        } else {
                            anonymous_part_staff_count += 1;
                        }
                    } else {
                        if let Some(id) = attr_str(&event, "id") {
                            declared_staff_order.push(id.clone());
                            declared_staff_paths.insert(id, location);
                        }
                    }
                }
                if name == "Harmony" {
                    let mut diagnostic = Diagnostic::warning(
                        "mscx.unsupported-element.Harmony",
                        "MSCX Harmony has no canonical display label",
                    );
                    let mut element_path = path.clone();
                    element_path.push(name.clone());
                    diagnostic.source_location = Some(format!("/{}", element_path.join("/")));
                    diagnostics.push(diagnostic);
                } else if name == "function" && harmony_context.is_some() {
                    let mut diagnostic = Diagnostic::warning(
                        "mscx.invalid-harmony-function",
                        "MSCX harmony function has no canonical token value",
                    );
                    diagnostic.source_location = Some(format!("/{}", element_path.join("/")));
                    diagnostics.push(diagnostic);
                } else if let Some((_, _, _, has_unsupported_child)) = harmony_context.as_mut() {
                    *has_unsupported_child = true;
                }
                if name == "channelSwitch" && path.iter().any(|element| element == "StaffText") {
                    let mut diagnostic = Diagnostic::warning(
                        "mscx.unsupported-channel-switch",
                        "MuseScore voice channel switch is preserved; some export and routing cases are not yet supported",
                    );
                    diagnostic.source_location = Some(format!("/{}/channelSwitch", path.join("/")));
                    diagnostic.preserved_value = Some(format!(
                        "voice={},name={}",
                        attr_str(&event, "voice").unwrap_or_else(|| "0".into()),
                        attr_str(&event, "name").unwrap_or_default()
                    ));
                    diagnostics.push(diagnostic);
                }
            }
            Ok(Event::End(event)) => {
                if let Some(ignored_depth) = ignored_score_depth {
                    if path.len() == ignored_depth {
                        ignored_score_depth = None;
                    }
                    path.pop();
                    continue;
                }
                let name = local_name_str(event.local_name().as_ref());
                if name == "Spanner" {
                    in_note_tie_spanner = false;
                }
                if name == "Harmony"
                    && let Some((harmony_path, has_name, has_root, has_unsupported_child)) =
                        harmony_context.take()
                    && ((!has_name && !has_root) || has_unsupported_child)
                {
                    let mut diagnostic = Diagnostic::warning(
                        "mscx.unsupported-element.Harmony",
                        "MSCX structured Harmony is outside acorde's display-label subset",
                    );
                    diagnostic.source_location = Some(harmony_path);
                    diagnostics.push(diagnostic);
                }
                if name == "function" {
                    if harmony_function_path.take().is_some()
                        && harmony_function_text.trim().is_empty()
                    {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.invalid-harmony-function",
                            "MSCX harmony function has no canonical token value",
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostics.push(diagnostic);
                    }
                    harmony_function_text.clear();
                }
                if name == "FiguredBass"
                    && let Some((figure_path, unsupported, has_digit)) = figured_bass_context.take()
                    && (unsupported.is_some() || !has_digit)
                {
                    let detail = unsupported.map_or_else(
                        || "contains no supported digit".to_string(),
                        |field| format!("contains unsupported child '{field}'"),
                    );
                    let mut diagnostic = Diagnostic::warning(
                        "mscx.unsupported-figured-bass-property",
                        format!("MSCX FiguredBass {detail}"),
                    );
                    diagnostic.source_location = Some(figure_path);
                    diagnostics.push(diagnostic);
                } else if name == "digit"
                    && let Some((_, _, has_digit)) = figured_bass_context.as_mut()
                {
                    *has_digit = true;
                }
                path.pop();
            }
            Ok(Event::Text(event)) => {
                if ignored_score_depth.is_some() {
                    continue;
                }
                let field = path.last().map(String::as_str);
                let event_bytes: &str = event.as_ref();
                let value = event_bytes.trim().to_string();
                if field == Some("fractions")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("location")
                    && path.iter().rev().nth(2).map(String::as_str) == Some("voice")
                    && value
                        .split_once('/')
                        .and_then(|(n, _)| n.trim().parse::<i64>().ok())
                        .is_some_and(|n| n < 0)
                {
                    push_invalid_numeric_diagnostic(
                        &mut diagnostics,
                        "mscx.unsupported-voice-location",
                        "The timing of a backward voice-level location is not preserved for non-note directions",
                        &path,
                        value.clone(),
                    );
                }
                if field == Some("accidental")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("KeySig")
                    && value.parse::<i8>().is_err()
                {
                    push_invalid_numeric_diagnostic(
                        &mut diagnostics,
                        "mscx.invalid-key-signature",
                        "MSCX KeySig accidental must be an integer",
                        &path,
                        value.clone(),
                    );
                }
                if matches!(field, Some("sigN") | Some("sigD"))
                    && path.iter().rev().nth(1).map(String::as_str) == Some("TimeSig")
                    && value.parse::<u8>().is_err()
                {
                    push_invalid_numeric_diagnostic(
                        &mut diagnostics,
                        "mscx.invalid-time-signature",
                        "MSCX TimeSig value must be an integer",
                        &path,
                        value.clone(),
                    );
                }
                if field == Some("tempo")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("Tempo")
                    && !value.parse::<f64>().is_ok_and(|qps| {
                        qps.is_finite() && qps > 0.0 && qps * 60.0 <= u16::MAX as f64
                    })
                {
                    push_invalid_numeric_diagnostic(
                        &mut diagnostics,
                        "mscx.invalid-tempo",
                        "MSCX tempo must be a finite positive quarter-notes-per-second value within the canonical BPM range",
                        &path,
                        value.clone(),
                    );
                }
                if field == Some("pitch")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("Note")
                    && !value
                        .parse::<i32>()
                        .is_ok_and(|midi| (0..=127).contains(&midi))
                {
                    push_invalid_numeric_diagnostic(
                        &mut diagnostics,
                        "mscx.invalid-pitch",
                        "MSCX Note pitch must be an integer MIDI value in the range 0..=127",
                        &path,
                        value.clone(),
                    );
                }
                if field == Some("tpc")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("Note")
                    && value.parse::<i32>().is_err()
                {
                    push_invalid_numeric_diagnostic(
                        &mut diagnostics,
                        "mscx.invalid-tpc",
                        "MSCX Note tpc must be an integer",
                        &path,
                        value.clone(),
                    );
                }
                if field == Some("subtype")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("Ornament")
                    && mscx_articulation(&value).is_none()
                {
                    let mut diagnostic = Diagnostic::warning(
                        "mscx.unsupported-ornament-subtype",
                        "MuseScore ornament subtype is not represented in the canonical score",
                    );
                    diagnostic.source_location = Some(format!("/{}", path.join("/")));
                    diagnostic.preserved_value = Some(value.clone());
                    diagnostics.push(diagnostic);
                }
                if field == Some("head")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("Note")
                    && !matches!(
                        value.to_ascii_lowercase().as_str(),
                        "normal" | "diamond" | "x" | "slash" | "cross" | "plus" | "triangle"
                    )
                {
                    let mut diagnostic = Diagnostic::warning(
                        "mscx.unsupported-notehead",
                        "MSCX notehead shape is outside acorde's canonical subset",
                    );
                    diagnostic.source_location = Some(format!("/{}", path.join("/")));
                    diagnostic.preserved_value =
                        Some(std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event)).into());
                    diagnostics.push(diagnostic);
                }
                if field == Some("stemDirection")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("Chord")
                    && !matches!(value.to_ascii_lowercase().as_str(), "up" | "down" | "auto")
                {
                    let mut diagnostic = Diagnostic::warning(
                        "mscx.unsupported-stem-direction",
                        "MSCX stem direction is outside acorde's canonical subset",
                    );
                    diagnostic.source_location = Some(format!("/{}", path.join("/")));
                    diagnostic.preserved_value =
                        Some(std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event)).into());
                    diagnostics.push(diagnostic);
                }
                if field == Some("BeamMode")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("Chord")
                    && !matches!(
                        std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event))
                            .trim()
                            .to_ascii_lowercase()
                            .as_str(),
                        "begin" | "continue" | "mid" | "end" | "no"
                    )
                {
                    let mut diagnostic = Diagnostic::warning(
                        "mscx.unsupported-beam-mode",
                        "MSCX beam mode is outside acorde's canonical subset",
                    );
                    diagnostic.source_location = Some(format!("/{}", path.join("/")));
                    diagnostic.preserved_value =
                        Some(std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event)).into());
                    diagnostics.push(diagnostic);
                }
                if field == Some("midiChannel")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("Channel")
                    && value.parse::<u8>().map_or(true, |channel| channel > 15)
                {
                    let mut diagnostic = Diagnostic::warning(
                        "mscx.invalid-midi-channel",
                        "MSCX MIDI channel must be an integer in the range 0..=15",
                    );
                    diagnostic.source_location = Some(format!("/{}", path.join("/")));
                    diagnostic.preserved_value = Some(value);
                    diagnostics.push(diagnostic);
                }
                if matches!(field, Some("measures" | "staves" | "voices"))
                    && in_note_tie_spanner
                    && path.iter().any(|element| element == "Note")
                    && path.iter().any(|element| element == "Spanner")
                    && path.iter().any(|element| element == "prev")
                    && path.iter().any(|element| element == "location")
                {
                    let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
                    if value.trim().parse::<i32>().is_err() {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.invalid-tie-source-location",
                            "MSCX tie source contains an invalid numeric offset and cannot be matched",
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.trim().to_string());
                        diagnostics.push(diagnostic);
                    }
                }
                if field == Some("fractions")
                    && in_note_tie_spanner
                    && path.iter().any(|element| element == "Note")
                    && path.iter().any(|element| element == "Spanner")
                    && path.iter().any(|element| element == "prev")
                    && path.iter().any(|element| element == "location")
                {
                    let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
                    let valid =
                        value
                            .trim()
                            .split_once('/')
                            .is_some_and(|(numerator, denominator)| {
                                numerator.parse::<i32>().is_ok()
                                    && denominator.parse::<u32>().is_ok_and(|d| d != 0)
                            });
                    if !valid {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.invalid-tie-source-location",
                            "MSCX tie source contains an invalid fractional offset and cannot be matched",
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.trim().to_string());
                        diagnostics.push(diagnostic);
                    }
                }
                if field == Some("measures")
                    && path.iter().any(|element| element == "Note")
                    && path.iter().any(|element| element == "Spanner")
                    && path.iter().any(|element| element == "location")
                {
                    let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
                    if value
                        .trim()
                        .parse::<i32>()
                        .is_ok_and(|offset| !(-1..=1).contains(&offset))
                    {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.unsupported-nonadjacent-note-spanner-location",
                            "Some MSCX nonadjacent note-spanner endpoints or their navigation semantics may not be fully retained",
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.trim().to_string());
                        diagnostics.push(diagnostic);
                    }
                }
                if field == Some("partialSpannerDirection")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("PartialTie")
                {
                    let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
                    if !value.trim().is_empty() && value.trim() != "incoming" {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.unsupported-partial-tie-direction",
                            "MSCX outgoing or unknown partial-tie directions are not preserved",
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.trim().to_string());
                        diagnostics.push(diagnostic);
                    }
                }
                if field == Some("subtype")
                    && path.iter().rev().nth(1).map(String::as_str) == Some("Accidental")
                {
                    let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
                    if !matches!(
                        value.trim(),
                        "0" | "1"
                            | "none"
                            | "natural"
                            | "accidentalNatural"
                            | "sharp"
                            | "accidentalSharp"
                            | "flat"
                            | "accidentalFlat"
                            | "double-sharp"
                            | "doubleSharp"
                            | "accidentalDoubleSharp"
                            | "double-flat"
                            | "doubleFlat"
                            | "accidentalDoubleFlat"
                            | "quarter-sharp"
                            | "quartersharp"
                            | "qs"
                            | "quarter-flat"
                            | "quarterflat"
                            | "qf"
                    ) {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.unsupported-accidental-subtype",
                            "MSCX accidental subtype is outside acorde's supported microtonal subset",
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.trim().to_string());
                        diagnostics.push(diagnostic);
                    }
                }
                if matches!(field, Some("root") | Some("base") | Some("bass"))
                    && path.iter().any(|element| element == "Harmony")
                {
                    let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
                    let valid = value.trim().parse::<i32>().ok().is_some_and(|number| {
                        (MIN_HARMONY_TPC..=MAX_HARMONY_TPC).contains(&number)
                    });
                    if !valid {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.invalid-harmony-tpc",
                            format!("MSCX Harmony {field:?} is outside the bounded TPC range"),
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.trim().to_string());
                        diagnostics.push(diagnostic);
                    }
                }
                if field == Some("digit")
                    && !event_bytes.is_empty()
                    && let Some((_, _, has_digit)) = figured_bass_context.as_mut()
                {
                    *has_digit = true;
                }
                if path.iter().any(|element| element == "FiguredBassItem")
                    && matches!(field, Some("digit"))
                    && !event_bytes.is_empty()
                {
                    let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
                    if !value
                        .trim()
                        .parse::<u8>()
                        .is_ok_and(|digit| (1..=9).contains(&digit))
                    {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.invalid-figured-bass-digit",
                            "MSCX FiguredBass digit is outside the supported 1..=9 range",
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.trim().to_string());
                        diagnostics.push(diagnostic);
                    }
                }
                if path.iter().any(|element| element == "Note")
                    && matches!(field, Some("string") | Some("fret"))
                    && !event_bytes.is_empty()
                {
                    let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
                    let valid = match field {
                        Some("string") => value.trim().parse::<u8>().is_ok_and(|string| string > 0),
                        Some("fret") => value.trim().parse::<u8>().is_ok(),
                        _ => true,
                    };
                    if !valid {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.invalid-tablature-position",
                            format!(
                                "MSCX Note {field:?} is outside the supported tablature value range"
                            ),
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.trim().to_string());
                        diagnostics.push(diagnostic);
                    }
                }
                if path.iter().any(|element| element == "FiguredBassItem")
                    && matches!(field, Some("prefix") | Some("suffix"))
                    && !event_bytes.is_empty()
                {
                    let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
                    if !value
                        .trim()
                        .parse::<u8>()
                        .is_ok_and(|modifier| modifier <= 8)
                    {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.invalid-figured-bass-modifier",
                            "MSCX FiguredBass prefix/suffix modifier is outside the supported range",
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.trim().to_string());
                        diagnostics.push(diagnostic);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let anonymous_staff_ids: Vec<String> = declared_staff_order
        .into_iter()
        .filter(|id| !referenced_staff_ids.contains(id))
        .take(anonymous_part_staff_count)
        .collect();
    for id in anonymous_staff_ids {
        referenced_staff_ids.insert(id);
    }
    for (id, location) in declared_staff_paths {
        if !referenced_staff_ids.contains(&id) {
            let mut diagnostic = Diagnostic::warning(
                "mscx.unreferenced-staff",
                "MSCX Staff is not referenced by a Part and may not have canonical part ownership",
            );
            diagnostic.source_location = Some(location);
            diagnostic.preserved_value = Some(id);
            diagnostics.push(diagnostic);
        }
    }
    diagnostics.extend(presentation_loss_diagnostics(xml));
    diagnostics
}

/// Report MuseScore presentation that the canonical score cannot keep: hidden (`visible=0`)
/// hairpins, pedal lines, and dynamics are imported as visible marks, and barline subtypes
/// outside the supported set stay normal barlines.
pub(super) fn presentation_loss_diagnostics(xml: &str) -> Vec<Diagnostic> {
    let mut reader = Reader::from_str(xml);
    let mut path: Vec<String> = Vec::new();
    let mut main_score_seen = false;
    let mut ignored_score_depth = None;
    let mut text = String::new();
    let mut diagnostics = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                let name = local_name_str(event.local_name().as_ref());
                path.push(name.clone());
                if name == "Score" && ignored_score_depth.is_none() {
                    if main_score_seen {
                        ignored_score_depth = Some(path.len());
                    } else {
                        main_score_seen = true;
                    }
                }
                text.clear();
            }
            Ok(Event::Text(event)) if ignored_score_depth.is_none() => {
                text.push_str(event.as_ref());
            }
            Ok(Event::End(_)) => {
                if let Some(ignored_depth) = ignored_score_depth {
                    if path.len() == ignored_depth {
                        ignored_score_depth = None;
                    }
                    path.pop();
                    continue;
                }
                if let [.., parent, name] = path.as_slice() {
                    let value = text.trim();
                    if name == "visible"
                        && value == "0"
                        && matches!(parent.as_str(), "HairPin" | "Pedal" | "Dynamic")
                    {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.unsupported-visibility",
                            format!("hidden MuseScore {parent} is imported as a visible mark"),
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.to_string());
                        diagnostics.push(diagnostic);
                    }
                    if name == "measureRepeatCount" && value.parse::<u8>().is_ok_and(|n| n > 1) {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.unsupported-multi-measure-repeat",
                            "multi-measure repeat content is imported as written notes without the repeat sign",
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.to_string());
                        diagnostics.push(diagnostic);
                    }
                    if name == "subtype"
                        && parent == "BarLine"
                        && value != "normal"
                        && mscx_barline(value).is_none()
                    {
                        let mut diagnostic = Diagnostic::warning(
                            "mscx.unsupported-barline",
                            "MuseScore barline subtype is outside the canonical barline set",
                        );
                        diagnostic.source_location = Some(format!("/{}", path.join("/")));
                        diagnostic.preserved_value = Some(value.to_string());
                        diagnostics.push(diagnostic);
                    }
                }
                path.pop();
                text.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    diagnostics
}

/// Report known unsupported elements from an MSCZ archive after applying the same archive
/// validation and size limits as [`parse_mscz`].
pub fn loss_diagnostics_mscz(data: &[u8]) -> Result<Vec<Diagnostic>, Error> {
    Ok(loss_diagnostics(&extract_mscx_bytes(data)?))
}

/// Report parsed tablature positions that do not fit the owning staff's line count.
///
/// The XML loss scan handles malformed numeric values. This score-level pass covers values that
/// are syntactically numeric but cannot refer to a string on the parsed tablature staff.
pub fn tab_position_diagnostics(score: &acorde_core::Score) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let Some(tab) = &staff.tablature else {
                continue;
            };
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        for (position_index, position) in note
                            .tab_position
                            .iter()
                            .chain(note.tab_positions.iter())
                            .enumerate()
                        {
                            if position.string != 0 && position.string <= tab.lines {
                                continue;
                            }
                            let mut diagnostic = Diagnostic::warning(
                                "mscx.invalid-tablature-string",
                                "MSCX note tablature string is outside the owning staff line range",
                            );
                            diagnostic.source_location = Some(format!(
                                "/score/part/{}/staff/{}/measure/{}/voice/{}/note/{}/tab-position/{}",
                                part_index + 1,
                                staff_index + 1,
                                measure_index + 1,
                                voice_index + 1,
                                note_index + 1,
                                position_index + 1
                            ));
                            diagnostic.preserved_value = Some(position.string.to_string());
                            diagnostics.push(diagnostic);
                        }
                    }
                }
            }
        }
    }
    diagnostics
}

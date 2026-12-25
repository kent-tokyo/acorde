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

mod scan;

/// Report known MSCX elements that are not represented by the canonical score model.
pub fn loss_diagnostics(xml: &str) -> Vec<Diagnostic> {
    let mut diagnostics = scan::scan_losses(xml);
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

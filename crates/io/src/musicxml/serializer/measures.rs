use super::*;

/// Opening of the bar: system break, section break and left barline.
pub(super) fn push_measure_start(xml: &mut String, bar: &Bar<'_>) {
    let &Bar {
        staff, i, measure, ..
    } = bar;
    // MusicXML starts a new system/page at this measure; the model
    // records that boundary on the preceding measure.
    if let Some(previous) = i.checked_sub(1).and_then(|index| staff.measures.get(index))
        && (previous.system_break || previous.page_break)
    {
        let ns = if previous.system_break {
            " new-system=\"yes\""
        } else {
            ""
        };
        let np = if previous.page_break {
            " new-page=\"yes\""
        } else {
            ""
        };
        xml.push_str(&format!("      <print{}{}/>\n", ns, np));
    }
    if measure.section_break {
        xml.push_str("      <direction><direction-type><other-direction>acorde:section-break</other-direction></direction-type></direction>\n");
    }

    // Left barline
    let has_left = !matches!(measure.barline_left, Barline::Normal)
        || measure
            .volta
            .as_ref()
            .map(|v| v.kind == "begin" || v.kind == "begin_end")
            .unwrap_or(false);
    if has_left {
        xml.push_str("      <barline location=\"left\">\n");
        // Content order: bar-style, ..., ending, repeat.
        if matches!(
            measure.barline_left,
            Barline::RepeatStart | Barline::RepeatBoth
        ) {
            xml.push_str("        <bar-style>heavy-light</bar-style>\n");
        }
        if let Some(v) = &measure.volta
            && (v.kind == "begin" || v.kind == "begin_end")
        {
            xml.push_str(&format!(
                "        <ending number=\"{}\" type=\"start\"{}/>\n",
                if measure.volta_unnumbered {
                    String::new()
                } else {
                    musicxml_ending_number(v).to_string()
                },
                if measure.volta_hidden {
                    " print-object=\"no\""
                } else {
                    ""
                }
            ));
        }
        if matches!(
            measure.barline_left,
            Barline::RepeatStart | Barline::RepeatBoth
        ) {
            xml.push_str("        <repeat direction=\"forward\"/>\n");
        }
        xml.push_str("      </barline>\n");
    }
}

/// Notes of every voice on every staff of the part.
pub(super) fn push_staves(
    xml: &mut String,
    bar: &Bar<'_>,
    options: NoteExportOptions<'_>,
) -> Result<(), Error> {
    let &Bar {
        part, measure, i, ..
    } = bar;
    let mut cursor_ticks = 0u32;
    let mut emitted_voice = push_staff_voices(xml, bar, options, measure, 0, &mut cursor_ticks)?;
    // A part may contain multiple staves (for example, a piano grand
    // staff). Return to the measure start before each additional staff
    // and retain its ownership through the per-note MusicXML staff tag.
    for (staff_index, extra_staff) in part.staves.iter().enumerate().skip(1) {
        let Some(extra_measure) = extra_staff.measures.get(i) else {
            continue;
        };
        if emitted_voice {
            push_backup(xml, cursor_ticks);
        }
        if let Some(last_group) = extra_measure.figured_bass_groups.last()
            && last_group.figures != extra_measure.figured_bass
        {
            return Err(Error::Xml(
                "legacy figured-bass figures disagree with the final positioned group".into(),
            ));
        }
        emitted_voice |= push_staff_voices(
            xml,
            bar,
            options,
            extra_measure,
            staff_index,
            &mut cursor_ticks,
        )?;
    }
    Ok(())
}

fn push_backup(xml: &mut String, ticks: u32) {
    xml.push_str("      <backup>\n");
    xml.push_str(&format!("        <duration>{}</duration>\n", ticks));
    xml.push_str("      </backup>\n");
}

/// One staff's voices. Returns whether any voice was written.
fn push_staff_voices(
    xml: &mut String,
    bar: &Bar<'_>,
    options: NoteExportOptions<'_>,
    measure: &acorde_core::Measure,
    staff_index: usize,
    cursor_ticks: &mut u32,
) -> Result<bool, Error> {
    let &Bar { score, pi, i, .. } = bar;
    let measure_ticks = options.measure_ticks;
    // The first staff's figures without positioned groups are written with its directions.
    let mut legacy_figures_pending = staff_index > 0
        && measure.figured_bass_groups.is_empty()
        && !measure.figured_bass.is_empty();
    let mut emitted_voice = false;
    validate_figured_group_order(measure)?;
    let mut emitted_figured_groups = 0usize;
    let changes = clef_changes(measure);
    let mut staff_clefs: Vec<&acorde_core::MidMeasureClef> = changes.iter().collect();
    push_repeated_opening_clefs(xml, measure, staff_index + 1);
    let mut keys = if staff_index == 0 {
        written_mid_keys(measure)
    } else {
        &[]
    }
    .iter()
    .peekable();
    for (voice_index, voice) in measure.voices.iter().enumerate() {
        if voice.is_empty() {
            continue;
        }
        if emitted_voice {
            push_backup(xml, *cursor_ticks);
        }
        let voice_groups: Vec<_> = measure
            .figured_bass_groups
            .iter()
            .filter(|group| group.voice == voice_index)
            .collect();
        let mut next_figured_group = 0usize;
        let hosted = take_hostable_mid_clefs(&mut staff_clefs, voice, measure_ticks);
        let mut clefs = hosted.iter().copied().peekable();
        let mut note_tick = 0u32;
        for (note_index, note) in voice.iter().enumerate() {
            if !emitted_voice {
                push_due_mid_keys(xml, &mut keys, note_tick);
            }
            push_due_mid_clefs(xml, &mut clefs, note_tick, staff_index + 1);
            let next_tick = note_tick
                .saturating_add(serialized_note_timing(note, measure_ticks, voice.len() == 1).0);
            if !note.is_grace && !note.is_cue {
                if legacy_figures_pending && !emitted_voice {
                    xml.push_str("      <figured-bass>\n");
                    for figure in &measure.figured_bass {
                        write_figured_bass_figure(xml, figure, None);
                    }
                    xml.push_str("      </figured-bass>\n");
                    legacy_figures_pending = false;
                }
                emit_figured_groups_for_note(
                    xml,
                    &voice_groups,
                    &mut next_figured_group,
                    note_tick,
                    next_tick,
                )?;
            }
            note_tick = next_tick;
            let voice_number = if staff_index == 0 {
                musicxml_voice_number(measure, voice_index)
            } else {
                musicxml_staff_voice_number(measure, staff_index, voice_index)
            };
            serialize_note(
                xml,
                note,
                voice_number,
                staff_index + 1,
                options,
                score,
                &NoteAddr {
                    part: pi,
                    staff: staff_index,
                    measure: i,
                    voice: voice_index,
                    note: note_index,
                },
            );
        }
        if next_figured_group != voice_groups.len() {
            return Err(Error::Xml(
                "figured-bass groups have no following voice note".into(),
            ));
        }
        emitted_figured_groups += next_figured_group;
        *cursor_ticks = serialized_voice_ticks(voice, measure_ticks);
        emitted_voice = true;
    }
    // A key after the first voice's last onset needs the cursor moved to it.
    while let Some(change) = keys.peek() {
        let tick = mid_key_tick(change);
        let (element, duration) = if tick < *cursor_ticks {
            ("backup", *cursor_ticks - tick)
        } else {
            ("forward", tick - *cursor_ticks)
        };
        if duration > 0 {
            xml.push_str(&format!(
                "      <{element}>\n        <duration>{duration}</duration>\n      </{element}>\n"
            ));
        }
        *cursor_ticks = tick;
        push_due_mid_keys(xml, &mut keys, tick);
    }
    push_unhosted_mid_clefs(xml, &mut staff_clefs, cursor_ticks, staff_index + 1);
    if emitted_figured_groups != measure.figured_bass_groups.len() {
        let which = if staff_index == 0 {
            "primary-voice"
        } else {
            "staff"
        };
        return Err(Error::Xml(format!(
            "figured-bass groups have no following {which} note"
        )));
    }
    Ok(emitted_voice)
}

pub(super) fn push_right_barline(xml: &mut String, measure: &acorde_core::Measure) {
    let authored_style = measure.barline_right_style.as_deref().filter(|_| {
        matches!(
            measure.barline_right,
            Barline::Normal | Barline::Final | Barline::RepeatEnd | Barline::RepeatBoth
        )
    });
    let has_right = !matches!(measure.barline_right, Barline::Normal)
        || authored_style.is_some()
        || measure
            .volta
            .as_ref()
            .map(|v| v.kind == "end" || v.kind == "begin_end")
            .unwrap_or(false);
    if has_right {
        xml.push_str("      <barline location=\"right\">\n");
        match measure.barline_right {
            _ if authored_style.is_some() => xml.push_str(&format!(
                "        <bar-style>{}</bar-style>\n",
                escape_xml(authored_style.unwrap_or_default())
            )),
            Barline::RepeatEnd | Barline::RepeatBoth | Barline::Final => {
                xml.push_str("        <bar-style>light-heavy</bar-style>\n")
            }
            Barline::Double => xml.push_str("        <bar-style>light-light</bar-style>\n"),
            Barline::Dashed => xml.push_str("        <bar-style>dashed</bar-style>\n"),
            Barline::Dotted => xml.push_str("        <bar-style>dotted</bar-style>\n"),
            Barline::Invisible => xml.push_str("        <bar-style>none</bar-style>\n"),
            _ => {}
        }
        if let Some(v) = &measure.volta
            && (v.kind == "end" || v.kind == "begin_end")
        {
            xml.push_str(&format!(
                "        <ending number=\"{}\" type=\"{}\"/>\n",
                if measure.volta_unnumbered {
                    String::new()
                } else {
                    musicxml_ending_number(v).to_string()
                },
                if measure.volta_discontinue {
                    "discontinue"
                } else {
                    "stop"
                }
            ));
        }
        if matches!(
            measure.barline_right,
            Barline::RepeatEnd | Barline::RepeatBoth
        ) {
            xml.push_str("        <repeat direction=\"backward\"/>\n");
        }
        xml.push_str("      </barline>\n");
    }
}

use super::*;
use acorde_core::ScoreSettings;

/// The bar's `<attributes>` block and, in the first bar, the opening tempo.
pub(super) fn push_attributes(
    xml: &mut String,
    bar: &Bar<'_>,
    measure_time: &TimeSignature,
    opening_mark: OpeningMark<'_>,
) {
    let &Bar {
        score,
        pi,
        part,
        staff,
        i,
        measure,
    } = bar;
    // A run of one-measure repeats opens with a start marker and closes with a stop marker
    // in the first measure after it.
    let previous_repeat = i > 0 && staff.measures[i - 1].measure_repeat.is_some();
    let repeat_marker = match (measure.measure_repeat, previous_repeat) {
                (Some(count), false) => Some(format!(
                    "        <measure-style>\n          <measure-repeat type=\"start\">{count}</measure-repeat>\n        </measure-style>\n"
                )),
                (None, true) => Some(
                    "        <measure-style>\n          <measure-repeat type=\"stop\"/>\n        </measure-style>\n"
                        .to_string(),
                ),
                _ => None,
            };

    // Attributes. MusicXML attributes persist until changed, so emit the
    // score defaults in the first measure and measure-local overrides
    // wherever they occur. Omitting a later time signature makes a
    // valid score serialize with the wrong cursor length.
    // A bar clef change on a later staff is written with that staff's number.
    let extra_staff_clef_change = i > 0
        && part
            .staves
            .iter()
            .skip(1)
            .any(|extra| extra.measures.get(i).is_some_and(|m| m.clef.is_some()));
    if i == 0
        || measure.key_sig.is_some()
        || measure.time_sig.is_some()
        || measure.time_symbol.is_some()
        || measure.clef.is_some()
        || measure.tablature_change.is_some()
        || extra_staff_clef_change
    {
        xml.push_str("      <attributes>\n");
        if i == 0 {
            xml.push_str(&format!("        <divisions>{}</divisions>\n", divisions()));
        }
        push_key_and_time(xml, bar, measure_time);
        push_staves_and_symbol(xml, bar);
        push_clefs(xml, bar);
        push_staff_details(xml, bar);
        push_transpose(xml, bar);
        if let Some(count) = measure.multi_rest_count
            && count >= 2
        {
            xml.push_str("        <measure-style>\n");
            xml.push_str(&format!(
                "          <multiple-rest>{}</multiple-rest>\n",
                count
            ));
            xml.push_str("        </measure-style>\n");
        }
        if let Some(marker) = &repeat_marker {
            xml.push_str(marker);
        }
        xml.push_str("      </attributes>\n");
        // The opening tempo, once, in the first part: a marked tempo (any part's
        // first bar) as a metronome mark, otherwise the playback tempo as a bare
        // `<sound>` that draws nothing. The default 120 is written only where the
        // source wrote it, so a score without a tempo does not gain one. Later bars write only their own tempo changes
        // (an attributes block for a key, time or clef change is no tempo mark).
        let has_own_tempo = score.settings.tempo_bpm != ScoreSettings::default().tempo_bpm
            || measure
                .tempo_changes
                .iter()
                .any(|change| change.position_beats.abs() <= 1e-9);
        if i == 0
            && pi == 0
            && has_own_tempo
            && opening_mark.is_none_or(|(_, bpm, measure)| {
                bpm.is_none()
                    && measure
                        .metronome_mark
                        .as_ref()
                        .is_some_and(|mark| mark.position_beats.is_some())
            })
        {
            xml.push_str(&format!(
                "      <sound tempo=\"{}\"/>\n",
                score.settings.tempo_bpm
            ));
        }
        if i == 0
            && pi == 0
            && let Some((_, bpm, tempo_measure)) = opening_mark
        {
            push_tempo_direction(xml, bpm, Some(tempo_measure));
        }
    } else if let Some(count) = measure.multi_rest_count
        && count >= 2
    {
        xml.push_str("      <attributes>\n");
        xml.push_str("        <measure-style>\n");
        xml.push_str(&format!(
            "          <multiple-rest>{}</multiple-rest>\n",
            count
        ));
        xml.push_str("        </measure-style>\n");
        if let Some(marker) = &repeat_marker {
            xml.push_str(marker);
        }
        xml.push_str("      </attributes>\n");
    } else if let Some(marker) = &repeat_marker {
        xml.push_str("      <attributes>\n");
        xml.push_str(marker);
        xml.push_str("      </attributes>\n");
    }
}

fn push_key_and_time(xml: &mut String, bar: &Bar<'_>, measure_time: &TimeSignature) {
    let &Bar {
        score, i, measure, ..
    } = bar;
    // A first bar whose source wrote no key, meter or clef says nothing again,
    // unless an edit has since moved the value off the default.
    let skip_key = i == 0
        && measure.key_unwritten
        && *measure
            .key_sig
            .as_ref()
            .unwrap_or(&score.settings.key_signature)
            == acorde_core::KeySignature::default();
    let skip_time = i == 0
        && measure.time_unwritten
        && measure.time_symbol.is_none()
        && measure_time.numerator == 4
        && measure_time.denominator == 4;
    // Keys with positions inside the bar are written among its notes.
    if (i == 0 || measure.key_sig.is_some()) && !skip_key && written_mid_keys(measure).is_empty() {
        let key = measure
            .key_sig
            .as_ref()
            .unwrap_or(&score.settings.key_signature);
        // Keys that differ between the staves of one part are numbered by staff.
        let staff_keys: Vec<&acorde_core::KeySignature> = bar
            .part
            .staves
            .iter()
            .skip(1)
            .filter_map(|staff| staff.measures.get(i)?.key_sig.as_ref())
            .collect();
        let numbered = staff_keys.iter().any(|other| *other != key);
        push_key(xml, key, &measure.key_steps, numbered.then_some(1));
        if numbered {
            for (index, staff) in bar.part.staves.iter().enumerate().skip(1) {
                let other = staff.measures.get(i);
                if let Some(other_key) = other.and_then(|m| m.key_sig.as_ref()) {
                    let steps = other.map_or(&[][..], |m| &m.key_steps);
                    push_key(xml, other_key, steps, Some(index + 1));
                }
            }
        }
    }
    if (i == 0 || measure.time_sig.is_some() || measure.time_symbol.is_some()) && !skip_time {
        let ts = measure_time;
        let symbol = match (measure.time_symbol, ts.numerator, ts.denominator) {
            (Some(acorde_core::TimeSymbol::Common), 4, 4) => " symbol=\"common\"",
            (Some(acorde_core::TimeSymbol::Cut), 2, 2)
            | (Some(acorde_core::TimeSymbol::Cut), 4, 2) => " symbol=\"cut\"",
            _ => "",
        };
        let hidden = if measure.time_sig_hidden {
            " print-object=\"no\""
        } else {
            ""
        };
        match measure.time_display.as_ref().filter(|d| d.time == *ts) {
            Some(display) => push_time_display(xml, display, hidden),
            None => {
                xml.push_str(&format!("        <time{symbol}{hidden}>\n"));
                xml.push_str(&format!("          <beats>{}</beats>\n", ts.numerator));
                xml.push_str(&format!(
                    "          <beat-type>{}</beat-type>\n",
                    ts.denominator
                ));
                xml.push_str("        </time>\n");
            }
        }
    }
}

fn push_staves_and_symbol(xml: &mut String, bar: &Bar<'_>) {
    let &Bar { part, i, .. } = bar;
    if i == 0 && part.staves.len() > 1 {
        // Declare every canonical staff, including an empty one, so the staff
        // count and note staff ownership survive a MusicXML round-trip.
        xml.push_str(&format!("        <staves>{}</staves>\n", part.staves.len()));
    }
    if i == 0
        && let Some(group) = part.staff_groups.first()
    {
        let symbol = match group.symbol {
            PartGroupSymbol::None => "none",
            PartGroupSymbol::Brace => "brace",
            PartGroupSymbol::Line => "line",
            PartGroupSymbol::Bracket => "bracket",
            PartGroupSymbol::Square => "square",
            _ => "none",
        };
        xml.push_str(&format!(
            "        <part-symbol top-staff=\"{}\" bottom-staff=\"{}\">{symbol}</part-symbol>\n",
            group.first_staff + 1,
            group.last_staff + 1
        ));
    }
}

fn push_clefs(xml: &mut String, bar: &Bar<'_>) {
    let &Bar {
        part,
        staff,
        i,
        measure,
        ..
    } = bar;
    let skip_clef = |clef: &acorde_core::Clef, measure: Option<&acorde_core::Measure>| {
        measure.is_some_and(|m| m.clef_unwritten && m.clef_display.is_none())
            && *clef == acorde_core::Clef::Treble
    };
    if (i == 0 || measure.clef.is_some())
        && !(i == 0 && skip_clef(measure.clef.as_ref().unwrap_or(&staff.clef), Some(measure)))
    {
        let clef = measure.clef.as_ref().unwrap_or(&staff.clef);
        xml.push_str(&musicxml_clef(None, clef, measure.clef_display.as_ref()));
    }
    if i > 0 {
        for (staff_number, extra_staff) in part.staves.iter().enumerate().skip(1) {
            if let Some(clef) = extra_staff.measures.get(i).and_then(|m| m.clef.as_ref()) {
                xml.push_str(&musicxml_clef(
                    Some(staff_number + 1),
                    clef,
                    extra_staff.measures[i].clef_display.as_ref(),
                ));
            }
        }
    }
    if i == 0 {
        for (staff_number, extra_staff) in part.staves.iter().enumerate().skip(1) {
            if !skip_clef(&extra_staff.clef, extra_staff.measures.first()) {
                xml.push_str(&musicxml_clef(
                    Some(staff_number + 1),
                    &extra_staff.clef,
                    extra_staff
                        .measures
                        .first()
                        .and_then(|m| m.clef_display.as_ref()),
                ));
            }
            push_extra_staff_details(xml, staff_number, extra_staff);
        }
    }
}

fn push_extra_staff_details(
    xml: &mut String,
    staff_number: usize,
    extra_staff: &acorde_core::Staff,
) {
    if extra_staff.tablature.is_some() || extra_staff.presentation.lines != 5 {
        xml.push_str(&format!(
            "        <staff-details number=\"{}\">\n          <staff-lines>{}</staff-lines>\n",
            staff_number + 1,
            extra_staff
                .tablature
                .as_ref()
                .map_or(extra_staff.presentation.lines, |tab| tab.lines),
        ));
        if let Some(tab) = &extra_staff.tablature {
            for (index, &midi) in tab.tuning_midi.iter().enumerate() {
                if index >= usize::from(tab.lines) {
                    break;
                }
                let (step, alter, octave) = midi_to_musicxml_tuning(midi);
                xml.push_str(&format!(
                                        "          <staff-tuning line=\"{}\"><tuning-step>{}</tuning-step><tuning-alter>{}</tuning-alter><tuning-octave>{}</tuning-octave></staff-tuning>\n",
                                        index + 1,
                                        step,
                                        alter,
                                        octave
                                    ));
            }
            push_capo(xml, tab.capo);
        }
        xml.push_str("        </staff-details>\n");
    }
}

fn push_staff_details(xml: &mut String, bar: &Bar<'_>) {
    let &Bar {
        staff, i, measure, ..
    } = bar;
    let tablature = if let Some(change) = measure.tablature_change.as_ref() {
        Some(change)
    } else if i == 0 {
        staff.tablature.as_ref()
    } else {
        None
    };
    if let Some(tab) = tablature {
        xml.push_str("        <staff-details>\n");
        xml.push_str(&format!(
            "          <staff-lines>{}</staff-lines>\n",
            tab.lines
        ));
        for (index, &midi) in tab.tuning_midi.iter().enumerate() {
            if index >= usize::from(tab.lines) {
                break;
            }
            let (step, alter, octave) = midi_to_musicxml_tuning(midi);
            xml.push_str(&format!(
                            "          <staff-tuning line=\"{}\"><tuning-step>{}</tuning-step><tuning-alter>{}</tuning-alter><tuning-octave>{}</tuning-octave></staff-tuning>\n",
                            index + 1,
                            step,
                            alter,
                            octave
                        ));
        }
        push_capo(xml, tab.capo);
        xml.push_str("        </staff-details>\n");
    } else if i == 0 && staff.presentation.lines != 5 {
        xml.push_str("        <staff-details>\n");
        xml.push_str(&format!(
            "          <staff-lines>{}</staff-lines>\n",
            staff.presentation.lines
        ));
        xml.push_str("        </staff-details>\n");
    }
}

fn push_transpose(xml: &mut String, bar: &Bar<'_>) {
    let &Bar { staff, i, .. } = bar;
    if i == 0 && staff.transpose_semitones != 0 {
        // Whole octaves go to `<octave-change>`; `<diatonic>` gives the letter
        // distance importers use to spell the written notes.
        let semitones = i32::from(staff.transpose_semitones);
        let (octaves, chromatic) = (semitones / 12, semitones % 12);
        const STEPS: [i32; 12] = [0, 1, 1, 2, 2, 3, 3, 4, 5, 5, 6, 6];
        let diatonic = chromatic.signum() * STEPS[chromatic.unsigned_abs() as usize];
        xml.push_str("        <transpose>\n");
        xml.push_str(&format!(
                        "          <diatonic>{diatonic}</diatonic>\n          <chromatic>{chromatic}</chromatic>\n"
                    ));
        if octaves != 0 {
            xml.push_str(&format!(
                "          <octave-change>{octaves}</octave-change>\n"
            ));
        }
        xml.push_str("        </transpose>\n");
    }
}

pub(super) fn push_key(
    xml: &mut String,
    key: &acorde_core::KeySignature,
    steps: &[acorde_core::KeyStep],
    staff: Option<usize>,
) {
    match staff {
        Some(number) => xml.push_str(&format!("        <key number=\"{number}\">\n")),
        None => xml.push_str("        <key>\n"),
    }
    if key.fifths == 0 && !steps.is_empty() {
        for step in steps {
            xml.push_str(&format!(
                "          <key-step>{}</key-step><key-alter>{}</key-alter>\n",
                escape_xml(&step.step),
                escape_xml(&step.alter)
            ));
        }
    } else {
        xml.push_str(&format!("          <fifths>{}</fifths>\n", key.fifths));
        xml.push_str(&format!(
            "          <mode>{}</mode>\n",
            escape_xml(&key.mode)
        ));
    }
    xml.push_str("        </key>\n");
}

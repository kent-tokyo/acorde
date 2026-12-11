use super::initial_mix_controller;
use crate::Error;
use acorde_core::{
    AccidentalDisplay, Articulation, Barline, BeamState, Duration, GuitarTechnique, HairpinKind,
    HarpPedalPosition, NotationSpanner, NotationSpannerKind, Note, NoteAddr, NoteHead, PartGroup,
    PartGroupSymbol, Score, TextStyle, TimeSignature, compute_beams,
};

const DIVISIONS: u32 = 480;

/// Export authored beam states without adding default visual grouping.
pub fn serialize_musicxml(score: &Score) -> Result<String, Error> {
    serialize_musicxml_inner(score, false)
}

/// Add beat-based beams to voices without authored beams for readers that do not auto-beam.
/// This changes the MusicXML's explicit beam state and should be used only for display exports.
pub fn serialize_musicxml_with_auto_beams(score: &Score) -> Result<String, Error> {
    serialize_musicxml_inner(score, true)
}

fn serialize_musicxml_inner(
    score: &Score,
    auto_beam_unmarked_voices: bool,
) -> Result<String, Error> {
    for part in &score.parts {
        if part.staff_groups.iter().any(|group| {
            group.first_staff > group.last_staff || group.last_staff >= part.staves.len()
        }) {
            return Err(Error::Xml("staff group range is out of bounds".into()));
        }
    }
    for styled in score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .flat_map(|staff| &staff.measures)
        .flat_map(|measure| &measure.texts)
    {
        if let Some(beats) = styled.position_beats {
            let ticks = beats * f64::from(DIVISIONS);
            if !ticks.is_finite() || ticks.abs() >= i64::MAX as f64 {
                return Err(Error::Xml("measure direction beat is out of range".into()));
            }
        }
    }
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<score-partwise version=\"4.0\">\n");

    xml.push_str("  <work>\n");
    if !score.metadata.work_number.is_empty() {
        xml.push_str(&format!(
            "    <work-number>{}</work-number>\n",
            escape_xml(&score.metadata.work_number)
        ));
    }
    xml.push_str(&format!(
        "    <work-title>{}</work-title>\n",
        escape_xml(&score.metadata.title)
    ));
    xml.push_str("  </work>\n");

    if !score.metadata.movement_title.is_empty() {
        xml.push_str(&format!(
            "  <movement-title>{}</movement-title>\n",
            escape_xml(&score.metadata.movement_title)
        ));
    }

    if !score.metadata.composer.is_empty()
        || !score.metadata.lyricist.is_empty()
        || !score.metadata.copyright.is_empty()
    {
        xml.push_str("  <identification>\n");
        for (kind, value) in [
            ("composer", &score.metadata.composer),
            ("lyricist", &score.metadata.lyricist),
        ] {
            if !value.is_empty() {
                xml.push_str(&format!(
                    "    <creator type=\"{kind}\">{}</creator>\n",
                    escape_xml(value)
                ));
            }
        }
        if !score.metadata.copyright.is_empty() {
            xml.push_str(&format!(
                "    <rights>{}</rights>\n",
                escape_xml(&score.metadata.copyright)
            ));
        }
        xml.push_str("  </identification>\n");
    }

    for (kind, text) in [
        ("title", &score.metadata.print_title),
        ("subtitle", &score.metadata.print_subtitle),
        ("dedication", &score.metadata.print_dedication),
    ] {
        if !text.is_empty() {
            xml.push_str(&format!("  <credit page=\"1\"><credit-type>{kind}</credit-type><credit-words>{}</credit-words></credit>\n", escape_xml(text)));
        }
    }

    xml.push_str("  <part-list>\n");
    // Assign a stable 1-based number to each group in declaration order.
    let numbered_groups: Vec<(&PartGroup, u32)> = score
        .part_groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g, (i + 1) as u32))
        .collect();

    for (pi, part) in score.parts.iter().enumerate() {
        // Emit group starts before this part index.
        for (g, n) in &numbered_groups {
            if g.first_part == pi {
                let sym = match g.symbol {
                    PartGroupSymbol::None => "none",
                    PartGroupSymbol::Square => "square",
                    PartGroupSymbol::Brace => "brace",
                    PartGroupSymbol::Line => "line",
                    PartGroupSymbol::Bracket => "bracket",
                    _ => "none",
                };
                xml.push_str(&format!("    <part-group type=\"start\" number=\"{n}\">\n"));
                xml.push_str(&format!("      <group-symbol>{sym}</group-symbol>\n"));
                if g.barlines_connect {
                    xml.push_str("      <group-barline>yes</group-barline>\n");
                }
                xml.push_str("    </part-group>\n");
            }
        }
        xml.push_str(&format!(
            "    <score-part id=\"{}\">\n",
            escape_xml(&musicxml_part_id(&part.id))
        ));
        xml.push_str(&format!(
            "      <part-name{}>{}</part-name>\n",
            if part.name_hidden {
                " print-object=\"no\""
            } else {
                ""
            },
            escape_xml(&part.name)
        ));
        if !part.short_name.is_empty() {
            xml.push_str(&format!(
                "      <part-abbreviation{}>{}</part-abbreviation>\n",
                if part.short_name_hidden {
                    " print-object=\"no\""
                } else {
                    ""
                },
                escape_xml(&part.short_name)
            ));
        }
        for instrument in &part.percussion_instruments {
            xml.push_str(&format!(
                "      <score-instrument id=\"{}\">\n",
                escape_xml(&instrument.id)
            ));
            // <instrument-name> is required; <midi-unpitched> belongs to <midi-instrument>.
            xml.push_str(&format!(
                "        <instrument-name>{}</instrument-name>\n",
                escape_xml(instrument.name.as_deref().unwrap_or(&instrument.id))
            ));
            xml.push_str("      </score-instrument>\n");
        }
        let part_instrument_id = format!("{}-I1", musicxml_part_id(&part.id));
        for instrument in &part.percussion_instruments {
            // MusicXML numbers programs and percussion keys from 1; the model holds 0-based values.
            // These come before the part's own channel so that its program is read last.
            let program = instrument
                .midi_program
                .filter(|program| *program < 128 && instrument.id != part_instrument_id)
                .map(|program| format!("<midi-program>{}</midi-program>", program + 1));
            let key = instrument
                .midi_unpitched
                .filter(|key| *key < 128)
                .map(|key| format!("<midi-unpitched>{}</midi-unpitched>", key + 1));
            if program.is_some() || key.is_some() {
                xml.push_str(&format!(
                    "      <midi-instrument id=\"{}\">{}{}</midi-instrument>\n",
                    escape_xml(&instrument.id),
                    program.unwrap_or_default(),
                    key.unwrap_or_default()
                ));
            }
        }
        xml.push_str(&format!(
            "      <midi-instrument id=\"{}-I1\">\n",
            escape_xml(&musicxml_part_id(&part.id))
        ));
        xml.push_str(&format!(
            "        <midi-channel>{}</midi-channel>\n",
            part.midi_channel + 1
        ));
        xml.push_str(&format!(
            "        <midi-program>{}</midi-program>\n",
            part.midi_program + 1
        ));
        if let Some((_, value)) = initial_mix_controller(part, 7) {
            xml.push_str(&format!(
                "        <volume>{}</volume>\n",
                f64::from(value) * 100.0 / 127.0
            ));
        }
        if let Some((_, value)) = initial_mix_controller(part, 10) {
            xml.push_str(&format!(
                "        <pan>{}</pan>\n",
                f64::from(value) * 180.0 / 127.0 - 90.0
            ));
        }
        xml.push_str("      </midi-instrument>\n");
        xml.push_str("    </score-part>\n");
        // Emit group stops after this part index.
        for (g, n) in &numbered_groups {
            if g.last_part == pi {
                xml.push_str(&format!("    <part-group type=\"stop\" number=\"{n}\"/>\n"));
            }
        }
    }
    xml.push_str("  </part-list>\n");

    let opening_mark = score
        .parts
        .iter()
        .enumerate()
        .find_map(|(part_index, part)| {
            let measure = part.staves.first()?.measures.first()?;
            (measure.tempo.is_some() || measure.metronome_mark.is_some()).then_some((
                part_index,
                measure.tempo,
                measure,
            ))
        });

    for (pi, part) in score.parts.iter().enumerate() {
        xml.push_str(&format!(
            "  <part id=\"{}\">\n",
            escape_xml(&musicxml_part_id(&part.id))
        ));
        let staff = match part.staves.first() {
            Some(s) => s,
            None => {
                xml.push_str("  </part>\n");
                continue;
            }
        };

        let mut serial_time = score.settings.time_signature.clone();
        for (i, measure) in staff.measures.iter().enumerate() {
            if let Some(time) = &measure.time_sig {
                serial_time = time.clone();
            }
            let measure_time = &serial_time;
            let bar_ticks = time_signature_ticks(measure_time).unwrap_or(DIVISIONS * 4);
            let measure_ticks = measure
                .actual_length
                .and_then(measure_length_ticks)
                .unwrap_or(bar_ticks);
            // A shortened first bar is a pickup: MusicXML marks it as not counted.
            let implicit = if i == 0 && measure_ticks < bar_ticks {
                " implicit=\"yes\""
            } else {
                ""
            };
            xml.push_str(&format!(
                "    <measure number=\"{}\"{implicit}>\n",
                measure.number
            ));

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
                        musicxml_ending_number(v),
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
                    xml.push_str(&format!("        <divisions>{}</divisions>\n", DIVISIONS));
                }
                if i == 0 || measure.key_sig.is_some() {
                    let key = measure
                        .key_sig
                        .as_ref()
                        .unwrap_or(&score.settings.key_signature);
                    xml.push_str("        <key>\n");
                    xml.push_str(&format!("          <fifths>{}</fifths>\n", key.fifths));
                    xml.push_str(&format!("          <mode>{}</mode>\n", key.mode));
                    xml.push_str("        </key>\n");
                }
                if i == 0 || measure.time_sig.is_some() || measure.time_symbol.is_some() {
                    let ts = measure_time;
                    let symbol = match (measure.time_symbol, ts.numerator, ts.denominator) {
                        (Some(acorde_core::TimeSymbol::Common), 4, 4) => " symbol=\"common\"",
                        (Some(acorde_core::TimeSymbol::Cut), 2, 2) => " symbol=\"cut\"",
                        _ => "",
                    };
                    let hidden = if measure.time_sig_hidden {
                        " print-object=\"no\""
                    } else {
                        ""
                    };
                    xml.push_str(&format!("        <time{symbol}{hidden}>\n"));
                    xml.push_str(&format!("          <beats>{}</beats>\n", ts.numerator));
                    xml.push_str(&format!(
                        "          <beat-type>{}</beat-type>\n",
                        ts.denominator
                    ));
                    xml.push_str("        </time>\n");
                }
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
                    xml.push_str(&format!("        <part-symbol top-staff=\"{}\" bottom-staff=\"{}\">{symbol}</part-symbol>\n", group.first_staff + 1, group.last_staff + 1));
                }
                if i == 0 || measure.clef.is_some() {
                    let clef = measure.clef.as_ref().unwrap_or(&staff.clef);
                    xml.push_str(&musicxml_clef(None, clef));
                }
                if i > 0 {
                    for (staff_number, extra_staff) in part.staves.iter().enumerate().skip(1) {
                        if let Some(clef) =
                            extra_staff.measures.get(i).and_then(|m| m.clef.as_ref())
                        {
                            xml.push_str(&musicxml_clef(Some(staff_number + 1), clef));
                        }
                    }
                }
                if i == 0 {
                    for (staff_number, extra_staff) in part.staves.iter().enumerate().skip(1) {
                        xml.push_str(&musicxml_clef(Some(staff_number + 1), &extra_staff.clef));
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
                                push_capo(&mut xml, tab.capo);
                            }
                            xml.push_str("        </staff-details>\n");
                        }
                    }
                }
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
                    push_capo(&mut xml, tab.capo);
                    xml.push_str("        </staff-details>\n");
                } else if i == 0 && staff.presentation.lines != 5 {
                    xml.push_str("        <staff-details>\n");
                    xml.push_str(&format!(
                        "          <staff-lines>{}</staff-lines>\n",
                        staff.presentation.lines
                    ));
                    xml.push_str("        </staff-details>\n");
                }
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
                // `<sound>` that draws nothing. Later bars write only their own tempo changes
                // (an attributes block for a key, time or clef change is no tempo mark).
                if i == 0 && pi == 0 && opening_mark.is_none() {
                    xml.push_str(&format!(
                        "      <sound tempo=\"{}\"/>\n",
                        score.settings.tempo_bpm
                    ));
                }
                if i == 0
                    && pi == 0
                    && let Some((_, bpm, tempo_measure)) = opening_mark
                {
                    push_tempo_direction(&mut xml, bpm, Some(tempo_measure));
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

            // Per-measure tempo change (measures after the first)
            if i > 0 && (measure.tempo.is_some() || measure.metronome_mark.is_some()) {
                push_tempo_direction(&mut xml, measure.tempo, Some(measure));
            }

            // Navigation mark
            if let Some(nav) = &measure.navigation {
                let (dtype_xml, sound_attr) = navigation_direction(nav);
                xml.push_str("      <direction placement=\"above\">\n");
                xml.push_str("        <direction-type>\n");
                xml.push_str(&format!("          {}\n", dtype_xml));
                xml.push_str("        </direction-type>\n");
                if let Some(attr) = sound_attr {
                    xml.push_str(&format!("        <sound {}=\"yes\"/>\n", attr));
                }
                xml.push_str("      </direction>\n");
            }

            // Rehearsal mark
            if let Some(reh) = &measure.rehearsal {
                let attrs = measure_text_direction_attrs(measure, TextStyle::RehearsalMark, reh);
                xml.push_str(&format!("      <direction{}>\n", attrs));
                xml.push_str("        <direction-type>\n");
                xml.push_str(&format!(
                    "          <rehearsal{}>{}</rehearsal>\n",
                    styled_text_position_attrs(measure_styled_text(
                        measure,
                        TextStyle::RehearsalMark,
                        reh
                    )),
                    escape_xml(reh)
                ));
                xml.push_str("        </direction-type>\n");
                xml.push_str(&styled_text_offset_xml(measure_styled_text(
                    measure,
                    TextStyle::RehearsalMark,
                    reh,
                )));
                xml.push_str("      </direction>\n");
            }

            // Exact tempi later in the bar, each written as the `<sound tempo>` of the direction
            // at its position (or of a direction of its own) so it keeps its place on import.
            let mut later_tempi: Vec<acorde_core::TempoChange> = measure
                .tempo_changes
                .iter()
                .filter(|change| {
                    change.position_beats.is_finite()
                        && change.position_beats > 1e-9
                        && change.bpm.is_finite()
                        && change.bpm > 0.0
                })
                .copied()
                .collect();

            // Tempo text
            let tempo_text_emitted_with_sound = if i == 0 {
                opening_mark.is_some_and(|(source_part, _, _)| source_part == pi)
            } else {
                measure.tempo.is_some() || measure.metronome_mark.is_some()
            };
            if let Some(text) = &measure.tempo_text
                && !tempo_text_emitted_with_sound
            {
                let attrs = measure_text_direction_attrs(measure, TextStyle::Generic, text);
                xml.push_str(&format!("      <direction{}>\n", attrs));
                xml.push_str("        <direction-type>\n");
                xml.push_str(&format!(
                    "          <words{}>{}</words>\n",
                    styled_text_position_attrs(measure_styled_text(
                        measure,
                        TextStyle::Generic,
                        text
                    )),
                    escape_xml(text)
                ));
                xml.push_str("        </direction-type>\n");
                let styled = measure_styled_text(measure, TextStyle::Generic, text);
                xml.push_str(&styled_text_offset_xml(styled));
                push_later_tempo_sound(&mut xml, &mut later_tempi, styled);
                xml.push_str("      </direction>\n");
            }

            // Expression text (dolce, espressivo, etc. — no <sound> element)
            if let Some(text) = &measure.expression_text {
                let attrs = measure_text_direction_attrs(measure, TextStyle::Expression, text);
                xml.push_str(&format!("      <direction{}>\n", attrs));
                xml.push_str("        <direction-type>\n");
                xml.push_str(&format!(
                    "          <words{}>{}</words>\n",
                    styled_text_position_attrs(measure_styled_text(
                        measure,
                        TextStyle::Expression,
                        text
                    )),
                    escape_xml(text)
                ));
                xml.push_str("        </direction-type>\n");
                xml.push_str(&styled_text_offset_xml(measure_styled_text(
                    measure,
                    TextStyle::Expression,
                    text,
                )));
                xml.push_str("      </direction>\n");
            }

            for diagram in &measure.harp_pedal_diagrams {
                let placement = diagram
                    .placement
                    .as_deref()
                    .filter(|placement| matches!(*placement, "above" | "below"))
                    .map(|placement| format!(" placement=\"{placement}\""))
                    .unwrap_or_default();
                xml.push_str(&format!("      <direction{placement}>\n"));
                xml.push_str("        <direction-type>\n          <harp-pedals>\n");
                for (step, position) in ["D", "C", "B", "E", "F", "G", "A"]
                    .iter()
                    .zip(diagram.positions.iter())
                {
                    let alter = match position {
                        HarpPedalPosition::Flat => -1,
                        HarpPedalPosition::Natural => 0,
                        HarpPedalPosition::Sharp => 1,
                    };
                    xml.push_str(&format!(
                        "            <pedal-tuning><pedal-step>{step}</pedal-step><pedal-alter>{alter}</pedal-alter></pedal-tuning>\n"
                    ));
                }
                xml.push_str(
                    "          </harp-pedals>\n        </direction-type>\n      </direction>\n",
                );
            }

            if let Some(last_group) = measure.figured_bass_groups.last()
                && last_group.figures != measure.figured_bass
            {
                return Err(Error::Xml(
                    "legacy figured-bass figures disagree with the final positioned group".into(),
                ));
            }
            if measure.figured_bass_groups.is_empty() && !measure.figured_bass.is_empty() {
                xml.push_str("      <figured-bass>\n");
                for figure in &measure.figured_bass {
                    xml.push_str("        <figure>\n");
                    if let Some(prefix) = &figure.prefix {
                        xml.push_str(&format!(
                            "          <prefix>{}</prefix>\n",
                            escape_xml(prefix)
                        ));
                    }
                    if !figure.number.is_empty() {
                        xml.push_str(&format!(
                            "          <figure-number>{}</figure-number>\n",
                            escape_xml(&figure.number)
                        ));
                    }
                    if let Some(alter) = &figure.alter {
                        xml.push_str(&format!(
                            "          <figure-alter>{}</figure-alter>\n",
                            escape_xml(alter)
                        ));
                    }
                    if let Some(suffix) = &figure.suffix {
                        xml.push_str(&format!(
                            "          <suffix>{}</suffix>\n",
                            escape_xml(suffix)
                        ));
                    }
                    if figure.extender {
                        xml.push_str("          <extend type=\"start\"/>\n");
                    }
                    xml.push_str("        </figure>\n");
                }
                xml.push_str("      </figured-bass>\n");
            }

            // A timed dynamic may occur during a sustained note or rest.
            for (staff_index, staff) in part.staves.iter().enumerate() {
                if let Some(measure) = staff.measures.get(i) {
                    for direction in &measure.timed_dynamics {
                        if !direction.position_beats.is_finite() || direction.position_beats < 0.0 {
                            continue;
                        }
                        let placement = match direction.above {
                            Some(true) => " placement=\"above\"",
                            Some(false) => " placement=\"below\"",
                            None => "",
                        };
                        let offset =
                            (direction.position_beats * f64::from(DIVISIONS)).round() as u64;
                        xml.push_str(&format!(
                            "      <direction{placement}><direction-type><dynamics>"
                        ));
                        if direction.components.is_empty() {
                            xml.push_str(&format!("<{}/>", direction.dynamic.to_musicxml_str()));
                        } else {
                            for component in &direction.components {
                                match component {
                                    acorde_core::DynamicDirectionComponent::Dynamic(dynamic) => {
                                        xml.push_str(&format!("<{}/>", dynamic.to_musicxml_str()));
                                    }
                                    acorde_core::DynamicDirectionComponent::Text(text) => {
                                        xml.push_str(&format!(
                                            "<other-dynamics>{}</other-dynamics>",
                                            escape_xml(text)
                                        ));
                                    }
                                    _ => {}
                                }
                            }
                        }
                        xml.push_str(&format!("</dynamics></direction-type><offset>{offset}</offset><staff>{}</staff></direction>\n", staff_index + 1));
                    }
                }
            }

            // These directions are emitted at the measure cursor origin; offset preserves
            // their independent score-time position even when it falls inside a note.
            for (staff_index, event_index, direction) in
                part.staves
                    .iter()
                    .enumerate()
                    .filter_map(|(staff_index, staff)| {
                        staff.measures.get(i).map(|measure| (staff_index, measure))
                    })
                    .flat_map(|(staff_index, measure)| {
                        measure.timed_pedals.iter().enumerate().map(
                            move |(event_index, direction)| (staff_index, event_index, direction),
                        )
                    })
            {
                if !direction.position_beats.is_finite() || direction.position_beats < 0.0 {
                    continue;
                }
                if score.spanners.iter().any(|spanner| {
                    [true, false].into_iter().any(|down| {
                        let address = if down { &spanner.start } else { &spanner.end };
                        address.part == pi
                            && address.staff == staff_index
                            && paired_timed_pedal(score, spanner, down).is_some_and(
                                |(paired_measure, paired_index, _)| {
                                    paired_measure == i && paired_index == event_index
                                },
                            )
                    })
                }) {
                    continue;
                }
                let placement = direction
                    .placement
                    .as_deref()
                    .filter(|value| matches!(*value, "above" | "below"))
                    .map(|value| format!(" placement=\"{value}\""))
                    .unwrap_or_default();
                let kind = if direction.down { "start" } else { "stop" };
                let sign = if direction.hide_sign {
                    " sign=\"no\""
                } else {
                    ""
                };
                let offset = (direction.position_beats * f64::from(DIVISIONS)).round() as u64;
                xml.push_str(&format!("      <direction{placement}><direction-type><pedal type=\"{kind}\" line=\"no\" number=\"{}\"{sign}/></direction-type><offset>{offset}</offset><staff>{}</staff></direction>\n", direction.number, staff_index + 1));
            }

            let mut tempo_text_emitted = measure.tempo_text.is_some();
            let mut expression_text_emitted = measure.expression_text.is_some();
            let mut rehearsal_emitted = measure.rehearsal.is_some();
            for styled in &measure.texts {
                let already_emitted = match styled.style {
                    TextStyle::Generic
                        if tempo_text_emitted
                            && measure.tempo_text.as_deref() == Some(styled.text.as_str()) =>
                    {
                        tempo_text_emitted = false;
                        true
                    }
                    TextStyle::Expression
                        if expression_text_emitted
                            && measure.expression_text.as_deref() == Some(styled.text.as_str()) =>
                    {
                        expression_text_emitted = false;
                        true
                    }
                    TextStyle::RehearsalMark
                        if rehearsal_emitted
                            && measure.rehearsal.as_deref() == Some(styled.text.as_str()) =>
                    {
                        rehearsal_emitted = false;
                        true
                    }
                    _ => false,
                };
                if already_emitted {
                    continue;
                }
                if styled.style == TextStyle::FiguredBass {
                    if measure.figured_bass.is_empty() {
                        xml.push_str("      <figured-bass><figure><figure-number>");
                        xml.push_str(&escape_xml(&styled.text));
                        xml.push_str("</figure-number></figure></figured-bass>\n");
                    }
                    continue;
                }
                if styled.style == TextStyle::RehearsalMark {
                    let attrs = styled_direction_attrs(styled);
                    xml.push_str(&format!(
                        "      <direction{}><direction-type><rehearsal{}>",
                        attrs,
                        styled_text_position_attrs(Some(styled))
                    ));
                    xml.push_str(&escape_xml(&styled.text));
                    xml.push_str("</rehearsal></direction-type>");
                    xml.push_str(&styled_text_offset_xml(Some(styled)));
                    xml.push_str("</direction>\n");
                    continue;
                }
                if let Some(mark) = &styled.metronome {
                    // A bar's later metronome mark, written with its own words.
                    xml.push_str(&format!(
                        "      <direction{}>\n",
                        styled_direction_attrs(styled)
                    ));
                    let (before, after) = mark
                        .written
                        .as_ref()
                        .map_or(("", styled.text.as_str()), |w| {
                            (w.before.as_str(), w.after.as_str())
                        });
                    let words = |xml: &mut String, words: &str| {
                        if !words.is_empty() {
                            xml.push_str(&format!(
                                "        <direction-type><words{}>{}</words></direction-type>\n",
                                styled_text_position_attrs(Some(styled)),
                                escape_xml(words)
                            ));
                        }
                    };
                    words(&mut xml, before);
                    push_metronome_type(&mut xml, mark);
                    words(&mut xml, after);
                    xml.push_str(&styled_text_offset_xml(Some(styled)));
                    push_later_tempo_sound(&mut xml, &mut later_tempi, Some(styled));
                    xml.push_str("      </direction>\n");
                    continue;
                }
                let attrs = styled_direction_attrs(styled);
                xml.push_str(&format!(
                    "      <direction{}><direction-type><words{}>",
                    attrs,
                    styled_text_position_attrs(Some(styled))
                ));
                xml.push_str(&escape_xml(&styled.text));
                xml.push_str("</words></direction-type>");
                xml.push_str(&styled_text_offset_xml(Some(styled)));
                if styled.style == TextStyle::Generic {
                    push_later_tempo_sound(&mut xml, &mut later_tempi, Some(styled));
                }
                xml.push_str("</direction>\n");
            }
            // A later tempo with no text of its own plays without printing anything.
            for change in later_tempi.drain(..) {
                xml.push_str(&format!(
                    "      <direction><direction-type><words/></direction-type><offset>{}</offset><sound tempo=\"{}\"/></direction>\n",
                    (change.position_beats * f64::from(DIVISIONS)).round() as i64,
                    format_tempo(change.bpm)
                ));
            }

            // Text on later staves must be emitted while the measure cursor is still at zero.
            for (staff_index, extra_staff) in part.staves.iter().enumerate().skip(1) {
                if let Some(extra_measure) = extra_staff.measures.get(i) {
                    write_extra_staff_measure_text(&mut xml, extra_measure, staff_index + 1);
                }
            }

            // Emit each populated voice in stable model order. MusicXML advances one shared
            // measure cursor, so return to the measure start before every subsequent voice.
            let mut emitted_voice = false;
            validate_figured_group_order(measure)?;
            let mut emitted_figured_groups = 0usize;
            let mut cursor_ticks = 0u32;
            let mut staff_clefs: Vec<&acorde_core::MidMeasureClef> =
                measure.mid_clefs.iter().collect();
            for (voice_index, voice) in measure.voices.iter().enumerate() {
                if voice.is_empty() {
                    continue;
                }
                if emitted_voice {
                    xml.push_str("      <backup>\n");
                    xml.push_str(&format!("        <duration>{}</duration>\n", cursor_ticks));
                    xml.push_str("      </backup>\n");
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
                    push_due_mid_clefs(&mut xml, &mut clefs, note_tick, 1);
                    let next_tick =
                        note_tick.saturating_add(serialized_note_timing(note, measure_ticks).0);
                    if !note.is_grace && !note.is_cue {
                        emit_figured_groups_for_note(
                            &mut xml,
                            &voice_groups,
                            &mut next_figured_group,
                            note_tick,
                            next_tick,
                        )?;
                    }
                    note_tick = next_tick;
                    serialize_note(
                        &mut xml,
                        note,
                        musicxml_voice_number(measure, voice_index),
                        1,
                        NoteExportOptions {
                            measure_ticks,
                            auto_beam_unmarked_voices,
                        },
                        score,
                        &NoteAddr {
                            part: pi,
                            staff: 0,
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
                cursor_ticks = serialized_voice_ticks(voice, measure_ticks);
                emitted_voice = true;
            }

            if emitted_figured_groups != measure.figured_bass_groups.len() {
                return Err(Error::Xml(
                    "figured-bass groups have no following primary-voice note".into(),
                ));
            }

            // A part may contain multiple staves (for example, a piano grand
            // staff). Return to the measure start before each additional staff
            // and retain its ownership through the per-note MusicXML staff tag.
            for (staff_index, extra_staff) in part.staves.iter().enumerate().skip(1) {
                let Some(extra_measure) = extra_staff.measures.get(i) else {
                    continue;
                };
                if emitted_voice {
                    xml.push_str("      <backup>\n");
                    xml.push_str(&format!("        <duration>{}</duration>\n", cursor_ticks));
                    xml.push_str("      </backup>\n");
                }
                if let Some(last_group) = extra_measure.figured_bass_groups.last()
                    && last_group.figures != extra_measure.figured_bass
                {
                    return Err(Error::Xml(
                        "legacy figured-bass figures disagree with the final positioned group"
                            .into(),
                    ));
                }
                let mut extra_emitted_voice = false;
                validate_figured_group_order(extra_measure)?;
                let mut emitted_extra_figured_groups = 0usize;
                let mut extra_legacy_emitted = false;
                let mut staff_clefs: Vec<&acorde_core::MidMeasureClef> =
                    extra_measure.mid_clefs.iter().collect();
                for (voice_index, voice) in extra_measure.voices.iter().enumerate() {
                    if voice.is_empty() {
                        continue;
                    }
                    if extra_emitted_voice {
                        xml.push_str("      <backup>\n");
                        xml.push_str(&format!("        <duration>{}</duration>\n", cursor_ticks));
                        xml.push_str("      </backup>\n");
                    }
                    let voice_groups: Vec<_> = extra_measure
                        .figured_bass_groups
                        .iter()
                        .filter(|group| group.voice == voice_index)
                        .collect();
                    let mut next_extra_figured_group = 0usize;
                    let hosted = take_hostable_mid_clefs(&mut staff_clefs, voice, measure_ticks);
                    let mut clefs = hosted.iter().copied().peekable();
                    let mut note_tick = 0u32;
                    for (note_index, note) in voice.iter().enumerate() {
                        push_due_mid_clefs(&mut xml, &mut clefs, note_tick, staff_index + 1);
                        let next_tick =
                            note_tick.saturating_add(serialized_note_timing(note, measure_ticks).0);
                        if !note.is_grace && !note.is_cue {
                            if !extra_emitted_voice
                                && !extra_legacy_emitted
                                && extra_measure.figured_bass_groups.is_empty()
                                && !extra_measure.figured_bass.is_empty()
                            {
                                xml.push_str("      <figured-bass>\n");
                                for figure in &extra_measure.figured_bass {
                                    write_figured_bass_figure(&mut xml, figure, None);
                                }
                                xml.push_str("      </figured-bass>\n");
                                extra_legacy_emitted = true;
                            }
                            emit_figured_groups_for_note(
                                &mut xml,
                                &voice_groups,
                                &mut next_extra_figured_group,
                                note_tick,
                                next_tick,
                            )?;
                        }
                        note_tick = next_tick;
                        serialize_note(
                            &mut xml,
                            note,
                            musicxml_staff_voice_number(extra_measure, staff_index, voice_index),
                            staff_index + 1,
                            NoteExportOptions {
                                measure_ticks,
                                auto_beam_unmarked_voices,
                            },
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
                    if next_extra_figured_group != voice_groups.len() {
                        return Err(Error::Xml(
                            "figured-bass groups have no following voice note".into(),
                        ));
                    }
                    emitted_extra_figured_groups += next_extra_figured_group;
                    cursor_ticks = serialized_voice_ticks(voice, measure_ticks);
                    extra_emitted_voice = true;
                    emitted_voice = true;
                }
                if emitted_extra_figured_groups != extra_measure.figured_bass_groups.len() {
                    return Err(Error::Xml(
                        "figured-bass groups have no following staff note".into(),
                    ));
                }
            }

            // Right barline
            let has_right = !matches!(measure.barline_right, Barline::Normal)
                || measure
                    .volta
                    .as_ref()
                    .map(|v| v.kind == "end" || v.kind == "begin_end")
                    .unwrap_or(false);
            if has_right {
                xml.push_str("      <barline location=\"right\">\n");
                match measure.barline_right {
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
                        "        <ending number=\"{}\" type=\"stop\"/>\n",
                        musicxml_ending_number(v)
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

            xml.push_str("    </measure>\n");
        }
        xml.push_str("  </part>\n");
    }
    xml.push_str("</score-partwise>\n");
    Ok(xml)
}

#[derive(Clone, Copy)]
struct NoteExportOptions {
    measure_ticks: u32,
    auto_beam_unmarked_voices: bool,
}

fn serialize_note(
    xml: &mut String,
    note: &Note,
    voice_number: u32,
    staff_number: usize,
    options: NoteExportOptions,
    score: &Score,
    address: &NoteAddr,
) {
    let NoteExportOptions {
        measure_ticks,
        auto_beam_unmarked_voices,
    } = options;
    let tab_lines = score
        .parts
        .get(address.part)
        .and_then(|part| part.staves.get(address.staff))
        .and_then(|staff| staff.tablature.as_ref())
        .map(|tab| tab.lines);
    let musicxml_tab_string = |string: u8| {
        score
            .parts
            .get(address.part)
            .and_then(|part| part.staves.get(address.staff))
            .and_then(|staff| staff.tablature.as_ref())
            .and_then(|tab| (string != 0 && string <= tab.lines).then_some(tab.lines + 1 - string))
            .unwrap_or(string)
    };
    let typed_spanners: Vec<&NotationSpanner> = score
        .spanners
        .iter()
        .filter(|spanner| spanner.start == *address || spanner.end == *address)
        .collect();
    // Direction spanners start before their first note and stop after their last one (after
    // its chord members), where MusicXML import reads them back.
    serialize_typed_direction_spanners(xml, score, &typed_spanners, address, "start");
    let has_typed_endpoint =
        |kind: NotationSpannerKind| typed_spanners.iter().any(|spanner| spanner.kind == kind);

    let timed_pedal_here = |down| {
        score
            .parts
            .get(address.part)
            .and_then(|part| part.staves.get(address.staff))
            .and_then(|staff| staff.measures.get(address.measure))
            .and_then(|measure| {
                measure
                    .voices
                    .get(address.voice)
                    .map(|voice| (measure, voice))
            })
            .is_some_and(|(measure, voice)| {
                let onset: f64 = voice.iter().take(address.note).map(Note::beats).sum();
                measure
                    .timed_pedals
                    .iter()
                    .any(|pedal| pedal.down == down && (pedal.position_beats - onset).abs() < 1e-9)
            })
    };

    // Pedal start
    if note.pedal_start
        && !timed_pedal_here(true)
        && !has_typed_endpoint(NotationSpannerKind::Pedal)
    {
        xml.push_str("      <direction placement=\"below\">\n");
        xml.push_str("        <direction-type>\n");
        xml.push_str("          <pedal type=\"start\" line=\"no\"/>\n");
        xml.push_str("        </direction-type>\n");
        xml.push_str("      </direction>\n");
    }

    // Ottava start
    if let Some(ok) = &note.ottava_start
        && !has_typed_endpoint(NotationSpannerKind::Ottava)
    {
        xml.push_str("      <direction placement=\"above\">\n");
        xml.push_str("        <direction-type>\n");
        xml.push_str(&format!(
            "          <octave-shift type=\"{}\" size=\"{}\" number=\"1\"/>\n",
            ok.musicxml_type(),
            ok.musicxml_size()
        ));
        xml.push_str("        </direction-type>\n");
        xml.push_str("      </direction>\n");
    }

    // Chord symbol
    if let Some(cs) = &note.chord_symbol {
        let (root_step, root_alter) = split_note_name(&cs.root);
        xml.push_str("      <harmony");
        if let Some(placement) = &cs.placement {
            xml.push_str(&format!(" placement=\"{}\"", escape_xml(placement)));
        }
        xml.push_str(">\n");
        let written = cs.written.as_ref();
        if let Some(numeral) = written.and_then(|w| w.numeral.as_ref()) {
            xml.push_str("        <numeral>\n          <numeral-root");
            if let Some(text) = &numeral.text {
                xml.push_str(&format!(" text=\"{}\"", escape_xml(text)));
            }
            xml.push_str(&format!(">{}</numeral-root>\n", numeral.root));
            if numeral.alter != 0.0 {
                xml.push_str(&format!(
                    "          <numeral-alter>{}</numeral-alter>\n",
                    numeral.alter
                ));
            }
            if let Some(key) = &numeral.key {
                xml.push_str(&format!("          <numeral-key><numeral-fifths>{}</numeral-fifths><numeral-mode>{}</numeral-mode></numeral-key>\n", key.fifths, escape_xml(&key.mode)));
            }
            xml.push_str("        </numeral>\n");
        } else {
            xml.push_str("        <root>\n          <root-step");
            if let Some(text) = written.and_then(|w| w.root_text.as_ref()) {
                xml.push_str(&format!(" text=\"{}\"", escape_xml(text)));
            }
            xml.push_str(&format!(">{}</root-step>\n", escape_xml(root_step)));
            if root_alter != 0 {
                xml.push_str(&format!(
                    "          <root-alter>{}</root-alter>\n",
                    root_alter
                ));
            }
            xml.push_str("        </root>\n");
        }
        xml.push_str("        <kind");
        let kind_text = written
            .and_then(|w| w.kind_text.as_deref())
            .or(match cs.kind.as_str() {
                "major-add9" => Some("add9"),
                "minor-add9" => Some("madd9"),
                _ => None,
            });
        if let Some(text) = kind_text {
            xml.push_str(&format!(" text=\"{}\"", escape_xml(text)));
        }
        xml.push_str(&format!(
            ">{}</kind>\n",
            escape_xml(&musicxml_harmony_kind(&cs.kind))
        ));
        if let Some(inversion) = written.and_then(|w| w.inversion) {
            xml.push_str("        <inversion");
            if let Some(text) = written.and_then(|w| w.inversion_text.as_ref()) {
                xml.push_str(&format!(" text=\"{}\"", escape_xml(text)));
            }
            xml.push_str(&format!(">{inversion}</inversion>\n"));
        }
        if let Some(function) = &cs.harmony_function {
            xml.push_str(&format!(
                "        <function>{}</function>\n",
                escape_xml(function)
            ));
        }
        if let Some(bass) = &cs.bass {
            let (bass_step, bass_alter) = split_note_name(bass);
            xml.push_str("        <bass>\n");
            xml.push_str(&format!(
                "          <bass-step>{}</bass-step>\n",
                escape_xml(bass_step)
            ));
            if bass_alter != 0 {
                xml.push_str(&format!(
                    "          <bass-alter>{}</bass-alter>\n",
                    bass_alter
                ));
            }
            xml.push_str("        </bass>\n");
        }
        for degree in &cs.degrees {
            xml.push_str("        <degree>\n");
            xml.push_str(&format!(
                "          <degree-value>{}</degree-value>\n",
                degree.value
            ));
            // <degree-value>, <degree-alter> and <degree-type> are all required.
            xml.push_str(&format!(
                "          <degree-alter>{}</degree-alter>\n",
                degree.alter
            ));
            let kind = if degree.kind.is_empty() {
                if degree.alter != 0 { "alter" } else { "add" }
            } else {
                degree.kind.as_str()
            };
            xml.push_str(&format!(
                "          <degree-type>{}</degree-type>\n",
                escape_xml(kind)
            ));
            xml.push_str("        </degree>\n");
        }
        xml.push_str("      </harmony>\n");
    }

    // Dynamic
    if let Some(dyn_val) = &note.dynamic {
        xml.push_str(match note.dynamic_above {
            Some(true) => "      <direction placement=\"above\">\n",
            Some(false) => "      <direction placement=\"below\">\n",
            None => "      <direction>\n",
        });
        xml.push_str("        <direction-type>\n");
        xml.push_str(&format!(
            "          <dynamics><{}/></dynamics>\n",
            dyn_val.to_musicxml_str()
        ));
        xml.push_str("        </direction-type>\n");
        // The dynamic belongs to this note's staff (a cross-staff note's written staff).
        let staff = note
            .cross_staff
            .as_ref()
            .map_or(staff_number, |cross| cross.target_staff + 1);
        xml.push_str(&format!("        <staff>{staff}</staff>\n"));
        xml.push_str("      </direction>\n");
    }

    // A hairpin belongs to this note's staff (a cross-staff note's written staff).
    let direction_staff = format!(
        "        <staff>{}</staff>\n",
        note.cross_staff
            .as_ref()
            .map_or(staff_number, |cross| cross.target_staff + 1)
    );

    // Hairpin start
    if let Some(hp) = &note.hairpin_start
        && !has_typed_endpoint(NotationSpannerKind::HairpinCrescendo)
        && !has_typed_endpoint(NotationSpannerKind::HairpinDecrescendo)
    {
        let wedge_type = match hp {
            HairpinKind::Crescendo => "crescendo",
            HairpinKind::Decrescendo => "diminuendo",
        };
        let placement = match note.hairpin_above {
            Some(true) => " placement=\"above\"",
            Some(false) => " placement=\"below\"",
            None => "",
        };
        xml.push_str(&format!("      <direction{placement}>\n"));
        xml.push_str("        <direction-type>\n");
        xml.push_str(&format!("          <wedge type=\"{}\"/>\n", wedge_type));
        xml.push_str("        </direction-type>\n");
        xml.push_str(&direction_staff);
        xml.push_str("      </direction>\n");
    }

    let (dur_ticks, duration_type, dot_count, is_measure_rest) =
        serialized_note_timing(note, measure_ticks);

    let voice_notes = score
        .parts
        .get(address.part)
        .and_then(|part| part.staves.get(address.staff))
        .and_then(|staff| staff.measures.get(address.measure))
        .map(|measure| {
            (
                measure.voices.get(address.voice).map(Vec::as_slice),
                measure
                    .time_sig
                    .clone()
                    .unwrap_or_else(|| score.settings.time_signature.clone()),
            )
        });
    // Preserve authored beam states by default. Display exports may add beat grouping when
    // the whole voice is unmarked, for readers that do not auto-beam.
    let beam = voice_notes.as_ref().and_then(|(voice, time)| {
        let voice = (*voice)?;
        let state = if auto_beam_unmarked_voices
            && voice
                .iter()
                .all(|note| note.beam == BeamState::None && !note.explicit_unbeamed)
        {
            compute_beams(voice, time).get(address.note).copied()?
        } else {
            voice.get(address.note)?.beam
        };
        match state {
            BeamState::Begin => Some("begin"),
            BeamState::Continue => Some("continue"),
            BeamState::End => Some("end"),
            BeamState::ForwardHook => Some("forward hook"),
            BeamState::BackwardHook => Some("backward hook"),
            BeamState::None | BeamState::BeginEnd => None,
            _ => None,
        }
    });
    let tuplet_marks =
        voice_notes
            .as_ref()
            .and_then(|(voice, _)| *voice)
            .map_or((false, false), |voice| {
                crate::tuplet_groups(voice).iter().fold(
                    (false, false),
                    |(start, stop), &(first, last)| {
                        (start || first == address.note, stop || last == address.note)
                    },
                )
            });

    // Elements follow the MusicXML <note> content order: grace/cue, chord, pitch|rest, duration,
    // tie, instrument, voice, type, dot, time-modification, stem, notehead, staff, beam,
    // notations, lyric.
    let push_time_modification = |xml: &mut String| {
        if let Some(tuplet) = &note.tuplet {
            xml.push_str("        <time-modification>\n");
            xml.push_str(&format!(
                "          <actual-notes>{}</actual-notes>\n",
                tuplet.actual_notes
            ));
            xml.push_str(&format!(
                "          <normal-notes>{}</normal-notes>\n",
                tuplet.normal_notes
            ));
            xml.push_str("        </time-modification>\n");
        }
    };
    let staff_element = match &note.cross_staff {
        Some(cross) => format!("        <staff>{}</staff>\n", cross.target_staff + 1),
        None => format!("        <staff>{staff_number}</staff>\n"),
    };

    if note.is_rest {
        xml.push_str(&format!("      <note{}>\n", note_placement_attrs(note)));
        if note.is_cue {
            xml.push_str("        <cue/>\n");
        }
        if is_measure_rest {
            xml.push_str("        <rest measure=\"yes\"/>\n");
        } else {
            xml.push_str("        <rest/>\n");
        }
        let rest_ticks = if note.is_cue {
            cue_written_ticks(note).max(1)
        } else {
            dur_ticks
        };
        xml.push_str(&format!("        <duration>{}</duration>\n", rest_ticks));
        xml.push_str(&format!("        <voice>{voice_number}</voice>\n"));
        xml.push_str(&format!("        <type>{}</type>\n", duration_type));
        for _ in 0..dot_count {
            xml.push_str("        <dot/>\n");
        }
        push_time_modification(xml);
        xml.push_str(&staff_element);
        if let Some(beam) = beam {
            xml.push_str(&format!("        <beam number=\"1\">{beam}</beam>\n"));
        }
        serialize_notations(xml, note, &typed_spanners, address, tab_lines, tuplet_marks);
        xml.push_str("      </note>\n");
        if note.is_cue {
            xml.push_str(&format!(
                "      <backup><duration>{rest_ticks}</duration></backup>\n"
            ));
        }
    } else if let Some(pitch) = note.pitches.first() {
        let push_pitch = |xml: &mut String, pitch: &acorde_core::Pitch| {
            if note.is_unpitched {
                xml.push_str("        <unpitched>\n");
                xml.push_str(&format!(
                    "          <display-step>{}</display-step>\n",
                    pitch.step.to_char()
                ));
                xml.push_str(&format!(
                    "          <display-octave>{}</display-octave>\n",
                    pitch.octave
                ));
                xml.push_str("        </unpitched>\n");
            } else {
                xml.push_str("        <pitch>\n");
                xml.push_str(&format!(
                    "          <step>{}</step>\n",
                    pitch.step.to_char()
                ));
                if pitch.alter != 0 || pitch.microtone_cents != 0 {
                    let alter = pitch.alter as f32 + pitch.microtone_cents as f32 / 100.0;
                    xml.push_str(&format!("          <alter>{alter}</alter>\n"));
                }
                xml.push_str(&format!("          <octave>{}</octave>\n", pitch.octave));
                xml.push_str("        </pitch>\n");
            }
        };
        // Everything up to and including <staff>, shared by the principal note and chord members.
        let push_head = |xml: &mut String,
                         pitch: &acorde_core::Pitch,
                         pitch_index: usize,
                         chord_member: bool| {
            xml.push_str(&format!("      <note{}>\n", note_placement_attrs(note)));
            if note.is_grace {
                if note.grace_slash {
                    xml.push_str("        <grace slash=\"yes\"/>\n");
                } else {
                    xml.push_str("        <grace/>\n");
                }
            }
            if note.is_cue {
                xml.push_str("        <cue/>\n");
            }
            if chord_member {
                xml.push_str("        <chord/>\n");
            }
            push_pitch(xml, pitch);
            if note.is_cue && !note.is_grace {
                xml.push_str(&format!(
                    "        <duration>{}</duration>\n",
                    cue_written_ticks(note).max(1)
                ));
            } else if !note.is_grace {
                xml.push_str(&format!("        <duration>{}</duration>\n", dur_ticks));
            }
            // The cue variant of <note> has no <tie> (the <tied> notation still is written).
            if note.pitch_tie_end(pitch_index) && !note.is_cue {
                xml.push_str("        <tie type=\"stop\"/>\n");
            }
            if note.pitch_tie_start(pitch_index) && !note.is_cue {
                xml.push_str("        <tie type=\"start\"/>\n");
            }
            if let Some(instrument_id) = &note.instrument_id {
                xml.push_str(&format!(
                    "        <instrument id=\"{}\"/>\n",
                    escape_xml(instrument_id)
                ));
            }
            xml.push_str(&format!("        <voice>{voice_number}</voice>\n"));
            xml.push_str(&format!(
                "        <type>{}</type>\n",
                note.duration.to_musicxml_type()
            ));
            for _ in 0..note.dot_count {
                xml.push_str("        <dot/>\n");
            }
            if !note.is_unpitched {
                push_accidental(xml, pitch, note.accidental_display(pitch_index));
            }
            if !note.is_grace {
                push_time_modification(xml);
            }
            if let Some(up) = note.stem_up {
                xml.push_str(&format!(
                    "        <stem>{}</stem>\n",
                    if up { "up" } else { "down" }
                ));
            }
            let parenthesized = note.is_parenthesized(pitch_index);
            if note.note_head != NoteHead::Normal || parenthesized {
                let nh_str = match note.note_head {
                    NoteHead::Diamond => "diamond",
                    NoteHead::X => "x",
                    NoteHead::Slash => "slash",
                    NoteHead::Cross => "cross",
                    NoteHead::Triangle => "triangle",
                    NoteHead::Normal => "normal",
                    _ => "normal",
                };
                let attrs = if parenthesized {
                    " parentheses=\"yes\""
                } else {
                    ""
                };
                xml.push_str(&format!("        <notehead{attrs}>{nh_str}</notehead>\n"));
            }
            xml.push_str(&staff_element);
        };
        push_head(xml, pitch, 0, false);
        if let Some(beam) = beam {
            xml.push_str(&format!("        <beam number=\"1\">{beam}</beam>\n"));
        }
        serialize_notations(xml, note, &typed_spanners, address, tab_lines, tuplet_marks);
        let verses = note.lyric.iter().map(|lyric| (1, lyric)).chain(
            note.additional_lyrics
                .iter()
                .map(|entry| (entry.verse, &entry.lyric)),
        );
        for (verse, lyric) in verses {
            let placement = match lyric.placement_above {
                Some(true) => " placement=\"above\"",
                Some(false) => " placement=\"below\"",
                None => "",
            };
            xml.push_str(&format!("        <lyric number=\"{verse}\"{placement}>\n"));
            xml.push_str(&format!(
                "          <syllabic>{}</syllabic>\n",
                escape_xml(&lyric.syllabic)
            ));
            // Syllables elided onto one note (joined by ‿) are written as text, elision, text.
            for (index, syllable) in lyric.text.split('\u{203F}').enumerate() {
                if index > 0 {
                    xml.push_str("          <elision>\u{203F}</elision>\n");
                }
                xml.push_str(&format!(
                    "          <text>{}</text>\n",
                    escape_xml(syllable)
                ));
            }
            if lyric.extend {
                xml.push_str("          <extend/>\n");
            }
            xml.push_str("        </lyric>\n");
        }
        xml.push_str("      </note>\n");

        // Additional chord pitches carry the chord's timing, ties and their own tab position.
        for (pitch_idx, extra) in note.pitches.iter().skip(1).enumerate() {
            push_head(xml, extra, pitch_idx + 1, true);
            let tab = note.tab_positions.get(pitch_idx + 1);
            let (tie_start, tie_end) = (
                note.pitch_tie_start(pitch_idx + 1),
                note.pitch_tie_end(pitch_idx + 1),
            );
            let fingering = note.pitch_fingering(pitch_idx + 1);
            if tie_start || tie_end || tab.is_some() || fingering.is_some() {
                xml.push_str("        <notations>\n");
                if tie_end {
                    xml.push_str("          <tied type=\"stop\"/>\n");
                }
                if tie_start {
                    xml.push_str("          <tied type=\"start\"/>\n");
                }
                if tab.is_some() || fingering.is_some() {
                    xml.push_str("          <technical>\n");
                    if let Some(fingering) = fingering {
                        xml.push_str(&format!("            <fingering>{fingering}</fingering>\n"));
                    }
                    if let Some(tab) = tab {
                        xml.push_str(&format!(
                            "            <string>{}</string>\n",
                            musicxml_tab_string(tab.string)
                        ));
                        xml.push_str(&format!("            <fret>{}</fret>\n", tab.fret));
                    }
                    xml.push_str("          </technical>\n");
                }
                xml.push_str("        </notations>\n");
            }
            xml.push_str("      </note>\n");
        }
        if note.is_cue && !note.is_grace {
            xml.push_str(&format!(
                "      <backup><duration>{}</duration></backup>\n",
                cue_written_ticks(note).max(1)
            ));
        }
    }

    serialize_typed_direction_spanners(xml, score, &typed_spanners, address, "stop");

    // Pedal stop
    if note.pedal_end && !timed_pedal_here(false) && !has_typed_endpoint(NotationSpannerKind::Pedal)
    {
        xml.push_str("      <direction placement=\"below\">\n");
        xml.push_str("        <direction-type>\n");
        xml.push_str("          <pedal type=\"stop\" line=\"no\"/>\n");
        xml.push_str("        </direction-type>\n");
        xml.push_str("      </direction>\n");
    }

    // Ottava stop
    if note.ottava_end && !has_typed_endpoint(NotationSpannerKind::Ottava) {
        xml.push_str("      <direction>\n");
        xml.push_str("        <direction-type>\n");
        xml.push_str("          <octave-shift type=\"stop\" number=\"1\"/>\n");
        xml.push_str("        </direction-type>\n");
        xml.push_str("      </direction>\n");
    }

    // Hairpin stop
    if note.hairpin_end
        && !has_typed_endpoint(NotationSpannerKind::HairpinCrescendo)
        && !has_typed_endpoint(NotationSpannerKind::HairpinDecrescendo)
    {
        xml.push_str("      <direction placement=\"below\">\n");
        xml.push_str("        <direction-type>\n");
        xml.push_str("          <wedge type=\"stop\"/>\n");
        xml.push_str("        </direction-type>\n");
        xml.push_str(&direction_staff);
        xml.push_str("      </direction>\n");
    }
}

/// Write, as `<attributes>` before the next note, each mid-bar clef change of a staff that
/// starts at or before `tick` (the next note's start). A change inside a note is written at
/// the next note boundary.
fn push_due_mid_clefs<'a>(
    xml: &mut String,
    clefs: &mut std::iter::Peekable<impl Iterator<Item = &'a acorde_core::MidMeasureClef>>,
    tick: u32,
    staff_number: usize,
) {
    while let Some(change) = clefs.next_if(|change| {
        change
            .offset
            .beats()
            .is_some_and(|beats| (beats * f64::from(DIVISIONS)).round() <= f64::from(tick))
    }) {
        xml.push_str("      <attributes>\n");
        xml.push_str(&musicxml_clef(Some(staff_number), &change.clef));
        xml.push_str("      </attributes>\n");
    }
}

/// Remove from `pending` the mid-bar clefs this voice can carry — those at or before the start
/// of its last note — so each is written once, in the first voice reaching it.
fn take_hostable_mid_clefs<'a>(
    pending: &mut Vec<&'a acorde_core::MidMeasureClef>,
    voice: &[Note],
    measure_ticks: u32,
) -> Vec<&'a acorde_core::MidMeasureClef> {
    let last_start = voice.iter().rev().skip(1).fold(0u32, |ticks, note| {
        ticks.saturating_add(serialized_note_timing(note, measure_ticks).0)
    });
    let (hosted, rest): (Vec<_>, Vec<_>) = pending.drain(..).partition(|change| {
        change
            .offset
            .beats()
            .is_some_and(|beats| (beats * f64::from(DIVISIONS)).round() <= f64::from(last_start))
    });
    *pending = rest;
    hosted
}

fn serialized_voice_ticks(voice: &[Note], measure_ticks: u32) -> u32 {
    voice.iter().fold(0u32, |ticks, note| {
        ticks.saturating_add(serialized_note_timing(note, measure_ticks).0)
    })
}

/// MusicXML `<capo>` follows `<staff-tuning>` inside `<staff-details>`: the tuning stays the open
/// tuning and the capo raises it by the given number of semitones, as in `TablatureConfig`.
fn push_capo(xml: &mut String, capo: u8) {
    if capo > 0 {
        xml.push_str(&format!("          <capo>{capo}</capo>\n"));
    }
}

fn musicxml_voice_number(measure: &acorde_core::Measure, slot: usize) -> u32 {
    measure.source_voice_numbers[slot].unwrap_or((slot + 1) as u32)
}

/// Voice number for a slot on a given staff. Without a retained source number, staff `n` uses the
/// conventional per-staff range (1–4, 5–8, …) so a cross-staff note still names its owning staff.
fn musicxml_staff_voice_number(
    measure: &acorde_core::Measure,
    staff_index: usize,
    slot: usize,
) -> u32 {
    measure.source_voice_numbers[slot].unwrap_or((staff_index * 4 + slot + 1) as u32)
}

fn serialized_note_timing(note: &Note, measure_ticks: u32) -> (u32, &'static str, u8, bool) {
    let ticks = serialized_note_ticks(note);
    if note.is_rest
        && matches!(note.duration, Duration::Whole)
        && note.dot_count == 0
        && ticks != measure_ticks
        && let Some((duration_type, dot_count)) = duration_notation_for_ticks(measure_ticks)
    {
        return (measure_ticks, duration_type, dot_count, true);
    }
    (
        ticks,
        note.duration.to_musicxml_type(),
        note.dot_count,
        false,
    )
}

fn duration_notation_for_ticks(ticks: u32) -> Option<(&'static str, u8)> {
    const NOTATIONS: &[(u32, &str, u8)] = &[
        (DIVISIONS * 4, "whole", 0),
        (DIVISIONS * 3, "half", 1),
        (DIVISIONS * 2, "half", 0),
        (DIVISIONS * 3 / 2, "quarter", 1),
        (DIVISIONS, "quarter", 0),
        (DIVISIONS * 3 / 4, "eighth", 1),
        (DIVISIONS / 2, "eighth", 0),
        (DIVISIONS * 3 / 8, "16th", 1),
        (DIVISIONS / 4, "16th", 0),
    ];
    NOTATIONS
        .iter()
        .find_map(|(candidate, duration_type, dots)| {
            (*candidate == ticks).then_some((*duration_type, *dots))
        })
}

/// Exact tick length of an authored measure length at [`DIVISIONS`] per quarter note.
fn measure_length_ticks(length: acorde_core::MeasureLength) -> Option<u32> {
    length.beats()?;
    let whole_note_ticks = u64::from(length.numerator).checked_mul(u64::from(DIVISIONS) * 4)?;
    let denominator = u64::from(length.denominator);
    if whole_note_ticks % denominator != 0 {
        return None;
    }
    u32::try_from(whole_note_ticks / denominator).ok()
}

fn time_signature_ticks(time: &TimeSignature) -> Option<u32> {
    let numerator = u64::from(time.numerator)
        .checked_mul(4)?
        .checked_mul(u64::from(DIVISIONS))?;
    let ticks = numerator.checked_div(u64::from(time.denominator))?;
    u32::try_from(ticks).ok()
}

fn serialized_note_ticks(note: &Note) -> u32 {
    if note.is_grace || note.is_cue {
        return 0;
    }
    cue_written_ticks(note)
}

/// Written length of a note at [`DIVISIONS`], ignoring the grace/cue zero-time rule. MusicXML
/// cue notes carry this as their `<duration>` (it must be positive); acorde gives them no time,
/// so the writer follows each cue note with a `<backup>` of the same length.
fn cue_written_ticks(note: &Note) -> u32 {
    let base = u64::from(note.duration.to_ticks(note.dot_count));
    let adjusted = if let Some(tuplet) = &note.tuplet {
        if tuplet.actual_notes == 0 {
            return 0;
        }
        base.saturating_mul(u64::from(tuplet.normal_notes)) / u64::from(tuplet.actual_notes)
    } else {
        base
    };
    adjusted.min(u64::from(u32::MAX)) as u32
}

fn pedal_endpoint_beat(score: &Score, address: &NoteAddr, down: bool) -> Option<f64> {
    let voice = score
        .parts
        .get(address.part)?
        .staves
        .get(address.staff)?
        .measures
        .get(address.measure)?
        .voices
        .get(address.voice)?;
    let note = voice.get(address.note)?;
    Some(
        voice
            .iter()
            .take(address.note)
            .map(Note::beats)
            .sum::<f64>()
            + if down { 0.0 } else { note.beats() },
    )
}

/// Pair a drawn pedal endpoint with its exact-time event by number and order
/// within the measure. Ambiguous groups retain the existing separate exports.
fn paired_timed_pedal(
    score: &Score,
    spanner: &NotationSpanner,
    down: bool,
) -> Option<(usize, usize, f64)> {
    if spanner.kind != NotationSpannerKind::Pedal {
        return None;
    }
    let address = if down { &spanner.start } else { &spanner.end };
    let measure = score
        .parts
        .get(address.part)?
        .staves
        .get(address.staff)?
        .measures
        .get(address.measure)?;
    let number = spanner.number.unwrap_or(1);
    let mut events: Vec<_> = measure
        .timed_pedals
        .iter()
        .enumerate()
        .filter(|(_, event)| event.number == number && event.down == down && event.hide_sign)
        .map(|(index, event)| (index, event.position_beats))
        .collect();
    let mut endpoints: Vec<_> = score
        .spanners
        .iter()
        .filter(|candidate| {
            if candidate.kind != NotationSpannerKind::Pedal
                || candidate.number.unwrap_or(1) != number
            {
                return false;
            }
            let at = if down {
                &candidate.start
            } else {
                &candidate.end
            };
            at.part == address.part && at.staff == address.staff && at.measure == address.measure
        })
        .filter_map(|candidate| {
            Some((
                candidate,
                pedal_endpoint_beat(
                    score,
                    if down {
                        &candidate.start
                    } else {
                        &candidate.end
                    },
                    down,
                )?,
            ))
        })
        .collect();
    if endpoints.len() != events.len() || events.is_empty() {
        if endpoints.len() == 1 && events.is_empty() {
            // A release at a barline belongs to the next physical measure,
            // while its drawn line ends after the preceding measure's note.
            let adjacent = if down {
                address.measure.checked_sub(1)?
            } else {
                address.measure.checked_add(1)?
            };
            let nearby = score
                .parts
                .get(address.part)?
                .staves
                .get(address.staff)?
                .measures
                .get(adjacent)?;
            let candidates: Vec<_> = nearby
                .timed_pedals
                .iter()
                .enumerate()
                .filter(|(_, event)| {
                    event.number == number && event.down == down && event.hide_sign
                })
                .collect();
            if let [(index, event)] = candidates.as_slice() {
                let beat = if down {
                    event.position_beats - score.playback_measure_beats(adjacent)
                } else {
                    score.playback_measure_beats(address.measure) + event.position_beats
                };
                return Some((adjacent, *index, beat));
            }
        }
        return None;
    }
    endpoints.sort_by(|a, b| a.1.total_cmp(&b.1));
    events.sort_by(|a, b| a.1.total_cmp(&b.1));
    let rank = endpoints
        .iter()
        .position(|(candidate, _)| std::ptr::eq(*candidate, spanner))?;
    events
        .get(rank)
        .map(|(index, beat)| (address.measure, *index, *beat))
}

fn serialize_typed_direction_spanners(
    xml: &mut String,
    score: &Score,
    spanners: &[&NotationSpanner],
    address: &NoteAddr,
    which: &str,
) {
    for spanner in spanners {
        let endpoint = if which == "start" && spanner.start == *address {
            Some("start")
        } else if which == "stop" && spanner.end == *address {
            Some("stop")
        } else {
            None
        };
        let Some(endpoint) = endpoint else {
            continue;
        };
        let number = spanner.number.unwrap_or(1);
        match spanner.kind {
            NotationSpannerKind::HairpinCrescendo | NotationSpannerKind::HairpinDecrescendo => {
                let wedge_type = if endpoint == "stop" {
                    "stop"
                } else if spanner.kind == NotationSpannerKind::HairpinCrescendo {
                    "crescendo"
                } else {
                    "diminuendo"
                };
                let placement = spanner
                    .placement
                    .as_deref()
                    .map_or_else(String::new, |value| {
                        format!(" placement=\"{}\"", escape_xml(value))
                    });
                xml.push_str(&format!("      <direction{placement}>\n"));
                xml.push_str("        <direction-type>\n");
                xml.push_str(&format!(
                    "          <wedge type=\"{wedge_type}\" number=\"{number}\"/>\n"
                ));
                xml.push_str("        </direction-type>\n");
                xml.push_str(&format!("        <staff>{}</staff>\n", address.staff + 1));
                xml.push_str("      </direction>\n");
            }
            NotationSpannerKind::Pedal => {
                let paired = paired_timed_pedal(score, spanner, endpoint == "start");
                let placement = spanner.placement.as_deref().map_or_else(
                    || {
                        if paired.is_some() {
                            String::new()
                        } else {
                            " placement=\"below\"".to_string()
                        }
                    },
                    |value| format!(" placement=\"{}\"", escape_xml(value)),
                );
                let line = spanner.line_type.as_deref().unwrap_or("no");
                let sign = if endpoint == "start" && spanner.text.as_deref() == Some("") {
                    " sign=\"no\""
                } else {
                    ""
                };
                xml.push_str(&format!("      <direction{placement}>\n"));
                xml.push_str("        <direction-type>\n");
                xml.push_str(&format!(
                    "          <pedal type=\"{endpoint}\" number=\"{number}\" line=\"{}\"{sign}/>\n",
                    escape_xml(line)
                ));
                xml.push_str("        </direction-type>\n");
                if let Some((_, _, beat)) = paired {
                    let cursor =
                        pedal_endpoint_beat(score, address, endpoint == "start").unwrap_or(0.0);
                    let offset = ((beat - cursor) * f64::from(DIVISIONS)).round() as i64;
                    xml.push_str(&format!("        <offset>{offset}</offset>\n"));
                }
                xml.push_str(&format!("        <staff>{}</staff>\n", address.staff + 1));
                xml.push_str("      </direction>\n");
            }
            NotationSpannerKind::Dashes => {
                let placement = spanner.placement.as_deref().unwrap_or("below");
                xml.push_str(&format!(
                    "      <direction placement=\"{}\">\n",
                    escape_xml(placement)
                ));
                xml.push_str("        <direction-type>\n");
                xml.push_str(&format!(
                    "          <dashes type=\"{endpoint}\" number=\"{number}\"/>\n"
                ));
                xml.push_str("        </direction-type>\n");
                xml.push_str("      </direction>\n");
            }
            NotationSpannerKind::Ottava => {
                let placement = spanner.placement.as_deref().unwrap_or("above");
                let shift_type = if endpoint == "stop" {
                    "stop"
                } else {
                    spanner.ottava_type.as_deref().unwrap_or("up")
                };
                let size = spanner.ottava_size.unwrap_or(8);
                xml.push_str(&format!(
                    "      <direction placement=\"{}\">\n",
                    escape_xml(placement)
                ));
                xml.push_str("        <direction-type>\n");
                xml.push_str(&format!(
                    "          <octave-shift type=\"{}\" size=\"{size}\" number=\"{number}\"/>\n",
                    escape_xml(shift_type)
                ));
                xml.push_str("        </direction-type>\n");
                xml.push_str("      </direction>\n");
            }
            _ => {}
        }
    }
}

fn serialize_notations(
    xml: &mut String,
    note: &Note,
    typed_spanners: &[&NotationSpanner],
    address: &NoteAddr,
    tab_lines: Option<u8>,
    tuplet_marks: (bool, bool),
) {
    if note.hidden_articulations.is_empty() {
        serialize_visible_notations(xml, note, typed_spanners, address, tab_lines, tuplet_marks);
        return;
    }
    let mut visible = note.clone();
    visible.articulations = note.visible_articulations().cloned().collect();
    visible.hidden_articulations.clear();
    serialize_visible_notations(
        xml,
        &visible,
        typed_spanners,
        address,
        tab_lines,
        tuplet_marks,
    );
    let mut hidden = Note::rest(Duration::Quarter);
    hidden.articulations = note
        .articulations
        .iter()
        .enumerate()
        .filter(|(index, _)| note.hidden_articulations.contains(index))
        .map(|(_, mark)| mark.clone())
        .collect();
    hidden.tremolo_pair = note.tremolo_pair.clone();
    let mut contents = String::new();
    serialize_visible_notations(&mut contents, &hidden, &[], address, None, (false, false));
    xml.push_str(&contents.replacen("<notations>", "<notations print-object=\"no\">", 1));
}

fn serialize_visible_notations(
    xml: &mut String,
    note: &Note,
    typed_spanners: &[&NotationSpanner],
    address: &NoteAddr,
    tab_lines: Option<u8>,
    tuplet_marks: (bool, bool),
) {
    let typed_has =
        |kind: NotationSpannerKind| typed_spanners.iter().any(|spanner| spanner.kind == kind);
    // The first (written) pitch's own ties; chord members write theirs separately.
    let (first_tie_start, first_tie_end) = (note.pitch_tie_start(0), note.pitch_tie_end(0));
    let has_tie = first_tie_start || first_tie_end;
    let has_glissando =
        note.glissando_start || note.glissando_end || typed_has(NotationSpannerKind::Glissando);
    let has_slur = note.slur_start || note.slur_end || typed_has(NotationSpannerKind::Slur);
    let has_trill_line =
        note.trill_line_start || note.trill_line_end || typed_has(NotationSpannerKind::TrillLine);
    let has_artic = !note.articulations.is_empty();
    let has_arp = note.arpeggiate.is_some();
    let has_technical = note
        .articulations
        .iter()
        .any(Articulation::is_technical_mark)
        || note.fingering.is_some()
        || !note.fingerings.is_empty()
        || note.string_number.is_some()
        || note.tab_position.is_some()
        || note.technique_text.is_some()
        || note.guitar_technique.is_some();
    let has_tuplet = tuplet_marks.0 || tuplet_marks.1;
    if !has_tie
        && !has_tuplet
        && !has_glissando
        && !has_slur
        && !has_trill_line
        && !has_artic
        && !has_arp
        && !has_technical
    {
        return;
    }

    xml.push_str("        <notations>\n");
    if first_tie_end {
        xml.push_str("          <tied type=\"stop\"/>\n");
    }
    if first_tie_start {
        xml.push_str("          <tied type=\"start\"/>\n");
    }
    if tuplet_marks.0 {
        xml.push_str("          <tuplet type=\"start\"");
        if let Some(display) = &note.tuplet_display {
            if let Some(bracket) = display.bracket {
                xml.push_str(if bracket {
                    " bracket=\"yes\""
                } else {
                    " bracket=\"no\""
                });
            }
            xml.push_str(match display.number {
                acorde_core::TupletNumberDisplay::Actual => " show-number=\"actual\"",
                acorde_core::TupletNumberDisplay::Both => " show-number=\"both\"",
                acorde_core::TupletNumberDisplay::None => " show-number=\"none\"",
                acorde_core::TupletNumberDisplay::Written(_) => " show-number=\"actual\"",
                _ => "",
            });
            if let Some(above) = display.above {
                xml.push_str(if above {
                    " placement=\"above\""
                } else {
                    " placement=\"below\""
                });
            }
        } else {
            xml.push_str(" bracket=\"yes\"");
        }
        match note.tuplet_display.as_ref().map(|display| display.number) {
            Some(acorde_core::TupletNumberDisplay::Written(number)) => {
                xml.push_str(&format!(
                    "><tuplet-actual><tuplet-number>{number}</tuplet-number></tuplet-actual></tuplet>\n"
                ));
            }
            _ => xml.push_str("/>\n"),
        }
    }
    if tuplet_marks.1 {
        xml.push_str("          <tuplet type=\"stop\"/>\n");
    }
    for spanner in typed_spanners {
        let endpoint = if spanner.start == *address {
            Some("start")
        } else if spanner.end == *address {
            Some("stop")
        } else {
            None
        };
        let Some(endpoint) = endpoint else {
            continue;
        };
        let number = spanner.number.unwrap_or(1);
        let line_type = spanner
            .line_type
            .as_ref()
            .map(|line_type| format!(" line-type=\"{}\"", escape_xml(line_type)))
            .unwrap_or_default();
        let placement = spanner
            .placement
            .as_ref()
            .map(|placement| format!(" placement=\"{}\"", escape_xml(placement)))
            .unwrap_or_default();
        match spanner.kind {
            NotationSpannerKind::Slur => xml.push_str(&format!(
                "          <slur number=\"{number}\" type=\"{endpoint}\"{line_type}{placement}/>\n"
            )),
            NotationSpannerKind::Glissando => {
                let text = spanner.text.as_deref().unwrap_or("");
                xml.push_str(&format!(
                    "          <glissando number=\"{number}\" type=\"{endpoint}\"{line_type}{placement}>{}</glissando>\n",
                    escape_xml(text)
                ));
            }
            // <wavy-line> is an ornament: it must sit inside <ornaments>.
            NotationSpannerKind::TrillLine => xml.push_str(&format!(
                "          <ornaments><wavy-line number=\"{number}\" type=\"{endpoint}\"{line_type}{placement}/></ornaments>\n"
            )),
            NotationSpannerKind::Pedal
            | NotationSpannerKind::Ottava
            | NotationSpannerKind::HairpinCrescendo
            | NotationSpannerKind::HairpinDecrescendo
            | NotationSpannerKind::Dashes => {}
            _ => {}
        }
    }
    if note.slur_end && !typed_has(NotationSpannerKind::Slur) {
        xml.push_str("          <slur number=\"1\" type=\"stop\"/>\n");
    }
    if note.slur_start && !typed_has(NotationSpannerKind::Slur) {
        xml.push_str("          <slur number=\"1\" type=\"start\"/>\n");
    }
    if note.glissando_end && !typed_has(NotationSpannerKind::Glissando) {
        xml.push_str("          <glissando number=\"1\" type=\"stop\"/>\n");
    }
    if note.glissando_start && !typed_has(NotationSpannerKind::Glissando) {
        xml.push_str("          <glissando number=\"1\" type=\"start\">gliss.</glissando>\n");
    }
    if note.trill_line_end && !typed_has(NotationSpannerKind::TrillLine) {
        xml.push_str("          <ornaments><wavy-line number=\"1\" type=\"stop\"/></ornaments>\n");
    }
    if note.trill_line_start && !typed_has(NotationSpannerKind::TrillLine) {
        xml.push_str("          <ornaments><wavy-line number=\"1\" type=\"start\"/></ornaments>\n");
    }

    if has_artic {
        let mut tags: Vec<&str> = Vec::new();
        let mut fermata = false;
        let mut trill = false;
        let mut mordent = false;
        let mut inverted_mordent = false;
        let mut turn = false;
        let mut inverted_turn = false;
        let mut shake = false;
        let mut tremolo_n: Option<u8> = None;
        for a in &note.articulations {
            match a {
                Articulation::Staccato => tags.push("staccato"),
                Articulation::Staccatissimo => tags.push("staccatissimo"),
                Articulation::Accent => tags.push("accent"),
                Articulation::Tenuto => tags.push("tenuto"),
                Articulation::Marcato => tags.push("strong-accent"),
                Articulation::Fermata => fermata = true,
                Articulation::Trill => trill = true,
                Articulation::Mordent => mordent = true,
                Articulation::InvertedMordent => inverted_mordent = true,
                Articulation::Turn => turn = true,
                Articulation::InvertedTurn => inverted_turn = true,
                Articulation::Shake => shake = true,
                Articulation::Tremolo(n) => tremolo_n = Some(*n),
                Articulation::BreathMark => tags.push("breath-mark"),
                Articulation::Caesura => tags.push("caesura"),
                Articulation::Scoop => tags.push("scoop"),
                Articulation::Plop => tags.push("plop"),
                Articulation::Doit => tags.push("doit"),
                Articulation::Falloff => tags.push("falloff"),
                // Written inside <technical> below.
                Articulation::UpBow
                | Articulation::DownBow
                | Articulation::Harmonic
                | Articulation::OpenString
                | Articulation::Stopped
                | Articulation::SnapPizzicato
                | Articulation::Tap
                | Articulation::LeftHandTap
                | Articulation::Vibrato => {}
                _ => {}
            }
        }
        if !tags.is_empty() {
            xml.push_str("          <articulations>\n");
            for t in tags {
                xml.push_str(&format!("            <{}/>\n", t));
            }
            xml.push_str("          </articulations>\n");
        }
        let has_ornaments = trill
            || mordent
            || inverted_mordent
            || turn
            || inverted_turn
            || shake
            || tremolo_n.is_some();
        if has_ornaments {
            xml.push_str("          <ornaments>\n");
            if trill {
                xml.push_str("            <trill-mark/>\n");
            }
            if mordent {
                xml.push_str("            <mordent/>\n");
            }
            if inverted_mordent {
                xml.push_str("            <inverted-mordent/>\n");
            }
            if turn {
                xml.push_str("            <turn/>\n");
            }
            if inverted_turn {
                xml.push_str("            <inverted-turn/>\n");
            }
            if shake {
                xml.push_str("            <shake/>\n");
            }
            if let Some(n) = tremolo_n {
                let kind = match note.tremolo_pair.as_deref() {
                    Some("start") => " type=\"start\"",
                    Some("stop") => " type=\"stop\"",
                    _ => "",
                };
                xml.push_str(&format!("            <tremolo{kind}>{n}</tremolo>\n"));
            }
            xml.push_str("          </ornaments>\n");
        }
        if fermata {
            xml.push_str("          <fermata/>\n");
        }
    }
    if let Some(dir) = note.arpeggiate {
        let dir_str = if dir { "up" } else { "down" };
        let number = note
            .arpeggio_number
            .map_or_else(String::new, |n| format!(" number=\"{n}\""));
        xml.push_str(&format!(
            "          <arpeggiate direction=\"{}\"{number}/>\n",
            dir_str
        ));
    }
    if has_technical {
        if note.guitar_technique == Some(GuitarTechnique::Slide) {
            xml.push_str("          <slide type=\"start\" number=\"1\"/>\n");
        }
        xml.push_str("          <technical>\n");
        for articulation in &note.articulations {
            let tag = match articulation {
                Articulation::UpBow => "up-bow",
                Articulation::DownBow => "down-bow",
                Articulation::Harmonic => "harmonic",
                Articulation::OpenString => "open-string",
                Articulation::Stopped => "stopped",
                Articulation::SnapPizzicato => "snap-pizzicato",
                Articulation::Tap => "tap",
                Articulation::LeftHandTap => "tap hand=\"left\"",
                // MusicXML has no vibrato mark; MuseScore shows the words.
                Articulation::Vibrato => {
                    xml.push_str("            <other-technical>vibrato</other-technical>\n");
                    continue;
                }
                _ => continue,
            };
            xml.push_str(&format!("            <{tag}/>\n"));
        }
        if note.pitches.len() > 1 && !note.pitch_fingerings.is_empty() {
            // Per-member fingerings: this note's own; the others go on their chord notes.
            if let Some(f) = note.pitch_fingering(0) {
                xml.push_str(&format!("            <fingering>{}</fingering>\n", f));
            }
        } else if note.fingerings.is_empty() {
            if let Some(f) = note.fingering {
                xml.push_str(&format!("            <fingering>{}</fingering>\n", f));
            }
        } else {
            for f in &note.fingerings {
                xml.push_str(&format!("            <fingering>{}</fingering>\n", f));
            }
        }
        if let Some(s) = note.string_number {
            xml.push_str(&format!(
                "            <string>{}</string>\n",
                musicxml_tab_string_from_internal(s, tab_lines)
            ));
        }
        if let Some(tab) = &note.tab_position {
            if note.string_number.is_none() {
                xml.push_str(&format!(
                    "            <string>{}</string>\n",
                    musicxml_tab_string_from_internal(tab.string, tab_lines)
                ));
            }
            xml.push_str(&format!("            <fret>{}</fret>\n", tab.fret));
        }
        if let Some(ref t) = note.technique_text {
            xml.push_str(&format!(
                "            <other-technical>{}</other-technical>\n",
                escape_xml(t)
            ));
        }
        if let Some(ref gt) = note.guitar_technique {
            match gt {
                GuitarTechnique::Bend => {
                    let bend_alter = note.guitar_bend_alter_cents.map_or_else(
                        || "0".to_string(),
                        |cents| format!("{:.2}", cents as f32 / 100.0),
                    );
                    xml.push_str(&format!(
                        "            <bend><bend-alter>{bend_alter}</bend-alter></bend>\n"
                    ));
                }
                // <slide> is a <notations> child, written before <technical>.
                GuitarTechnique::Slide => {}
                GuitarTechnique::HammerOn => xml
                    .push_str("            <hammer-on type=\"start\" number=\"1\">H</hammer-on>\n"),
                GuitarTechnique::PullOff => {
                    xml.push_str("            <pull-off type=\"start\" number=\"1\">P</pull-off>\n")
                }
                _ => {}
            }
        }
        xml.push_str("          </technical>\n");
    }
    xml.push_str("        </notations>\n");
}

fn navigation_direction(nav: &str) -> (String, Option<&'static str>) {
    match nav {
        "Segno" => ("<segno/>".into(), Some("segno")),
        "Coda" => ("<coda/>".into(), Some("coda")),
        "Fine" => ("<words>Fine</words>".into(), Some("fine")),
        "DaCapo" => ("<words>D.C.</words>".into(), Some("dacapo")),
        "DaCapoAlFine" => ("<words>D.C. al Fine</words>".into(), None),
        "DaCapoAlCoda" => ("<words>D.C. al Coda</words>".into(), None),
        "DalSegno" => ("<words>D.S.</words>".into(), Some("dalsegno")),
        "DalSegnoAlFine" => ("<words>D.S. al Fine</words>".into(), None),
        "DalSegnoAlCoda" => ("<words>D.S. al Coda</words>".into(), None),
        "ToCoda" => ("<words>To Coda</words>".into(), Some("tocoda")),
        other => (format!("<words>{}</words>", escape_xml(other)), None),
    }
}

fn musicxml_tab_string_from_internal(string: u8, tab_lines: Option<u8>) -> u8 {
    match tab_lines {
        Some(lines) if string != 0 && string <= lines => lines + 1 - string,
        _ => string,
    }
}

fn midi_to_musicxml_tuning(midi: i16) -> (&'static str, i8, i8) {
    const STEPS: [(&str, i8); 12] = [
        ("C", 0),
        ("C", 1),
        ("D", 0),
        ("D", 1),
        ("E", 0),
        ("F", 0),
        ("F", 1),
        ("G", 0),
        ("G", 1),
        ("A", 0),
        ("A", 1),
        ("B", 0),
    ];
    let midi = midi.clamp(0, 127);
    let octave = (midi / 12 - 1) as i8;
    let (step, alter) = STEPS[(midi % 12) as usize];
    (step, alter, octave)
}

fn split_note_name(name: &str) -> (&str, i8) {
    if let Some(s) = name.strip_suffix("##") {
        (s, 2)
    } else if let Some(s) = name.strip_suffix('#') {
        (s, 1)
    } else if let Some(s) = name.strip_suffix("bb") {
        (s, -2)
    } else if name.len() > 1 {
        if let Some(s) = name.strip_suffix('b') {
            (s, -1)
        } else {
            (name, 0)
        }
    } else {
        (name, 0)
    }
}

/// Map a stored harmony kind onto the MusicXML `kind-value` enumeration (case and common aliases
/// such as `minor-major`); values outside it are written as `other`.
fn musicxml_harmony_kind(kind: &str) -> String {
    const KINDS: &[&str] = &[
        "major",
        "minor",
        "augmented",
        "diminished",
        "dominant",
        "major-seventh",
        "minor-seventh",
        "diminished-seventh",
        "augmented-seventh",
        "half-diminished",
        "major-minor",
        "major-sixth",
        "minor-sixth",
        "dominant-ninth",
        "major-ninth",
        "minor-ninth",
        "dominant-11th",
        "major-11th",
        "minor-11th",
        "dominant-13th",
        "major-13th",
        "minor-13th",
        "suspended-second",
        "suspended-fourth",
        "Neapolitan",
        "Italian",
        "French",
        "German",
        "pedal",
        "power",
        "Tristan",
        "other",
        "none",
    ];
    let normalized = match kind.trim() {
        "minor-major" | "minor-major-seventh" => "major-minor",
        other => other,
    };
    KINDS
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(normalized))
        .map_or_else(|| "other".to_string(), |candidate| (*candidate).to_string())
}

/// MusicXML part ids are `xs:ID` (an XML name). Generated UUID ids can start with a digit, so
/// those get a letter prefix; ids that are already valid names are written unchanged.
fn musicxml_part_id(id: &str) -> String {
    let mut chars = id.chars();
    let valid = chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if valid {
        id.to_string()
    } else {
        let cleaned = id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>();
        format!("P-{cleaned}")
    }
}

fn push_tempo_direction(
    xml: &mut String,
    bpm: Option<u16>,
    measure: Option<&acorde_core::Measure>,
) {
    let words = measure.and_then(|measure| measure.tempo_text.as_deref());
    let written = measure
        .and_then(|m| m.metronome_mark.as_ref())
        .and_then(|m| m.written.as_ref());
    let attrs = words
        .and_then(|text| {
            measure.map(|measure| measure_text_direction_attrs(measure, TextStyle::Generic, text))
        })
        .unwrap_or_else(|| " placement=\"above\"".to_string());
    xml.push_str(&format!("      <direction{attrs}>\n"));
    if let Some((measure, text)) =
        measure.and_then(|measure| measure.tempo_text.as_deref().map(|text| (measure, text)))
    {
        let before = written.map_or(text, |w| w.before.as_str());
        if !before.is_empty() {
            xml.push_str("        <direction-type>\n");
            xml.push_str(&format!(
                "          <words{}>{}</words>\n",
                styled_text_position_attrs(measure_styled_text(measure, TextStyle::Generic, text)),
                escape_xml(before)
            ));
            xml.push_str("        </direction-type>\n");
        }
    }
    if let Some(mark) = measure.and_then(|measure| measure.metronome_mark.as_ref()) {
        if words.is_none()
            && let Some(written) = written.filter(|w| !w.before.is_empty())
        {
            xml.push_str(&format!(
                "        <direction-type><words>{}</words></direction-type>\n",
                escape_xml(&written.before)
            ));
        }
        push_metronome_type(xml, mark);
        if let Some(written) = written.filter(|w| !w.after.is_empty()) {
            xml.push_str(&format!(
                "        <direction-type><words>{}</words></direction-type>\n",
                escape_xml(&written.after)
            ));
        }
    } else if words.is_none()
        && let Some(bpm) = bpm
    {
        // Keep the established explicit tempo mark for a score-authored tempo
        // without a descriptive word, while a bare opening setting stays silent.
        xml.push_str("        <direction-type>\n");
        xml.push_str(&format!("          <metronome><beat-unit>quarter</beat-unit><per-minute>{bpm}</per-minute></metronome>\n"));
        xml.push_str("        </direction-type>\n");
    }
    if let Some((measure, text)) =
        measure.and_then(|measure| measure.tempo_text.as_deref().map(|text| (measure, text)))
    {
        xml.push_str(&styled_text_offset_xml(measure_styled_text(
            measure,
            TextStyle::Generic,
            text,
        )));
    }
    if let Some(bpm) = bpm {
        // The source decimal (46.7) while it still matches the bar's rounded tempo.
        let exact = measure
            .into_iter()
            .flat_map(|measure| &measure.tempo_changes)
            .find(|change| {
                change.position_beats.abs() < 1e-9
                    && change.bpm.is_finite()
                    && change.bpm.round().clamp(1.0, 65535.0) as u16 == bpm.max(1)
            })
            .map_or_else(|| bpm.to_string(), |change| format_tempo(change.bpm));
        xml.push_str(&format!("        <sound tempo=\"{exact}\"/>\n"));
    }
    xml.push_str("      </direction>\n");
}

/// A tempo as MusicXML writes it: `60`, or `46.7` for a source decimal.
fn format_tempo(bpm: f64) -> String {
    format!("{}", (bpm * 1e6).round() / 1e6)
}

/// Writes the `<sound tempo>` of the later tempo at `styled`'s position, if any, into the
/// direction being written.
fn push_later_tempo_sound(
    xml: &mut String,
    later_tempi: &mut Vec<acorde_core::TempoChange>,
    styled: Option<&acorde_core::StyledText>,
) {
    let Some(position) = styled.and_then(|styled| styled.position_beats) else {
        return;
    };
    if let Some(index) = later_tempi
        .iter()
        .position(|change| (change.position_beats - position).abs() < 1e-9)
    {
        let change = later_tempi.remove(index);
        xml.push_str(&format!("<sound tempo=\"{}\"/>", format_tempo(change.bpm)));
    }
}

fn push_metronome_type(xml: &mut String, mark: &acorde_core::MetronomeMark) {
    xml.push_str("        <direction-type>\n");
    let parentheses = if mark.parentheses { "yes" } else { "no" };
    xml.push_str(&format!(
        "          <metronome parentheses=\"{parentheses}\">\n"
    ));
    xml.push_str(&format!(
        "            <beat-unit>{}</beat-unit>\n",
        mark.beat_unit.to_musicxml_type()
    ));
    for _ in 0..mark.beat_unit_dots {
        xml.push_str("            <beat-unit-dot/>\n");
    }
    xml.push_str(&format!(
        "            <per-minute>{}</per-minute>\n",
        escape_xml(
            &mark
                .written
                .as_ref()
                .map_or_else(|| mark.per_minute.to_string(), |w| w.per_minute.clone())
        )
    ));
    xml.push_str("          </metronome>\n");
    xml.push_str("        </direction-type>\n");
}

fn measure_styled_text<'a>(
    measure: &'a acorde_core::Measure,
    style: TextStyle,
    text: &str,
) -> Option<&'a acorde_core::StyledText> {
    measure
        .texts
        .iter()
        .find(|styled| styled.style == style && styled.text == text)
}

fn write_extra_staff_measure_text(xml: &mut String, measure: &acorde_core::Measure, staff: usize) {
    let mut expression_emitted = false;
    let mut rehearsal_emitted = false;
    for (style, legacy) in [
        (TextStyle::Expression, measure.expression_text.as_deref()),
        (TextStyle::RehearsalMark, measure.rehearsal.as_deref()),
    ] {
        if let Some(text) = legacy {
            let styled = measure_styled_text(measure, style, text);
            write_staff_text_direction(xml, style, text, styled, staff);
            match style {
                TextStyle::Expression => expression_emitted = true,
                TextStyle::RehearsalMark => rehearsal_emitted = true,
                _ => {}
            }
        }
    }
    for styled in &measure.texts {
        let duplicate = match styled.style {
            TextStyle::Expression
                if expression_emitted
                    && measure.expression_text.as_deref() == Some(styled.text.as_str()) =>
            {
                expression_emitted = false;
                true
            }
            TextStyle::RehearsalMark
                if rehearsal_emitted
                    && measure.rehearsal.as_deref() == Some(styled.text.as_str()) =>
            {
                rehearsal_emitted = false;
                true
            }
            _ => false,
        };
        if !duplicate
            && matches!(
                styled.style,
                TextStyle::Expression | TextStyle::RehearsalMark
            )
        {
            write_staff_text_direction(xml, styled.style, &styled.text, Some(styled), staff);
        }
    }
}

fn write_staff_text_direction(
    xml: &mut String,
    style: TextStyle,
    text: &str,
    styled: Option<&acorde_core::StyledText>,
    staff: usize,
) {
    let tag = if style == TextStyle::RehearsalMark {
        "rehearsal"
    } else {
        "words"
    };
    let direction_attrs = styled.map(styled_direction_attrs).unwrap_or_default();
    xml.push_str(&format!("      <direction{direction_attrs}><direction-type><{tag}{}>{}</{tag}></direction-type>{}<staff>{staff}</staff></direction>\n", styled_text_position_attrs(styled), escape_xml(text), styled_text_offset_xml(styled)));
}

fn measure_text_direction_attrs(
    measure: &acorde_core::Measure,
    style: TextStyle,
    text: &str,
) -> String {
    measure_styled_text(measure, style, text)
        .map(styled_direction_attrs)
        .unwrap_or_default()
}

fn styled_direction_attrs(styled: &acorde_core::StyledText) -> String {
    styled
        .placement
        .as_ref()
        .map(|placement| format!(" placement=\"{}\"", escape_xml(placement)))
        .unwrap_or_default()
}

fn styled_text_offset_xml(styled: Option<&acorde_core::StyledText>) -> String {
    styled
        .and_then(|text| text.position_beats)
        .filter(|beats| *beats != 0.0)
        .map(|beats| {
            format!(
                "<offset>{}</offset>",
                (beats * f64::from(DIVISIONS)).round() as i64
            )
        })
        .unwrap_or_default()
}

/// Print-style position attributes, which MusicXML allows on `<words>`/`<rehearsal>` but not on
/// `<direction>`.
fn styled_text_position_attrs(styled: Option<&acorde_core::StyledText>) -> String {
    let Some(styled) = styled else {
        return String::new();
    };
    let mut attrs = String::new();
    if let Some(enclosure) = &styled.enclosure {
        attrs.push_str(&format!(" enclosure=\"{}\"", escape_xml(enclosure)));
    }
    if let Some(offset_x) = styled.offset_x {
        attrs.push_str(&format!(" default-x=\"{}\"", offset_x));
    }
    if let Some(offset_y) = styled.offset_y {
        attrs.push_str(&format!(" default-y=\"{}\"", offset_y));
    }
    if let Some(relative_x) = styled.relative_x {
        attrs.push_str(&format!(" relative-x=\"{}\"", relative_x));
    }
    if let Some(relative_y) = styled.relative_y {
        attrs.push_str(&format!(" relative-y=\"{}\"", relative_y));
    }
    attrs
}

/// A note's placement nudges. acorde's `offset_*` and `relative_*` both move the note from its
/// computed position, which is MusicXML's `relative-x`/`relative-y`; `default-x`/`default-y`
/// would be read as absolute positions in the reader's own layout.
fn note_placement_attrs(note: &Note) -> String {
    let sum = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0.0) + b.unwrap_or(0.0)),
    };
    let mut attrs = String::new();
    if note.hidden {
        attrs.push_str(" print-object=\"no\"");
    }
    for (name, value) in [
        ("relative-x", sum(note.offset_x, note.relative_x)),
        ("relative-y", sum(note.offset_y, note.relative_y)),
    ] {
        if let Some(value) = value
            && value.is_finite()
        {
            attrs.push_str(&format!(" {name}=\"{value}\""));
        }
    }
    attrs
}

fn validate_figured_group_order(measure: &acorde_core::Measure) -> Result<(), Error> {
    if measure
        .figured_bass_groups
        .iter()
        .any(|group| group.voice >= measure.voices.len())
        || measure.figured_bass_groups.windows(2).any(|pair| {
            pair[0].voice > pair[1].voice
                || (pair[0].voice == pair[1].voice
                    && pair[0].position_beats > pair[1].position_beats)
        })
    {
        return Err(Error::Xml(
            "figured-bass groups must be ordered by voice and position".into(),
        ));
    }
    Ok(())
}

fn emit_figured_groups_for_note(
    xml: &mut String,
    groups: &[&acorde_core::FiguredBassGroup],
    next_group: &mut usize,
    note_tick: u32,
    next_tick: u32,
) -> Result<(), Error> {
    let mut figured_tick = note_tick;
    while let Some(group) = groups.get(*next_group) {
        let group_tick = figured_bass_ticks(group.position_beats)?;
        if group_tick >= next_tick {
            break;
        }
        if group_tick != figured_tick {
            return Err(Error::Xml(
                "figured-bass groups do not align with a following note and preceding durations"
                    .into(),
            ));
        }
        xml.push_str("      <figured-bass>\n");
        for (index, figure) in group.figures.iter().enumerate() {
            write_figured_bass_figure(
                xml,
                figure,
                group.extend_types.get(index).and_then(Option::as_deref),
            );
        }
        if let Some(duration) = group.duration_beats {
            let ticks = figured_bass_ticks(duration)?;
            if ticks == 0 {
                return Err(Error::Xml("figured-bass duration must be positive".into()));
            }
            figured_tick = figured_tick
                .checked_add(ticks)
                .ok_or_else(|| Error::Xml("figured-bass duration overflow".into()))?;
            xml.push_str(&format!("        <duration>{ticks}</duration>\n"));
        }
        xml.push_str("      </figured-bass>\n");
        *next_group += 1;
    }
    Ok(())
}

fn figured_bass_ticks(beats: f64) -> Result<u32, Error> {
    let ticks = beats * f64::from(DIVISIONS);
    if !ticks.is_finite()
        || ticks < 0.0
        || ticks > f64::from(u32::MAX)
        || (ticks - ticks.round()).abs() > 1e-7
    {
        return Err(Error::Xml(
            "figured-bass timing is not representable in MusicXML".into(),
        ));
    }
    Ok(ticks.round() as u32)
}

fn write_figured_bass_figure(
    xml: &mut String,
    figure: &acorde_core::FiguredBassFigure,
    extend_type: Option<&str>,
) {
    xml.push_str("        <figure>\n");
    if let Some(prefix) = &figure.prefix {
        xml.push_str(&format!(
            "          <prefix>{}</prefix>\n",
            escape_xml(prefix)
        ));
    }
    if !figure.number.is_empty() {
        xml.push_str(&format!(
            "          <figure-number>{}</figure-number>\n",
            escape_xml(&figure.number)
        ));
    }
    if let Some(alter) = &figure.alter {
        xml.push_str(&format!(
            "          <figure-alter>{}</figure-alter>\n",
            escape_xml(alter)
        ));
    }
    if let Some(suffix) = &figure.suffix {
        xml.push_str(&format!(
            "          <suffix>{}</suffix>\n",
            escape_xml(suffix)
        ));
    }
    if let Some(kind) = extend_type {
        if kind.is_empty() {
            xml.push_str("          <extend/>\n");
        } else {
            xml.push_str(&format!(
                "          <extend type=\"{}\"/>\n",
                escape_xml(kind)
            ));
        }
    } else if figure.extender {
        xml.push_str("          <extend type=\"start\"/>\n");
    }
    xml.push_str("        </figure>\n");
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// An `<ending number>`: the passes it is played on, comma-separated (`1, 2`).
fn musicxml_ending_number(volta: &acorde_core::VoltaBracket) -> String {
    volta
        .passes()
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// A `<clef>` element (numbered for a staff after the first), with `<clef-octave-change>` for
/// octave clefs.
fn musicxml_clef(number: Option<usize>, clef: &acorde_core::Clef) -> String {
    let mut xml = match number {
        Some(number) => format!("        <clef number=\"{number}\">\n"),
        None => "        <clef>\n".to_string(),
    };
    xml.push_str(&format!(
        "          <sign>{}</sign>\n          <line>{}</line>\n",
        clef.to_musicxml_sign(),
        clef.musicxml_line()
    ));
    if clef.octave_change() != 0 {
        xml.push_str(&format!(
            "          <clef-octave-change>{}</clef-octave-change>\n",
            clef.octave_change()
        ));
    }
    xml.push_str("        </clef>\n");
    xml
}

/// An `<accidental>` for a pitch whose accidental the source asked to show: cautionary,
/// parenthesized or editorial. Accidentals left to the notation rules are not written.
fn push_accidental(xml: &mut String, pitch: &acorde_core::Pitch, display: AccidentalDisplay) {
    let attribute = match display {
        AccidentalDisplay::Auto => return,
        AccidentalDisplay::Explicit => "",
        AccidentalDisplay::Cautionary => "cautionary",
        AccidentalDisplay::Parenthesized => "parentheses",
        AccidentalDisplay::Editorial => "editorial",
        _ => "",
    };
    let name = match pitch.alter {
        ..=-2 => "flat-flat",
        -1 => "flat",
        0 => "natural",
        1 => "sharp",
        _ => "double-sharp",
    };
    if attribute.is_empty() {
        xml.push_str(&format!("        <accidental>{name}</accidental>\n"));
    } else {
        xml.push_str(&format!(
            "        <accidental {attribute}=\"yes\">{name}</accidental>\n"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{
        Command, Duration, NotationSpanner, NotationSpannerKind, Note, NoteAddr, Pitch,
        RemoveSpannerCmd, Score, ScoreEngine, Step, TupletInfo,
    };

    #[test]
    fn serialize_default_score_produces_xml() {
        let score = Score::default();
        let xml = serialize_musicxml(&score).unwrap();
        assert!(xml.contains("<score-partwise"));
        assert!(xml.contains("</score-partwise>"));
        assert!(xml.contains("Untitled Score"));
    }

    #[test]
    fn rest_note_serialized_correctly() {
        let score = Score::new("T", 120, 4, 4, 0, 1);
        let xml = serialize_musicxml(&score).unwrap();
        assert!(xml.contains("<rest/>"));
    }

    #[test]
    fn typed_numbered_spanners_serialize_without_legacy_duplicates() {
        let mut score = Score::new("Spans", 120, 2, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
            Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
        ];
        let start = NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        };
        let end = NoteAddr {
            note: 1,
            ..start.clone()
        };
        score.spanners = vec![
            {
                let mut value = NotationSpanner::new(
                    "slur-2".to_string(),
                    NotationSpannerKind::Slur,
                    start.clone(),
                    end.clone(),
                );
                value.number = Some(2);
                value.line_type = Some("dashed".to_string());
                value.placement = Some("above".to_string());
                value
            },
            {
                let mut value = NotationSpanner::new(
                    "gliss-3".to_string(),
                    NotationSpannerKind::Glissando,
                    start,
                    end,
                );
                value.number = Some(3);
                value.line_type = Some("wavy".to_string());
                value.text = Some("gliss.".to_string());
                value.placement = Some("below".to_string());
                value
            },
            {
                let mut value = NotationSpanner::new(
                    "slur-7".to_string(),
                    NotationSpannerKind::Slur,
                    NoteAddr {
                        part: 0,
                        staff: 0,
                        measure: 0,
                        voice: 0,
                        note: 0,
                    },
                    NoteAddr {
                        part: 0,
                        staff: 0,
                        measure: 0,
                        voice: 0,
                        note: 1,
                    },
                );
                value.number = Some(7);
                value.placement = Some("below".to_string());
                value
            },
            {
                let mut value = NotationSpanner::new(
                    "pedal-4".to_string(),
                    NotationSpannerKind::Pedal,
                    NoteAddr {
                        part: 0,
                        staff: 0,
                        measure: 0,
                        voice: 0,
                        note: 0,
                    },
                    NoteAddr {
                        part: 0,
                        staff: 0,
                        measure: 0,
                        voice: 0,
                        note: 1,
                    },
                );
                value.number = Some(4);
                value.line_type = Some("yes".to_string());
                value.placement = Some("below".to_string());
                value
            },
            {
                let mut value = NotationSpanner::new(
                    "ottava-5".to_string(),
                    NotationSpannerKind::Ottava,
                    NoteAddr {
                        part: 0,
                        staff: 0,
                        measure: 0,
                        voice: 0,
                        note: 0,
                    },
                    NoteAddr {
                        part: 0,
                        staff: 0,
                        measure: 0,
                        voice: 0,
                        note: 1,
                    },
                );
                value.number = Some(5);
                value.placement = Some("above".to_string());
                value.ottava_size = Some(15);
                value.ottava_type = Some("down".to_string());
                value
            },
        ];

        let xml = serialize_musicxml(&score).expect("serializes typed spanners");
        assert_eq!(xml.matches("<slur number=\"2\"").count(), 2);
        assert_eq!(xml.matches("<slur number=\"7\"").count(), 2);
        assert_eq!(xml.matches("<glissando number=\"3\"").count(), 2);
        assert_eq!(xml.matches("<pedal type=").count(), 2);
        assert!(xml.contains("<octave-shift type=\"down\" size=\"15\" number=\"5\""));
        assert!(!xml.contains("<slur number=\"1\""));
        let reparsed = crate::parse_musicxml(&xml).expect("reparses typed spanners");
        assert_eq!(reparsed.spanners.len(), 5);
        assert!(
            reparsed
                .spanners
                .iter()
                .any(|spanner| spanner.kind == NotationSpannerKind::Slur
                    && spanner.number == Some(2))
        );
        assert!(
            reparsed
                .spanners
                .iter()
                .any(|spanner| spanner.kind == NotationSpannerKind::Slur
                    && spanner.number == Some(7))
        );
        assert!(reparsed.spanners.iter().any(|spanner| {
            spanner.kind == NotationSpannerKind::Glissando && spanner.number == Some(3)
        }));
        assert!(reparsed.spanners.iter().any(|spanner| {
            spanner.kind == NotationSpannerKind::Pedal && spanner.number == Some(4)
        }));
        assert!(reparsed.spanners.iter().any(|spanner| {
            spanner.kind == NotationSpannerKind::Ottava
                && spanner.number == Some(5)
                && spanner.ottava_type.as_deref() == Some("down")
        }));
    }

    #[test]
    fn removing_a_typed_glissando_does_not_resurrect_legacy_endpoints() {
        let mut score = Score::new("Spans", 120, 2, 4, 0, 1);
        let mut start_note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        start_note.glissando_start = true;
        let mut end_note = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
        end_note.glissando_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![start_note, end_note];
        let start = NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        };
        score.spanners.push({
            let mut value = NotationSpanner::new(
                "gliss-1",
                NotationSpannerKind::Glissando,
                start.clone(),
                NoteAddr { note: 1, ..start },
            );
            value.number = Some(1);
            value
        });
        let mut engine = ScoreEngine::new();
        engine.replace_score(score);
        engine
            .apply(Command::RemoveSpanner(RemoveSpannerCmd {
                id: "gliss-1".into(),
            }))
            .expect("remove typed glissando");
        let xml = serialize_musicxml(&engine.score).expect("serialize after removal");
        assert!(!xml.contains("<glissando"), "{xml}");
    }

    #[test]
    fn typed_spanner_roundtrips_cross_measure_voice_and_staff_endpoints() {
        let mut score = Score::template(acorde_core::ScoreTemplate::Piano);
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
        score.parts[0].staves[1].measures[1].voices[1] =
            vec![Note::new(Pitch::new(Step::D, 3), Duration::Quarter)];
        score.spanners.push({
            let mut value = NotationSpanner::new(
                "cross-staff-gliss".to_string(),
                NotationSpannerKind::Glissando,
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 0,
                },
                NoteAddr {
                    part: 0,
                    staff: 1,
                    measure: 1,
                    voice: 1,
                    note: 0,
                },
            );
            value.number = Some(9);
            value.line_type = Some("solid".to_string());
            value.text = Some("gliss.".to_string());
            value.placement = Some("above".to_string());
            value
        });

        let xml = serialize_musicxml(&score).expect("serializes cross-staff span");
        let reparsed = crate::parse_musicxml(&xml).expect("reparses cross-staff span");
        let span = reparsed
            .spanners
            .iter()
            .find(|span| span.number == Some(9))
            .expect("typed span");
        assert_eq!(span.start.measure, 0);
        assert_eq!(span.start.voice, 0);
        assert_eq!(span.start.staff, 0);
        assert_eq!(span.end.measure, 1);
        assert_eq!(span.end.voice, 1);
        assert_eq!(span.end.staff, 1);
    }

    #[test]
    fn irregular_whole_rest_uses_valid_measure_rest_timing() {
        let mut score = Score::new("T", 120, 3, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![Note::rest(Duration::Whole)];

        let xml = serialize_musicxml(&score).expect("serializes");
        assert!(xml.contains("<rest measure=\"yes\"/>"));
        assert!(xml.contains("<duration>1440</duration>"));
        let restored = crate::parse_musicxml(&xml).expect("reparses");
        let rest = &restored.parts[0].staves[0].measures[0].voices[0][0];
        assert!(rest.is_rest);
        assert!(matches!(rest.duration, Duration::Whole));
        assert_eq!(rest.dot_count, 0);
    }

    #[test]
    fn pitch_note_serialized_correctly() {
        let mut score = Score::new("T", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::G, 4), Duration::Quarter)];
        let xml = serialize_musicxml(&score).unwrap();
        assert!(xml.contains("<step>G</step>"));
        assert!(xml.contains("<octave>4</octave>"));
    }

    #[test]
    fn corpus_schema_fixes_barline_ornament_degree_kind_and_unpitched() {
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Drums</part-name><score-instrument id="P1-I36"><instrument-name>Bass Drum</instrument-name></score-instrument><midi-instrument id="P1-I36"><midi-unpitched>36</midi-unpitched></midi-instrument></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><harmony><root><root-step>C</root-step></root><kind>minor-major</kind><degree><degree-value>9</degree-value><degree-alter>0</degree-alter><degree-type>add</degree-type></degree></harmony><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type><notations><ornaments><trill-mark/><wavy-line type="start"/></ornaments><articulations><breath-mark/></articulations></notations></note><barline location="right"><bar-style>light-heavy</bar-style><ending number="1" type="stop"/><repeat direction="backward"/></barline></measure></part></score-partwise>"#;
        let score = super::super::parser::parse_musicxml(xml).expect("parses");
        // MusicXML's 1-based key 36 is GM key 35.
        assert_eq!(
            score.parts[0].percussion_instruments[0].midi_unpitched,
            Some(35)
        );
        let out = serialize_musicxml(&score).expect("serializes");
        let ending = out.find("<ending number=\"1\" type=\"stop\"/>");
        let repeat = out.find("<repeat direction=\"backward\"/>");
        assert!(
            ending.is_some() && repeat.is_some() && ending < repeat,
            "{out}"
        );
        assert!(out.contains("<ornaments><wavy-line"));
        assert!(out.contains("<articulations>\n            <breath-mark/>"));
        assert!(out.contains("<kind>major-minor</kind>"));
        assert!(out.contains("<degree-alter>0</degree-alter>"));
        assert!(out.contains("<midi-instrument id=\"P1-I36\"><midi-unpitched>36</midi-unpitched>"));
        let restored = super::super::parser::parse_musicxml(&out).expect("reparses");
        assert_eq!(
            restored.parts[0].percussion_instruments[0].midi_unpitched,
            Some(35)
        );
    }

    #[test]
    fn note_children_follow_musicxml_schema_order() {
        let mut score = Score::new("order", 120, 4, 4, 0, 1);
        score.parts[0].id = "0f8e-uuid-like".into();
        let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
        voice.clear();
        for step in [Step::C, Step::D, Step::E] {
            let mut note = Note::new(Pitch::new(step, 5), Duration::Eighth);
            note.tuplet = Some(TupletInfo {
                actual_notes: 3,
                normal_notes: 2,
            });
            voice.push(note);
        }
        voice[0].beam = BeamState::Begin;
        voice[1].beam = BeamState::Continue;
        voice[2].beam = BeamState::End;
        let mut chord = Note::new(Pitch::new(Step::C, 4), Duration::Half);
        chord.pitches.push(Pitch::new(Step::E, 4));
        chord.dot_count = 1;
        chord.tie_start = true;
        voice.push(chord);
        let xml = serialize_musicxml(&score).expect("serializes");
        assert!(xml.contains("<score-part id=\"P-0f8e-uuid-like\">"));
        assert!(xml.contains("<part id=\"P-0f8e-uuid-like\">"));
        let first = &xml[xml.find("<note").unwrap()..];
        let first = &first[..first.find("</note>").unwrap()];
        let order = [
            "<pitch>",
            "<duration>",
            "<voice>",
            "<type>",
            "<time-modification>",
            "<staff>",
            "<beam number=\"1\">begin</beam>",
            "<tuplet type=\"start\" bracket=\"yes\"/>",
        ];
        let positions = order
            .iter()
            .map(|tag| {
                first
                    .find(tag)
                    .unwrap_or_else(|| panic!("{tag} missing in {first}"))
            })
            .collect::<Vec<_>>();
        assert!(
            positions.windows(2).all(|pair| pair[0] < pair[1]),
            "{first}"
        );
        // Chord members repeat the chord's dots and ties.
        let member = &xml[xml.find("<chord/>").unwrap()..];
        let member = &member[..member.find("</note>").unwrap()];
        assert!(member.contains("<dot/>"));
        assert!(member.contains("<tie type=\"start\"/>"));
        assert!(member.contains("<tied type=\"start\"/>"));
    }

    #[test]
    fn auto_beaming_is_opt_in_for_display_exports() {
        let mut score = Score::new("beams", 120, 4, 4, 0, 1);
        let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
        voice.clear();
        for step in [Step::C, Step::D, Step::E, Step::F] {
            voice.push(Note::new(Pitch::new(step, 4), Duration::Eighth));
        }
        let interchange = serialize_musicxml(&score).expect("interchange export");
        assert!(!interchange.contains("<beam "));
        let display = serialize_musicxml_with_auto_beams(&score).expect("display export");
        assert!(display.contains("<beam number=\"1\">begin</beam>"));
        assert!(display.contains("<beam number=\"1\">end</beam>"));

        score.parts[0].staves[0].measures[0].voices[0][1].explicit_unbeamed = true;
        let protected =
            serialize_musicxml_with_auto_beams(&score).expect("protected display export");
        assert!(!protected.contains("<beam "));
    }

    #[test]
    fn time_modification_tuplet_serializes_and_parses() {
        let mut score = Score::new("T", 120, 2, 4, 0, 1);
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Eighth);
        note.tuplet = Some(TupletInfo {
            actual_notes: 3,
            normal_notes: 2,
        });
        score.parts[0].staves[0].measures[0].voices[0] = vec![note];
        let xml = serialize_musicxml(&score).expect("MusicXML tuplet serialize");
        assert!(xml.contains("<actual-notes>3</actual-notes>"));
        let restored =
            super::super::parser::parse_musicxml(&xml).expect("serialized MusicXML tuplet parse");
        assert_eq!(
            restored.parts[0].staves[0].measures[0].voices[0][0].tuplet,
            score.parts[0].staves[0].measures[0].voices[0][0].tuplet
        );
    }

    fn score_with_note(
        articulations: Vec<acorde_core::Articulation>,
        arpeggiate: Option<bool>,
    ) -> Score {
        let mut score = Score::new("T", 120, 2, 4, 0, 1);
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Half);
        note.articulations = articulations;
        note.arpeggiate = arpeggiate;
        score.parts[0].staves[0].measures[0].voices[0] = vec![note];
        score
    }

    #[test]
    fn mordent_serialized_in_ornaments() {
        use acorde_core::Articulation;
        let score = score_with_note(vec![Articulation::Mordent], None);
        let xml = serialize_musicxml(&score).unwrap();
        assert!(xml.contains("<ornaments>"), "expected <ornaments> block");
        assert!(xml.contains("<mordent/>"), "expected <mordent/>");
    }

    #[test]
    fn turn_serialized_in_ornaments() {
        use acorde_core::Articulation;
        let score = score_with_note(vec![Articulation::Turn], None);
        let xml = serialize_musicxml(&score).unwrap();
        assert!(xml.contains("<turn/>"));
    }

    #[test]
    fn tremolo_serialized_in_ornaments() {
        use acorde_core::Articulation;
        let score = score_with_note(vec![Articulation::Tremolo(3)], None);
        let xml = serialize_musicxml(&score).unwrap();
        assert!(xml.contains("<tremolo>3</tremolo>"));
    }

    #[test]
    fn breath_mark_serialized() {
        use acorde_core::Articulation;
        let score = score_with_note(vec![Articulation::BreathMark], None);
        let xml = serialize_musicxml(&score).unwrap();
        assert!(xml.contains("<breath-mark/>"));
    }

    #[test]
    fn caesura_serialized() {
        use acorde_core::Articulation;
        let score = score_with_note(vec![Articulation::Caesura], None);
        let xml = serialize_musicxml(&score).unwrap();
        assert!(xml.contains("<caesura/>"));
    }

    #[test]
    fn arpeggiate_up_serialized() {
        let score = score_with_note(vec![], Some(true));
        let xml = serialize_musicxml(&score).unwrap();
        assert!(xml.contains("<arpeggiate direction=\"up\"/>"));
    }

    #[test]
    fn arpeggiate_down_serialized() {
        let score = score_with_note(vec![], Some(false));
        let xml = serialize_musicxml(&score).unwrap();
        assert!(xml.contains("<arpeggiate direction=\"down\"/>"));
    }

    #[test]
    fn glissando_cross_staff_roundtrip() {
        let mut score = Score::new("T", 120, 4, 4, 0, 1);
        let mut note = Note::new(Pitch::with_microtone(Step::C, 4, 0, 50), Duration::Quarter);
        note.glissando_start = true;
        note.tab_position = Some(acorde_core::TabPosition { string: 2, fret: 3 });
        note.cross_staff = Some(acorde_core::CrossStaff {
            target_staff: 1,
            target_voice: Some(0),
        });
        score.parts[0]
            .staves
            .push(acorde_core::Staff::new(acorde_core::Clef::Bass));
        // The voice sounds on its own staff first, then crosses: a voice written wholly on the
        // other staff imports as that staff's own notes instead.
        let home = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
        score.parts[0].staves[0].measures[0].voices[0] = vec![home, note];
        let xml = serialize_musicxml(&score).unwrap();
        assert!(xml.contains("<staff>2</staff>"));
        assert!(xml.contains("<glissando number=\"1\" type=\"start\">"));
        let parsed = crate::musicxml::parser::parse_musicxml(&xml).unwrap();
        let parsed_note = &parsed.parts[0].staves[0].measures[0].voices[0][1];
        assert!(parsed_note.glissando_start);
        assert_eq!(
            parsed_note.cross_staff.as_ref().map(|c| c.target_staff),
            Some(1)
        );
        assert_eq!(parsed_note.pitches[0].microtone_cents, 50);
        assert_eq!(parsed_note.tab_position.as_ref().map(|p| p.fret), Some(3));
    }

    #[test]
    fn harp_pedals_serialize_and_reparse() {
        let mut score = Score::new("Harp", 120, 4, 4, 0, 1);
        let mut diagram = acorde_core::HarpPedalDiagram::default();
        diagram.positions[0] = acorde_core::HarpPedalPosition::Flat;
        diagram.positions[6] = acorde_core::HarpPedalPosition::Sharp;
        diagram.placement = Some("below".into());
        score.parts[0].staves[0].measures[0]
            .harp_pedal_diagrams
            .push(diagram);

        let xml = serialize_musicxml(&score).unwrap();
        assert!(xml.contains("<harp-pedals>"));
        assert!(xml.contains("<pedal-step>D</pedal-step><pedal-alter>-1</pedal-alter>"));
        let parsed = crate::musicxml::parser::parse_musicxml(&xml).unwrap();
        let diagram = &parsed.parts[0].staves[0].measures[0].harp_pedal_diagrams[0];
        assert_eq!(diagram.positions[0], acorde_core::HarpPedalPosition::Flat);
        assert_eq!(diagram.positions[6], acorde_core::HarpPedalPosition::Sharp);
    }
}

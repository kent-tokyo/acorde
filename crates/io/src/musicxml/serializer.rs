use super::initial_mix_controller;
use crate::Error;
use acorde_core::{
    AccidentalDisplay, Articulation, Barline, BeamState, BellowsDirection, Duration,
    GuitarTechnique, HairpinKind, HarpPedalPosition, NotationSpanner, NotationSpannerKind, Note,
    NoteAddr, NoteHead, PartGroup, PartGroupSymbol, Score, TextStyle, TimeSignature, compute_beams,
};

mod notes;
use notes::*;
mod helpers;
use helpers::*;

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
    let spanner_index = SpannerIndex::new(score);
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

    let part_ids = musicxml_part_ids(&score.parts);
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
            escape_xml(&part_ids[pi])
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
        let part_instrument_id = format!("{}-I1", part_ids[pi]);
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
            escape_xml(&part_ids[pi])
        ));
        xml.push_str(&format!(
            "        <midi-channel>{}</midi-channel>\n",
            part.midi_channel.min(15) + 1
        ));
        xml.push_str(&format!(
            "        <midi-program>{}</midi-program>\n",
            part.midi_program.min(127) + 1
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
        xml.push_str(&format!("  <part id=\"{}\">\n", escape_xml(&part_ids[pi])));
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
                if (i == 0 || measure.key_sig.is_some()) && !skip_key {
                    let key = measure
                        .key_sig
                        .as_ref()
                        .unwrap_or(&score.settings.key_signature);
                    xml.push_str("        <key>\n");
                    xml.push_str(&format!("          <fifths>{}</fifths>\n", key.fifths));
                    xml.push_str(&format!(
                        "          <mode>{}</mode>\n",
                        escape_xml(&key.mode)
                    ));
                    xml.push_str("        </key>\n");
                }
                if (i == 0 || measure.time_sig.is_some() || measure.time_symbol.is_some())
                    && !skip_time
                {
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
                        Some(display) => push_time_display(&mut xml, display, hidden),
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
                let skip_clef =
                    |clef: &acorde_core::Clef, measure: Option<&acorde_core::Measure>| {
                        measure.is_some_and(|m| m.clef_unwritten && m.clef_display.is_none())
                            && *clef == acorde_core::Clef::Treble
                    };
                if (i == 0 || measure.clef.is_some())
                    && !(i == 0
                        && skip_clef(measure.clef.as_ref().unwrap_or(&staff.clef), Some(measure)))
                {
                    let clef = measure.clef.as_ref().unwrap_or(&staff.clef);
                    xml.push_str(&musicxml_clef(None, clef, measure.clef_display.as_ref()));
                }
                if i > 0 {
                    for (staff_number, extra_staff) in part.staves.iter().enumerate().skip(1) {
                        if let Some(clef) =
                            extra_staff.measures.get(i).and_then(|m| m.clef.as_ref())
                        {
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
                if i == 0
                    && pi == 0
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
                if let Some(beats) = measure.navigation_position_beats {
                    xml.push_str(&format!(
                        "        <offset>{}</offset>\n",
                        (beats * f64::from(DIVISIONS)).round() as i64
                    ));
                }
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
                    "          {}\n",
                    text_element(measure_styled_text(measure, TextStyle::Generic, text), text)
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
                    "          {}\n",
                    text_element(
                        measure_styled_text(measure, TextStyle::Expression, text),
                        text
                    )
                ));
                xml.push_str("        </direction-type>\n");
                xml.push_str(&styled_text_offset_xml(measure_styled_text(
                    measure,
                    TextStyle::Expression,
                    text,
                )));
                xml.push_str("      </direction>\n");
            }

            for (staff_index, staff) in part.staves.iter().enumerate() {
                if let Some(measure) = staff.measures.get(i) {
                    serialize_accordion_directions(&mut xml, measure, staff_index + 1);
                }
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
                    "      <direction{}><direction-type>{}</direction-type>",
                    attrs,
                    text_element(Some(styled), &styled.text)
                ));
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
            let changes = clef_changes(measure);
            let mut staff_clefs: Vec<&acorde_core::MidMeasureClef> = changes.iter().collect();
            push_repeated_opening_clefs(&mut xml, measure, 1);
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
                    let next_tick = note_tick.saturating_add(
                        serialized_note_timing(note, measure_ticks, voice.len() == 1).0,
                    );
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
                            spanner_index: &spanner_index,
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
            push_unhosted_mid_clefs(&mut xml, &mut staff_clefs, &mut cursor_ticks, 1);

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
                let changes = clef_changes(extra_measure);
                let mut staff_clefs: Vec<&acorde_core::MidMeasureClef> = changes.iter().collect();
                push_repeated_opening_clefs(&mut xml, extra_measure, staff_index + 1);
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
                        let next_tick = note_tick.saturating_add(
                            serialized_note_timing(note, measure_ticks, voice.len() == 1).0,
                        );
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
                                spanner_index: &spanner_index,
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
                push_unhosted_mid_clefs(
                    &mut xml,
                    &mut staff_clefs,
                    &mut cursor_ticks,
                    staff_index + 1,
                );
                if emitted_extra_figured_groups != extra_measure.figured_bass_groups.len() {
                    return Err(Error::Xml(
                        "figured-bass groups have no following staff note".into(),
                    ));
                }
            }

            // Right barline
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
                        musicxml_ending_number(v),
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

            xml.push_str("    </measure>\n");
        }
        xml.push_str("  </part>\n");
    }
    xml.push_str("</score-partwise>\n");
    Ok(xml)
}

#[cfg(test)]
mod tests;

/// Register symbols and bellows marks, each as a direction offset to its beat.
fn serialize_accordion_directions(xml: &mut String, measure: &acorde_core::Measure, staff: usize) {
    let direction = |xml: &mut String, beats: f64, above: Option<bool>, body: &str| {
        if !beats.is_finite() || beats < 0.0 {
            return;
        }
        let placement = match above {
            Some(true) => " placement=\"above\"",
            Some(false) => " placement=\"below\"",
            None => "",
        };
        let offset = (beats * f64::from(DIVISIONS)).round() as u64;
        xml.push_str(&format!(
            "      <direction{placement}><direction-type>{body}</direction-type><offset>{offset}</offset><staff>{staff}</staff></direction>\n"
        ));
    };
    for registration in &measure.accordion_registrations {
        let mut body = String::from("<accordion-registration>");
        if registration.high {
            body.push_str("<accordion-high/>");
        }
        if registration.middle > 0 {
            let dots = registration.middle.min(3);
            body.push_str(&format!("<accordion-middle>{dots}</accordion-middle>"));
        }
        if registration.low {
            body.push_str("<accordion-low/>");
        }
        body.push_str("</accordion-registration>");
        direction(xml, registration.position_beats, registration.above, &body);
    }
    for mark in &measure.bellows_marks {
        let body = match mark.direction {
            BellowsDirection::Open => "<other-direction smufl=\"accdnPull\"/>".to_string(),
            BellowsDirection::Close => "<other-direction smufl=\"accdnPush\"/>".to_string(),
            _ => format!(
                "<other-direction>{}</other-direction>",
                crate::musicxml::parser::BELLOWS_CHANGE_TEXT
            ),
        };
        direction(xml, mark.position_beats, mark.above, &body);
    }
}

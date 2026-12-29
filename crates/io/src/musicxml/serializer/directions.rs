use super::*;

/// Every direction of the bar, written while the measure cursor is still at zero.
pub(super) fn push_directions(
    xml: &mut String,
    bar: &Bar<'_>,
    opening_mark: OpeningMark<'_>,
) -> Result<(), Error> {
    let &Bar {
        part, i, measure, ..
    } = bar;
    // Per-measure tempo change (measures after the first)
    if i > 0 && (measure.tempo.is_some() || measure.metronome_mark.is_some()) {
        push_tempo_direction(xml, measure.tempo, Some(measure));
    }

    push_navigation(xml, measure);
    push_rehearsal(xml, measure);
    if let Some(equation) = &measure.metronome_equation {
        let parentheses = if equation.parentheses { "yes" } else { "no" };
        xml.push_str(&format!(
            "      <direction><direction-type><metronome parentheses=\"{parentheses}\">"
        ));
        for (unit, dots) in [
            (&equation.left, equation.left_dots),
            (&equation.right, equation.right_dots),
        ] {
            xml.push_str(&format!(
                "<beat-unit>{}</beat-unit>{}",
                unit.to_musicxml_type(),
                "<beat-unit-dot/>".repeat(usize::from(dots.min(4)))
            ));
        }
        xml.push_str("</metronome></direction-type>");
        if let Some(position) = equation.position_beats.filter(|p| p.is_finite()) {
            let offset = (position * f64::from(divisions())).round();
            xml.push_str(&format!("<offset>{offset}</offset>"));
        }
        xml.push_str("</direction>\n");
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

    push_tempo_text(xml, bar, opening_mark, &mut later_tempi);
    push_expression_text(xml, measure);
    for (staff_index, staff) in part.staves.iter().enumerate() {
        if let Some(measure) = staff.measures.get(i) {
            serialize_accordion_directions(xml, measure, staff_index + 1);
        }
    }

    push_harp_pedals(xml, measure);
    push_legacy_figured_bass(xml, measure)?;
    push_timed_dynamics(xml, part, i);
    push_timed_pedals(xml, bar);
    push_styled_texts(xml, measure, later_tempi);
    // Text on later staves must be emitted while the measure cursor is still at zero.
    for (staff_index, extra_staff) in part.staves.iter().enumerate().skip(1) {
        if let Some(extra_measure) = extra_staff.measures.get(i) {
            write_extra_staff_measure_text(xml, extra_measure, staff_index + 1);
        }
    }

    Ok(())
}

fn push_navigation(xml: &mut String, measure: &acorde_core::Measure) {
    // Navigation mark
    if let Some(nav) = &measure.navigation {
        let (mut dtype_xml, sound_attr) = navigation_direction(nav);
        if let Some(text) = &measure.navigation_text
            && dtype_xml.starts_with("<words>")
        {
            dtype_xml = format!("<words>{}</words>", escape_xml(text));
        }
        xml.push_str("      <direction placement=\"above\">\n");
        xml.push_str("        <direction-type>\n");
        xml.push_str(&format!("          {}\n", dtype_xml));
        xml.push_str("        </direction-type>\n");
        if let Some(beats) = measure.navigation_position_beats {
            xml.push_str(&format!(
                "        <offset>{}</offset>\n",
                (beats * f64::from(divisions())).round() as i64
            ));
        }
        if let Some(attr) = sound_attr {
            xml.push_str(&format!("        <sound {}=\"yes\"/>\n", attr));
        }
        xml.push_str("      </direction>\n");
    }
}

fn push_rehearsal(xml: &mut String, measure: &acorde_core::Measure) {
    // Rehearsal mark
    if let Some(reh) = &measure.rehearsal {
        let attrs = measure_text_direction_attrs(measure, TextStyle::RehearsalMark, reh);
        xml.push_str(&format!("      <direction{}>\n", attrs));
        xml.push_str("        <direction-type>\n");
        // Several components stay several while they still spell the mark.
        let parts = if measure.rehearsal_parts.concat() == *reh {
            measure.rehearsal_parts.as_slice()
        } else {
            std::slice::from_ref(reh)
        };
        for part in parts {
            xml.push_str(&format!(
                "          <rehearsal{}>{}</rehearsal>\n",
                styled_text_position_attrs(measure_styled_text(
                    measure,
                    TextStyle::RehearsalMark,
                    reh
                )),
                escape_xml(part)
            ));
        }
        xml.push_str("        </direction-type>\n");
        xml.push_str(&styled_text_offset_xml(measure_styled_text(
            measure,
            TextStyle::RehearsalMark,
            reh,
        )));
        xml.push_str("      </direction>\n");
    }
}

fn push_tempo_text(
    xml: &mut String,
    bar: &Bar<'_>,
    opening_mark: OpeningMark<'_>,
    later_tempi: &mut Vec<acorde_core::TempoChange>,
) {
    let &Bar { pi, i, measure, .. } = bar;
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
        push_later_tempo_sound(xml, later_tempi, styled);
        xml.push_str("      </direction>\n");
    }
}

fn push_expression_text(xml: &mut String, measure: &acorde_core::Measure) {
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
}

fn push_harp_pedals(xml: &mut String, measure: &acorde_core::Measure) {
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
        xml.push_str("          </harp-pedals>\n        </direction-type>\n      </direction>\n");
    }
}

/// Figures without positioned groups, on the part's first staff.
fn push_legacy_figured_bass(xml: &mut String, measure: &acorde_core::Measure) -> Result<(), Error> {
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
            write_figured_bass_figure(xml, figure, None);
        }
        xml.push_str("      </figured-bass>\n");
    }
    Ok(())
}

fn push_timed_dynamics(xml: &mut String, part: &acorde_core::Part, i: usize) {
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
                let offset = (direction.position_beats * f64::from(divisions())).round() as u64;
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
                            // Only names the reader accepts become elements.
                            acorde_core::DynamicDirectionComponent::Written(name)
                                if acorde_core::Dynamic::from_musicxml_str(name).is_some() =>
                            {
                                xml.push_str(&format!("<{name}/>"));
                            }
                            _ => {}
                        }
                    }
                }
                xml.push_str(&format!("</dynamics></direction-type><offset>{offset}</offset><staff>{}</staff></direction>\n", staff_index + 1));
            }
        }
    }
}

fn push_timed_pedals(xml: &mut String, bar: &Bar<'_>) {
    let &Bar {
        score, pi, part, i, ..
    } = bar;
    // These directions are emitted at the measure cursor origin; offset preserves
    // their independent score-time position even when it falls inside a note.
    for (staff_index, event_index, direction) in part
        .staves
        .iter()
        .enumerate()
        .filter_map(|(staff_index, staff)| {
            staff.measures.get(i).map(|measure| (staff_index, measure))
        })
        .flat_map(|(staff_index, measure)| {
            measure
                .timed_pedals
                .iter()
                .enumerate()
                .map(move |(event_index, direction)| (staff_index, event_index, direction))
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
        let offset = (direction.position_beats * f64::from(divisions())).round() as u64;
        xml.push_str(&format!("      <direction{placement}><direction-type><pedal type=\"{kind}\" line=\"no\" number=\"{}\"{sign}/></direction-type><offset>{offset}</offset><staff>{}</staff></direction>\n", direction.number, staff_index + 1));
    }
}

fn push_styled_texts(
    xml: &mut String,
    measure: &acorde_core::Measure,
    mut later_tempi: Vec<acorde_core::TempoChange>,
) {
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
            words(xml, before);
            push_metronome_type(xml, mark);
            words(xml, after);
            xml.push_str(&styled_text_offset_xml(Some(styled)));
            push_later_tempo_sound(xml, &mut later_tempi, Some(styled));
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
            push_later_tempo_sound(xml, &mut later_tempi, Some(styled));
        }
        xml.push_str("</direction>\n");
    }
    // A later tempo with no text of its own plays without printing anything.
    for change in later_tempi.drain(..) {
        xml.push_str(&format!(
                    "      <direction><direction-type><words/></direction-type><offset>{}</offset><sound tempo=\"{}\"/></direction>\n",
                    (change.position_beats * f64::from(divisions())).round() as i64,
                    format_tempo(change.bpm)
                ));
    }
}

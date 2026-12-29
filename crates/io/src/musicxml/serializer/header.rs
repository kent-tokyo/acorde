use super::*;

/// Reject scores whose values cannot be written.
pub(super) fn check_exportable(score: &Score) -> Result<(), Error> {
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
            let ticks = beats * f64::from(divisions());
            if !ticks.is_finite() || ticks.abs() >= i64::MAX as f64 {
                return Err(Error::Xml("measure direction beat is out of range".into()));
            }
        }
    }
    Ok(())
}

/// Work, movement, identification and page credits.
pub(super) fn push_header(xml: &mut String, score: &Score) {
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
}

pub(super) fn push_part_list(xml: &mut String, score: &Score, part_ids: &[String]) {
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
}

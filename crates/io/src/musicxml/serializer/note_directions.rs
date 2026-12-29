use super::harmony::push_harmony;
use super::*;

/// Harmony, dynamic and line starts written before the note.
pub(super) fn push_note_starts(
    xml: &mut String,
    note: &Note,
    staff_number: usize,
    pedal_timed: bool,
    typed_spanners: &[&NotationSpanner],
) {
    let has_typed_endpoint =
        |kind: NotationSpannerKind| typed_spanners.iter().any(|spanner| spanner.kind == kind);

    // Pedal start
    if note.pedal_start && !pedal_timed && !has_typed_endpoint(NotationSpannerKind::Pedal) {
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

    if let Some(cs) = &note.chord_symbol {
        push_harmony(xml, cs);
        for extra in &note.additional_chord_symbols {
            push_harmony(xml, extra);
        }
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
            .map_or(staff_number, |cross| cross.target_staff.saturating_add(1));
        xml.push_str(&format!("        <staff>{staff}</staff>\n"));
        xml.push_str("      </direction>\n");
    }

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
        xml.push_str(&direction_staff(note, staff_number));
        xml.push_str("      </direction>\n");
    }
}

/// Line stops written after the note.
pub(super) fn push_note_stops(
    xml: &mut String,
    note: &Note,
    staff_number: usize,
    pedal_timed: bool,
    typed_spanners: &[&NotationSpanner],
) {
    let has_typed_endpoint =
        |kind: NotationSpannerKind| typed_spanners.iter().any(|spanner| spanner.kind == kind);

    // Pedal stop
    if note.pedal_end && !pedal_timed && !has_typed_endpoint(NotationSpannerKind::Pedal) {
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
        xml.push_str(&direction_staff(note, staff_number));
        xml.push_str("      </direction>\n");
    }
}

/// The `<staff>` of a direction that belongs to the note (a cross-staff note's written staff).
fn direction_staff(note: &Note, staff_number: usize) -> String {
    format!(
        "        <staff>{}</staff>\n",
        note.cross_staff
            .as_ref()
            .map_or(staff_number, |cross| cross.target_staff.saturating_add(1))
    )
}

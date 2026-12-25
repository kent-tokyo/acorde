use super::*;

/// The `<harmony>` element of a chord symbol.
pub(super) fn push_harmony(xml: &mut String, cs: &acorde_core::ChordSymbol) {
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

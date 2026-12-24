use quick_xml::events::BytesStart;

/// Read a UTF-8 string-valued attribute by name.
pub(super) fn attr_str(e: &BytesStart<'_>, key: &str) -> Option<String> {
    e.attributes()
        .filter_map(|a| a.ok())
        .find(|a| a.key.as_ref() == key)
        .map(|a| a.value.into_owned())
}

/// True if attribute `key` exists with the literal value `"yes"`.
pub(super) fn attr_is_yes(e: &BytesStart<'_>, key: &str) -> bool {
    e.attributes()
        .filter_map(|a| a.ok())
        .any(|a| a.key.as_ref() == key && a.value.as_ref() == "yes")
}

/// True if attribute `key` is present (value ignored).
pub(super) fn attr_present(e: &BytesStart<'_>, key: &str) -> bool {
    e.attributes()
        .filter_map(|a| a.ok())
        .any(|a| a.key.as_ref() == key)
}

/// True for a MusicXML color (`#RRGGBB` or `#AARRGGBB`) that cannot show on a white
/// page: white, or fully transparent.
pub(super) fn invisible_color(color: &str) -> bool {
    let hex = color.trim().trim_start_matches('#').to_ascii_uppercase();
    match hex.len() {
        6 => hex == "FFFFFF",
        8 => hex.starts_with("00") || hex.get(2..) == Some("FFFFFF"),
        _ => false,
    }
}

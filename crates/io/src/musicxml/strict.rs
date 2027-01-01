//! Strict MusicXML import: reject content the importer would otherwise drop or approximate, and
//! give each problem a source position.
//!
//! The default importer is lenient: it reads what it models and passes over the rest. Callers
//! that must not silently widen or narrow their input (a renderer that only accepts a fixed
//! subset, a validation step before conversion) opt into [`MusicXmlParseOptions::strict`].

use crate::{Diagnostic, DiagnosticSeverity, Error};

/// Options for [`parse_musicxml_with_options`](super::parse_musicxml_with_options) and
/// [`parse_mxl_with_options`](super::parse_mxl_with_options).
///
/// The default is the lenient behaviour of [`parse_musicxml`](super::parse_musicxml).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct MusicXmlParseOptions {
    /// Fail with [`Error::Strict`] instead of importing a document that has
    /// - an element the importer does not read (unknown or unsupported MusicXML elements,
    ///   including a `score-timewise` root),
    /// - content the importer would approximate or drop (every warning that
    ///   [`parse_musicxml_with_report`](crate::parse_musicxml_with_report) would report about the
    ///   music, such as malformed numeric values), or
    /// - malformed XML.
    ///
    /// Elements and attributes that only carry page layout, positions, fonts, colours, or
    /// encoding metadata (`<defaults>`, `<encoding>`, `default-x`, `font-size`, ...) are
    /// accepted and ignored, since they do not change the music. Each rejected construct is reported as a [`Diagnostic`] with its element path and
    /// 1-based line and column.
    pub strict: bool,
}

impl MusicXmlParseOptions {
    /// Lenient options: the behaviour of [`parse_musicxml`](super::parse_musicxml).
    pub fn new() -> Self {
        Self::default()
    }

    /// Set whether the import is strict (see [`MusicXmlParseOptions::strict`]).
    pub fn with_strict(mut self, strict: bool) -> Self {
        self.strict = strict;
        self
    }
}

/// MusicXML elements the importer reads (sorted, for binary search). An element is listed when
/// the parser has code for it; whether every attribute and context of it is kept is reported by
/// the loss diagnostics, which strict mode also enforces.
const SUPPORTED_ELEMENTS: &[&str] = &[
    "accent",
    "accidental",
    "accordion-high",
    "accordion-low",
    "accordion-middle",
    "accordion-registration",
    "actual-notes",
    "alter",
    "arpeggiate",
    "articulations",
    "artificial",
    "attributes",
    "backup",
    "bar-style",
    "barline",
    "base-pitch",
    "bass",
    "bass-alter",
    "bass-step",
    "beam",
    "beat-repeat",
    "beat-type",
    "beat-unit",
    "beat-unit-dot",
    "beats",
    "bend",
    "bend-alter",
    "bracket",
    "breath-mark",
    "caesura",
    "capo",
    "chord",
    "chromatic",
    "clef",
    "clef-octave-change",
    "coda",
    "creator",
    "credit",
    "credit-type",
    "credit-words",
    "cue",
    "dashes",
    "degree",
    "degree-alter",
    "degree-type",
    "degree-value",
    "detached-legato",
    "direction",
    "direction-type",
    "display-octave",
    "display-step",
    "divisions",
    "doit",
    "dot",
    "down-bow",
    "duration",
    "dynamics",
    "elision",
    "ending",
    "extend",
    "f",
    "falloff",
    "fermata",
    "ff",
    "fff",
    "ffff",
    "fffff",
    "ffffff",
    "fifths",
    "figure",
    "figure-number",
    "figured-bass",
    "fingering",
    "forward",
    "fp",
    "frame",
    "fret",
    "function",
    "fz",
    "glissando",
    "grace",
    "group-barline",
    "group-symbol",
    "hammer-on",
    "harmonic",
    "harmony",
    "harp-pedals",
    "identification",
    "instrument",
    "instrument-name",
    "inversion",
    "inverted-mordent",
    "inverted-turn",
    "key",
    "kind",
    "line",
    "lyric",
    "measure",
    "measure-repeat",
    "measure-style",
    "metronome",
    "mf",
    "midi-channel",
    "midi-instrument",
    "midi-program",
    "midi-unpitched",
    "mode",
    "mordent",
    "movement-title",
    "mp",
    "multiple-rest",
    "n",
    "non-arpeggiate",
    "normal-notes",
    "notations",
    "note",
    "notehead",
    "numeral",
    "numeral-alter",
    "numeral-fifths",
    "numeral-key",
    "numeral-mode",
    "numeral-root",
    "octave",
    "octave-change",
    "octave-shift",
    "offset",
    "open-string",
    "ornaments",
    "other-direction",
    "other-dynamics",
    "other-technical",
    "p",
    "pan",
    "part",
    "part-abbreviation",
    "part-group",
    "part-list",
    "part-name",
    "part-symbol",
    "pedal",
    "pedal-alter",
    "pedal-step",
    "pedal-tuning",
    "per-minute",
    "pf",
    "pitch",
    "plop",
    "pp",
    "ppp",
    "pppp",
    "ppppp",
    "pppppp",
    "prefix",
    "print",
    "pull-off",
    "rehearsal",
    "repeat",
    "rest",
    "rf",
    "rfz",
    "rights",
    "root",
    "root-alter",
    "root-step",
    "scoop",
    "score-instrument",
    "score-part",
    "score-partwise",
    "segno",
    "sf",
    "sffz",
    "sfp",
    "sfpp",
    "sfz",
    "sfzp",
    "shake",
    "sign",
    "slash",
    "slide",
    "slur",
    "snap-pizzicato",
    "soft-accent",
    "sound",
    "sounding-pitch",
    "spiccato",
    "staccatissimo",
    "staccato",
    "staff",
    "staff-details",
    "staff-lines",
    "staff-tuning",
    "staves",
    "stem",
    "step",
    "stopped",
    "stress",
    "string",
    "strong-accent",
    "suffix",
    "syllabic",
    "symbol",
    "tap",
    "technical",
    "tenuto",
    "text",
    "tie",
    "tied",
    "time",
    "time-modification",
    "touching-pitch",
    "transpose",
    "tremolo",
    "trill-mark",
    "tuning-alter",
    "tuning-octave",
    "tuning-step",
    "tuplet",
    "tuplet-actual",
    "tuplet-number",
    "turn",
    "type",
    "unpitched",
    "unstress",
    "up-bow",
    "voice",
    "volume",
    "wavy-line",
    "wedge",
    "words",
    "work",
    "work-number",
    "work-title",
];

/// Elements that only carry layout, fonts, or encoding metadata. They do not change the music,
/// so strict mode accepts them although the importer does not read them (sorted).
const PRESENTATION_ELEMENTS: &[&str] = &[
    "accidental-text",
    "appearance",
    "bottom-margin",
    "defaults",
    "display-text",
    "distance",
    "encoder",
    "encoding",
    "encoding-date",
    "encoding-description",
    "ensemble",
    "glyph",
    "group-abbreviation-display",
    "group-name-display",
    "instrument-sound",
    "left-divider",
    "left-margin",
    "line-width",
    "lyric-font",
    "lyric-language",
    "measure-distance",
    "measure-layout",
    "measure-numbering",
    "midi-bank",
    "midi-device",
    "midi-name",
    "millimeters",
    "miscellaneous",
    "miscellaneous-field",
    "music-font",
    "note-size",
    "other-appearance",
    "page-height",
    "page-layout",
    "page-margins",
    "page-width",
    "part-abbreviation-display",
    "part-name-display",
    "relation",
    "right-divider",
    "right-margin",
    "scaling",
    "software",
    "solo",
    "source",
    "staff-distance",
    "staff-layout",
    "staff-size",
    "supports",
    "system-distance",
    "system-dividers",
    "system-layout",
    "system-margins",
    "tenths",
    "top-margin",
    "top-system-distance",
    "virtual-instrument",
    "virtual-library",
    "virtual-name",
    "word-font",
];

/// Loss diagnostics about layout and appearance only (positions, fonts, colours, visibility,
/// pagination, credit formatting). Like the presentation elements, they do not change the music,
/// so strict mode does not reject them; [`crate::parse_musicxml_with_report`] still lists them.
const PRESENTATION_LOSS_CODES: &[&str] = &[
    "musicxml.credit-formatting-not-preserved",
    "musicxml.lyric-above-rendering-unsupported",
    "musicxml.unsupported-placement-attribute",
    "musicxml.unsupported-print-pagination-attribute",
    "musicxml.unsupported-render-attribute",
    "musicxml.unsupported-vendor-attribute",
];

/// Whether strict import accepts an element with this (local) name.
pub(crate) fn is_accepted_element(name: &str) -> bool {
    SUPPORTED_ELEMENTS.binary_search(&name).is_ok()
        || PRESENTATION_ELEMENTS.binary_search(&name).is_ok()
}

/// Maps byte offsets in a text to 1-based line and column (in characters).
pub(crate) struct LineIndex<'a> {
    text: &'a str,
    /// Found on the first lookup: a clean import never needs them.
    line_starts: std::cell::OnceCell<Vec<usize>>,
}

impl<'a> LineIndex<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self {
            text,
            line_starts: std::cell::OnceCell::new(),
        }
    }

    /// The 1-based (line, column) of a byte offset; offsets past the end map to the end.
    pub(crate) fn locate(&self, offset: u64) -> (u32, u32) {
        let mut offset = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        let line_starts = self.line_starts.get_or_init(|| {
            std::iter::once(0)
                // Lines of XML are short: a vectorised byte search beats a substring search.
                .chain(memchr::memchr_iter(b'\n', self.text.as_bytes()).map(|index| index + 1))
                .collect()
        });
        let line = line_starts.partition_point(|start| *start <= offset);
        let start = line_starts[line - 1];
        let column = self.text[start..offset].chars().count() + 1;
        (
            u32::try_from(line).unwrap_or(u32::MAX),
            u32::try_from(column).unwrap_or(u32::MAX),
        )
    }

    /// Give every diagnostic without a position the position of `offset`.
    pub(crate) fn stamp(&self, diagnostics: &mut [Diagnostic], offset: u64) {
        if diagnostics
            .iter()
            .all(|diagnostic| diagnostic.line.is_some())
        {
            return;
        }
        let (line, column) = self.locate(offset);
        for diagnostic in diagnostics.iter_mut().filter(|d| d.line.is_none()) {
            diagnostic.line = Some(line);
            diagnostic.column = Some(column);
        }
    }
}

/// Report each element that strict import does not accept and each enumerated or bounded value
/// outside its MusicXML value space. Descendants of a reported element are not reported again.
/// Malformed XML ends the scan with a `musicxml.malformed-xml` error.
pub(crate) fn scan_diagnostics(xml: &str) -> Vec<Diagnostic> {
    let mut reader = quick_xml::reader::Reader::from_str(xml);
    let lines = LineIndex::new(xml);
    let mut path: Vec<String> = Vec::new();
    // Depth of the reported element whose subtree is being skipped.
    let mut skipping: Option<usize> = None;
    let mut element_count = 0usize;
    let mut diagnostics = Vec::new();
    loop {
        let offset = reader.buffer_position();
        let (event, is_start) = match reader.read_event() {
            Ok(quick_xml::events::Event::Start(event)) => (event, true),
            Ok(quick_xml::events::Event::Empty(event)) => (event, false),
            Ok(quick_xml::events::Event::End(_)) => {
                path.pop();
                if skipping.is_some_and(|depth| path.len() < depth) {
                    skipping = None;
                }
                continue;
            }
            Ok(quick_xml::events::Event::Text(text)) => {
                let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&text));
                if skipping.is_none()
                    && let Some(element) = path.last()
                    && !is_valid_value(element, value.trim())
                {
                    let mut diagnostic = Diagnostic::warning(
                        "musicxml.invalid-value",
                        format!("<{element}> value is outside the MusicXML value space"),
                    );
                    diagnostic.severity = DiagnosticSeverity::Error;
                    diagnostic.source_location = Some(format!("/{}", path.join("/")));
                    diagnostic.preserved_value = Some(value.trim().to_string());
                    let (line, column) = lines.locate(offset);
                    diagnostic.line = Some(line);
                    diagnostic.column = Some(column);
                    diagnostics.push(diagnostic);
                }
                continue;
            }
            Ok(quick_xml::events::Event::Eof) => break,
            Ok(_) => continue,
            Err(error) => {
                diagnostics.push(malformed_xml_diagnostic(
                    &error.to_string(),
                    &path,
                    lines.locate(reader.error_position()),
                ));
                break;
            }
        };
        element_count += 1;
        if element_count > super::parser::MAX_ELEMENTS || path.len() >= super::parser::MAX_DEPTH {
            // The importer rejects such documents with its own resource-limit error.
            break;
        }
        let name = event.local_name().as_ref().to_string();
        path.push(name.clone());
        if skipping.is_none() && !is_accepted_element(&name) {
            let mut diagnostic = Diagnostic::warning(
                "musicxml.unsupported-element",
                format!("acorde does not import <{name}>; its content would be dropped"),
            );
            diagnostic.severity = DiagnosticSeverity::Error;
            diagnostic.source_location = Some(format!("/{}", path.join("/")));
            diagnostic.preserved_value = Some(name);
            let (line, column) = lines.locate(offset);
            diagnostic.line = Some(line);
            diagnostic.column = Some(column);
            diagnostics.push(diagnostic);
            if is_start {
                skipping = Some(path.len());
            }
        }
        if !is_start {
            path.pop();
        }
    }
    diagnostics
}

/// Whether the text of an element with an enumerated or bounded value is valid MusicXML. The
/// lenient importer replaces such values with a default (a `<step>H</step>` reads as C), so
/// strict import checks them here. Other values are checked by the loss diagnostics.
fn is_valid_value(element: &str, value: &str) -> bool {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    match element {
        "step" | "display-step" | "root-step" | "bass-step" | "tuning-step" | "pedal-step" => {
            matches!(value, "A" | "B" | "C" | "D" | "E" | "F" | "G")
        }
        "octave" | "display-octave" | "tuning-octave" => {
            value.parse::<u8>().is_ok_and(|octave| octave <= 9)
        }
        "type" | "beat-unit" | "normal-type" => matches!(
            value,
            "1024th"
                | "512th"
                | "256th"
                | "128th"
                | "64th"
                | "32nd"
                | "16th"
                | "eighth"
                | "quarter"
                | "half"
                | "whole"
                | "breve"
                | "long"
                | "maxima"
        ),
        // Composite meters such as 3+2 are allowed.
        "beats" | "beat-type" => value.split('+').all(|part| digits(part.trim())),
        _ => true,
    }
}

/// An error diagnostic for XML that is not well-formed.
pub(crate) fn malformed_xml_diagnostic(
    message: &str,
    path: &[String],
    (line, column): (u32, u32),
) -> Diagnostic {
    let mut diagnostic = Diagnostic::warning("musicxml.malformed-xml", message.to_string());
    diagnostic.severity = DiagnosticSeverity::Error;
    diagnostic.source_location = Some(format!("/{}", path.join("/")));
    diagnostic.line = Some(line);
    diagnostic.column = Some(column);
    diagnostic
}

/// Fail when any diagnostic is a warning or an error about the music; informational notes and
/// presentation-only losses are let through.
pub(crate) fn reject(mut diagnostics: Vec<Diagnostic>) -> Result<(), Error> {
    diagnostics.retain(|diagnostic| {
        diagnostic.severity != DiagnosticSeverity::Info
            && !PRESENTATION_LOSS_CODES.contains(&diagnostic.code.as_str())
    });
    if diagnostics.is_empty() {
        return Ok(());
    }
    diagnostics.sort_by_key(|diagnostic| {
        (
            diagnostic.line.unwrap_or(u32::MAX),
            diagnostic.column.unwrap_or(u32::MAX),
        )
    });
    diagnostics.dedup();
    Err(Error::Strict(diagnostics))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::musicxml::{parse_musicxml, parse_musicxml_with_options, parse_mxl_with_options};

    fn score(body: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
{body}
    </measure>
  </part>
</score-partwise>"#
        )
    }

    const WHOLE_C: &str = "      <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note>";

    fn strict() -> MusicXmlParseOptions {
        MusicXmlParseOptions::new().with_strict(true)
    }

    fn rejected(xml: &str) -> Vec<Diagnostic> {
        match parse_musicxml_with_options(xml, &strict()) {
            Err(Error::Strict(problems)) => problems,
            other => panic!("expected a strict rejection, got {other:?}"),
        }
    }

    #[test]
    fn element_lists_are_sorted_for_binary_search() {
        assert!(SUPPORTED_ELEMENTS.is_sorted());
        assert!(PRESENTATION_ELEMENTS.is_sorted());
        assert!(
            SUPPORTED_ELEMENTS
                .iter()
                .all(|name| PRESENTATION_ELEMENTS.binary_search(name).is_err())
        );
    }

    #[test]
    fn default_options_keep_the_lenient_import() {
        let xml = score(&format!("{WHOLE_C}\n      <unknown-thing/>"));
        let pitches = |score: &acorde_core::Score| {
            score.parts[0].staves[0].measures[0].voices[0]
                .iter()
                .map(|note| note.pitches.clone())
                .collect::<Vec<_>>()
        };
        let lenient = parse_musicxml(&xml).unwrap();
        let with_options =
            parse_musicxml_with_options(&xml, &MusicXmlParseOptions::default()).unwrap();
        assert_eq!(pitches(&lenient), pitches(&with_options));
        assert_eq!(pitches(&lenient).len(), 1);
        assert!(!MusicXmlParseOptions::default().strict);
    }

    #[test]
    fn strict_accepts_a_supported_document_with_layout_only_content() {
        let xml = score(
            "      <print><system-layout><system-margins><left-margin>0</left-margin>\
<right-margin>0</right-margin></system-margins></system-layout></print>\n\
      <note default-x=\"12\" color=\"#000000\"><pitch><step>C</step><octave>4</octave></pitch>\
<duration>4</duration><type>whole</type></note>",
        )
        .replace(
            "<part-list>",
            "<defaults><scaling><millimeters>7</millimeters><tenths>40</tenths></scaling></defaults>\n  <part-list>",
        );
        let strict_score = parse_musicxml_with_options(&xml, &strict()).unwrap();
        assert_eq!(strict_score.parts.len(), 1);
    }

    #[test]
    fn strict_rejects_an_unknown_element_with_its_path_and_position() {
        let xml = score(&format!(
            "{WHOLE_C}\n      <mystery-mark><inner/></mystery-mark>"
        ));
        let problems = rejected(&xml);
        assert_eq!(
            problems.len(),
            1,
            "descendants are not reported again: {problems:?}"
        );
        let problem = &problems[0];
        assert_eq!(problem.code, "musicxml.unsupported-element");
        assert_eq!(problem.severity, DiagnosticSeverity::Error);
        assert_eq!(problem.preserved_value.as_deref(), Some("mystery-mark"));
        assert_eq!(
            problem.source_location.as_deref(),
            Some("/score-partwise/part/measure/mystery-mark")
        );
        assert_eq!((problem.line, problem.column), (Some(8), Some(7)));
        let message = Error::Strict(problems).to_string();
        assert!(message.contains("line 8, column 7"), "{message}");
        assert!(message.contains("mystery-mark"), "{message}");
    }

    #[test]
    fn strict_rejects_a_known_but_unimported_musicxml_element() {
        let xml = score(&format!(
            "{WHOLE_C}\n      <barline><bar-style>light-heavy</bar-style></barline>"
        ))
        .replace(
            "<octave>4</octave></pitch>",
            "<octave>4</octave></pitch><instrument-change/>",
        );
        // `instrument-change` is not read; `bar-style` is.
        let problems = rejected(&xml);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(
            problems[0].preserved_value.as_deref(),
            Some("instrument-change")
        );
    }

    #[test]
    fn strict_rejects_timewise_scores() {
        let xml = r#"<score-timewise version="4.0"><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><measure number="1"><part id="P1"/></measure></score-timewise>"#;
        let problems = rejected(xml);
        assert_eq!(
            problems[0].preserved_value.as_deref(),
            Some("score-timewise")
        );
        assert_eq!((problems[0].line, problems[0].column), (Some(1), Some(1)));
    }

    #[test]
    fn strict_rejects_malformed_values_that_the_lenient_import_replaces() {
        let xml = score(WHOLE_C).replace("<octave>4</octave>", "<octave>four</octave>");
        assert!(parse_musicxml(&xml).is_ok());
        let problems = rejected(&xml);
        assert!(
            problems
                .iter()
                .any(|problem| problem.line == Some(7) && problem.column.is_some()),
            "{problems:?}"
        );
    }

    #[test]
    fn strict_rejects_values_that_the_lenient_import_would_default() {
        for (from, to, element) in [
            ("<step>C</step>", "<step>H</step>", "step"),
            ("<octave>4</octave>", "<octave>12</octave>", "octave"),
            ("<type>whole</type>", "<type>semibreve</type>", "type"),
            ("<beats>4</beats>", "<beats>x</beats>", "beats"),
        ] {
            let xml = score(WHOLE_C).replace(from, to);
            let problems = rejected(&xml);
            assert!(
                problems
                    .iter()
                    .any(|problem| problem.code == "musicxml.invalid-value"
                        && problem
                            .source_location
                            .as_deref()
                            .is_some_and(|path| path.ends_with(element))
                        && problem.line.is_some()),
                "{to}: {problems:?}"
            );
        }
        assert!(is_valid_value("beats", "2+2"));
        assert!(!is_valid_value("beats", "2+"));
    }

    #[test]
    fn strict_rejects_lossy_constructs_reported_by_the_import_report() {
        let xml = score(WHOLE_C).replace("<type>whole</type>", "<type>maxima</type>");
        let problems = rejected(&xml);
        assert!(
            problems
                .iter()
                .any(|problem| problem.code == "musicxml.unsupported-note-type"),
            "{problems:?}"
        );
    }

    #[test]
    fn malformed_xml_reports_its_position_in_both_modes() {
        let xml = score(WHOLE_C).replace("</measure>", "</measur>");
        let lenient = parse_musicxml(&xml).unwrap_err().to_string();
        assert!(lenient.contains("(line 8, column 5)"), "{lenient}");
        let problems = rejected(&xml);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].code, "musicxml.malformed-xml");
        assert_eq!((problems[0].line, problems[0].column), (Some(8), Some(5)));
        assert_eq!(
            problems[0].source_location.as_deref(),
            Some("/score-partwise/part/measure")
        );
    }

    #[test]
    fn import_report_diagnostics_carry_positions() {
        let xml = score(WHOLE_C).replace("<type>whole</type>", "<type>maxima</type>");
        let report = crate::parse_musicxml_with_report(&xml).unwrap();
        let maxima = report
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == "musicxml.unsupported-note-type")
            .unwrap();
        assert_eq!(maxima.line, Some(7));
        let json = serde_json::to_value(maxima).unwrap();
        assert_eq!(json["line"], 7);
        assert!(json["column"].is_u64());
    }

    #[test]
    fn mxl_strict_import_checks_the_inner_score() {
        let data = include_bytes!("../../../../tests/fixtures/openscore_gossec_quartet_rh189.mxl");
        assert!(parse_mxl_with_options(data, &MusicXmlParseOptions::default()).is_ok());
        let Err(Error::Strict(problems)) = parse_mxl_with_options(data, &strict()) else {
            panic!("the quartet uses <open>, which acorde does not import");
        };
        assert!(problems.iter().all(|problem| problem.line.is_some()));
    }

    #[test]
    fn strict_keeps_the_importer_resource_limits() {
        let deep = format!(
            "<score-partwise>{}{}</score-partwise>",
            "<work>".repeat(80),
            "</work>".repeat(80)
        );
        assert!(matches!(
            parse_musicxml_with_options(&deep, &strict()),
            Err(Error::Xml(message)) if message.contains("nesting too deep")
        ));
    }

    #[test]
    fn line_index_counts_characters_not_bytes() {
        let text = "ab\nçé<x/>\n";
        let index = LineIndex::new(text);
        assert_eq!(index.locate(0), (1, 1));
        assert_eq!(index.locate(3), (2, 1));
        let offset = text.find('<').unwrap() as u64;
        assert_eq!(index.locate(offset), (2, 3));
        // Inside a multi-byte character and past the end clamp to a valid position.
        assert_eq!(index.locate(4), (2, 1));
        assert_eq!(index.locate(10_000), (3, 1));
    }
}

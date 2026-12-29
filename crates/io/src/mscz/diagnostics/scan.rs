use super::*;
use quick_xml::events::{BytesEnd, BytesStart, BytesText};

/// What one pass over the document remembers between events.
#[derive(Default)]
struct Scan {
    path: Vec<String>,
    main_score_seen: bool,
    in_note_tie_spanner: bool,
    ignored_score_depth: Option<usize>,
    diagnostics: Vec<Diagnostic>,
    harmony_context: Option<(String, bool, bool, bool)>,
    /// Layout-only children of the harmony in `harmony_context`, such as a hand-moved offset.
    harmony_layout: Vec<String>,
    /// The style of the frame text being read.
    frame_text_style: String,
    frames_seen: usize,
    harmony_function_path: Option<Vec<String>>,
    harmony_function_text: String,
    figured_bass_context: Option<(String, Option<String>, bool)>,
    declared_staff_paths: HashMap<String, String>,
    referenced_staff_ids: HashSet<String>,
    declared_staff_order: Vec<String>,
    anonymous_part_staff_count: usize,
}

/// Elements and values of the document that the import cannot keep.
pub(super) fn scan_losses(xml: &str) -> Vec<Diagnostic> {
    let mut reader = Reader::from_str(xml);
    let mut scan = Scan::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => scan.on_start(&event),
            Ok(Event::Text(event))
                if scan.ignored_score_depth.is_none() && scan.harmony_function_path.is_some() =>
            {
                scan.harmony_function_text.push_str(event.as_ref());
            }
            Ok(Event::Empty(event)) => scan.on_empty(&event),
            Ok(Event::End(event)) => scan.on_end(&event),
            Ok(Event::Text(event)) => scan.on_text(&event),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    scan.finish()
}

impl Scan {
    fn on_start(&mut self, event: &BytesStart<'_>) {
        let name = local_name_str(event.local_name().as_ref());
        self.path.push(name.clone());
        if name == "Score" && self.ignored_score_depth.is_none() {
            if self.main_score_seen {
                self.ignored_score_depth = Some(self.path.len());
                let mut diagnostic = Diagnostic::warning(
                    "mscx.unimported-excerpt",
                    "nested MuseScore excerpt is omitted from the main score",
                );
                diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
                self.diagnostics.push(diagnostic);
            } else {
                self.main_score_seen = true;
            }
        }
        if self.ignored_score_depth.is_some() {
            return;
        }
        if name == "Spanner" && self.path.iter().any(|element| element == "Note") {
            self.in_note_tie_spanner = attr_str(event, "type").as_deref() == Some("Tie");
        }
        if matches!(name.as_str(), "Harmony" | "harmonyInfo") {
            push_harmony_attribute_diagnostics(&mut self.diagnostics, &self.path, event, &name);
        }
        if name == "Staff" {
            let location = format!("/{}", self.path.join("/"));
            if self.path.iter().any(|element| element == "Part") {
                if let Some(id) = attr_str(event, "id") {
                    self.referenced_staff_ids.insert(id);
                } else {
                    self.anonymous_part_staff_count += 1;
                }
            } else {
                if let Some(id) = attr_str(event, "id") {
                    self.declared_staff_order.push(id.clone());
                    self.declared_staff_paths.insert(id, location);
                }
            }
        }
        if name == "VBox" && !self.path.iter().any(|element| element == "Measure") {
            self.frames_seen += 1;
        }
        if name == "Text" {
            self.frame_text_style.clear();
        }
        if name == "Harmony" {
            self.harmony_context = Some((format!("/{}", self.path.join("/")), false, false, false));
            self.harmony_layout.clear();
        } else if self.harmony_context.is_some() && is_harmony_layout(&name) {
            self.harmony_layout.push(name.clone());
        } else if let Some((_, has_name, has_root, has_unsupported_child)) =
            self.harmony_context.as_mut()
        {
            if name == "name" {
                *has_name = true;
            } else if name == "root" {
                *has_root = true;
            } else if !matches!(
                name.as_str(),
                "harmonyInfo" | "eid" | "base" | "bass" | "placement" | "function"
            ) {
                *has_unsupported_child = true;
            }
            if name == "function" {
                self.harmony_function_path = Some(self.path.clone());
                self.harmony_function_text.clear();
            }
        }
        if name == "FiguredBass" {
            self.figured_bass_context = Some((format!("/{}", self.path.join("/")), None, false));
        } else if let Some((_, unsupported, _)) = self.figured_bass_context.as_mut()
            && !matches!(
                name.as_str(),
                "FiguredBassItem" | "digit" | "prefix" | "suffix" | "continuationLine"
            )
        {
            *unsupported = Some(name.clone());
        }
        if name == "channelSwitch" && self.path.iter().any(|element| element == "StaffText") {
            let mut diagnostic = Diagnostic::warning(
                "mscx.unsupported-channel-switch",
                "MuseScore voice channel switch is preserved; some export and routing cases are not yet supported",
            );
            diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
            diagnostic.preserved_value = Some(format!(
                "voice={},name={}",
                attr_str(event, "voice").unwrap_or_else(|| "0".into()),
                attr_str(event, "name").unwrap_or_default()
            ));
            self.diagnostics.push(diagnostic);
        }
    }

    fn on_empty(&mut self, event: &BytesStart<'_>) {
        if self.ignored_score_depth.is_some() {
            return;
        }
        let name = local_name_str(event.local_name().as_ref());
        let mut element_path = self.path.clone();
        element_path.push(name.clone());
        if matches!(name.as_str(), "Harmony" | "harmonyInfo") {
            push_harmony_attribute_diagnostics(&mut self.diagnostics, &element_path, event, &name);
        }
        if name == "Staff" {
            let location = format!("/{}", element_path.join("/"));
            if self.path.iter().any(|element| element == "Part") {
                if let Some(id) = attr_str(event, "id") {
                    self.referenced_staff_ids.insert(id);
                } else {
                    self.anonymous_part_staff_count += 1;
                }
            } else {
                if let Some(id) = attr_str(event, "id") {
                    self.declared_staff_order.push(id.clone());
                    self.declared_staff_paths.insert(id, location);
                }
            }
        }
        if name == "Harmony" {
            let mut diagnostic = Diagnostic::warning(
                "mscx.unsupported-element.Harmony",
                "MSCX Harmony has no canonical display label",
            );
            let mut element_path = self.path.clone();
            element_path.push(name.clone());
            diagnostic.source_location = Some(format!("/{}", element_path.join("/")));
            self.diagnostics.push(diagnostic);
        } else if name == "function" && self.harmony_context.is_some() {
            let mut diagnostic = Diagnostic::warning(
                "mscx.invalid-harmony-function",
                "MSCX harmony function has no canonical token value",
            );
            diagnostic.source_location = Some(format!("/{}", element_path.join("/")));
            self.diagnostics.push(diagnostic);
        } else if self.harmony_context.is_some() && is_harmony_layout(&name) {
            self.harmony_layout.push(name.clone());
        } else if let Some((_, _, _, has_unsupported_child)) = self.harmony_context.as_mut() {
            *has_unsupported_child = true;
        }
        if name == "channelSwitch" && self.path.iter().any(|element| element == "StaffText") {
            let mut diagnostic = Diagnostic::warning(
                "mscx.unsupported-channel-switch",
                "MuseScore voice channel switch is preserved; some export and routing cases are not yet supported",
            );
            diagnostic.source_location = Some(format!("/{}/channelSwitch", self.path.join("/")));
            diagnostic.preserved_value = Some(format!(
                "voice={},name={}",
                attr_str(event, "voice").unwrap_or_else(|| "0".into()),
                attr_str(event, "name").unwrap_or_default()
            ));
            self.diagnostics.push(diagnostic);
        }
    }

    fn on_end(&mut self, event: &BytesEnd<'_>) {
        if let Some(ignored_depth) = self.ignored_score_depth {
            if self.path.len() == ignored_depth {
                self.ignored_score_depth = None;
            }
            self.path.pop();
            return;
        }
        let name = local_name_str(event.local_name().as_ref());
        if name == "Spanner" {
            self.in_note_tie_spanner = false;
        }
        if name == "Harmony"
            && let Some((harmony_path, has_name, has_root, has_unsupported_child)) =
                self.harmony_context.take()
        {
            if !self.harmony_layout.is_empty() {
                let mut diagnostic =
                    Diagnostic::info("mscx.harmony-position", self.harmony_layout.join(","));
                diagnostic.source_location = Some(harmony_path.clone());
                self.diagnostics.push(diagnostic);
            }
            if (!has_name && !has_root) || has_unsupported_child {
                let mut diagnostic = Diagnostic::warning(
                    "mscx.unsupported-element.Harmony",
                    "MSCX structured Harmony is outside acorde's display-label subset",
                );
                diagnostic.source_location = Some(harmony_path);
                self.diagnostics.push(diagnostic);
            }
        }
        if name == "Text" && self.path.iter().any(|element| element == "VBox") {
            let role = matches!(
                self.frame_text_style.to_ascii_lowercase().as_str(),
                "title" | "subtitle" | "composer" | "poet" | "lyricist"
            );
            if !role || self.frames_seen > 1 {
                let mut diagnostic =
                    Diagnostic::info("mscx.unplaced-frame-text", self.frame_text_style.clone());
                diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
                self.diagnostics.push(diagnostic);
            }
        }
        if name == "function" {
            if self.harmony_function_path.take().is_some()
                && self.harmony_function_text.trim().is_empty()
            {
                let mut diagnostic = Diagnostic::warning(
                    "mscx.invalid-harmony-function",
                    "MSCX harmony function has no canonical token value",
                );
                diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
                self.diagnostics.push(diagnostic);
            }
            self.harmony_function_text.clear();
        }
        if name == "FiguredBass"
            && let Some((figure_path, unsupported, has_digit)) = self.figured_bass_context.take()
            && (unsupported.is_some() || !has_digit)
        {
            let detail = unsupported.map_or_else(
                || "contains no supported digit".to_string(),
                |field| format!("contains unsupported child '{field}'"),
            );
            let mut diagnostic = Diagnostic::warning(
                "mscx.unsupported-figured-bass-property",
                format!("MSCX FiguredBass {detail}"),
            );
            diagnostic.source_location = Some(figure_path);
            self.diagnostics.push(diagnostic);
        } else if name == "digit"
            && let Some((_, _, has_digit)) = self.figured_bass_context.as_mut()
        {
            *has_digit = true;
        }
        self.path.pop();
    }

    fn on_text(&mut self, event: &BytesText<'_>) {
        if self.ignored_score_depth.is_some() {
            return;
        }
        let field = self.path.last().cloned();
        let field = field.as_deref();
        let event_bytes: &str = event.as_ref();
        let value = event_bytes.trim().to_string();
        if field == Some("style") && self.path.iter().rev().nth(1).is_some_and(|p| p == "Text") {
            self.frame_text_style.clone_from(&value);
        }
        self.check_numbers(field, &value);
        self.check_notation_values(event, field, value);
        self.check_spanner_locations(event, field);
        self.check_harmony_and_figures(event, field);
    }

    fn check_numbers(&mut self, field: Option<&str>, value: &str) {
        if field == Some("fractions")
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("location")
            && self.path.iter().rev().nth(2).map(String::as_str) == Some("voice")
            && value
                .split_once('/')
                .and_then(|(n, _)| n.trim().parse::<i64>().ok())
                .is_some_and(|n| n < 0)
        {
            push_invalid_numeric_diagnostic(
                &mut self.diagnostics,
                "mscx.unsupported-voice-location",
                "The timing of a backward voice-level location is not preserved for non-note directions",
                &self.path,
                value.to_string(),
            );
        }
        if field == Some("accidental")
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("KeySig")
            && value.parse::<i8>().is_err()
        {
            push_invalid_numeric_diagnostic(
                &mut self.diagnostics,
                "mscx.invalid-key-signature",
                "MSCX KeySig accidental must be an integer",
                &self.path,
                value.to_string(),
            );
        }
        if matches!(field, Some("sigN") | Some("sigD"))
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("TimeSig")
            && value.parse::<u8>().is_err()
        {
            push_invalid_numeric_diagnostic(
                &mut self.diagnostics,
                "mscx.invalid-time-signature",
                "MSCX TimeSig value must be an integer",
                &self.path,
                value.to_string(),
            );
        }
        if field == Some("tempo")
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("Tempo")
            && !value
                .parse::<f64>()
                .is_ok_and(|qps| qps.is_finite() && qps > 0.0 && qps * 60.0 <= u16::MAX as f64)
        {
            push_invalid_numeric_diagnostic(
                &mut self.diagnostics,
                "mscx.invalid-tempo",
                "MSCX tempo must be a finite positive quarter-notes-per-second value within the canonical BPM range",
                &self.path,
                value.to_string(),
            );
        }
        if field == Some("pitch")
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("Note")
            && !value
                .parse::<i32>()
                .is_ok_and(|midi| (0..=127).contains(&midi))
        {
            push_invalid_numeric_diagnostic(
                &mut self.diagnostics,
                "mscx.invalid-pitch",
                "MSCX Note pitch must be an integer MIDI value in the range 0..=127",
                &self.path,
                value.to_string(),
            );
        }
        if field == Some("tpc")
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("Note")
            && value.parse::<i32>().is_err()
        {
            push_invalid_numeric_diagnostic(
                &mut self.diagnostics,
                "mscx.invalid-tpc",
                "MSCX Note tpc must be an integer",
                &self.path,
                value.to_string(),
            );
        }
    }

    fn check_notation_values(&mut self, event: &BytesText<'_>, field: Option<&str>, value: String) {
        if field == Some("subtype")
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("Ornament")
            && mscx_articulation(&value).is_none()
        {
            let mut diagnostic = Diagnostic::warning(
                "mscx.unsupported-ornament-subtype",
                "MuseScore ornament subtype is not represented in the canonical score",
            );
            diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
            diagnostic.preserved_value = Some(value.clone());
            self.diagnostics.push(diagnostic);
        }
        if field == Some("head")
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("Note")
            && !matches!(
                value.to_ascii_lowercase().as_str(),
                "normal" | "diamond" | "x" | "slash" | "cross" | "plus" | "triangle"
            )
        {
            let mut diagnostic = Diagnostic::warning(
                "mscx.unsupported-notehead",
                "MSCX notehead shape is outside acorde's canonical subset",
            );
            diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
            diagnostic.preserved_value =
                Some(std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event)).into());
            self.diagnostics.push(diagnostic);
        }
        if field == Some("stemDirection")
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("Chord")
            && !matches!(value.to_ascii_lowercase().as_str(), "up" | "down" | "auto")
        {
            let mut diagnostic = Diagnostic::warning(
                "mscx.unsupported-stem-direction",
                "MSCX stem direction is outside acorde's canonical subset",
            );
            diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
            diagnostic.preserved_value =
                Some(std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event)).into());
            self.diagnostics.push(diagnostic);
        }
        if field == Some("BeamMode")
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("Chord")
            && !matches!(
                std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event))
                    .trim()
                    .to_ascii_lowercase()
                    .as_str(),
                "begin" | "continue" | "mid" | "end" | "no"
            )
        {
            let mut diagnostic = Diagnostic::warning(
                "mscx.unsupported-beam-mode",
                "MSCX beam mode is outside acorde's canonical subset",
            );
            diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
            diagnostic.preserved_value =
                Some(std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event)).into());
            self.diagnostics.push(diagnostic);
        }
        if field == Some("midiChannel")
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("Channel")
            && value.parse::<u8>().map_or(true, |channel| channel > 15)
        {
            let mut diagnostic = Diagnostic::warning(
                "mscx.invalid-midi-channel",
                "MSCX MIDI channel must be an integer in the range 0..=15",
            );
            diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
            diagnostic.preserved_value = Some(value);
            self.diagnostics.push(diagnostic);
        }
    }

    fn check_spanner_locations(&mut self, event: &BytesText<'_>, field: Option<&str>) {
        if matches!(field, Some("measures" | "staves" | "voices"))
            && self.in_note_tie_spanner
            && self.path.iter().any(|element| element == "Note")
            && self.path.iter().any(|element| element == "Spanner")
            && self.path.iter().any(|element| element == "prev")
            && self.path.iter().any(|element| element == "location")
        {
            let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
            if value.trim().parse::<i32>().is_err() {
                let mut diagnostic = Diagnostic::warning(
                    "mscx.invalid-tie-source-location",
                    "MSCX tie source contains an invalid numeric offset and cannot be matched",
                );
                diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
                diagnostic.preserved_value = Some(value.trim().to_string());
                self.diagnostics.push(diagnostic);
            }
        }
        if field == Some("fractions")
            && self.in_note_tie_spanner
            && self.path.iter().any(|element| element == "Note")
            && self.path.iter().any(|element| element == "Spanner")
            && self.path.iter().any(|element| element == "prev")
            && self.path.iter().any(|element| element == "location")
        {
            let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
            let valid = value
                .trim()
                .split_once('/')
                .is_some_and(|(numerator, denominator)| {
                    numerator.parse::<i32>().is_ok()
                        && denominator.parse::<u32>().is_ok_and(|d| d != 0)
                });
            if !valid {
                let mut diagnostic = Diagnostic::warning(
                    "mscx.invalid-tie-source-location",
                    "MSCX tie source contains an invalid fractional offset and cannot be matched",
                );
                diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
                diagnostic.preserved_value = Some(value.trim().to_string());
                self.diagnostics.push(diagnostic);
            }
        }
        if field == Some("measures")
            && self.path.iter().any(|element| element == "Note")
            && self.path.iter().any(|element| element == "Spanner")
            && self.path.iter().any(|element| element == "location")
        {
            let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
            if value
                .trim()
                .parse::<i32>()
                .is_ok_and(|offset| !(-1..=1).contains(&offset))
            {
                let mut diagnostic = Diagnostic::warning(
                    "mscx.unsupported-nonadjacent-note-spanner-location",
                    "Some MSCX nonadjacent note-spanner endpoints or their navigation semantics may not be fully retained",
                );
                diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
                diagnostic.preserved_value = Some(value.trim().to_string());
                self.diagnostics.push(diagnostic);
            }
        }
        if field == Some("partialSpannerDirection")
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("PartialTie")
        {
            let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
            if !value.trim().is_empty() && value.trim() != "incoming" {
                let mut diagnostic = Diagnostic::warning(
                    "mscx.unsupported-partial-tie-direction",
                    "MSCX outgoing or unknown partial-tie directions are not preserved",
                );
                diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
                diagnostic.preserved_value = Some(value.trim().to_string());
                self.diagnostics.push(diagnostic);
            }
        }
        if field == Some("subtype")
            && self.path.iter().rev().nth(1).map(String::as_str) == Some("Accidental")
        {
            let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
            if !matches!(
                value.trim(),
                "0" | "1"
                    | "none"
                    | "natural"
                    | "accidentalNatural"
                    | "sharp"
                    | "accidentalSharp"
                    | "flat"
                    | "accidentalFlat"
                    | "double-sharp"
                    | "doubleSharp"
                    | "accidentalDoubleSharp"
                    | "double-flat"
                    | "doubleFlat"
                    | "accidentalDoubleFlat"
                    | "quarter-sharp"
                    | "quartersharp"
                    | "qs"
                    | "quarter-flat"
                    | "quarterflat"
                    | "qf"
            ) {
                let mut diagnostic = Diagnostic::warning(
                    "mscx.unsupported-accidental-subtype",
                    "MSCX accidental subtype is outside acorde's supported microtonal subset",
                );
                diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
                diagnostic.preserved_value = Some(value.trim().to_string());
                self.diagnostics.push(diagnostic);
            }
        }
    }

    fn check_harmony_and_figures(&mut self, event: &BytesText<'_>, field: Option<&str>) {
        let event_bytes: &str = event.as_ref();
        if matches!(field, Some("root") | Some("base") | Some("bass"))
            && self.path.iter().any(|element| element == "Harmony")
        {
            let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
            let valid = value
                .trim()
                .parse::<i32>()
                .ok()
                .is_some_and(|number| (MIN_HARMONY_TPC..=MAX_HARMONY_TPC).contains(&number));
            if !valid {
                let mut diagnostic = Diagnostic::warning(
                    "mscx.invalid-harmony-tpc",
                    format!("MSCX Harmony {field:?} is outside the bounded TPC range"),
                );
                diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
                diagnostic.preserved_value = Some(value.trim().to_string());
                self.diagnostics.push(diagnostic);
            }
        }
        if field == Some("digit")
            && !event_bytes.is_empty()
            && let Some((_, _, has_digit)) = self.figured_bass_context.as_mut()
        {
            *has_digit = true;
        }
        if self.path.iter().any(|element| element == "FiguredBassItem")
            && matches!(field, Some("digit"))
            && !event_bytes.is_empty()
        {
            let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
            if !value
                .trim()
                .parse::<u8>()
                .is_ok_and(|digit| (1..=9).contains(&digit))
            {
                let mut diagnostic = Diagnostic::warning(
                    "mscx.invalid-figured-bass-digit",
                    "MSCX FiguredBass digit is outside the supported 1..=9 range",
                );
                diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
                diagnostic.preserved_value = Some(value.trim().to_string());
                self.diagnostics.push(diagnostic);
            }
        }
        if self.path.iter().any(|element| element == "Note")
            && matches!(field, Some("string") | Some("fret"))
            && !event_bytes.is_empty()
        {
            let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
            let valid = match field {
                Some("string") => value.trim().parse::<u8>().is_ok_and(|string| string > 0),
                Some("fret") => value.trim().parse::<u8>().is_ok(),
                _ => true,
            };
            if !valid {
                let mut diagnostic = Diagnostic::warning(
                    "mscx.invalid-tablature-position",
                    format!("MSCX Note {field:?} is outside the supported tablature value range"),
                );
                diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
                diagnostic.preserved_value = Some(value.trim().to_string());
                self.diagnostics.push(diagnostic);
            }
        }
        if self.path.iter().any(|element| element == "FiguredBassItem")
            && matches!(field, Some("prefix") | Some("suffix"))
            && !event_bytes.is_empty()
        {
            let value = std::borrow::Cow::Borrowed(AsRef::<str>::as_ref(&event));
            if !value
                .trim()
                .parse::<u8>()
                .is_ok_and(|modifier| modifier <= 8)
            {
                let mut diagnostic = Diagnostic::warning(
                    "mscx.invalid-figured-bass-modifier",
                    "MSCX FiguredBass prefix/suffix modifier is outside the supported range",
                );
                diagnostic.source_location = Some(format!("/{}", self.path.join("/")));
                diagnostic.preserved_value = Some(value.trim().to_string());
                self.diagnostics.push(diagnostic);
            }
        }
    }

    /// Staves that no part refers to, known only once the whole document is read.
    fn finish(mut self) -> Vec<Diagnostic> {
        let anonymous_staff_ids: Vec<String> = self
            .declared_staff_order
            .into_iter()
            .filter(|id| !self.referenced_staff_ids.contains(id))
            .take(self.anonymous_part_staff_count)
            .collect();
        for id in anonymous_staff_ids {
            self.referenced_staff_ids.insert(id);
        }
        for (id, location) in self.declared_staff_paths {
            if !self.referenced_staff_ids.contains(&id) {
                let mut diagnostic = Diagnostic::warning(
                    "mscx.unreferenced-staff",
                    "MSCX Staff is not referenced by a Part and may not have canonical part ownership",
                );
                diagnostic.source_location = Some(location);
                diagnostic.preserved_value = Some(id);
                self.diagnostics.push(diagnostic);
            }
        }
        self.diagnostics
    }
}

/// `Harmony` children that only move or restyle the symbol.
fn is_harmony_layout(name: &str) -> bool {
    matches!(
        name,
        "offset" | "minDistance" | "autoplace" | "align" | "size" | "color"
    )
}

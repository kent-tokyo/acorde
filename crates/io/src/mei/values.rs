use super::*;

pub(super) fn attr(e: &BytesStart<'_>, key: &str) -> Option<String> {
    // Only the first match is used, so checking for duplicate names would be wasted.
    e.attributes()
        .with_checks(false)
        .filter_map(|value| value.ok())
        .find(|value| value.key.as_ref() == key)
        .map(|value| value.value.into_owned())
}

/// MEI `@dur` for a note value: `long`, `breve`, or the denominator (`1`, `2`, …, `128`).
pub(super) fn mei_dur(duration: &Duration) -> String {
    match duration {
        Duration::Longa => "long".to_string(),
        Duration::Breve => "breve".to_string(),
        other => other.as_fraction().1.to_string(),
    }
}

pub(super) fn duration(value: Option<&str>) -> Option<Duration> {
    match value {
        Some("1") => Some(Duration::Whole),
        Some("2") => Some(Duration::Half),
        Some("4") => Some(Duration::Quarter),
        Some("8") => Some(Duration::Eighth),
        Some("16") => Some(Duration::Sixteenth),
        Some("32") => Some(Duration::ThirtySecond),
        Some("64") => Some(Duration::SixtyFourth),
        Some("128") => Some(Duration::HundredTwentyEighth),
        Some("long" | "maxima") => Some(Duration::Longa),
        Some("breve") => Some(Duration::Breve),
        // Values beyond the model's range take its nearest one (the bar keeps its notes; their
        // timing is approximate) instead of failing the whole file.
        Some("256" | "512" | "1024" | "2048") => Some(Duration::HundredTwentyEighth),
        _ => None,
    }
}

/// The note value and dots lasting `ticks` at `ppq` per quarter: exact, else the longest that
/// fits.
pub(super) fn mei_value_from_ppq(ticks: u64, ppq: u64) -> Option<(Duration, u8)> {
    if ticks == 0 || ppq == 0 {
        return None;
    }
    let mut best: Option<(Duration, u8, u64, u64)> = None;
    for value in [
        Duration::Longa,
        Duration::Breve,
        Duration::Whole,
        Duration::Half,
        Duration::Quarter,
        Duration::Eighth,
        Duration::Sixteenth,
        Duration::ThirtySecond,
        Duration::SixtyFourth,
        Duration::HundredTwentyEighth,
    ] {
        let (num, den) = value.as_fraction();
        for dots in 0u8..=3 {
            // length = ppq * 4 * num/den * (2^(dots+1)-1)/2^dots, compared cross-multiplied
            let length_num = ppq * 4 * u64::from(num) * ((2u64 << dots) - 1);
            let length_den = u64::from(den) << dots;
            match (ticks * length_den).cmp(&length_num) {
                std::cmp::Ordering::Equal => return Some((value, dots)),
                std::cmp::Ordering::Greater
                    if best.as_ref().is_none_or(|(_, _, best_num, best_den)| {
                        length_num * best_den > *best_num * length_den
                    }) =>
                {
                    best = Some((value.clone(), dots, length_num, length_den));
                }
                _ => {}
            }
        }
    }
    best.map(|(value, dots, _, _)| (value, dots))
}

pub(super) fn step(value: &str) -> Option<Step> {
    value.chars().next().and_then(Step::from_char)
}

pub(super) const UNSUPPORTED_ELEMENTS: &[&str] = &[
    "figuredBass",
    "pedal",
    "facsimile",
    "surface",
    "zone",
    "graphic",
];
pub(super) const UNSUPPORTED_ATTRIBUTES: &[(&str, &str, &str)] = &[
    ("harm", "tstamp.ges", "tstamp.ges"),
    ("harm", "tstamp.real", "tstamp.real"),
    ("harm", "rendgrid", "rendgrid"),
];
pub(super) const EDITORIAL_ATTRIBUTES: &[&str] = &["facs", "resp", "cert", "evidence"];

pub(super) fn parse_meter(count: Option<String>, unit: Option<String>) -> Option<TimeSignature> {
    let numerator = count?.parse::<u8>().ok()?;
    let denominator = unit?.parse::<u8>().ok()?;
    if numerator == 0 || denominator == 0 || !denominator.is_power_of_two() {
        return None;
    }
    Some(TimeSignature {
        numerator,
        denominator,
    })
}

pub(super) fn parse_key_signature(value: &str) -> Option<KeySignature> {
    if value == "C" || value == "0" {
        return Some(KeySignature::default());
    }
    let mode = value.chars().next_back()?;
    let fifths = value[..value.len() - mode.len_utf8()].parse::<i8>().ok()?;
    match mode {
        's' if (0..=7).contains(&fifths) => Some(KeySignature {
            fifths,
            mode: "major".to_string(),
        }),
        'f' if (0..=7).contains(&fifths) => Some(KeySignature {
            fifths: -fifths,
            mode: "major".to_string(),
        }),
        _ => None,
    }
}

pub(super) fn parse_mei_chord_member(event: &BytesStart<'_>) -> ChordDefinitionMember {
    let pitch = match (
        attr(event, "pname").and_then(|value| step(&value)),
        attr(event, "oct").and_then(|value| value.parse::<i8>().ok()),
    ) {
        (Some(step), Some(octave)) => {
            let (alter, microtone_cents) = match attr(event, "accid.ges")
                .or_else(|| attr(event, "accid"))
                .as_deref()
            {
                Some("s") => (1, 0),
                Some("f") => (-1, 0),
                Some("ss") => (2, 0),
                Some("ff") => (-2, 0),
                Some("qs") => (0, 50),
                Some("qf") => (0, -50),
                Some("1qs") => (0, 25),
                Some("3qs") => (0, 75),
                Some("1qf") => (0, -25),
                Some("3qf") => (0, -75),
                _ => (0, 0),
            };
            Some(Pitch::with_microtone(step, octave, alter, microtone_cents))
        }
        _ => None,
    };
    {
        let mut value = ChordDefinitionMember::default();
        value.id = attr(event, "xml:id").or_else(|| attr(event, "id"));
        value.pitch = pitch;
        value.tab_string = attr(event, "tab.string").and_then(|value| value.parse::<u8>().ok());
        value.tab_course = attr(event, "tab.course").and_then(|value| value.parse::<u8>().ok());
        value.tab_fret = attr(event, "tab.fret").and_then(|value| value.parse::<u16>().ok());
        value.fingering = attr(event, "tab.fing").and_then(|value| value.parse::<u8>().ok());
        value
    }
}

pub(super) fn parse_mei_figured_bass_figure(value: &str, extender: bool) -> FiguredBassFigure {
    let trimmed = value.trim();
    let (prefix, outer_suffix, body) = if trimmed.len() >= 2
        && ((trimmed.starts_with('(') && trimmed.ends_with(')'))
            || (trimmed.starts_with('[') && trimmed.ends_with(']')))
    {
        (
            Some(trimmed[..trimmed.chars().next().map(char::len_utf8).unwrap_or(0)].to_string()),
            Some(trimmed[trimmed.len() - 1..].to_string()),
            &trimmed[trimmed.chars().next().map(char::len_utf8).unwrap_or(0)..trimmed.len() - 1],
        )
    } else {
        (None, None, trimmed)
    };
    let (body, trailing_suffix) = if let Some(last) = body.chars().last()
        && matches!(last, '+' | '-' | '/' | '\\' | 'x' | '×')
    {
        (
            &body[..body.len() - last.len_utf8()],
            Some(last.to_string()),
        )
    } else {
        (body, None)
    };
    let (alter, remainder) = match body.strip_prefix('#').or_else(|| body.strip_prefix('♯')) {
        Some(rest) if rest.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty() => {
            (Some("1".to_string()), rest)
        }
        _ => match body.strip_prefix('b').or_else(|| body.strip_prefix('♭')) {
            Some(rest) if rest.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty() => {
                (Some("-1".to_string()), rest)
            }
            _ => match body.strip_prefix('♮') {
                Some(rest) if rest.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty() => {
                    (Some("0".to_string()), rest)
                }
                _ => (None, body),
            },
        },
    };
    let (number, prefix, suffix) = if outer_suffix.is_some() {
        (remainder, prefix, outer_suffix)
    } else if trailing_suffix.is_some() {
        (remainder, prefix, trailing_suffix)
    } else if let Some(rest) = remainder.strip_prefix('|') {
        (rest, Some("|".to_string()), None)
    } else if let Some(last) = remainder.chars().last()
        && matches!(last, '+' | '-' | '/' | '\\' | 'x' | '×')
    {
        (
            &remainder[..remainder.len() - last.len_utf8()],
            prefix,
            Some(last.to_string()),
        )
    } else {
        (remainder, prefix, None)
    };
    {
        let mut value = FiguredBassFigure::default();
        value.number = number.to_string();
        value.alter = alter;
        value.prefix = prefix;
        value.suffix = suffix;
        value.extender = extender;
        value
    }
}

pub(super) fn mei_figured_bass_display_text(figure: &FiguredBassFigure) -> String {
    let alter = match figure.alter.as_deref() {
        Some("1") => "#",
        Some("-1") => "b",
        Some("0") => "♮",
        Some(other) => other,
        None => "",
    };
    format!(
        "{}{}{}{}",
        figure.prefix.as_deref().unwrap_or_default(),
        alter,
        figure.number,
        figure.suffix.as_deref().unwrap_or_default()
    )
}

/// A clef from `shape`/`line` and the octave mark `dis`/`dis.place` (`8` `below` is a tenor
/// voice's treble clef). The same attributes carry a `clef.` prefix on `<staffDef>`.
pub(super) fn parse_clef(event: &BytesStart<'_>, prefix: &str) -> Option<Clef> {
    let get = |name: &str| attr(event, &format!("{prefix}{name}"));
    let shape = get("shape")?.to_ascii_uppercase();
    // MEI's percussion clef is `perc` (acorde once wrote `P`); it needs no line.
    if matches!(shape.as_str(), "PERC" | "P") {
        return Some(Clef::Percussion);
    }
    let line = get("line")?.parse::<u8>().ok()?;
    let octave_change = match (get("dis").as_deref(), get("dis.place").as_deref()) {
        (Some("8"), Some("below")) => -1,
        (Some("8"), Some("above")) => 1,
        _ => 0,
    };
    Clef::from_sign(&shape, Some(line), octave_change)
}

pub(super) fn parse_staff_group_symbol(value: Option<String>) -> PartGroupSymbol {
    match value
        .as_deref()
        .unwrap_or("bracket")
        .to_ascii_lowercase()
        .as_str()
    {
        "none" => PartGroupSymbol::None,
        "bracketsq" => PartGroupSymbol::Square,
        "brace" => PartGroupSymbol::Brace,
        "line" => PartGroupSymbol::Line,
        _ => PartGroupSymbol::Bracket,
    }
}

pub(super) fn parse_dynamic(value: &str) -> Option<Dynamic> {
    Dynamic::from_musicxml_str(&value.trim().to_ascii_lowercase())
}

pub(super) fn parse_articulation(value: &str) -> Option<Articulation> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "stacc" | "staccato" => Articulation::Staccato,
        "stacciss" => Articulation::Staccatissimo,
        "shake" => Articulation::Shake,
        "ten" | "tenuto" => Articulation::Tenuto,
        "acc" | "accent" => Articulation::Accent,
        "marc" | "marcato" => Articulation::Marcato,
        "fermata" => Articulation::Fermata,
        "trill" | "trill-mark" => Articulation::Trill,
        "breath" => Articulation::BreathMark,
        "caesura" => Articulation::Caesura,
        "upbow" => Articulation::UpBow,
        "dnbow" => Articulation::DownBow,
        "harm" => Articulation::Harmonic,
        "open" => Articulation::OpenString,
        "stop" => Articulation::Stopped,
        "snap" => Articulation::SnapPizzicato,
        "tap" => Articulation::Tap,
        "scoop" => Articulation::Scoop,
        "plop" => Articulation::Plop,
        "doit" => Articulation::Doit,
        "fall" | "longfall" => Articulation::Falloff,
        _ => return None,
    })
}

pub(super) fn parse_ornament(value: &str) -> Option<Articulation> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "trill" | "trill-mark" => Articulation::Trill,
        "mordent" => Articulation::Mordent,
        "inverted-mordent" | "invmordent" => Articulation::InvertedMordent,
        "turn" => Articulation::Turn,
        "inverted-turn" | "invturn" => Articulation::InvertedTurn,
        "shake" => Articulation::Shake,
        _ => return None,
    })
}

pub(super) fn parse_grace(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "acc" | "unacc" | "unknown" => Some(true),
        _ => None,
    }
}

pub(super) fn navigation_mark(value: &str) -> Option<&'static str> {
    match value
        .trim()
        .to_ascii_lowercase()
        .replace(['.', ' '], "")
        .as_str()
    {
        "segno" => Some("Segno"),
        "coda" => Some("Coda"),
        "fine" => Some("Fine"),
        "dacapo" | "dc" => Some("DaCapo"),
        "dacapoalfine" | "dcalfine" => Some("DaCapoAlFine"),
        "dacapoalcoda" | "dcalcoda" => Some("DaCapoAlCoda"),
        "dalsegno" | "ds" => Some("DalSegno"),
        "dalsegnoalfine" | "dsalfine" => Some("DalSegnoAlFine"),
        "dalsegnoalcoda" | "dsalcoda" => Some("DalSegnoAlCoda"),
        "tocoda" => Some("ToCoda"),
        _ => None,
    }
}

pub(super) fn navigation_text(value: &str) -> &str {
    match value {
        "Segno" => "Segno",
        "Coda" => "Coda",
        "Fine" => "Fine",
        "DaCapo" => "D.C.",
        "DaCapoAlFine" => "D.C. al Fine",
        "DaCapoAlCoda" => "D.C. al Coda",
        "DalSegno" => "D.S.",
        "DalSegnoAlFine" => "D.S. al Fine",
        "DalSegnoAlCoda" => "D.S. al Coda",
        "ToCoda" => "To Coda",
        _ => value,
    }
}

/// One MEI `data.BARRENDITION` value, as used by `measure@left` / `measure@right`.
pub(super) fn mei_barline_value(value: &str) -> Option<Barline> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "rptstart" => Barline::RepeatStart,
        "rptend" => Barline::RepeatEnd,
        "rptboth" => Barline::RepeatBoth,
        "dbl" => Barline::Double,
        "end" => Barline::Final,
        "invis" => Barline::Invisible,
        "dashed" => Barline::Dashed,
        "dotted" => Barline::Dotted,
        _ => return None,
    })
}

pub(super) fn parse_barline(value: &str) -> Option<(Option<Barline>, Option<Barline>)> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "rptstart" | "repeatstart" => (Some(Barline::RepeatStart), None),
        "rptend" | "repeatend" => (None, Some(Barline::RepeatEnd)),
        "rptboth" | "repeatboth" => (Some(Barline::RepeatBoth), Some(Barline::RepeatBoth)),
        "dbl" | "double" => (None, Some(Barline::Double)),
        "end" | "final" => (None, Some(Barline::Final)),
        "invis" | "invisible" => (None, Some(Barline::Invisible)),
        "dashed" => (None, Some(Barline::Dashed)),
        "dotted" => (None, Some(Barline::Dotted)),
        _ => return None,
    })
}

pub(super) fn parse_tuplet(event: &BytesStart<'_>) -> Option<TupletInfo> {
    let actual_notes = attr(event, "num")?.parse::<u8>().ok()?;
    let normal_notes = attr(event, "numbase")?.parse::<u8>().ok()?;
    if actual_notes == 0 || normal_notes == 0 {
        return None;
    }
    Some(TupletInfo {
        actual_notes,
        normal_notes,
    })
}

pub(super) fn parse_ottava(event: &BytesStart<'_>) -> Option<(String, String, OttavaKind)> {
    let start = attr(event, "startid")?;
    let end = attr(event, "endid")?;
    let size = attr(event, "dis")?.parse::<u8>().ok()?;
    let above = attr(event, "dis.place")?.eq_ignore_ascii_case("above");
    let kind = match (size, above) {
        (8, true) => OttavaKind::Va8,
        (8, false) => OttavaKind::Vb8,
        (15, true) => OttavaKind::Ma15,
        (15, false) => OttavaKind::Mb15,
        _ => return None,
    };
    Some((start, end, kind))
}

pub(super) fn parse_pedal(event: &BytesStart<'_>) -> Option<(String, String)> {
    if attr(event, "tstamp").is_some() || attr(event, "tstamp2").is_some() {
        return None;
    }
    if attr(event, "dir")?.eq_ignore_ascii_case("down") {
        Some((attr(event, "startid")?, attr(event, "endid")?))
    } else {
        None
    }
}

pub(super) fn parse_mei_timestamp(value: &str) -> Option<f64> {
    let timestamp = value.parse::<f64>().ok()?;
    timestamp
        .is_finite()
        .then_some(timestamp)
        .filter(|value| *value >= 1.0)
}

pub(super) fn parse_mei_timestamp2(value: &str) -> Option<(usize, f64)> {
    let (measure_offset, beat) = value.trim().split_once('m')?;
    let measure_offset = if measure_offset.is_empty() {
        0
    } else {
        measure_offset.parse::<usize>().ok()?
    };
    let beat = beat.strip_prefix('+')?.parse::<f64>().ok()?;
    beat.is_finite()
        .then_some((measure_offset, beat))
        .filter(|(_, beat)| *beat >= 1.0)
}

pub(super) fn collect_mei_note_ids(text: &str) -> HashSet<String> {
    let mut reader = Reader::from_str(text);
    let mut ids = HashSet::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) | Ok(Event::Empty(event))
                if matches!(event.name().as_ref(), "note" | "chord") =>
            {
                if let Some(id) = attr(&event, "xml:id") {
                    ids.insert(id.trim_start_matches('#').to_string());
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    ids
}

pub(super) fn collect_mei_chord_member_ids(text: &str) -> HashSet<String> {
    let mut reader = Reader::from_str(text);
    let mut ids = HashSet::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) | Ok(Event::Empty(event))
                if event.name().as_ref() == "chordMember" =>
            {
                if let Some(id) = attr(&event, "xml:id").or_else(|| attr(&event, "id")) {
                    ids.insert(id.trim_start_matches('#').to_string());
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    ids
}

pub(super) fn collect_mei_chord_definition_ids(text: &str) -> HashSet<String> {
    let mut reader = Reader::from_str(text);
    let mut ids = HashSet::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) | Ok(Event::Empty(event))
                if event.name().as_ref() == "chordDef" =>
            {
                if let Some(id) = attr(&event, "xml:id").or_else(|| attr(&event, "id")) {
                    ids.insert(id.trim_start_matches('#').to_string());
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    ids
}

pub(super) fn collect_mei_note_scopes(text: &str) -> HashMap<String, (usize, usize, usize)> {
    let mut reader = Reader::from_str(text);
    let mut scopes = HashMap::new();
    let mut measure_index = 0usize;
    let mut current_measure = None;
    let mut current_staff = 0usize;
    let mut current_layer = 0usize;
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) | Ok(Event::Empty(event)) => match event.name().as_ref() {
                "measure" => {
                    current_measure = Some(measure_index);
                    measure_index = measure_index.saturating_add(1);
                }
                "staff" => {
                    current_staff = attr(&event, "n")
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(1);
                }
                "layer" => {
                    current_layer = attr(&event, "n")
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(1);
                }
                "note" | "chord" => {
                    if let (Some(measure), Some(id)) = (current_measure, attr(&event, "xml:id")) {
                        scopes.insert(
                            id.trim_start_matches('#').to_string(),
                            (measure, current_staff, current_layer),
                        );
                    }
                }
                _ => {}
            },
            Ok(Event::End(event)) => match event.name().as_ref() {
                "layer" => current_layer = 0,
                "staff" => current_staff = 0,
                "measure" => current_measure = None,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    scopes
}

pub(super) fn pedal_has_supported_scope(
    event: &BytesStart<'_>,
    scopes: &HashMap<String, (usize, usize, usize)>,
) -> bool {
    let Some((start, end)) = parse_pedal(event) else {
        return false;
    };
    // Scopes are (measure, staff, layer): a pedal may run into later measures of the same
    // staff and layer.
    match (
        scopes.get(start.trim_start_matches('#')),
        scopes.get(end.trim_start_matches('#')),
    ) {
        (Some(start), Some(end)) => start.1 == end.1 && start.2 == end.2 && start.0 <= end.0,
        _ => false,
    }
}

pub(super) fn push_unresolved_barre_references(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    event: &BytesStart<'_>,
    member_ids: &HashSet<String>,
    truncated: &mut bool,
) {
    for attribute in ["startid", "endid"] {
        let Some(reference) = attr(event, attribute) else {
            continue;
        };
        if member_ids.contains(reference.trim_start_matches('#')) {
            continue;
        }
        if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
            let mut diagnostic = Diagnostic::warning(
                "mei.unresolved-reference.barre",
                "MEI barre reference does not resolve to a chordMember ID",
            );
            diagnostic.source_location = Some(format!("/{}/@{attribute}", path.join("/")));
            diagnostic.preserved_value = Some(reference);
            diagnostics.push(diagnostic);
        } else if !*truncated {
            push_truncation_diagnostic(diagnostics, path, truncated);
        }
    }
}

pub(super) fn push_unresolved_chord_reference(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    event: &BytesStart<'_>,
    definition_ids: &HashSet<String>,
    truncated: &mut bool,
) {
    let Some(reference) = attr(event, "chordref") else {
        return;
    };
    let Some(fragment) = reference.strip_prefix('#') else {
        return;
    };
    if definition_ids.contains(fragment) {
        return;
    }
    if diagnostics.len() < MAX_MEI_DIAGNOSTICS {
        let mut diagnostic = Diagnostic::warning(
            "mei.unresolved-reference.chordref",
            "MEI harm chordref fragment does not resolve to a chordDef ID",
        );
        diagnostic.source_location = Some(format!("/{}/@chordref", path.join("/")));
        diagnostic.preserved_value = Some(reference);
        diagnostics.push(diagnostic);
    } else if !*truncated {
        push_truncation_diagnostic(diagnostics, path, truncated);
    }
}

/// `@key.mode` names the mode a `@keysig` leaves open.
pub(super) fn with_mode(mut key: KeySignature, event: &BytesStart<'_>) -> KeySignature {
    if let Some(mode) = attr(event, "key.mode").or_else(|| attr(event, "mode")) {
        key.mode = mode;
    }
    key
}

/// MEI `@head.shape`; the value lists it shares with SMuFL names are not told apart here.
pub(super) fn mei_note_head(shape: &str) -> Option<acorde_core::NoteHead> {
    use acorde_core::NoteHead;
    match shape.trim() {
        "x" => Some(NoteHead::X),
        "+" => Some(NoteHead::Cross),
        "diamond" => Some(NoteHead::Diamond),
        "slash" => Some(NoteHead::Slash),
        "isotriangle" => Some(NoteHead::Triangle),
        _ => None,
    }
}

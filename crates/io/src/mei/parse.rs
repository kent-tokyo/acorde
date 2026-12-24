mod reader;
use super::*;
use reader::*;

pub(super) fn parse_mei_note_event(
    event: &BytesStart<'_>,
    context: MeiNoteContext<'_>,
) -> Result<(), Error> {
    let MeiNoteContext {
        score,
        current_staff,
        current_measure,
        current_layer,
        note_count,
        pending_dynamic,
        pending_lyric,
        pending_articulations,
        current_tuplet,
        note_ids,
        pitch_ids,
        chord,
        chord_started,
        ppq,
    } = context;
    if *note_count >= MAX_MEI_NOTES {
        return Err(Error::Xml("MEI document has too many notes".into()));
    }
    let Some(measure_index) = current_measure else {
        return Err(Error::Xml("MEI note is outside a measure".into()));
    };
    // `<space>` (invisible rest, as Verovio writes MusicXML forwards) keeps the timing as a rest.
    let is_rest = matches!(event.name().as_ref(), b"rest" | b"space");
    if chord_started && !is_rest {
        // A later chord member: extend the chord note created by the first member.
        let tuning = score.parts[0].staves[current_staff]
            .tablature
            .as_ref()
            .map(|tab| tab.tuning_midi.clone());
        let (pitch, tab) = parse_mei_tab_note(event, tuning.as_deref())?;
        let voice =
            &mut score.parts[0].staves[current_staff].measures[measure_index].voices[current_layer];
        let note_index = voice.len().saturating_sub(1);
        if let Some(note) = voice.last_mut() {
            note.is_unpitched |= mei_unpitched_position(event).is_some();
            let mut starts = note.pitch_tie_starts_or_uniform();
            let mut ends = note.pitch_tie_ends_or_uniform();
            note.pitches.push(pitch);
            if let Some(tab) = tab {
                note.tab_positions.push(tab);
            }
            // Each chord member keeps its own @tie (plus the chord's own, which covers all).
            let (mut start, mut end) = (false, false);
            for tie in [attr(event, b"tie"), chord.and_then(|c| attr(c, b"tie"))] {
                match tie.as_deref() {
                    Some("i") => start = true,
                    Some("t") => end = true,
                    Some("m") => (start, end) = (true, true),
                    _ => {}
                }
            }
            starts.push(start);
            ends.push(end);
            note.set_pitch_ties(&starts, &ends);
            if attr(event, b"enclose").is_some() {
                let member = note.pitches.len() - 1;
                note.set_parenthesized(member, true);
            }
            for articulation in attr(event, b"artic")
                .iter()
                .flat_map(|value| value.split_whitespace())
                .filter_map(parse_articulation)
            {
                push_articulation(note, articulation);
            }
            if let Some(id) = attr(event, b"xml:id").or_else(|| attr(event, b"id")) {
                note_ids.insert(
                    id.trim_start_matches('#').to_string(),
                    (current_staff, measure_index, current_layer, note_index),
                );
                pitch_ids.insert(
                    id.trim_start_matches('#').to_string(),
                    note.pitches.len() - 1,
                );
            }
        }
        return Ok(());
    }
    let inherited = |name: &[u8]| attr(event, name).or_else(|| chord.and_then(|c| attr(c, name)));
    // Without `@dur` (Verovio writes hidden playback notes of odd lengths that way), the value
    // comes from `@dur.ppq`: the exact one, or the longest that fits.
    let from_ppq = inherited(b"dur")
        .is_none()
        .then(|| {
            let ticks = inherited(b"dur.ppq")?.trim().parse::<u64>().ok()?;
            mei_value_from_ppq(ticks, u64::from(ppq?))
        })
        .flatten();
    let derived_from_ppq = from_ppq.is_some();
    let (dur, dots) = match from_ppq {
        Some(value) => value,
        None => (
            duration(inherited(b"dur").as_deref())
                .ok_or_else(|| Error::Xml("MEI note has unsupported duration".into()))?,
            inherited(b"dots")
                .and_then(|value| value.parse::<u8>().ok())
                .unwrap_or(0),
        ),
    };
    let grace_value = inherited(b"grace");
    let grace_slash =
        inherited(b"stem.mod").is_some_and(|value| value.to_ascii_lowercase().contains("slash"));
    if let Some(value) = grace_value.as_deref()
        && parse_grace(value).is_none()
    {
        return Err(Error::Xml(format!("unsupported MEI grace value '{value}'")));
    }
    let mut note = if is_rest {
        Note::rest(dur)
    } else {
        let tuning = score.parts[0].staves[current_staff]
            .tablature
            .as_ref()
            .map(|tab| tab.tuning_midi.clone());
        let (pitch, tab) = parse_mei_tab_note(event, tuning.as_deref())?;
        let mut note = Note::new(pitch, dur);
        if let Some(tab) = tab {
            // Tablature string doubles as the note's string number, as in MusicXML import.
            note.string_number = Some(tab.string);
            note.tab_position = Some(tab.clone());
            note.tab_positions.push(tab);
        }
        note.is_unpitched = mei_unpitched_position(event).is_some();
        if let Some(head) = attr(event, b"head.shape").and_then(|shape| mei_note_head(&shape)) {
            note.note_head = head;
        }
        note
    };
    note.dot_count = dots;
    if is_rest
        && let Some(step) = attr(event, b"ploc").and_then(|value| mei_step(&value))
        && let Some(octave) = attr(event, b"oloc").and_then(|value| value.parse().ok())
    {
        note.rest_display = Some(acorde_core::Pitch::new(step, octave));
    }
    if let Some(target) = inherited(b"staff")
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|number| (1..=MAX_MEI_STAVES).contains(number))
        .map(|number| number - 1)
        .filter(|target| *target != current_staff)
    {
        // Flat staff index for now; re-addressed part-locally when parts are split.
        note.cross_staff = Some(acorde_core::CrossStaff {
            target_staff: target,
            target_voice: None,
        });
    }
    if !is_rest {
        note.is_grace = grace_value
            .as_deref()
            .and_then(parse_grace)
            .unwrap_or(false);
        note.grace_slash = note.is_grace && grace_slash;
    }
    // `@enclose` (parentheses or brackets) around the notehead: a ghost note.
    if !is_rest && attr(event, b"enclose").is_some() {
        note.set_parenthesized(0, true);
    }
    // `<space>` is an invisible rest.
    note.hidden = event.name().as_ref() == b"space"
        || inherited(b"visible").is_some_and(|value| value.trim() == "false");
    note.dynamic = pending_dynamic.take();
    note.lyric = pending_lyric.take();
    note.articulations.append(pending_articulations);
    for value in [attr(event, b"artic"), chord.and_then(|c| attr(c, b"artic"))]
        .into_iter()
        .flatten()
    {
        for articulation in value.split_whitespace().filter_map(parse_articulation) {
            push_articulation(&mut note, articulation);
        }
    }
    // On a non-grace note, `@stem.mod="Nslash"` is a single-note tremolo.
    if !note.is_grace
        && let Some(slashes) = inherited(b"stem.mod").and_then(|value| {
            value
                .trim()
                .strip_suffix("slash")
                .and_then(|count| count.parse::<u8>().ok())
                .filter(|count| (1..=6).contains(count))
        })
    {
        push_articulation(&mut note, Articulation::Tremolo(slashes));
    }
    note.tuplet = (*current_tuplet).clone();
    if note.tuplet.is_none()
        && !note.is_grace
        && dots == 0
        && !derived_from_ppq
        && let (Some(ppq), Some(actual)) = (
            ppq,
            inherited(b"dur.ppq").and_then(|value| value.trim().parse::<u64>().ok()),
        )
    {
        // Encoders that drop <tuplet> (Verovio's MusicXML conversion) still give the sounding
        // length in @dur.ppq; a ratio to the written length recovers the tuplet.
        let (numerator, denominator) = note.duration.as_fraction();
        let dots = u32::from(dots.min(4));
        let nominal_scaled = u64::from(ppq) * 4 * u64::from(numerator) * ((1 << (dots + 1)) - 1);
        let nominal_divisor = u64::from(denominator.max(1)) * (1 << dots);
        let actual_scaled = actual * nominal_divisor;
        if actual_scaled != nominal_scaled && actual > 0 {
            let divisor = gcd(nominal_scaled, actual_scaled);
            let (actual_notes, normal_notes) = (nominal_scaled / divisor, actual_scaled / divisor);
            if (2..=32).contains(&actual_notes) && (1..=32).contains(&normal_notes) {
                note.tuplet = Some(TupletInfo {
                    actual_notes: actual_notes as u8,
                    normal_notes: normal_notes as u8,
                });
            }
        }
    }
    for tie in [attr(event, b"tie"), chord.and_then(|c| attr(c, b"tie"))] {
        match tie.as_deref() {
            Some("i") => note.tie_start = true,
            Some("t") => note.tie_end = true,
            Some("m") => {
                note.tie_start = true;
                note.tie_end = true;
            }
            _ => {}
        }
    }
    let note_index =
        score.parts[0].staves[current_staff].measures[measure_index].voices[current_layer].len();
    if chord.is_some()
        && let Some(id) = attr(event, b"xml:id").or_else(|| attr(event, b"id"))
    {
        pitch_ids.insert(id.trim_start_matches('#').to_string(), 0);
    }
    for id in [
        attr(event, b"xml:id").or_else(|| attr(event, b"id")),
        chord.and_then(|c| attr(c, b"xml:id").or_else(|| attr(c, b"id"))),
    ]
    .into_iter()
    .flatten()
    {
        note_ids.insert(
            id.trim_start_matches('#').to_string(),
            (current_staff, measure_index, current_layer, note_index),
        );
    }
    score.parts[0].staves[current_staff].measures[measure_index].voices[current_layer].push(note);
    *note_count += 1;
    Ok(())
}

/// Attach an in-note MEI `<verse n>` syllable: verse 1 is the primary lyric, 2..=32 are
/// additional verses kept in verse order. Out-of-range verse numbers fall back to verse 1 when
/// it is free.
pub(super) fn attach_mei_verse(note: &mut Note, verse: u8, lyric: acorde_core::Lyric) {
    if (2..=acorde_core::VerseLyric::MAX_VERSE).contains(&verse) {
        if !note
            .additional_lyrics
            .iter()
            .any(|entry| entry.verse == verse)
        {
            note.additional_lyrics
                .push(acorde_core::VerseLyric { verse, lyric });
            note.additional_lyrics.sort_by_key(|entry| entry.verse);
        }
    } else if note.lyric.is_none() {
        note.lyric = Some(lyric);
    }
}

pub fn parse_mei(text: &str) -> Result<Score, Error> {
    if text.trim().is_empty() {
        return Err(Error::Empty);
    }
    if text.len() > MAX_MEI_BYTES {
        return Err(Error::TooLarge(text.len()));
    }
    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text(false);
    let mut state = MeiReader::new();
    let mut buf = Vec::new();
    loop {
        let read = match reader.read_event_into(&mut buf) {
            // Entity and character references arrive as separate events; feed them to the
            // active text buffer like ordinary text so "&amp;" or "&#233;" are not dropped.
            Ok(Event::GeneralRef(reference)) => {
                let reference = format!("&{};", String::from_utf8_lossy(reference.as_ref()));
                let decoded = quick_xml::escape::unescape(&reference)
                    .map(|text| text.into_owned())
                    .unwrap_or_default();
                Ok(Event::Text(quick_xml::events::BytesText::from_escaped(
                    decoded,
                )))
            }
            other => other,
        };
        let is_empty_event = matches!(read, Ok(Event::Empty(_)));
        match read {
            Ok(Event::Start(event)) | Ok(Event::Empty(event)) => {
                state.on_element(event, is_empty_event)?
            }
            Ok(Event::DocType(_)) => {
                return Err(Error::Xml("DOCTYPE declarations are not allowed".into()));
            }
            Ok(Event::Text(event)) => state.on_text(event)?,
            Ok(Event::End(event)) => state.on_end(event)?,
            Ok(Event::Eof) => {
                if let Some(definition) = state.harm.current_chord_definition.take() {
                    state.score.chord_definitions.push(definition);
                }
                break;
            }
            Err(error) => return Err(Error::Xml(error.to_string())),
            _ => {}
        }
        buf.clear();
    }
    state.finish()
}

/// A `<staffDef>` key: in the opening scoreDef the first staff's key is the score's and another
/// staff's differing key applies from its first bar; in the section it applies to that staff
/// from its next bar.
pub(super) fn note_mei_staff_key(
    score_key: &mut KeySignature,
    pending: &mut HashMap<usize, KeySignature>,
    (staff_index, in_section): (usize, bool),
    key: KeySignature,
) {
    if in_section {
        pending.insert(staff_index, key);
    } else if staff_index == 0 {
        *score_key = key;
    } else if key != *score_key {
        pending.insert(staff_index, key);
    }
}

/// One `<staffGrp>` from the first MEI `<scoreDef>`, retained so part boundaries can be derived
/// after the streaming reader has built the flat staff list.
#[derive(Debug, Default)]
pub(super) struct MeiLayoutGroup {
    pub(super) label: Option<String>,
    /// `<instrDef>` MIDI channel and program declared directly in this group.
    pub(super) midi: Option<(u8, u8)>,
    pub(super) children: Vec<MeiLayoutNode>,
}

#[derive(Debug)]
pub(super) enum MeiLayoutNode {
    Staff {
        index: usize,
        label: Option<String>,
        midi: Option<(u8, u8)>,
    },
    Group(MeiLayoutGroup),
}

pub(super) struct MeiPartUnit {
    pub(super) name: Option<String>,
    pub(super) midi: Option<(u8, u8)>,
    pub(super) staves: Vec<usize>,
}

pub(super) fn mei_first_midi(group: &MeiLayoutGroup) -> Option<(u8, u8)> {
    group.midi.or_else(|| {
        group.children.iter().find_map(|child| match child {
            MeiLayoutNode::Staff { midi, .. } => *midi,
            MeiLayoutNode::Group(inner) => mei_first_midi(inner),
        })
    })
}

pub(super) fn parse_mei_instr_def(event: &BytesStart<'_>) -> Option<(u8, u8)> {
    let channel = attr(event, b"midi.channel").and_then(|value| value.parse::<u8>().ok());
    let program = attr(event, b"midi.instrnum").and_then(|value| value.parse::<u8>().ok());
    (channel.is_some() || program.is_some()).then(|| {
        (
            channel.filter(|value| *value < 16).unwrap_or(0),
            program.filter(|value| *value < 128).unwrap_or(0),
        )
    })
}

pub(super) fn mei_layout_staves(group: &MeiLayoutGroup, out: &mut Vec<usize>) {
    for child in &group.children {
        match child {
            MeiLayoutNode::Staff { index, .. } => out.push(*index),
            MeiLayoutNode::Group(inner) => mei_layout_staves(inner, out),
        }
    }
}

pub(super) fn mei_first_staff_label(group: &MeiLayoutGroup) -> Option<String> {
    group.children.iter().find_map(|child| match child {
        MeiLayoutNode::Staff { label, .. } => label.clone(),
        MeiLayoutNode::Group(inner) => inner.label.clone().or_else(|| mei_first_staff_label(inner)),
    })
}

/// Count children that name an instrument (a label or an `<instrDef>`), treating such a group as one unit without descending into it.
pub(super) fn mei_labelled_units(group: &MeiLayoutGroup) -> usize {
    group
        .children
        .iter()
        .map(|child| match child {
            MeiLayoutNode::Staff { label, midi, .. } => {
                usize::from(label.is_some() || midi.is_some())
            }
            MeiLayoutNode::Group(inner) if inner.label.is_some() || inner.midi.is_some() => 1,
            MeiLayoutNode::Group(inner) => mei_labelled_units(inner),
        })
        .sum()
}

pub(super) fn mei_has_label(group: &MeiLayoutGroup) -> bool {
    group.children.iter().any(|child| match child {
        MeiLayoutNode::Staff { label, .. } => label.is_some(),
        MeiLayoutNode::Group(inner) => inner.label.is_some() || mei_has_label(inner),
    })
}

pub(super) fn mei_part_units(group: &MeiLayoutGroup, units: &mut Vec<MeiPartUnit>) {
    for child in &group.children {
        match child {
            MeiLayoutNode::Staff { index, label, midi } => units.push(MeiPartUnit {
                name: label.clone(),
                midi: *midi,
                staves: vec![*index],
            }),
            MeiLayoutNode::Group(inner)
                if inner.label.is_some()
                    || inner.midi.is_some()
                    || mei_labelled_units(inner) < 2 =>
            {
                let mut staves = Vec::new();
                mei_layout_staves(inner, &mut staves);
                units.push(MeiPartUnit {
                    name: inner.label.clone().or_else(|| mei_first_staff_label(inner)),
                    midi: mei_first_midi(inner),
                    staves,
                });
            }
            MeiLayoutNode::Group(inner) => mei_part_units(inner, units),
        }
    }
}

/// Split the flat MEI staff list into parts when the first `<scoreDef>` names instruments.
///
/// MEI has no `<part>` element in score-based encoding; instruments are expressed as labelled
/// `<staffDef>`s or labelled `<staffGrp>`s (the form Verovio, MuseScore and acorde itself write).
/// Unlabelled layouts keep the historical single-part import so existing documents do not change
/// shape. A group spanning whole parts becomes a [`PartGroup`]; a group inside one part stays a
/// [`StaffGroup`]; an implicit (symbol-less) wrapper around exactly one part is dropped because it
/// only encodes the part boundary.
pub(super) fn split_mei_parts(
    score: &mut Score,
    root: &MeiLayoutGroup,
    staff_group_explicit: &[bool],
) {
    if let Some((channel, program)) = mei_first_midi(root) {
        score.parts[0].midi_channel = channel;
        score.parts[0].midi_program = program;
    }
    // Verovio gives an unnamed instrument only its `<instrDef>`; two of them are two parts.
    if !mei_has_label(root) && mei_labelled_units(root) < 2 {
        return;
    }
    let mut units = Vec::new();
    mei_part_units(root, &mut units);
    let staff_count = score.parts[0].staves.len();
    let mut expected = 0usize;
    for unit in &units {
        for &staff in &unit.staves {
            if staff != expected {
                return;
            }
            expected += 1;
        }
    }
    if expected != staff_count || units.iter().any(|unit| unit.staves.is_empty()) {
        return;
    }
    if units.len() == 1 {
        if let Some(name) = units[0].name.clone() {
            score.parts[0].name = name;
        }
        return;
    }
    let starts = units.iter().map(|unit| unit.staves[0]).collect::<Vec<_>>();
    let unit_of = |staff: usize| {
        starts
            .iter()
            .rposition(|&start| start <= staff)
            .unwrap_or(0)
    };
    // Re-address harmony ranges and cross-staff targets from flat staff numbers to
    // (part, local staff).
    for (flat_index, staff) in score.parts[0].staves.iter_mut().enumerate() {
        let home = unit_of(flat_index);
        for measure in &mut staff.measures {
            for voice in &mut measure.voices {
                for note in voice {
                    if let Some(target) = note.cross_staff.as_ref().map(|cross| cross.target_staff)
                    {
                        note.cross_staff =
                            (unit_of(target) == home).then(|| acorde_core::CrossStaff {
                                target_staff: target - starts[home],
                                target_voice: None,
                            });
                    }
                    if let Some(end) = note
                        .chord_symbol
                        .as_mut()
                        .and_then(|chord| chord.range_end.as_mut())
                    {
                        let part = unit_of(end.staff);
                        end.part = part;
                        end.staff -= starts[part];
                    }
                }
            }
        }
    }
    let mut staves = std::mem::take(&mut score.parts[0].staves).into_iter();
    let groups = std::mem::take(&mut score.parts[0].staff_groups);
    let mut parts = Vec::with_capacity(units.len());
    for (index, unit) in units.iter().enumerate() {
        let name = unit
            .name
            .clone()
            .unwrap_or_else(|| format!("Part {}", index + 1));
        let mut part = Part::new(&name, "");
        if let Some((channel, program)) = unit.midi {
            part.midi_channel = channel;
            part.midi_program = program;
        }
        part.staves = staves.by_ref().take(unit.staves.len()).collect();
        parts.push(part);
    }
    for (group, explicit) in groups.into_iter().zip(
        staff_group_explicit
            .iter()
            .copied()
            .chain(std::iter::repeat(true)),
    ) {
        let first = unit_of(group.first_staff);
        let last = unit_of(group.last_staff);
        if first == last {
            let start = starts[first];
            let whole = group.first_staff == start
                && group.last_staff + 1 == start + units[first].staves.len();
            if whole && !explicit {
                continue;
            }
            parts[first].staff_groups.push(StaffGroup {
                first_staff: group.first_staff - start,
                last_staff: group.last_staff - start,
                ..group
            });
        } else if group.first_staff == starts[first]
            && group.last_staff + 1 == starts[last] + units[last].staves.len()
        {
            score.part_groups.push(PartGroup {
                first_part: first,
                last_part: last,
                symbol: group.symbol,
                barlines_connect: group.barlines_connect,
            });
        }
    }
    score.parts = parts;
}

/// Attach deferred MEI harmony elements after all notes and timestamp context exist.
///
/// MEI permits both ID-based and timestamp-based harmony placement. Keeping this resolution
/// outside the streaming reader makes the precedence rule explicit and leaves the XML event loop
/// focused on constructing the canonical score.
pub(super) fn apply_pending_harm_symbols(
    score: &mut Score,
    note_ids: &HashMap<String, (usize, usize, usize, usize)>,
    pending_symbols: Vec<PendingHarmSymbol>,
) {
    for pending in pending_symbols {
        let timestamp_location = pending.timestamp.and_then(|value| {
            mei_note_location_at_timestamp(score, pending.staff, pending.measure, value)
        });
        let timestamp_end_location = pending.end_timestamp.as_deref().and_then(|value| {
            mei_note_location_at_timestamp2(score, pending.staff, pending.measure, value)
        });
        let end_location = pending
            .end_id
            .as_deref()
            .and_then(|value| note_ids.get(value.trim_start_matches('#')))
            .copied()
            .or(timestamp_end_location);
        let note_location = pending
            .start_id
            .as_deref()
            .and_then(|value| note_ids.get(value.trim_start_matches('#')))
            .or(timestamp_location.as_ref());
        if let Some(&(staff, measure, layer, index)) = note_location
            && let Some(note) = score.parts[0].staves[staff]
                .measures
                .get_mut(measure)
                .and_then(|measure| measure.voices.get_mut(layer))
                .and_then(|voice| voice.get_mut(index))
        {
            let mut chord = pending.chord;
            chord.range_end = end_location.map(|(staff, measure, voice, note)| NoteAddr {
                part: 0,
                staff,
                measure,
                voice,
                note,
            });
            note.chord_symbol = Some(chord);
        } else if let Some(measure) = score.parts[0]
            .staves
            .get_mut(pending.staff)
            .and_then(|staff| staff.measures.get_mut(pending.measure))
        {
            measure
                .texts
                .push(StyledText::new(TextStyle::ChordSymbol, pending.label));
        }
    }
}

pub(super) fn mei_note_location_at_timestamp(
    score: &Score,
    staff_index: usize,
    measure_index: usize,
    timestamp: f64,
) -> Option<(usize, usize, usize, usize)> {
    mei_note_at_timestamp(score, staff_index, measure_index, timestamp, false)
}

/// The note a control event's `@tstamp` points at. An exact onset wins; otherwise a start
/// takes the nearest onset and an end the last note begun by then — Verovio's MusicXML
/// conversion writes offsets such as `tstamp="1.9167"` for a mark placed just before beat 2.
pub(super) fn mei_note_at_timestamp(
    score: &Score,
    staff_index: usize,
    measure_index: usize,
    timestamp: f64,
    is_end: bool,
) -> Option<(usize, usize, usize, usize)> {
    let staff = score.parts.first()?.staves.get(staff_index)?;
    let measure = staff.measures.get(measure_index)?;
    let denominator = staff
        .meter_at(measure_index, &score.settings.time_signature)
        .denominator;
    let beat_target = (timestamp - 1.0) * 4.0 / f64::from(denominator);
    let bar_beats = staff.measure_beats(measure_index, &score.settings.time_signature);
    if !beat_target.is_finite() || beat_target < -1e-6 || beat_target > bar_beats + 1e-6 {
        return None;
    }
    let mut best: Option<((usize, usize, usize, usize), f64)> = None;
    for (layer, voice) in measure.voices.iter().enumerate() {
        let mut beat = 0.0;
        for (index, note) in voice.iter().enumerate() {
            let location = (staff_index, measure_index, layer, index);
            if (beat - beat_target).abs() < 1e-6 {
                return Some(location);
            }
            if !note.is_grace {
                let distance = if is_end {
                    // Only notes already begun; the latest is the closest.
                    (beat <= beat_target + 1e-6).then_some(beat_target - beat)
                } else {
                    Some((beat - beat_target).abs())
                };
                if let Some(distance) = distance
                    && best.is_none_or(|(_, current)| distance < current - 1e-9)
                {
                    best = Some((location, distance));
                }
            }
            beat += note.beats();
        }
    }
    best.map(|(location, _)| location)
}

pub(super) fn mei_note_location_at_timestamp2(
    score: &Score,
    staff_index: usize,
    measure_index: usize,
    timestamp: &str,
) -> Option<(usize, usize, usize, usize)> {
    let (measure_offset, beat) = parse_mei_timestamp2(timestamp)?;
    let target_measure = measure_index.checked_add(measure_offset)?;
    mei_note_at_timestamp(score, staff_index, target_measure, beat, true)
}

pub(super) fn mei_note_mut(
    score: &mut Score,
    location: (usize, usize, usize, usize),
) -> Option<&mut Note> {
    let (staff, measure, layer, index) = location;
    score
        .parts
        .get_mut(0)?
        .staves
        .get_mut(staff)?
        .measures
        .get_mut(measure)?
        .voices
        .get_mut(layer)?
        .get_mut(index)
}

pub(super) fn apply_mei_slurs(
    score: &mut Score,
    note_ids: &HashMap<String, (usize, usize, usize, usize)>,
    links: Vec<(String, String)>,
) {
    for (start, end) in links {
        let Some(&start_location) = note_ids.get(start.trim_start_matches('#')) else {
            continue;
        };
        let Some(&end_location) = note_ids.get(end.trim_start_matches('#')) else {
            continue;
        };
        if let Some(note) = mei_note_mut(score, start_location) {
            note.slur_start = true;
        }
        if let Some(note) = mei_note_mut(score, end_location) {
            note.slur_end = true;
        }
    }
}

/// Where a measure-level MEI control event attaches: `@startid`/`@endid`, or `@tstamp`/`@tstamp2`
/// on `@staff` in the measure that contains the event.
pub(super) struct PendingMeiAnchor {
    pub(super) start_id: Option<String>,
    pub(super) end_id: Option<String>,
    pub(super) tstamp: Option<f64>,
    pub(super) tstamp2: Option<String>,
    pub(super) staff: usize,
    pub(super) measure: usize,
}

impl PendingMeiAnchor {
    pub(super) fn from_event(event: &BytesStart<'_>, current_staff: usize, measure: usize) -> Self {
        let staff = attr(event, b"staff")
            .and_then(|value| {
                value
                    .split_whitespace()
                    .next()
                    .and_then(|first| first.parse::<usize>().ok())
            })
            .filter(|number| (1..=MAX_MEI_STAVES).contains(number))
            .map_or(current_staff, |number| number - 1);
        Self {
            start_id: attr(event, b"startid"),
            end_id: attr(event, b"endid"),
            tstamp: attr(event, b"tstamp").and_then(|value| parse_mei_timestamp(&value)),
            tstamp2: attr(event, b"tstamp2"),
            staff,
            measure,
        }
    }

    pub(super) fn is_anchored(&self) -> bool {
        self.start_id.is_some() || self.tstamp.is_some()
    }

    pub(super) fn start(
        &self,
        score: &Score,
        note_ids: &HashMap<String, (usize, usize, usize, usize)>,
    ) -> Option<(usize, usize, usize, usize)> {
        self.start_id
            .as_deref()
            .and_then(|id| note_ids.get(id.trim_start_matches('#')).copied())
            .or_else(|| {
                self.tstamp.and_then(|value| {
                    mei_note_location_at_timestamp(score, self.staff, self.measure, value)
                })
            })
    }

    pub(super) fn end(
        &self,
        score: &Score,
        note_ids: &HashMap<String, (usize, usize, usize, usize)>,
    ) -> Option<(usize, usize, usize, usize)> {
        self.end_id
            .as_deref()
            .and_then(|id| note_ids.get(id.trim_start_matches('#')).copied())
            .or_else(|| {
                self.tstamp2.as_deref().and_then(|value| {
                    mei_note_location_at_timestamp2(score, self.staff, self.measure, value)
                })
            })
    }
}

pub(super) fn apply_mei_control_events(
    score: &mut Score,
    note_ids: &HashMap<String, (usize, usize, usize, usize)>,
    dynamics: Vec<(PendingMeiAnchor, Dynamic)>,
    hairpins: Vec<(PendingMeiAnchor, HairpinKind, Option<bool>)>,
) {
    for (anchor, dynamic) in dynamics {
        if let Some(location) = anchor.start(score, note_ids)
            && let Some(note) = mei_note_mut(score, location)
        {
            note.dynamic = Some(dynamic);
        }
    }
    for (anchor, kind, above) in hairpins {
        let (Some(start), Some(end)) = (anchor.start(score, note_ids), anchor.end(score, note_ids))
        else {
            continue;
        };
        if let Some(note) = mei_note_mut(score, start) {
            note.hairpin_start = Some(kind);
            note.hairpin_above = above;
        }
        if let Some(note) = mei_note_mut(score, end) {
            note.hairpin_end = true;
        }
    }
}

pub(super) fn apply_mei_ottavas(
    score: &mut Score,
    note_ids: &HashMap<String, (usize, usize, usize, usize)>,
    links: Vec<(String, String, OttavaKind)>,
) {
    for (start, end, kind) in links {
        let Some(&start_location) = note_ids.get(start.trim_start_matches('#')) else {
            continue;
        };
        let Some(&end_location) = note_ids.get(end.trim_start_matches('#')) else {
            continue;
        };
        if let Some(note) = mei_note_mut(score, start_location) {
            note.ottava_start = Some(kind);
        }
        if let Some(note) = mei_note_mut(score, end_location) {
            note.ottava_end = true;
        }
    }
}

pub(super) fn apply_mei_pedals(
    score: &mut Score,
    note_ids: &HashMap<String, (usize, usize, usize, usize)>,
    links: Vec<(String, String)>,
) {
    for (start, end) in links {
        let Some(&start_location) = note_ids.get(start.trim_start_matches('#')) else {
            continue;
        };
        let Some(&end_location) = note_ids.get(end.trim_start_matches('#')) else {
            continue;
        };
        if start_location.0 != end_location.0
            || start_location.2 != end_location.2
            || end_location.1 < start_location.1
        {
            continue;
        }
        if let Some(note) = mei_note_mut(score, start_location) {
            note.pedal_start = true;
        }
        if let Some(note) = mei_note_mut(score, end_location) {
            note.pedal_end = true;
        }
    }
}

pub(super) fn unresolved_harm_timestamp2_diagnostics(text: &str, score: &Score) -> Vec<Diagnostic> {
    let mut reader = Reader::from_str(text);
    let mut path = Vec::new();
    let mut measure_index = None;
    let mut staff_index = 0usize;
    let mut diagnostics = Vec::new();

    let mut check_harm = |event: &BytesStart<'_>,
                          harm_path: &[String],
                          current_measure: Option<usize>,
                          current_staff: usize| {
        let Some(timestamp) = attr(event, b"tstamp2") else {
            return;
        };
        let Some((_, _)) = parse_mei_timestamp2(&timestamp) else {
            return;
        };
        let Some(measure_index) = current_measure else {
            return;
        };
        if mei_note_location_at_timestamp2(score, current_staff, measure_index, &timestamp)
            .is_some()
        {
            return;
        }
        if diagnostics.len() >= MAX_MEI_DIAGNOSTICS {
            return;
        }
        let mut diagnostic = Diagnostic::warning(
            "mei.unresolved-reference.harm.tstamp2",
            "MEI harm@tstamp2 does not resolve to a note in the referenced measure",
        );
        diagnostic.source_location = Some(format!("/{}@tstamp2", harm_path.join("/")));
        diagnostic.preserved_value = Some(timestamp);
        diagnostics.push(diagnostic);
    };

    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                let name = String::from_utf8_lossy(event.name().as_ref()).into_owned();
                if name == "measure" {
                    measure_index = Some(measure_index.map_or(0, |index| index + 1));
                } else if name == "staff" {
                    staff_index = attr(&event, b"n")
                        .and_then(|value| value.parse::<usize>().ok())
                        .filter(|number| *number > 0)
                        .map_or(0, |number| number - 1);
                }
                path.push(name.clone());
                if name == "harm" {
                    check_harm(&event, &path, measure_index, staff_index);
                }
            }
            Ok(Event::Empty(event)) => {
                let name = String::from_utf8_lossy(event.name().as_ref()).into_owned();
                let mut element_path = path.clone();
                element_path.push(name.clone());
                if name == "harm" {
                    check_harm(&event, &element_path, measure_index, staff_index);
                }
            }
            Ok(Event::End(_)) => {
                path.pop();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    diagnostics
}

/// Parse MEI and report elements that are intentionally outside the supported subset.
pub fn parse_mei_with_report(text: &str) -> Result<ImportReport, Error> {
    let score = parse_mei(text)?;
    let mut diagnostics = loss_diagnostics(text);
    diagnostics.extend(unresolved_harm_timestamp2_diagnostics(text, &score));
    Ok(ImportReport {
        schema_version: crate::REPORT_SCHEMA_VERSION,
        format: "mei".to_string(),
        score,
        diagnostics,
    })
}

pub(super) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Clef attributes: `shape`, `line` and, for an octave clef, `dis`/`dis.place`, each written
/// with `prefix` (`clef.` on `<staffDef>`, none on `<clef>`).
pub(super) fn mei_clef(clef: &Clef, prefix: &str) -> String {
    let (shape, line) = match clef {
        Clef::Percussion => ("perc", 3),
        other => (other.to_musicxml_sign(), other.musicxml_line()),
    };
    let mut out = format!(r#" {prefix}shape="{shape}" {prefix}line="{line}""#);
    match clef.octave_change() {
        -1 => out.push_str(&format!(r#" {prefix}dis="8" {prefix}dis.place="below""#)),
        1 => out.push_str(&format!(r#" {prefix}dis="8" {prefix}dis.place="above""#)),
        _ => {}
    }
    out
}

pub(super) fn mei_key_signature(key: &KeySignature) -> String {
    match key.fifths.cmp(&0) {
        std::cmp::Ordering::Equal => "0".to_string(),
        std::cmp::Ordering::Greater => format!("{}s", key.fifths),
        std::cmp::Ordering::Less => format!("{}f", key.fifths.unsigned_abs()),
    }
}

/// Write pitch attributes. `written` says whether the accidental is visible (not implied by the
/// key signature or an earlier accidental in the measure): visible ones use `@accid`, implied
/// alterations use `@accid.ges` so renderers do not print them.
pub(super) fn append_mei_pitch_attrs(out: &mut String, pitch: &Pitch, written: bool) {
    append_mei_pname_oct(out, pitch);
    let accid = match (pitch.alter, pitch.microtone_cents) {
        (0, 50) => Some("qs"),
        (0, -50) => Some("qf"),
        (1, _) => Some("s"),
        (-1, _) => Some("f"),
        (2, _) => Some(if written { "x" } else { "ss" }),
        (-2, _) => Some("ff"),
        (0, _) if written => Some("n"),
        _ => None,
    };
    match (accid, written) {
        (Some(accid), true) => out.push_str(&format!(" accid=\"{accid}\"")),
        (Some(accid), false) => out.push_str(&format!(" accid.ges=\"{accid}\"")),
        (None, _) => {}
    }
}

/// Letter steps of a transposition of `semitones` (a major second is one step), for
/// `@trans.diat`.
pub(super) fn mei_transpose_steps(semitones: i8) -> i32 {
    const STEPS: [i32; 12] = [0, 1, 1, 2, 2, 3, 3, 4, 5, 5, 6, 6];
    let semitones = i32::from(semitones);
    let rest = semitones % 12;
    semitones / 12 * 7 + rest.signum() * STEPS[rest.unsigned_abs() as usize]
}

/// Pitch name and octave only: the accidental goes in an `<accid>` child (Verovio warns when a
/// note has both `@accid`/`@accid.ges` and an `<accid>`).
pub(super) fn append_mei_pname_oct(out: &mut String, pitch: &Pitch) {
    out.push_str(&format!(
        " pname=\"{}\" oct=\"{}\"",
        pitch.step.to_char().to_ascii_lowercase(),
        pitch.octave
    ));
}

/// An `<accid>` for an accidental the source asked to show: cautionary (`@func="caution"`),
/// editorial (`@func="edit"`) or in parentheses (`@enclose="paren"`).
pub(super) fn mei_requested_accid(pitch: &Pitch, display: AccidentalDisplay) -> Option<String> {
    let role = match display {
        AccidentalDisplay::Auto => return None,
        AccidentalDisplay::Explicit => "",
        AccidentalDisplay::Cautionary => r#" func="caution""#,
        AccidentalDisplay::Parenthesized => r#" enclose="paren""#,
        AccidentalDisplay::Editorial => r#" func="edit""#,
        _ => "",
    };
    let accid = match (pitch.alter, pitch.microtone_cents) {
        (0, 50) => "qs",
        (0, -50) => "qf",
        (1, _) => "s",
        (-1, _) => "f",
        (2, _) => "x",
        (-2, _) => "ff",
        _ => "n",
    };
    Some(format!(r#"<accid accid="{accid}"{role}/>"#))
}

pub(super) fn mei_key_alter(fifths: i8, step: &Step) -> i8 {
    const SHARPS: [Step; 7] = [
        Step::F,
        Step::C,
        Step::G,
        Step::D,
        Step::A,
        Step::E,
        Step::B,
    ];
    const FLATS: [Step; 7] = [
        Step::B,
        Step::E,
        Step::A,
        Step::D,
        Step::G,
        Step::C,
        Step::F,
    ];
    let count = usize::from(fifths.unsigned_abs()).min(7);
    if fifths > 0 && SHARPS[..count].contains(step) {
        1
    } else if fifths < 0 && FLATS[..count].contains(step) {
        -1
    } else {
        0
    }
}

/// Visible-accidental flags per (voice, note) for one staff measure, using the same rule as the
/// layout engine: an alteration differing from the key signature or from the last alteration of
/// that step/octave earlier in the measure is shown; tie continuations are never shown.
pub(super) fn mei_written_accidentals(
    measure: &Measure,
    fifths: i8,
) -> HashMap<(usize, usize), Vec<bool>> {
    let mut active: HashMap<(char, i8), i8> = HashMap::new();
    let mut written = HashMap::new();
    for (voice_index, voice) in measure.voices.iter().enumerate() {
        for (note_index, note) in voice.iter().enumerate() {
            let flags = note
                .pitches
                .iter()
                .map(|pitch| {
                    let key = (pitch.step.to_char(), pitch.octave);
                    let baseline = active
                        .get(&key)
                        .copied()
                        .unwrap_or_else(|| mei_key_alter(fifths, &pitch.step));
                    if pitch.alter != baseline {
                        active.insert(key, pitch.alter);
                    }
                    (pitch.alter != baseline || pitch.microtone_cents != 0) && !note.tie_end
                })
                .collect();
            written.insert((voice_index, note_index), flags);
        }
    }
    written
}

/// Write every lyric verse as standard MEI `<verse n><syl wordpos con>` note content.
pub(super) fn append_mei_verses(out: &mut String, note: &Note) {
    let verses = note.lyric.iter().map(|lyric| (1u8, lyric)).chain(
        note.additional_lyrics
            .iter()
            .map(|entry| (entry.verse, &entry.lyric)),
    );
    for (number, lyric) in verses {
        // The connector after the syllable: an extender line wins over a hyphen, since the
        // word position already says the word continues.
        let (wordpos, connector) = match lyric.syllabic.as_str() {
            "begin" => (" wordpos=\"i\"", " con=\"d\""),
            "middle" => (" wordpos=\"m\"", " con=\"d\""),
            "end" => (" wordpos=\"t\"", ""),
            _ => ("", ""),
        };
        let connector = if lyric.extend {
            " con=\"u\""
        } else {
            connector
        };
        let wordpos = format!("{wordpos}{connector}");
        out.push_str(&format!(
            "<verse n=\"{number}\"><syl{wordpos}>{}</syl></verse>",
            escape(&lyric.text)
        ));
    }
}

/// MEI `@tie` value for a tie start/end pair.
pub(super) fn mei_tie(start: bool, end: bool) -> Option<&'static str> {
    match (start, end) {
        (true, true) => Some("m"),
        (true, false) => Some("i"),
        (false, true) => Some("t"),
        (false, false) => None,
    }
}

/// Whether a chord ties only some of its pitches, so each `<note>` carries its own `@tie`.
pub(super) fn has_per_pitch_ties(note: &Note) -> bool {
    note.pitches.len() > 1
        && (note.pitch_tie_starts.len() == note.pitches.len()
            || note.pitch_tie_ends.len() == note.pitches.len())
}

fn mei_step(value: &str) -> Option<Step> {
    Some(match value {
        "c" => Step::C,
        "d" => Step::D,
        "e" => Step::E,
        "f" => Step::F,
        "g" => Step::G,
        "a" => Step::A,
        "b" => Step::B,
        _ => return None,
    })
}

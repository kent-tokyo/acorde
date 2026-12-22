use super::*;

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
        note
    };
    note.dot_count = dots;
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
    let mut score = Score::default();
    score.parts.clear();
    let mut part = Part::new("MEI", "MEI");
    part.staves.push(Staff::new(acorde_core::Clef::Treble));
    score.parts.push(part);
    let mut current_measure: Option<usize> = None;
    // An open `<ending>`: its number, and the first bar read inside it.
    let mut open_ending: Option<u8> = None;
    // An ending played on several passes (`@label="1., 2."`, `@n="1-2"`).
    let mut open_ending_passes: Vec<u8> = Vec::new();
    let mut ending_first_measure: Option<usize> = None;
    let mut ending_last_measure: Option<usize> = None;
    let mut current_staff: usize = 0;
    let mut title = String::new();
    let mut in_title = false;
    let mut note_count = 0usize;
    let mut element_count = 0usize;
    let mut default_time_signature = TimeSignature::default();
    let mut current_layer = 0usize;
    let mut in_dynamic = false;
    let mut dynamic_text = String::new();
    let mut pending_dynamic: Option<Dynamic> = None;
    let mut in_syllable = false;
    let mut syllable_text = String::new();
    let mut pending_lyric: Option<acorde_core::Lyric> = None;
    let mut in_ornament = false;
    let mut ornament_text = String::new();
    let mut in_harm = false;
    let mut harm_text = String::new();
    let mut harm_start_id: Option<String> = None;
    let mut harm_end_id: Option<String> = None;
    let mut harm_tstamp: Option<f64> = None;
    let mut harm_tstamp2: Option<String> = None;
    let mut harm_placement: Option<String> = None;
    let mut harm_extender = false;
    let mut harm_degree: Option<String> = None;
    let mut harm_function: Option<String> = None;
    let mut harm_type: Option<String> = None;
    let mut harm_chord_ref: Option<String> = None;
    let mut in_figured_bass = false;
    let mut figured_bass_text = String::new();
    let mut in_figured_bass_figure = false;
    let mut figured_bass_figures: Vec<FiguredBassFigure> = Vec::new();
    let mut figured_bass_figure_text = String::new();
    let mut figured_bass_figure_extender = false;
    let mut in_rehearsal = false;
    let mut rehearsal_text = String::new();
    let mut in_direction = false;
    // `<tempo>` text (Allegro…) and the staff it names; a `<dynam>` that is not a dynamic
    // (cresc., dolce) becomes expression text on its staff.
    let mut tempo_text_target: Option<usize> = None;
    let mut tempo_text_buffer = String::new();
    let mut dynam_text_target: Option<(Option<String>, usize)> = None;
    let mut direction_text = String::new();
    let mut pending_articulations: Vec<Articulation> = Vec::new();
    let mut current_tuplet: Option<TupletInfo> = None;
    let mut note_ids: HashMap<String, (usize, usize, usize, usize)> = HashMap::new();
    let mut pitch_ids: HashMap<String, usize> = HashMap::new();
    let mut pending_slurs: Vec<(String, String)> = Vec::new();
    let mut pending_ties: Vec<(String, String)> = Vec::new();
    let mut pending_ottavas: Vec<(String, String, OttavaKind)> = Vec::new();
    let mut pending_pedals: Vec<(String, String)> = Vec::new();
    let mut pending_harm_symbols: Vec<PendingHarmSymbol> = Vec::new();
    let mut staff_grp_depth = 0usize;
    let mut open_staff_groups: Vec<(Vec<usize>, PartGroupSymbol, bool, bool)> = Vec::new();
    let mut staff_groups: Vec<StaffGroup> = Vec::new();
    let mut staff_group_explicit: Vec<bool> = Vec::new();
    let mut layout_stack: Vec<MeiLayoutGroup> = Vec::new();
    let mut layout_root: Option<MeiLayoutGroup> = None;
    let mut in_layout_label = false;
    let mut layout_label_in_staff_def = false;
    let mut layout_label_text = String::new();
    let mut open_chord: Option<BytesStart<'static>> = None;
    let mut chord_started = false;
    let mut note_element_depth = 0usize;
    let mut current_verse: u8 = 1;
    let mut syllable_wordpos: Option<String> = None;
    // `con="u"`: an underscore (melisma extender) connects this syllable onward.
    let mut syllable_extender = false;
    let mut in_layer = false;
    let mut open_staff_def: Option<usize> = None;
    let mut open_staff_def_lines: Option<u8> = None;
    let mut staff_def_tuning: Vec<(u8, i16)> = Vec::new();
    let mut in_score_def = false;
    let mut staff_ppq: HashMap<usize, u32> = HashMap::new();
    let mut score_ppq: Option<u32> = None;
    let mut direction_style: Option<(TextStyle, Option<String>, usize)> = None;
    let mut direction_untyped: Option<(Option<String>, usize)> = None;
    let mut in_section = false;
    let mut pending_time_change: Option<TimeSignature> = None;
    let mut pending_key_change: Option<KeySignature> = None;
    // Keys a `<staffDef>` gives one staff (from its next measure on), and the bars where one
    // staff's key differs from the others' (not copied from the first staff).
    let mut pending_staff_keys: HashMap<usize, KeySignature> = HashMap::new();
    let mut staff_key_measures: HashSet<usize> = HashSet::new();
    // The same for meters a `<staffDef>` gives one staff (a part in another meter).
    let mut pending_staff_times: HashMap<usize, TimeSignature> = HashMap::new();
    let mut staff_time_measures: HashSet<usize> = HashSet::new();
    let mut pending_clef_changes: Vec<(usize, Clef)> = Vec::new();
    let mut measure_changes: Vec<usize> = Vec::new();
    let mut dynam_anchor: Option<PendingMeiAnchor> = None;
    let mut pending_dynams: Vec<(PendingMeiAnchor, Dynamic)> = Vec::new();
    let mut pending_hairpins: Vec<(PendingMeiAnchor, HairpinKind, Option<bool>)> = Vec::new();
    let mut pending_marks: Vec<(PendingMeiAnchor, Articulation)> = Vec::new();
    let mut pending_arpeggios: Vec<(PendingMeiAnchor, bool)> = Vec::new();
    let mut beam_starts: Vec<usize> = Vec::new();
    let mut current_chord_definition: Option<ChordDefinition> = None;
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
                element_count += 1;
                if element_count > MAX_MEI_ELEMENTS {
                    return Err(Error::Xml("MEI document has too many elements".into()));
                }
                match event.name().as_ref() {
                    b"title" if !is_empty_event => in_title = true,
                    b"instrDef" if layout_root.is_none() => {
                        if let (Some(midi), Some(group)) =
                            (parse_mei_instr_def(&event), layout_stack.last_mut())
                        {
                            match group.children.last_mut() {
                                Some(MeiLayoutNode::Staff { midi: slot, .. })
                                    if layout_label_in_staff_def =>
                                {
                                    *slot = Some(midi);
                                }
                                _ if group.midi.is_none() => group.midi = Some(midi),
                                _ => {}
                            }
                        }
                    }
                    b"label"
                        if layout_root.is_none() && !layout_stack.is_empty() && !is_empty_event =>
                    {
                        in_layout_label = true;
                        layout_label_text.clear();
                    }
                    b"staffGrp" => {
                        if layout_root.is_none() && !is_empty_event {
                            layout_stack.push(MeiLayoutGroup {
                                label: attr(&event, b"label"),
                                midi: None,
                                children: Vec::new(),
                            });
                        }
                        if staff_grp_depth > 0 {
                            open_staff_groups.push((
                                Vec::new(),
                                parse_staff_group_symbol(attr(&event, b"symbol")),
                                attr(&event, b"bar.thru")
                                    .is_some_and(|value| value.eq_ignore_ascii_case("true")),
                                attr(&event, b"symbol").is_some()
                                    || attr(&event, b"bar.thru").is_some(),
                            ));
                        }
                        staff_grp_depth = staff_grp_depth.saturating_add(1);
                    }
                    b"section" => in_section = true,
                    b"sb" | b"pb" if current_measure.is_none() => {
                        let page = event.name().as_ref() == b"pb";
                        if let Some(measure) = score.parts[0]
                            .staves
                            .first_mut()
                            .and_then(|staff| staff.measures.last_mut())
                        {
                            if page {
                                measure.page_break = true;
                            } else {
                                measure.system_break = true;
                            }
                        }
                    }
                    b"scoreDef" if in_section => {
                        in_score_def = !is_empty_event;
                        // A mid-piece scoreDef changes meter/key from the next measure on.
                        if let Some(time_signature) =
                            parse_meter(attr(&event, b"meter.count"), attr(&event, b"meter.unit"))
                        {
                            pending_time_change = Some(time_signature);
                        }
                        if let Some(key_signature) = attr(&event, b"keysig")
                            .or_else(|| attr(&event, b"key.sig"))
                            .and_then(|value| parse_key_signature(&value))
                        {
                            pending_key_change = Some(key_signature);
                        }
                    }
                    b"scoreDef" => {
                        in_score_def = !is_empty_event;
                        score_ppq = attr(&event, b"ppq")
                            .and_then(|value| value.parse::<u32>().ok())
                            .filter(|ppq| *ppq > 0);
                        if let Some(time_signature) =
                            parse_meter(attr(&event, b"meter.count"), attr(&event, b"meter.unit"))
                        {
                            default_time_signature = time_signature.clone();
                            score.settings.time_signature = time_signature;
                        }
                        if let Some(key_signature) = attr(&event, b"keysig")
                            .or_else(|| attr(&event, b"key.sig"))
                            .and_then(|value| parse_key_signature(&value))
                        {
                            score.settings.key_signature = key_signature;
                        }
                        if let Some(clef) = parse_clef(&event, "clef.") {
                            score.parts[0].staves[0].clef = clef;
                        }
                    }
                    b"chordDef" => {
                        if let Some(previous) = current_chord_definition.take() {
                            score.chord_definitions.push(previous);
                        }
                        let definition = {
                            let mut value = ChordDefinition::default();
                            value.id = attr(&event, b"xml:id").or_else(|| attr(&event, b"id"));
                            value.label = attr(&event, b"label");
                            value.kind = attr(&event, b"type");
                            value.fret_position = attr(&event, b"tab.pos")
                                .or_else(|| attr(&event, b"pos"))
                                .and_then(|value| value.parse::<u32>().ok());
                            value.tab_strings = attr(&event, b"tab.strings");
                            value.tab_courses = attr(&event, b"tab.courses");
                            value
                        };
                        current_chord_definition = Some(definition);
                    }
                    b"chordMember" => {
                        if let Some(definition) = current_chord_definition.as_mut() {
                            definition.members.push(parse_mei_chord_member(&event));
                        }
                    }
                    b"barre" => {
                        if let Some(definition) = current_chord_definition.as_mut() {
                            definition.barres.push({
                                let mut value = ChordBarre::default();
                                value.start_member = attr(&event, b"startid");
                                value.end_member = attr(&event, b"endid");
                                value.fret = attr(&event, b"fret")
                                    .or_else(|| attr(&event, b"tab.fret"))
                                    .and_then(|value| value.parse::<u16>().ok());
                                value.label = attr(&event, b"label");
                                value.kind = attr(&event, b"type");
                                value
                            });
                        }
                    }
                    b"staffDef" => {
                        let staff_index = attr(&event, b"n")
                            .and_then(|value| value.parse::<usize>().ok())
                            .filter(|number| (1..=MAX_MEI_STAVES).contains(number))
                            .map_or(0, |number| number - 1);
                        for (members, _, _, _) in &mut open_staff_groups {
                            members.push(staff_index);
                        }
                        if layout_root.is_none()
                            && let Some(group) = layout_stack.last_mut()
                        {
                            group.children.push(MeiLayoutNode::Staff {
                                index: staff_index,
                                label: attr(&event, b"label"),
                                midi: None,
                            });
                            layout_label_in_staff_def = !is_empty_event;
                        }
                        while score.parts[0].staves.len() <= staff_index {
                            score.parts[0].staves.push(Staff::new(Clef::Treble));
                        }
                        if let Some(ppq) = attr(&event, b"ppq")
                            .and_then(|value| value.parse::<u32>().ok())
                            .filter(|ppq| *ppq > 0)
                        {
                            staff_ppq.insert(staff_index, ppq);
                        }
                        if !is_empty_event {
                            open_staff_def = Some(staff_index);
                            open_staff_def_lines =
                                attr(&event, b"lines").and_then(|value| value.parse::<u8>().ok());
                            staff_def_tuning.clear();
                        }
                        if let Some(clef) = parse_clef(&event, "clef.") {
                            if in_section {
                                pending_clef_changes.push((staff_index, clef));
                            } else {
                                score.parts[0].staves[staff_index].clef = clef;
                            }
                        }
                        // A transposing instrument: written notes sound `trans.semi` away.
                        if !in_section
                            && let Some(semitones) =
                                attr(&event, b"trans.semi").and_then(|value| value.parse().ok())
                        {
                            score.parts[0].staves[staff_index].transpose_semitones = semitones;
                        }
                        if in_section
                            && let Some(time) = parse_meter(
                                attr(&event, b"meter.count"),
                                attr(&event, b"meter.unit"),
                            )
                        {
                            pending_staff_times.insert(staff_index, time);
                        }
                        if let Some(key_signature) = attr(&event, b"keysig")
                            .or_else(|| attr(&event, b"key.sig"))
                            .and_then(|value| parse_key_signature(&value))
                        {
                            note_mei_staff_key(
                                &mut score.settings.key_signature,
                                &mut pending_staff_keys,
                                (staff_index, in_section),
                                key_signature,
                            );
                        }
                    }
                    // MEI 5 / Verovio form: <clef>, <keySig>, <meterSig> as scoreDef/staffDef
                    // children instead of attributes.
                    b"clef" if !in_layer && open_staff_def.is_some() => {
                        if let (Some(staff_index), Some(clef)) =
                            (open_staff_def, parse_clef(&event, ""))
                        {
                            if in_section {
                                pending_clef_changes.push((staff_index, clef));
                            } else if let Some(staff) = score.parts[0].staves.get_mut(staff_index) {
                                staff.clef = clef;
                            }
                        }
                    }
                    b"course" if open_staff_def.is_some() => {
                        if let (Some(course), Ok(pitch)) = (
                            attr(&event, b"n").and_then(|value| value.parse::<u8>().ok()),
                            parse_mei_pitch(&event),
                        ) {
                            staff_def_tuning.push((course, pitch.to_midi()));
                        }
                    }
                    b"keySig" if !in_layer && (in_score_def || open_staff_def.is_some()) => {
                        if let Some(key_signature) = attr(&event, b"sig")
                            .or_else(|| attr(&event, b"keysig"))
                            .and_then(|value| parse_key_signature(&value))
                        {
                            if let Some(staff_index) = open_staff_def {
                                note_mei_staff_key(
                                    &mut score.settings.key_signature,
                                    &mut pending_staff_keys,
                                    (staff_index, in_section),
                                    key_signature,
                                );
                            } else if in_section {
                                pending_key_change = Some(key_signature);
                            } else {
                                score.settings.key_signature = key_signature;
                            }
                        }
                    }
                    b"meterSig" if !in_layer && (in_score_def || open_staff_def.is_some()) => {
                        if let Some(time_signature) =
                            parse_meter(attr(&event, b"count"), attr(&event, b"unit"))
                        {
                            if in_section {
                                match open_staff_def {
                                    Some(staff_index) => {
                                        pending_staff_times.insert(staff_index, time_signature);
                                    }
                                    None => pending_time_change = Some(time_signature),
                                }
                            } else {
                                default_time_signature = time_signature.clone();
                                score.settings.time_signature = time_signature;
                            }
                        }
                    }
                    b"clef" if in_layer => {
                        if let (Some(clef), Some(measure_index)) =
                            (parse_clef(&event, ""), current_measure)
                        {
                            let measure =
                                &mut score.parts[0].staves[current_staff].measures[measure_index];
                            let offset: f64 = measure.voices[current_layer]
                                .iter()
                                .filter(|note| !note.is_grace)
                                .map(Note::beats)
                                .sum();
                            if offset <= 1e-9 {
                                measure.clef = Some(clef);
                            } else if let Some(offset) =
                                acorde_core::MeasureLength::from_beats(offset)
                            {
                                // Settled once the bar is complete: see `settle_mei_mid_clefs`.
                                measure.mid_clefs.retain(|change| change.offset != offset);
                                measure
                                    .mid_clefs
                                    .push(acorde_core::MidMeasureClef { offset, clef });
                            }
                        }
                    }
                    b"staff" => {
                        current_staff = attr(&event, b"n")
                            .and_then(|value| value.parse::<usize>().ok())
                            .filter(|number| (1..=MAX_MEI_STAVES).contains(number))
                            .map_or(0, |number| number - 1);
                        while score.parts[0].staves.len() <= current_staff {
                            score.parts[0].staves.push(Staff::new(Clef::Treble));
                        }
                        if let Some(measure_index) = current_measure {
                            while score.parts[0].staves[current_staff].measures.len()
                                <= measure_index
                            {
                                let (numerator, denominator, number) = score.parts[0]
                                    .staves
                                    .first()
                                    .and_then(|staff| staff.measures.get(measure_index))
                                    .map(|measure| {
                                        (
                                            measure.time_sig.as_ref().map_or(4, |ts| ts.numerator),
                                            measure
                                                .time_sig
                                                .as_ref()
                                                .map_or(4, |ts| ts.denominator),
                                            measure.number,
                                        )
                                    })
                                    .unwrap_or((4, 4, (measure_index + 1) as u32));
                                let mut measure = Measure::empty(numerator, denominator);
                                measure.number = number;
                                measure.voices = [vec![], vec![], vec![], vec![]];
                                score.parts[0].staves[current_staff].measures.push(measure);
                            }
                            if let Some(time) = parse_meter(
                                attr(&event, b"meter.count"),
                                attr(&event, b"meter.unit"),
                            ) {
                                score.parts[0].staves[current_staff].measures[measure_index]
                                    .time_sig = Some(time);
                            }
                            if let Some(key) = pending_staff_keys.remove(&current_staff) {
                                score.parts[0].staves[current_staff].measures[measure_index]
                                    .key_sig = Some(key);
                                staff_key_measures.insert(measure_index);
                            }
                            if let Some(time) = pending_staff_times.remove(&current_staff) {
                                score.parts[0].staves[current_staff].measures[measure_index]
                                    .time_sig = Some(time);
                                staff_time_measures.insert(measure_index);
                            }
                            if let Some(position) = pending_clef_changes
                                .iter()
                                .position(|(staff, _)| *staff == current_staff)
                            {
                                let (_, clef) = pending_clef_changes.remove(position);
                                score.parts[0].staves[current_staff].measures[measure_index].clef =
                                    Some(clef);
                            }
                        }
                    }
                    b"ending" => {
                        open_ending = attr(&event, b"n")
                            .or_else(|| attr(&event, b"label"))
                            .and_then(|value| {
                                value
                                    .chars()
                                    .take_while(char::is_ascii_digit)
                                    .collect::<String>()
                                    .parse::<u8>()
                                    .ok()
                            })
                            .or(Some(1));
                        let passes = attr(&event, b"label")
                            .map(|label| acorde_core::VoltaBracket::parse_passes(&label))
                            .filter(|passes| !passes.is_empty())
                            .or_else(|| {
                                attr(&event, b"n")
                                    .map(|n| acorde_core::VoltaBracket::parse_passes(&n))
                            })
                            .unwrap_or_default();
                        open_ending_passes = if passes.len() > 1 { passes } else { Vec::new() };
                        if let Some(first) = open_ending_passes.first() {
                            open_ending = Some(*first);
                        }
                        ending_first_measure = None;
                        ending_last_measure = None;
                    }
                    b"measure" => {
                        // Measure-level content before the first <staff> belongs to staff 1.
                        current_staff = 0;
                        if score.parts[0].staves[current_staff].measures.len() >= MAX_MEI_MEASURES {
                            return Err(Error::Xml("MEI document has too many measures".into()));
                        }
                        let n = attr(&event, b"n")
                            .and_then(|value| value.parse::<u32>().ok())
                            .unwrap_or(
                                (score.parts[0].staves[current_staff].measures.len() + 1) as u32,
                            );
                        let staff_time = pending_staff_times.remove(&current_staff);
                        if staff_time.is_some() {
                            staff_time_measures
                                .insert(score.parts[0].staves[current_staff].measures.len());
                        }
                        let changed_time = pending_time_change.take().or(staff_time);
                        if let Some(time) = &changed_time {
                            default_time_signature = time.clone();
                        }
                        let measure_time =
                            parse_meter(attr(&event, b"meter.count"), attr(&event, b"meter.unit"))
                                .unwrap_or_else(|| default_time_signature.clone());
                        let mut measure =
                            Measure::empty(measure_time.numerator, measure_time.denominator);
                        if measure_time != default_time_signature || changed_time.is_some() {
                            measure.time_sig = Some(measure_time);
                        }
                        measure.key_sig = pending_key_change.take();
                        if let Some(key) = pending_staff_keys.remove(&current_staff) {
                            measure.key_sig = Some(key);
                            staff_key_measures
                                .insert(score.parts[0].staves[current_staff].measures.len());
                        }
                        for (name, left) in
                            [(b"left".as_slice(), true), (b"right".as_slice(), false)]
                        {
                            if let Some(barline) =
                                attr(&event, name).and_then(|value| mei_barline_value(&value))
                            {
                                if left {
                                    measure.barline_left = barline;
                                } else {
                                    measure.barline_right = barline;
                                }
                                measure_changes.push(score.parts[0].staves[0].measures.len());
                            }
                        }
                        if measure.time_sig.is_some() || measure.key_sig.is_some() {
                            measure_changes.push(score.parts[0].staves[0].measures.len());
                        }
                        measure.number = n;
                        measure.voices[0].clear();
                        score.parts[0].staves[current_staff].measures.push(measure);
                        current_measure =
                            Some(score.parts[0].staves[current_staff].measures.len() - 1);
                        current_layer = 0;
                    }
                    b"tempo" if current_measure.is_some() => {
                        if !is_empty_event {
                            tempo_text_buffer.clear();
                            tempo_text_target =
                                Some(PendingMeiAnchor::from_event(&event, current_staff, 0).staff);
                        }
                        // `@mm` counts `@mm.unit` beats (a half note is 2, dotted with
                        // `@mm.dots`); acorde keeps quarter-note beats per minute.
                        let unit = attr(&event, b"mm.unit")
                            .and_then(|value| value.trim().parse::<f64>().ok())
                            .filter(|unit| *unit > 0.0)
                            .unwrap_or(4.0);
                        let dots = attr(&event, b"mm.dots")
                            .and_then(|value| value.trim().parse::<i32>().ok())
                            .unwrap_or(0)
                            .clamp(0, 3);
                        let quarters = 4.0 / unit * (2.0 - 0.5f64.powi(dots));
                        if let Some(bpm) = attr(&event, b"mm")
                            .or_else(|| attr(&event, b"midi.bpm"))
                            .and_then(|value| value.trim().parse::<f64>().ok())
                            .map(|value| (value * quarters).round())
                            .filter(|value| (1.0..=999.0).contains(value))
                            && let Some(measure_index) = current_measure
                        {
                            let staff =
                                PendingMeiAnchor::from_event(&event, current_staff, 0).staff;
                            if let Some(measure) = score.parts[0]
                                .staves
                                .get_mut(staff)
                                .and_then(|staff| staff.measures.get_mut(measure_index))
                            {
                                measure.tempo = Some(bpm as u16);
                            }
                        }
                    }
                    b"layer" if current_measure.is_some() => {
                        in_layer = !is_empty_event;
                        current_layer = attr(&event, b"n")
                            .and_then(|value| value.parse::<usize>().ok())
                            .unwrap_or(1)
                            .saturating_sub(1)
                            .min(3);
                    }
                    b"dynam" if current_measure.is_some() && !is_empty_event => {
                        in_dynamic = true;
                        dynamic_text.clear();
                        dynam_text_target = Some((
                            attr(&event, b"place"),
                            PendingMeiAnchor::from_event(&event, current_staff, 0).staff,
                        ));
                        dynam_anchor = (!in_layer)
                            .then(|| {
                                current_measure.map(|measure| {
                                    PendingMeiAnchor::from_event(&event, current_staff, measure)
                                })
                            })
                            .flatten()
                            .filter(PendingMeiAnchor::is_anchored);
                    }
                    b"hairpin" if current_measure.is_some() => {
                        let kind = match attr(&event, b"form").as_deref() {
                            Some("cres") => Some(HairpinKind::Crescendo),
                            Some("dim") | Some("decres") => Some(HairpinKind::Decrescendo),
                            _ => None,
                        };
                        if let (Some(kind), Some(measure)) = (kind, current_measure) {
                            pending_hairpins.push((
                                PendingMeiAnchor::from_event(&event, current_staff, measure),
                                kind,
                                match attr(&event, b"place").as_deref() {
                                    Some("above") => Some(true),
                                    Some("below") => Some(false),
                                    _ => None,
                                },
                            ));
                        }
                    }
                    b"syl" if current_measure.is_some() && !is_empty_event => {
                        in_syllable = true;
                        syllable_text.clear();
                        syllable_wordpos = attr(&event, b"wordpos");
                        syllable_extender = attr(&event, b"con").as_deref() == Some("u");
                    }
                    b"ornam" if current_measure.is_some() && !is_empty_event => {
                        in_ornament = true;
                        ornament_text.clear();
                    }
                    b"harm" if current_measure.is_some() && !is_empty_event => {
                        in_harm = true;
                        harm_text.clear();
                        harm_start_id = attr(&event, b"startid");
                        harm_end_id = attr(&event, b"endid");
                        harm_tstamp =
                            attr(&event, b"tstamp").and_then(|value| parse_mei_timestamp(&value));
                        harm_tstamp2 = attr(&event, b"tstamp2");
                        harm_placement = attr(&event, b"place");
                        harm_extender = attr(&event, b"extender")
                            .as_deref()
                            .is_some_and(|value| matches!(value, "true" | "1"));
                        harm_degree = attr(&event, b"deg");
                        harm_function = attr(&event, b"func");
                        harm_type = attr(&event, b"type");
                        harm_chord_ref = attr(&event, b"chordref");
                    }
                    b"fb" if current_measure.is_some() && !is_empty_event => {
                        in_figured_bass = true;
                        figured_bass_text.clear();
                        figured_bass_figures.clear();
                    }
                    b"f" if in_figured_bass && !is_empty_event => {
                        in_figured_bass_figure = true;
                        figured_bass_figure_text.clear();
                        figured_bass_figure_extender = attr(&event, b"extender")
                            .is_some_and(|value| value.eq_ignore_ascii_case("true"));
                    }
                    b"reh" if current_measure.is_some() && !is_empty_event => {
                        in_rehearsal = true;
                        rehearsal_text.clear();
                    }
                    b"dir" if current_measure.is_some() && !is_empty_event => {
                        in_direction = true;
                        direction_text.clear();
                        direction_style = attr(&event, b"type")
                            .as_deref()
                            .and_then(parse_mei_text_style)
                            .map(|style| {
                                (style, attr(&event, b"place"), {
                                    PendingMeiAnchor::from_event(&event, current_staff, 0).staff
                                })
                            });
                        // An untyped `<dir>` (Verovio's MusicXML words) is expression text on
                        // the staff it names.
                        direction_untyped = direction_style.is_none().then(|| {
                            (
                                attr(&event, b"place"),
                                PendingMeiAnchor::from_event(&event, current_staff, 0).staff,
                            )
                        });
                    }
                    b"slur" if current_measure.is_some() => {
                        if let (Some(start), Some(end)) =
                            (attr(&event, b"startid"), attr(&event, b"endid"))
                        {
                            pending_slurs.push((start, end));
                        }
                    }
                    b"octave" if current_measure.is_some() => {
                        if let Some(ottava) = parse_ottava(&event) {
                            pending_ottavas.push(ottava);
                        }
                    }
                    b"tie" if current_measure.is_some() => {
                        if let (Some(start), Some(end)) =
                            (attr(&event, b"startid"), attr(&event, b"endid"))
                        {
                            pending_ties.push((start, end));
                        }
                    }
                    b"pedal" if current_measure.is_some() => {
                        if let Some(pedal) = parse_pedal(&event) {
                            pending_pedals.push(pedal);
                        }
                    }
                    b"artic" if current_measure.is_some() => {
                        let values = attr(&event, b"artic")
                            .iter()
                            .flat_map(|value| value.split_whitespace())
                            .filter_map(parse_articulation)
                            .collect::<Vec<_>>();
                        let target = (note_element_depth > 0)
                            .then_some(current_measure)
                            .flatten()
                            .and_then(|measure_index| {
                                score.parts[0].staves[current_staff].measures[measure_index].voices
                                    [current_layer]
                                    .last_mut()
                            });
                        match target {
                            Some(note) => {
                                for value in values {
                                    push_articulation(note, value);
                                }
                            }
                            None => pending_articulations.extend(values),
                        }
                    }
                    b"arpeg" if current_measure.is_some() && !in_layer => {
                        if let Some(measure) = current_measure {
                            let mut anchor =
                                PendingMeiAnchor::from_event(&event, current_staff, measure);
                            if anchor.start_id.is_none() {
                                anchor.start_id = attr(&event, b"plist").and_then(|list| {
                                    list.split_whitespace().next().map(str::to_string)
                                });
                            }
                            let up = attr(&event, b"order").as_deref() != Some("down");
                            if anchor.is_anchored()
                                && attr(&event, b"order").as_deref() != Some("nonarp")
                            {
                                pending_arpeggios.push((anchor, up));
                            }
                        }
                    }
                    element @ (b"fermata" | b"trill" | b"mordent" | b"turn" | b"breath"
                    | b"caesura")
                        if current_measure.is_some() && !in_layer =>
                    {
                        if let (Some(mark), Some(measure)) = (
                            parse_mei_mark(element, attr(&event, b"form").as_deref()),
                            current_measure,
                        ) {
                            let anchor =
                                PendingMeiAnchor::from_event(&event, current_staff, measure);
                            if anchor.is_anchored() {
                                pending_marks.push((anchor, mark));
                            }
                        }
                    }
                    b"beam" if current_measure.is_some() && in_layer && !is_empty_event => {
                        if let Some(measure_index) = current_measure {
                            beam_starts.push(
                                score.parts[0].staves[current_staff].measures[measure_index].voices
                                    [current_layer]
                                    .len(),
                            );
                        }
                    }
                    b"tuplet" if current_measure.is_some() => {
                        current_tuplet = Some(parse_tuplet(&event).ok_or_else(|| {
                            Error::Xml("MEI tuplet requires positive num and numbase".into())
                        })?);
                    }
                    b"barLine" if current_measure.is_some() => {
                        if let Some((left, right)) =
                            attr(&event, b"form").and_then(|value| parse_barline(&value))
                            && let Some(measure_index) = current_measure
                        {
                            let measure =
                                &mut score.parts[0].staves[current_staff].measures[measure_index];
                            if let Some(left) = left {
                                measure.barline_left = left;
                            }
                            if let Some(right) = right {
                                measure.barline_right = right;
                            }
                        }
                    }
                    b"mRest"
                        if in_layer
                            && current_measure.is_some_and(|measure_index| {
                                score.parts[0].staves[current_staff].measures[measure_index].voices
                                    [current_layer]
                                    .is_empty()
                            }) =>
                    {
                        // A layer's measure rest is a lone whole rest in the canonical model (the
                        // same convention as MusicXML measure rests), so ids and fermatas attach.
                        if let Some(measure_index) = current_measure {
                            let voice = &mut score.parts[0].staves[current_staff].measures
                                [measure_index]
                                .voices[current_layer];
                            if let Some(id) =
                                attr(&event, b"xml:id").or_else(|| attr(&event, b"id"))
                            {
                                note_ids.insert(
                                    id.trim_start_matches('#').to_string(),
                                    (current_staff, measure_index, current_layer, voice.len()),
                                );
                            }
                            let mut rest = Note::rest(Duration::Whole);
                            rest.hidden = attr(&event, b"visible").as_deref() == Some("false");
                            rest.articulations.append(&mut pending_articulations);
                            voice.push(rest);
                            note_count += 1;
                        }
                    }
                    b"mRest" | b"multiRest" if current_measure.is_some() => {
                        if let Some(measure_index) = current_measure {
                            let count: u8 = if event.name().as_ref() == b"mRest" {
                                1
                            } else {
                                attr(&event, b"num")
                                    .and_then(|value| value.parse::<u8>().ok())
                                    .filter(|count| *count > 0)
                                    .unwrap_or(1)
                            };
                            score.parts[0].staves[current_staff].measures[measure_index]
                                .multi_rest_count = Some(count);
                        }
                    }
                    b"chord" | b"tabGrp" if current_measure.is_some() && !is_empty_event => {
                        open_chord = Some(event.to_owned());
                        chord_started = false;
                        note_element_depth += 1;
                    }
                    b"accid" if note_element_depth > 0 => {
                        // `<accid>` child element: the form Verovio and MuseScore write.
                        let alter = match attr(&event, b"accid.ges")
                            .or_else(|| attr(&event, b"accid"))
                            .as_deref()
                        {
                            Some("s") => Some((1, 0)),
                            Some("f") => Some((-1, 0)),
                            Some("ss") | Some("x") => Some((2, 0)),
                            Some("ff") => Some((-2, 0)),
                            Some("n") => Some((0, 0)),
                            Some("qs") => Some((0, 50)),
                            Some("qf") => Some((0, -50)),
                            _ => None,
                        };
                        // Its role: cautionary, editorial or enclosed in parentheses/brackets.
                        let display = if attr(&event, b"enclose").is_some() {
                            AccidentalDisplay::Parenthesized
                        } else {
                            match attr(&event, b"func").as_deref() {
                                Some("caution") => AccidentalDisplay::Cautionary,
                                Some("edit") => AccidentalDisplay::Editorial,
                                _ if attr(&event, b"accid").is_some() => {
                                    AccidentalDisplay::Explicit
                                }
                                _ => AccidentalDisplay::Auto,
                            }
                        };
                        if let (Some((alter, cents)), Some(measure_index)) =
                            (alter, current_measure)
                            && let Some(note) = score.parts[0].staves[current_staff].measures
                                [measure_index]
                                .voices[current_layer]
                                .last_mut()
                            && let Some(index) = note.pitches.len().checked_sub(1)
                        {
                            note.pitches[index].alter = alter;
                            note.pitches[index].microtone_cents = cents;
                            if display != AccidentalDisplay::Auto {
                                note.set_accidental_display(index, display);
                            }
                        }
                    }
                    b"verse" => {
                        current_verse = attr(&event, b"n")
                            .and_then(|value| value.parse::<u8>().ok())
                            .unwrap_or(1);
                    }
                    b"note" | b"rest" | b"space" => {
                        if !is_empty_event {
                            note_element_depth += 1;
                        }
                        let in_chord = open_chord.is_some();
                        let started = chord_started;
                        if in_chord {
                            chord_started = true;
                        }
                        parse_mei_note_event(
                            &event,
                            MeiNoteContext {
                                score: &mut score,
                                current_staff,
                                current_measure,
                                current_layer,
                                note_count: &mut note_count,
                                pending_dynamic: &mut pending_dynamic,
                                pending_lyric: &mut pending_lyric,
                                pending_articulations: &mut pending_articulations,
                                current_tuplet: &current_tuplet,
                                note_ids: &mut note_ids,
                                pitch_ids: &mut pitch_ids,
                                chord: open_chord.as_ref(),
                                chord_started: started,
                                ppq: staff_ppq.get(&current_staff).copied().or(score_ppq),
                            },
                        )?;
                    }
                    _ => {}
                }
            }
            Ok(Event::DocType(_)) => {
                return Err(Error::Xml("DOCTYPE declarations are not allowed".into()));
            }
            Ok(Event::Text(event)) if in_layout_label => {
                layout_label_text.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::Text(event)) if in_title => {
                title.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::Text(event)) if tempo_text_target.is_some() => {
                tempo_text_buffer.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::Text(event)) if in_dynamic => {
                dynamic_text.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::Text(event)) if in_syllable => {
                syllable_text.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::Text(event)) if in_ornament => {
                ornament_text.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::Text(event)) if in_harm => {
                harm_text.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::Text(event)) if in_figured_bass_figure => {
                figured_bass_figure_text.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::Text(event)) if in_figured_bass => {
                figured_bass_text.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::Text(event)) if in_rehearsal => {
                rehearsal_text.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::Text(event)) if in_direction => {
                direction_text.push_str(&String::from_utf8_lossy(event.as_ref()));
            }
            Ok(Event::End(event)) => match event.name().as_ref() {
                b"label" if in_layout_label => {
                    in_layout_label = false;
                    let text = layout_label_text.trim().to_string();
                    if !text.is_empty()
                        && let Some(group) = layout_stack.last_mut()
                    {
                        match group.children.last_mut() {
                            Some(MeiLayoutNode::Staff { label, .. })
                                if layout_label_in_staff_def && label.is_none() =>
                            {
                                *label = Some(text);
                            }
                            _ if group.label.is_none() => group.label = Some(text),
                            _ => {}
                        }
                    }
                }
                b"staffDef" => {
                    layout_label_in_staff_def = false;
                    if let Some(staff_index) = open_staff_def.take()
                        && !staff_def_tuning.is_empty()
                        && let Some(staff) = score.parts[0].staves.get_mut(staff_index)
                    {
                        // Course 1 is the highest string; acorde orders tuning low to high.
                        staff_def_tuning.sort_by_key(|(course, _)| std::cmp::Reverse(*course));
                        let tuning_midi = staff_def_tuning
                            .drain(..)
                            .map(|(_, midi)| midi)
                            .collect::<Vec<_>>();
                        staff.tablature = Some(acorde_core::TablatureConfig {
                            lines: open_staff_def_lines
                                .unwrap_or(tuning_midi.len() as u8)
                                .max(1),
                            tuning_midi,
                            capo: 0,
                        });
                    }
                }
                b"scoreDef" => in_score_def = false,
                b"staffGrp" => {
                    if layout_root.is_none()
                        && let Some(group) = layout_stack.pop()
                    {
                        if let Some(parent) = layout_stack.last_mut() {
                            parent.children.push(MeiLayoutNode::Group(group));
                        } else {
                            layout_root = Some(group);
                        }
                    }
                    staff_grp_depth = staff_grp_depth.saturating_sub(1);
                    if staff_grp_depth > 0
                        && let Some((members, symbol, barlines_connect, explicit)) =
                            open_staff_groups.pop()
                        && let (Some(first_staff), Some(last_staff)) =
                            (members.iter().min(), members.iter().max())
                        && first_staff < last_staff
                    {
                        staff_groups.push(StaffGroup {
                            first_staff: *first_staff,
                            last_staff: *last_staff,
                            symbol,
                            barlines_connect,
                        });
                        staff_group_explicit.push(explicit);
                    }
                }
                b"chordDef" => {
                    if let Some(definition) = current_chord_definition.take() {
                        score.chord_definitions.push(definition);
                    }
                }
                b"title" => in_title = false,
                b"tempo" => {
                    let text = tempo_text_buffer
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    if let (Some(staff), Some(measure_index)) =
                        (tempo_text_target.take(), current_measure)
                        && !text.is_empty()
                        && let Some(measure) = score.parts[0]
                            .staves
                            .get_mut(staff)
                            .and_then(|staff| staff.measures.get_mut(measure_index))
                    {
                        measure.tempo_text.get_or_insert(text);
                    }
                }
                b"dynam" => {
                    let dynamic = parse_dynamic(&dynamic_text);
                    let text = dynamic_text.trim();
                    if dynamic.is_none()
                        && !text.is_empty()
                        && let (Some((placement, staff)), Some(measure_index)) =
                            (dynam_text_target.take(), current_measure)
                        && let Some(measure) = score.parts[0]
                            .staves
                            .get_mut(staff)
                            .and_then(|staff| staff.measures.get_mut(measure_index))
                    {
                        // Words in a `<dynam>` (Verovio writes cresc. and dim. there).
                        measure.texts.push({
                            let mut value =
                                StyledText::new(TextStyle::Expression, text.to_string());
                            value.placement = placement;
                            value
                        });
                    }
                    match (dynam_anchor.take(), dynamic) {
                        (Some(anchor), Some(dynamic)) => pending_dynams.push((anchor, dynamic)),
                        (_, dynamic) => pending_dynamic = dynamic,
                    }
                    in_dynamic = false;
                }
                b"layer" => {
                    in_layer = false;
                    beam_starts.clear();
                }
                b"beam" => {
                    // Only the outermost <beam> defines the group; inner ones are sub-beams.
                    if let Some(first) = beam_starts.pop()
                        && beam_starts.is_empty()
                        && let Some(measure_index) = current_measure
                    {
                        let voice = &mut score.parts[0].staves[current_staff].measures
                            [measure_index]
                            .voices[current_layer];
                        let last = voice.len();
                        if last >= first + 2 {
                            for (offset, note) in voice[first..last].iter_mut().enumerate() {
                                note.beam = if offset == 0 {
                                    BeamState::Begin
                                } else if first + offset + 1 == last {
                                    BeamState::End
                                } else {
                                    BeamState::Continue
                                };
                            }
                        }
                    }
                }
                b"syl" => {
                    if !syllable_text.trim().is_empty() {
                        let lyric = acorde_core::Lyric {
                            placement_above: None,
                            text: syllable_text.trim().to_string(),
                            syllabic: match syllable_wordpos.as_deref() {
                                Some("i") => "begin",
                                Some("m") => "middle",
                                Some("t") => "end",
                                _ => "single",
                            }
                            .to_string(),
                            extend: syllable_extender,
                        };
                        let target = (note_element_depth > 0)
                            .then_some(current_measure)
                            .flatten()
                            .and_then(|measure_index| {
                                score.parts[0].staves[current_staff].measures[measure_index].voices
                                    [current_layer]
                                    .last_mut()
                            });
                        match target {
                            Some(note) => attach_mei_verse(note, current_verse, lyric),
                            None => pending_lyric = Some(lyric),
                        }
                    }
                    in_syllable = false;
                }
                b"verse" => current_verse = 1,
                b"chord" | b"tabGrp" if open_chord.is_some() => {
                    open_chord = None;
                    chord_started = false;
                    note_element_depth = note_element_depth.saturating_sub(1);
                }
                b"note" | b"rest" | b"space" => {
                    note_element_depth = note_element_depth.saturating_sub(1);
                }
                b"ornam" => {
                    if let Some(ornament) = parse_ornament(&ornament_text) {
                        pending_articulations.push(ornament);
                    }
                    in_ornament = false;
                }
                b"harm" => {
                    if let Some(measure_index) = current_measure {
                        let text = harm_text.trim();
                        if !text.is_empty() {
                            let start_id = harm_start_id.take();
                            if let Some(chord) = parse_chord_label(text) {
                                pending_harm_symbols.push(PendingHarmSymbol {
                                    start_id,
                                    end_id: harm_end_id.take(),
                                    timestamp: harm_tstamp,
                                    end_timestamp: harm_tstamp2.clone(),
                                    chord: {
                                        let mut value = chord;
                                        value.placement = harm_placement.clone();
                                        value.extender = harm_extender;
                                        value.harmonic_degree = harm_degree.clone();
                                        value.harmony_function = harm_function.clone();
                                        value.harmony_type = harm_type.clone();
                                        value.chord_ref = harm_chord_ref.clone();
                                        value.written = None;
                                        value
                                    },
                                    label: text.to_string(),
                                    staff: current_staff,
                                    measure: measure_index,
                                });
                            } else {
                                score.parts[0].staves[current_staff].measures[measure_index]
                                    .texts
                                    .push(StyledText::new(
                                        TextStyle::ChordSymbol,
                                        text.to_string(),
                                    ));
                            }
                        }
                    }
                    harm_start_id = None;
                    harm_end_id = None;
                    harm_tstamp = None;
                    harm_tstamp2 = None;
                    harm_placement = None;
                    harm_extender = false;
                    harm_degree = None;
                    harm_function = None;
                    harm_type = None;
                    harm_chord_ref = None;
                    in_harm = false;
                }
                b"fb" => {
                    if let Some(measure_index) = current_measure {
                        let text = if figured_bass_figures.is_empty() {
                            figured_bass_text.trim().to_string()
                        } else {
                            figured_bass_figures
                                .iter()
                                .map(mei_figured_bass_display_text)
                                .collect::<Vec<_>>()
                                .join(" ")
                        };
                        if !text.is_empty() {
                            let measure =
                                &mut score.parts[0].staves[current_staff].measures[measure_index];
                            measure
                                .texts
                                .push(StyledText::new(TextStyle::FiguredBass, text));
                            if !figured_bass_figures.is_empty() {
                                measure.figured_bass = figured_bass_figures.clone();
                            }
                        }
                    }
                    figured_bass_text.clear();
                    figured_bass_figures.clear();
                    in_figured_bass = false;
                }
                b"f" if in_figured_bass_figure => {
                    let number = figured_bass_figure_text.trim();
                    if !number.is_empty() {
                        figured_bass_figures.push(parse_mei_figured_bass_figure(
                            number,
                            figured_bass_figure_extender,
                        ));
                    }
                    figured_bass_figure_text.clear();
                    figured_bass_figure_extender = false;
                    in_figured_bass_figure = false;
                }
                b"reh" => {
                    if let Some(measure_index) = current_measure {
                        let text = rehearsal_text.trim();
                        if !text.is_empty() {
                            score.parts[0].staves[current_staff].measures[measure_index]
                                .rehearsal = Some(text.to_string());
                        }
                    }
                    in_rehearsal = false;
                }
                b"dir" => {
                    if let (Some(measure_index), Some((style, placement, staff))) =
                        (current_measure, direction_style.take())
                    {
                        let text = direction_text.trim();
                        if !text.is_empty()
                            && let Some(measure) = score.parts[0]
                                .staves
                                .get_mut(staff)
                                .and_then(|staff| staff.measures.get_mut(measure_index))
                        {
                            measure.texts.push({
                                let mut value = StyledText::new(style, text.to_string());
                                value.placement = placement;
                                value
                            });
                        }
                    } else if let Some(measure_index) = current_measure {
                        let text = direction_text.trim();
                        let (placement, staff) =
                            direction_untyped.take().unwrap_or((None, current_staff));
                        if !text.is_empty() {
                            if let Some(navigation) = navigation_mark(text) {
                                score.parts[0].staves[current_staff].measures[measure_index]
                                    .navigation = Some(navigation.to_string());
                            } else if let Some(measure) = score.parts[0]
                                .staves
                                .get_mut(staff)
                                .and_then(|staff| staff.measures.get_mut(measure_index))
                            {
                                // The first is the bar's expression text (what export writes
                                // back as an untyped `<dir>`); further ones are styled texts.
                                if measure.expression_text.is_none() {
                                    measure.expression_text = Some(text.to_string());
                                } else {
                                    measure.texts.push({
                                        let mut value = StyledText::new(
                                            TextStyle::Expression,
                                            text.to_string(),
                                        );
                                        value.placement = placement;
                                        value
                                    });
                                }
                            }
                        }
                    }
                    in_direction = false;
                }
                b"tuplet" => current_tuplet = None,
                b"measure" => {
                    if open_ending.is_some() && current_measure.is_some() {
                        ending_first_measure = ending_first_measure.or(current_measure);
                        ending_last_measure = current_measure;
                    }
                    current_measure = None;
                }
                // An ending spans the bars it encloses: a volta on the first staff.
                b"ending" => {
                    if let (Some(number), Some(first), Some(last)) = (
                        open_ending.take(),
                        ending_first_measure,
                        ending_last_measure,
                    ) && let Some(staff) = score.parts[0].staves.first_mut()
                    {
                        let passes = std::mem::take(&mut open_ending_passes);
                        let kind = |value: &str| acorde_core::VoltaBracket {
                            number,
                            kind: value.to_string(),
                            numbers: passes.clone(),
                        };
                        if first == last {
                            if let Some(measure) = staff.measures.get_mut(first) {
                                measure.volta = Some(kind("begin_end"));
                            }
                        } else {
                            if let Some(measure) = staff.measures.get_mut(first) {
                                measure.volta = Some(kind("begin"));
                            }
                            if let Some(measure) = staff.measures.get_mut(last) {
                                measure.volta = Some(kind("end"));
                            }
                        }
                    }
                }
                b"staff" => current_staff = 0,
                _ => {}
            },
            Ok(Event::Eof) => {
                if let Some(definition) = current_chord_definition.take() {
                    score.chord_definitions.push(definition);
                }
                break;
            }
            Err(error) => return Err(Error::Xml(error.to_string())),
            _ => {}
        }
        buf.clear();
    }
    if note_count == 0
        || !score.parts[0]
            .staves
            .iter()
            .any(|staff| !staff.measures.is_empty())
    {
        return Err(Error::Empty);
    }
    apply_mei_slurs(&mut score, &note_ids, pending_slurs);
    for (start, end) in pending_ties {
        // `<tie>` control events (Verovio's form of @tie) set the note-level tie flags.
        // A tie from or to one note of a chord ties that pitch only.
        for (id, is_start) in [(start, true), (end, false)] {
            let id = id.trim_start_matches('#');
            if let Some(&location) = note_ids.get(id)
                && let Some(note) = mei_note_mut(&mut score, location)
            {
                match pitch_ids.get(id) {
                    Some(&index) if index < note.pitches.len() => {
                        let mut starts = note.pitch_tie_starts_or_uniform();
                        let mut ends = note.pitch_tie_ends_or_uniform();
                        if is_start {
                            starts[index] = true;
                        } else {
                            ends[index] = true;
                        }
                        note.set_pitch_ties(&starts, &ends);
                    }
                    _ if is_start => note.tie_start = true,
                    _ => note.tie_end = true,
                }
            }
        }
    }
    apply_mei_ottavas(&mut score, &note_ids, pending_ottavas);
    apply_mei_pedals(&mut score, &note_ids, pending_pedals);
    apply_mei_control_events(&mut score, &note_ids, pending_dynams, pending_hairpins);
    for (anchor, up) in pending_arpeggios {
        if let Some(location) = anchor.start(&score, &note_ids)
            && let Some(note) = mei_note_mut(&mut score, location)
        {
            note.arpeggiate = Some(up);
        }
    }
    for (anchor, mark) in pending_marks {
        if let Some(location) = anchor.start(&score, &note_ids)
            && let Some(note) = mei_note_mut(&mut score, location)
        {
            push_articulation(note, mark);
        }
    }
    for measure_index in measure_changes {
        let Some((time, key, left, right)) = score.parts[0].staves[0]
            .measures
            .get(measure_index)
            .map(|measure| {
                (
                    measure.time_sig.clone(),
                    measure.key_sig.clone(),
                    measure.barline_left.clone(),
                    measure.barline_right.clone(),
                )
            })
        else {
            continue;
        };
        for staff in score.parts[0].staves.iter_mut().skip(1) {
            if let Some(measure) = staff.measures.get_mut(measure_index) {
                if matches!(measure.barline_left, Barline::Normal) {
                    measure.barline_left = left.clone();
                }
                if matches!(measure.barline_right, Barline::Normal) {
                    measure.barline_right = right.clone();
                }
                if measure.time_sig.is_none() && !staff_time_measures.contains(&measure_index) {
                    measure.time_sig = time.clone();
                }
                if measure.key_sig.is_none() && !staff_key_measures.contains(&measure_index) {
                    measure.key_sig = key.clone();
                }
            }
        }
    }
    apply_pending_harm_symbols(&mut score, &note_ids, pending_harm_symbols);
    for staff in &mut score.parts[0].staves {
        settle_mei_mid_clefs(staff);
    }
    if !title.trim().is_empty() {
        score.metadata.title = title.trim().to_string();
    }
    score.parts[0].staff_groups = staff_groups;
    if let Some(root) = layout_root.as_ref() {
        split_mei_parts(&mut score, root, &staff_group_explicit);
    }
    // Endings belong to the whole score: every part's first staff carries them, as MusicXML
    // import gives them.
    let voltas: Vec<Option<acorde_core::VoltaBracket>> = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map(|staff| staff.measures.iter().map(|m| m.volta.clone()).collect())
        .unwrap_or_default();
    if voltas.iter().any(Option::is_some) {
        for part in score.parts.iter_mut().skip(1) {
            if let Some(staff) = part.staves.first_mut() {
                for (measure, volta) in staff.measures.iter_mut().zip(&voltas) {
                    if measure.volta.is_none() {
                        measure.volta = volta.clone();
                    }
                }
            }
        }
    }
    Ok(score)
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

/// Count labelled children, treating a labelled group as one unit without descending into it.
pub(super) fn mei_labelled_units(group: &MeiLayoutGroup) -> usize {
    group
        .children
        .iter()
        .map(|child| match child {
            MeiLayoutNode::Staff { label, .. } => usize::from(label.is_some()),
            MeiLayoutNode::Group(inner) if inner.label.is_some() => 1,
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
                if inner.label.is_some() || mei_labelled_units(inner) < 2 =>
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
    if !mei_has_label(root) {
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
        std::cmp::Ordering::Less => format!("{}f", -key.fifths),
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

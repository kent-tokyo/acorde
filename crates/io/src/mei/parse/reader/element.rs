use super::*;

impl MeiReader {
    /// An opening or self-closing element.
    pub(crate) fn on_element(
        &mut self,
        event: BytesStart<'_>,
        is_empty_event: bool,
    ) -> Result<(), Error> {
        self.element_count += 1;
        if self.element_count > MAX_MEI_ELEMENTS {
            return Err(Error::Xml("MEI document has too many elements".into()));
        }
        if let Some(symbol) = attr(&event, "meter.sym").or_else(|| {
            (event.name().as_ref() == "meterSig")
                .then(|| attr(&event, "sym"))
                .flatten()
        }) {
            self.pending_time_symbol = match symbol.as_str() {
                "common" => Some(acorde_core::TimeSymbol::Common),
                "cut" => Some(acorde_core::TimeSymbol::Cut),
                _ => None,
            };
        }
        match event.name().as_ref() {
            "title" if !is_empty_event => self.in_title = true,
            "instrDef" if self.layout.layout_root.is_none() => {
                if let (Some(midi), Some(group)) = (
                    parse_mei_instr_def(&event),
                    self.layout.layout_stack.last_mut(),
                ) {
                    match group.children.last_mut() {
                        Some(MeiLayoutNode::Staff { midi: slot, .. })
                            if self.layout.layout_label_in_staff_def =>
                        {
                            *slot = Some(midi);
                        }
                        _ if group.midi.is_none() => group.midi = Some(midi),
                        _ => {}
                    }
                }
            }
            "label"
                if self.layout.layout_root.is_none()
                    && !self.layout.layout_stack.is_empty()
                    && !is_empty_event =>
            {
                self.layout.in_layout_label = true;
                self.layout.layout_label_text.clear();
            }
            "staffGrp" => {
                if self.layout.layout_root.is_none() && !is_empty_event {
                    self.layout.layout_stack.push(MeiLayoutGroup {
                        label: attr(&event, "label"),
                        midi: None,
                        children: Vec::new(),
                    });
                }
                if self.layout.staff_grp_depth > 0 {
                    self.layout.open_staff_groups.push((
                        Vec::new(),
                        parse_staff_group_symbol(attr(&event, "symbol")),
                        attr(&event, "bar.thru")
                            .is_some_and(|value| value.eq_ignore_ascii_case("true")),
                        attr(&event, "symbol").is_some() || attr(&event, "bar.thru").is_some(),
                    ));
                }
                self.layout.staff_grp_depth = self.layout.staff_grp_depth.saturating_add(1);
            }
            "section" => self.in_section = true,
            "sb" | "pb" if self.current_measure.is_none() => {
                let page = event.name().as_ref() == "pb";
                if let Some(measure) = self.score.parts[0]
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
            "scoreDef" if self.in_section => {
                self.layout.in_score_def = !is_empty_event;
                // A mid-piece scoreDef changes meter/key from the next measure on.
                if let Some(time_signature) =
                    parse_meter(attr(&event, "meter.count"), attr(&event, "meter.unit"))
                {
                    self.pending_time_change = Some(time_signature);
                }
                if let Some(key_signature) = attr(&event, "keysig")
                    .or_else(|| attr(&event, "key.sig"))
                    .and_then(|value| parse_key_signature(&value))
                    .map(|key| with_mode(key, &event))
                {
                    self.pending_key_change = Some(key_signature);
                }
            }
            "scoreDef" => {
                self.layout.in_score_def = !is_empty_event;
                self.score_ppq = attr(&event, "ppq")
                    .and_then(|value| value.parse::<u32>().ok())
                    .filter(|ppq| *ppq > 0);
                if let Some(time_signature) =
                    parse_meter(attr(&event, "meter.count"), attr(&event, "meter.unit"))
                {
                    self.default_time_signature = time_signature.clone();
                    self.score.settings.time_signature = time_signature;
                }
                if let Some(key_signature) = attr(&event, "keysig")
                    .or_else(|| attr(&event, "key.sig"))
                    .and_then(|value| parse_key_signature(&value))
                    .map(|key| with_mode(key, &event))
                {
                    self.score.settings.key_signature = key_signature;
                }
                if let Some(clef) = parse_clef(&event, "clef.") {
                    self.score.parts[0].staves[0].clef = clef;
                }
            }
            "chordDef" => {
                if let Some(previous) = self.harm.current_chord_definition.take() {
                    self.score.chord_definitions.push(previous);
                }
                let definition = {
                    let mut value = ChordDefinition::default();
                    value.id = attr(&event, "xml:id").or_else(|| attr(&event, "id"));
                    value.label = attr(&event, "label");
                    value.kind = attr(&event, "type");
                    value.fret_position = attr(&event, "tab.pos")
                        .or_else(|| attr(&event, "pos"))
                        .and_then(|value| value.parse::<u32>().ok());
                    value.tab_strings = attr(&event, "tab.strings");
                    value.tab_courses = attr(&event, "tab.courses");
                    value
                };
                self.harm.current_chord_definition = Some(definition);
            }
            "chordMember" => {
                if let Some(definition) = self.harm.current_chord_definition.as_mut() {
                    definition.members.push(parse_mei_chord_member(&event));
                }
            }
            "barre" => {
                if let Some(definition) = self.harm.current_chord_definition.as_mut() {
                    definition.barres.push({
                        let mut value = ChordBarre::default();
                        value.start_member = attr(&event, "startid");
                        value.end_member = attr(&event, "endid");
                        value.fret = attr(&event, "fret")
                            .or_else(|| attr(&event, "tab.fret"))
                            .and_then(|value| value.parse::<u16>().ok());
                        value.label = attr(&event, "label");
                        value.kind = attr(&event, "type");
                        value
                    });
                }
            }
            "staffDef" => {
                self.element_staff_def(&event, is_empty_event)?;
            }
            // MEI 5 / Verovio form: <clef>, <keySig>, <meterSig> as scoreDef/staffDef
            // children instead of attributes.
            "clef" if !self.in_layer && self.layout.open_staff_def.is_some() => {
                if let (Some(staff_index), Some(clef)) =
                    (self.layout.open_staff_def, parse_clef(&event, ""))
                {
                    if self.in_section {
                        self.pending_clef_changes.push((staff_index, clef));
                    } else if let Some(staff) = self.score.parts[0].staves.get_mut(staff_index) {
                        staff.clef = clef;
                    }
                }
            }
            "course" if self.layout.open_staff_def.is_some() => {
                if let (Some(course), Ok(pitch)) = (
                    attr(&event, "n").and_then(|value| value.parse::<u8>().ok()),
                    parse_mei_pitch(&event),
                ) {
                    self.layout.staff_def_tuning.push((course, pitch.to_midi()));
                }
            }
            "keySig"
                if !self.in_layer
                    && (self.layout.in_score_def || self.layout.open_staff_def.is_some()) =>
            {
                if let Some(key_signature) = attr(&event, "sig")
                    .or_else(|| attr(&event, "keysig"))
                    .and_then(|value| parse_key_signature(&value))
                    .map(|key| with_mode(key, &event))
                {
                    if let Some(staff_index) = self.layout.open_staff_def {
                        note_mei_staff_key(
                            &mut self.score.settings.key_signature,
                            &mut self.pending_staff_keys,
                            (staff_index, self.in_section),
                            key_signature,
                        );
                    } else if self.in_section {
                        self.pending_key_change = Some(key_signature);
                    } else {
                        self.score.settings.key_signature = key_signature;
                    }
                }
            }
            "meterSig"
                if !self.in_layer
                    && (self.layout.in_score_def || self.layout.open_staff_def.is_some()) =>
            {
                if let Some(time_signature) =
                    parse_meter(attr(&event, "count"), attr(&event, "unit"))
                {
                    if self.in_section {
                        match self.layout.open_staff_def {
                            Some(staff_index) => {
                                self.pending_staff_times.insert(staff_index, time_signature);
                            }
                            None => self.pending_time_change = Some(time_signature),
                        }
                    } else {
                        self.default_time_signature = time_signature.clone();
                        self.score.settings.time_signature = time_signature;
                    }
                }
            }
            "clef" if self.in_layer => {
                if let (Some(clef), Some(measure_index)) =
                    (parse_clef(&event, ""), self.current_measure)
                {
                    let measure =
                        &mut self.score.parts[0].staves[self.current_staff].measures[measure_index];
                    let offset: f64 = measure.voices[self.current_layer]
                        .iter()
                        .filter(|note| !note.is_grace)
                        .map(Note::beats)
                        .sum();
                    if offset <= 1e-9 {
                        measure.clef = Some(clef);
                    } else if let Some(offset) = acorde_core::MeasureLength::from_beats(offset) {
                        // Settled once the bar is complete: see `settle_mei_mid_clefs`.
                        measure.mid_clefs.retain(|change| change.offset != offset);
                        measure
                            .mid_clefs
                            .push(acorde_core::MidMeasureClef { offset, clef });
                    }
                }
            }
            "staff" => {
                self.element_staff(&event)?;
            }
            "ending" => {
                self.open_ending_discontinue = attr(&event, "lendsym").as_deref() == Some("none");
                self.open_ending = attr(&event, "n")
                    .or_else(|| attr(&event, "label"))
                    .and_then(|value| {
                        value
                            .chars()
                            .take_while(char::is_ascii_digit)
                            .collect::<String>()
                            .parse::<u8>()
                            .ok()
                    })
                    .or(Some(1));
                let passes = attr(&event, "label")
                    .map(|label| acorde_core::VoltaBracket::parse_passes(&label))
                    .filter(|passes| !passes.is_empty())
                    .or_else(|| {
                        attr(&event, "n").map(|n| acorde_core::VoltaBracket::parse_passes(&n))
                    })
                    .unwrap_or_default();
                self.open_ending_passes = if passes.len() > 1 { passes } else { Vec::new() };
                if let Some(first) = self.open_ending_passes.first() {
                    self.open_ending = Some(*first);
                }
                self.ending_first_measure = None;
                self.ending_last_measure = None;
            }
            "measure" => {
                self.element_measure(&event)?;
            }
            "tempo" if self.current_measure.is_some() => {
                self.element_tempo(&event, is_empty_event)?;
            }
            "layer" if self.current_measure.is_some() => {
                self.in_layer = !is_empty_event;
                self.current_layer = attr(&event, "n")
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(1)
                    .saturating_sub(1)
                    .min(3);
            }
            "dynam" if self.current_measure.is_some() && !is_empty_event => {
                self.control.in_dynamic = true;
                self.control.dynamic_text.clear();
                self.control.timed_dynamic = (attr(&event, "type").as_deref()
                    == Some("acorde-timed"))
                .then(|| {
                    let at = attr(&event, "tstamp")
                        .and_then(|value| parse_mei_timestamp(&value))
                        .map_or(0.0, |tstamp| {
                            (tstamp - 1.0) * 4.0
                                / f64::from(self.default_time_signature.denominator)
                        });
                    let staff = PendingMeiAnchor::from_event(&event, self.current_staff, 0).staff;
                    let above = attr(&event, "place").map(|place| place == "above");
                    (staff, at.max(0.0), above)
                });
                self.control.dynam_text_target = Some((
                    attr(&event, "place"),
                    PendingMeiAnchor::from_event(&event, self.current_staff, 0).staff,
                ));
                self.control.dynam_anchor = (!self.in_layer)
                    .then(|| {
                        self.current_measure.map(|measure| {
                            PendingMeiAnchor::from_event(&event, self.current_staff, measure)
                        })
                    })
                    .flatten()
                    .filter(PendingMeiAnchor::is_anchored);
            }
            "hairpin" if self.current_measure.is_some() => {
                let kind = match attr(&event, "form").as_deref() {
                    Some("cres") => Some(HairpinKind::Crescendo),
                    Some("dim") | Some("decres") => Some(HairpinKind::Decrescendo),
                    _ => None,
                };
                if let (Some(kind), Some(measure)) = (kind, self.current_measure) {
                    self.control.pending_hairpins.push((
                        PendingMeiAnchor::from_event(&event, self.current_staff, measure),
                        kind,
                        match attr(&event, "place").as_deref() {
                            Some("above") => Some(true),
                            Some("below") => Some(false),
                            _ => None,
                        },
                    ));
                }
            }
            "syl" if self.current_measure.is_some() && !is_empty_event => {
                self.note.in_syllable = true;
                self.note.syllable_text.clear();
                self.note.syllable_wordpos = attr(&event, "wordpos");
                self.note.syllable_extender = attr(&event, "con").as_deref() == Some("u");
            }
            "ornam" if self.current_measure.is_some() && !is_empty_event => {
                self.note.in_ornament = true;
                self.note.ornament_text.clear();
            }
            "harm" if self.current_measure.is_some() && !is_empty_event => {
                self.harm.in_harm = true;
                self.harm.harm_text.clear();
                self.harm.harm_start_id = attr(&event, "startid");
                self.harm.harm_end_id = attr(&event, "endid");
                self.harm.harm_tstamp =
                    attr(&event, "tstamp").and_then(|value| parse_mei_timestamp(&value));
                self.harm.harm_tstamp2 = attr(&event, "tstamp2");
                self.harm.harm_placement = attr(&event, "place");
                self.harm.harm_extender = attr(&event, "extender")
                    .as_deref()
                    .is_some_and(|value| matches!(value, "true" | "1"));
                self.harm.harm_degree = attr(&event, "deg");
                self.harm.harm_function = attr(&event, "func");
                self.harm.harm_type = attr(&event, "type");
                self.harm.harm_chord_ref = attr(&event, "chordref");
            }
            "fb" if self.current_measure.is_some() && !is_empty_event => {
                self.harm.in_figured_bass = true;
                self.harm.figured_bass_text.clear();
                self.harm.figured_bass_figures.clear();
            }
            "f" if self.harm.in_figured_bass && !is_empty_event => {
                self.harm.in_figured_bass_figure = true;
                self.harm.figured_bass_figure_text.clear();
                self.harm.figured_bass_figure_extender = attr(&event, "extender")
                    .is_some_and(|value| value.eq_ignore_ascii_case("true"));
            }
            "reh" if self.current_measure.is_some() && !is_empty_event => {
                self.control.in_rehearsal = true;
                self.control.rehearsal_text.clear();
            }
            "dir" if self.current_measure.is_some() && !is_empty_event => {
                self.control.in_direction = true;
                self.control.direction_position = attr(&event, "tstamp")
                    .and_then(|value| parse_mei_timestamp(&value))
                    .map(|tstamp| {
                        (tstamp - 1.0) * 4.0 / f64::from(self.default_time_signature.denominator)
                    })
                    .filter(|beats| *beats > 1e-9);
                self.control.direction_text.clear();
                self.control.direction_style = attr(&event, "type")
                    .as_deref()
                    .and_then(parse_mei_text_style)
                    .map(|style| {
                        (style, attr(&event, "place"), {
                            PendingMeiAnchor::from_event(&event, self.current_staff, 0).staff
                        })
                    });
                // An untyped `<dir>` (Verovio's MusicXML words) is expression text on
                // the staff it names.
                self.control.direction_untyped =
                    self.control.direction_style.is_none().then(|| {
                        (
                            attr(&event, "place"),
                            PendingMeiAnchor::from_event(&event, self.current_staff, 0).staff,
                        )
                    });
            }
            "slur" if self.current_measure.is_some() => {
                if let (Some(start), Some(end)) = (attr(&event, "startid"), attr(&event, "endid")) {
                    self.control.pending_slurs.push((start, end));
                }
            }
            "octave" if self.current_measure.is_some() => {
                if let Some(ottava) = parse_ottava(&event) {
                    self.control.pending_ottavas.push(ottava);
                }
            }
            "tie" if self.current_measure.is_some() => {
                if let (Some(start), Some(end)) = (attr(&event, "startid"), attr(&event, "endid")) {
                    self.control.pending_ties.push((start, end));
                }
            }
            "pedal" if self.current_measure.is_some() => {
                if let Some(pedal) = parse_pedal(&event) {
                    self.control.pending_pedals.push(pedal);
                }
            }
            "artic" if self.current_measure.is_some() => {
                let values = attr(&event, "artic")
                    .iter()
                    .flat_map(|value| value.split_whitespace())
                    .filter_map(parse_articulation)
                    .collect::<Vec<_>>();
                let target = (self.note.note_element_depth > 0)
                    .then_some(self.current_measure)
                    .flatten()
                    .and_then(|measure_index| {
                        self.score.parts[0].staves[self.current_staff].measures[measure_index]
                            .voices[self.current_layer]
                            .last_mut()
                    });
                match target {
                    Some(note) => {
                        for value in values {
                            push_articulation(note, value);
                        }
                    }
                    None => self.note.pending_articulations.extend(values),
                }
            }
            "arpeg" if self.current_measure.is_some() && !self.in_layer => {
                if let Some(measure) = self.current_measure {
                    let mut anchor =
                        PendingMeiAnchor::from_event(&event, self.current_staff, measure);
                    if anchor.start_id.is_none() {
                        anchor.start_id = attr(&event, "plist")
                            .and_then(|list| list.split_whitespace().next().map(str::to_string));
                    }
                    let up = attr(&event, "order").as_deref() != Some("down");
                    if anchor.is_anchored() && attr(&event, "order").as_deref() != Some("nonarp") {
                        self.control.pending_arpeggios.push((anchor, up));
                    }
                }
            }
            element @ ("fermata" | "trill" | "mordent" | "turn" | "breath" | "caesura")
                if self.current_measure.is_some() && !self.in_layer =>
            {
                if let (Some(mark), Some(measure)) = (
                    parse_mei_mark(element.as_bytes(), attr(&event, "form").as_deref()),
                    self.current_measure,
                ) {
                    let anchor = PendingMeiAnchor::from_event(&event, self.current_staff, measure);
                    if anchor.is_anchored() {
                        let inverted =
                            element == "fermata" && attr(&event, "form").as_deref() == Some("inv");
                        self.control.pending_marks.push((anchor, mark, inverted));
                    }
                }
            }
            "beam" if self.current_measure.is_some() && self.in_layer && !is_empty_event => {
                if let Some(measure_index) = self.current_measure {
                    self.note.beam_starts.push(
                        self.score.parts[0].staves[self.current_staff].measures[measure_index]
                            .voices[self.current_layer]
                            .len(),
                    );
                }
            }
            // A tuplet with neither number is one the encoder only brackets; the sounding
            // lengths in `@dur.ppq` still give its ratio.
            "tuplet"
                if self.current_measure.is_some()
                    && attr(&event, "num").is_none()
                    && attr(&event, "numbase").is_none() => {}
            "tuplet" if self.current_measure.is_some() => {
                self.note.current_tuplet = Some(parse_tuplet(&event).ok_or_else(|| {
                    Error::Xml("MEI tuplet requires positive num and numbase".into())
                })?);
            }
            "barLine" if self.current_measure.is_some() => {
                if let Some((left, right)) =
                    attr(&event, "form").and_then(|value| parse_barline(&value))
                    && let Some(measure_index) = self.current_measure
                {
                    let measure =
                        &mut self.score.parts[0].staves[self.current_staff].measures[measure_index];
                    if let Some(left) = left {
                        measure.barline_left = left;
                    }
                    if let Some(right) = right {
                        measure.barline_right = right;
                    }
                }
            }
            "mRest"
                if self.in_layer
                    && self.current_measure.is_some_and(|measure_index| {
                        self.score.parts[0].staves[self.current_staff].measures[measure_index]
                            .voices[self.current_layer]
                            .is_empty()
                    }) =>
            {
                // A layer's measure rest is a lone whole rest in the canonical model (the
                // same convention as MusicXML measure rests), so ids and fermatas attach.
                if let Some(measure_index) = self.current_measure {
                    let voice = &mut self.score.parts[0].staves[self.current_staff].measures
                        [measure_index]
                        .voices[self.current_layer];
                    if let Some(id) = attr(&event, "xml:id").or_else(|| attr(&event, "id")) {
                        self.note.note_ids.insert(
                            id.trim_start_matches('#').to_string(),
                            (
                                self.current_staff,
                                measure_index,
                                self.current_layer,
                                voice.len(),
                            ),
                        );
                    }
                    let mut rest = Note::rest(Duration::Whole);
                    rest.hidden = attr(&event, "visible").as_deref() == Some("false");
                    rest.articulations
                        .append(&mut self.note.pending_articulations);
                    voice.push(rest);
                    self.note_count += 1;
                }
            }
            "mRest" | "multiRest" if self.current_measure.is_some() => {
                if let Some(measure_index) = self.current_measure {
                    let count: u8 = if event.name().as_ref() == "mRest" {
                        1
                    } else {
                        attr(&event, "num")
                            .and_then(|value| value.parse::<u8>().ok())
                            .filter(|count| *count > 0)
                            .unwrap_or(1)
                    };
                    self.score.parts[0].staves[self.current_staff].measures[measure_index]
                        .multi_rest_count = Some(count);
                }
            }
            "chord" | "tabGrp" if self.current_measure.is_some() && !is_empty_event => {
                self.note.open_chord = Some(event.to_owned());
                self.note.chord_started = false;
                self.note.note_element_depth += 1;
            }
            "accid" if self.note.note_element_depth > 0 => {
                self.element_accid(&event)?;
            }
            "verse" => {
                self.note.current_verse = attr(&event, "n")
                    .and_then(|value| value.parse::<u8>().ok())
                    .unwrap_or(1);
            }
            "note" | "rest" | "space" => {
                self.element_note(&event, is_empty_event)?;
            }
            _ => {}
        }
        Ok(())
    }
}

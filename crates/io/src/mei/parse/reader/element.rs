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
        match event.name().as_ref() {
            b"title" if !is_empty_event => self.in_title = true,
            b"instrDef" if self.layout.layout_root.is_none() => {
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
            b"label"
                if self.layout.layout_root.is_none()
                    && !self.layout.layout_stack.is_empty()
                    && !is_empty_event =>
            {
                self.layout.in_layout_label = true;
                self.layout.layout_label_text.clear();
            }
            b"staffGrp" => {
                if self.layout.layout_root.is_none() && !is_empty_event {
                    self.layout.layout_stack.push(MeiLayoutGroup {
                        label: attr(&event, b"label"),
                        midi: None,
                        children: Vec::new(),
                    });
                }
                if self.layout.staff_grp_depth > 0 {
                    self.layout.open_staff_groups.push((
                        Vec::new(),
                        parse_staff_group_symbol(attr(&event, b"symbol")),
                        attr(&event, b"bar.thru")
                            .is_some_and(|value| value.eq_ignore_ascii_case("true")),
                        attr(&event, b"symbol").is_some() || attr(&event, b"bar.thru").is_some(),
                    ));
                }
                self.layout.staff_grp_depth = self.layout.staff_grp_depth.saturating_add(1);
            }
            b"section" => self.in_section = true,
            b"sb" | b"pb" if self.current_measure.is_none() => {
                let page = event.name().as_ref() == b"pb";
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
            b"scoreDef" if self.in_section => {
                self.layout.in_score_def = !is_empty_event;
                // A mid-piece scoreDef changes meter/key from the next measure on.
                if let Some(time_signature) =
                    parse_meter(attr(&event, b"meter.count"), attr(&event, b"meter.unit"))
                {
                    self.pending_time_change = Some(time_signature);
                }
                if let Some(key_signature) = attr(&event, b"keysig")
                    .or_else(|| attr(&event, b"key.sig"))
                    .and_then(|value| parse_key_signature(&value))
                {
                    self.pending_key_change = Some(key_signature);
                }
            }
            b"scoreDef" => {
                self.layout.in_score_def = !is_empty_event;
                self.score_ppq = attr(&event, b"ppq")
                    .and_then(|value| value.parse::<u32>().ok())
                    .filter(|ppq| *ppq > 0);
                if let Some(time_signature) =
                    parse_meter(attr(&event, b"meter.count"), attr(&event, b"meter.unit"))
                {
                    self.default_time_signature = time_signature.clone();
                    self.score.settings.time_signature = time_signature;
                }
                if let Some(key_signature) = attr(&event, b"keysig")
                    .or_else(|| attr(&event, b"key.sig"))
                    .and_then(|value| parse_key_signature(&value))
                {
                    self.score.settings.key_signature = key_signature;
                }
                if let Some(clef) = parse_clef(&event, "clef.") {
                    self.score.parts[0].staves[0].clef = clef;
                }
            }
            b"chordDef" => {
                if let Some(previous) = self.harm.current_chord_definition.take() {
                    self.score.chord_definitions.push(previous);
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
                self.harm.current_chord_definition = Some(definition);
            }
            b"chordMember" => {
                if let Some(definition) = self.harm.current_chord_definition.as_mut() {
                    definition.members.push(parse_mei_chord_member(&event));
                }
            }
            b"barre" => {
                if let Some(definition) = self.harm.current_chord_definition.as_mut() {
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
                for (members, _, _, _) in &mut self.layout.open_staff_groups {
                    members.push(staff_index);
                }
                if self.layout.layout_root.is_none()
                    && let Some(group) = self.layout.layout_stack.last_mut()
                {
                    group.children.push(MeiLayoutNode::Staff {
                        index: staff_index,
                        label: attr(&event, b"label"),
                        midi: None,
                    });
                    self.layout.layout_label_in_staff_def = !is_empty_event;
                }
                while self.score.parts[0].staves.len() <= staff_index {
                    self.score.parts[0].staves.push(Staff::new(Clef::Treble));
                }
                if let Some(ppq) = attr(&event, b"ppq")
                    .and_then(|value| value.parse::<u32>().ok())
                    .filter(|ppq| *ppq > 0)
                {
                    self.staff_ppq.insert(staff_index, ppq);
                }
                if !is_empty_event {
                    self.layout.open_staff_def = Some(staff_index);
                    self.layout.open_staff_def_lines =
                        attr(&event, b"lines").and_then(|value| value.parse::<u8>().ok());
                    self.layout.staff_def_tuning.clear();
                }
                if let Some(clef) = parse_clef(&event, "clef.") {
                    if self.in_section {
                        self.pending_clef_changes.push((staff_index, clef));
                    } else {
                        self.score.parts[0].staves[staff_index].clef = clef;
                    }
                }
                // A transposing instrument: written notes sound `trans.semi` away.
                if !self.in_section
                    && let Some(semitones) =
                        attr(&event, b"trans.semi").and_then(|value| value.parse().ok())
                {
                    self.score.parts[0].staves[staff_index].transpose_semitones = semitones;
                }
                if self.in_section
                    && let Some(time) =
                        parse_meter(attr(&event, b"meter.count"), attr(&event, b"meter.unit"))
                {
                    self.pending_staff_times.insert(staff_index, time);
                }
                if let Some(key_signature) = attr(&event, b"keysig")
                    .or_else(|| attr(&event, b"key.sig"))
                    .and_then(|value| parse_key_signature(&value))
                {
                    note_mei_staff_key(
                        &mut self.score.settings.key_signature,
                        &mut self.pending_staff_keys,
                        (staff_index, self.in_section),
                        key_signature,
                    );
                }
            }
            // MEI 5 / Verovio form: <clef>, <keySig>, <meterSig> as scoreDef/staffDef
            // children instead of attributes.
            b"clef" if !self.in_layer && self.layout.open_staff_def.is_some() => {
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
            b"course" if self.layout.open_staff_def.is_some() => {
                if let (Some(course), Ok(pitch)) = (
                    attr(&event, b"n").and_then(|value| value.parse::<u8>().ok()),
                    parse_mei_pitch(&event),
                ) {
                    self.layout.staff_def_tuning.push((course, pitch.to_midi()));
                }
            }
            b"keySig"
                if !self.in_layer
                    && (self.layout.in_score_def || self.layout.open_staff_def.is_some()) =>
            {
                if let Some(key_signature) = attr(&event, b"sig")
                    .or_else(|| attr(&event, b"keysig"))
                    .and_then(|value| parse_key_signature(&value))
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
            b"meterSig"
                if !self.in_layer
                    && (self.layout.in_score_def || self.layout.open_staff_def.is_some()) =>
            {
                if let Some(time_signature) =
                    parse_meter(attr(&event, b"count"), attr(&event, b"unit"))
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
            b"clef" if self.in_layer => {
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
            b"staff" => {
                self.current_staff = attr(&event, b"n")
                    .and_then(|value| value.parse::<usize>().ok())
                    .filter(|number| (1..=MAX_MEI_STAVES).contains(number))
                    .map_or(0, |number| number - 1);
                while self.score.parts[0].staves.len() <= self.current_staff {
                    self.score.parts[0].staves.push(Staff::new(Clef::Treble));
                }
                if let Some(measure_index) = self.current_measure {
                    while self.score.parts[0].staves[self.current_staff]
                        .measures
                        .len()
                        <= measure_index
                    {
                        let (numerator, denominator, number) = self.score.parts[0]
                            .staves
                            .first()
                            .and_then(|staff| staff.measures.get(measure_index))
                            .map(|measure| {
                                (
                                    measure.time_sig.as_ref().map_or(4, |ts| ts.numerator),
                                    measure.time_sig.as_ref().map_or(4, |ts| ts.denominator),
                                    measure.number,
                                )
                            })
                            .unwrap_or((4, 4, (measure_index + 1) as u32));
                        let mut measure = Measure::empty(numerator, denominator);
                        measure.number = number;
                        measure.voices = [vec![], vec![], vec![], vec![]];
                        self.score.parts[0].staves[self.current_staff]
                            .measures
                            .push(measure);
                    }
                    if let Some(time) =
                        parse_meter(attr(&event, b"meter.count"), attr(&event, b"meter.unit"))
                    {
                        self.score.parts[0].staves[self.current_staff].measures[measure_index]
                            .time_sig = Some(time);
                    }
                    if let Some(key) = self.pending_staff_keys.remove(&self.current_staff) {
                        self.score.parts[0].staves[self.current_staff].measures[measure_index]
                            .key_sig = Some(key);
                        self.staff_key_measures.insert(measure_index);
                    }
                    if let Some(time) = self.pending_staff_times.remove(&self.current_staff) {
                        self.score.parts[0].staves[self.current_staff].measures[measure_index]
                            .time_sig = Some(time);
                        self.staff_time_measures.insert(measure_index);
                    }
                    if let Some(position) = self
                        .pending_clef_changes
                        .iter()
                        .position(|(staff, _)| *staff == self.current_staff)
                    {
                        let (_, clef) = self.pending_clef_changes.remove(position);
                        self.score.parts[0].staves[self.current_staff].measures[measure_index]
                            .clef = Some(clef);
                    }
                }
            }
            b"ending" => {
                self.open_ending = attr(&event, b"n")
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
                        attr(&event, b"n").map(|n| acorde_core::VoltaBracket::parse_passes(&n))
                    })
                    .unwrap_or_default();
                self.open_ending_passes = if passes.len() > 1 { passes } else { Vec::new() };
                if let Some(first) = self.open_ending_passes.first() {
                    self.open_ending = Some(*first);
                }
                self.ending_first_measure = None;
                self.ending_last_measure = None;
            }
            b"measure" => {
                // Measure-level content before the first <staff> belongs to staff 1.
                self.current_staff = 0;
                if self.score.parts[0].staves[self.current_staff]
                    .measures
                    .len()
                    >= MAX_MEI_MEASURES
                {
                    return Err(Error::Xml("MEI document has too many measures".into()));
                }
                let n = attr(&event, b"n")
                    .and_then(|value| value.parse::<u32>().ok())
                    .unwrap_or(
                        (self.score.parts[0].staves[self.current_staff]
                            .measures
                            .len()
                            + 1) as u32,
                    );
                let staff_time = self.pending_staff_times.remove(&self.current_staff);
                if staff_time.is_some() {
                    self.staff_time_measures.insert(
                        self.score.parts[0].staves[self.current_staff]
                            .measures
                            .len(),
                    );
                }
                let changed_time = self.pending_time_change.take().or(staff_time);
                if let Some(time) = &changed_time {
                    self.default_time_signature = time.clone();
                }
                let measure_time =
                    parse_meter(attr(&event, b"meter.count"), attr(&event, b"meter.unit"))
                        .unwrap_or_else(|| self.default_time_signature.clone());
                let mut measure = Measure::empty(measure_time.numerator, measure_time.denominator);
                if measure_time != self.default_time_signature || changed_time.is_some() {
                    measure.time_sig = Some(measure_time);
                }
                measure.key_sig = self.pending_key_change.take();
                if let Some(key) = self.pending_staff_keys.remove(&self.current_staff) {
                    measure.key_sig = Some(key);
                    self.staff_key_measures.insert(
                        self.score.parts[0].staves[self.current_staff]
                            .measures
                            .len(),
                    );
                }
                for (name, left) in [(b"left".as_slice(), true), (b"right".as_slice(), false)] {
                    if let Some(barline) =
                        attr(&event, name).and_then(|value| mei_barline_value(&value))
                    {
                        if left {
                            measure.barline_left = barline;
                        } else {
                            measure.barline_right = barline;
                        }
                        self.measure_changes
                            .push(self.score.parts[0].staves[0].measures.len());
                    }
                }
                if measure.time_sig.is_some() || measure.key_sig.is_some() {
                    self.measure_changes
                        .push(self.score.parts[0].staves[0].measures.len());
                }
                measure.number = n;
                measure.voices[0].clear();
                self.score.parts[0].staves[self.current_staff]
                    .measures
                    .push(measure);
                self.current_measure = Some(
                    self.score.parts[0].staves[self.current_staff]
                        .measures
                        .len()
                        - 1,
                );
                self.current_layer = 0;
            }
            b"tempo" if self.current_measure.is_some() => {
                if !is_empty_event {
                    self.control.tempo_text_buffer.clear();
                    self.control.tempo_text_target =
                        Some(PendingMeiAnchor::from_event(&event, self.current_staff, 0).staff);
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
                    && let Some(measure_index) = self.current_measure
                {
                    let staff = PendingMeiAnchor::from_event(&event, self.current_staff, 0).staff;
                    if let Some(measure) = self.score.parts[0]
                        .staves
                        .get_mut(staff)
                        .and_then(|staff| staff.measures.get_mut(measure_index))
                    {
                        measure.tempo = Some(bpm as u16);
                    }
                }
            }
            b"layer" if self.current_measure.is_some() => {
                self.in_layer = !is_empty_event;
                self.current_layer = attr(&event, b"n")
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(1)
                    .saturating_sub(1)
                    .min(3);
            }
            b"dynam" if self.current_measure.is_some() && !is_empty_event => {
                self.control.in_dynamic = true;
                self.control.dynamic_text.clear();
                self.control.dynam_text_target = Some((
                    attr(&event, b"place"),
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
            b"hairpin" if self.current_measure.is_some() => {
                let kind = match attr(&event, b"form").as_deref() {
                    Some("cres") => Some(HairpinKind::Crescendo),
                    Some("dim") | Some("decres") => Some(HairpinKind::Decrescendo),
                    _ => None,
                };
                if let (Some(kind), Some(measure)) = (kind, self.current_measure) {
                    self.control.pending_hairpins.push((
                        PendingMeiAnchor::from_event(&event, self.current_staff, measure),
                        kind,
                        match attr(&event, b"place").as_deref() {
                            Some("above") => Some(true),
                            Some("below") => Some(false),
                            _ => None,
                        },
                    ));
                }
            }
            b"syl" if self.current_measure.is_some() && !is_empty_event => {
                self.note.in_syllable = true;
                self.note.syllable_text.clear();
                self.note.syllable_wordpos = attr(&event, b"wordpos");
                self.note.syllable_extender = attr(&event, b"con").as_deref() == Some("u");
            }
            b"ornam" if self.current_measure.is_some() && !is_empty_event => {
                self.note.in_ornament = true;
                self.note.ornament_text.clear();
            }
            b"harm" if self.current_measure.is_some() && !is_empty_event => {
                self.harm.in_harm = true;
                self.harm.harm_text.clear();
                self.harm.harm_start_id = attr(&event, b"startid");
                self.harm.harm_end_id = attr(&event, b"endid");
                self.harm.harm_tstamp =
                    attr(&event, b"tstamp").and_then(|value| parse_mei_timestamp(&value));
                self.harm.harm_tstamp2 = attr(&event, b"tstamp2");
                self.harm.harm_placement = attr(&event, b"place");
                self.harm.harm_extender = attr(&event, b"extender")
                    .as_deref()
                    .is_some_and(|value| matches!(value, "true" | "1"));
                self.harm.harm_degree = attr(&event, b"deg");
                self.harm.harm_function = attr(&event, b"func");
                self.harm.harm_type = attr(&event, b"type");
                self.harm.harm_chord_ref = attr(&event, b"chordref");
            }
            b"fb" if self.current_measure.is_some() && !is_empty_event => {
                self.harm.in_figured_bass = true;
                self.harm.figured_bass_text.clear();
                self.harm.figured_bass_figures.clear();
            }
            b"f" if self.harm.in_figured_bass && !is_empty_event => {
                self.harm.in_figured_bass_figure = true;
                self.harm.figured_bass_figure_text.clear();
                self.harm.figured_bass_figure_extender = attr(&event, b"extender")
                    .is_some_and(|value| value.eq_ignore_ascii_case("true"));
            }
            b"reh" if self.current_measure.is_some() && !is_empty_event => {
                self.control.in_rehearsal = true;
                self.control.rehearsal_text.clear();
            }
            b"dir" if self.current_measure.is_some() && !is_empty_event => {
                self.control.in_direction = true;
                self.control.direction_text.clear();
                self.control.direction_style = attr(&event, b"type")
                    .as_deref()
                    .and_then(parse_mei_text_style)
                    .map(|style| {
                        (style, attr(&event, b"place"), {
                            PendingMeiAnchor::from_event(&event, self.current_staff, 0).staff
                        })
                    });
                // An untyped `<dir>` (Verovio's MusicXML words) is expression text on
                // the staff it names.
                self.control.direction_untyped =
                    self.control.direction_style.is_none().then(|| {
                        (
                            attr(&event, b"place"),
                            PendingMeiAnchor::from_event(&event, self.current_staff, 0).staff,
                        )
                    });
            }
            b"slur" if self.current_measure.is_some() => {
                if let (Some(start), Some(end)) = (attr(&event, b"startid"), attr(&event, b"endid"))
                {
                    self.control.pending_slurs.push((start, end));
                }
            }
            b"octave" if self.current_measure.is_some() => {
                if let Some(ottava) = parse_ottava(&event) {
                    self.control.pending_ottavas.push(ottava);
                }
            }
            b"tie" if self.current_measure.is_some() => {
                if let (Some(start), Some(end)) = (attr(&event, b"startid"), attr(&event, b"endid"))
                {
                    self.control.pending_ties.push((start, end));
                }
            }
            b"pedal" if self.current_measure.is_some() => {
                if let Some(pedal) = parse_pedal(&event) {
                    self.control.pending_pedals.push(pedal);
                }
            }
            b"artic" if self.current_measure.is_some() => {
                let values = attr(&event, b"artic")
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
            b"arpeg" if self.current_measure.is_some() && !self.in_layer => {
                if let Some(measure) = self.current_measure {
                    let mut anchor =
                        PendingMeiAnchor::from_event(&event, self.current_staff, measure);
                    if anchor.start_id.is_none() {
                        anchor.start_id = attr(&event, b"plist")
                            .and_then(|list| list.split_whitespace().next().map(str::to_string));
                    }
                    let up = attr(&event, b"order").as_deref() != Some("down");
                    if anchor.is_anchored() && attr(&event, b"order").as_deref() != Some("nonarp") {
                        self.control.pending_arpeggios.push((anchor, up));
                    }
                }
            }
            element @ (b"fermata" | b"trill" | b"mordent" | b"turn" | b"breath" | b"caesura")
                if self.current_measure.is_some() && !self.in_layer =>
            {
                if let (Some(mark), Some(measure)) = (
                    parse_mei_mark(element, attr(&event, b"form").as_deref()),
                    self.current_measure,
                ) {
                    let anchor = PendingMeiAnchor::from_event(&event, self.current_staff, measure);
                    if anchor.is_anchored() {
                        self.control.pending_marks.push((anchor, mark));
                    }
                }
            }
            b"beam" if self.current_measure.is_some() && self.in_layer && !is_empty_event => {
                if let Some(measure_index) = self.current_measure {
                    self.note.beam_starts.push(
                        self.score.parts[0].staves[self.current_staff].measures[measure_index]
                            .voices[self.current_layer]
                            .len(),
                    );
                }
            }
            b"tuplet" if self.current_measure.is_some() => {
                self.note.current_tuplet = Some(parse_tuplet(&event).ok_or_else(|| {
                    Error::Xml("MEI tuplet requires positive num and numbase".into())
                })?);
            }
            b"barLine" if self.current_measure.is_some() => {
                if let Some((left, right)) =
                    attr(&event, b"form").and_then(|value| parse_barline(&value))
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
            b"mRest"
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
                    if let Some(id) = attr(&event, b"xml:id").or_else(|| attr(&event, b"id")) {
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
                    rest.hidden = attr(&event, b"visible").as_deref() == Some("false");
                    rest.articulations
                        .append(&mut self.note.pending_articulations);
                    voice.push(rest);
                    self.note_count += 1;
                }
            }
            b"mRest" | b"multiRest" if self.current_measure.is_some() => {
                if let Some(measure_index) = self.current_measure {
                    let count: u8 = if event.name().as_ref() == b"mRest" {
                        1
                    } else {
                        attr(&event, b"num")
                            .and_then(|value| value.parse::<u8>().ok())
                            .filter(|count| *count > 0)
                            .unwrap_or(1)
                    };
                    self.score.parts[0].staves[self.current_staff].measures[measure_index]
                        .multi_rest_count = Some(count);
                }
            }
            b"chord" | b"tabGrp" if self.current_measure.is_some() && !is_empty_event => {
                self.note.open_chord = Some(event.to_owned());
                self.note.chord_started = false;
                self.note.note_element_depth += 1;
            }
            b"accid" if self.note.note_element_depth > 0 => {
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
                        _ if attr(&event, b"accid").is_some() => AccidentalDisplay::Explicit,
                        _ => AccidentalDisplay::Auto,
                    }
                };
                if let (Some((alter, cents)), Some(measure_index)) = (alter, self.current_measure)
                    && let Some(note) = self.score.parts[0].staves[self.current_staff].measures
                        [measure_index]
                        .voices[self.current_layer]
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
                self.note.current_verse = attr(&event, b"n")
                    .and_then(|value| value.parse::<u8>().ok())
                    .unwrap_or(1);
            }
            b"note" | b"rest" | b"space" => {
                if !is_empty_event {
                    self.note.note_element_depth += 1;
                }
                let in_chord = self.note.open_chord.is_some();
                let started = self.note.chord_started;
                if in_chord {
                    self.note.chord_started = true;
                }
                parse_mei_note_event(
                    &event,
                    MeiNoteContext {
                        score: &mut self.score,
                        current_staff: self.current_staff,
                        current_measure: self.current_measure,
                        current_layer: self.current_layer,
                        note_count: &mut self.note_count,
                        pending_dynamic: &mut self.control.pending_dynamic,
                        pending_lyric: &mut self.note.pending_lyric,
                        pending_articulations: &mut self.note.pending_articulations,
                        current_tuplet: &self.note.current_tuplet,
                        note_ids: &mut self.note.note_ids,
                        pitch_ids: &mut self.note.pitch_ids,
                        chord: self.note.open_chord.as_ref(),
                        chord_started: started,
                        ppq: self
                            .staff_ppq
                            .get(&self.current_staff)
                            .copied()
                            .or(self.score_ppq),
                    },
                )?;
            }
            _ => {}
        }
        Ok(())
    }
}

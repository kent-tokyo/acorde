use super::*;

impl MeiReader {
    /// `"staffDef"`
    pub(super) fn element_staff_def(
        &mut self,
        event: &BytesStart<'_>,
        is_empty_event: bool,
    ) -> Result<(), Error> {
        let staff_index = attr(event, "n")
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
                label: attr(event, "label"),
                midi: None,
            });
            self.layout.layout_label_in_staff_def = !is_empty_event;
        }
        while self.score.parts[0].staves.len() <= staff_index {
            self.score.parts[0].staves.push(Staff::new(Clef::Treble));
        }
        if let Some(ppq) = attr(event, "ppq")
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|ppq| *ppq > 0)
        {
            self.staff_ppq.insert(staff_index, ppq);
        }
        if !is_empty_event {
            self.layout.open_staff_def = Some(staff_index);
            self.layout.open_staff_def_lines =
                attr(event, "lines").and_then(|value| value.parse::<u8>().ok());
            self.layout.staff_def_tuning.clear();
        }
        if parse_clef(event, "clef.") == Some(Clef::Percussion)
            && let Some(line) = attr(event, "clef.line").and_then(|value| value.parse::<u8>().ok())
            && line != 3
        {
            self.percussion_clef_lines.push((staff_index, line));
        }
        if let Some(clef) = parse_clef(event, "clef.") {
            if self.in_section {
                self.pending_clef_changes.push((staff_index, clef));
            } else {
                self.score.parts[0].staves[staff_index].clef = clef;
            }
        }
        // A transposing instrument: written notes sound `trans.semi` away.
        if !self.in_section
            && let Some(semitones) = attr(event, "trans.semi").and_then(|value| value.parse().ok())
        {
            self.score.parts[0].staves[staff_index].transpose_semitones = semitones;
        }
        if self.in_section
            && let Some(time) = parse_meter(attr(event, "meter.count"), attr(event, "meter.unit"))
        {
            self.pending_staff_times.insert(staff_index, time);
        }
        if let Some(key_signature) = attr(event, "keysig")
            .or_else(|| attr(event, "key.sig"))
            .and_then(|value| parse_key_signature(&value))
            .map(|key| with_mode(key, event))
        {
            note_mei_staff_key(
                &mut self.score.settings.key_signature,
                &mut self.pending_staff_keys,
                (staff_index, self.in_section),
                key_signature,
            );
        }
        Ok(())
    }

    /// `"staff"`
    pub(super) fn element_staff(&mut self, event: &BytesStart<'_>) -> Result<(), Error> {
        self.current_staff = attr(event, "n")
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
            if let Some(time) = parse_meter(attr(event, "meter.count"), attr(event, "meter.unit")) {
                self.score.parts[0].staves[self.current_staff].measures[measure_index].time_sig =
                    Some(time);
            }
            if let Some(key) = self.pending_staff_keys.remove(&self.current_staff) {
                self.score.parts[0].staves[self.current_staff].measures[measure_index].key_sig =
                    Some(key);
                self.staff_key_measures.insert(measure_index);
            }
            if let Some(time) = self.pending_staff_times.remove(&self.current_staff) {
                self.score.parts[0].staves[self.current_staff].measures[measure_index].time_sig =
                    Some(time);
                self.staff_time_measures.insert(measure_index);
            }
            if let Some(position) = self
                .pending_clef_changes
                .iter()
                .position(|(staff, _)| *staff == self.current_staff)
            {
                let (_, clef) = self.pending_clef_changes.remove(position);
                self.score.parts[0].staves[self.current_staff].measures[measure_index].clef =
                    Some(clef);
            }
        }
        Ok(())
    }

    /// `"measure"`
    pub(super) fn element_measure(&mut self, event: &BytesStart<'_>) -> Result<(), Error> {
        // Measure-level content before the first <staff> belongs to staff 1.
        self.current_staff = 0;
        if self.score.parts[0].staves[self.current_staff]
            .measures
            .len()
            >= MAX_MEI_MEASURES
        {
            return Err(Error::Xml("MEI document has too many measures".into()));
        }
        let n = attr(event, "n")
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
        let measure_time = parse_meter(attr(event, "meter.count"), attr(event, "meter.unit"))
            .unwrap_or_else(|| self.default_time_signature.clone());
        let mut measure = Measure::empty(measure_time.numerator, measure_time.denominator);
        if measure_time != self.default_time_signature || changed_time.is_some() {
            measure.time_sig = Some(measure_time);
        }
        measure.key_sig = self.pending_key_change.take();
        measure.time_symbol = self.pending_time_symbol.take();
        if let Some(key) = self.pending_staff_keys.remove(&self.current_staff) {
            measure.key_sig = Some(key);
            self.staff_key_measures.insert(
                self.score.parts[0].staves[self.current_staff]
                    .measures
                    .len(),
            );
        }
        for (name, left) in [("left", true), ("right", false)] {
            if let Some(barline) = attr(event, name).and_then(|value| mei_barline_value(&value)) {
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
        if attr(event, "metcon").as_deref() == Some("false") {
            self.irregular_measures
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
        Ok(())
    }

    /// `"tempo" if self.current_measure.is_some()`
    pub(super) fn element_tempo(
        &mut self,
        event: &BytesStart<'_>,
        is_empty_event: bool,
    ) -> Result<(), Error> {
        if !is_empty_event {
            self.control.tempo_text_position = None;
            self.control.tempo_text_buffer.clear();
            self.control.tempo_text_target =
                Some(PendingMeiAnchor::from_event(event, self.current_staff, 0).staff);
        }
        // `@mm` counts `@mm.unit` beats (a half note is 2, dotted with
        // `@mm.dots`); acorde keeps quarter-note beats per minute.
        let unit = attr(event, "mm.unit")
            .and_then(|value| value.trim().parse::<f64>().ok())
            .filter(|unit| *unit > 0.0)
            .unwrap_or(4.0);
        let dots = attr(event, "mm.dots")
            .and_then(|value| value.trim().parse::<i32>().ok())
            .unwrap_or(0)
            .clamp(0, 3);
        let quarters = 4.0 / unit * (2.0 - 0.5f64.powi(dots));
        if let Some(bpm) = attr(event, "mm")
            .or_else(|| attr(event, "midi.bpm"))
            .and_then(|value| value.trim().parse::<f64>().ok())
            .map(|value| (value * quarters).round())
            .filter(|value| (1.0..=999.0).contains(value))
            && let Some(measure_index) = self.current_measure
        {
            let staff = PendingMeiAnchor::from_event(event, self.current_staff, 0).staff;
            if let Some(measure) = self.score.parts[0]
                .staves
                .get_mut(staff)
                .and_then(|staff| staff.measures.get_mut(measure_index))
            {
                let position = attr(event, "tstamp")
                    .and_then(|value| parse_mei_timestamp(&value))
                    .map(|tstamp| {
                        (tstamp - 1.0) * 4.0 / f64::from(self.default_time_signature.denominator)
                    })
                    .filter(|beats| *beats > 1e-9);
                self.control.tempo_text_position = position;
                let mark = mei_metronome(event).map(|mut mark| {
                    mark.position_beats = position;
                    mark
                });
                match position {
                    Some(position) => {
                        measure.tempo_changes.push(acorde_core::TempoChange::new(
                            position,
                            f64::from(bpm as u16),
                        ));
                        if measure.metronome_mark.is_none() {
                            measure.metronome_mark = mark;
                        } else if let Some(mark) = mark {
                            let mut text = StyledText::new(TextStyle::Generic, "");
                            text.position_beats = Some(position);
                            text.metronome = Some(mark);
                            measure.texts.push(text);
                        }
                    }
                    None => {
                        measure.tempo = Some(bpm as u16);
                        if mark.is_some() {
                            measure.metronome_mark = mark;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// `"accid" if self.note.note_element_depth > 0`
    pub(super) fn element_accid(&mut self, event: &BytesStart<'_>) -> Result<(), Error> {
        // `<accid>` child element: the form Verovio and MuseScore write.
        let alter = match attr(event, "accid.ges")
            .or_else(|| attr(event, "accid"))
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
        let display = if attr(event, "enclose").is_some() {
            AccidentalDisplay::Parenthesized
        } else {
            match attr(event, "func").as_deref() {
                Some("caution") => AccidentalDisplay::Cautionary,
                Some("edit") => AccidentalDisplay::Editorial,
                _ if attr(event, "accid").is_some() => AccidentalDisplay::Explicit,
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
        Ok(())
    }

    /// `"note" | "rest" | "space"`
    pub(super) fn element_note(
        &mut self,
        event: &BytesStart<'_>,
        is_empty_event: bool,
    ) -> Result<(), Error> {
        if !is_empty_event {
            self.note.note_element_depth += 1;
        }
        let in_chord = self.note.open_chord.is_some();
        let started = self.note.chord_started;
        if in_chord {
            self.note.chord_started = true;
        }
        parse_mei_note_event(
            event,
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
        Ok(())
    }
}

/// The metronome equation of a `<tempo type="metronome">`.
fn mei_metronome(event: &BytesStart<'_>) -> Option<acorde_core::MetronomeMark> {
    if attr(event, "type").as_deref() != Some("metronome") {
        return None;
    }
    let unit = match attr(event, "mm.unit")?.as_str() {
        "1" => Duration::Whole,
        "2" => Duration::Half,
        "4" => Duration::Quarter,
        "8" => Duration::Eighth,
        "16" => Duration::Sixteenth,
        _ => return None,
    };
    let mut mark = acorde_core::MetronomeMark::new(unit, attr(event, "mm")?.parse().ok()?);
    mark.beat_unit_dots = attr(event, "mm.dots")
        .and_then(|value| value.parse::<u8>().ok())
        .unwrap_or(0)
        .min(4);
    Some(mark)
}

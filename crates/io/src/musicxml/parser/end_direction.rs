use super::*;

impl MusicXmlReader<'_> {
    /// `<metronome>` closed.
    pub(super) fn end_metronome(&mut self) -> Result<(), Error> {
        self.direction.in_metronome = false;
        if let Some((left, left_dots)) = self.direction.metronome_left.take() {
            if let Some(right) = self.direction.metronome_beat_unit.take()
                && let Some(pi) = self.part_index
                && let Some(measure) = self.score.parts[pi].staves[0].measures.last_mut()
            {
                let mut equation = acorde_core::MetronomeEquation::new(
                    left,
                    left_dots,
                    right,
                    self.direction.metronome_dots,
                );
                equation.parentheses = self.direction.metronome_parentheses;
                equation.position_beats = self
                    .direction
                    .pending_direction_position_beats
                    .filter(|position| *position > 1e-9);
                measure.metronome_equation = Some(equation);
            }
            return Ok(());
        }
        if let (Some(beat_unit), Some(per_minute)) = (
            self.direction.metronome_beat_unit.take(),
            self.direction.metronome_per_minute.take(),
        ) {
            let numeric = per_minute.parse::<u16>().ok().filter(|bpm| *bpm > 0);
            let written = (numeric.map(|n| n.to_string()).as_deref() != Some(per_minute.as_str()))
                .then(|| acorde_core::MetronomeText {
                    per_minute,
                    before: self.direction.metronome_words_before.clone(),
                    after: String::new(),
                });
            self.direction.pending_metronome = Some({
                let mut value = MetronomeMark::new(beat_unit, numeric.unwrap_or(0));
                value.beat_unit_dots = self.direction.metronome_dots;
                value.parentheses = self.direction.metronome_parentheses;
                value.written = written;
                value
            });
        } else {
            self.tolerated.push(crate::Diagnostic::warning(
                "musicxml.unsupported-metronome",
                "MusicXML metronome mark is not a supported beat-unit/per-minute equation",
            ));
        }
        Ok(())
    }

    /// `<direction>` closed.
    pub(super) fn end_direction(&mut self) -> Result<(), Error> {
        if self.direction.pending_section_break
            && let Some(pi) = self.part_index
        {
            for staff in &mut self.score.parts[pi].staves {
                if let Some(measure) = staff.measures.last_mut() {
                    measure.section_break = true;
                }
            }
        }
        let navigation = self.direction.pending_navigation.take();
        let navigation_words = self.direction.pending_navigation_words.take();
        let has_navigation = navigation.is_some();
        // A bar holds one navigation mark; a second one ("Fine" and "D.S."
        // in a last bar) is kept as its written text so it still prints.
        let mut extra_navigation_text = None;
        let has_tempo = self.direction.pending_sound_tempo.is_some()
            || self.direction.pending_metronome.is_some();
        let mut extra_metronome = None;
        if let Some(pi) = self.part_index {
            if let Some(m) = self.score.parts[pi].staves[0].measures.last_mut() {
                let later = self
                    .direction
                    .pending_direction_position_beats
                    .filter(|beats| beats.is_finite() && *beats > 1e-9);
                if m.navigation.is_none() {
                    if let Some(navigation) = &navigation {
                        m.navigation_position_beats = later;
                        m.navigation_text = navigation_words.clone().filter(|words| {
                            !matches!(navigation.as_str(), "Segno" | "Coda")
                                && *words != navigation_words_for(navigation)
                        });
                    }
                    m.navigation = navigation;
                } else if let Some(navigation) = navigation
                    && m.navigation.as_deref() != Some(navigation.as_str())
                {
                    extra_navigation_text =
                        Some(navigation_words.unwrap_or_else(|| navigation_words_for(&navigation)));
                }
                if let Some(bpm) = self.direction.pending_sound_tempo.take() {
                    set_sound_tempo(m, bpm, self.direction.pending_direction_position_beats);
                }
                if let Some(mut mark) = self.direction.pending_metronome.take() {
                    mark.position_beats = later;
                    // A mark later in a bar that already has one (an
                    // accelerando written mark by mark) rides on its own
                    // direction text below; one at the bar's start replaces.
                    if m.metronome_mark.is_some()
                        && self
                            .direction
                            .pending_direction_position_beats
                            .is_some_and(|beats| beats > 0.0)
                    {
                        extra_metronome = Some(mark);
                    } else {
                        m.metronome_mark = Some(mark);
                    }
                }
                for mut diagram in std::mem::take(&mut self.direction.pending_harp_pedal_diagrams) {
                    diagram.placement = self.direction.pending_direction_placement.clone();
                    m.harp_pedal_diagrams.push(diagram);
                }
            }
            let staff_index = if has_tempo {
                // Tempo and its written mark are currently stored as one global
                // measure property; keep them together for MusicXML export.
                0
            } else if self.direction.pending_direction_staff < self.score.parts[pi].staves.len() {
                self.direction.pending_direction_staff
            } else {
                let mut diagnostic = crate::Diagnostic::warning(
                    "musicxml.direction-staff-out-of-range",
                    "direction staff does not exist; text was attached to the first staff",
                );
                diagnostic.source_location = Some(format!(
                    "/score-partwise/measure[{n}]/direction/staff",
                    n = self.cursor.current_measure_number
                ));
                self.tolerated.push(diagnostic);
                0
            };
            if staff_index > 0 {
                // A direction can precede this staff's first note. The common
                // case only needs the current bar; avoid rescanning prior bars.
                let part = &mut self.score.parts[pi];
                let primary_len = part.staves[0].measures.len();
                let staff_len = part.staves[staff_index].measures.len();
                if staff_len + 1 == primary_len {
                    let source = &part.staves[0].measures[primary_len - 1];
                    let mut measure = Measure::empty(
                        self.attrs.current_time.numerator,
                        self.attrs.current_time.denominator,
                    );
                    measure.number = source.number;
                    measure.actual_length = source.actual_length;
                    measure.time_sig = source.time_sig.clone();
                    measure.time_sig_hidden = source.time_sig_hidden;
                    measure.time_symbol = source.time_symbol;
                    measure.time_display = source.time_display.clone();
                    measure.voices[0].clear();
                    part.staves[staff_index].measures.push(measure);
                } else if staff_len < primary_len {
                    pad_declared_staff_measures(part);
                }
            }
            if let Some(m) = self.score.parts[pi].staves[staff_index].measures.last_mut() {
                let position_beats = self
                    .direction
                    .pending_direction_position_beats
                    .unwrap_or(0.0)
                    .max(0.0);
                let above = match self.direction.pending_direction_placement.as_deref() {
                    Some("above") => Some(true),
                    Some("below") => Some(false),
                    _ => None,
                };
                for mut registration in self.direction.pending_accordion_registrations.drain(..) {
                    registration.position_beats = position_beats;
                    registration.above = above;
                    m.accordion_registrations.push(registration);
                }
                for direction in self.direction.pending_bellows.drain(..) {
                    m.bellows_marks.push(BellowsMark {
                        position_beats,
                        direction,
                        above,
                    });
                }
                if !has_navigation && has_tempo {
                    let text = self
                        .direction
                        .pending_tempo_text
                        .take()
                        .or_else(|| extra_metronome.is_some().then(String::new));
                    if let Some(text) = text {
                        if m.tempo_text.is_none() && extra_metronome.is_none() {
                            m.tempo_text = Some(text.clone());
                        }
                        m.texts.push({
                            let mut value = StyledText::new(TextStyle::Generic, text);
                            value.metronome = extra_metronome.take();
                            value.runs =
                                joined_runs(&self.direction.pending_word_runs, &value.text);
                            value.enclosure = self.direction.pending_words_enclosure.clone();
                            value.position_beats = self.direction.pending_direction_position_beats;
                            value.placement = self.direction.pending_direction_placement.clone();
                            value.offset_x = self.direction.pending_direction_offset_x;
                            value.offset_y = self.direction.pending_direction_offset_y;
                            value.relative_x = self.direction.pending_direction_relative_x;
                            value.relative_y = self.direction.pending_direction_relative_y;
                            value
                        });
                    }
                } else if !has_navigation
                    && let Some(text) = self.direction.pending_expression_text.take()
                {
                    if m.expression_text.is_none() {
                        m.expression_text = Some(text.clone());
                    }
                    m.texts.push({
                        let mut value = StyledText::new(TextStyle::Expression, text);
                        value.runs = joined_runs(&self.direction.pending_word_runs, &value.text);
                        value.other_dynamics = self.direction.pending_other_dynamics
                            && self.direction.pending_word_runs.is_empty();
                        value.enclosure = self.direction.pending_words_enclosure.clone();
                        value.position_beats = self.direction.pending_direction_position_beats;
                        value.placement = self.direction.pending_direction_placement.clone();
                        value.offset_x = self.direction.pending_direction_offset_x;
                        value.offset_y = self.direction.pending_direction_offset_y;
                        value.relative_x = self.direction.pending_direction_relative_x;
                        value.relative_y = self.direction.pending_direction_relative_y;
                        value
                    });
                }
                if let Some(text) = extra_navigation_text.take() {
                    m.texts.push({
                        let mut value = StyledText::new(TextStyle::Generic, text);
                        value.position_beats = self.direction.pending_direction_position_beats;
                        value.placement = self.direction.pending_direction_placement.clone();
                        value.offset_x = self.direction.pending_direction_offset_x;
                        value.offset_y = self.direction.pending_direction_offset_y;
                        value.relative_x = self.direction.pending_direction_relative_x;
                        value.relative_y = self.direction.pending_direction_relative_y;
                        value
                    });
                }
                if let Some(reh) = self.direction.pending_rehearsal.take() {
                    if m.rehearsal.is_none() {
                        m.rehearsal = Some(reh.clone());
                        m.rehearsal_parts =
                            std::mem::take(&mut self.direction.pending_rehearsal_parts);
                    }
                    m.texts.push({
                        let mut value = StyledText::new(TextStyle::RehearsalMark, reh);
                        value.enclosure = self.direction.pending_rehearsal_enclosure.clone();
                        value.position_beats = self.direction.pending_direction_position_beats;
                        value.placement = self.direction.pending_direction_placement.clone();
                        value.offset_x = self.direction.pending_direction_offset_x;
                        value.offset_y = self.direction.pending_direction_offset_y;
                        value.relative_x = self.direction.pending_direction_relative_x;
                        value.relative_y = self.direction.pending_direction_relative_y;
                        value
                    });
                }
            }
        }
        if let Some(pi) = self.part_index {
            let mi = self.score.parts[pi].staves[0]
                .measures
                .len()
                .saturating_sub(1);
            for (down, number, hide_sign) in self.spans.pending_timed_pedals.drain(..) {
                self.spans.timed_pedal_events.push((
                    pi,
                    self.direction.pending_direction_staff,
                    mi,
                    {
                        let mut value = acorde_core::TimedPedalDirection::default();
                        value.position_beats = self
                            .direction
                            .pending_direction_position_beats
                            .unwrap_or(0.0);
                        value.down = down;
                        value.number = number;
                        value.hide_sign = hide_sign;
                        value.placement = self.direction.pending_direction_placement.clone();
                        value
                    },
                ));
            }
        }
        if let (Some(dynamic), Some(pi)) = (
            self.direction.pending_direction_dynamic.take(),
            self.part_index,
        ) {
            let measure = self.score.parts[pi].staves[0]
                .measures
                .len()
                .saturating_sub(1);
            self.direction.direction_dynamics.push((
                pi,
                self.direction.pending_direction_staff,
                measure,
                self.direction
                    .pending_direction_position_beats
                    .unwrap_or(0.0),
                PlacedDynamic {
                    value: dynamic,
                    above: match self.direction.pending_direction_placement.as_deref() {
                        Some("above") => Some(true),
                        Some("below") => Some(false),
                        _ => None,
                    },
                    components: if self.direction.pending_dynamic_components.len() > 1
                        || matches!(
                            self.direction.pending_dynamic_components.first(),
                            Some(acorde_core::DynamicDirectionComponent::Written(_))
                        ) {
                        std::mem::take(&mut self.direction.pending_dynamic_components)
                    } else {
                        self.direction.pending_dynamic_components.clear();
                        Vec::new()
                    },
                },
            ));
        }
        self.direction.pending_dynamic_components.clear();
        self.direction.pending_sound_tempo = None;
        self.direction.pending_metronome = None;
        let hairpin_above = match self.direction.pending_direction_placement.as_deref() {
            Some("above") => Some(true),
            Some("below") => Some(false),
            _ => None,
        };
        self.direction.pending_direction_placement = None;
        self.direction.pending_direction_offset_x = None;
        self.direction.pending_direction_offset_y = None;
        self.direction.pending_direction_relative_x = None;
        self.direction.pending_direction_relative_y = None;
        self.direction.pending_words_enclosure = None;
        self.direction.pending_rehearsal_enclosure = None;
        self.direction.pending_tempo_text = None;
        self.direction.pending_expression_text = None;
        self.direction.pending_rehearsal = None;
        self.direction.pending_rehearsal_parts.clear();
        self.direction.pending_navigation = None;
        self.direction.pending_navigation_words = None;
        self.direction.pending_section_break = false;
        let wedge_number = std::mem::replace(&mut self.spans.pending_direction_wedge_number, 1);
        let wedge_position = (
            self.part_index
                .and_then(|pi| self.score.parts[pi].staves.first())
                .map_or(0, |staff| staff.measures.len().saturating_sub(1)),
            self.direction
                .pending_direction_position_beats
                .unwrap_or_else(|| {
                    f64::from(self.cursor.measure_cursor_ticks)
                        / f64::from(self.cursor.current_divisions.max(1))
                }),
        );
        match self.spans.pending_direction_wedge.take() {
            Some(Some(kind)) => {
                self.spans.staff_hairpin_start_positions.insert(
                    (self.direction.pending_direction_staff, wedge_number),
                    wedge_position,
                );
                self.spans
                    .staff_hairpin_fallbacks
                    .remove(&(self.direction.pending_direction_staff, wedge_number));
                // A second start of the same number before the first reaches a
                // note replaces it.
                if self
                    .spans
                    .staff_hairpin_starts
                    .insert(
                        (self.direction.pending_direction_staff, wedge_number),
                        (kind, hairpin_above),
                    )
                    .is_some()
                {
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.unsupported-overlapping-hairpin",
                        "a wedge replaced by another starting at the same note is not imported",
                    );
                    diagnostic.source_location = Some(format!(
                        "/score-partwise/measure[{n}]/direction/wedge",
                        n = self.cursor.current_measure_number
                    ));
                    self.tolerated.push(diagnostic);
                }
            }
            // A stop ends the hairpin of its number on the latest note of the
            // voice it began in. When that is the start note itself, or the start
            // is written later in the file, the stop is placed by time at the
            // end of the part.
            Some(None) => {
                let key = (self.direction.pending_direction_staff, wedge_number);
                let position = wedge_position;
                let mut fallback_stopped = false;
                // The start never reached a note of its own staff before this
                // stop: begin it on the first note written after it on another
                // staff of the part.
                if let Some((kind, above)) = self.spans.staff_hairpin_starts.remove(&key) {
                    let written = self.spans.staff_hairpin_start_positions.remove(&key);
                    if let (Some(pi), Some(start)) = (
                        self.part_index,
                        self.spans.staff_hairpin_fallbacks.remove(&key),
                    ) {
                        if let Some(note) = note_at_mut(&mut self.score.parts[pi], &start)
                            && note.hairpin_start.is_none()
                        {
                            note.hairpin_start = Some(kind);
                            note.hairpin_above = above;
                        }
                        // End on the start voice's latest note, or by time
                        // when that is the start note itself.
                        let latest = self
                            .cursor
                            .last_voice_notes
                            .get(&(start.staff, start.voice))
                            .filter(|address| **address != start)
                            .cloned();
                        if let Some(end) = &latest
                            && let Some(note) = note_at_mut(&mut self.score.parts[pi], end)
                        {
                            note.hairpin_end = true;
                        }
                        self.spans.hairpin_records.push(HairpinRecord {
                            stop: Some(position),
                            written,
                            start,
                            end: latest,
                            kind,
                            number: wedge_number,
                            above,
                        });
                        fallback_stopped = true;
                    } else {
                        self.spans.staff_hairpin_starts.insert(key, (kind, above));
                    }
                }
                if !fallback_stopped {
                    match self.spans.open_hairpin_voices.remove(&key) {
                        Some((voice, record)) => {
                            let latest = self.cursor.last_voice_notes.get(&(key.0, voice));
                            match (self.part_index, latest) {
                                (Some(pi), Some(address))
                                    if *address != self.spans.hairpin_records[record].start
                                        && address.staff
                                            == self.spans.hairpin_records[record].start.staff =>
                                {
                                    self.spans.hairpin_records[record].end = Some(address.clone());
                                    if let Some(note) =
                                        note_at_mut(&mut self.score.parts[pi], address)
                                    {
                                        note.hairpin_end = true;
                                    }
                                }
                                _ => {}
                            }
                            self.spans.hairpin_records[record].stop = Some(position);
                        }
                        None => self
                            .spans
                            .early_hairpin_stops
                            .push((key.0, key.1, position)),
                    }
                }
            }
            None => {}
        }
        self.direction.pending_direction_position_beats = None;
        self.direction.pending_direction_staff = 0;
        self.direction.in_direction = false;
        Ok(())
    }

    /// `<words>` closed.
    pub(super) fn end_words(&mut self, reader: &mut Reader<&[u8]>) -> Result<(), Error> {
        reader.config_mut().trim_text(true);
        let text = if std::mem::take(&mut self.direction.words_unprinted) {
            String::new()
        } else {
            self.current_text.trim().to_string()
        };
        if !text.is_empty() {
            if let Some(nav) = words_to_navigation(&text) {
                self.direction.pending_navigation = Some(nav);
                self.direction.pending_navigation_words = Some(text.clone());
            } else {
                if let Some(mark) = self.direction.pending_metronome.as_mut() {
                    let written = mark
                        .written
                        .get_or_insert_with(|| acorde_core::MetronomeText {
                            per_minute: mark.per_minute.to_string(),
                            before: self.direction.metronome_words_before.clone(),
                            after: String::new(),
                        });
                    if !written.after.is_empty() {
                        written.after.push(' ');
                    }
                    written.after.push_str(&text);
                }
                self.direction.pending_word_runs.push(text.clone());
                // Several <words> in one direction (often split around a
                // <metronome>) form one text, not last-wins.
                let text = match self.direction.pending_expression_text.take() {
                    Some(previous) => format!("{previous} {text}"),
                    None => text,
                };
                // Reclassified at "direction" close: if no <sound tempo> → expression_text
                self.direction.pending_tempo_text = Some(text.clone());
                self.direction.pending_expression_text = Some(text);
            }
        }
        Ok(())
    }
}

/// The separate `<words>` behind `text`, when it is exactly several of them joined by spaces.
fn joined_runs(runs: &[String], text: &str) -> Vec<String> {
    if runs.len() > 1 && runs.join(" ") == text {
        runs.to_vec()
    } else {
        Vec::new()
    }
}

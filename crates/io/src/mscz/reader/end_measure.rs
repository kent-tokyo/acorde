use super::*;

impl MscxReader {
    /// `"Spanner" if self.spanner.line_spanner.is_some() && !self.spanner.in_line_body`
    pub(super) fn end_spanner_2(&mut self) -> Result<(), Error> {
        let voice = if self.measure.in_measure_voice_wrapper {
            self.measure.measure_voice_index.min(3)
        } else {
            0
        };
        let kind = self
            .spanner
            .line_spanner
            .take()
            .unwrap_or(MscxLineKind::Slur);
        if self.spanner.line_has_next {
            match kind {
                MscxLineKind::HairPin => {
                    // MuseScore subtypes 1 and 3 are decrescendo hairpins/lines.
                    self.spanner.pending_hairpin[voice] = Some((
                        match self.spanner.line_subtype.as_deref().map(str::trim) {
                            Some("1" | "3") => HairpinKind::Decrescendo,
                            _ => HairpinKind::Crescendo,
                        },
                        self.spanner.line_hairpin_above,
                    ));
                }
                MscxLineKind::Pedal => self.spanner.pending_pedal[voice] = true,
                MscxLineKind::Trill => self.spanner.pending_trill[voice] = true,
                MscxLineKind::Slur => self.spanner.pending_slur[voice] = true,
                MscxLineKind::TextLine => {
                    let staff_id = self.measure.current_staff_id.unwrap_or(1);
                    let measure = self.staff_measures.get(&staff_id).map_or(0, Vec::len);
                    let text = self.spanner.line_begin_text.trim();
                    if !text.is_empty() {
                        let at = self.measure.cur_voices[voice]
                            .iter()
                            .filter(|note| !note.is_grace)
                            .map(Note::beats)
                            .sum::<f64>();
                        let mut value = StyledText::new(TextStyle::Expression, text.to_string());
                        value.position_beats = (at > 1e-9).then_some(at);
                        self.measure.cur_texts.push(value);
                    }
                    self.spanner.text_lines.push(MscxTextLine {
                        staff_id,
                        voice,
                        start: (measure, self.measure.cur_voices[voice].len()),
                        end: None,
                        dashed: self.spanner.line_dashed,
                        hooked: self.spanner.line_hooked,
                    });
                }
                // MuseScore names ottavas (8va, 8vb, 15ma, 15mb; older files
                // number them 0–3).
                MscxLineKind::Ottava => {
                    self.spanner.pending_ottava[voice] =
                        Some(match self.spanner.line_subtype.as_deref().map(str::trim) {
                            Some("8vb" | "1") => acorde_core::OttavaKind::Vb8,
                            Some("15ma" | "2") => acorde_core::OttavaKind::Ma15,
                            Some("15mb" | "3") => acorde_core::OttavaKind::Mb15,
                            _ => acorde_core::OttavaKind::Va8,
                        });
                }
            }
        }
        if self.spanner.line_has_prev && kind == MscxLineKind::TextLine {
            // The line closes on the last note already read in this voice.
            let staff_id = self.measure.current_staff_id.unwrap_or(1);
            let measures = self.staff_measures.get(&staff_id);
            let index = measures.map_or(0, Vec::len);
            let here = self.measure.cur_voices[voice].len();
            let end = if here > 0 {
                Some((index, here - 1))
            } else {
                measures
                    .and_then(|measures| measures.last())
                    .and_then(|measure| measure.voices[voice].len().checked_sub(1))
                    .map(|note| (index - 1, note))
            };
            if let Some(line) =
                self.spanner.text_lines.iter_mut().rev().find(|line| {
                    line.end.is_none() && line.staff_id == staff_id && line.voice == voice
                })
            {
                line.end = end;
            }
        } else if self.spanner.line_has_prev {
            let previous = self.measure.cur_voices[voice].last_mut().or_else(|| {
                self.staff_measures
                    .get_mut(&self.measure.current_staff_id.unwrap_or(1))
                    .and_then(|measures| measures.last_mut())
                    .and_then(|measure| measure.voices[voice].last_mut())
            });
            if let Some(note) = previous {
                match kind {
                    MscxLineKind::HairPin => note.hairpin_end = true,
                    MscxLineKind::Pedal => note.pedal_end = true,
                    MscxLineKind::Slur => note.slur_end = true,
                    MscxLineKind::Ottava => note.ottava_end = true,
                    MscxLineKind::Trill => note.trill_line_end = true,
                    MscxLineKind::TextLine => {}
                }
            }
        }
        Ok(())
    }

    /// `"Part" if self.part.in_part`
    pub(super) fn end_part(&mut self) -> Result<(), Error> {
        if self.part.cur_part_transpose != 0 {
            for &id in self.part.cur_part_staff_ids.iter().flatten() {
                self.part
                    .staff_transpose
                    .insert(id, self.part.cur_part_transpose);
            }
        }
        for (index, clef) in self.part.instrument_clefs.drain(..) {
            if let Some(slot) = self.part.cur_part_default_clefs.get_mut(index - 1)
                && slot.is_none()
            {
                *slot = Some(clef);
            }
        }
        self.part.parts_meta.push(PartMeta {
            name: self.part.cur_part_name.clone(),
            short_name: self.part.cur_part_short_name.clone(),
            midi_program: self.part.cur_part_program,
            midi_channel: self.part.cur_part_channel,
            named_channels: std::mem::take(&mut self.part.cur_named_channels),
            percussion_instruments: std::mem::take(&mut self.part.cur_drums),
            staff_ids: self.part.cur_part_staff_ids.clone(),
            staff_count: self.part.cur_part_staff_count,
            default_clefs: self.part.cur_part_default_clefs.clone(),
            transpose: self.part.cur_part_transpose,
            staff_group_specs: std::mem::take(&mut self.part.cur_part_staff_group_specs),
        });
        self.part.in_part = false;
        Ok(())
    }

    /// `"Measure" if self.measure.in_measure`
    pub(super) fn end_measure(&mut self) -> Result<(), Error> {
        let sid = self.measure.current_staff_id.unwrap_or(1);
        if self.measure.is_multi_measure_rest {
            self.measure.backward_events.clear();
            self.measure.cur_measure_num = self
                .staff_measures
                .get(&sid)
                .and_then(|measures| measures.last())
                .map_or(0, |measure| measure.number);
            self.measure.in_measure = false;
            return Ok(());
        }
        place_mscx_backward_events(
            &mut self.measure.cur_voices,
            std::mem::take(&mut self.measure.backward_events),
        )?;
        close_implicit_mscx_beam_groups(&mut self.measure.cur_voices);
        // Sort the bar's clefs: at its start, inside it (before a later note
        // of the same voice), or after its last note (the next bar's clef).
        let mut mid_clefs: Vec<acorde_core::MidMeasureClef> = Vec::new();
        let mut next_clef = None;
        let mut cur_clef_in_measure = self.measure.pending_next_clefs.remove(&sid);
        for (voice, offset, clef) in self.measure.cur_clef_events.drain(..) {
            let voice_beats = self.measure.cur_voices[voice]
                .iter()
                .filter(|note| !note.is_grace)
                .map(Note::beats)
                .sum::<f64>();
            if offset <= 1e-9 {
                cur_clef_in_measure = Some(clef);
            } else if offset >= voice_beats - 1e-9 {
                next_clef = Some(clef);
            } else if let Some(offset) = acorde_core::MeasureLength::from_beats(offset) {
                mid_clefs.retain(|change| change.offset != offset);
                mid_clefs.push(acorde_core::MidMeasureClef { offset, clef });
            }
        }
        mid_clefs.sort_by(|a, b| {
            let beats = |change: &acorde_core::MidMeasureClef| change.offset.beats().unwrap_or(0.0);
            beats(a).total_cmp(&beats(b))
        });
        if let Some(clef) = next_clef {
            self.measure.pending_next_clefs.insert(sid, clef);
        }
        // Only a first-measure <Clef> is the staff's initial clef; a later one is a
        // clef change and must not replace the Part default.
        let is_first_measure = self
            .staff_measures
            .get(&sid)
            .is_none_or(|measures| measures.is_empty());
        if let Some(clef) = &cur_clef_in_measure
            && is_first_measure
        {
            self.staff_clefs.entry(sid).or_insert_with(|| clef.clone());
        }
        if self.measure.cur_tempo_hidden
            && is_first_measure
            && let Some(bpm) = self.measure.cur_tempo.take()
        {
            self.measure.hidden_opening_tempos.insert(sid, bpm);
        }
        let meas = {
            let mut value = Measure::default();
            value.number = self.measure.cur_measure_num;
            value.time_sig = self.measure.cur_time.clone();
            value.time_sig_hidden = self.signature.timesig_hidden;
            value.time_unwritten = is_first_measure && self.measure.cur_time.is_none();
            value.time_symbol = self.measure.cur_time_symbol;
            value.key_sig = self.measure.cur_key.clone();
            value.clef = cur_clef_in_measure.clone();
            value.mid_clefs = mid_clefs;
            value.tempo = self.measure.cur_tempo;
            value.metronome_mark = self.measure.cur_metronome.take();
            if value.metronome_mark.is_none() {
                value.tempo_text = self.measure.cur_tempo_text.take();
            }
            value.tempo_changes = std::mem::take(&mut self.measure.cur_tempo_changes);
            value.barline_left = self.measure.cur_barline_left.clone();
            value.barline_right = self.measure.cur_barline_right.clone();
            self.measure
                .last_barline_written
                .insert(sid, self.measure.cur_barline_written);
            value.volta = self.measure.cur_volta.clone();
            value.volta_discontinue = !self.spanner.volta_hooked
                && value
                    .volta
                    .as_ref()
                    .is_some_and(|volta| volta.kind != "begin");
            value.rehearsal = self.measure.cur_rehearsal.take();
            value.navigation = self.measure.cur_navigation.take();
            // A jump (D.C., D.S.) is taken at the end of its bar, and `Fine` marks it,
            // wherever MuseScore stores the element.
            value.navigation_position_beats = match value.navigation.as_deref() {
                Some(jump) if jump.starts_with("Da") || jump == "Fine" => Some(
                    self.measure.cur_voices[0]
                        .iter()
                        .filter(|note| !note.is_grace)
                        .map(Note::beats)
                        .sum(),
                ),
                Some(_) => Some(self.marks.navigation_position),
                None => None,
            }
            .filter(|position: &f64| *position > 1e-9);
            value.texts = std::mem::take(&mut self.measure.cur_texts);
            if let Some(words) = self.measure.jump_words.take() {
                let mut text = StyledText::new(TextStyle::Generic, words.to_string());
                // Printed where the jump is taken: at the end of the bar.
                text.position_beats = Some(
                    self.measure.cur_voices[0]
                        .iter()
                        .filter(|note| !note.is_grace)
                        .map(Note::beats)
                        .sum(),
                );
                value.texts.push(text);
            }
            value.timed_dynamics = std::mem::take(&mut self.measure.cur_timed_dynamics);
            value.figured_bass = std::mem::take(&mut self.measure.cur_figured_bass);
            value.channel_switches = std::mem::take(&mut self.measure.cur_channel_switches);
            value.system_break = self.measure.cur_system_break;
            value.page_break = self.measure.cur_page_break;
            value.section_break = self.measure.cur_section_break;
            value.actual_length = self.measure.cur_measure_len;
            value.voices = [
                std::mem::take(&mut self.measure.cur_voices[0]),
                std::mem::take(&mut self.measure.cur_voices[1]),
                std::mem::take(&mut self.measure.cur_voices[2]),
                std::mem::take(&mut self.measure.cur_voices[3]),
            ];
            value
        };
        let mut meas = meas;
        let staff_list = self.staff_measures.entry(sid).or_default();
        if let Some(count) = self.measure.cur_measure_repeat.filter(|count| *count > 0)
            && let Some(source) = staff_list.len().checked_sub(usize::from(count))
        {
            // MuseScore stores no notes: copy the repeated content so playback
            // and validation see it. Only one-measure repeats keep the sign.
            let source = staff_list[source].clone();
            meas.repeat_content_from(&source);
            if count == 1 {
                meas.measure_repeat = Some(1);
            }
        }
        staff_list.push(meas);
        self.measure.in_measure = false;
        Ok(())
    }

    /// `"Spanner" if self.spanner.in_volta_spanner`
    pub(super) fn end_spanner(&mut self) -> Result<(), Error> {
        if self.spanner.volta_has_prev
            && !self.spanner.volta_has_body
            && !self.spanner.volta_has_next
        {
            // The marker stands where the volta stops: after notes of this bar it
            // closes this bar (however far back the volta began), at the start of
            // a bar it closes the one before.
            let after_notes = self.voice_position_beats() > 1e-9;
            if after_notes && self.measure.cur_volta.is_none() {
                self.measure.cur_volta = Some(VoltaBracket {
                    number: self.spanner.open_volta_number.unwrap_or(1),
                    kind: "end".to_string(),
                    numbers: std::mem::take(&mut self.spanner.open_volta_numbers),
                });
            } else if (after_notes || !self.spanner.volta_prev_is_prior_measure)
                && let Some(current) = self.measure.cur_volta.as_mut()
            {
                current.kind = if current.kind == "begin" {
                    "begin_end".to_string()
                } else {
                    "end".to_string()
                };
            } else if let Some(previous) = self
                .staff_measures
                .get_mut(&self.measure.current_staff_id.unwrap_or(1))
                .and_then(|measures| measures.last_mut())
                .filter(|measure| measure.volta.is_some())
            {
                previous.volta_discontinue = !self.spanner.volta_hooked;
                let Some(previous) = previous.volta.as_mut() else {
                    return Ok(());
                };
                previous.kind = if previous.kind == "begin" {
                    "begin_end".to_string()
                } else {
                    "end".to_string()
                };
            } else if let Some(previous) = self
                .staff_measures
                .get_mut(&self.measure.current_staff_id.unwrap_or(1))
                .and_then(|measures| measures.last_mut())
            {
                previous.volta_discontinue = !self.spanner.volta_hooked;
                previous.volta = Some(VoltaBracket {
                    number: self.spanner.open_volta_number.unwrap_or(1),
                    kind: "end".to_string(),
                    numbers: std::mem::take(&mut self.spanner.open_volta_numbers),
                });
            }
            self.spanner.open_volta_number = None;
        } else {
            let label = if self.spanner.volta_text.trim().is_empty() {
                self.spanner.volta_endings.as_str()
            } else {
                self.spanner.volta_text.as_str()
            };
            let number = parse_volta_number(label);
            // `<endings>1,2</endings>`: the passes the ending is played on.
            let passes = VoltaBracket::parse_passes(&self.spanner.volta_endings);
            let numbers = if passes.len() > 1 { passes } else { Vec::new() };
            let number = numbers.first().copied().unwrap_or(number);
            let kind = if self.spanner.volta_has_next {
                "begin"
            } else {
                "begin_end"
            };
            self.spanner.open_volta_number = self.spanner.volta_has_next.then_some(number);
            self.spanner.open_volta_numbers = numbers.clone();
            self.measure.cur_volta = Some(VoltaBracket {
                number,
                kind: kind.to_string(),
                numbers,
            });
        }
        self.spanner.in_volta_spanner = false;
        Ok(())
    }
}

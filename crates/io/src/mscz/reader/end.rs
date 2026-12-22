use super::*;

impl MscxReader {
    /// A closing tag.
    pub(crate) fn on_end(&mut self, e: &quick_xml::events::BytesEnd<'_>) -> Result<(), Error> {
        let name = local_name_str(e.local_name().as_ref());
        let t = std::mem::take(&mut self.text);
        let t = t.trim();
        let closing_depth = self.element_depth;
        self.element_depth = self.element_depth.saturating_sub(1);
        if let Some(ignored_depth) = self.ignored_score_depth {
            if closing_depth == ignored_depth {
                self.ignored_score_depth = None;
            }
            return Ok(());
        }
        if name == "visible" && t == "0" {
            if self.note.in_note_elem && closing_depth == self.note.note_depth + 1 {
                self.note.note_hidden = true;
            } else if self.chord.in_rest_elem
                && !self.chord.in_chord
                && closing_depth == self.chord.rest_depth + 1
            {
                self.chord.rest_hidden = true;
            }
        }

        match name.as_str() {
            "up" if self.spanner.in_chord_slur_spanner && !self.spanner.chord_slur_in_next => {
                self.spanner.chord_slur_location.placement = match t {
                    "up" => Some("above".into()),
                    "down" => Some("below".into()),
                    _ => None,
                };
            }
            "voices" if self.spanner.in_chord_slur_spanner && self.spanner.chord_slur_in_next => {
                if let Ok(value) = t.parse() {
                    self.spanner.chord_slur_location.voice_delta = value;
                } else {
                    self.spanner.chord_slur_location.invalid = true;
                }
            }
            "staves" if self.spanner.in_chord_slur_spanner && self.spanner.chord_slur_in_next => {
                if let Ok(value) = t.parse() {
                    self.spanner.chord_slur_location.staff_delta = value;
                } else {
                    self.spanner.chord_slur_location.invalid = true;
                }
            }
            "measures" if self.spanner.in_chord_slur_spanner && self.spanner.chord_slur_in_next => {
                if let Ok(value) = t.parse() {
                    self.spanner.chord_slur_location.measure_delta = value;
                } else {
                    self.spanner.chord_slur_location.invalid = true;
                }
            }
            "fractions"
                if self.spanner.in_chord_slur_spanner && self.spanner.chord_slur_in_next =>
            {
                if let Some((n, d)) = t.split_once('/')
                    && let (Ok(n), Ok(d)) = (n.parse::<i32>(), d.parse::<u32>())
                    && d != 0
                {
                    self.spanner.chord_slur_location.beat_delta = f64::from(n) * 4.0 / f64::from(d);
                } else {
                    self.spanner.chord_slur_location.invalid = true;
                }
            }
            "next" if self.spanner.in_chord_slur_spanner => {
                self.spanner.chord_slur_in_next = false;
            }
            "fractions"
                if self
                    .measure
                    .voice_location_depth
                    .is_some_and(|depth| closing_depth == depth + 1) =>
            {
                let (numerator, denominator) = t
                    .split_once('/')
                    .ok_or_else(|| Error::Xml("invalid MSCX voice location fraction".into()))?;
                let numerator: i64 = numerator
                    .trim()
                    .parse()
                    .map_err(|_| Error::Xml("unsupported MSCX voice location offset".into()))?;
                let denominator: u32 = denominator
                    .trim()
                    .parse()
                    .map_err(|_| Error::Xml("invalid MSCX voice location denominator".into()))?;
                if denominator == 0 {
                    return Err(Error::Xml("invalid MSCX voice location denominator".into()));
                }
                if numerator < 0 || self.measure.voice_has_backward_location {
                    self.measure.voice_backward = whole_fraction_add(
                        self.measure.voice_backward,
                        (i128::from(numerator), i128::from(denominator)),
                    )?;
                    self.measure.voice_backward_beats = self.measure.voice_backward.0 as f64 * 4.0
                        / self.measure.voice_backward.1 as f64;
                    self.measure.voice_has_backward_location = self.measure.voice_backward.0 != 0;
                    if !self.measure.voice_has_backward_location {
                        self.measure.backward_base = None;
                    }
                    // MuseScore may visit several earlier directions before
                    // returning to the note cursor; a partial forward step
                    // is not a new rhythmic gap. A cursor still behind the
                    // voice places the next chord or rest in another voice,
                    // and one past it leaves a gap in this voice.
                    if self.measure.voice_backward.0 > 0 {
                        append_mscx_gap(
                            &mut self.measure.cur_voices[self.measure.measure_voice_index.min(3)],
                            self.measure.voice_backward,
                        )?;
                        self.measure.voice_backward = (0, 1);
                        self.measure.backward_base = None;
                        self.measure.voice_backward_beats = 0.0;
                        self.measure.voice_has_backward_location = false;
                    }
                } else {
                    let ticks = u32::try_from(numerator)
                        .ok()
                        .and_then(|n| n.checked_mul(4))
                        .ok_or_else(|| Error::Xml("MSCX voice location overflow".into()))?;
                    crate::gap::append_gap_rests(
                        &mut self.measure.cur_voices[self.measure.measure_voice_index.min(3)],
                        ticks,
                        denominator,
                    )?;
                }
            }
            "location" if self.measure.voice_location_depth == Some(closing_depth) => {
                self.measure.voice_location_depth = None;
            }
            // Voice-level line spanners (HairPin, Pedal, MuseScore 3.x Slur)
            "subtype" if self.spanner.in_line_body && !self.spanner.in_line_segment => {
                self.spanner.line_subtype = Some(t.to_string());
            }
            "placement"
                if self.spanner.in_line_body
                    && !self.spanner.in_line_segment
                    && matches!(self.spanner.line_spanner, Some(MscxLineKind::HairPin)) =>
            {
                self.spanner.line_hairpin_above = match t {
                    "above" => Some(true),
                    "below" => Some(false),
                    _ => None,
                };
            }
            "Segment" if self.spanner.in_line_segment => {
                self.spanner.in_line_segment = false;
            }
            "HairPin" | "Pedal" | "Slur" | "Ottava" | "Trill" if self.spanner.in_line_body => {
                self.spanner.in_line_body = false;
            }
            "Spanner" if self.spanner.line_spanner.is_some() && !self.spanner.in_line_body => {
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
                if self.spanner.line_has_prev {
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
                        }
                    }
                }
            }
            "subtype" if self.measure.in_measure_repeat_elem => {
                if let Ok(count) = t.parse::<u8>() {
                    self.measure.cur_measure_repeat = Some(count);
                }
            }
            "RepeatMeasure" | "MeasureRepeat" if self.measure.in_measure_repeat_elem => {
                self.measure.in_measure_repeat_elem = false;
            }
            "measureRepeatCount" if self.measure.in_measure => {
                if let Ok(count) = t.parse::<u8>() {
                    self.measure.cur_measure_repeat = Some(count);
                }
            }
            "subtype" if self.measure.in_layout_break => match t {
                "line" => self.measure.cur_system_break = true,
                "page" => self.measure.cur_page_break = true,
                "section" => self.measure.cur_section_break = true,
                _ => {}
            },
            "LayoutBreak" if self.measure.in_layout_break => {
                self.measure.in_layout_break = false;
            }
            "subtype" if self.measure.in_barline_elem => {
                if let Some(barline) = mscx_barline(t) {
                    self.measure.cur_barline_right = barline;
                }
            }
            "staffMove" | "move" if self.chord.in_chord && !self.note.in_note_elem => {
                self.chord.chord_staff_move = t.trim().parse::<i64>().unwrap_or(0).clamp(-8, 8);
            }
            "visible" if self.measure.in_barline_elem && t.trim() == "0" => {
                self.measure.cur_barline_right = Barline::Invisible;
            }
            "BarLine" if self.measure.in_barline_elem => {
                self.measure.in_barline_elem = false;
            }
            // Metadata
            "metaTag" if self.marks.in_meta_tag => {
                match self.marks.meta_tag_name.as_str() {
                    // An empty title keeps the default, as `<metaTag name="workTitle"/>` does.
                    "workTitle" | "title" if !t.is_empty() => self.metadata.title = t.to_string(),
                    "composer" => self.metadata.composer = t.to_string(),
                    "lyricist" => self.metadata.lyricist = t.to_string(),
                    "copyright" => self.metadata.copyright = t.to_string(),
                    "workNumber" => self.metadata.work_number = t.to_string(),
                    "movementTitle" => self.metadata.movement_title = t.to_string(),
                    _ => {}
                }
                self.marks.in_meta_tag = false;
            }

            // Part
            "trackName" if self.part.in_part => {
                self.part.cur_part_name = t.to_string();
            }
            "defaultClef" if self.part.in_part => {
                if let Some(slot) = self.part.cur_part_default_clefs.last_mut() {
                    *slot = Some(mscz_clef_type(t.trim()));
                }
            }
            "name" if self.part.cur_drum.is_some() => {
                if let Some(d) = self.part.cur_drum.as_mut() {
                    d.name = Some(t.to_string());
                }
            }
            "line" if self.part.cur_drum.is_some() => {
                let line = t
                    .parse::<i16>()
                    .map_err(|_| Error::Xml("invalid drum staff line".into()))?;
                let position = 4_i16
                    .checked_sub(line)
                    .and_then(|p| i8::try_from(p).ok())
                    .ok_or_else(|| Error::Xml("drum staff line out of range".into()))?;
                if let Some(d) = self.part.cur_drum.as_mut() {
                    d.staff_position = Some(position);
                }
            }
            "voice" if self.part.cur_drum.is_some() => {
                let voice = t
                    .parse::<u8>()
                    .ok()
                    .filter(|v| *v < 4)
                    .ok_or_else(|| Error::Xml("invalid drum voice".into()))?;
                if let Some(d) = self.part.cur_drum.as_mut() {
                    d.preferred_voice = Some(voice + 1);
                }
            }
            "head" if self.part.cur_drum.is_some() => {
                if let Some(d) = self.part.cur_drum.as_mut() {
                    d.notehead = Some(mscx_note_head(t));
                }
            }
            "Drum" if self.part.in_instrument => {
                if let Some(d) = self.part.cur_drum.take() {
                    self.part.cur_drums.push(d);
                }
            }
            "clef" if self.part.in_instrument => {
                self.part
                    .instrument_clefs
                    .push((self.part.instrument_clef_staff, mscz_clef_type(t.trim())));
                self.part.instrument_clef_staff = 1;
            }
            "shortName" if self.part.in_part => {
                self.part.cur_part_short_name = t.to_string();
            }
            "transposeChromatic" if self.part.in_instrument => {
                self.part.cur_part_transpose = t.trim().parse().unwrap_or(0);
            }
            "Instrument" if self.part.in_part => {
                self.part.in_instrument = false;
            }
            "Channel" if self.part.in_instrument => {
                if self.part.candidate_channel_priority > self.part.selected_channel_priority {
                    self.part.selected_channel_priority = self.part.candidate_channel_priority;
                    self.part.cur_part_program = self.part.candidate_channel_program;
                    self.part.cur_part_channel = self.part.candidate_midi_channel;
                }
                if !self.part.candidate_channel_name.is_empty() {
                    self.part
                        .cur_named_channels
                        .push(acorde_core::NamedInstrumentChannel {
                            name: self.part.candidate_channel_name.clone(),
                            program: self.part.candidate_channel_program,
                            midi_channel: self.part.candidate_midi_channel,
                        });
                }
                self.part.in_channel = false;
            }
            "midiChannel" if self.part.in_channel => {
                self.part.candidate_midi_channel = t.parse::<u8>().unwrap_or(0).min(15);
            }
            "barLineSpan" if self.part.in_bar_line_span => {
                if let Some(spec) = self.part.cur_part_staff_group_specs.last_mut() {
                    spec.barlines_connect = matches!(t, "1" | "true" | "yes");
                }
                self.part.in_bar_line_span = false;
            }
            "Part" if self.part.in_part => {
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
            }

            // Staff close
            // A tab StaffType's tablature is recorded when the StaffType closes.
            "Staff" if self.measure.current_staff_id.is_some() && !self.measure.in_measure => {
                self.measure.current_staff_id = None;
            }

            // Measure close
            "Measure" if self.measure.in_measure => {
                let sid = self.measure.current_staff_id.unwrap_or(1);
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
                    let beats =
                        |change: &acorde_core::MidMeasureClef| change.offset.beats().unwrap_or(0.0);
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
                    value.time_symbol = self.measure.cur_time_symbol;
                    value.key_sig = self.measure.cur_key.clone();
                    value.clef = cur_clef_in_measure.clone();
                    value.mid_clefs = mid_clefs;
                    value.tempo = self.measure.cur_tempo;
                    value.barline_left = self.measure.cur_barline_left.clone();
                    value.barline_right = self.measure.cur_barline_right.clone();
                    value.volta = self.measure.cur_volta.clone();
                    value.rehearsal = self.measure.cur_rehearsal.take();
                    value.navigation = self.measure.cur_navigation.take();
                    value.texts = std::mem::take(&mut self.measure.cur_texts);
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
            }

            // KeySig
            "accidental" | "concertKey" if self.signature.in_keysig => {
                self.signature.keysig_accidental = t.parse().unwrap_or(0);
            }
            "actualKey" if self.signature.in_keysig => {
                self.signature.keysig_actual = t.parse().ok();
            }
            "mode" if self.signature.in_keysig => {
                self.signature.keysig_mode = t.to_string();
            }
            "KeySig" if self.signature.in_keysig => {
                let mode = if self.signature.keysig_mode.is_empty() {
                    "major"
                } else {
                    self.signature.keysig_mode.as_str()
                };
                self.measure.cur_key = Some(KeySignature {
                    fifths: self
                        .signature
                        .keysig_actual
                        .unwrap_or(self.signature.keysig_accidental),
                    mode: mode.to_string(),
                });
                self.signature.in_keysig = false;
            }

            // TimeSig
            "subtype" if self.signature.in_timesig => {
                self.signature.timesig_subtype = t.parse().unwrap_or(0);
            }
            "visible" if self.signature.in_timesig => {
                self.signature.timesig_hidden = t == "0";
            }
            "sigN" if self.signature.in_timesig => {
                self.signature.timesig_n = t.parse().unwrap_or(4);
            }
            "sigD" if self.signature.in_timesig => {
                self.signature.timesig_d = t.parse().unwrap_or(4);
            }
            "TimeSig" if self.signature.in_timesig => {
                self.measure.cur_time_symbol = match (
                    self.signature.timesig_subtype,
                    self.signature.timesig_n,
                    self.signature.timesig_d,
                ) {
                    (1, 4, 4) => Some(TimeSymbol::Common),
                    (2, 2, 2) => Some(TimeSymbol::Cut),
                    _ => None,
                };
                self.measure.cur_time = Some(TimeSignature {
                    numerator: self.signature.timesig_n,
                    denominator: self.signature.timesig_d,
                });
                self.signature.in_timesig = false;
            }

            // Clef
            "concertClefType" | "clefType" if self.signature.in_clef_elem => {
                self.signature.clef_type_str = t.to_string();
            }
            "Clef" if self.signature.in_clef_elem => {
                let voice = if self.measure.in_measure_voice_wrapper {
                    self.measure.measure_voice_index.min(3)
                } else {
                    0
                };
                let offset = self.measure.cur_voices[voice]
                    .iter()
                    .filter(|note| !note.is_grace)
                    .map(Note::beats)
                    .sum::<f64>();
                self.measure.cur_clef_events.push((
                    voice,
                    offset,
                    mscz_clef_type(&self.signature.clef_type_str),
                ));
                self.signature.in_clef_elem = false;
            }

            // Tempo: MuseScore stores quarter-notes-per-second
            "tempo" if self.signature.in_tempo_elem => {
                let qps: f64 = t.parse().unwrap_or(2.0);
                self.measure.cur_tempo = Some((qps * 60.0).round() as u16);
            }
            "visible" if self.signature.in_tempo_elem => {
                self.measure.cur_tempo_hidden = t.trim() == "0";
            }
            "Tempo" if self.signature.in_tempo_elem => {
                self.signature.in_tempo_elem = false;
            }
            "text" if self.marks.in_rehearsal => {
                self.marks.mark_text = t.trim().to_string();
            }
            "RehearsalMark" if self.marks.in_rehearsal => {
                if !self.marks.mark_text.is_empty() {
                    self.measure.cur_rehearsal = Some(std::mem::take(&mut self.marks.mark_text));
                }
                self.marks.in_rehearsal = false;
            }
            "label" if self.marks.in_marker => {
                self.marks.marker_label = t.trim().to_ascii_lowercase();
            }
            "Marker" if self.marks.in_marker => {
                let mark = match self.marks.marker_label.as_str() {
                    "segno" | "varsegno" => Some("Segno"),
                    "codab" | "varcoda" | "codetta" => Some("Coda"),
                    "fine" => Some("Fine"),
                    "coda" | "tocoda" | "tocodasym" => Some("ToCoda"),
                    _ => None,
                };
                if let Some(mark) = mark {
                    self.measure
                        .cur_navigation
                        .get_or_insert_with(|| mark.to_string());
                }
                self.marks.in_marker = false;
            }
            "jumpTo" if self.marks.in_jump => {
                self.marks.jump_fields[0] = t.trim().to_ascii_lowercase()
            }
            "playUntil" if self.marks.in_jump => {
                self.marks.jump_fields[1] = t.trim().to_ascii_lowercase()
            }
            "continueAt" if self.marks.in_jump => {
                self.marks.jump_fields[2] = t.trim().to_ascii_lowercase()
            }
            "Jump" if self.marks.in_jump => {
                // A jump back to the start or a segno, playing until the end, the fine or
                // a coda (then continuing at the coda).
                let from_segno = self.marks.jump_fields[0].contains("segno");
                let mark = match (from_segno, self.marks.jump_fields[1].as_str()) {
                    (false, "fine") => "DaCapoAlFine",
                    (false, until) if until.contains("coda") => "DaCapoAlCoda",
                    (false, _) => "DaCapo",
                    (true, "fine") => "DalSegnoAlFine",
                    (true, until) if until.contains("coda") => "DalSegnoAlCoda",
                    (true, _) => "DalSegno",
                };
                self.measure
                    .cur_navigation
                    .get_or_insert_with(|| mark.to_string());
                self.marks.in_jump = false;
            }
            "symbol" if self.marks.in_breath => {
                self.marks.breath_symbol = t.trim().to_string();
            }
            "Breath" if self.marks.in_breath => {
                let articulation = if self
                    .marks
                    .breath_symbol
                    .to_ascii_lowercase()
                    .contains("caesura")
                {
                    Articulation::Caesura
                } else {
                    Articulation::BreathMark
                };
                if let Some(note) =
                    self.measure.cur_voices[self.measure.measure_voice_index.min(3)].last_mut()
                    && !note.articulations.contains(&articulation)
                {
                    note.articulations.push(articulation);
                }
                self.marks.in_breath = false;
            }

            // MuseScore harmony labels remain available as display text while the
            // bounded harmonyInfo fields are projected into canonical ChordSymbol data.
            "name" if self.marks.in_harmony => {
                self.marks.harmony_name = t.to_string();
            }
            "root" if self.marks.in_harmony => {
                self.marks.harmony_root = t
                    .trim()
                    .parse::<i32>()
                    .ok()
                    .filter(|value| (MIN_HARMONY_TPC..=MAX_HARMONY_TPC).contains(value));
            }
            "base" | "bass" if self.marks.in_harmony => {
                self.marks.harmony_bass = t
                    .trim()
                    .parse::<i32>()
                    .ok()
                    .filter(|value| (MIN_HARMONY_TPC..=MAX_HARMONY_TPC).contains(value));
            }
            "placement" if self.marks.in_harmony => {
                self.marks.harmony_placement = Some(t.trim().to_string());
            }
            "function" if self.marks.in_harmony => {
                let value = t.trim();
                self.marks.harmony_function = (!value.is_empty()).then(|| value.to_string());
            }
            "Harmony" if self.marks.in_harmony => {
                if let Some(root) = self.marks.harmony_root {
                    self.marks.pending_chord_symbol = Some(mscx_chord_symbol(
                        root,
                        &self.marks.harmony_name,
                        self.marks.harmony_bass,
                        self.marks.harmony_placement.take(),
                        self.marks.harmony_function.take(),
                    ));
                }
                // Without a root the chord cannot be a symbol; keep its text.
                if self.marks.harmony_root.is_none() && !self.marks.harmony_name.trim().is_empty() {
                    self.measure.cur_texts.push({
                        let mut value = StyledText::new(
                            TextStyle::ChordSymbol,
                            self.marks.harmony_name.trim().to_string(),
                        );
                        value.placement = self.marks.harmony_placement.clone();
                        value
                    });
                }
                self.marks.in_harmony = false;
            }
            "style" if self.marks.in_text_element => {
                let style = t.to_ascii_lowercase();
                self.marks.mscx_text_style = if style.contains("chord") {
                    TextStyle::ChordSymbol
                } else if style.contains("rehearsal") {
                    TextStyle::RehearsalMark
                } else if style.contains("technique") {
                    TextStyle::Technique
                } else if style.contains("lyric") {
                    TextStyle::Lyrics
                } else if style.contains("figured") {
                    TextStyle::FiguredBass
                } else if style.contains("expression") || style.contains("tempo") {
                    TextStyle::Expression
                } else {
                    TextStyle::Generic
                };
            }
            "text" if self.marks.in_text_element => {
                self.marks.mscx_text_value = t.to_string();
            }
            "Text" if self.marks.in_text_element => {
                if !self.marks.mscx_text_value.trim().is_empty() {
                    let styled = StyledText::new(
                        self.marks.mscx_text_style,
                        self.marks.mscx_text_value.trim().to_string(),
                    );
                    if self.marks.mscx_text_is_score_level {
                        self.marks.score_texts.push(styled);
                    } else {
                        self.measure.cur_texts.push(styled);
                    }
                }
                self.marks.in_text_element = false;
                self.marks.mscx_text_is_score_level = false;
            }
            "StaffText" | "Expression" | "SystemText" if self.marks.in_text_element => {
                if !self.marks.mscx_text_value.trim().is_empty() {
                    let styled = {
                        let mut value = StyledText::new(
                            self.marks.mscx_text_style,
                            self.marks.mscx_text_value.trim().to_string(),
                        );
                        value.offset_x = self.marks.mscx_text_offset_x;
                        value.offset_y = self.marks.mscx_text_offset_y;
                        value
                    };
                    if self.marks.mscx_text_is_score_level {
                        self.marks.score_texts.push(styled);
                    } else {
                        self.measure.cur_texts.push(styled);
                    }
                }
                self.marks.in_text_element = false;
                self.marks.mscx_text_is_score_level = false;
            }
            "VBox" => {
                self.marks.in_vbox = false;
            }
            "digit" if self.marks.in_figured_bass_item => {
                self.marks.figured_bass_number = t.to_string();
            }
            "prefix" if self.marks.in_figured_bass_item => {
                self.marks.figured_bass_prefix = mscx_figured_bass_modifier(t);
            }
            "suffix" if self.marks.in_figured_bass_item => {
                self.marks.figured_bass_suffix = mscx_figured_bass_modifier(t);
            }
            "continuationLine" if self.marks.in_figured_bass_item => {
                self.marks.figured_bass_extender = matches!(t.trim(), "1" | "true");
            }
            "FiguredBassItem" if self.marks.in_figured_bass_item => {
                if !self.marks.figured_bass_number.is_empty() {
                    self.measure.cur_figured_bass.push({
                        let mut value = FiguredBassFigure::default();
                        value.number = self.marks.figured_bass_number.clone();
                        value.prefix = self.marks.figured_bass_prefix.clone();
                        value.suffix = self.marks.figured_bass_suffix.clone();
                        value.extender = self.marks.figured_bass_extender;
                        value
                    });
                }
                self.marks.in_figured_bass_item = false;
            }
            "FiguredBass" if self.marks.in_figured_bass => {
                if !self.measure.cur_figured_bass.is_empty() {
                    let display = self
                        .measure
                        .cur_figured_bass
                        .iter()
                        .map(|figure| {
                            format!(
                                "{}{}{}",
                                mscx_figured_bass_display_modifier(figure.prefix.as_deref()),
                                figure.number,
                                mscx_figured_bass_display_modifier(figure.suffix.as_deref())
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    self.measure
                        .cur_texts
                        .push(StyledText::new(TextStyle::FiguredBass, display));
                }
                self.marks.in_figured_bass = false;
            }

            // Chord content
            "durationType" if self.chord.in_chord || self.chord.in_rest_elem => {
                self.chord.chord_duration = Some(mscz_duration_type(t));
            }
            "dots" if self.chord.in_chord || self.chord.in_rest_elem => {
                self.chord.chord_dots = t.parse().unwrap_or(0);
            }
            // MuseScore 3.x: <voice> is a text element inside Chord/Rest
            "voice"
                if (self.chord.in_chord || self.chord.in_rest_elem) && !self.note.in_note_elem =>
            {
                let v: usize = t.parse().unwrap_or(1);
                self.chord.chord_voice = v.saturating_sub(1).min(3);
            }
            // Feature M: MuseScore 4.x voice wrapper end
            "voice"
                if self.measure.in_measure_voice_wrapper
                    && !self.chord.in_chord
                    && !self.chord.in_rest_elem =>
            {
                self.measure.in_measure_voice_wrapper = false;
                self.measure.voice_has_backward_location = false;
                self.measure.voice_backward_beats = 0.0;
                self.measure.voice_backward = (0, 1);
                self.measure.backward_base = None;
                self.measure.backward_event_onset = None;
                self.measure.measure_voice_index += 1;
            }

            // Note fields
            "pitch" if self.note.in_note_elem => {
                self.note.note_midi = t.parse().unwrap_or(60);
            }
            "tpc" if self.note.in_note_elem => {
                self.note.note_tpc = t.parse().unwrap_or(14);
            }
            "createMultiMeasureRests" => {
                self.create_multi_measure_rests = t.trim() == "1";
            }
            "tpc2" if self.note.in_note_elem => {
                self.note.note_tpc2 = t.parse().ok();
            }
            "ghost" if self.note.in_note_elem => {
                self.note.note_ghost = t.trim() == "1";
            }
            "subtype" if self.note.in_accidental => {
                self.note.note_microtone_cents = match t {
                    "quarter-sharp" | "quartersharp" | "qs" => 50,
                    "quarter-flat" | "quarterflat" | "qf" => -50,
                    _ => 0,
                };
            }
            // `<bracket>` 1–3: parentheses, brackets or braces; `<role>1`: placed by the
            // user (a cautionary accidental).
            "bracket" if self.note.in_accidental => {
                if t != "0" {
                    self.note.note_accidental_display = AccidentalDisplay::Parenthesized;
                }
            }
            "role" if self.note.in_accidental => {
                if t == "1" && self.note.note_accidental_display == AccidentalDisplay::Auto {
                    self.note.note_accidental_display = AccidentalDisplay::Cautionary;
                }
            }
            "string" if self.note.in_note_elem => {
                self.note.note_tab_string = t.parse::<u8>().ok();
            }
            "fret" if self.note.in_note_elem => {
                self.note.note_tab_fret = t.parse::<u8>().ok();
            }
            // MuseScore writes `<Fingering><text>2</text></Fingering>`; older acorde
            // files hold the digit directly.
            "text" if self.note.in_fingering => {
                self.note.fingering_text = t.to_string();
            }
            "Fingering" if self.note.in_note_elem => {
                let value = if self.note.fingering_text.is_empty() {
                    t
                } else {
                    self.note.fingering_text.trim()
                };
                if let Ok(fingering) = value.parse::<u8>() {
                    self.note.note_fingerings.push(fingering);
                }
                self.note.in_fingering = false;
                self.note.fingering_text.clear();
            }
            "lines" if self.signature.in_staff_type => {
                if let Ok(lines) = t.parse::<u8>() {
                    self.signature.staff_type_lines = lines;
                }
            }
            "string"
                if self.signature.in_string_data
                    && self.signature.in_staff_type
                    && self.signature.staff_type_is_tab =>
            {
                if let Ok(tuning) = t.parse::<i16>() {
                    self.signature.staff_tuning.push(tuning);
                }
            }
            "StringData" if self.signature.in_string_data => {
                self.signature.in_string_data = false;
            }
            "StaffType" if self.signature.in_staff_type => {
                let sid = self.measure.current_staff_id.unwrap_or(1);
                let lines = self.signature.staff_type_lines.max(1);
                self.staff_presentation_lines.insert(sid, lines);
                if self.signature.staff_type_is_tab {
                    let mut tuning = std::mem::take(&mut self.signature.staff_tuning);
                    tuning.truncate(lines as usize);
                    if tuning.len() < lines as usize {
                        tuning.resize(lines as usize, 0);
                    }
                    self.staff_tablature.insert(
                        sid,
                        TablatureConfig {
                            lines,
                            tuning_midi: tuning,
                            capo: 0,
                        },
                    );
                }
                self.signature.in_staff_type = false;
                self.signature.staff_type_is_tab = false;
            }
            "Accidental" if self.note.in_accidental => {
                self.note.in_accidental = false;
            }

            "measures" | "staves" | "voices" if self.note.in_tie_prev_location => {
                if let Some(location) = self.note.note_tie_source.as_mut() {
                    let (number, invalid) = match name.as_str() {
                        "measures" => (&mut location.measures, &mut location.invalid_measures),
                        "staves" => (&mut location.staves, &mut location.invalid_staves),
                        "voices" => (&mut location.voices, &mut location.invalid_voices),
                        _ => unreachable!(),
                    };
                    match t.trim().parse::<i32>() {
                        Ok(value) => {
                            *number = value;
                            *invalid = None;
                        }
                        Err(_) => {
                            *number = 0;
                            *invalid = Some(t.trim().to_string());
                        }
                    }
                }
            }
            "fractions" if self.note.in_tie_prev_location => {
                if let Some(location) = self.note.note_tie_source.as_mut() {
                    location.fractions = Some(t.trim().to_string());
                }
            }
            "location" if self.note.in_tie_prev_location => self.note.in_tie_prev_location = false,
            "prev" if self.note.in_tie_prev => self.note.in_tie_prev = false,
            "partialSpannerDirection" if self.note.in_partial_tie => {
                self.note.note_partial_incoming = t.trim() == "incoming";
            }
            "PartialTie" if self.note.in_partial_tie => self.note.in_partial_tie = false,
            // Note-level Spanner/Tie
            "next" if self.spanner.in_spanner => {}
            "Spanner" if self.spanner.in_spanner => {
                if self.spanner.spanner_is_tie {
                    self.chord.chord_tie_start |= self.spanner.spanner_has_next;
                    self.chord.chord_tie_end |= self.spanner.spanner_has_prev;
                    self.note.note_tie_start |= self.spanner.spanner_has_next;
                    self.note.note_tie_end |= self.spanner.spanner_has_prev;
                }
                if self.spanner.spanner_is_glissando {
                    self.spanner.chord_glissando.0 |= self.spanner.spanner_has_next;
                    self.spanner.chord_glissando.1 |= self.spanner.spanner_has_prev;
                }
                self.spanner.spanner_is_glissando = false;
                self.spanner.in_spanner = false;
                self.note.in_tie_prev = false;
                self.note.in_tie_prev_location = false;
                self.spanner.spanner_is_tie = false;
                self.spanner.spanner_has_next = false;
                self.spanner.spanner_has_prev = false;
            }

            // Feature L: Chord-level Slur Spanner
            "Spanner" if self.spanner.in_chord_slur_spanner => {
                if self.spanner.chord_slur_has_next {
                    self.spanner.chord_slur_start = true;
                    if !self.spanner.chord_slur_location.invalid
                        && (self.spanner.chord_slur_location.voice_delta != 0
                            || self.spanner.chord_slur_location.staff_delta != 0)
                    {
                        self.spanner
                            .chord_cross_slurs
                            .push(self.spanner.chord_slur_location.clone());
                    }
                }
                if self.spanner.chord_slur_has_prev {
                    self.spanner.chord_slur_end = true;
                }
                self.spanner.in_chord_slur_spanner = false;
            }

            // Feature J: Volta Spanner
            "beginText" | "text" if self.spanner.in_volta_spanner => {
                self.spanner.volta_text = t.to_string();
            }
            "endings" if self.spanner.in_volta_spanner => {
                self.spanner.volta_endings = t.to_string();
            }
            "measures" if self.spanner.in_volta_spanner && self.spanner.volta_in_prev => {
                self.spanner.volta_prev_is_prior_measure =
                    t.trim().parse::<i32>().is_ok_and(|n| n < 0);
            }
            "prev" if self.spanner.in_volta_spanner => {
                self.spanner.volta_in_prev = false;
            }
            "Spanner" if self.spanner.in_volta_spanner => {
                if self.spanner.volta_has_prev
                    && !self.spanner.volta_has_body
                    && !self.spanner.volta_has_next
                {
                    // A within-bar end marker closes a volta already begun in this
                    // measure. Otherwise it closes the previous bar's volta.
                    if !self.spanner.volta_prev_is_prior_measure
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
                        .and_then(|measure| measure.volta.as_mut())
                    {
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
            }

            // Feature J: endRepeat barline
            "endRepeat" if self.measure.in_measure => {
                self.measure.cur_barline_right = Barline::RepeatEnd;
            }

            // Feature K: Dynamic
            "subtype" if self.marks.in_dynamic_elem => {
                self.marks.pending_dynamic = parse_dynamic_str(t);
            }
            "Dynamic" if self.marks.in_dynamic_elem => {
                self.marks.in_dynamic_elem = false;
            }

            // Feature K: Lyrics
            "text" if self.marks.in_lyrics_elem => {
                self.marks.lyrics_text = t.to_string();
            }
            "syllabic" if self.marks.in_lyrics_elem => {
                self.marks.lyrics_syllabic = t.to_string();
            }
            // A lyric spanning more than its own chord carries an extender line.
            "ticks" | "ticks_f" if self.marks.in_lyrics_elem => {
                self.marks.lyrics_extend = t
                    .trim()
                    .split('/')
                    .next()
                    .and_then(|value| value.parse::<i64>().ok())
                    .is_some_and(|value| value != 0);
            }
            "no" if self.marks.in_lyrics_elem => {
                self.marks.lyrics_no = t
                    .trim()
                    .parse::<u8>()
                    .ok()
                    .and_then(|index| index.checked_add(1))
                    .filter(|verse| *verse <= acorde_core::VerseLyric::MAX_VERSE);
            }
            "Lyrics" if self.marks.in_lyrics_elem => {
                self.marks.in_lyrics_elem = false;
                if !self.marks.lyrics_text.is_empty() {
                    self.marks.chord_lyrics.push((
                        Some(self.marks.lyrics_no.unwrap_or(1)),
                        Lyric {
                            placement_above: None,
                            text: std::mem::take(&mut self.marks.lyrics_text),
                            syllabic: if self.marks.lyrics_syllabic.is_empty() {
                                "single".to_string()
                            } else {
                                self.marks.lyrics_syllabic.clone()
                            },
                            extend: self.marks.lyrics_extend,
                        },
                    ));
                }
            }
            "subtype" if self.chord.in_arpeggio => {
                self.chord.chord_arpeggiate = Some(!matches!(
                    t.trim().to_ascii_lowercase().as_str(),
                    "down" | "downward"
                ));
            }
            "Arpeggio" if self.chord.in_arpeggio => {
                self.chord.in_arpeggio = false;
            }
            "subtype" if self.chord.in_tremolo => {
                self.chord.chord_tremolo = Some(mscx_tremolo_level(t));
                self.chord.chord_tremolo_pair = t.trim().to_ascii_lowercase().starts_with('c');
            }
            "Tremolo" if self.chord.in_tremolo => {
                self.chord.in_tremolo = false;
            }
            "subtype" if self.chord.in_chord_line => {
                self.chord.chord_line_subtype = t.trim().to_string();
            }
            "ChordLine" if self.chord.in_chord_line => {
                let articulation = match self.chord.chord_line_subtype.as_str() {
                    "1" | "fall" => Some(Articulation::Falloff),
                    "2" | "doit" => Some(Articulation::Doit),
                    "3" | "plop" => Some(Articulation::Plop),
                    "4" | "scoop" => Some(Articulation::Scoop),
                    _ => None,
                };
                if let Some(articulation) = articulation {
                    self.chord.chord_articulations.push(articulation);
                }
                self.chord.in_chord_line = false;
            }
            "subtype" if self.chord.in_articulation => {
                self.chord.articulation_subtype = t.to_string();
            }
            "head" if self.note.in_note_elem => {
                self.note.note_head = mscx_note_head(t);
            }
            "stemDirection" if self.chord.in_chord && !self.note.in_note_elem => {
                self.chord.chord_stem_up = match t.trim().to_ascii_lowercase().as_str() {
                    "up" => Some(true),
                    "down" => Some(false),
                    "auto" => None,
                    _ => None,
                };
            }
            "StemDirection" if self.chord.in_beam => {
                self.chord.beam_stem_up = match t.trim().to_ascii_lowercase().as_str() {
                    "up" => Some(true),
                    "down" => Some(false),
                    "auto" => None,
                    _ => None,
                };
            }
            "BeamMode" if self.chord.in_chord && !self.note.in_note_elem => {
                self.chord.chord_explicit_unbeamed = t.trim().eq_ignore_ascii_case("no");
                self.chord.chord_beam = match t.trim().to_ascii_lowercase().as_str() {
                    "begin" => BeamState::Begin,
                    "continue" | "mid" => BeamState::Continue,
                    "end" => BeamState::End,
                    _ => BeamState::None,
                };
            }
            "Beam" if self.chord.in_beam => {
                if let Some(stem_up) = self.chord.beam_stem_up {
                    let voice = self.chord.last_voice_index.min(3);
                    let start = self.chord.beam_group_starts[voice]
                        .min(self.measure.cur_voices[voice].len());
                    for note in &mut self.measure.cur_voices[voice][start..] {
                        note.stem_up = Some(stem_up);
                    }
                }
                self.chord.beam_group_starts[self.chord.last_voice_index.min(3)] =
                    self.measure.cur_voices[self.chord.last_voice_index.min(3)].len();
                self.chord.in_beam = false;
            }
            "Articulation" | "Ornament" if self.chord.in_articulation => {
                if let Some(articulation) = mscx_articulation(&self.chord.articulation_subtype) {
                    self.chord.chord_articulations.push(articulation);
                }
                self.chord.in_articulation = false;
            }
            "actualNotes" if self.chord.in_tuplet => {
                self.chord.tuplet_actual_notes = t.parse::<u8>().ok();
            }
            "normalNotes" if self.chord.in_tuplet => {
                self.chord.tuplet_normal_notes = t.parse::<u8>().ok();
            }
            "Tuplet" if self.chord.in_tuplet => {
                if let (Some(actual_notes), Some(normal_notes)) = (
                    self.chord.tuplet_actual_notes.filter(|value| *value > 0),
                    self.chord.tuplet_normal_notes.filter(|value| *value > 0),
                ) {
                    self.chord.current_tuplet = Some(TupletInfo {
                        actual_notes,
                        normal_notes,
                    });
                }
                self.chord.in_tuplet = false;
            }

            // Note close
            "Note" if self.note.in_note_elem => {
                // A transposing staff keeps written pitches: the concert pitch moved by
                // the instrument's interval, spelled by `tpc2` when present.
                let transpose = self
                    .measure
                    .current_staff_id
                    .and_then(|id| self.part.staff_transpose.get(&id))
                    .copied()
                    .unwrap_or(0);
                let pitch = if transpose == 0 {
                    tpc_midi_to_pitch(self.note.note_tpc, self.note.note_midi)
                } else {
                    let written = self.note.note_midi - i32::from(transpose);
                    match self.note.note_tpc2 {
                        Some(tpc2) => tpc_midi_to_pitch(tpc2, written),
                        None => Pitch::from_midi(written.clamp(0, 127) as u8, false),
                    }
                };
                self.chord.chord_pitches.push(Pitch::with_microtone(
                    pitch.step,
                    pitch.octave,
                    pitch.alter,
                    self.note.note_microtone_cents,
                ));
                if let (Some(string), Some(fret)) =
                    (self.note.note_tab_string, self.note.note_tab_fret)
                {
                    self.chord
                        .chord_tab_positions
                        .push(TabPosition { string, fret });
                }
                self.chord.chord_tie_starts.push(self.note.note_tie_start);
                self.chord
                    .chord_accidentals
                    .push(self.note.note_accidental_display);
                self.chord.chord_ghosts.push(self.note.note_ghost);
                self.chord
                    .chord_pitch_fingerings
                    .push(self.note.note_fingerings.first().copied());
                self.chord
                    .chord_fingerings
                    .extend(self.note.note_fingerings.iter().copied());
                self.chord.chord_tie_ends.push(self.note.note_tie_end);
                self.chord
                    .chord_partial_incoming
                    .push(self.note.note_partial_incoming);
                self.chord
                    .chord_tie_sources
                    .push(self.note.note_tie_source.take());
                self.chord.chord_notes_hidden += usize::from(self.note.note_hidden);
                self.note.in_note_elem = false;
            }

            // Chord close
            "Chord" if self.chord.in_chord => {
                let dur = self
                    .chord
                    .chord_duration
                    .clone()
                    .unwrap_or(Duration::Quarter);
                if !self.chord.chord_pitches.is_empty() {
                    let mut note = Note::new(self.chord.chord_pitches[0].clone(), dur);
                    note.dot_count = self.chord.chord_dots;
                    if std::mem::take(&mut self.chord.pending_fermata) {
                        note.articulations.push(Articulation::Fermata);
                    }
                    note.tie_start = self.chord.chord_tie_start;
                    (note.glissando_start, note.glissando_end) = self.spanner.chord_glissando;
                    note.tie_end = self.chord.chord_tie_end;
                    note.slur_start = self.spanner.chord_slur_start;
                    note.slur_end = self.spanner.chord_slur_end;
                    note.pitches = self.chord.chord_pitches.clone();
                    note.set_pitch_ties(&self.chord.chord_tie_starts, &self.chord.chord_tie_ends);
                    if self.chord.chord_partial_incoming.contains(&true) {
                        note.pitch_incoming_partial_ties =
                            self.chord.chord_partial_incoming.clone();
                    }
                    if self.chord.chord_tie_sources.iter().any(Option::is_some) {
                        note.pitch_tie_sources = self.chord.chord_tie_sources.clone();
                    }
                    if self
                        .chord
                        .chord_accidentals
                        .iter()
                        .any(|display| *display != AccidentalDisplay::Auto)
                    {
                        note.pitch_accidentals = self.chord.chord_accidentals.clone();
                    }
                    if self.chord.chord_ghosts.contains(&true) {
                        note.pitch_parentheses = self.chord.chord_ghosts.clone();
                    }
                    note.tab_positions = self.chord.chord_tab_positions.clone();
                    note.tab_position = note.tab_positions.first().cloned();
                    note.fingerings = self.chord.chord_fingerings.clone();
                    note.fingering = note.fingerings.first().copied();
                    if self.chord.chord_pitches.len() > 1
                        && self
                            .chord
                            .chord_pitch_fingerings
                            .iter()
                            .any(Option::is_some)
                    {
                        note.pitch_fingerings = self.chord.chord_pitch_fingerings.clone();
                    }
                    note.guitar_technique = self.note.note_technique.clone();
                    note.tuplet = self.chord.current_tuplet.clone();
                    note.is_grace = self.chord.chord_is_grace;
                    note.grace_slash = self.chord.chord_grace_slash;
                    note.arpeggiate = self.chord.chord_arpeggiate;
                    note.hidden = self.chord.chord_notes_hidden == self.chord.chord_pitches.len();
                    // Held as the target's score-wide staff id until the part's staves
                    // are known (`assemble_score` maps it to an index in the part).
                    note.cross_staff = self
                        .measure
                        .current_staff_id
                        .and_then(|id| i64::try_from(id).ok())
                        .map(|id| id + self.chord.chord_staff_move)
                        .filter(|_| self.chord.chord_staff_move != 0)
                        .and_then(|target| usize::try_from(target).ok())
                        .map(|target_staff| acorde_core::CrossStaff {
                            target_staff,
                            target_voice: None,
                        });
                    note.stem_up = self.chord.chord_stem_up;
                    note.beam = self.chord.chord_beam;
                    note.explicit_unbeamed = self.chord.chord_explicit_unbeamed;
                    note.note_head = self.note.note_head.clone();
                    note.chord_symbol = self.marks.pending_chord_symbol.take();
                    if let Some(level) = self.chord.chord_tremolo {
                        if self.chord.chord_tremolo_pair {
                            note.tremolo_pair = Some("start".into());
                        }
                        note.articulations.push(Articulation::Tremolo(level));
                    }
                    note.articulations
                        .extend(self.chord.chord_articulations.iter().cloned());
                    if let Some(dyn_val) = self.marks.pending_dynamic.take() {
                        note.dynamic = Some(dyn_val);
                    }
                    crate::assign_note_verses(
                        &mut note,
                        std::mem::take(&mut self.marks.chord_lyrics),
                    );
                    let v = self.chord.chord_voice.min(3);
                    if !note.is_grace {
                        if let Some((kind, above)) = self.spanner.pending_hairpin[v].take() {
                            note.hairpin_start = Some(kind);
                            note.hairpin_above = above;
                        }
                        note.pedal_start |= std::mem::take(&mut self.spanner.pending_pedal[v]);
                        if let Some(kind) = self.spanner.pending_ottava[v].take() {
                            note.ottava_start = Some(kind);
                        }
                        note.slur_start |= std::mem::take(&mut self.spanner.pending_slur[v]);
                        if std::mem::take(&mut self.spanner.pending_trill[v]) {
                            note.trill_line_start = true;
                            if !note.articulations.contains(&Articulation::Trill) {
                                note.articulations.push(Articulation::Trill);
                            }
                        }
                    }
                    let staff_id = self.measure.current_staff_id.unwrap_or(1);
                    let measure = self.staff_measures.get(&staff_id).map_or(0, Vec::len);
                    if self.measure.backward_event_onset.is_some() {
                        // Moved to another voice once the bar closes, so a
                        // cross-voice slur from it cannot be located here.
                        self.spanner.chord_cross_slurs.clear();
                    }
                    for location in self.spanner.chord_cross_slurs.drain(..) {
                        self.spanner.cross_voice_slurs.push(CrossVoiceSlur {
                            staff_id,
                            measure,
                            voice: v,
                            note: self.measure.cur_voices[v].len(),
                            location,
                        });
                    }
                    if let Some(onset) = self.measure.backward_event_onset.take() {
                        let length = mscx_event_whole_fraction(&note)?;
                        self.measure.backward_events.push((onset, note));
                        advance_mscx_backward_cursor(
                            &mut self.measure.cur_voices[self.measure.measure_voice_index.min(3)],
                            &mut self.measure.voice_backward,
                            length,
                        )?;
                        self.measure.voice_has_backward_location =
                            self.measure.voice_backward.0 != 0;
                        if !self.measure.voice_has_backward_location {
                            self.measure.backward_base = None;
                        }
                        self.measure.voice_backward_beats = self.measure.voice_backward.0 as f64
                            * 4.0
                            / self.measure.voice_backward.1 as f64;
                    } else {
                        self.measure.cur_voices[v].push(note);
                    }
                }
                self.measure.backward_event_onset = None;
                self.chord.in_chord = false;
            }

            // Rest close
            "Rest" if self.chord.in_rest_elem => {
                let dur = self
                    .chord
                    .chord_duration
                    .clone()
                    .unwrap_or(Duration::Quarter);
                let mut rest = Note::rest(dur);
                rest.dot_count = self.chord.chord_dots;
                rest.tuplet = self.chord.current_tuplet.clone();
                if std::mem::take(&mut self.chord.pending_fermata) {
                    rest.articulations.push(Articulation::Fermata);
                }
                rest.hidden = self.chord.rest_hidden;
                let v = self.chord.chord_voice.min(3);
                // Lines may start on a rest (a hairpin under a rest before the entry).
                if let Some((kind, above)) = self.spanner.pending_hairpin[v].take() {
                    rest.hairpin_start = Some(kind);
                    rest.hairpin_above = above;
                }
                rest.pedal_start = std::mem::take(&mut self.spanner.pending_pedal[v]);
                rest.ottava_start = self.spanner.pending_ottava[v].take();
                if let Some(onset) = self.measure.backward_event_onset.take() {
                    let length = mscx_event_whole_fraction(&rest)?;
                    self.measure.backward_events.push((onset, rest));
                    advance_mscx_backward_cursor(
                        &mut self.measure.cur_voices[self.measure.measure_voice_index.min(3)],
                        &mut self.measure.voice_backward,
                        length,
                    )?;
                    self.measure.voice_has_backward_location = self.measure.voice_backward.0 != 0;
                    if !self.measure.voice_has_backward_location {
                        self.measure.backward_base = None;
                    }
                    self.measure.voice_backward_beats = self.measure.voice_backward.0 as f64 * 4.0
                        / self.measure.voice_backward.1 as f64;
                } else {
                    self.measure.cur_voices[v].push(rest);
                }
                self.marks.pending_chord_symbol = None;
                self.chord.in_rest_elem = false;
            }

            _ => {}
        }
        Ok(())
    }
}

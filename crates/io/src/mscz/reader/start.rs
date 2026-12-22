use super::*;

impl MscxReader {
    /// An opening tag.
    pub(crate) fn on_start(&mut self, e: &BytesStart<'_>) -> Result<(), Error> {
        self.element_count += 1;
        if self.element_count > MAX_ELEMENTS {
            return Err(Error::Xml("document too large".into()));
        }
        let name = local_name_str(e.local_name().as_ref());
        self.text.clear();
        self.element_depth += 1;
        if name == "Score" && self.ignored_score_depth.is_none() {
            if self.main_score_seen {
                self.ignored_score_depth = Some(self.element_depth);
            } else {
                self.main_score_seen = true;
            }
        }
        if self.ignored_score_depth.is_some() {
            return Ok(());
        }

        match name.as_str() {
            "metaTag" if !self.part.in_part && self.measure.current_staff_id.is_none() => {
                self.marks.in_meta_tag = true;
                self.marks.meta_tag_name = attr_str(e, b"name").unwrap_or_default();
            }
            "Part" if !self.part.in_part && self.measure.current_staff_id.is_none() => {
                self.part.in_part = true;
                self.part.cur_part_name.clear();
                self.part.cur_part_short_name.clear();
                self.part.cur_part_program = 0;
                self.part.cur_part_channel = 0;
                self.part.selected_channel_priority = 0;
                self.part.cur_named_channels.clear();
                self.part.cur_drums.clear();
                self.part.cur_drum = None;
                self.part.cur_part_transpose = 0;
                self.part.cur_part_staff_ids.clear();
                self.part.cur_part_staff_count = 0;
                self.part.cur_part_default_clefs.clear();
                self.part.cur_part_staff_group_specs.clear();
                self.part.instrument_clefs.clear();
            }
            "Drum" if self.part.in_instrument => {
                let key = attr_usize(e, b"pitch")
                    .filter(|p| *p <= 127)
                    .ok_or_else(|| Error::Xml("invalid drum MIDI key".into()))?
                    as u8;
                if self.part.cur_drums.len() >= 128
                    || self.part.cur_drum.is_some()
                    || self
                        .part
                        .cur_drums
                        .iter()
                        .any(|d| d.midi_unpitched == Some(key))
                {
                    return Err(Error::Xml("duplicate or excessive drum definitions".into()));
                }
                self.part.cur_drum = Some({
                    let mut value = acorde_core::PercussionInstrument::default();
                    value.id = format!("mscx-drum-{key}");
                    value.midi_unpitched = Some(key);
                    value
                });
            }
            "clef" if self.part.in_instrument => {
                self.part.instrument_clef_staff = attr_usize(e, b"staff").unwrap_or(1).max(1);
            }
            "Instrument" if self.part.in_part => {
                self.part.in_instrument = true;
            }
            "Channel" if self.part.in_instrument => {
                self.part.in_channel = true;
                self.part.candidate_channel_name = attr_str(e, b"name").unwrap_or_default();
                self.part.candidate_channel_priority =
                    match Some(self.part.candidate_channel_name.as_str()) {
                        None | Some("") | Some("normal") | Some("arco") => 2,
                        _ => 1,
                    };
                self.part.candidate_channel_program = 0;
                self.part.candidate_midi_channel = 0;
            }
            "barLineSpan" if self.part.in_part => {
                self.part.in_bar_line_span = true;
            }
            "Staff" if !self.part.in_part && self.measure.current_staff_id.is_none() => {
                let id = attr_usize(e, b"id").unwrap_or(1);
                let declared_part = self
                    .part
                    .parts_meta
                    .iter()
                    .find(|meta| meta.staff_ids.contains(&Some(id)));
                let part = declared_part.or_else(|| {
                    let ordinal = self.score_staff_order.len();
                    let mut first_staff = 0usize;
                    self.part.parts_meta.iter().find(|meta| {
                        let belongs = ordinal < first_staff + meta.staff_count.max(1);
                        first_staff += meta.staff_count.max(1);
                        belongs
                    })
                });
                if let Some(meta) = part
                    && meta.transpose != 0
                {
                    self.part.staff_transpose.insert(id, meta.transpose);
                }
                self.score_staff_order.push(id);
                self.measure.current_staff_id = Some(id);
                self.staff_measures.entry(id).or_default();
                self.measure.cur_measure_num = 0;
                self.signature.in_staff_type = false;
                self.signature.staff_type_is_tab = false;
                self.signature.staff_type_lines = 5;
                self.signature.staff_tuning.clear();
            }
            "VBox" if self.measure.current_staff_id.is_some() && !self.measure.in_measure => {
                self.marks.in_vbox = true;
            }
            "Staff" if self.part.in_part => {
                self.part.cur_part_staff_count += 1;
                self.part.cur_part_staff_ids.push(attr_usize(e, b"id"));
                self.part.cur_part_default_clefs.push(None);
            }
            "StaffType" if self.measure.current_staff_id.is_some() => {
                self.signature.in_staff_type = true;
                self.signature.staff_type_is_tab = attr_str(e, b"group").as_deref() == Some("tab");
                self.signature.staff_type_lines = if self.signature.staff_type_is_tab {
                    6
                } else {
                    5
                };
                self.signature.staff_tuning.clear();
            }
            "StringData" if self.signature.in_staff_type => {
                self.signature.in_string_data = true;
            }
            "Measure" if self.measure.current_staff_id.is_some() && !self.measure.in_measure => {
                self.measure.in_measure = true;
                self.chord.beam_group_starts = [0; 4];
                self.chord.last_voice_index = 0;
                self.marks.pending_chord_symbol = None;
                let sequential_number = self.measure.cur_measure_num.saturating_add(1);
                self.measure.cur_measure_num = attr_str(e, b"number")
                    .and_then(|value| value.parse::<u32>().ok())
                    .unwrap_or(sequential_number);
                self.measure.cur_measure_len =
                    attr_str(e, b"len").and_then(|value| parse_mscx_measure_len(&value));
                self.measure.cur_key = None;
                self.measure.cur_time = None;
                self.measure.cur_time_symbol = None;
                self.signature.timesig_hidden = false;
                self.measure.cur_clef_events.clear();
                self.measure.cur_tempo = None;
                self.measure.cur_tempo_hidden = false;
                self.measure.cur_voices = [vec![], vec![], vec![], vec![]];
                self.measure.cur_channel_switches.clear();
                self.measure.cur_barline_left = Barline::Normal;
                self.measure.cur_barline_right = Barline::Normal;
                self.measure.cur_system_break = false;
                self.measure.cur_page_break = false;
                self.measure.cur_section_break = false;
                self.measure.cur_measure_repeat = None;
                self.measure.cur_rehearsal = None;
                self.measure.cur_navigation = None;
                self.measure.cur_volta = None;
                self.measure.cur_texts.clear();
                self.measure.cur_figured_bass.clear();
                self.measure.measure_voice_index = 0;
                self.measure.in_measure_voice_wrapper = false;
            }
            "KeySig" if self.measure.in_measure => {
                self.signature.in_keysig = true;
                self.signature.keysig_accidental = 0;
                self.signature.keysig_actual = None;
                self.signature.keysig_mode.clear();
            }
            "TimeSig" if self.measure.in_measure => {
                self.signature.in_timesig = true;
                self.signature.timesig_n = 4;
                self.signature.timesig_d = 4;
                self.signature.timesig_hidden = false;
                self.signature.timesig_subtype = 0;
            }
            "Clef" if self.measure.in_measure => {
                self.signature.in_clef_elem = true;
                self.signature.clef_type_str.clear();
            }
            "Tempo" if self.measure.in_measure => {
                self.signature.in_tempo_elem = true;
            }
            "RehearsalMark" if self.measure.in_measure => {
                self.marks.in_rehearsal = true;
                self.marks.mark_text.clear();
            }
            "Marker" if self.measure.in_measure => {
                self.marks.in_marker = true;
                self.marks.marker_label.clear();
            }
            "Jump" if self.measure.in_measure => {
                self.marks.in_jump = true;
                self.marks.jump_fields = Default::default();
            }
            "Breath" if self.measure.in_measure => {
                self.marks.in_breath = true;
                self.marks.breath_symbol.clear();
            }
            "Harmony"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                self.marks.in_harmony = true;
                self.marks.harmony_name.clear();
                self.marks.harmony_root = None;
                self.marks.harmony_bass = None;
                self.marks.harmony_placement = None;
                self.marks.harmony_function = None;
            }
            "Text"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                self.marks.in_text_element = true;
                self.marks.mscx_text_is_score_level = false;
                self.marks.mscx_text_style = TextStyle::Generic;
                self.marks.mscx_text_value.clear();
                self.marks.mscx_text_offset_x = None;
                self.marks.mscx_text_offset_y = None;
            }
            // MuseScore 4 writes expression text (dolce, espressivo) as `<Expression>`
            // and system-wide text as `<SystemText>`.
            "StaffText" | "Expression" | "SystemText"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                self.marks.in_text_element = true;
                self.marks.mscx_text_is_score_level = false;
                self.marks.mscx_text_style = if name == "Expression" {
                    TextStyle::Expression
                } else {
                    TextStyle::Generic
                };
                self.marks.mscx_text_value.clear();
                self.marks.mscx_text_offset_x = None;
                self.marks.mscx_text_offset_y = None;
            }
            "channelSwitch" if self.measure.in_measure && self.marks.in_text_element => {
                if let Some(channel_name) = attr_str(e, b"name") {
                    let voice = attr_usize(e, b"voice").unwrap_or(0);
                    let position_beats = self.measure.cur_voices
                        [self.measure.measure_voice_index.min(3)]
                    .iter()
                    .map(Note::beats)
                    .sum::<f64>()
                        + self.measure.voice_backward_beats;
                    self.measure
                        .cur_channel_switches
                        .push(acorde_core::VoiceChannelSwitch {
                            voice,
                            position_beats,
                            channel_name,
                        });
                }
            }
            "Text" | "StaffText" if self.marks.in_vbox && !self.measure.in_measure => {
                self.marks.in_text_element = true;
                self.marks.mscx_text_is_score_level = true;
                self.marks.mscx_text_style = TextStyle::Generic;
                self.marks.mscx_text_value.clear();
                self.marks.mscx_text_offset_x = None;
                self.marks.mscx_text_offset_y = None;
            }
            "offset" if self.marks.in_text_element => {
                self.marks.mscx_text_offset_x =
                    attr_str(e, b"x").and_then(|value| value.parse().ok());
                self.marks.mscx_text_offset_y =
                    attr_str(e, b"y").and_then(|value| value.parse().ok());
            }
            "FiguredBass"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                self.marks.in_figured_bass = true;
                self.measure.cur_figured_bass.clear();
            }
            "FiguredBassItem" if self.marks.in_figured_bass => {
                self.marks.in_figured_bass_item = true;
                self.marks.figured_bass_number.clear();
                self.marks.figured_bass_prefix = None;
                self.marks.figured_bass_suffix = None;
                self.marks.figured_bass_extender = false;
            }
            "Chord"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                self.chord.in_chord = true;
                self.chord.chord_duration = None;
                self.chord.chord_dots = 0;
                self.chord.chord_voice = if self.measure.in_measure_voice_wrapper {
                    self.measure.measure_voice_index
                } else {
                    0
                };
                self.measure.backward_event_onset = None;
                if self.measure.voice_has_backward_location {
                    if whole_fraction_is_negligible(self.measure.voice_backward) {
                        self.measure.voice_has_backward_location = false;
                        self.measure.voice_backward = (0, 1);
                        self.measure.backward_base = None;
                        self.measure.voice_backward_beats = 0.0;
                    } else {
                        let base = match self.measure.backward_base {
                            Some(base) => base,
                            None => mscx_voice_whole_fraction(
                                &self.measure.cur_voices[self.measure.measure_voice_index.min(3)],
                            )?,
                        };
                        self.measure.backward_base = Some(base);
                        let onset = whole_fraction_add(base, self.measure.voice_backward)?;
                        if onset.0 < 0 {
                            return Err(Error::Xml(
                                "MSCX backward voice location before the bar start is unsupported"
                                    .into(),
                            ));
                        }
                        self.measure.backward_event_onset = Some(onset);
                    }
                }
                self.chord.last_voice_index = self.chord.chord_voice.min(3);
                self.chord.chord_stem_up = None;
                self.chord.chord_beam = BeamState::None;
                self.chord.chord_explicit_unbeamed = false;
                self.chord.chord_pitches.clear();
                self.chord.chord_tab_positions.clear();
                self.chord.chord_tie_start = false;
                self.spanner.chord_glissando = (false, false);
                self.chord.chord_tie_end = false;
                self.chord.chord_tie_starts.clear();
                self.chord.chord_accidentals.clear();
                self.chord.chord_ghosts.clear();
                self.chord.chord_pitch_fingerings.clear();
                self.chord.chord_fingerings.clear();
                self.chord.chord_tie_ends.clear();
                self.chord.chord_partial_incoming.clear();
                self.chord.chord_tie_sources.clear();
                self.spanner.chord_slur_start = false;
                self.spanner.chord_slur_end = false;
                self.spanner.chord_cross_slurs.clear();
                self.chord.chord_is_grace = false;
                self.chord.chord_grace_slash = false;
                self.chord.chord_arpeggiate = None;
                self.chord.chord_tremolo = None;
                self.chord.chord_tremolo_pair = false;
                self.chord.chord_articulations.clear();
                self.chord.chord_staff_move = 0;
                self.chord.chord_notes_hidden = 0;
            }
            "Fermata"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                self.chord.pending_fermata = true;
            }
            "Tuplet"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                self.chord.in_tuplet = true;
                self.chord.tuplet_actual_notes = None;
                self.chord.tuplet_normal_notes = None;
            }
            "Rest"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                self.chord.in_rest_elem = true;
                self.chord.rest_depth = self.element_depth;
                self.chord.rest_hidden = false;
                self.chord.chord_duration = None;
                self.chord.chord_dots = 0;
                self.chord.chord_voice = if self.measure.in_measure_voice_wrapper {
                    self.measure.measure_voice_index
                } else {
                    0
                };
                self.measure.backward_event_onset = None;
                if self.measure.voice_has_backward_location {
                    if whole_fraction_is_negligible(self.measure.voice_backward) {
                        self.measure.voice_has_backward_location = false;
                        self.measure.voice_backward = (0, 1);
                        self.measure.backward_base = None;
                        self.measure.voice_backward_beats = 0.0;
                    } else {
                        let base = match self.measure.backward_base {
                            Some(base) => base,
                            None => mscx_voice_whole_fraction(
                                &self.measure.cur_voices[self.measure.measure_voice_index.min(3)],
                            )?,
                        };
                        self.measure.backward_base = Some(base);
                        let onset = whole_fraction_add(base, self.measure.voice_backward)?;
                        if onset.0 < 0 {
                            return Err(Error::Xml(
                                "MSCX backward voice location before the bar start is unsupported"
                                    .into(),
                            ));
                        }
                        self.measure.backward_event_onset = Some(onset);
                    }
                }
            }
            "Note" if self.chord.in_chord && !self.note.in_note_elem => {
                self.note.in_note_elem = true;
                self.note.note_depth = self.element_depth;
                self.note.note_hidden = false;
                self.note.note_tie_start = false;
                self.note.note_tie_end = false;
                self.note.note_partial_incoming = false;
                self.note.note_tie_source = None;
                self.note.note_midi = 60;
                self.note.note_tpc = 14;
                self.note.note_tpc2 = None;
                self.note.note_head = NoteHead::Normal;
                self.note.note_microtone_cents = 0;
                self.note.note_accidental_display = AccidentalDisplay::Auto;
                self.note.note_ghost = false;
                self.note.note_tab_string = None;
                self.note.note_tab_fret = None;
                self.note.note_fingerings.clear();
                self.note.note_technique = None;
            }
            "acciaccatura" | "grace8" | "grace16" | "grace32" | "grace64"
                if self.chord.in_chord && !self.note.in_note_elem =>
            {
                self.chord.chord_is_grace = true;
                self.chord.chord_grace_slash = true;
            }
            "appoggiatura" | "grace4" if self.chord.in_chord && !self.note.in_note_elem => {
                self.chord.chord_is_grace = true;
            }
            "Arpeggio" if self.chord.in_chord && !self.note.in_note_elem => {
                self.chord.in_arpeggio = true;
                self.chord.chord_arpeggiate = Some(true);
            }
            "Tremolo" if self.chord.in_chord && !self.note.in_note_elem => {
                self.chord.in_tremolo = true;
                self.chord.chord_tremolo = Some(1);
            }
            "ChordLine" if self.chord.in_chord && !self.note.in_note_elem => {
                self.chord.in_chord_line = true;
                self.chord.chord_line_subtype.clear();
            }
            "Articulation" | "Ornament" if self.chord.in_chord && !self.note.in_note_elem => {
                self.chord.in_articulation = true;
                self.chord.articulation_subtype.clear();
            }
            "Fingering" if self.note.in_note_elem => {
                self.note.in_fingering = true;
                self.note.fingering_text.clear();
            }
            "Accidental" if self.note.in_note_elem => {
                self.note.in_accidental = true;
            }
            "head" if self.note.in_note_elem => {}
            "stemDirection" if self.chord.in_chord && !self.note.in_note_elem => {}
            "BeamMode" if self.chord.in_chord && !self.note.in_note_elem => {}
            "Beam"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                self.chord.in_beam = true;
                self.chord.beam_stem_up = None;
            }
            "Bend" if self.note.in_note_elem => {
                self.note.note_technique = Some(GuitarTechnique::Bend)
            }
            "Slide" if self.note.in_note_elem => {
                self.note.note_technique = Some(GuitarTechnique::Slide)
            }
            "HammerOn" if self.note.in_note_elem => {
                self.note.note_technique = Some(GuitarTechnique::HammerOn)
            }
            "PullOff" if self.note.in_note_elem => {
                self.note.note_technique = Some(GuitarTechnique::PullOff)
            }
            "PartialTie" if self.note.in_note_elem => self.note.in_partial_tie = true,
            // Note-level Tie Spanner
            "Spanner" if self.note.in_note_elem => {
                self.spanner.in_spanner = true;
                self.spanner.spanner_is_tie = attr_str(e, b"type").as_deref() == Some("Tie");
                self.spanner.spanner_is_glissando =
                    attr_str(e, b"type").as_deref() == Some("Glissando");
                self.spanner.spanner_has_next = false;
                self.spanner.spanner_has_prev = false;
            }
            "next" if self.spanner.in_spanner => {
                self.spanner.spanner_has_next = true;
            }
            "prev" if self.spanner.in_spanner => {
                self.spanner.spanner_has_prev = true;
                self.note.in_tie_prev = self.spanner.spanner_is_tie;
            }
            "location" if self.note.in_tie_prev => {
                self.note.in_tie_prev_location = true;
                self.note.note_tie_source = Some(acorde_core::TieSourceLocation::default());
            }
            // Feature M: MuseScore 4.x voice wrapper container at Measure level
            "voice"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                self.measure.in_measure_voice_wrapper = true;
                self.measure.voice_wrapper_depth = self.element_depth;
            }
            "location"
                if self.measure.in_measure_voice_wrapper
                    && self.element_depth == self.measure.voice_wrapper_depth + 1 =>
            {
                self.measure.voice_location_depth = Some(self.element_depth);
            }
            // Feature J: Volta Spanner at Measure level
            "Spanner"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                match attr_str(e, b"type").as_deref() {
                    Some("Volta") => {
                        self.spanner.in_volta_spanner = true;
                        self.spanner.volta_text.clear();
                        self.spanner.volta_has_next = false;
                        self.spanner.volta_has_prev = false;
                        self.spanner.volta_in_prev = false;
                        self.spanner.volta_prev_is_prior_measure = false;
                        self.spanner.volta_has_body = false;
                        self.spanner.volta_endings.clear();
                    }
                    Some(kind @ ("HairPin" | "Pedal" | "Slur" | "Ottava" | "Trill")) => {
                        self.spanner.line_spanner = Some(match kind {
                            "HairPin" => MscxLineKind::HairPin,
                            "Pedal" => MscxLineKind::Pedal,
                            "Ottava" => MscxLineKind::Ottava,
                            "Trill" => MscxLineKind::Trill,
                            _ => MscxLineKind::Slur,
                        });
                        self.spanner.in_line_body = false;
                        self.spanner.in_line_segment = false;
                        self.spanner.line_subtype = None;
                        self.spanner.line_hairpin_above = None;
                        self.spanner.line_has_next = false;
                        self.spanner.line_has_prev = false;
                    }
                    _ => {}
                }
            }
            "HairPin" | "Pedal" | "Slur" | "Ottava" | "Trill"
                if self.spanner.line_spanner.is_some() =>
            {
                self.spanner.in_line_body = true;
            }
            "Segment" if self.spanner.in_line_body => {
                self.spanner.in_line_segment = true;
            }
            "next" if self.spanner.line_spanner.is_some() && !self.spanner.in_line_body => {
                self.spanner.line_has_next = true;
            }
            "prev" if self.spanner.line_spanner.is_some() && !self.spanner.in_line_body => {
                self.spanner.line_has_prev = true;
            }
            "LayoutBreak" if self.measure.in_measure => {
                self.measure.in_layout_break = true;
            }
            "RepeatMeasure" | "MeasureRepeat" if self.measure.in_measure => {
                self.measure.in_measure_repeat_elem = true;
                self.measure.cur_measure_repeat.get_or_insert(1);
            }
            "BarLine"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                self.measure.in_barline_elem = true;
            }
            "next" if self.spanner.in_volta_spanner => {
                self.spanner.volta_has_next = true;
            }
            "prev" if self.spanner.in_volta_spanner => {
                self.spanner.volta_has_prev = true;
                self.spanner.volta_in_prev = true;
            }
            "Volta" if self.spanner.in_volta_spanner => {
                self.spanner.volta_has_body = true;
            }
            // Feature L: Slur Spanner at Chord level
            "Spanner" if self.chord.in_chord && !self.note.in_note_elem => {
                if attr_str(e, b"type").as_deref() == Some("Slur") {
                    self.spanner.in_chord_slur_spanner = true;
                    self.spanner.chord_slur_has_next = false;
                    self.spanner.chord_slur_has_prev = false;
                    self.spanner.chord_slur_in_next = false;
                    self.spanner.chord_slur_location = SlurLocation::default();
                }
            }
            "next" if self.spanner.in_chord_slur_spanner => {
                self.spanner.chord_slur_has_next = true;
                self.spanner.chord_slur_in_next = true;
            }
            // The `<prev>` marker sits in the chord where the slur ends.
            "prev" if self.spanner.in_chord_slur_spanner => {
                self.spanner.chord_slur_has_prev = true;
            }
            // Feature K: Dynamic at Measure level
            "Dynamic" if self.measure.in_measure && !self.chord.in_chord => {
                self.marks.in_dynamic_elem = true;
            }
            // Feature K: Lyrics inside Chord
            "Lyrics" if self.chord.in_chord => {
                self.marks.in_lyrics_elem = true;
                self.marks.lyrics_text.clear();
                self.marks.lyrics_syllabic.clear();
                self.marks.lyrics_no = None;
                self.marks.lyrics_extend = false;
            }
            _ => {}
        }
        Ok(())
    }
}

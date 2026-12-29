use super::*;

impl MscxReader {
    /// A self-closing element.
    pub(crate) fn on_empty(&mut self, e: &BytesStart<'_>) -> Result<(), Error> {
        self.element_count += 1;
        if self.ignored_score_depth.is_some() {
            return Ok(());
        }
        let name = local_name_str(e.local_name().as_ref());
        match name.as_str() {
            "channelSwitch" if self.measure.in_measure && self.marks.in_text_element => {
                if let Some(channel_name) = attr_str(e, "name") {
                    let voice = attr_usize(e, "voice").unwrap_or(0);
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
            // An empty MuseScore 4 voice wrapper occupies a slot just as
            // <voice></voice> does; otherwise later voices shift left.
            "voice"
                if self.measure.in_measure && !self.chord.in_chord && !self.chord.in_rest_elem =>
            {
                self.measure.measure_voice_index += 1;
            }
            "Staff" if self.part.in_part => {
                self.part.cur_part_staff_count += 1;
                self.part.cur_part_staff_ids.push(attr_usize(e, "id"));
                self.part.cur_part_default_clefs.push(None);
            }
            "bracket" if self.part.in_part => {
                let symbol = match attr_str(e, "type").as_deref() {
                    Some("1") | Some("brace") => PartGroupSymbol::Brace,
                    Some("2") | Some("square") => PartGroupSymbol::Square,
                    Some("3") | Some("line") => PartGroupSymbol::Line,
                    _ => PartGroupSymbol::Bracket,
                };
                if let Some(span) = attr_usize(e, "span") {
                    self.part.cur_part_staff_group_specs.push(StaffGroupSpec {
                        symbol,
                        span,
                        barlines_connect: false,
                    });
                }
            }
            "program" if self.part.in_channel => {
                if let Some(v) = attr_str(e, "value") {
                    self.part.candidate_channel_program = v.parse().unwrap_or(0);
                }
            }
            "Bend" if self.note.in_note_elem => {
                self.note.note_technique = Some(GuitarTechnique::Bend);
            }
            "offset" if self.note.in_fingering => {
                self.note.fingering_offset = point_attr(e);
            }
            "offset" if self.marks.in_dynamic_elem => {
                self.marks.dynamic_offset = point_attr(e);
            }
            "offset" if self.chord.in_rest_elem && !self.chord.in_chord => {
                self.chord.rest_offset_y = attr_str(e, "y").and_then(|value| value.parse().ok());
            }
            "offset" if self.marks.in_text_element => {
                self.marks.mscx_text_offset_x =
                    attr_str(e, "x").and_then(|value| value.parse().ok());
                self.marks.mscx_text_offset_y =
                    attr_str(e, "y").and_then(|value| value.parse().ok());
            }
            "Slide" if self.note.in_note_elem => {
                self.note.note_technique = Some(GuitarTechnique::Slide);
            }
            "HammerOn" if self.note.in_note_elem => {
                self.note.note_technique = Some(GuitarTechnique::HammerOn);
            }
            "PullOff" if self.note.in_note_elem => {
                self.note.note_technique = Some(GuitarTechnique::PullOff);
            }
            "next" if self.spanner.in_spanner => {
                self.spanner.spanner_has_next = true;
            }
            "prev" if self.spanner.in_spanner => {
                self.spanner.spanner_has_prev = true;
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
                self.chord.chord_arpeggiate = Some(true);
            }
            "Tremolo" if self.chord.in_chord && !self.note.in_note_elem => {
                self.chord.chord_tremolo = Some(1);
            }
            // Feature J: Repeat Start barline (empty element)
            "startRepeat" if self.measure.in_measure => {
                self.measure.cur_barline_left = Barline::RepeatStart;
            }
            "endTuplet" if self.measure.in_measure => {
                self.chord.current_tuplet = None;
            }
            _ => {}
        }
        Ok(())
    }
}

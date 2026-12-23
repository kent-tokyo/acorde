use super::*;

impl MeiReader {
    /// A closing tag.
    pub(crate) fn on_end(&mut self, event: quick_xml::events::BytesEnd<'_>) -> Result<(), Error> {
        match event.name().as_ref() {
            b"label" if self.layout.in_layout_label => {
                self.layout.in_layout_label = false;
                let text = self.layout.layout_label_text.trim().to_string();
                if !text.is_empty()
                    && let Some(group) = self.layout.layout_stack.last_mut()
                {
                    match group.children.last_mut() {
                        Some(MeiLayoutNode::Staff { label, .. })
                            if self.layout.layout_label_in_staff_def && label.is_none() =>
                        {
                            *label = Some(text);
                        }
                        _ if group.label.is_none() => group.label = Some(text),
                        _ => {}
                    }
                }
            }
            b"staffDef" => {
                self.end_staff_def()?;
            }
            b"scoreDef" => self.layout.in_score_def = false,
            b"staffGrp" => {
                self.end_staff_grp()?;
            }
            b"chordDef" => {
                if let Some(definition) = self.harm.current_chord_definition.take() {
                    self.score.chord_definitions.push(definition);
                }
            }
            b"title" => self.in_title = false,
            b"tempo" => {
                let text = self
                    .control
                    .tempo_text_buffer
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                if let (Some(staff), Some(measure_index)) =
                    (self.control.tempo_text_target.take(), self.current_measure)
                    && !text.is_empty()
                    && let Some(measure) = self.score.parts[0]
                        .staves
                        .get_mut(staff)
                        .and_then(|staff| staff.measures.get_mut(measure_index))
                {
                    measure.tempo_text.get_or_insert(text);
                }
            }
            b"dynam" => {
                self.end_dynam()?;
            }
            b"layer" => {
                self.in_layer = false;
                self.note.beam_starts.clear();
            }
            b"beam" => {
                // Only the outermost <beam> defines the group; inner ones are sub-beams.
                if let Some(first) = self.note.beam_starts.pop()
                    && self.note.beam_starts.is_empty()
                    && let Some(measure_index) = self.current_measure
                {
                    let voice = &mut self.score.parts[0].staves[self.current_staff].measures
                        [measure_index]
                        .voices[self.current_layer];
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
                self.end_syl()?;
            }
            b"verse" => self.note.current_verse = 1,
            b"chord" | b"tabGrp" if self.note.open_chord.is_some() => {
                self.note.open_chord = None;
                self.note.chord_started = false;
                self.note.note_element_depth = self.note.note_element_depth.saturating_sub(1);
            }
            b"note" | b"rest" | b"space" => {
                self.note.note_element_depth = self.note.note_element_depth.saturating_sub(1);
            }
            b"ornam" => {
                if let Some(ornament) = parse_ornament(&self.note.ornament_text) {
                    self.note.pending_articulations.push(ornament);
                }
                self.note.in_ornament = false;
            }
            b"harm" => {
                self.end_harm()?;
            }
            b"fb" => {
                self.end_fb()?;
            }
            b"f" if self.harm.in_figured_bass_figure => {
                let number = self.harm.figured_bass_figure_text.trim();
                if !number.is_empty() {
                    self.harm
                        .figured_bass_figures
                        .push(parse_mei_figured_bass_figure(
                            number,
                            self.harm.figured_bass_figure_extender,
                        ));
                }
                self.harm.figured_bass_figure_text.clear();
                self.harm.figured_bass_figure_extender = false;
                self.harm.in_figured_bass_figure = false;
            }
            b"reh" => {
                if let Some(measure_index) = self.current_measure {
                    let text = self.control.rehearsal_text.trim();
                    if !text.is_empty() {
                        self.score.parts[0].staves[self.current_staff].measures[measure_index]
                            .rehearsal = Some(text.to_string());
                    }
                }
                self.control.in_rehearsal = false;
            }
            b"dir" => {
                self.end_dir()?;
            }
            b"tuplet" => self.note.current_tuplet = None,
            b"measure" => {
                if self.open_ending.is_some() && self.current_measure.is_some() {
                    self.ending_first_measure = self.ending_first_measure.or(self.current_measure);
                    self.ending_last_measure = self.current_measure;
                }
                self.current_measure = None;
            }
            // An ending spans the bars it encloses: a volta on the first staff.
            b"ending" => {
                self.end_ending()?;
            }
            b"staff" => self.current_staff = 0,
            _ => {}
        }
        Ok(())
    }
}

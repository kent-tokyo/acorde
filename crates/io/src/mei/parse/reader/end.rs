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
                    match split_metronome_text(&text) {
                        Some((words, mut mark)) => {
                            let position = self.control.tempo_text_position;
                            mark.position_beats = position;
                            let known = measure.metronome_mark.as_ref() == Some(&mark)
                                || measure
                                    .texts
                                    .iter()
                                    .any(|text| text.metronome.as_ref() == Some(&mark));
                            if !known {
                                if measure.metronome_mark.is_none() {
                                    measure.metronome_mark = Some(mark);
                                } else {
                                    let mut styled = StyledText::new(TextStyle::Generic, "");
                                    styled.position_beats = position;
                                    styled.metronome = Some(mark);
                                    measure.texts.push(styled);
                                }
                            }
                            if !words.is_empty() {
                                measure.tempo_text.get_or_insert(words);
                            }
                        }
                        None => {
                            measure.tempo_text.get_or_insert(text);
                        }
                    }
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

/// A metronome mark written as text with a SMuFL note symbol, as Verovio writes it
/// (`Andante <glyph> = 72`): the words before the symbol and the mark.
fn split_metronome_text(text: &str) -> Option<(String, acorde_core::MetronomeMark)> {
    let unit_of = |symbol: char| match symbol {
        '\u{eca2}' => Some(Duration::Whole),
        '\u{eca3}' | '\u{eca4}' => Some(Duration::Half),
        '\u{eca5}' | '\u{eca6}' => Some(Duration::Quarter),
        '\u{eca7}' | '\u{eca8}' => Some(Duration::Eighth),
        '\u{eca9}' | '\u{ecaa}' => Some(Duration::Sixteenth),
        _ => None,
    };
    let (at, symbol) = text.char_indices().find(|(_, c)| unit_of(*c).is_some())?;
    let (before, after) = text.split_once('=')?;
    if before.len() < at {
        return None;
    }
    let number: String = after
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let mut mark = acorde_core::MetronomeMark::new(unit_of(symbol)?, number.parse().ok()?);
    mark.beat_unit_dots = before[at..]
        .chars()
        .filter(|c| *c == '\u{ecb7}')
        .count()
        .min(4) as u8;
    Some((text[..at].trim().to_string(), mark))
}

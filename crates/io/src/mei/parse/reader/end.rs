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
                self.layout.layout_label_in_staff_def = false;
                if let Some(staff_index) = self.layout.open_staff_def.take()
                    && !self.layout.staff_def_tuning.is_empty()
                    && let Some(staff) = self.score.parts[0].staves.get_mut(staff_index)
                {
                    // Course 1 is the highest string; acorde orders tuning low to high.
                    self.layout
                        .staff_def_tuning
                        .sort_by_key(|(course, _)| std::cmp::Reverse(*course));
                    let tuning_midi = self
                        .layout
                        .staff_def_tuning
                        .drain(..)
                        .map(|(_, midi)| midi)
                        .collect::<Vec<_>>();
                    staff.tablature = Some(acorde_core::TablatureConfig {
                        lines: self
                            .layout
                            .open_staff_def_lines
                            .unwrap_or(tuning_midi.len() as u8)
                            .max(1),
                        tuning_midi,
                        capo: 0,
                    });
                }
            }
            b"scoreDef" => self.layout.in_score_def = false,
            b"staffGrp" => {
                if self.layout.layout_root.is_none()
                    && let Some(group) = self.layout.layout_stack.pop()
                {
                    if let Some(parent) = self.layout.layout_stack.last_mut() {
                        parent.children.push(MeiLayoutNode::Group(group));
                    } else {
                        self.layout.layout_root = Some(group);
                    }
                }
                self.layout.staff_grp_depth = self.layout.staff_grp_depth.saturating_sub(1);
                if self.layout.staff_grp_depth > 0
                    && let Some((members, symbol, barlines_connect, explicit)) =
                        self.layout.open_staff_groups.pop()
                    && let (Some(first_staff), Some(last_staff)) =
                        (members.iter().min(), members.iter().max())
                    && first_staff < last_staff
                {
                    self.layout.staff_groups.push(StaffGroup {
                        first_staff: *first_staff,
                        last_staff: *last_staff,
                        symbol,
                        barlines_connect,
                    });
                    self.layout.staff_group_explicit.push(explicit);
                }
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
                let dynamic = parse_dynamic(&self.control.dynamic_text);
                let text = self.control.dynamic_text.trim();
                if dynamic.is_none()
                    && !text.is_empty()
                    && let (Some((placement, staff)), Some(measure_index)) =
                        (self.control.dynam_text_target.take(), self.current_measure)
                    && let Some(measure) = self.score.parts[0]
                        .staves
                        .get_mut(staff)
                        .and_then(|staff| staff.measures.get_mut(measure_index))
                {
                    // Words in a `<dynam>` (Verovio writes cresc. and dim. there).
                    measure.texts.push({
                        let mut value = StyledText::new(TextStyle::Expression, text.to_string());
                        value.placement = placement;
                        value
                    });
                }
                match (self.control.dynam_anchor.take(), dynamic) {
                    (Some(anchor), Some(dynamic)) => {
                        self.control.pending_dynams.push((anchor, dynamic))
                    }
                    (_, dynamic) => self.control.pending_dynamic = dynamic,
                }
                self.control.in_dynamic = false;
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
                if !self.note.syllable_text.trim().is_empty() {
                    let lyric = acorde_core::Lyric {
                        placement_above: None,
                        text: self.note.syllable_text.trim().to_string(),
                        syllabic: match self.note.syllable_wordpos.as_deref() {
                            Some("i") => "begin",
                            Some("m") => "middle",
                            Some("t") => "end",
                            _ => "single",
                        }
                        .to_string(),
                        extend: self.note.syllable_extender,
                    };
                    let target = (self.note.note_element_depth > 0)
                        .then_some(self.current_measure)
                        .flatten()
                        .and_then(|measure_index| {
                            self.score.parts[0].staves[self.current_staff].measures[measure_index]
                                .voices[self.current_layer]
                                .last_mut()
                        });
                    match target {
                        Some(note) => attach_mei_verse(note, self.note.current_verse, lyric),
                        None => self.note.pending_lyric = Some(lyric),
                    }
                }
                self.note.in_syllable = false;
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
                if let Some(measure_index) = self.current_measure {
                    let text = self.harm.harm_text.trim();
                    if !text.is_empty() {
                        let start_id = self.harm.harm_start_id.take();
                        if let Some(chord) = parse_chord_label(text) {
                            self.harm.pending_harm_symbols.push(PendingHarmSymbol {
                                start_id,
                                end_id: self.harm.harm_end_id.take(),
                                timestamp: self.harm.harm_tstamp,
                                end_timestamp: self.harm.harm_tstamp2.clone(),
                                chord: {
                                    let mut value = chord;
                                    value.placement = self.harm.harm_placement.clone();
                                    value.extender = self.harm.harm_extender;
                                    value.harmonic_degree = self.harm.harm_degree.clone();
                                    value.harmony_function = self.harm.harm_function.clone();
                                    value.harmony_type = self.harm.harm_type.clone();
                                    value.chord_ref = self.harm.harm_chord_ref.clone();
                                    value.written = None;
                                    value
                                },
                                label: text.to_string(),
                                staff: self.current_staff,
                                measure: measure_index,
                            });
                        } else {
                            self.score.parts[0].staves[self.current_staff].measures[measure_index]
                                .texts
                                .push(StyledText::new(TextStyle::ChordSymbol, text.to_string()));
                        }
                    }
                }
                self.harm.harm_start_id = None;
                self.harm.harm_end_id = None;
                self.harm.harm_tstamp = None;
                self.harm.harm_tstamp2 = None;
                self.harm.harm_placement = None;
                self.harm.harm_extender = false;
                self.harm.harm_degree = None;
                self.harm.harm_function = None;
                self.harm.harm_type = None;
                self.harm.harm_chord_ref = None;
                self.harm.in_harm = false;
            }
            b"fb" => {
                if let Some(measure_index) = self.current_measure {
                    let text = if self.harm.figured_bass_figures.is_empty() {
                        self.harm.figured_bass_text.trim().to_string()
                    } else {
                        self.harm
                            .figured_bass_figures
                            .iter()
                            .map(mei_figured_bass_display_text)
                            .collect::<Vec<_>>()
                            .join(" ")
                    };
                    if !text.is_empty() {
                        let measure = &mut self.score.parts[0].staves[self.current_staff].measures
                            [measure_index];
                        measure
                            .texts
                            .push(StyledText::new(TextStyle::FiguredBass, text));
                        if !self.harm.figured_bass_figures.is_empty() {
                            measure.figured_bass = self.harm.figured_bass_figures.clone();
                        }
                    }
                }
                self.harm.figured_bass_text.clear();
                self.harm.figured_bass_figures.clear();
                self.harm.in_figured_bass = false;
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
                if let (Some(measure_index), Some((style, placement, staff))) =
                    (self.current_measure, self.control.direction_style.take())
                {
                    let text = self.control.direction_text.trim();
                    if !text.is_empty()
                        && let Some(measure) = self.score.parts[0]
                            .staves
                            .get_mut(staff)
                            .and_then(|staff| staff.measures.get_mut(measure_index))
                    {
                        measure.texts.push({
                            let mut value = StyledText::new(style, text.to_string());
                            value.placement = placement;
                            value
                        });
                    }
                } else if let Some(measure_index) = self.current_measure {
                    let text = self.control.direction_text.trim();
                    let (placement, staff) = self
                        .control
                        .direction_untyped
                        .take()
                        .unwrap_or((None, self.current_staff));
                    if !text.is_empty() {
                        if let Some(navigation) = navigation_mark(text) {
                            self.score.parts[0].staves[self.current_staff].measures
                                [measure_index]
                                .navigation = Some(navigation.to_string());
                        } else if let Some(measure) = self.score.parts[0]
                            .staves
                            .get_mut(staff)
                            .and_then(|staff| staff.measures.get_mut(measure_index))
                        {
                            // The first is the bar's expression text (what export writes
                            // back as an untyped `<dir>`); further ones are styled texts.
                            if measure.expression_text.is_none() {
                                measure.expression_text = Some(text.to_string());
                            } else {
                                measure.texts.push({
                                    let mut value =
                                        StyledText::new(TextStyle::Expression, text.to_string());
                                    value.placement = placement;
                                    value
                                });
                            }
                        }
                    }
                }
                self.control.in_direction = false;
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
                if let (Some(number), Some(first), Some(last)) = (
                    self.open_ending.take(),
                    self.ending_first_measure,
                    self.ending_last_measure,
                ) && let Some(staff) = self.score.parts[0].staves.first_mut()
                {
                    let passes = std::mem::take(&mut self.open_ending_passes);
                    let kind = |value: &str| acorde_core::VoltaBracket {
                        number,
                        kind: value.to_string(),
                        numbers: passes.clone(),
                    };
                    if first == last {
                        if let Some(measure) = staff.measures.get_mut(first) {
                            measure.volta = Some(kind("begin_end"));
                        }
                    } else {
                        if let Some(measure) = staff.measures.get_mut(first) {
                            measure.volta = Some(kind("begin"));
                        }
                        if let Some(measure) = staff.measures.get_mut(last) {
                            measure.volta = Some(kind("end"));
                        }
                    }
                }
            }
            b"staff" => self.current_staff = 0,
            _ => {}
        }
        Ok(())
    }
}

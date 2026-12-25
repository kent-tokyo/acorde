use super::*;

impl MeiReader {
    /// `"staffDef"`
    pub(super) fn end_staff_def(&mut self) -> Result<(), Error> {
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
        Ok(())
    }

    /// `"staffGrp"`
    pub(super) fn end_staff_grp(&mut self) -> Result<(), Error> {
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
        Ok(())
    }

    /// `"dynam"`
    pub(super) fn end_dynam(&mut self) -> Result<(), Error> {
        if let Some((staff, at, above)) = self.control.timed_dynamic.take() {
            self.push_timed_dynamic(staff, at, above);
            self.control.in_dynamic = false;
            return Ok(());
        }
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
            (Some(anchor), Some(dynamic)) => self.control.pending_dynams.push((anchor, dynamic)),
            (_, dynamic) => self.control.pending_dynamic = dynamic,
        }
        self.control.in_dynamic = false;
        Ok(())
    }

    fn push_timed_dynamic(&mut self, staff: usize, at: f64, above: Option<bool>) {
        use acorde_core::DynamicDirectionComponent as Component;
        let components: Vec<Component> = self
            .control
            .dynamic_text
            .split_whitespace()
            .map(|word| match parse_dynamic(word) {
                Some(dynamic) => Component::Dynamic(dynamic),
                None => Component::Text(word.to_string()),
            })
            .collect();
        let Some(dynamic) = components.iter().find_map(|component| match component {
            Component::Dynamic(dynamic) => Some(*dynamic),
            _ => None,
        }) else {
            return;
        };
        let Some(measure) = self.current_measure.and_then(|index| {
            self.score.parts[0]
                .staves
                .get_mut(staff)
                .and_then(|staff| staff.measures.get_mut(index))
        }) else {
            return;
        };
        measure
            .timed_dynamics
            .push(acorde_core::TimedDynamicDirection {
                position_beats: at,
                dynamic,
                above,
                components: if components.len() > 1 {
                    components
                } else {
                    Vec::new()
                },
            });
    }

    /// `"syl"`
    pub(super) fn end_syl(&mut self) -> Result<(), Error> {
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
                    self.score.parts[0].staves[self.current_staff].measures[measure_index].voices
                        [self.current_layer]
                        .last_mut()
                });
            match target {
                Some(note) => attach_mei_verse(note, self.note.current_verse, lyric),
                None => self.note.pending_lyric = Some(lyric),
            }
        }
        self.note.in_syllable = false;
        Ok(())
    }

    /// `"harm"`
    pub(super) fn end_harm(&mut self) -> Result<(), Error> {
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
        Ok(())
    }

    /// `"fb"`
    pub(super) fn end_fb(&mut self) -> Result<(), Error> {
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
                let measure =
                    &mut self.score.parts[0].staves[self.current_staff].measures[measure_index];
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
        Ok(())
    }

    /// `"dir"`
    pub(super) fn end_dir(&mut self) -> Result<(), Error> {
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
                    value.position_beats = self.control.direction_position;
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
                    let measure =
                        &mut self.score.parts[0].staves[self.current_staff].measures[measure_index];
                    measure.navigation = Some(navigation.to_string());
                    measure.navigation_position_beats = self.control.direction_position;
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
        Ok(())
    }

    /// `"ending"`
    pub(super) fn end_ending(&mut self) -> Result<(), Error> {
        if let (Some(number), Some(first), Some(last)) = (
            self.open_ending.take(),
            self.ending_first_measure,
            self.ending_last_measure,
        ) && let Some(staff) = self.score.parts[0].staves.first_mut()
        {
            let passes = std::mem::take(&mut self.open_ending_passes);
            if std::mem::take(&mut self.open_ending_discontinue)
                && let Some(measure) = staff.measures.get_mut(last)
            {
                measure.volta_discontinue = true;
            }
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
        Ok(())
    }
}

use super::*;

impl<'a> BarAnnotations<'a> {
    /// Fingerings stack outside the staff on one side of the note, as MuseScore sets
    /// them: above, or below for a lower voice and for the lowest staff of an instrument.
    pub(super) fn push_fingerings(
        &self,
        collected: &mut Collected<'a>,
        placed: &PlacedNote<'a>,
        several_voices: bool,
    ) {
        let &BarAnnotations {
            part,
            staff,
            measure_idx,
            space,
            ..
        } = self;
        let &PlacedNote {
            note,
            voice_idx,
            note_idx,
            x,
            anchor_y,
            band,
            lower_voice,
            ..
        } = placed;
        let below = if several_voices {
            lower_voice
        } else {
            self.fingering_below
        };
        let scale = if note.is_grace || note.is_cue {
            crate::render::GRACE_SCALE
        } else {
            1.0
        };
        // A small note's stem and heads are scaled about its anchor.
        let top = anchor_y + (placed.top - anchor_y) * scale;
        let bottom = anchor_y + (placed.bottom - anchor_y) * scale;
        let size_u = FINGERING_FONT_SIZE_U * scale;
        let size = size_u * space;
        let mut labels = finger_labels(note);
        if labels.is_empty() {
            return;
        }
        let number_top = tuplet_number_top_over(
            placed.voice,
            part,
            staff,
            measure_idx,
            voice_idx,
            note_idx,
            x,
            self.note_points,
            self.stem_tips,
            band.top_y,
            space,
        );
        if below {
            labels.reverse();
        }
        for (index, label) in labels.into_iter().enumerate() {
            let (rise, drop, half) = if label.circled {
                (
                    (STRING_RING_CENTRE_EM + STRING_RING_EM) * size,
                    (STRING_RING_EM - STRING_RING_CENTRE_EM) * size,
                    STRING_RING_EM * size,
                )
            } else {
                let digits = label.number.to_string().len() as f32;
                (0.72 * size, 0.02 * size, 0.29 * digits * size)
            };
            // A beam is drawn round the stem tips: clear its thickness too.
            let gap = if note.beam == acorde_core::BeamState::None {
                0.35
            } else {
                0.6
            } * space;
            let top = number_top.map_or(top, |number| top.min(number));
            let y = if below {
                (band.bottom_y + gap).max(bottom + gap) + rise
            } else {
                (band.top_y - gap).min(top - gap) - drop
            };
            let (dx, dy) = note
                .fingering_offsets
                .get(label.source.unwrap_or(usize::MAX))
                .copied()
                .flatten()
                .map_or((0.0, 0.0), |(dx, dy)| {
                    (dx as f32 * space, dy as f32 * space)
                });
            let (x, y) = (x + dx, y + dy);
            collected
                .annotations
                .push(SemanticAnnotation::Fingering { label, x, size_u });
            let mut value = GlyphPlacement::default();
            value.resource_key =
                format!("fingering:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}:{index}");
            let mut metrics = GlyphMetrics::default();
            metrics.left_mm = -half;
            metrics.top_mm = -rise;
            metrics.width_mm = 2.0 * half;
            metrics.height_mm = rise + drop;
            value.metrics = metrics;
            value.x_mm = x;
            value.y_mm = y;
            value.priority = FINGERING_PRIORITY;
            collected.owner.push(
                value,
                GlyphCollisionClass::Annotation,
                if below {
                    GlyphCollisionDirection::Down
                } else {
                    GlyphCollisionDirection::Up
                },
            );
        }
    }

    pub(super) fn push_dynamic_and_chord(
        &self,
        collected: &mut Collected<'a>,
        placed: &PlacedNote<'a>,
    ) {
        let &BarAnnotations {
            part,
            staff,
            measure_idx,
            space,
            chord_size_u,
            has_lyrics,
            ..
        } = self;
        let &PlacedNote {
            note,
            voice_idx,
            note_idx,
            x,
            band,
            lower_voice,
            top: note_top,
            bottom: note_bottom,
            ..
        } = placed;
        for (class, text, above, priority) in [
            (
                "acorde-dynamic",
                note.dynamic
                    .as_ref()
                    .map(|value| value.to_musicxml_str().to_owned()),
                note.dynamic_above.unwrap_or(has_lyrics && !lower_voice),
                1,
            ),
            (
                "acorde-chord-symbol",
                note.chord_symbol
                    .as_ref()
                    .map(|value| engraved_chord_text(&value.display_text())),
                true,
                2,
            ),
        ] {
            let Some(text) = text else {
                continue;
            };
            let y = match (class, above) {
                ("acorde-dynamic", true) => (band.top_y - 2.0 * space).min(note_top - space),
                ("acorde-dynamic", false) => {
                    (band.bottom_y + 2.6 * space).max(note_bottom + 1.5 * space)
                }
                _ => (band.top_y - 2.8 * space).min(note_top - 1.5 * space),
            };
            let chord = class == "acorde-chord-symbol";
            // A chord symbol reads from the left edge of its note, or from the first
            // beat when it stands over a rest centred in the bar.
            let x = if !chord {
                x
            } else if note.is_rest && placed.voice.len() == 1 {
                x.min(self.start_x) - 0.6 * space
            } else {
                x - 0.6 * space
            };
            // A dynamic moved by hand keeps its move from the default place.
            let (x, y) = match (class, note.dynamic_offset) {
                ("acorde-dynamic", Some((dx, dy))) => {
                    (x + dx as f32 * space, y + dy as f32 * space)
                }
                _ => (x, y),
            };
            collected.annotations.push(SemanticAnnotation::Text {
                class,
                text: text.clone(),
                x,
                italic: !chord,
            });
            let size = if class == "acorde-chord-symbol" {
                chord_size_u
            } else {
                crate::render::annotation_font_size_u()
            };
            let width = if chord {
                crate::render::chord_text_width_u(&text)
            } else {
                crate::render::annotation_text_width_u(&text)
            } * space
                + 0.6 * space;
            let (left, top, width, height) = (class == "acorde-dynamic")
                .then(|| crate::glyphs::dynamic_extents(&text))
                .flatten()
                .map(|(l, t, w, h)| (l * space, t * space, w * space, h * space))
                .unwrap_or((
                    if chord { 0.0 } else { -width / 2.0 },
                    -size * space,
                    width,
                    1.25 * size * space,
                ));
            collected.owner.push(
                {
                    let mut value = GlyphPlacement::default();
                    value.resource_key =
                        format!("{class}:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}");
                    value.metrics = {
                        let mut value = GlyphMetrics::default();
                        value.advance_mm = 0.0;
                        value.left_mm = left;
                        value.top_mm = top;
                        value.width_mm = width;
                        value.height_mm = height;
                        value
                    };
                    value.x_mm = x;
                    value.y_mm = y;
                    // In print a lyric line keeps one baseline: a dynamic
                    // authored below a sung staff yields to the syllables.
                    value.priority = if self.dynamic_yields_to_lyrics(class, above) {
                        0
                    } else {
                        priority
                    };
                    value
                },
                GlyphCollisionClass::Annotation,
                if above {
                    GlyphCollisionDirection::Up
                } else {
                    GlyphCollisionDirection::Down
                },
            );
        }
    }

    pub(super) fn push_articulations(
        &self,
        body: &mut String,
        collected: &mut Collected<'a>,
        placed: &PlacedNote<'a>,
    ) {
        let &BarAnnotations {
            part,
            staff,
            measure_idx,
            space,
            note_points,
            stem_tips,
            ..
        } = self;
        let &PlacedNote {
            note,
            voice,
            voice_idx,
            note_idx,
            x,
            anchor_y,
            stem_up,
            band,
            lower_voice,
            top: note_top,
            bottom: note_bottom,
            ..
        } = placed;
        for (articulation_idx, articulation) in note.visible_articulations().enumerate() {
            if matches!(articulation, Articulation::Tremolo(_)) {
                // Tremolo strokes cross the stem; they are not stacked with the rest.
                crate::render::write_stem_tremolo(body, note, x, anchor_y, stem_up, space);
                continue;
            }
            let stack = articulation_idx as f32 * 0.9 * space;
            // A breath mark is a comma over the staff after the note, where the
            // breath is taken, not a mark over the notehead.
            let breath = matches!(articulation, Articulation::BreathMark);
            let note_x = x;
            let x = if breath { x + 1.3 * space } else { x };
            let (above, y) = if breath {
                (true, (band.top_y - 1.0 * space).min(note_top - space))
            } else if articulation_at_notehead(articulation) {
                // Opposite the stem, just past the notehead.
                if stem_up {
                    (false, anchor_y + 1.1 * space + stack)
                } else {
                    (true, anchor_y - 1.1 * space - stack)
                }
            } else if lower_voice {
                (
                    false,
                    (band.bottom_y + 1.4 * space).max(note_bottom + space) + stack,
                )
            } else {
                (
                    true,
                    (band.top_y - 1.4 * space).min(note_top - space) - stack,
                )
            };
            // A mark over a tuplet goes over its number too: a fermata on the
            // middle note of a beamed triplet was drawn through the "3".
            let y = if above
                && !articulation_at_notehead(articulation)
                && crate::render::measured_print_active()
            {
                tuplet_number_top_over(
                    voice,
                    part,
                    staff,
                    measure_idx,
                    voice_idx,
                    note_idx,
                    note_x,
                    note_points,
                    stem_tips,
                    band.top_y,
                    space,
                )
                .map_or(y, |top| y.min(top - 0.8 * space - stack))
            } else {
                y
            };
            let stem_up = !above;
            collected
                .annotations
                .push(SemanticAnnotation::Articulation {
                    articulation,
                    x,
                    direction: if above { -1.0 } else { 1.0 },
                });
            collected.owner.push(
                        {
                            let mut value = GlyphPlacement::default();
                            value.resource_key = format!(
                                "articulation:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}:{articulation_idx}"
                            );
                            value.metrics = crate::render::articulation_metrics(articulation, above, space);
                            value.x_mm = x;
                            value.y_mm = y;
                            // A mark at the notehead keeps its place over the note: a
                            // fingering, chord symbol or dynamic above moves clear of it,
                            // so text never comes between a staccato and its note.
                            value.priority = if articulation_at_notehead(articulation) {
                                NOTEHEAD_ARTICULATION_PRIORITY
                            } else {
                                1
                            };
                            value
                        },
                        GlyphCollisionClass::Annotation,
                        if !stem_up {
                            GlyphCollisionDirection::Up
                        } else {
                            GlyphCollisionDirection::Down
                        },
                    );
        }
    }

    pub(super) fn push_timed_dynamics(&self, collected: &mut Collected<'a>, band: StaffBand) {
        let &BarAnnotations {
            measure,
            part,
            staff,
            measure_idx,
            note_points,
            space,
            has_lyrics,
            end_anchor,
            ..
        } = self;
        for (index, direction) in measure.timed_dynamics.iter().enumerate() {
            let Some(x) = crate::render::measure_text_beat_x(
                measure,
                part,
                staff,
                measure_idx,
                direction.position_beats,
                note_points,
                Some(end_anchor),
            ) else {
                continue;
            };
            let above = direction.above.unwrap_or(has_lyrics);
            let text = if direction.components.is_empty() {
                direction.dynamic.to_musicxml_str().to_owned()
            } else {
                direction
                    .components
                    .iter()
                    .map(|component| match component {
                        acorde_core::DynamicDirectionComponent::Dynamic(dynamic) => {
                            dynamic.to_musicxml_str().to_owned()
                        }
                        acorde_core::DynamicDirectionComponent::Text(text)
                        | acorde_core::DynamicDirectionComponent::Written(text) => text.clone(),
                        _ => String::new(),
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
                    // A dynamic direction is one line: authored line breaks and
                    // indentation inside its words read as spaces.
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let y = if above {
                band.top_y - 2.0 * space
            } else {
                band.bottom_y + 2.6 * space
            };
            let width = crate::render::annotation_text_width_u(&text) * space + 0.6 * space;
            // A combined direction reads from its first mark at the written beat.
            // Simple dynamic glyphs remain centered on that beat.
            let x = if direction.components.is_empty() {
                x
            } else {
                x + width / 2.0
            };
            collected.annotations.push(SemanticAnnotation::Text {
                class: "acorde-dynamic",
                text,
                x,
                italic: true,
            });
            collected.owner.push(
                {
                    let mut value = GlyphPlacement::default();
                    value.resource_key =
                        format!("timed-dynamic:{part}:{staff}:{measure_idx}:{index}");
                    value.metrics = {
                        let mut value = GlyphMetrics::default();
                        value.advance_mm = 0.0;
                        value.left_mm = -width / 2.0;
                        value.top_mm = -crate::render::annotation_font_size_u() * space;
                        value.width_mm = width;
                        value.height_mm = 1.25 * crate::render::annotation_font_size_u() * space;
                        value
                    };
                    value.x_mm = x;
                    value.y_mm = y;
                    value.priority = if self.dynamic_yields_to_lyrics("acorde-dynamic", above) {
                        0
                    } else {
                        1
                    };
                    value
                },
                GlyphCollisionClass::Annotation,
                if above {
                    GlyphCollisionDirection::Up
                } else {
                    GlyphCollisionDirection::Down
                },
            );
        }
    }
}

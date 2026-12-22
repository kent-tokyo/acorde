use super::*;

// Pick the nearest horizontal gap in the measure, without walking through another
// obstacle after a shift. Return None when this lane has no room.
pub(crate) fn nearest_text_gap(
    x: f32,
    min: f32,
    max: f32,
    mut blocked: Vec<(f32, f32)>,
) -> Option<f32> {
    if min > max {
        return None;
    }
    blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for (left, right) in blocked {
        if let Some(last) = merged.last_mut()
            && left <= last.1
        {
            last.1 = last.1.max(right);
        } else {
            merged.push((left, right));
        }
    }
    let initial = x.clamp(min, max);
    if let Some(&(left, right)) = merged
        .iter()
        .find(|&&(left, right)| initial > left && initial < right)
    {
        let before = (left >= min).then_some(left);
        let after = (right <= max).then_some(right);
        match (before, after) {
            (Some(a), Some(b)) => Some(if initial - a <= b - initial { a } else { b }),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    } else {
        Some(initial)
    }
}

/// Restrict vertical recovery to a score whose complete visible obstacles are known here.
/// More complex notation and print layouts keep the established conservative fallback.
pub(super) fn simple_above_text_escape(score: &Score, measure: &Measure) -> bool {
    if !score.spanners.is_empty()
        || !score.texts.is_empty()
        || !measure.harp_pedal_diagrams.is_empty()
        || !measure.accordion_registrations.is_empty()
        || !measure.bellows_marks.is_empty()
        || !measure.timed_pedals.is_empty()
        || !measure.mid_clefs.is_empty()
        || measure.measure_repeat.is_some()
        || measure.tempo_ramp_to.is_some()
        || measure.metronome_mark.is_some()
        || measure.texts.iter().any(|text| text.metronome.is_some())
        || measure.volta.is_some()
    {
        return false;
    }
    let entries = measure_text_entries(measure);
    if entries.len() != 1
        || !entries[0]
            .text
            .bytes()
            .all(|b| b == b' ' || b.is_ascii_graphic())
        || entries[0].style != TextStyle::Expression
        || entries[0]
            .placement
            .as_deref()
            .is_some_and(|v| !v.eq_ignore_ascii_case("above"))
    {
        return false;
    }
    measure.voices.iter().flatten().all(|n| {
        !n.is_rest
            && !n.is_unpitched
            && !n.hidden
            && !n.is_grace
            && !n.is_cue
            && !n.grace_slash
            && n.duration == Duration::Quarter
            && n.dot_count == 0
            && n.pitches.len() == 1
            && n.pitches[0].alter == 0
            && n.pitches[0].microtone_cents == 0
            && n.pitch_accidentals.is_empty()
            && n.pitch_parentheses.is_empty()
            && n.beam == acorde_core::BeamState::None
            && n.cross_staff.is_none()
            && n.offset_x.unwrap_or(0.0) == 0.0
            && n.relative_x.unwrap_or(0.0) == 0.0
            && n.offset_y.unwrap_or(0.0) == 0.0
            && n.relative_y.unwrap_or(0.0) == 0.0
            && n.articulations.is_empty()
            && n.dynamic.is_none()
            && n.chord_symbol.is_none()
            && n.lyric.is_none()
            && n.additional_lyrics.is_empty()
            && n.tuplet.is_none()
            && n.tuplet_boundary.is_none()
            && !n.tie_start
            && !n.tie_end
            && n.pitch_tie_starts.is_empty()
            && n.pitch_tie_ends.is_empty()
            && !n.slur_start
            && !n.slur_end
            && n.hairpin_start.is_none()
            && !n.hairpin_end
            && !n.pedal_start
            && !n.pedal_end
            && n.ottava_start.is_none()
            && !n.ottava_end
            && !n.glissando_start
            && !n.glissando_end
            && !n.trill_line_start
            && !n.trill_line_end
            && n.arpeggiate.is_none()
            && n.tremolo_pair.is_none()
            && n.technique_text.is_none()
            && n.fingering.is_none()
            && n.fingerings.is_empty()
            && n.pitch_fingerings.is_empty()
            && n.string_number.is_none()
            && n.guitar_technique.is_none()
            && n.guitar_bend_alter_cents.is_none()
            && n.guitar_bend_curve.is_empty()
    })
}

/// Render measure-level publication and navigation text after note content has been placed.
///
/// Text stacking is separate from note and beam rendering so collision policies can evolve
/// without changing the event-coordinate pipeline.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_measure_text(
    body: &mut String,
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    measure_beats: f64,
    content_x0: f32,
    x: f32,
    bottom_y: f32,
    width: f32,
    space: f32,
    interactive: bool,
    text_scale: f32,
    note_points: &NotePointMap,
    resolved_annotations: &[acorde_layout::GlyphPlacement],
    neighbor_heads: &[(f32, f32)],
    above_escape: Option<(f32, f32)>,
    slurs: &[SlurCurve],
    expression_below: bool,
) -> Result<bool, RenderError> {
    let mut text_clear = true;
    let mut above_texts = 0usize;
    let mut below_texts = 0usize;
    let entries = measure_text_entries(measure);
    let tempo_owner = tempo_owner_index(measure, &entries);
    let timed_pedal_start = entries
        .len()
        .saturating_sub(pedal_sign_entries(measure).len());
    let mut text_lanes = Vec::with_capacity(entries.len());
    let mut placements = resolved_annotations.to_vec();
    // Words from earlier bars of this row that run on over this one.
    placements.extend(
        measured_print_active()
            .then(|| {
                ROW_RUN_ON_TEXTS.with(|cell| {
                    cell.borrow()
                        .iter()
                        .filter(|(other, _)| *other != measure_idx)
                        .map(|(_, placement)| placement.clone())
                        .collect::<Vec<_>>()
                })
            })
            .into_iter()
            .flatten(),
    );
    let annotation_count = placements.len();
    let mut classes = vec![acorde_layout::GlyphCollisionClass::Critical; annotation_count];
    let mut directions = vec![acorde_layout::GlyphCollisionDirection::Fixed; annotation_count];
    for placement in &mut placements {
        placement.priority = u8::MAX;
    }
    placements.reserve(entries.len());
    classes.reserve(entries.len());
    directions.reserve(entries.len());
    for (text_index, styled) in entries.iter().enumerate() {
        // Older score data may have repeated words without beat positions. Spread those on
        // print pages; positioned words use their authored beat against the final note spacing.
        let same_unpositioned = |other: &StyledText| {
            styled.style == other.style
                && styled.text == other.text
                && styled.placement == other.placement
                && styled.position_beats.is_none()
                && other.position_beats.is_none()
                && styled.offset_x.is_none()
                && styled.relative_x.is_none()
                && other.offset_x.is_none()
                && other.relative_x.is_none()
        };
        let print_group = text_scale > 1.0 && styled.style == TextStyle::Expression;
        let previous_same = print_group
            .then(|| {
                entries[..text_index].iter().position(|other| {
                    same_unpositioned(other)
                        || ((styled.position_beats.is_some() || other.position_beats.is_some())
                            && styled.style == other.style
                            && styled.text == other.text
                            && styled.placement == other.placement)
                })
            })
            .flatten();
        let placement_below = measure_text_below(styled, expression_below);
        let previous_pedal = (text_index >= timed_pedal_start)
            .then(|| {
                (timed_pedal_start..text_index)
                    .find(|&index| entries[index].placement == styled.placement)
            })
            .flatten();
        let previous_figure = (styled.style == TextStyle::FiguredBass)
            .then(|| {
                entries[..text_index]
                    .iter()
                    .position(|other| other.style == TextStyle::FiguredBass)
            })
            .flatten();
        // Accordion signs on one side of the staff read along one line.
        let previous_sign = is_accordion_sign(&styled.text)
            .then(|| {
                entries[..text_index].iter().position(|other| {
                    other.placement == styled.placement && is_accordion_sign(&other.text)
                })
            })
            .flatten();
        let stack_index = if let Some(previous) = previous_pedal
            .or(previous_same)
            .or(previous_figure)
            .or(previous_sign)
        {
            text_lanes[previous]
        } else if placement_below {
            let lane = below_texts;
            below_texts += 1;
            lane
        } else {
            let lane = above_texts;
            above_texts += 1;
            lane
        };
        text_lanes.push(stack_index);
        let default_y = if placement_below {
            bottom_y + (2.8 + stack_index as f32 * 0.95 * text_scale) * space
        } else {
            bottom_y - (6.2 + stack_index as f32 * 0.95 * text_scale) * space
        };
        let offset_y = measure_text_offset_y_tenths(styled);
        let offset_x = styled.offset_x.unwrap_or(0.0) + styled.relative_x.unwrap_or(0.0);
        let tempo_mark = text_metronome_mark(measure, styled, tempo_owner == Some(text_index));
        let prefix = tempo_mark.map_or(styled.text.as_str(), |mark| {
            mark.written
                .as_ref()
                .map_or(styled.text.as_str(), |w| w.before.as_str())
        });
        let base_text_width = print_text_advance(prefix, 0.78 * space * text_scale);
        let text_width = base_text_width
            + tempo_mark.map_or(0.0, |mark| {
                metronome_mark_width(
                    mark,
                    metronome_range_end(measure, mark),
                    0.78 * space * text_scale,
                ) + 0.4 * 0.78 * space * text_scale
            });
        // The grand-staff lane for below-staff words is constrained by both staves.
        // Keep its established clearance placement until beat anchoring can fit that lane.
        let is_timed_pedal = text_index >= timed_pedal_start;
        let end_anchor =
            (is_timed_pedal && measure_beats > 0.0).then_some((measure_beats, x + width - space));
        let beat_x = (is_timed_pedal
            || is_accordion_sign(&styled.text)
            || styled.style == TextStyle::FiguredBass
            || (!placement_below && text_scale > 1.0)
            || measured_print_active())
        .then_some(styled.position_beats)
        .flatten()
        .and_then(|beats| {
            measure_text_beat_x(
                measure,
                part,
                staff,
                measure_idx,
                beats,
                note_points,
                end_anchor,
            )
        });
        let mut text_x = beat_x.unwrap_or(content_x0) + (offset_x as f32 / 10.0) * space;
        if beat_x.is_some() && text_scale > 1.0 {
            text_x = text_x.clamp(
                content_x0,
                (x + width - text_width - 0.5 * space).max(content_x0),
            );
        }
        let row_end_x = ROW_TEXT_END_X.with(std::cell::Cell::get);
        if measured_print_active() && text_x + text_width > row_end_x - 0.5 * space {
            text_x = row_end_x - 0.5 * space - text_width;
        }
        if print_group && styled.position_beats.is_none() {
            let group_size = entries
                .iter()
                .filter(|other| same_unpositioned(other))
                .count();
            if group_size > 1 {
                let ordinal = entries[..text_index]
                    .iter()
                    .filter(|other| same_unpositioned(other))
                    .count();
                let available = (x + width - text_x - text_width - 0.5 * space).max(0.0);
                text_x += ordinal as f32 * available / (group_size + 2) as f32;
            }
        }
        let collision_y = measure_text_collision_y(&MeasureTextCollisionContext {
            measure,
            part,
            staff,
            measure_idx,
            note_points,
            default_y,
            space,
            below: placement_below,
        });
        let mut y = collision_y + (offset_y as f32 / 10.0) * space;
        if text_scale > 1.0 {
            // Source-engraver default-y is only a hint after print reflow. Do
            // not let it pull enlarged text into the staff or note lane.
            y = if placement_below {
                y.max(collision_y)
            } else {
                // Measured print clears this lane against the final ink, so
                // the word starts on the default lane over the staff instead
                // of a fixed lane above a dynamic it may never meet.
                let floor = if measured_print_active() { 6.2 } else { 8.0 };
                y.min(bottom_y - floor * space)
            };
        }
        if placement_below && text_scale > 1.0 {
            let mut note_heads = Vec::new();
            for (voice_index, voice) in measure.voices.iter().enumerate() {
                for (note_index, note) in voice.iter().enumerate() {
                    if note.is_rest || (measured_print_active() && note.cross_staff.is_some()) {
                        continue;
                    }
                    let Some(&(note_x, note_y, stem_up, _)) =
                        note_points.get(&(part, staff, measure_idx, voice_index, note_index))
                    else {
                        continue;
                    };
                    // A down-stem chord anchors its highest head; text below
                    // the staff must clear its lowest head as well.
                    let lowest_head_y = if stem_up {
                        note_y
                    } else {
                        let lowest = note
                            .pitches
                            .iter()
                            .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, 0))
                            .min()
                            .unwrap_or(0);
                        let highest = note
                            .pitches
                            .iter()
                            .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, 0))
                            .max()
                            .unwrap_or(lowest);
                        note_y + ((highest - lowest) as f32 * 0.5) * space
                    };
                    note_heads.push((note_x, lowest_head_y));
                    if note_x + 0.5 * space >= text_x && note_x - 0.5 * space <= text_x + text_width
                    {
                        y = y.max(lowest_head_y + (0.5 + 0.78 * text_scale) * space + 1.0);
                    }
                }
            }
            // Moving below-staff text farther down may collide with the next
            // staff. When it still touches a chord, move it right within the
            // measure. Sort the anchors to keep this pass deterministic.
            note_heads.sort_unstable_by(|left, right| left.0.total_cmp(&right.0));
            let text_top = y - 0.78 * space * text_scale;
            let text_bottom = y + 0.12 * space * text_scale;
            let right_limit = x + width - text_width - 0.5 * space;
            let original_text_x = text_x;
            for (note_x, note_y) in note_heads {
                let note_clearance = 0.85 * space + 2.0;
                if note_y + note_clearance > text_top
                    && note_y - note_clearance < text_bottom
                    && note_x + note_clearance > text_x
                    && note_x - note_clearance < text_x + text_width
                {
                    let shifted_x = note_x + 1.5 * space;
                    if shifted_x - original_text_x > 3.0 * space {
                        // Keep the authored measure anchor rather than sending
                        // a long direction to the far side of the bar.
                        text_x = original_text_x;
                        break;
                    }
                    if shifted_x <= right_limit {
                        text_x = text_x.max(shifted_x);
                    }
                }
            }
        }
        // The signs of one pedal line keep their written order: a sign stays
        // after the previous sign's ink and before the next sign's beat.
        let pedal_bounds = if is_timed_pedal {
            let same_lane = |index: &usize| entries[*index].placement == styled.placement;
            let after = (timed_pedal_start..text_index)
                .rev()
                .find(same_lane)
                .map(|index| {
                    let placed = &placements[annotation_count + index];
                    placed.x_mm + placed.metrics.width_mm + 0.5 * space
                })
                .unwrap_or(f32::NEG_INFINITY);
            let before = (text_index + 1..entries.len())
                .find(same_lane)
                .and_then(|index| entries[index].position_beats)
                .and_then(|beats| {
                    measure_text_beat_x(
                        measure,
                        part,
                        staff,
                        measure_idx,
                        beats,
                        note_points,
                        end_anchor,
                    )
                })
                .map_or(f32::INFINITY, |next| next - text_width - 0.5 * space);
            (after, before)
        } else {
            (f32::NEG_INFINITY, f32::INFINITY)
        };
        if pedal_bounds.0 <= pedal_bounds.1 {
            text_x = text_x.clamp(pedal_bounds.0, pedal_bounds.1);
        }
        {
            let text_top = y - 0.78 * space * text_scale;
            let text_bottom = y + 0.12 * space * text_scale;
            let clearance = 0.85 * space + 2.0;
            let mut blocked: Vec<_> = neighbor_heads
                .iter()
                .filter_map(|&(head_x, head_y)| {
                    (head_y + clearance > text_top && head_y - clearance < text_bottom)
                        .then_some((head_x - clearance - text_width, head_x + clearance))
                })
                .collect();
            for obstacle in resolved_annotations {
                let top = obstacle.y_mm + obstacle.metrics.top_mm;
                let bottom = top + obstacle.metrics.height_mm;
                if bottom > text_top && top < text_bottom {
                    let left = obstacle.x_mm + obstacle.metrics.left_mm;
                    blocked.push((
                        left - text_width - 1.0,
                        left + obstacle.metrics.width_mm + 1.0,
                    ));
                }
            }
            if blocked
                .iter()
                .any(|&(left, right)| text_x > left && text_x < right)
                && let Some(candidate) = nearest_text_gap(
                    text_x,
                    // A pedal sign keeps between its neighbours: moved left past
                    // the release it follows, a press read as coming first (Hensel,
                    // "Nachtwanderer", bar 13: "Ped. Ped. *" for "Ped. * Ped."),
                    // and moved right onto the next sign's beat, a change read as
                    // that note's. Without a lane between them it stays, and the
                    // print pass clears the ink below.
                    if is_timed_pedal {
                        pedal_bounds.0.max(x + 0.5 * space)
                    } else {
                        x + 0.5 * space
                    },
                    if is_timed_pedal {
                        pedal_bounds.1.min(x + width - text_width - 0.5 * space)
                    } else {
                        x + width - text_width - 0.5 * space
                    },
                    blocked,
                )
            {
                text_x = candidate;
            }
        }
        // A slur on the text's side of the staff bows toward it: move the text past the curve.
        for curve in slurs.iter().filter(|curve| curve.3 != placement_below) {
            let Some((curve_top, curve_bottom)) = slur_y_range(curve, text_x, text_x + text_width)
            else {
                continue;
            };
            let text_top = y - 0.78 * space * text_scale;
            let text_bottom = y + 0.12 * space * text_scale;
            if text_bottom + 0.3 * space > curve_top && text_top - 0.3 * space < curve_bottom {
                y = if placement_below {
                    curve_bottom + (0.78 * text_scale + 0.4) * space
                } else {
                    curve_top - (0.12 * text_scale + 0.4) * space
                };
            }
        }
        // Words below a sung staff never sit in the lyric lines, even in a gap
        // between syllables: they read as part of the text. Set them under the
        // last line instead.
        if measured_print_active() && placement_below {
            let lyric_band = resolved_annotations
                .iter()
                .filter(|placement| placement.resource_key.starts_with("lyric:"))
                .map(|placement| {
                    let top = placement.y_mm + placement.metrics.top_mm;
                    (top, top + placement.metrics.height_mm)
                })
                .reduce(|(top, bottom), (other_top, other_bottom)| {
                    (top.min(other_top), bottom.max(other_bottom))
                });
            if let Some((band_top, band_bottom)) = lyric_band {
                let text_top = y - 0.78 * space * text_scale;
                let text_bottom = y + 0.12 * space * text_scale;
                if text_bottom > band_top && text_top < band_bottom {
                    y = band_bottom + (0.78 * text_scale + 0.3) * space;
                }
            }
        }
        let class = match styled.style {
            acorde_core::TextStyle::RehearsalMark => acorde_layout::GlyphCollisionClass::Critical,
            acorde_core::TextStyle::FiguredBass => acorde_layout::GlyphCollisionClass::Spacing,
            _ => acorde_layout::GlyphCollisionClass::Annotation,
        };
        let priority = match styled.style {
            acorde_core::TextStyle::RehearsalMark => 2,
            acorde_core::TextStyle::ChordSymbol => 1,
            _ => 0,
        };
        placements.push({
            let mut value = acorde_layout::GlyphPlacement::default();
            value.resource_key = format!("measure-text:{part}:{staff}:{measure_idx}:{text_index}");
            value.metrics = {
                let mut value = acorde_layout::GlyphMetrics::default();
                value.advance_mm = 0.0;
                value.left_mm = 0.0;
                value.top_mm = -0.78 * space * text_scale;
                value.width_mm = text_width;
                value.height_mm = 0.9 * space * text_scale;
                value
            };
            value.x_mm = text_x;
            value.y_mm = y;
            value.priority = priority;
            value
        });
        classes.push(class);
        directions.push(if placement_below {
            acorde_layout::GlyphCollisionDirection::Down
        } else {
            acorde_layout::GlyphCollisionDirection::Up
        });
    }
    acorde_layout::resolve_glyph_collisions_constrained(
        &mut placements,
        &classes,
        &directions,
        crate::SVG_ANNOTATION_COLLISION_GAP_PX,
    )
    .map_err(|_| RenderError::InvalidMeasureTextOffset { field: "collision" })?;

    // Lane resolution can move text vertically into a notehead. Re-evaluate the
    // whole final lane against noteheads and other placed annotations.
    for index in annotation_count..placements.len() {
        let text = &placements[index];
        let top = text.y_mm + text.metrics.top_mm;
        let bottom = top + text.metrics.height_mm;
        let text_width = text.metrics.width_mm;
        let clearance = 0.85 * space + 2.0;
        let mut blocked: Vec<_> = neighbor_heads
            .iter()
            .filter_map(|&(head_x, head_y)| {
                (head_y + clearance > top && head_y - clearance < bottom)
                    .then_some((head_x - clearance - text_width, head_x + clearance))
            })
            .collect();
        for (other_index, other) in placements.iter().enumerate() {
            if index == other_index {
                continue;
            }
            let other_top = other.y_mm + other.metrics.top_mm;
            if other_top + other.metrics.height_mm > top && other_top < bottom {
                let left = other.x_mm + other.metrics.left_mm;
                blocked.push((left - text_width - 1.0, left + other.metrics.width_mm + 1.0));
            }
        }
        if blocked
            .iter()
            .any(|&(left, right)| text.x_mm > left && text.x_mm < right)
        {
            if let Some(candidate) = nearest_text_gap(
                text.x_mm,
                x + 0.5 * space,
                x + width - text_width - 0.5 * space,
                blocked,
            ) {
                placements[index].x_mm = candidate;
            } else if let Some((safe_bottom, canvas_width)) = above_escape {
                let candidate_y = safe_bottom - text.metrics.top_mm - text.metrics.height_mm;
                let top = candidate_y + text.metrics.top_mm;
                // The ordinary collision estimate is an average glyph width. At the canvas edge,
                // budget a full staff space per ASCII character to allow for wider serif glyphs.
                let conservative_width =
                    (entries[index - annotation_count].text.len() as f32 * space * text_scale)
                        .max(text.metrics.width_mm);
                if top >= 0.0
                    && candidate_y <= text.y_mm
                    && text.x_mm >= x + 0.3 * space
                    && text.x_mm + conservative_width <= canvas_width
                {
                    placements[index].y_mm = candidate_y;
                } else {
                    text_clear = false;
                }
            } else {
                text_clear = false;
            }
        }
    }

    if measured_print_active() {
        ROW_RUN_ON_TEXTS.with(|cell| {
            cell.borrow_mut().extend(
                placements[annotation_count..]
                    .iter()
                    .filter(|placement| placement.x_mm + placement.metrics.width_mm > x + width)
                    .map(|placement| (measure_idx, placement.clone())),
            );
        });
    }
    let mut used_figured_groups: Vec<Vec<usize>> =
        vec![Vec::new(); measure.figured_bass_groups.len()];
    for ((text_index, styled), placement) in entries
        .into_iter()
        .enumerate()
        .zip(placements.into_iter().skip(annotation_count))
    {
        let text_x = placement.x_mm;
        let y = placement.y_mm;
        let class = measure_text_class(styled.style);
        let italic = matches!(
            styled.style,
            acorde_core::TextStyle::Expression | acorde_core::TextStyle::Technique
        );
        let attributes = if interactive {
            format!(
                " data-acorde-kind=\"measure-text\" data-part=\"{part}\" data-staff=\"{staff}\" data-measure=\"{measure_idx}\" data-text-index=\"{text_index}\""
            )
        } else {
            String::new()
        };
        let style = if italic { " font-style=\"italic\"" } else { "" };
        let mark = text_metronome_mark(measure, &styled, tempo_owner == Some(text_index));
        let sign = is_navigation_sign(&styled.text) || is_accordion_sign(&styled.text);
        let displayed = if sign {
            ""
        } else {
            mark.and_then(|m| m.written.as_ref())
                .map_or(styled.text.as_str(), |w| w.before.as_str())
        };
        // MusicXML rehearsal marks default to a square; an explicit "none"
        // suppresses it. Keep the absent value absent in the score model.
        let shape = styled
            .enclosure
            .as_deref()
            .or_else(|| (styled.style == TextStyle::RehearsalMark).then_some("square"));
        let enclosure = if let Some(shape @ ("rectangle" | "square")) = shape {
            if !measured_print_active() {
                let size = 0.78 * space * text_scale;
                let mut width = print_text_advance(displayed, size) + 0.4 * size;
                let mut height = 1.3 * size;
                let mut left = text_x - 0.2 * size;
                let mut top = y - size;
                if shape == "square" {
                    let side = width.max(height);
                    left -= (side - width) / 2.0;
                    top -= (side - height) / 2.0;
                    width = side;
                    height = side;
                }
                let _ = write!(
                    body,
                    r#"<rect class="acorde-text-enclosure" x="{}" y="{}" width="{}" height="{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                    f(left),
                    f(top),
                    f(width),
                    f(height),
                    f(0.04 * size)
                );
            }
            format!(" data-acorde-enclosure=\"{shape}\"")
        } else {
            String::new()
        };
        let _ = write!(
            body,
            r#"<text class="{class}" x="{x}" y="{y}" text-anchor="start" font-family="serif" font-size="{size}"{style}{attributes}{enclosure}>{text}</text>"#,
            class = class,
            x = f(text_x),
            y = f(y),
            size = f(0.78 * space * text_scale),
            style = style,
            attributes = attributes,
            text = escape_xml(displayed),
        );
        if sign {
            if is_accordion_sign(&styled.text) {
                render_accordion_sign(body, &styled.text, text_x, y, 0.78 * space * text_scale);
            } else {
                render_navigation_sign(body, &styled.text, text_x, y, 0.78 * space * text_scale);
            }
        }
        if let Some(mark) = mark {
            let size = 0.78 * space * text_scale;
            let text_width = print_text_advance(displayed, size);
            let mark_x = text_x
                + text_width
                + if displayed.is_empty() {
                    0.0
                } else {
                    0.4 * size
                };
            render_metronome_mark(body, measure, mark, mark_x, y, size);
        }
        // Each figure of a group is its own entry; find the unused figure it shows.
        let matching_figure = (styled.style == TextStyle::FiguredBass)
            .then(|| {
                measure
                    .figured_bass_groups
                    .iter()
                    .enumerate()
                    .filter(|(_, group)| {
                        (group.position_beats - styled.position_beats.unwrap_or(0.0)).abs() < 1e-7
                    })
                    .find_map(|(group_index, group)| {
                        group
                            .figures
                            .iter()
                            .enumerate()
                            .find_map(|(figure_index, figure)| {
                                (!used_figured_groups[group_index].contains(&figure_index)
                                    && figured_bass_figures_display_text(std::slice::from_ref(
                                        figure,
                                    ))
                                    .as_deref()
                                        == Some(styled.text.as_str()))
                                .then_some((group_index, figure_index))
                            })
                    })
            })
            .flatten()
            .map(|(group_index, figure_index)| {
                used_figured_groups[group_index].push(figure_index);
                let group = &measure.figured_bass_groups[group_index];
                (group, &group.figures[figure_index])
            });
        let matching_figured_group = matching_figure.map(|(group, _)| group);
        let figured_extends = matching_figure.map_or_else(
            || {
                measure.figured_bass_groups.is_empty()
                    && measure.figured_bass.iter().any(|figure| {
                        figure.extender
                            && figured_bass_figures_display_text(std::slice::from_ref(figure))
                                .as_deref()
                                == Some(styled.text.as_str())
                    })
            },
            |(_, figure)| figure.extender,
        );
        if styled.style == acorde_core::TextStyle::FiguredBass && figured_extends {
            let line_start = text_x
                + styled.text.chars().count() as f32 * 0.42 * space * text_scale
                + 0.25 * space;
            let line_end = matching_figured_group
                .and_then(|group| {
                    group
                        .duration_beats
                        .map(|duration| group.position_beats + duration)
                })
                .and_then(|beat| {
                    measure_text_beat_x(
                        measure,
                        part,
                        staff,
                        measure_idx,
                        beat,
                        note_points,
                        (measure_beats > 0.0).then_some((measure_beats, x + width - space)),
                    )
                })
                .unwrap_or(x + width - MEASURE_PAD_U * space)
                .max(line_start);
            let _ = write!(
                body,
                r#"<line class="acorde-figured-bass-extender" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                f(line_start),
                f(y - 0.18 * space * text_scale),
                f(line_end),
                f(y - 0.18 * space * text_scale),
                f(0.06 * space)
            );
        }
    }
    if measure.tempo_text.is_none()
        && let Some(mark) = &measure.metronome_mark
    {
        let size = 0.78 * space * text_scale;
        let y = bottom_y - 8.0 * space;
        let before = mark.written.as_ref().map_or("", |w| w.before.as_str());
        let _ = write!(
            body,
            r#"<text class="acorde-measure-text" x="{}" y="{}" font-family="serif" font-size="{}">{}</text>"#,
            f(content_x0),
            f(y),
            f(size),
            escape_xml(before)
        );
        let mark_x = content_x0
            + print_text_advance(before, size)
            + if before.is_empty() { 0.0 } else { 0.4 * size };
        render_metronome_mark(body, measure, mark, mark_x, y, size);
    }
    Ok(text_clear)
}

/// The metronome mark printed with a measure text: its own, or the bar's first mark when
/// the text is the bar's tempo words.
pub(super) fn text_metronome_mark<'a>(
    measure: &'a Measure,
    styled: &'a StyledText,
    tempo_owner: bool,
) -> Option<&'a acorde_core::MetronomeMark> {
    styled.metronome.as_ref().or_else(|| {
        (tempo_owner
            && styled.style == TextStyle::Generic
            && measure.tempo_text.as_deref() == Some(styled.text.as_str()))
        .then_some(measure.metronome_mark.as_ref())
        .flatten()
    })
}

/// The entry that prints the bar's first metronome mark with its tempo words: the first
/// one. A source that repeats its tempo words (PDMX Debussy, v104) prints the mark once.
pub(super) fn tempo_owner_index(measure: &Measure, entries: &[StyledText]) -> Option<usize> {
    entries.iter().position(|text| {
        text.style == TextStyle::Generic
            && text.metronome.is_none()
            && measure.tempo_text.as_deref() == Some(text.text.as_str())
    })
}

pub(super) fn print_text_advance(text: &str, size: f32) -> f32 {
    if measured_print_active() {
        (measure_text_width_u(text) - 0.7) * size / 0.78
    } else {
        text.chars().count() as f32 * (0.46 / 0.78) * size
    }
}

/// The bar's last metronome mark when its first is followed by others of the same beat unit.
/// A gradual change written as successive marks prints as one range, first to last.
pub(crate) fn metronome_range_end<'a>(
    measure: &'a Measure,
    mark: &acorde_core::MetronomeMark,
) -> Option<&'a acorde_core::MetronomeMark> {
    if !measure
        .metronome_mark
        .as_ref()
        .is_some_and(|first| std::ptr::eq(first, mark))
    {
        return None;
    }
    let last = measure
        .texts
        .iter()
        .filter_map(|text| text.metronome.as_ref())
        .next_back()?;
    (last.beat_unit == mark.beat_unit && last.beat_unit_dots == mark.beat_unit_dots).then_some(last)
}

/// The printed tempo number and the words written after it. A decimal written as words
/// after a whole number (".7") completes that number.
pub(super) fn metronome_value(mark: &acorde_core::MetronomeMark) -> (String, &str) {
    let mut value = mark
        .written
        .as_ref()
        .map_or_else(|| mark.per_minute.to_string(), |w| w.per_minute.clone());
    let mut after = mark.written.as_ref().map_or("", |w| w.after.as_str());
    let mut chars = after.chars();
    if !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_digit())
        && chars.next() == Some('.')
        && chars.next().is_some_and(|c| c.is_ascii_digit())
    {
        let end = after.find(char::is_whitespace).unwrap_or(after.len());
        value.push_str(&after[..end]);
        after = after[end..].trim_start();
    }
    (value, after)
}

pub(crate) fn metronome_equation(
    mark: &acorde_core::MetronomeMark,
    range_end: Option<&acorde_core::MetronomeMark>,
) -> String {
    let (value, after) = metronome_value(mark);
    let mut equation = if value.is_empty() {
        String::new()
    } else {
        format!("={value}")
    };
    if let Some(end) = range_end {
        let (end_value, _) = metronome_value(end);
        if !value.is_empty() && !end_value.is_empty() && end_value != value {
            equation.push('\u{2013}');
            equation.push_str(&end_value);
        }
    }
    if mark.parentheses {
        equation.push(')');
    }
    if !after.is_empty() {
        if !equation.is_empty() {
            equation.push(' ');
        }
        equation.push_str(after);
    }
    equation
}

pub(super) fn metronome_mark_width(
    mark: &acorde_core::MetronomeMark,
    range_end: Option<&acorde_core::MetronomeMark>,
    size: f32,
) -> f32 {
    (1.12 + 0.25 * f32::from(mark.beat_unit_dots) + if mark.parentheses { 0.3 } else { 0.0 }) * size
        + print_text_advance(&metronome_equation(mark, range_end), size)
}

/// Draws a metronome mark; a bar's first mark spans to its last (see [`metronome_range_end`]).
pub(super) fn render_metronome_mark(
    body: &mut String,
    measure: &Measure,
    mark: &acorde_core::MetronomeMark,
    x: f32,
    y: f32,
    size: f32,
) {
    let range_end = metronome_range_end(measure, mark);
    let _ = write!(
        body,
        r#"<g class="acorde-metronome" data-beat-unit="{}" data-bpm="{}" data-print-left="{}" data-print-right="{}" data-print-top="{}" data-print-bottom="{}">"#,
        mark.beat_unit.to_musicxml_type(),
        mark.per_minute,
        f(x),
        f(x + metronome_mark_width(mark, range_end, size)),
        f(y - 1.12 * size),
        f(y + 0.3 * size)
    );
    render_metronome_mark_ink(body, mark, range_end, x, y, size);
    body.push_str("</g>");
}

pub(super) fn render_metronome_mark_ink(
    body: &mut String,
    mark: &acorde_core::MetronomeMark,
    range_end: Option<&acorde_core::MetronomeMark>,
    x: f32,
    y: f32,
    size: f32,
) {
    let parenthesis_width = if mark.parentheses { 0.3 * size } else { 0.0 };
    if mark.parentheses {
        let _ = write!(
            body,
            r#"<text x="{}" y="{}" font-family="serif" font-size="{}">(</text>"#,
            f(x),
            f(y),
            f(size),
        );
    }
    let head_x = x + parenthesis_width + 0.38 * size;
    let head_y = y - 0.2 * size;
    let open_head = matches!(
        mark.beat_unit,
        acorde_core::Duration::Half | acorde_core::Duration::Whole
    );
    let fill = if open_head { "white" } else { "black" };
    let _ = write!(
        body,
        r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" transform="rotate(-20 {} {})" fill="{}" stroke="black" stroke-width="{}"/>"#,
        f(head_x),
        f(head_y),
        f(0.24 * size),
        f(0.15 * size),
        f(head_x),
        f(head_y),
        fill,
        f(0.07 * size),
    );
    if !matches!(mark.beat_unit, acorde_core::Duration::Whole) {
        let stem_x = head_x + 0.22 * size;
        let stem_top = y - 1.05 * size;
        let _ = write!(
            body,
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
            f(stem_x),
            f(head_y),
            f(stem_x),
            f(stem_top),
            f(0.08 * size),
        );
        if matches!(
            mark.beat_unit,
            acorde_core::Duration::Eighth | acorde_core::Duration::Sixteenth
        ) {
            let _ = write!(
                body,
                r#"<path d="M {} {} Q {} {} {} {}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(stem_x),
                f(stem_top),
                f(stem_x + 0.52 * size),
                f(stem_top + 0.2 * size),
                f(stem_x + 0.34 * size),
                f(stem_top + 0.48 * size),
                f(0.1 * size),
            );
            if matches!(mark.beat_unit, acorde_core::Duration::Sixteenth) {
                let _ = write!(
                    body,
                    r#"<path d="M {} {} Q {} {} {} {}" fill="none" stroke="black" stroke-width="{}"/>"#,
                    f(stem_x),
                    f(stem_top + 0.2 * size),
                    f(stem_x + 0.52 * size),
                    f(stem_top + 0.4 * size),
                    f(stem_x + 0.34 * size),
                    f(stem_top + 0.68 * size),
                    f(0.1 * size),
                );
            }
        }
    }
    for dot in 0..mark.beat_unit_dots {
        let dot_x = x + parenthesis_width + (0.76 + 0.25 * f32::from(dot)) * size;
        let _ = write!(
            body,
            r#"<circle cx="{}" cy="{}" r="{}" fill="black"/>"#,
            f(dot_x),
            f(head_y),
            f(0.055 * size),
        );
    }
    let equation_x = x + parenthesis_width + (1.12 + 0.25 * f32::from(mark.beat_unit_dots)) * size;
    let _ = write!(
        body,
        r#"<text x="{}" y="{}" font-family="serif" font-size="{}">{}</text>"#,
        f(equation_x),
        f(y),
        f(size),
        escape_xml(&metronome_equation(mark, range_end)),
    );
}

/// Anchor a MusicXML direction to the note spacing actually chosen for this row. Interpolating
/// between note onsets keeps the source beat meaningful after print reflow.
pub(crate) fn measure_text_beat_x(
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    beat: f64,
    note_points: &NotePointMap,
    end_anchor: Option<(f64, f32)>,
) -> Option<f32> {
    let mut anchors = Vec::new();
    for (voice_index, voice) in measure.voices.iter().enumerate() {
        let mut cursor = 0.0;
        for (note_index, note) in voice.iter().enumerate() {
            if let Some(&(note_x, _, _, _)) =
                note_points.get(&(part, staff, measure_idx, voice_index, note_index))
            {
                anchors.push((cursor, note_x));
            }
            cursor += note.beats();
        }
    }
    if anchors.is_empty() && measured_print_active() {
        // No note of this staff is drawn in the bar: read the beat on the bar's shared grid.
        anchors = part_beat_grid(part, measure_idx);
    }
    if let Some(anchor) = end_anchor {
        anchors.push(anchor);
    }
    anchors.sort_by(|left, right| left.0.total_cmp(&right.0).then(left.1.total_cmp(&right.1)));
    let first = *anchors.first()?;
    if beat <= first.0 {
        return Some(first.1);
    }
    for pair in anchors.windows(2) {
        let (start_beat, start_x) = pair[0];
        let (end_beat, end_x) = pair[1];
        if beat <= end_beat && end_beat > start_beat {
            let fraction = ((beat - start_beat) / (end_beat - start_beat)) as f32;
            return Some(start_x + fraction * (end_x - start_x));
        }
    }
    anchors.last().map(|anchor| anchor.1)
}

pub(super) struct MeasureTextCollisionContext<'a> {
    pub(super) measure: &'a Measure,
    pub(super) part: usize,
    pub(super) staff: usize,
    pub(super) measure_idx: usize,
    pub(super) note_points: &'a NotePointMap,
    pub(super) default_y: f32,
    pub(super) space: f32,
    pub(super) below: bool,
}

/// Move measure-level text outside note-attached annotation lanes when its default baseline
/// would overlap them. This is deliberately font-independent; a host with exact font metrics
/// may add more clearance during final publication export.
pub(super) fn measure_text_collision_y(context: &MeasureTextCollisionContext<'_>) -> f32 {
    let MeasureTextCollisionContext {
        measure,
        part,
        staff,
        measure_idx,
        note_points,
        default_y,
        space,
        below,
    } = context;
    let mut boundary = if *below {
        f32::NEG_INFINITY
    } else {
        f32::INFINITY
    };
    for (voice_idx, voice) in measure.voices.iter().enumerate() {
        for (note_idx, note) in voice.iter().enumerate() {
            if measured_print_active() && note.cross_staff.is_some() {
                continue;
            }
            let Some(&(_, anchor_y, stem_up, _)) =
                note_points.get(&(*part, *staff, *measure_idx, voice_idx, note_idx))
            else {
                continue;
            };
            let (above_extent, below_extent) = note_annotation_lane_extents(note, stem_up);
            if *below {
                if below_extent > 0.0 {
                    boundary = boundary.max(anchor_y + (below_extent + 0.8) * *space);
                }
            } else if above_extent > 0.0 {
                boundary = boundary.min(anchor_y - (above_extent + 0.8) * *space);
            }
        }
    }
    if *below {
        (*default_y).max(boundary)
    } else {
        (*default_y).min(boundary)
    }
}

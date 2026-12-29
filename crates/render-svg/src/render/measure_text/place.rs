use super::*;

/// Where each entry's stacking lane was assigned so far.
#[derive(Default)]
pub(super) struct TextLanes {
    above: usize,
    below: usize,
    assigned: Vec<usize>,
}

/// The horizontal slot of one entry before the staff's obstacles are avoided.
struct TextSpan<'a> {
    x: f32,
    width: f32,
    timed_pedal: bool,
    end_anchor: Option<(f64, f32)>,
    styled: &'a StyledText,
    below: bool,
}

/// Size of rehearsal marks and tempo marks on screen against the other measure text, near
/// MuseScore's 12 and 14 points on a 5 point space. Printed text is that large already.
pub(super) const SCREEN_MARK_SCALE: f32 = 2.3;

impl TextContext<'_> {
    /// How much larger than the bar's other text an entry is set.
    pub(super) fn emphasis(&self, styled: &StyledText) -> f32 {
        let mark = styled.style == TextStyle::RehearsalMark
            || styled.metronome.is_some()
            || (styled.style == TextStyle::Generic
                && self.measure.tempo_text.as_deref() == Some(styled.text.as_str()));
        if mark && !measured_print_active() {
            SCREEN_MARK_SCALE
        } else {
            1.0
        }
    }

    /// Stack lane of an entry: shared with an earlier entry it continues, else the next free one.
    fn stack_lane(&self, lanes: &mut TextLanes, text_index: usize, below: bool) -> usize {
        let entries = &self.entries;
        let styled = &entries[text_index];
        let timed_pedal_start = self.timed_pedal_start;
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
        let print_group = self.text_scale > 1.0 && styled.style == TextStyle::Expression;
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
            lanes.assigned[previous]
        } else if below {
            let lane = lanes.below;
            lanes.below += 1;
            lane
        } else {
            let lane = lanes.above;
            lanes.above += 1;
            lane
        };
        lanes.assigned.push(stack_index);
        stack_index
    }

    /// Entry `text_index`'s horizontal position and width, from its beat or the bar's start.
    fn text_span<'a>(&'a self, text_index: usize, below: bool) -> TextSpan<'a> {
        let &TextContext {
            measure,
            part,
            staff,
            measure_idx,
            measure_beats,
            content_x0,
            x,
            width,
            space,
            text_scale,
            note_points,
            timed_pedal_start,
            tempo_owner,
            ..
        } = self;
        let entries = &self.entries;
        let styled = &entries[text_index];
        let text_scale = text_scale * self.emphasis(styled);
        let placement_below = below;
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
        let print_group = self.text_scale > 1.0 && styled.style == TextStyle::Expression;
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
            || (!placement_below && self.text_scale > 1.0)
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
        if beat_x.is_some() && self.text_scale > 1.0 {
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
        TextSpan {
            x: text_x,
            width: text_width,
            timed_pedal: is_timed_pedal,
            end_anchor,
            styled,
            below,
        }
    }

    /// Keep text under the staff clear of the noteheads it would cross.
    fn clear_heads_below(&self, mut text_x: f32, mut y: f32, text_width: f32) -> (f32, f32) {
        let &TextContext {
            measure,
            part,
            staff,
            measure_idx,
            x,
            width,
            space,
            text_scale,
            note_points,
            ..
        } = self;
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
                if note_x + 0.5 * space >= text_x && note_x - 0.5 * space <= text_x + text_width {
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
        (text_x, y)
    }

    /// The room a pedal sign has between the sign before it and the next one's beat.
    fn pedal_bounds(
        &self,
        text_index: usize,
        span: &TextSpan<'_>,
        placed: &[acorde_layout::GlyphPlacement],
    ) -> (f32, f32) {
        let &TextContext {
            measure,
            part,
            staff,
            measure_idx,
            space,
            note_points,
            timed_pedal_start,
            ..
        } = self;
        let entries = &self.entries;
        let (styled, text_width, end_anchor) = (span.styled, span.width, span.end_anchor);
        if span.timed_pedal {
            let same_lane = |index: &usize| entries[*index].placement == styled.placement;
            let after = (timed_pedal_start..text_index)
                .rev()
                .find(same_lane)
                .map(|index| {
                    let placed = &placed[index];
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
        }
    }

    /// Move text sideways into the nearest gap among heads and annotations of its lane.
    fn gap_position(
        &self,
        mut text_x: f32,
        y: f32,
        span: &TextSpan<'_>,
        pedal_bounds: (f32, f32),
    ) -> f32 {
        let &TextContext {
            x,
            width,
            space,
            text_scale,
            neighbor_heads,
            resolved_annotations,
            ..
        } = self;
        let text_scale = text_scale * self.emphasis(span.styled);
        let (text_width, is_timed_pedal) = (span.width, span.timed_pedal);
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
        text_x
    }

    /// Move text past a slur bowing toward it, and below the lyric lines of a sung staff.
    fn clear_slurs_and_lyrics(&self, text_x: f32, mut y: f32, span: &TextSpan<'_>) -> f32 {
        let &TextContext {
            space,
            text_scale,
            slurs,
            resolved_annotations,
            ..
        } = self;
        let text_scale = text_scale * self.emphasis(span.styled);
        let (text_width, placement_below) = (span.width, span.below);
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
        y
    }

    /// Place entry `text_index` against the staff's ink; `placed` holds the earlier entries.
    pub(super) fn place(
        &self,
        lanes: &mut TextLanes,
        text_index: usize,
        placed: &[acorde_layout::GlyphPlacement],
    ) -> (
        acorde_layout::GlyphPlacement,
        acorde_layout::GlyphCollisionClass,
        acorde_layout::GlyphCollisionDirection,
    ) {
        let &TextContext {
            measure,
            part,
            staff,
            measure_idx,
            bottom_y,
            space,
            text_scale,
            note_points,
            expression_below,
            ..
        } = self;
        let text_scale = text_scale * self.emphasis(&self.entries[text_index]);
        let styled = &self.entries[text_index];
        let placement_below = measure_text_below(styled, expression_below);
        let stack_index = self.stack_lane(lanes, text_index, placement_below);
        let default_y = if placement_below {
            bottom_y + (2.8 + stack_index as f32 * 0.95 * self.text_scale) * space
        } else {
            bottom_y - (6.2 + stack_index as f32 * 0.95 * self.text_scale) * space
        };
        let offset_y = measure_text_offset_y_tenths(styled);
        let span = self.text_span(text_index, placement_below);
        let (mut text_x, text_width) = (span.x, span.width);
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
        if self.text_scale > 1.0 {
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
        } else if !placement_below
            && styled.style != acorde_core::TextStyle::RehearsalMark
            && self.emphasis(styled) > 1.0
        {
            // Tempo words are enlarged on screen as in print, so the
            // source's default-y must not pull them into the staff either.
            y = y.min(bottom_y - 9.0 * space);
        }
        if placement_below && self.text_scale > 1.0 {
            (text_x, y) = self.clear_heads_below(text_x, y, text_width);
        }
        let pedal_bounds = self.pedal_bounds(text_index, &span, placed);
        if pedal_bounds.0 <= pedal_bounds.1 {
            text_x = text_x.clamp(pedal_bounds.0, pedal_bounds.1);
        }
        text_x = self.gap_position(text_x, y, &span, pedal_bounds);
        y = self.clear_slurs_and_lyrics(text_x, y, &span);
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
        let placement = {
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
        };
        let direction = if placement_below {
            acorde_layout::GlyphCollisionDirection::Down
        } else {
            acorde_layout::GlyphCollisionDirection::Up
        };
        (placement, class, direction)
    }

    /// Re-check the resolved lanes against noteheads; `false` when a text stays on ink.
    pub(super) fn recheck(
        &self,
        placements: &mut [acorde_layout::GlyphPlacement],
        annotation_count: usize,
    ) -> bool {
        let &TextContext {
            x,
            width,
            space,
            text_scale,
            neighbor_heads,
            above_escape,
            ..
        } = self;
        let entries = &self.entries;
        let mut text_clear = true;
        // Lane resolution can move text vertically into a notehead. Re-evaluate the
        // whole final lane against noteheads and other placed annotations.
        for index in annotation_count..placements.len() {
            // Pulling voices apart cannot free the tempo words above the staff, so they do
            // not count against the aligned columns.
            let is_tempo = self.tempo_owner == Some(index - annotation_count);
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
                    let conservative_width = (entries[index - annotation_count].text.len() as f32
                        * space
                        * text_scale
                        * self.emphasis(&entries[index - annotation_count]))
                    .max(text.metrics.width_mm);
                    if top >= 0.0
                        && candidate_y <= text.y_mm
                        && text.x_mm >= x + 0.3 * space
                        && text.x_mm + conservative_width <= canvas_width
                    {
                        placements[index].y_mm = candidate_y;
                    } else {
                        text_clear &= is_tempo;
                    }
                } else {
                    text_clear &= is_tempo;
                }
            }
        }

        text_clear
    }
}

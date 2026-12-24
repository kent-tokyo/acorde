use super::*;

pub(super) fn measured_row_geometry_with(
    score: &Score,
    flagged: &Score,
    mut selected: Score,
    row: &acorde_layout::RowLayout,
) -> Result<MeasuredRowGeometry, RenderError> {
    let Some(&first) = row.measure_indices.first() else {
        return Err(RenderError::EmptyScore);
    };
    for (p, part) in selected.parts.iter_mut().enumerate() {
        for (s, staff) in part.staves.iter_mut().enumerate() {
            let state = effective_state(score, p, s, first)?;
            staff.clef = state.clef;
            let source = &flagged.parts[p].staves[s].measures;
            staff.measures = row
                .measure_indices
                .iter()
                .filter_map(|&m| source.get(m).cloned())
                .collect();
        }
    }
    let all_refs = collect_staff_refs(&selected);
    let hidden = row_hidden_staves(score, &all_refs, &row.measure_indices);
    let lyric_baselines_u = all_refs
        .iter()
        .map(|&(p, s)| {
            let opening = effective_state(score, p, s, first).map_or(0, |state| state.key_fifths);
            staff_lyric_baseline_u(&selected.parts[p].staves[s], opening).0
        })
        .collect::<Vec<_>>();
    // A condensed system measures only the staves it keeps; a dropped staff has no
    // height and no gap of its own.
    for (&(p, s), &drop) in all_refs.iter().zip(&hidden) {
        if drop {
            selected.parts[p].staves[s].presentation.visible = false;
        }
    }
    let logical = acorde_layout::compute_layout(&selected, &acorde_layout::LayoutConfig::default());
    // Final per-staff ink reservations grow only the gap that needs room. A
    // score-wide hairpin maximum would unnecessarily enlarge every other gap.
    let kept_gaps_u = required_lyric_staff_gaps(&selected, 6.0);
    let refs = collect_staff_refs(&selected);
    if refs.is_empty() {
        return Err(RenderError::EmptyScore);
    }
    // The gap after each staff of the full list: a kept staff followed by another
    // kept staff keeps the gap measured between them; every other gap is empty.
    let mut kept = kept_gaps_u.iter().copied();
    let gaps_u: Vec<f32> = (0..hidden.len().saturating_sub(1))
        .map(|index| {
            if hidden[index] || hidden[index + 1..].iter().all(|&drop| drop) {
                0.0
            } else {
                kept.next().unwrap_or(0.0)
            }
        })
        .collect();
    let top_u = content_margins(&selected, &logical, &refs[..1]).0;
    let bottom_u = content_margins(&selected, &logical, &refs[refs.len() - 1..]).1;
    let system_u = refs
        .iter()
        .map(|&(p, s)| staff_height_u(score, p, s))
        .sum::<f32>()
        + gaps_u.iter().sum::<f32>();
    Ok(MeasuredRowGeometry {
        top_u,
        system_u,
        bottom_u,
        minimum_gaps_u: gaps_u.clone(),
        gaps_u,
        lyric_baselines_u,
        hidden,
    })
}

/// `opening_fifths` is the key in force before the staff's first measure.
pub(super) fn staff_lyric_baseline_u(staff: &acorde_core::Staff, opening_fifths: i8) -> (f32, u8) {
    let memo = (opening_fifths, measured_print_active());
    if let Some(Some(found)) =
        staff_facts::with_facts(staff, |facts| facts.lyric_baselines.get(&memo).copied())
    {
        return found;
    }
    let found = scan_lyric_baseline_u(staff, opening_fifths);
    staff_facts::with_facts(staff, |facts| facts.lyric_baselines.insert(memo, found));
    found
}

fn scan_lyric_baseline_u(staff: &acorde_core::Staff, opening_fifths: i8) -> (f32, u8) {
    let mut baseline = 1.8 + print_lyric_ascent_u();
    let mut verses = 0;
    for index in 0..staff.measures.len() {
        for (note, low, high) in measure_note_positions(staff, index) {
            let last = note
                .additional_lyrics
                .iter()
                .filter(|v| !measured_print_active() || v.lyric.placement_above != Some(true))
                .map(|v| v.verse)
                .chain(
                    note.lyric
                        .as_ref()
                        .filter(|lyric| {
                            !measured_print_active() || lyric.placement_above != Some(true)
                        })
                        .map(|_| 1),
                )
                .max()
                .unwrap_or(0);
            verses = verses.max(last);
            let stem_down = !note.stem_up.unwrap_or(4 - low > high - 4);
            let reach = if stem_down {
                3.5
            } else {
                0.5 + lowest_accidental_drop_u(note, staff, index, low, opening_fifths)
            };
            baseline = baseline.max(-(low as f32) * 0.5 + reach + 0.6 + print_lyric_ascent_u());
        }
    }
    (baseline, verses)
}

/// Conservative upper lyric baseline, measured upward from the staff's top line.
pub(super) fn staff_upper_lyric_baseline_u(part: &acorde_core::Part, target: usize) -> f32 {
    // A melisma may start on another staff and reach this staff without
    // another syllable, so reserve a usable lane for every staff in the part.
    let has_above = part.staves.iter().any(|staff| {
        staff
            .measures
            .iter()
            .flat_map(|m| &m.voices)
            .flatten()
            .any(|note| {
                note.lyric
                    .iter()
                    .chain(note.additional_lyrics.iter().map(|v| &v.lyric))
                    .any(|lyric| lyric.placement_above == Some(true))
            })
    });
    if !has_above {
        return 0.0;
    }
    let target_staff = &part.staves[target];
    let mut baseline = 8.0_f32;
    let mut clef = &target_staff.clef;
    for (measure_index, measure) in target_staff.measures.iter().enumerate() {
        if let Some(change) = &measure.clef {
            clef = change;
        }
        for (source, staff) in part.staves.iter().enumerate() {
            let Some(source_measure) = staff.measures.get(measure_index) else {
                continue;
            };
            for voice in &source_measure.voices {
                let mut beat = 0.0;
                for note in voice {
                    let note_clef = measure.clef_at(clef, beat);
                    beat += note.beats();
                    if note
                        .cross_staff
                        .as_ref()
                        .map_or(source, |cross| cross.target_staff)
                        != target
                        || note.is_rest
                        || note.pitches.is_empty()
                    {
                        continue;
                    }
                    let Ok(bottom) = geometry::clef_bottom_line(&note_clef) else {
                        continue;
                    };
                    let high = note
                        .pitches
                        .iter()
                        .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, bottom))
                        .fold(i32::MIN, i32::max);
                    baseline = baseline.max(((high - 8).max(0) as f32) * 0.5 + 3.5 + 3.0);
                }
            }
        }
    }
    baseline
}

/// Reserve inter-staff space for a hairpin and notes on the adjacent staff.
/// The bound is conservative over the span's measures; print and screen use the same gap.
pub(crate) fn required_hairpin_staff_gap(score: &Score, layout: &LayoutResult, base: f32) -> f32 {
    let staff_refs = collect_staff_refs(score);
    let mut required = base;
    for (span_index, span) in layout.spans.iter().enumerate() {
        let acorde_layout::SpanMark::Hairpin { start, end, .. } = span else {
            continue;
        };
        let Some(note) = score
            .parts
            .get(start.part)
            .and_then(|p| p.staves.get(start.staff))
            .and_then(|s| s.measures.get(start.measure))
            .and_then(|m| m.voices.get(start.voice))
            .and_then(|v| v.get(start.note))
        else {
            continue;
        };
        let physical_staff = if measured_print_active() {
            note.cross_staff
                .as_ref()
                .map_or(start.staff, |cross| cross.target_staff)
        } else {
            start.staff
        };
        let above = spans::hairpin_above(score, layout, span_index);
        let Some(index) = staff_refs
            .iter()
            .position(|&address| address == (start.part, physical_staff))
        else {
            continue;
        };
        let neighbor = if above {
            index.checked_sub(1)
        } else {
            index.checked_add(1)
        };
        let Some(&(neighbor_part, neighbor_staff)) = neighbor.and_then(|i| staff_refs.get(i))
        else {
            continue;
        };
        let (upper_part, upper_staff, lower_part, lower_staff) = if above {
            (neighbor_part, neighbor_staff, start.part, physical_staff)
        } else {
            (start.part, physical_staff, neighbor_part, neighbor_staff)
        };
        let upper = &score.parts[upper_part].staves[upper_staff];
        let lower = &score.parts[lower_part].staves[lower_staff];
        let from = start.measure.min(end.measure);
        let to = start.measure.max(end.measure).min(
            upper
                .measures
                .len()
                .max(lower.measures.len())
                .saturating_sub(1),
        );
        if from > to {
            continue;
        }
        let mut upper_edge = 1.2_f32;
        let mut lower_extent: Option<f32> = None;
        for measure_index in from..=to {
            for (staff, upper_side) in [(upper, true), (lower, false)] {
                let Some(measure) = staff.measures.get(measure_index) else {
                    continue;
                };
                let clef = staff.measures[..=measure_index]
                    .iter()
                    .rev()
                    .find_map(|measure| measure.clef.as_ref())
                    .unwrap_or(&staff.clef);
                let active_voices = measure
                    .voices
                    .iter()
                    .filter(|voice| voice.iter().any(|note| !note.is_rest))
                    .count();
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    let mut beat = 0.0;
                    for note in voice {
                        let note_clef = measure.clef_at(clef, beat);
                        beat += note.beats();
                        if note.is_rest || note.pitches.is_empty() {
                            continue;
                        }
                        let Ok(clef_bottom) = geometry::clef_bottom_line(&note_clef) else {
                            continue;
                        };
                        let positions: Vec<i32> = note
                            .pitches
                            .iter()
                            .map(|pitch| {
                                geometry::staff_position(&pitch.step, pitch.octave, clef_bottom)
                            })
                            .collect();
                        let min = *positions.iter().min().unwrap_or(&0) as f32;
                        let max = *positions.iter().max().unwrap_or(&0) as f32;
                        let (_, offset_y) = note_placement_offsets_u(note);
                        let has_stem = !matches!(
                            note.duration,
                            Duration::Whole | Duration::Breve | Duration::Longa
                        );
                        let stem_up = note.stem_up.unwrap_or_else(|| {
                            if active_voices > 1 {
                                voice_index.is_multiple_of(2)
                            } else if note.beam != acorde_core::BeamState::None {
                                !upper_side
                            } else {
                                stem_up_for_chord(&positions).unwrap_or(true)
                            }
                        });
                        let flags: u8 = match note.duration {
                            Duration::ThirtySecond => 3,
                            Duration::SixtyFourth => 4,
                            Duration::HundredTwentyEighth => 5,
                            _ => 0,
                        };
                        let stem_extent = glyphs::DEFAULT_STEM_LEN_U
                            + 0.75 * f32::from(flags.saturating_sub(2))
                            + 0.3;
                        if upper_side {
                            let mut extent = if above {
                                -min * 0.5 + 0.6 + offset_y
                            } else {
                                4.0 - min * 0.5 + offset_y
                            };
                            if has_stem && !stem_up {
                                if !above {
                                    extent += 0.75 * f32::from(flags.saturating_sub(2));
                                }
                                extent = extent.max(
                                    -max * 0.5
                                        + stem_extent
                                        + if above { 0.0 } else { 0.8 }
                                        + offset_y,
                                );
                            }
                            upper_edge = upper_edge.max(extent);
                        } else {
                            let mut extent = if above {
                                (max * 0.5 + 4.0 - offset_y).max(5.2)
                            } else {
                                max * 0.5 + 0.6 - offset_y
                            };
                            if has_stem && stem_up {
                                if above {
                                    extent += 0.75 * f32::from(flags.saturating_sub(2));
                                }
                                extent = extent.max(
                                    min * 0.5 + stem_extent + if above { 0.8 } else { 0.0 }
                                        - offset_y,
                                );
                            }
                            lower_extent = Some(lower_extent.map_or(extent, |v| v.max(extent)));
                        }
                    }
                }
            }
        }
        if let Some(extent) = lower_extent {
            required = required
                .max(upper_edge + 0.9 + extent - staff_height_u(score, lower_part, lower_staff));
        }
    }
    required
}

/// The clearance for each consecutive pair of staves. A lyric under one staff must not
/// enlarge unrelated gaps elsewhere in the system.
pub(crate) fn required_lyric_staff_gaps(score: &Score, base: f32) -> Vec<f32> {
    let staff_refs = collect_staff_refs(score);
    staff_refs
        .windows(2)
        .map(|pair| {
            let mut required = base;
            let upper = &score.parts[pair[0].0].staves[pair[0].1];
            let lower = &score.parts[pair[1].0].staves[pair[1].1];
            if measured_print_active() {
                let (baseline, verses) =
                    staff_lyric_baseline_u(upper, score.settings.key_signature.fifths);
                if verses > 0 {
                    // The lower staff's actual ink is reserved by the final skyline
                    // pass; only the lyric lane itself is a hard floor here.
                    required = required.max(
                        baseline
                            + lyric_verse_spacing_u() * f32::from(verses - 1)
                            + 0.25 * print_lyric_font_size_u()
                            + 0.4,
                    );
                }
                return required;
            }
            for index in 0..upper.measures.len().min(lower.measures.len()) {
                let mut lyric_bottom: Option<f32> = None;
                for (note, low, high) in measure_note_positions(upper, index) {
                    let verse = note
                        .additional_lyrics
                        .iter()
                        .map(|entry| entry.verse)
                        .chain(note.lyric.as_ref().map(|_| 1))
                        .max();
                    let Some(verse) = verse else { continue };
                    let stem_down = !note.stem_up.unwrap_or(4 - low > high - 4);
                    let stem = if measured_print_active() && stem_down {
                        3.5
                    } else {
                        0.5
                    };
                    let baseline =
                        (1.8_f32).max(-(low as f32) * 0.5 + stem + 0.6) + print_lyric_font_size_u();
                    let bottom = baseline
                        + lyric_verse_spacing_u() * f32::from(verse.saturating_sub(1))
                        + 0.25 * print_lyric_font_size_u();
                    lyric_bottom = Some(lyric_bottom.map_or(bottom, |value| value.max(bottom)));
                }
                let Some(lyric_bottom) = lyric_bottom else {
                    continue;
                };
                let lower_top = measure_note_positions(lower, index)
                    .map(|(note, _, high)| {
                        // An accidental can rise above the notehead into the lyric lane.
                        let accidental_clearance = note.pitches.iter().enumerate().any(|(i, p)| {
                            p.alter != 0
                                || note.accidental_display(i)
                                    != acorde_core::AccidentalDisplay::Auto
                        });
                        let stem = if measured_print_active() && note.stem_up.unwrap_or(true) {
                            3.5
                        } else {
                            0.5
                        };
                        high as f32 * 0.5 - 4.0
                            + stem
                            + if accidental_clearance { 0.75 } else { 0.0 }
                    })
                    .fold(0.0_f32, f32::max);
                required = required.max(lyric_bottom + 0.4 + lower_top);
            }
            required
        })
        .collect()
}

/// How far (u) an accidental on a note's lowest pitch hangs below its notehead: a
/// sharp or natural reaches almost a space lower. A low C sharp in Jaëll's "En ramant"
/// (v101 print holdout) touched the first letter of its syllable. A pitch the key
/// signature already alters draws no accidental unless one is written.
pub(super) fn lowest_accidental_drop_u(
    note: &Note,
    staff: &acorde_core::Staff,
    index: usize,
    low: i32,
    opening_fifths: i8,
) -> f32 {
    let key = staff_facts::key_written_by(staff, index)
        .cloned()
        .unwrap_or(acorde_core::KeySignature {
            fifths: opening_fifths,
            mode: "major".into(),
        });
    let clef = staff_facts::clef_written_by(staff, index);
    let Ok(clef_bottom) = geometry::clef_bottom_line(clef) else {
        return 0.0;
    };
    let altered = note.pitches.iter().enumerate().any(|(i, pitch)| {
        geometry::staff_position(&pitch.step, pitch.octave, clef_bottom) == low
            && (pitch.alter != key.alter_for_step(&pitch.step)
                || note.accidental_display(i) != acorde_core::AccidentalDisplay::Auto)
    });
    if altered { 0.75 } else { 0.0 }
}

/// Each pitched note of one measure with its lowest and highest staff position.
pub(super) fn measure_note_positions(
    staff: &acorde_core::Staff,
    index: usize,
) -> impl Iterator<Item = (&Note, i32, i32)> {
    let measure = &staff.measures[index];
    let clef = staff_facts::clef_written_by(staff, index);
    measure.voices.iter().flat_map(move |voice| {
        let mut beat = 0.0;
        voice.iter().filter_map(move |note| {
            let note_clef = measure.clef_at(clef, beat);
            beat += note.beats();
            if note.is_rest || note.pitches.is_empty() {
                return None;
            }
            let clef_bottom = geometry::clef_bottom_line(&note_clef).ok()?;
            let positions = note
                .pitches
                .iter()
                .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, clef_bottom));
            let (low, high) = positions.fold((i32::MAX, i32::MIN), |(low, high), position| {
                (low.min(position), high.max(position))
            });
            Some((note, low, high))
        })
    })
}

pub(crate) fn print_row_metrics(
    score: &Score,
    layout: &LayoutResult,
    staff_gaps: &[f32],
) -> Result<(f32, f32, f32), RenderError> {
    let staff_refs = collect_staff_refs(score);
    if staff_refs.is_empty() {
        return Err(RenderError::EmptyScore);
    }
    let (top, bottom) = content_margins(score, layout, &staff_refs);
    let system = staff_refs
        .iter()
        .map(|&(part, staff)| staff_height_u(score, part, staff))
        .sum::<f32>()
        + staff_gaps.iter().sum::<f32>();
    Ok((top, system, bottom))
}

pub(crate) fn print_staff_offsets(
    score: &Score,
    staff_gaps: &[f32],
    hidden: &[bool],
) -> Vec<(usize, f32, f32)> {
    let mut offset = 0.0;
    let staff_refs = collect_staff_refs(score);
    staff_refs
        .into_iter()
        .enumerate()
        .map(|(index, (part, staff))| {
            let height = if hidden.get(index).copied().unwrap_or(false) {
                0.0
            } else {
                staff_height_u(score, part, staff)
            };
            let result = (part, offset, height);
            offset += height + staff_gaps.get(index).copied().unwrap_or(0.0);
            result
        })
        .collect()
}

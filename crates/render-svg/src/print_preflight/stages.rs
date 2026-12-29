//! The stages of `resolve`.
use super::*;

/// Edits to one page's SVG.
pub(super) type Replacements = Vec<(std::ops::Range<usize>, String)>;

/// Where each staff of each system stands, and which system a measure is on.
pub(super) struct RowFrames {
    pub(super) tops: Vec<Vec<f32>>,
    pub(super) bottoms: Vec<Vec<f32>>,
    pub(super) row_for_measure: IndexMap<usize>,
    pub(super) row_widths: Vec<f32>,
}

pub(super) fn row_frames(
    score: &Score,
    layout: &PrintLayoutResult,
    old: &[MeasuredRowGeometry],
) -> Result<RowFrames, Error> {
    let mut tops = vec![Vec::new(); old.len()];
    let mut bottoms = tops.clone();
    let mut row_for_measure = IndexMap::default();
    let mut row_widths = vec![0.0; old.len()];
    let mut page_offset = 0.0;
    for page in &layout.pages {
        for system in &page.systems {
            let row = system.system_index;
            row_widths[row] = page.content_width_mm * 4.0;
            let g = old.get(row).ok_or(Error::InvalidGeneratedGeometry)?;
            let top = (page_offset + system.top_mm) * 4.0 + g.top_u * SPACE;
            for (_, offset, height) in
                crate::render::print_staff_offsets(score, &g.gaps_u, &g.hidden)
            {
                tops[row].push(top + offset * SPACE);
                bottoms[row].push(top + (offset + height) * SPACE);
            }
            for &m in &system.measure_indices {
                row_for_measure.insert(m, row);
            }
        }
        page_offset += page.height_mm;
    }
    Ok(RowFrames {
        tops,
        bottoms,
        row_for_measure,
        row_widths,
    })
}

/// Nothing collected yet, except how many verses each staff sings.
pub(super) fn empty_ink(
    score: &Score,
    refs: &[(usize, usize)],
    row_for_measure: &IndexMap<usize>,
    rows: usize,
) -> Result<collect::PageInk, Error> {
    let above = vec![vec![0.0_f32; refs.len()]; rows];
    let below = above.clone();
    let upper_ink = vec![vec![Vec::new(); refs.len()]; rows];
    let lower_ink = upper_ink.clone();
    let lyric_line_ink = upper_ink.clone();
    let mut lyric_verses = vec![vec![0_u8; refs.len()]; rows];
    for (staff, &(p, s)) in refs.iter().enumerate() {
        for (m, bar) in score.parts[p].staves[s].measures.iter().enumerate() {
            let Some(&row) = row_for_measure.get(&m) else {
                continue;
            };
            for note in bar.voices.iter().flatten() {
                let last = note
                    .additional_lyrics
                    .iter()
                    .filter(|v| v.lyric.placement_above != Some(true))
                    .map(|v| v.verse)
                    .chain(
                        note.lyric
                            .as_ref()
                            .filter(|lyric| lyric.placement_above != Some(true))
                            .map(|_| 1),
                    )
                    .max()
                    .unwrap_or(0);
                let physical = if let Some(cross) = &note.cross_staff {
                    refs.iter()
                        .position(|r| *r == (p, cross.target_staff))
                        .ok_or(Error::InvalidGeneratedGeometry)?
                } else {
                    staff
                };
                lyric_verses[row][physical] = lyric_verses[row][physical].max(last);
            }
        }
    }
    Ok(collect::PageInk {
        barlines: Vec::new(),
        above,
        below,
        upper_ink,
        lower_ink,
        lyric_line_ink,
        lyric_verses,
        curves: Vec::new(),
        stems: Vec::new(),
        note_bounds: Vec::new(),
        rest_bounds: Vec::new(),
        rolls: Vec::new(),
        ink_obstacles: Vec::new(),
        gap_ink: Vec::new(),
        floating_obstacles: Vec::new(),
        cross_beams: Vec::new(),
        lyric_ink: Vec::new(),
        lyric_lines: Vec::new(),
        pending_ottavas: Vec::new(),
        signature_ink: Vec::new(),
        tuplet_bounds: Vec::new(),
    })
}

/// Gathers the fixed ink of every page, then reserves the notes' share of it.
pub(super) fn collect_ink(
    docs: &[roxmltree::Document<'_>],
    rows: &collect::Rows<'_>,
    geometry: &mut [MeasuredRowGeometry],
    acc: &mut collect::PageInk,
) -> Result<(), Error> {
    let (tops, bottoms) = (rows.tops, rows.bottoms);
    for (page_index, doc) in docs.iter().enumerate() {
        collect::barlines(doc, rows, acc)?;
        collect::key_and_clef_ink(doc, rows, acc);
        collect::volta_brackets(doc, rows, acc)?;
        collect::measure_marks(doc, rows, geometry, acc)?;
        collect::beams(doc, rows, acc)?;
        collect::lyric_text(doc, rows, acc)?;
        collect::tuplet_marks(doc, rows, acc);
        collect::pedal_and_ottava_marks(doc, rows, page_index, acc)?;
        collect::ties(doc, rows, acc)?;
        collect::slur_curves_lines(doc, rows, acc)?;
        collect::arpeggios(doc, rows, acc)?;
        collect::note_ink(doc, rows, acc)?;
        collect::rests(doc, rows, acc);
        collect::stems(doc, rows, acc)?;
        collect::note_groups(doc, rows, geometry, acc)?;
    }
    for &ink in &acc.note_bounds {
        reserve_ink(&mut acc.upper_ink, &mut acc.lower_ink, tops, bottoms, ink);
    }
    Ok(())
}

/// A tuplet's digit later moves past the slurs over it (see `place`), so the
/// ottavas keep clear of where it will stand, not where it is drawn now.
fn cleared_tuplets(
    acc: &collect::PageInk,
    tops: &[Vec<f32>],
    bottoms: &[Vec<f32>],
) -> Vec<(usize, usize, f32, f32, f32, f32)> {
    // A tuplet's digit later moves past the slurs over it (below), so the
    // ottava keeps clear of it where it will stand, not where it is drawn now
    // (Medtner, op. 35 no. 4, bar 75: an "8va" set on a "3" lifted over a slur).
    acc.tuplet_bounds
        .iter()
        .map(|&(row, staff, left, right, top, bottom)| {
            let under = (top + bottom) / 2.0 > (tops[row][staff] + bottoms[row][staff]) / 2.0;
            let mut shift = 0.0_f32;
            for _ in 0..=acc.curves.len().min(256) {
                let previous = shift;
                for curve in acc
                    .curves
                    .iter()
                    .filter(|c| c.row == row && c.first_staff <= staff && staff <= c.last_staff)
                {
                    if let Some((t, b)) = curve.range(left - CLEARANCE, right + CLEARANCE)
                        && top + shift - CLEARANCE < b
                        && bottom + shift + CLEARANCE > t
                    {
                        shift = if under {
                            b + CLEARANCE - top
                        } else {
                            t - CLEARANCE - bottom
                        };
                    }
                }
                if (shift - previous).abs() < 0.001 {
                    break;
                }
            }
            (
                row,
                staff,
                left,
                right,
                top.min(top + shift),
                bottom.max(bottom + shift),
            )
        })
        .collect()
}

/// Moves each ottava beyond the ink rising past its lane and reserves it there,
/// returning the shift to draw it with.
pub(super) fn place_ottavas(
    rows: &collect::Rows<'_>,
    acc: &mut collect::PageInk,
) -> Vec<(usize, std::ops::Range<usize>, f32)> {
    let (refs, tops, bottoms) = (rows.refs, rows.tops, rows.bottoms);
    let cleared_tuplets = cleared_tuplets(acc, tops, bottoms);
    let mut ottava_shifts: Vec<(usize, std::ops::Range<usize>, f32)> = Vec::new();
    // Ottavas already placed, so two starting together stay stacked.
    let mut placed: Vec<(usize, usize, usize, f32, f32, f32, f32)> = Vec::new();
    for (page_index, range, mark_above, owned) in std::mem::take(&mut acc.pending_ottavas) {
        let mut dy = 0.0_f32;
        // A mark drawn on the other side of the staff it was placed for (in
        // the gap, counted with the neighbouring staff) keeps its lane: moving
        // it away from that staff's ink would carry it into the gap's notes.
        // An ottava hung in a gap from ink that moves with it (a beam joining the
        // staves) moves with that ink, and the gap grows to clear it instead.
        let floating: Vec<Option<(usize, f32)>> = owned
            .iter()
            .map(|&(row, _, _, left, right, top, bottom)| {
                resting_on_gap_ink(
                    (row, left, right, top, bottom),
                    mark_above,
                    refs,
                    tops,
                    bottoms,
                    &acc.gap_ink,
                    &acc.upper_ink,
                    &acc.lower_ink,
                )
            })
            .collect();
        let movable = floating.iter().all(Option::is_none)
            && owned.iter().all(|&(_, _, above, ..)| above == mark_above);
        for _ in 0..if movable { 64 } else { 0 } {
            let previous = dy;
            for &(row, physical, place_above, left, right, top, bottom) in &owned {
                let (top, bottom) = (top + dy, bottom + dy);
                let obstacles = acc
                    .curves
                    .iter()
                    .filter(|c| {
                        // A cross-staff slur bows over this staff too where it meets it,
                        // but only outside the staves it joins: inside their gap it moves
                        // with the gap, and an ottava pushed past it would follow it.
                        c.row == row
                            && if place_above {
                                c.first_staff == physical
                            } else {
                                c.last_staff == physical
                            }
                            && (c.first_staff == c.last_staff
                                || place_above == (physical == c.first_staff))
                    })
                    .filter_map(|c| c.range(left - CLEARANCE, right + CLEARANCE))
                    .chain(
                        acc.note_bounds
                            .iter()
                            .chain(&cleared_tuplets)
                            .filter(|&&(r, s, l, h, ..)| {
                                r == row
                                    && s == physical
                                    && left < h + CLEARANCE
                                    && right > l - CLEARANCE
                            })
                            .map(|&(.., t, b)| (t, b)),
                    )
                    .chain(
                        placed
                            .iter()
                            .filter(|&&(p, r, s, l, h, ..)| {
                                p == page_index
                                    && r == row
                                    && s == physical
                                    && left < h + CLEARANCE
                                    && right > l - CLEARANCE
                            })
                            .map(|&(.., t, b)| (t, b)),
                    );
                for (t, b) in obstacles {
                    if top + dy - previous < b + CLEARANCE && bottom + dy - previous > t - CLEARANCE
                    {
                        if place_above {
                            dy = dy.min(previous + t - CLEARANCE - bottom);
                        } else {
                            dy = dy.max(previous + b + CLEARANCE - top);
                        }
                    }
                }
            }
            if (dy - previous).abs() < 0.001 {
                break;
            }
        }
        for (&(row, physical, place_above, left, right, top, bottom), floating) in
            owned.iter().zip(&floating)
        {
            if let Some((u, f)) = *floating {
                acc.gap_ink.push((row, u, left, right, top, f, bottom, f));
                acc.floating_obstacles.push((row, left, right, top, bottom));
                continue;
            }
            let (top, bottom) = (top + dy, bottom + dy);
            placed.push((page_index, row, physical, left, right, top, bottom));
            // Directions and dynamics placed later keep clear of the label and line, by
            // a word's gap beside them: "tenuto" set flush against a "Ped." starting
            // with it read as "tenutoPed." (Medtner, op. 35 no. 3, bar 65).
            let beside = WORD_BESIDE_LABEL_U * SPACE;
            acc.ink_obstacles
                .push((row, left - beside, right + beside, top, bottom));
            if place_above {
                acc.above[row][physical] =
                    acc.above[row][physical].max((tops[row][physical] - top) / SPACE);
            } else {
                acc.below[row][physical] =
                    acc.below[row][physical].max((bottom - bottoms[row][physical]) / SPACE);
            }
            reserve_ink(
                &mut acc.upper_ink,
                &mut acc.lower_ink,
                tops,
                bottoms,
                (row, physical, left, right, top, bottom),
            );
            // A clef or key signature on the staff across the gap must clear the
            // mark too: a continued "8vb" ran through the sharps of the staff
            // below once the gap closed on the line alone (Medtner, op. 35 no. 4,
            // bar 116).
            let across = if place_above {
                physical.checked_sub(1)
            } else {
                Some(physical + 1).filter(|&s| s < refs.len())
            };
            if let Some(across) = across {
                for &ink in acc.signature_ink.iter().filter(|&&(r, s, l, h, ..)| {
                    r == row && s == across && l < right + CLEARANCE && h > left - CLEARANCE
                }) {
                    reserve_ink(&mut acc.upper_ink, &mut acc.lower_ink, tops, bottoms, ink);
                }
            }
        }
        if dy.abs() > 0.001 {
            ottava_shifts.push((page_index, range, dy));
        }
    }
    ottava_shifts
}

/// Places the marks, words and hairpins of each page against its collected ink,
/// and writes the moves into the pages' SVG.
pub(super) fn place_marks(
    pages: &[String],
    docs: &[roxmltree::Document<'_>],
    rows: &collect::Rows<'_>,
    layout: &PrintLayoutResult,
    geometry: &mut [MeasuredRowGeometry],
    acc: &mut collect::PageInk,
    ottava_shifts: &[(usize, std::ops::Range<usize>, f32)],
) -> Result<Vec<Replacements>, Error> {
    let old_rows = geometry.len();
    let mut page_replacements = Vec::with_capacity(docs.len());
    for (page_index, (svg, doc)) in pages.iter().zip(docs).enumerate() {
        let mut replacements = Vec::new();
        for (_, range, dy) in ottava_shifts
            .iter()
            .filter(|(page, ..)| *page == page_index)
        {
            replacements.push((
                range.clone(),
                format!(
                    "<g transform=\"translate(0 {dy})\">{}</g>",
                    &svg[range.clone()]
                ),
            ));
        }
        let mut marks = place::PageMarks {
            replacements,
            placed: Vec::new(),
            tuplet_ink: Vec::new(),
            analysis_ink: Vec::new(),
            words: Vec::new(),
            word_staves: Vec::new(),
            fermatas: Vec::new(),
            dash_ink: Vec::new(),
            dash_lines: Vec::new(),
        };
        place::fermata_ink(doc, rows, &mut marks);
        place::tuplet_digits(doc, svg, rows, geometry, acc, &mut marks)?;
        let page_rows: Vec<usize> = layout.pages.get(page_index).map_or_else(Vec::new, |page| {
            page.systems.iter().map(|s| s.system_index).collect()
        });
        let mut page_ink = place::PageRowInk::new(acc, &page_rows, old_rows);
        place::hairpins(doc, svg, rows, geometry, acc, &mut marks, &mut page_ink)?;
        // Dashed lines continuing words ("cresc. - - -"), by the written part and staff
        // of their start note, their side and their drawn extent on one system.
        marks.dash_lines = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-dashes"))
            .filter_map(|line| {
                let index = |name: &str| line.attribute(name)?.parse::<usize>().ok();
                let value = |name: &str| {
                    line.attribute(name)?
                        .parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite())
                };
                Some((
                    index("data-part")?,
                    index("data-staff")?,
                    line.attribute("data-print-above") == Some("true"),
                    index("data-row")?,
                    value("x1")?,
                    value("x2")?,
                    value("y1")?,
                ))
            })
            .collect();
        place::page_text(doc, svg, rows, geometry, acc, &mut marks, &mut page_ink)?;
        place::dashed_continuations(doc, rows, acc, &mut marks)?;
        place::reserve_placed_ink(rows, acc, &mut marks);
        page_replacements.push(marks.replacements);
    }
    Ok(page_replacements)
}

/// Grows each system's margins and staff gaps to fit the ink now placed on it.
pub(super) fn reflow_gaps(
    geometry: &mut [MeasuredRowGeometry],
    old: &[MeasuredRowGeometry],
    refs: &[(usize, usize)],
    tops: &[Vec<f32>],
    bottoms: &[Vec<f32>],
    acc: collect::PageInk,
) -> (bool, Vec<Vec<f32>>) {
    let collect::PageInk {
        barlines: _,
        above,
        mut below,
        upper_ink,
        lower_ink,
        lyric_line_ink,
        lyric_verses,
        curves: _,
        stems: _,
        note_bounds: _,
        rest_bounds: _,
        rolls: _,
        ink_obstacles: _,
        gap_ink,
        floating_obstacles: _,
        cross_beams: _,
        lyric_ink: _,
        lyric_lines: _,
        pending_ottavas: _,
        signature_ink: _,
        tuplet_bounds: _,
    } = acc;
    let mut changed = false;
    let mut observed_gaps = Vec::with_capacity(geometry.len());
    for (row, g) in geometry.iter_mut().enumerate() {
        for staff in 0..refs.len() {
            let verses = lyric_verses[row][staff];
            if verses > 0 {
                below[row][staff] = below[row][staff].max(
                    g.lyric_baselines_u[staff]
                        + f32::from(verses - 1) * crate::render::lyric_verse_spacing_u()
                        + 0.25 * crate::render::print_lyric_font_size_u(),
                );
            }
        }
        g.top_u = g.top_u.max(above[row][0] + 0.6);
        g.bottom_u = g.bottom_u.max(below[row][refs.len() - 1] + 0.6);
        let mut row_observed_gaps = Vec::with_capacity(g.gaps_u.len());
        for (staff, gap) in g.gaps_u.iter_mut().enumerate() {
            let required = adjacent_gap(&lower_ink[row][staff], &upper_ink[row][staff + 1]);
            let required = if refs[staff].0 == refs[staff + 1].0 {
                required
            } else {
                required.max(adjacent_gap(
                    &lyric_line_ink[row][staff],
                    &upper_ink[row][staff + 1],
                ))
            };
            let floating: Vec<GapInk> = gap_ink
                .iter()
                .filter(|ink| ink.0 == row && ink.1 == staff)
                .copied()
                .collect();
            let required = if floating.is_empty() {
                required
            } else {
                required.max(floating_gap(
                    old[row].gaps_u[staff],
                    &floating,
                    (bottoms[row][staff], tops[row][staff + 1]),
                    &lower_ink[row][staff],
                    &upper_ink[row][staff + 1],
                ))
            };
            let target = required.max(g.minimum_gaps_u[staff]);
            row_observed_gaps.push(target);
            if target > *gap + 0.01 {
                g.system_u += target - *gap;
                *gap = target;
            }
        }
        observed_gaps.push(row_observed_gaps);
        changed |= (g.top_u - old[row].top_u).abs() > 0.01
            || (g.bottom_u - old[row].bottom_u).abs() > 0.01
            || (g.system_u - old[row].system_u).abs() > 0.01
            || g.gaps_u
                .iter()
                .zip(&old[row].gaps_u)
                .any(|(a, b)| (a - b).abs() > 0.01)
            || g.lyric_baselines_u
                .iter()
                .zip(&old[row].lyric_baselines_u)
                .any(|(a, b)| (a - b).abs() > 0.01);
    }
    (changed, observed_gaps)
}

//! Final-curve clearance for measured print, before physical pagination is frozen.
//! Coordinates here are the renderer's internal units; only staff-space deltas leave this pass.
use crate::render::MeasuredRowGeometry;
use crate::{MeasuredEngravingError as Error, TextFont};
use acorde_core::Score;
use acorde_layout::PrintLayoutResult;

mod collect;
mod place;

const SPACE: f32 = 1.8 * 4.0;
const CLEARANCE: f32 = 0.45 * SPACE;
/// A map keyed by a measure or row number. These are looked up once per drawn
/// mark, where the default hasher's flooding resistance, which indices do not
/// need, was a measurable share of measured print.
type IndexMap<V> = std::collections::HashMap<usize, V, std::hash::BuildHasherDefault<IndexHasher>>;

/// Spreads an index over the hash bits with one multiplication.
#[derive(Default)]
struct IndexHasher(u64);

impl std::hash::Hasher for IndexHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_usize(usize::from(byte));
        }
    }

    fn write_usize(&mut self, index: usize) {
        self.0 = (self.0.rotate_left(5) ^ index as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

/// A line of words reads as one line: a mark from another part's staff below
/// may not stand in it closer than this beside a syllable, hyphen or extender
/// (Fauré's "C'est l'extase" set a piano triplet's digit after "dor-man",
/// reading "dorman3"). Within one part the words are often analysis labels
/// between the hands, which the other hand's marks may pass.
const LYRIC_LINE_PAD: f32 = 0.6 * SPACE;

/// Horizontal interval and outward distance from a staff edge, in renderer units.
type EdgeInk = (f32, f32, f32);

/// Ink in the gap below the upper of two staves of one part, in renderer units:
/// `(row, upper staff, left, right, top, top anchor, bottom, bottom anchor)`. An anchor
/// is the fraction of a change in the gap by which that edge moves down: 0 when it
/// stays with the upper staff, 1 when it moves with the lower one.
type GapInk = (usize, usize, f32, f32, f32, f32, f32, f32);

/// An analysis label this close beside a word of the neighbouring staff in the same
/// gap would read as one word with it; it moves past the word instead.
const WORD_BESIDE_LABEL_U: f32 = 0.5;

/// Half the drawn thickness of a ledger line, in spaces, as an obstacle to text.
const LEDGER_HALF_THICKNESS_U: f32 = 0.08;

/// The anchor of a mark between two staves of a part, when the nearest ink between it
/// and the staff it rests toward (below it when `on_below`) moves with their gap.
/// Such a mark was placed against that ink and moves with it, so the gap grows to
/// clear it. Returns the gap's upper staff and the anchor.
#[allow(clippy::too_many_arguments)]
fn resting_on_gap_ink(
    mark: (usize, f32, f32, f32, f32),
    on_below: bool,
    refs: &[(usize, usize)],
    tops: &[Vec<f32>],
    bottoms: &[Vec<f32>],
    gap_ink: &[GapInk],
    upper_ink: &[Vec<Vec<EdgeInk>>],
    lower_ink: &[Vec<Vec<EdgeInk>>],
) -> Option<(usize, f32)> {
    let (row, left, right, top, bottom) = mark;
    let center = (top + bottom) / 2.0;
    let overlaps = |l: f32, r: f32| l < right + CLEARANCE && r > left - CLEARANCE;
    let u = (0..tops[row].len().saturating_sub(1)).find(|&u| {
        refs[u].0 == refs[u + 1].0 && center > bottoms[row][u] && center < tops[row][u + 1]
    })?;
    if on_below {
        let rigid = upper_ink[row][u + 1]
            .iter()
            .filter(|&&(l, r, _)| overlaps(l, r))
            .map(|&(.., d)| tops[row][u + 1] - d)
            .filter(|&t| t >= center)
            .fold(tops[row][u + 1], f32::min);
        gap_ink
            .iter()
            .filter(|&&(r, g, l, h, t, ..)| {
                r == row && g == u && overlaps(l, h) && t >= center && t < rigid
            })
            .min_by(|a, b| a.4.total_cmp(&b.4))
            .map(|&(.., ft, _, _)| (u, ft))
    } else {
        let rigid = lower_ink[row][u]
            .iter()
            .filter(|&&(l, r, _)| overlaps(l, r))
            .map(|&(.., d)| bottoms[row][u] + d)
            .filter(|&b| b <= center)
            .fold(bottoms[row][u], f32::max);
        gap_ink
            .iter()
            .filter(|&&(r, g, l, h, .., b, _)| {
                r == row && g == u && overlaps(l, h) && b <= center && b > rigid
            })
            .max_by(|a, b| a.6.total_cmp(&b.6))
            .map(|&(.., fb)| (u, fb))
    }
}

/// Room between ink kept apart by growing a gap, in staff spaces, as `adjacent_gap` adds.
const GAP_PAD_U: f32 = 0.6;

/// The gap, in staff spaces, at which ink that moves with it clears the ink above and
/// below it. Each pair whose lower member moves down faster as the gap grows separates
/// linearly, so one pass reaches the gap a converged layout needs.
fn floating_gap(
    current: f32,
    ink: &[GapInk],
    staff: (f32, f32),
    upper: &[EdgeInk],
    lower: &[EdgeInk],
) -> f32 {
    let (bottom, top) = staff;
    let pad = GAP_PAD_U * SPACE;
    let overlaps =
        |l: f32, r: f32, left: f32, right: f32| l < right + CLEARANCE && r > left - CLEARANCE;
    let mut delta = f32::NEG_INFINITY;
    // Only ink that already lies on the side it is kept to counts: ink drawn across or
    // beyond floating ink (a slur over a cross-staff beam, crossing its stems) was
    // placed against it and moves with it. Against a short item (a mark, a beam) ink
    // counts unless it reaches past the item; against a long stem, only near its ends.
    let sides = |t: f32, b: f32| {
        if b - t < 3.0 * SPACE {
            (b, t)
        } else {
            (t + 1.5 * SPACE, b - 1.5 * SPACE)
        }
    };
    for &(.., left, right, t, ft, b, fb) in ink {
        let (above_limit, below_limit) = sides(t, b);
        if ft > 0.001 {
            delta = delta.max((bottom + pad - t) / ft);
            for &(l, r, d) in upper {
                if overlaps(l, r, left, right) && bottom + d <= above_limit {
                    delta = delta.max((bottom + d + pad - t) / ft);
                }
            }
        }
        if fb < 0.999 {
            delta = delta.max((b + pad - top) / (1.0 - fb));
            for &(l, r, d) in lower {
                if overlaps(l, r, left, right) && top - d >= below_limit {
                    delta = delta.max((b + pad - (top - d)) / (1.0 - fb));
                }
            }
        }
        for &(_, _, l, r, other_top, other_ft, ..) in ink {
            if other_ft > fb + 0.001 && overlaps(l, r, left, right) && other_top >= below_limit {
                delta = delta.max((b + pad - other_top) / (other_ft - fb));
            }
        }
    }
    current + delta / SPACE
}

/// Words, not marks some sources write as lyrics ("<", "p", "sf" between the
/// hands of a two-part piano score).
fn sung_word(text: &str) -> bool {
    text.chars().any(char::is_alphabetic)
        && !text
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(|c| "pmfsrzn".contains(c))
}

fn adjacent_gap(upper: &[EdgeInk], lower: &[EdgeInk]) -> f32 {
    let mut gap = upper
        .iter()
        .chain(lower)
        .map(|r| r.2)
        .fold(0.0_f32, f32::max);
    for &(left, right, below) in upper {
        for &(l, r, above) in lower {
            if left < r + CLEARANCE && right > l - CLEARANCE {
                gap = gap.max(below + above);
            }
        }
    }
    gap / SPACE + 0.6
}

fn reserve_ink(
    upper: &mut [Vec<Vec<EdgeInk>>],
    lower: &mut [Vec<Vec<EdgeInk>>],
    tops: &[Vec<f32>],
    bottoms: &[Vec<f32>],
    ink: (usize, usize, f32, f32, f32, f32),
) {
    let (row, staff, left, right, top, bottom) = ink;
    if top < tops[row][staff] {
        upper[row][staff].push((left, right, tops[row][staff] - top));
    }
    if bottom > bottoms[row][staff] {
        lower[row][staff].push((left, right, bottom - bottoms[row][staff]));
    }
}

#[derive(Clone)]
struct Curve {
    row: usize,
    first_staff: usize,
    last_staff: usize,
    /// The staff range the slur is written on, before its drawn ends widen it.
    written: (usize, usize),
    p: [f32; 6],
}

impl Curve {
    fn range(&self, left: f32, right: f32) -> Option<(f32, f32)> {
        let [x0, y0, _, cy, x2, y2] = self.p;
        if right < x0.min(x2) || left > x0.max(x2) || (x2 - x0).abs() < 0.001 {
            return None;
        }
        let ta = ((left - x0) / (x2 - x0)).clamp(0.0, 1.0);
        let tb = ((right - x0) / (x2 - x0)).clamp(0.0, 1.0);
        let (a, b) = (ta.min(tb), ta.max(tb));
        let y = |t: f32| (1.0 - t).powi(2) * y0 + 2.0 * t * (1.0 - t) * cy + t * t * y2;
        let (mut low, mut high) = (y(a).min(y(b)), y(a).max(y(b)));
        let divisor = y0 - 2.0 * cy + y2;
        if divisor.abs() > 0.00001 {
            let t = (y0 - cy) / divisor;
            if a < t && t < b {
                low = low.min(y(t));
                high = high.max(y(t));
            }
        }
        Some((low - 0.15 * SPACE, high + 0.15 * SPACE))
    }
}

fn index(node: roxmltree::Node<'_, '_>, name: &str) -> Result<usize, Error> {
    node.attribute(name)
        .and_then(|s| s.parse().ok())
        .ok_or(Error::InvalidGeneratedGeometry)
}

/// Returns whether reservations changed and the gaps required by the observed ink.
/// Text translations are applied to `pages` on every pass.
pub(crate) fn resolve(
    score: &Score,
    layout: &PrintLayoutResult,
    geometry: &mut [MeasuredRowGeometry],
    pages: &mut [String],
    font: &TextFont<'_>,
    system_insets_mm: &[f32],
) -> Result<(bool, Vec<Vec<f32>>), Error> {
    let refs: Vec<_> = score
        .parts
        .iter()
        .enumerate()
        .flat_map(|(p, part)| (0..part.staves.len()).map(move |s| (p, s)))
        .collect();
    let old = geometry.to_vec();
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
    let above = vec![vec![0.0_f32; refs.len()]; old.len()];
    let below = above.clone();
    let upper_ink = vec![vec![Vec::new(); refs.len()]; old.len()];
    let lower_ink = upper_ink.clone();
    let lyric_line_ink = upper_ink.clone();
    let mut lyric_verses = vec![vec![0_u8; refs.len()]; old.len()];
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
    let rows = collect::Rows {
        score,
        refs: &refs,
        tops: &tops,
        bottoms: &bottoms,
        row_for_measure: &row_for_measure,
        old: &old,
        font,
        system_insets_mm,
        row_widths: &row_widths,
    };
    let mut acc = collect::PageInk {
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
    };
    // Both passes below read the same unchanged pages, so each is parsed once.
    let docs = pages
        .iter()
        .map(|svg| roxmltree::Document::parse(svg).map_err(|_| Error::InvalidGeneratedGeometry))
        .collect::<Result<Vec<_>, _>>()?;
    for (page_index, doc) in docs.iter().enumerate() {
        collect::barlines(doc, &rows, &mut acc)?;
        collect::key_and_clef_ink(doc, &rows, &mut acc);
        collect::volta_brackets(doc, &rows, &mut acc)?;
        collect::measure_marks(doc, &rows, geometry, &mut acc)?;
        collect::beams(doc, &rows, &mut acc)?;
        collect::lyric_text(doc, &rows, &mut acc)?;
        collect::tuplet_marks(doc, &rows, &mut acc);
        collect::pedal_and_ottava_marks(doc, &rows, page_index, &mut acc)?;
        collect::ties(doc, &rows, &mut acc)?;
        collect::slur_curves_lines(doc, &rows, &mut acc)?;
        collect::arpeggios(doc, &rows, &mut acc)?;
        collect::note_ink(doc, &rows, &mut acc)?;
        collect::rests(doc, &rows, &mut acc);
        collect::stems(doc, &rows, &mut acc)?;
        collect::note_groups(doc, &rows, geometry, &mut acc)?;
    }
    for &ink in &acc.note_bounds {
        reserve_ink(&mut acc.upper_ink, &mut acc.lower_ink, &tops, &bottoms, ink);
    }
    // An ottava's label and line sit at a fixed lane over the notes, but a slur
    // or a note on its side may rise past that lane: move the whole mark out
    // beyond them, then reserve it where it is drawn.
    let mut ottava_shifts: Vec<(usize, std::ops::Range<usize>, f32)> = Vec::new();
    // A tuplet's digit later moves past the slurs over it (below), so the
    // ottava keeps clear of it where it will stand, not where it is drawn now
    // (Medtner, op. 35 no. 4, bar 75: an "8va" set on a "3" lifted over a slur).
    let cleared_tuplets: Vec<(usize, usize, f32, f32, f32, f32)> = acc
        .tuplet_bounds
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
        .collect();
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
                    &refs,
                    &tops,
                    &bottoms,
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
                &tops,
                &bottoms,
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
                    reserve_ink(&mut acc.upper_ink, &mut acc.lower_ink, &tops, &bottoms, ink);
                }
            }
        }
        if dy.abs() > 0.001 {
            ottava_shifts.push((page_index, range, dy));
        }
    }
    let mut page_replacements = Vec::with_capacity(docs.len());
    for (page_index, (svg, doc)) in pages.iter().zip(&docs).enumerate() {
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
        place::fermata_ink(doc, &rows, &mut marks);
        place::tuplet_digits(doc, svg, &rows, geometry, &mut acc, &mut marks)?;
        let page_rows: Vec<usize> = layout.pages.get(page_index).map_or_else(Vec::new, |page| {
            page.systems.iter().map(|s| s.system_index).collect()
        });
        let mut page_ink = place::PageRowInk::new(&acc, &page_rows, old.len());
        place::hairpins(
            doc,
            svg,
            &rows,
            geometry,
            &mut acc,
            &mut marks,
            &mut page_ink,
        )?;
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
        place::page_text(
            doc,
            svg,
            &rows,
            geometry,
            &mut acc,
            &mut marks,
            &mut page_ink,
        )?;
        place::dashed_continuations(doc, &rows, &mut acc, &mut marks)?;
        place::reserve_placed_ink(&rows, &mut acc, &mut marks);
        page_replacements.push(marks.replacements);
    }
    drop(docs);
    for (svg, replacements) in pages.iter_mut().zip(page_replacements) {
        replace_ranges(svg, replacements);
    }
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
    Ok((changed, observed_gaps))
}

/// The scale a grace or cue note group applies about its anchor, as
/// `(center_x, center_y, factor)`. Marks drawn inside such a group are placed
/// in its local coordinates; the page sees them scaled about the center.
fn note_scale(node: roxmltree::Node<'_, '_>) -> Option<(f32, f32, f32)> {
    let group = node.ancestors().find(|n| {
        n.attribute("data-acorde-kind")
            .is_some_and(|k| k == "note" || k == "rest")
    })?;
    let transform = group.attribute("transform")?;
    let rest = transform.strip_prefix("translate(")?;
    let (center, rest) = rest.split_once(')')?;
    let mut center = center.split([' ', ',']).filter(|v| !v.is_empty());
    let cx = center.next()?.parse::<f32>().ok()?;
    let cy = center.next()?.parse::<f32>().ok()?;
    let factor = rest.trim_start().strip_prefix("scale(")?.split_once(')')?.0;
    let factor = factor.trim().parse::<f32>().ok()?;
    (cx.is_finite() && cy.is_finite() && factor.is_finite() && factor > 0.0)
        .then_some((cx, cy, factor))
}

/// Apply the replacements from the end of the page back to its start.
fn replace_ranges(svg: &mut String, mut replacements: Vec<(std::ops::Range<usize>, String)>) {
    replacements.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    // Separate stretches can be copied into place in one pass instead of moving
    // the rest of the page once per replacement.
    let separate = replacements
        .windows(2)
        .all(|pair| pair[1].0.start < pair[0].0.start && pair[1].0.end <= pair[0].0.start);
    if !separate {
        for (range, replacement) in replacements {
            svg.replace_range(range, &replacement);
        }
        return;
    }
    let added: usize = replacements.iter().map(|(_, text)| text.len()).sum();
    let mut out = String::with_capacity(svg.len() + added);
    let mut cursor = 0;
    for (range, replacement) in replacements.iter().rev() {
        out.push_str(&svg[cursor..range.start]);
        out.push_str(replacement);
        cursor = range.end;
    }
    out.push_str(&svg[cursor..]);
    *svg = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staff_gap_combines_only_horizontally_adjacent_ink() {
        let upper = [(0.0, 10.0, 4.0 * SPACE)];
        let lower_far = [(30.0, 40.0, 3.0 * SPACE)];
        let lower_near = [(9.0, 20.0, 3.0 * SPACE)];
        assert!((adjacent_gap(&upper, &lower_far) - 4.6).abs() < 0.001);
        assert!((adjacent_gap(&upper, &lower_near) - 7.6).abs() < 0.001);
    }
}

//! Places marks against the final curves of one page, after the ink is collected.
use super::Curve;
use super::IndexMap;
use super::collect::{PageInk, Rows, is_drawn_trill};
use super::*;

mod text;
pub(in crate::print_preflight) use text::page_text;

/// The marks placed on one page so far, and the edits to make to its SVG.
pub(super) struct PageMarks {
    pub(super) replacements: Vec<(std::ops::Range<usize>, String)>,
    pub(super) placed: Vec<(usize, usize, f32, f32, f32, f32)>,
    pub(super) tuplet_ink: Vec<(usize, usize, f32, f32, f32, f32)>,
    pub(super) analysis_ink: Vec<(usize, usize, f32, f32, f32, f32)>,
    pub(super) words: Vec<(usize, usize, f32, f32, f32, f32)>,
    pub(super) word_staves: Vec<usize>,
    pub(super) fermatas: Vec<(usize, f32, f32, f32, f32)>,
    pub(super) dash_ink: Vec<(usize, usize, f32, f32, f32, f32)>,
    pub(super) dash_lines: Vec<(usize, usize, bool, usize, f32, f32, f32)>,
}

pub(super) fn fermata_ink(doc: &roxmltree::Document<'_>, rows: &Rows<'_>, marks: &mut PageMarks) {
    for mark in doc.descendants().filter(|n| {
        n.attribute("data-print-articulation") == Some("true")
            && n.descendants().any(|c| {
                c.attribute("class")
                    .is_some_and(|c| c.contains("acorde-fermata"))
            })
    }) {
        let Some(row) = mark
            .attribute("data-measure")
            .and_then(|v| v.parse::<usize>().ok())
            .and_then(|m| rows.row_for_measure.get(&m).copied())
        else {
            continue;
        };
        let value = |name: &str| {
            mark.attribute(name)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
        };
        if let (Some(l), Some(r), Some(t), Some(b)) = (
            value("data-print-left"),
            value("data-print-right"),
            value("data-print-top"),
            value("data-print-bottom"),
        ) {
            marks.fermatas.push((row, l, r, t, b));
        }
    }
}

pub(super) fn tuplet_digits(
    doc: &roxmltree::Document<'_>,
    svg: &str,
    rows: &Rows<'_>,
    geometry: &mut [MeasuredRowGeometry],
    acc: &mut PageInk,
    marks: &mut PageMarks,
) -> Result<(), Error> {
    // Tuplet digits and brackets must clear the final slur curves, including
    // curves connecting the two staves of a keyboard part. Place these before
    // directions/hairpins so subsequent marks see their final ink bounds.
    for mark in doc
        .descendants()
        .filter(|n| n.attribute("data-print-tuplet") == Some("true"))
    {
        let part = index(mark, "data-part")?;
        let under = mark.attribute("data-print-above") == Some("false");
        let source_staff = index(
            mark,
            if under {
                "data-last-staff"
            } else {
                "data-first-staff"
            },
        )?;
        let staff = rows
            .refs
            .iter()
            .position(|r| *r == (part, source_staff))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let row = *rows
            .row_for_measure
            .get(&index(mark, "data-measure")?)
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let number = |name: &str| {
            mark.attribute(name)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or(Error::InvalidGeneratedGeometry)
        };
        let (left, right, top, bottom) = (
            number("data-print-left")?,
            number("data-print-right")?,
            number("data-print-top")?,
            number("data-print-bottom")?,
        );
        // A tuplet over notes moved onto another staff of the part is drawn
        // at that staff; reserve it there, or it moves with the gap it grows.
        // A tuplet set above (below) its notes never belongs to a staff it lies
        // wholly below (above): clearing that staff would carry it across it.
        let staff = (0..rows.refs.len())
            .filter(|&s| {
                rows.refs[s].0 == part
                    && (s == staff
                        || if under {
                            top >= rows.tops[row][s]
                        } else {
                            bottom <= rows.bottoms[row][s]
                        })
            })
            .min_by(|&a, &b| {
                let distance = |s: usize| {
                    let center = (top + bottom) / 2.0;
                    (rows.tops[row][s] - center)
                        .max(center - rows.bottoms[row][s])
                        .max(0.0)
                };
                distance(a)
                    .total_cmp(&distance(b))
                    .then_with(|| (a != staff).cmp(&(b != staff)))
            })
            .unwrap_or(staff);
        let mut shift = if under {
            (rows.bottoms[row][staff] + CLEARANCE - top).max(0.0)
        } else {
            (rows.tops[row][staff] - CLEARANCE - bottom).min(0.0)
        };
        let mut past_fermata = false;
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
            // Past a fermata, the digit also keeps clear of the notes it then
            // reaches.
            let notes = acc
                .note_bounds
                .iter()
                .filter(|_| past_fermata)
                .filter(|n| n.0 == row)
                .map(|&(_, _, l, r, t, b)| (row, l, r, t, b));
            for (_, l, r, t, b) in marks
                .fermatas
                .iter()
                .copied()
                .filter(|f| f.0 == row)
                .chain(notes)
                .collect::<Vec<_>>()
            {
                if l < right + CLEARANCE
                    && r > left - CLEARANCE
                    && top + shift - CLEARANCE < b
                    && bottom + shift + CLEARANCE > t
                {
                    past_fermata = true;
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
        // A cross-staff slur over the gap grows with it; following it beyond
        // half the minimum gap from this staff would make reflow diverge.
        if under && staff + 1 < rows.refs.len() && rows.refs[staff + 1].0 == part {
            let limit =
                rows.bottoms[row][staff] + 0.5 * geometry[row].minimum_gaps_u[staff] * SPACE;
            if top + shift > limit {
                shift = (limit - top).max(0.0);
            }
        } else if !under && staff > 0 && rows.refs[staff - 1].0 == part {
            let limit =
                rows.tops[row][staff] - 0.5 * geometry[row].minimum_gaps_u[staff - 1] * SPACE;
            if bottom + shift < limit {
                shift = (limit - bottom).min(0.0);
            }
        }
        let ink = (row, staff, left, right, top + shift, bottom + shift);
        // Reserve a cross-staff tuplet against the exterior staff on its
        // authored side, rather than increasing the interior beam gap.
        acc.above[row][staff] = acc.above[row][staff].max((rows.tops[row][staff] - ink.4) / SPACE);
        acc.below[row][staff] =
            acc.below[row][staff].max((ink.5 - rows.bottoms[row][staff]) / SPACE);
        if acc.lyric_verses[row][staff] > 0 {
            geometry[row].lyric_baselines_u[staff] = geometry[row].lyric_baselines_u[staff].max(
                (ink.5 - rows.bottoms[row][staff] + CLEARANCE) / SPACE
                    + crate::render::print_lyric_ascent_u(),
            );
        }
        marks.tuplet_ink.push(ink);
        marks.placed.push(ink);
        if shift.abs() > 0.001 {
            marks.replacements.push((mark.range(), format!("<g data-print-tuplet-shift=\"{shift}\" transform=\"translate(0 {shift})\">{}</g>", &svg[mark.range()])));
        }
    }
    Ok(())
}

pub(super) fn hairpins(
    doc: &roxmltree::Document<'_>,
    svg: &str,
    rows: &Rows<'_>,
    geometry: &mut [MeasuredRowGeometry],
    acc: &mut PageInk,
    marks: &mut PageMarks,
    page_ink: &mut PageRowInk,
) -> Result<(), Error> {
    // Each wedge is checked against its own system's ink and its start note's dynamic;
    // gathering both once spares every wedge a pass over the whole score.
    let dynamics: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-dynamic"))
        .filter_map(|n| {
            let address = n
                .ancestors()
                .find_map(|a| a.attribute("data-print-note-addr"))?;
            let number = |name: &str| {
                n.attribute(name)
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
            };
            let bounds = (
                number("data-print-left")?,
                number("data-print-right")?,
                number("data-print-top")?,
                number("data-print-bottom")?,
            );
            Some((address, bounds))
        })
        .collect();
    for hairpin in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-hairpin"))
    {
        let owner = hairpin;
        let address = |name| -> Result<Vec<usize>, Error> {
            owner
                .attribute(name)
                .ok_or(Error::InvalidGeneratedGeometry)?
                .split(':')
                .map(|v| v.parse().map_err(|_| Error::InvalidGeneratedGeometry))
                .collect()
        };
        let start = address("data-start-note-addr")?;
        let end = address("data-end-note-addr")?;
        if start.len() != 5 || end.len() != 5 {
            return Err(Error::InvalidGeneratedGeometry);
        }
        let source = rows
            .score
            .parts
            .get(start[0])
            .and_then(|p| p.staves.get(start[1]))
            .and_then(|s| s.measures.get(start[2]))
            .and_then(|m| m.voices.get(start[3]))
            .and_then(|v| v.get(start[4]))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let physical = source
            .cross_staff
            .as_ref()
            .map_or(start[1], |c| c.target_staff);
        let staff = rows
            .refs
            .iter()
            .position(|r| *r == (start[0], physical))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let values: Vec<f32> = hairpin
            .attribute("d")
            .unwrap_or("")
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|v| v.parse().ok())
            .collect();
        if values.len() != 8 || values.iter().any(|v| !v.is_finite()) {
            return Err(Error::InvalidGeneratedGeometry);
        }
        let mut left = values[0].min(values[2]);
        let right = values[0].max(values[2]);
        let top = values[1].min(values[3]).min(values[5]).min(values[7]) - 0.04 * SPACE;
        let bottom = values[1].max(values[3]).max(values[5]).max(values[7]) + 0.04 * SPACE;
        let first = *rows
            .row_for_measure
            .get(&start[2])
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let last = *rows
            .row_for_measure
            .get(&end[2])
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let row = (first..=last)
            .min_by(|&a, &b| {
                let distance = |r: usize| {
                    ((top + bottom) - (rows.tops[r][staff] + rows.bottoms[r][staff])).abs()
                };
                distance(a).total_cmp(&distance(b))
            })
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let ink = page_ink.row(acc, row)?;
        // The rendered span may be one of several numbered wedges starting on the
        // same note. Its actual side is encoded by the placement geometry; the
        // note's single legacy flag cannot describe every wedge.
        let under = top + bottom >= rows.tops[row][staff] + rows.bottoms[row][staff];
        let mut shift = if under {
            (rows.bottoms[row][staff] + CLEARANCE - top).max(0.0)
        } else {
            (rows.tops[row][staff] - CLEARANCE - bottom).min(0.0)
        };
        // A dynamic written on the note where the wedge starts comes first and
        // the wedge follows it on the same line, as engravers set "p <". Drawn
        // from the note itself the wedge ran under the letters, and the "pp"
        // was pushed below it, nearer the next system than its own staff
        // (Morricone, "The Mission", double bass, bar 1, v113 print holdout).
        let start_address = owner.attribute("data-start-note-addr");
        let mut trimmed_path = None;
        if let Some((dynamic_right, dynamic_top, dynamic_bottom)) = dynamics
            .iter()
            .filter(|&&(address, _)| Some(address) == start_address)
            .map(|&(_, bounds)| bounds)
            .find(|&(l, r, t, b)| {
                l <= left + 0.5 * SPACE
                    && r > left
                    && (t + b >= rows.tops[row][staff] + rows.bottoms[row][staff]) == under
                    && ((t + b) - (top + bottom)).abs() < 12.0 * SPACE
            })
            .map(|(_, r, t, b)| (r, t, b))
        {
            let start = dynamic_right + CLEARANCE + 0.15 * SPACE;
            if right - start >= 2.0 * SPACE {
                let moved: Vec<f32> = values
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| {
                        if i % 2 == 0 && (v - left).abs() < 0.001 {
                            start
                        } else {
                            v
                        }
                    })
                    .collect();
                trimmed_path = Some(format!(
                    "M {:.2},{:.2} L {:.2},{:.2} M {:.2},{:.2} L {:.2},{:.2}",
                    moved[0], moved[1], moved[2], moved[3], moved[4], moved[5], moved[6], moved[7]
                ));
                left = start;
                let level = (dynamic_top + dynamic_bottom) / 2.0 - (top + bottom) / 2.0;
                // Level with the letters, but never into the staff or onto a
                // stem the wedge passes; the passes below clear other ink.
                let mut floor = if under {
                    rows.bottoms[row][staff] + CLEARANCE - top
                } else {
                    rows.tops[row][staff] - CLEARANCE - bottom
                };
                for &(r, s, x, t, b) in &ink.stems {
                    if r == row && s == staff && x > left - CLEARANCE && x < right + CLEARANCE {
                        floor = if under {
                            floor.max(b + CLEARANCE - top)
                        } else {
                            floor.min(t - CLEARANCE - bottom)
                        };
                    }
                }
                shift = if under {
                    level.max(floor).min(shift.max(0.0))
                } else {
                    level.min(floor).max(shift.min(0.0))
                };
            }
        }
        let nearest_staff = |t: f32, b: f32| {
            (0..rows.refs.len())
                .min_by(|&x, &y| {
                    let distance = |s: usize| {
                        let center = (t + b) / 2.0;
                        (rows.tops[row][s] - center)
                            .max(center - rows.bottoms[row][s])
                            .max(0.0)
                    };
                    distance(x).total_cmp(&distance(y))
                })
                .unwrap_or(staff)
        };
        // A slur written on the staff is its own when both its ends rest on the staff's notes,
        // even when its arch reaches nearer the other staff (a bass arpeggio's
        // slur rising to a high ledger note under the treble, crossed by the wedge
        // over it in Grieg's Lyric Pieces op. 38 no. 3, bar 11, v114 print
        // holdout): it moves with those notes, not with the gap.
        let anchored = |x: f32, y: f32| {
            ink.note_bounds.iter().any(|&(r, s, l, h, t, b)| {
                r == row
                    && s == staff
                    && x > l - SPACE
                    && x < h + SPACE
                    && y > t - 1.5 * SPACE
                    && y < b + 1.5 * SPACE
            })
        };
        let own_curve = |c: &Curve| {
            (c.first_staff == staff && c.last_staff == staff)
                || (c.written == (staff, staff)
                    && anchored(c.p[0], c.p[1])
                    && anchored(c.p[4], c.p[5]))
        };
        for _ in 0..=(acc.curves.len()
            + acc.note_bounds.len()
            + marks.placed.len()
            + acc.ink_obstacles.len())
        .min(256)
        {
            let previous = shift;
            for curve in ink
                .curves
                .iter()
                // Cross-staff slurs connect opposite sides of this gap. Pushing
                // a horizontal wedge beyond both endpoints makes staff spacing
                // diverge. Keep its authored lane; crossings remain reviewable.
                .filter(|c| c.row == row && own_curve(c))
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
            for &(r, s, l, h, t, b) in ink.note_bounds.iter().chain(&marks.placed) {
                if r == row
                    && s == staff
                    && left < h + CLEARANCE
                    && right > l - CLEARANCE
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
            // Beams and other drawn ink on the wedge's side of its staff: a wedge
            // drawn through a beam reads as part of it.
            for &(r, l, h, t, b) in ink.ink_obstacles.iter().chain(&ink.floating_obstacles) {
                if r == row
                    && (if under {
                        t >= rows.bottoms[row][staff] - 0.5 * SPACE
                    } else {
                        b <= rows.tops[row][staff] + 0.5 * SPACE
                    })
                    && nearest_staff(t, b) == staff
                    && left < h + CLEARANCE
                    && right > l - CLEARANCE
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
            let verses = acc.lyric_verses[row][staff];
            if under && verses > 0 {
                let lyric_bottom = rows.bottoms[row][staff]
                    + (geometry[row].lyric_baselines_u[staff]
                        + f32::from(verses - 1) * crate::render::lyric_verse_spacing_u()
                        + 0.25 * crate::render::print_lyric_font_size_u())
                        * SPACE;
                let lyric_top = rows.bottoms[row][staff]
                    + (geometry[row].lyric_baselines_u[staff]
                        - crate::render::print_lyric_ascent_u())
                        * SPACE;
                if top + shift - CLEARANCE < lyric_bottom && bottom + shift + CLEARANCE > lyric_top
                {
                    shift = lyric_bottom + CLEARANCE - top;
                }
            }
            if (shift - previous).abs() < 0.001 {
                break;
            }
        }
        // A wedge placed against cross-staff notes would follow them as the gap
        // grows, so reflow could never converge. Bound it by half the minimum
        // gap, a distance from its own staff that does not grow with the gap.
        // The bound starts from the staff's own ink under the wedge (beams of
        // high or low notes), which stays with its staff as the gap grows.
        let own_ink = ink
            .note_bounds
            .iter()
            .filter(|&&(r, s, l, h, ..)| {
                r == row && s == staff && left < h + CLEARANCE && right > l - CLEARANCE
            })
            .map(|&(.., t, b)| (t, b))
            .chain(
                ink.ink_obstacles
                    .iter()
                    .filter(|&&(r, l, h, t, b)| {
                        r == row
                            && nearest_staff(t, b) == staff
                            && left < h + CLEARANCE
                            && right > l - CLEARANCE
                    })
                    .map(|&(.., t, b)| (t, b)),
            )
            // Its own slurs too, which stay with the staff as the gap grows: a
            // bass arpeggio's slur rising past its notes was crossed by the wedge
            // over it, held at the notes' bound (Grieg, Lyric Pieces op. 38
            // no. 3, bar 11, v114 print holdout).
            .chain(
                ink.curves
                    .iter()
                    .filter(|c| c.row == row && c.first_staff != c.last_staff && own_curve(c))
                    .filter_map(|c| c.range(left - CLEARANCE, right + CLEARANCE)),
            );
        let (own_top, own_bottom) = own_ink.fold(
            (rows.tops[row][staff], rows.bottoms[row][staff]),
            |(lo, hi), (t, b)| (lo.min(t), hi.max(b)),
        );
        // A wedge resting on a beam joining the staves moves with it as the gap
        // grows, and the gap clears it: the bound does not apply.
        let floating = resting_on_gap_ink(
            (row, left, right, top + shift, bottom + shift),
            !under,
            rows.refs,
            rows.tops,
            rows.bottoms,
            &acc.gap_ink,
            &acc.upper_ink,
            &acc.lower_ink,
        )
        .is_some();
        if floating {
        } else if under && staff + 1 < rows.refs.len() && rows.refs[staff + 1].0 == start[0] {
            let limit = own_bottom + 0.5 * geometry[row].minimum_gaps_u[staff] * SPACE;
            if top + shift > limit {
                shift = limit - top;
            }
        } else if !under && staff > 0 && rows.refs[staff - 1].0 == start[0] {
            let limit = own_top - 0.5 * geometry[row].minimum_gaps_u[staff - 1] * SPACE;
            if bottom + shift < limit {
                shift = limit - bottom;
            }
        }
        acc.above[row][staff] =
            acc.above[row][staff].max((rows.tops[row][staff] - top - shift) / SPACE + 0.45);
        acc.below[row][staff] =
            acc.below[row][staff].max((bottom + shift - rows.bottoms[row][staff]) / SPACE + 0.45);
        marks
            .placed
            .push((row, staff, left, right, top + shift, bottom + shift));
        let element = match (&trimmed_path, hairpin.attribute("d")) {
            (Some(path), Some(original)) => svg[hairpin.range()].replacen(
                &format!("d=\"{original}\""),
                &format!("d=\"{path}\""),
                1,
            ),
            _ => svg[hairpin.range()].to_string(),
        };
        if shift.abs() > 0.001 {
            marks.replacements.push((hairpin.range(), format!("<g data-print-hairpin-shift=\"{shift}\" transform=\"translate(0 {shift})\">{element}</g>")));
        } else if trimmed_path.is_some() {
            marks.replacements.push((hairpin.range(), element));
        }
    }
    Ok(())
}

/// The fixed ink of one system, in the order it was collected.
#[derive(Default, Clone)]
struct RowInk {
    barlines: Vec<(usize, f32, f32, f32, f32)>,
    stems: Vec<(usize, usize, f32, f32, f32)>,
    note_bounds: Vec<(usize, usize, f32, f32, f32, f32)>,
    rolls: Vec<(usize, f32, f32, f32, f32)>,
    ink_obstacles: Vec<(usize, f32, f32, f32, f32)>,
    floating_obstacles: Vec<(usize, f32, f32, f32, f32)>,
    curves: Vec<Curve>,
}

impl RowInk {
    fn gather(acc: &PageInk, rows: &[usize]) -> IndexMap<Self> {
        let mut by_row: IndexMap<Self> = rows.iter().map(|&row| (row, Self::default())).collect();
        macro_rules! gather {
            ($($field:ident: |$ink:ident| $row:expr),*) => {
                $(for $ink in &acc.$field {
                    if let Some(target) = by_row.get_mut(&$row) {
                        target.$field.push($ink.clone());
                    }
                })*
            };
        }
        gather!(barlines: |ink| ink.0, stems: |ink| ink.0, note_bounds: |ink| ink.0,
            rolls: |ink| ink.0, ink_obstacles: |ink| ink.0, floating_obstacles: |ink| ink.0,
            curves: |ink| ink.row);
        by_row
    }
}

/// The ink of the systems a page's marks are checked against, gathered once so
/// that neither every mark nor every page passes over the whole score's.
pub(super) struct PageRowInk {
    by_row: IndexMap<RowInk>,
    rows: usize,
}

impl PageRowInk {
    /// `page_rows` are the systems set on the page, of `rows` in the score.
    pub(super) fn new(acc: &PageInk, page_rows: &[usize], rows: usize) -> Self {
        Self {
            by_row: RowInk::gather(acc, page_rows),
            rows,
        }
    }

    /// The ink of `row`, which may lie on another page when a mark reaches across.
    fn row(&mut self, acc: &PageInk, row: usize) -> Result<&RowInk, Error> {
        if row >= self.rows {
            return Err(Error::InvalidGeneratedGeometry);
        }
        if !self.by_row.contains_key(&row) {
            self.by_row.extend(RowInk::gather(acc, &[row]));
        }
        self.by_row.get(&row).ok_or(Error::InvalidGeneratedGeometry)
    }
}

pub(super) fn dashed_continuations(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    acc: &mut PageInk,
    marks: &mut PageMarks,
) -> Result<(), Error> {
    // A dashed line continuing a word ("cresc. - - -") is drawn from its note at a fixed
    // depth, which can run through notes the word itself was moved clear of. Continue it
    // from the word's placed middle instead, below any noteheads it passes over.
    // Lines whose word left its staff for the next one; their later systems follow.
    let mut handed_lines: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for line in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-dashes"))
    {
        let coordinate = |name: &str| {
            line.attribute(name)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or(Error::InvalidGeneratedGeometry)
        };
        let (x1, y1, x2) = (coordinate("x1")?, coordinate("y1")?, coordinate("x2")?);
        // The line belongs to its start note's staff; on a later system it has no word
        // of its own and continues at the side of the staff the word was written on.
        let staff_ref = |attribute: &str| match (
            line.attribute("data-part")
                .and_then(|v| v.parse::<usize>().ok()),
            line.attribute(attribute)
                .and_then(|v| v.parse::<usize>().ok()),
        ) {
            (Some(part), Some(source_staff)) => {
                rows.refs.iter().position(|r| *r == (part, source_staff))
            }
            _ => None,
        };
        let staff_of_line = staff_ref("data-staff");
        let above = line.attribute("data-print-above") == Some("true");
        // The line's own system, or else the one whose staff band lies nearest it.
        let drawn_row = line
            .attribute("data-row")
            .and_then(|v| v.parse::<usize>().ok());
        let row_of = |staff: Option<usize>| {
            staff.and_then(|staff| {
                (0..rows.tops.len())
                    .filter(|&r| staff < rows.tops[r].len() && drawn_row.is_none_or(|d| d == r))
                    .min_by(|&a, &b| {
                        let d = |r: usize| {
                            if y1 < rows.tops[r][staff] {
                                rows.tops[r][staff] - y1
                            } else {
                                (y1 - rows.bottoms[r][staff]).max(0.0)
                            }
                        };
                        d(a).total_cmp(&d(b))
                    })
                    .map(|row| (row, staff))
            })
        };
        let word_at = |at: Option<(usize, usize)>| {
            marks
                .words
                .iter()
                .zip(&marks.word_staves)
                .filter(|&(&(r, s, left, right, top, bottom), &written)| {
                    // Only a word on the line's own side of its staff: "accel." over
                    // a bar does not carry the "cresc." line written under it.
                    let staff_middle = (rows.tops[r][s] + rows.bottoms[r][s]) / 2.0;
                    ((top + bottom) / 2.0 < staff_middle) == above
                        && left < x1 + 12.0 * SPACE
                        && left < x2
                        && right > x1 - 4.0 * SPACE
                        && match at {
                            // A word handed below the next staff (v110 print
                            // holdout, Lutkin "The Lord bless you") still leads
                            // its line, which otherwise stayed in the gap and ran
                            // through the stems there.
                            Some(at) => (r, s) == at || (r, written) == at,
                            None => {
                                (top + bottom) / 2.0 > y1 - 6.0 * SPACE
                                    && (top + bottom) / 2.0 < y1 + 6.0 * SPACE
                            }
                        }
                })
                .min_by(|a, b| (x1 - a.0.2).abs().total_cmp(&(x1 - b.0.2).abs()))
                .map(|(word, _)| word)
        };
        let mut line_row = row_of(staff_of_line);
        let mut word = word_at(line_row);
        // A start note written across to the other staff: its word may stand there.
        if word.is_none() {
            let drawn = row_of(staff_ref("data-drawn-staff"));
            if let Some(found) = drawn.and_then(|at| word_at(Some(at))) {
                word = Some(found);
                line_row = drawn;
            }
        }
        let span_id = line.attribute("data-acorde-span-id").unwrap_or_default();
        if let (Some(&(_, word_staff, ..)), Some((_, line_staff))) = (word, line_row)
            && word_staff != line_staff
        {
            handed_lines.insert(span_id, word_staff);
        }
        let line_row = match (word, line_row, handed_lines.get(span_id)) {
            (None, Some((row, _)), Some(&handed)) if handed < rows.tops[row].len() => {
                Some((row, handed))
            }
            _ => line_row,
        };
        let (row, staff, mut start, middle) = match (word, line_row) {
            (Some(&(row, staff, _, right, top, bottom)), _) => {
                (row, staff, right + 0.5 * SPACE, (top + bottom) / 2.0)
            }
            (None, Some((row, staff))) => {
                let middle = if above {
                    rows.tops[row][staff] - 2.0 * SPACE
                } else {
                    rows.bottoms[row][staff] + 2.0 * SPACE
                };
                (row, staff, x1, middle)
            }
            (None, None) => continue,
        };
        // Ink hanging from the staff on the line's side (staccato dots, accents) is
        // passed under or over as noteheads are.
        let (staff_top, staff_bottom) = (rows.tops[row][staff], rows.bottoms[row][staff]);
        let hanging = acc
            .ink_obstacles
            .iter()
            .filter(|&&(r, l, h, t, b)| {
                r == row
                    && h > start
                    && l < x2
                    && if middle > staff_bottom {
                        t < middle && b > staff_top
                    } else {
                        b > middle && t < staff_bottom
                    }
            })
            .map(|&(_, l, h, t, b)| (row, staff, l, h, t, b));
        let y = if middle > staff_bottom {
            acc.note_bounds
                .iter()
                .copied()
                .filter(|&(r, s, l, h, _, _)| r == row && s == staff && h > start && l < x2)
                .chain(hanging)
                .map(|(.., b)| b + 0.5 * SPACE)
                .fold(middle, f32::max)
        } else {
            acc.note_bounds
                .iter()
                .copied()
                .filter(|&(r, s, l, h, _, _)| r == row && s == staff && h > start && l < x2)
                .chain(hanging)
                .map(|(.., t, _)| t - 0.5 * SPACE)
                .fold(middle, f32::min)
        };
        // A line continuing on a later system has no word to stay level with; it
        // passes clear of the beams and tuplet brackets there, not through them.
        let y = if word.is_none() {
            let clear_of = |y: f32| {
                acc.ink_obstacles
                    .iter()
                    .map(|&(r, l, h, t, b)| (r, l, h, t, b))
                    .chain(
                        acc.tuplet_bounds
                            .iter()
                            .filter(|&&(_, s, ..)| s == staff)
                            .map(|&(r, _, l, h, t, b)| (r, l, h, t, b)),
                    )
                    .filter(|&(r, l, h, t, b)| {
                        r == row
                            && h > start
                            && l < x2
                            && t < y + 0.3 * SPACE
                            && b > y - 0.3 * SPACE
                    })
                    .map(|(.., t, b)| (t, b))
                    .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
            };
            let mut y = y;
            for _ in 0..8 {
                match clear_of(y) {
                    Some((_, bottom)) if middle > staff_bottom => y = bottom + 0.5 * SPACE,
                    Some((top, _)) if middle <= staff_bottom => y = top - 0.5 * SPACE,
                    _ => break,
                }
            }
            y
        } else {
            y
        };
        // Other words at that height ("cresc. sosten. - - -") come before the line;
        // one further on ends it.
        let mut end = x2;
        let others: Vec<_> = marks
            .placed
            .iter()
            .filter(|&&(r, _, l, h, t, b)| {
                r == row && t < y + 0.2 * SPACE && b > y - 0.2 * SPACE && h > start && l < end
            })
            .collect();
        // A line level with a lyric row (an upper staff's syllables over the word's
        // staff) stops before the next syllable, hyphen or melisma line.
        let mut others: Vec<(f32, f32)> = others.iter().map(|o| (o.2, o.3)).collect();
        others.extend(
            acc.lyric_ink
                .iter()
                .chain(&acc.lyric_lines)
                .filter(|&&(r, l, h, t, b)| {
                    r == row && t < y + 0.3 * SPACE && b > y - 0.3 * SPACE && h > start && l < end
                })
                .map(|&(_, l, h, _, _)| (l, h)),
        );
        others.sort_by(|a, b| a.0.total_cmp(&b.0));
        for &(l, h) in &others {
            if h <= start || l >= end {
                continue;
            }
            if l < start + 3.0 * SPACE {
                start = h + 0.5 * SPACE;
            } else {
                end = l - 0.5 * SPACE;
            }
        }
        if end - start < SPACE {
            // The word already says it; a line too short to read is left out.
            marks.replacements.push((line.range(), String::new()));
            continue;
        }
        // The line stays level with its word; a stem hanging through that height
        // (a lower voice's down-stem) interrupts it rather than being crossed, as
        // does a beam or tuplet bracket there.
        let mut blocked: Vec<(f32, f32)> = acc
            .stems
            .iter()
            .filter(|&&(r, s, x, top, bottom)| {
                r == row && s == staff && x > start && x < end && top < y && bottom > y
            })
            // A flag hangs to the right of its stem.
            .map(|&(.., x, _, _)| (x - 0.4 * SPACE, x + 1.2 * SPACE))
            .collect();
        blocked.extend(
            acc.ink_obstacles
                .iter()
                .map(|&(r, l, h, t, b)| (r, l, h, t, b))
                .chain(
                    acc.tuplet_bounds
                        .iter()
                        .filter(|&&(_, s, ..)| s == staff)
                        .map(|&(r, _, l, h, t, b)| (r, l, h, t, b)),
                )
                .filter(|&(r, l, h, t, b)| {
                    r == row && h > start && l < end && t < y + 0.2 * SPACE && b > y - 0.2 * SPACE
                })
                .map(|(_, l, h, _, _)| (l - 0.4 * SPACE, h + 0.4 * SPACE)),
        );
        blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut segments = Vec::new();
        let mut from = start;
        for (l, h) in blocked {
            if l - from >= 0.5 * SPACE {
                segments.push((from, l.min(end)));
            }
            from = from.max(h);
        }
        if end - from >= 0.5 * SPACE {
            segments.push((from, end));
        }
        segments.retain(|&(a, b)| b - a >= 0.5 * SPACE);
        let attribute = |name: &str| line.attribute(name).unwrap_or_default();
        let moved: String = segments
                .iter()
                .map(|&(start, end)| {
                    format!(
                        "<line class=\"acorde-dashes\" data-acorde-span-id=\"{}\" x1=\"{start:.2}\" y1=\"{y:.2}\" x2=\"{end:.2}\" y2=\"{y:.2}\" stroke=\"{}\" stroke-width=\"{}\" stroke-dasharray=\"{}\"/>",
                        crate::render::escape_xml(attribute("data-acorde-span-id")),
                        attribute("stroke"),
                        attribute("stroke-width"),
                        attribute("stroke-dasharray"),
                    )
                })
                .collect();
        marks.replacements.push((line.range(), moved));
    }
    Ok(())
}

pub(super) fn reserve_placed_ink(rows: &Rows<'_>, acc: &mut PageInk, marks: &mut PageMarks) {
    for &ink in &marks.placed {
        // A mark resting on ink that moves with a gap, rather than on its staff or
        // the staff's own ink, moves with it: the gap grows to clear it instead.
        let (row, staff, mut left, mut right, mut top, mut bottom) = ink;
        // An analysis label in the gap between two staves does not share a line
        // with the other staff's tuplet digits beside it, where "viio6 3" read as
        // "viio63" (v56 print holdout, a Presto with Roman-numeral analysis): it
        // reserves across them, so the gap stacks the label beyond the digits.
        if marks.analysis_ink.contains(&ink) {
            let over = bottom <= rows.tops[row][staff];
            for ((r, s, l, h, t, b), reach) in marks
                .tuplet_ink
                .iter()
                .map(|&ink| (ink, 2.0 * SPACE))
                .chain(
                    marks
                        .words
                        .iter()
                        .map(|&ink| (ink, WORD_BESIDE_LABEL_U * SPACE)),
                )
            {
                let facing = if over {
                    s + 1 == staff && t >= rows.bottoms[row][s]
                } else {
                    s == staff + 1 && b <= rows.tops[row][s]
                };
                if r == row && facing && left < h + reach && right > l - reach {
                    left = left.min(l);
                    right = right.max(h);
                    // It keeps its own height clear of its staff.
                    if over {
                        top = top.min(rows.tops[row][staff] - CLEARANCE - (bottom - top));
                    } else {
                        bottom = bottom.max(rows.bottoms[row][staff] + CLEARANCE + (bottom - top));
                    }
                }
            }
        }
        let ink = (row, staff, left, right, top, bottom);
        // Under its staff a mark rests on the ink above it; over it, on the ink below.
        let on_below = (top + bottom) / 2.0 < rows.tops[row][staff];
        if let Some((u, f)) = resting_on_gap_ink(
            (row, left, right, top, bottom),
            on_below,
            rows.refs,
            rows.tops,
            rows.bottoms,
            &acc.gap_ink,
            &acc.upper_ink,
            &acc.lower_ink,
        ) {
            acc.gap_ink.push((row, u, left, right, top, f, bottom, f));
        } else {
            reserve_ink(
                &mut acc.upper_ink,
                &mut acc.lower_ink,
                rows.tops,
                rows.bottoms,
                ink,
            );
        }
    }
    for &ink in &marks.dash_ink {
        reserve_ink(
            &mut acc.upper_ink,
            &mut acc.lower_ink,
            rows.tops,
            rows.bottoms,
            ink,
        );
    }
}

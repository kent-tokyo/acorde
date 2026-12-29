//! Places marks against the final curves of one page, after the ink is collected.
use super::Curve;
use super::IndexMap;
use super::collect::{PageInk, Rows, is_drawn_trill};
use super::*;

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

pub(super) fn page_text(
    doc: &roxmltree::Document<'_>,
    svg: &str,
    rows: &Rows<'_>,
    geometry: &mut [MeasuredRowGeometry],
    acc: &mut PageInk,
    marks: &mut PageMarks,
    page_ink: &mut PageRowInk,
) -> Result<(), Error> {
    for text in doc.descendants().filter(|n| {
        (n.has_tag_name("text")
            || n.attribute("class") == Some("acorde-dynamic")
            || is_drawn_trill(n))
            && n.attribute("class").is_some_and(|c| {
                c.starts_with("acorde-measure-text")
                    || c.starts_with("acorde-articulation")
                    || matches!(
                        c,
                        "acorde-dynamic"
                            | "acorde-chord-symbol"
                            | "acorde-measure-number"
                            | "acorde-fingering"
                            | "acorde-technique-text"
                    )
            })
    }) {
        let Some(owner) = (text.attribute("class") == Some("acorde-measure-number"))
            .then_some(text)
            .or_else(|| {
                text.ancestors()
                    .find(|n| n.attribute("data-acorde-kind") == Some("measure"))
            })
        else {
            continue;
        };
        let p = index(owner, "data-part")?;
        let s = index(owner, "data-staff")?;
        let m = index(owner, "data-measure")?;
        let mut staff = rows
            .refs
            .iter()
            .position(|r| *r == (p, s))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        if let Some(address) = text.ancestors().find_map(|n| {
            n.attribute("data-print-note-addr")
                .or_else(|| n.attribute("data-note-addr"))
        }) {
            let address = address
                .split(':')
                .map(str::parse::<usize>)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| Error::InvalidGeneratedGeometry)?;
            if let [part, source_staff, measure, voice, note] = address.as_slice()
                && let Some(target) = rows
                    .score
                    .parts
                    .get(*part)
                    .and_then(|p| p.staves.get(*source_staff))
                    .and_then(|s| s.measures.get(*measure))
                    .and_then(|m| m.voices.get(*voice))
                    .and_then(|v| v.get(*note))
                    .and_then(|n| n.cross_staff.as_ref())
                    .map(|c| c.target_staff)
            {
                staff = rows
                    .refs
                    .iter()
                    .position(|r| *r == (*part, target))
                    .ok_or(Error::InvalidGeneratedGeometry)?;
            }
        }
        let row = *rows
            .row_for_measure
            .get(&m)
            .ok_or(Error::InvalidGeneratedGeometry)?;
        // Each word is checked against its own system's ink only.
        let row_ink = page_ink.row(acc, row)?;
        let number = |name: &str| {
            text.attribute(name)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or(Error::InvalidGeneratedGeometry)
        };
        let is_glyph = text.has_tag_name("g");
        let x = number(if is_glyph { "data-x" } else { "x" })?;
        let original_y = number(if is_glyph { "data-baseline" } else { "y" })?;
        let mut metrics = if is_glyph {
            crate::TextRunMetrics {
                advance_mm: 0.0,
                left_mm: number("data-print-left")? - x,
                right_mm: number("data-print-right")? - x,
                top_mm: number("data-print-top")? - original_y,
                bottom_mm: number("data-print-bottom")? - original_y,
                has_ink: true,
                glyph_count: 1,
                cluster_count: 1,
            }
        } else {
            rows.font
                .measure(text.text().unwrap_or(""), number("font-size")?)?
        };
        if let Some(shape @ ("rectangle" | "square")) = text.attribute("data-acorde-enclosure") {
            let size = number("font-size")?;
            let slant = if matches!(text.attribute("font-style"), Some("italic" | "oblique")) {
                -0.212_556_56
            } else {
                0.0
            };
            let (left, top, right, bottom) = crate::font_metrics::text_enclosure_bounds(
                &metrics,
                size,
                slant,
                shape == "square",
                0.18,
            );
            metrics.left_mm = left;
            metrics.top_mm = top;
            metrics.right_mm = right;
            metrics.bottom_mm = bottom;
        }
        // A fingering on a grace note is drawn inside the note's scaled
        // group: place it in page coordinates and undo the scale on output.
        let scale = note_scale(text);
        let (x, original_y) = match scale {
            Some((cx, cy, k)) => {
                metrics.advance_mm *= k;
                metrics.left_mm *= k;
                metrics.right_mm *= k;
                metrics.top_mm *= k;
                metrics.bottom_mm *= k;
                (cx + (x - cx) * k, cy + (original_y - cy) * k)
            }
            None => (x, original_y),
        };
        let local = scale.map_or(1.0, |(.., k)| k);
        let anchor = match text.attribute("text-anchor") {
            Some("middle") => metrics.advance_mm / 2.0,
            Some("end") => metrics.advance_mm,
            _ => 0.0,
        };
        let (mut left, mut right) = (x - anchor + metrics.left_mm, x - anchor + metrics.right_mm);
        let mark = text
            .next_siblings()
            .skip(1)
            .find(|n| n.is_element())
            .filter(|n| {
                matches!(
                    n.attribute("class"),
                    Some("acorde-metronome" | "acorde-navigation-sign" | "acorde-string-number")
                )
            });
        if let Some(mark) = mark {
            let value = |name: &str| {
                mark.attribute(name)
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .ok_or(Error::InvalidGeneratedGeometry)
            };
            left = left.min(value("data-print-left")?);
            right = right.max(value("data-print-right")?);
            metrics.top_mm = metrics.top_mm.min(value("data-print-top")? - original_y);
            metrics.bottom_mm = metrics
                .bottom_mm
                .max(value("data-print-bottom")? - original_y);
        }
        let row_left = rows
            .system_insets_mm
            .get(row)
            .copied()
            .ok_or(Error::InvalidGeneratedGeometry)?
            * 4.0;
        // A bar number set beside a system's first staff sits in the margin
        // before the system's inset on purpose; pulling it in to the inset
        // put it on the clef.
        let mut minimum_left = if text.attribute("class") == Some("acorde-measure-number") {
            0.0
        } else {
            row_left + 0.25 * SPACE
        };
        if matches!(
            text.attribute("data-acorde-enclosure"),
            Some("rectangle" | "square")
        ) && !text.attribute("class").is_some_and(|class| {
            class
                .split_whitespace()
                .any(|part| part == "acorde-measure-text-rehearsal-mark")
        }) && let Some(measure_left) = owner
            .attribute("data-print-measure-left")
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            && (left + right) / 2.0 < measure_left
        {
            // A boxed direction whose center falls before its own
            // barline can read as applying to the previous measure. Keep
            // its authored offset when it already points into this measure.
            minimum_left = minimum_left.max(measure_left + 0.25 * SPACE);
        }
        // A word placed inside its own bar is not moved sideways into an earlier one
        // to find room, where it would read as that bar's ("à voir" carried two bars
        // back to a system's start in Debussy's Tarentelle); it clears vertically.
        let own_bar_left = owner
            .attribute("data-print-measure-left")
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite() && left >= *v);
        let row_minimum_left = minimum_left;
        if let Some(bar_left) = own_bar_left
            && text
                .attribute("class")
                .is_some_and(|class| class.starts_with("acorde-measure-text"))
        {
            minimum_left = minimum_left.max(bar_left);
        }
        if right - left > rows.row_widths[row] - minimum_left - 0.25 * SPACE {
            minimum_left = row_minimum_left;
        }
        if right - left > rows.row_widths[row] - minimum_left - 0.25 * SPACE {
            return Err(Error::DirectionTooWide);
        }
        let mut shift_x = (rows.row_widths[row] - 0.25 * SPACE - right)
            .min(0.0)
            .max(minimum_left - left);
        left += shift_x;
        right += shift_x;
        let mut y = original_y;
        let mut under = original_y > rows.bottoms[row][staff];
        let written_staff = staff;
        if text.attribute("class") == Some("acorde-fingering") {
            // Start next to the owning staff instead of carrying the screen
            // renderer's fixed five-space note offset into a crowded score.
            // The following pass clears actual notes, stems and other marks.
            y = if under {
                rows.bottoms[row][staff] + CLEARANCE - metrics.top_mm
            } else {
                rows.tops[row][staff] - CLEARANCE - metrics.bottom_mm
            };
        }
        if text.attribute("class") == Some("acorde-dynamic") {
            // A note may keep its voice address while moving to another staff.
            // A dynamic inside that staff follows its physical note, not the voice's staff.
            for (candidate, &(part, _)) in rows.refs.iter().enumerate() {
                if part == p
                    && original_y + metrics.bottom_mm > rows.tops[row][candidate]
                    && original_y + metrics.top_mm < rows.bottoms[row][candidate]
                {
                    // A dynamic of one staff reaching into its neighbour stays in
                    // the gap between them, not on the neighbour's far side.
                    under = match candidate.cmp(&staff) {
                        std::cmp::Ordering::Less => true,
                        std::cmp::Ordering::Greater => false,
                        std::cmp::Ordering::Equal => {
                            original_y
                                > (rows.tops[row][candidate] + rows.bottoms[row][candidate]) / 2.0
                        }
                    };
                    staff = candidate;
                    y = if under {
                        rows.bottoms[row][staff] + CLEARANCE - metrics.top_mm
                    } else {
                        rows.tops[row][staff] - CLEARANCE - metrics.bottom_mm
                    };
                    break;
                }
            }
        }
        // A dynamic authored under a sung staff sits between the staff and
        // its lyrics, as engravers set it: restart it next to the staff and
        // lower the row's lyric line below it instead of displacing syllables.
        let reserve_lyrics = text.attribute("class") == Some("acorde-dynamic")
            && under
            && acc.lyric_verses[row][staff] > 0;
        if reserve_lyrics {
            y = rows.bottoms[row][staff] + CLEARANCE - metrics.top_mm;
        }
        let mut lyric_flipped = false;
        let mut staff_scoped_text = text
            .attribute("class")
            .is_some_and(|class| class.starts_with("acorde-measure-text"))
            && !under
            && staff > 0
            && rows.refs[staff - 1].0 == p;
        let between_own_staves = staff_scoped_text;
        // A text ornament ("tr") stays with its note: in a gap too narrow for
        // it the gap opens, rather than the mark escaping past the next staff
        // (a lower voice's trill in Bach's French Suite no. 1, Gigue, bar 2,
        // was set under the bass staff).
        let ornament = text
            .attribute("class")
            .is_some_and(|c| c.contains("acorde-trill") || c.contains("acorde-ornament"))
            // So do a fingering and a chord symbol.
            || matches!(
                text.attribute("class"),
                Some("acorde-fingering" | "acorde-chord-symbol")
            );
        // A chord symbol between the staves of its instrument marks its own beat: in a
        // gap too narrow for it the gap opens, rather than the name moving beside the
        // ink of the staff above.
        let gap_chord = text.attribute("class") == Some("acorde-chord-symbol")
            && !under
            && staff > 0
            && rows.refs[staff - 1].0 == p;
        // A fingering stands over its own note, never beside another mark's.
        let fingering = text.attribute("class") == Some("acorde-fingering");
        // A dynamic set above the lower staff of its instrument, or moved into the
        // gap from below it, belongs to the lower staff: it opens the gap instead
        // of escaping past either staff (a bass "p" was set over the treble staff,
        // beside its tempo word, in Beethoven's Sonata no. 1, finale, bar 1).
        let gap_dynamic = text.attribute("class") == Some("acorde-dynamic")
            && if under {
                staff < written_staff
            } else {
                staff > 0 && rows.refs[staff - 1].0 == p
            };
        // A pedal sign marks the beat it is written at: carried sideways past a
        // beam to the next free lane it pressed or released the pedal a bar
        // later ("Ped." set two beats late and stacked under the next one in
        // Hensel's "Nachtwanderer", bar 13). It moves aside a little at most,
        // and otherwise clears the ink vertically.
        // A trill stays over its note likewise.
        let drawn_trill = is_drawn_trill(&text);
        let pedal_sign = text
            .attribute("class")
            .is_some_and(|c| c.contains("acorde-measure-text-technique"))
            && matches!(text.text().map(str::trim), Some("Ped." | "*" | "* Ped."));
        // Set once a neighbouring staff's slur leaves a chord symbol no free
        // height: it then looks for a lane beside the slur as well.
        let mut beside_neighbour_slur = false;
        // The end of the dashed line this word starts, if any.
        let dash_end = text
            .attribute("class")
            .is_some_and(|c| c.contains("acorde-measure-text-expression"))
            .then(|| {
                marks
                    .dash_lines
                    .iter()
                    .filter(|&&(part, source_staff, above, line_row, x1, _, y1)| {
                        part == p
                            && source_staff == s
                            && above != under
                            && line_row == row
                            && left < x1 + 12.0 * SPACE
                            && right > x1 - 4.0 * SPACE
                            && (y1 - original_y).abs() < 6.0 * SPACE
                    })
                    .map(|&(.., x2, _)| x2)
                    .reduce(f32::max)
            })
            .flatten();
        for _ in
            0..=(acc.curves.len() + marks.placed.len() + acc.note_bounds.len() + acc.rolls.len())
                .min(256)
        {
            let previous = y;
            let previous_staff = staff;
            let width = right - left;
            // Key signatures and other fixed ink also close a lane: a word moved to a
            // system's start must not land on its signature.
            let mut blocked: Vec<_> = row_ink
                .rolls
                .iter()
                .chain(&row_ink.ink_obstacles)
                .filter(|&&(r, _, _, t, b)| {
                    r == row
                        && y + metrics.bottom_mm + CLEARANCE > t
                        && y + metrics.top_mm - CLEARANCE < b
                })
                .map(|&(_, l, r, _, _)| (l - width - CLEARANCE, r + CLEARANCE))
                .collect();
            // A mark placed for the neighbouring staff of the instrument in the gap
            // they share closes its lane too: a lower staff's "p" written above it and
            // an upper staff's label below it otherwise met at one beat (Pergolesi,
            // "Eja mater fons amoris").
            for &(r, s, l, h, top, bottom) in &marks.placed {
                if r == row
                    && rows.refs[s].0 == p
                    && ((under && s == staff + 1 && bottom <= rows.tops[row][s])
                        || (!under && s + 1 == staff && top >= rows.bottoms[row][s]))
                    && y + metrics.bottom_mm + CLEARANCE > top
                    && y + metrics.top_mm - CLEARANCE < bottom
                {
                    blocked.push((l - width - CLEARANCE, h + CLEARANCE));
                }
            }
            // A word between the staves of its instrument that fits in its own bar
            // keeps to it sideways too: a "rit:" pushed by the stems after its beat
            // over the barline read as the next bar's, set against its "p dolce"
            // (Lehmann, "When Love is Kind"). Without a lane there it clears
            // vertically.
            if between_own_staves
                && let Some(bar_left) = own_bar_left
                && let Some(next_bar) = row_ink
                    .barlines
                    .iter()
                    .filter(|&&(r, l, ..)| r == row && l > bar_left + CLEARANCE)
                    .map(|&(_, l, ..)| l)
                    .min_by(f32::total_cmp)
                && next_bar - bar_left > width + 2.0 * CLEARANCE
            {
                blocked.push((next_bar - width - CLEARANCE, f32::INFINITY));
            }
            let mut unbarred_blocked = blocked.clone();
            for &(bar_row, bar_left, bar_right, bar_top, bar_bottom) in &row_ink.barlines {
                if bar_row == row
                    && y + metrics.bottom_mm + CLEARANCE > bar_top
                    && y + metrics.top_mm - CLEARANCE < bar_bottom
                {
                    blocked.push((bar_left - width - CLEARANCE, bar_right + CLEARANCE));
                }
            }
            for curve in row_ink.curves.iter().filter(|c| {
                c.row == row
                    && ((c.first_staff != c.last_staff
                        && c.first_staff <= staff
                        && staff <= c.last_staff)
                        || (beside_neighbour_slur
                            && c.first_staff == c.last_staff
                            && rows.refs[c.first_staff].0 == p
                            && if under {
                                c.first_staff == staff + 1
                            } else {
                                c.last_staff + 1 == staff
                            }))
            }) {
                for segment in 0..32 {
                    let a = curve.p[0] + (curve.p[4] - curve.p[0]) * segment as f32 / 32.0;
                    let b = curve.p[0] + (curve.p[4] - curve.p[0]) * (segment + 1) as f32 / 32.0;
                    if let Some((top, bottom)) = curve.range(a.min(b), a.max(b))
                        && y + metrics.bottom_mm + CLEARANCE > top
                        && y + metrics.top_mm - CLEARANCE < bottom
                    {
                        let lane = (a.min(b) - width - CLEARANCE, a.max(b) + CLEARANCE);
                        blocked.push(lane);
                        unbarred_blocked.push(lane);
                    }
                }
            }
            let ordinary_blocked = blocked.clone();
            if staff_scoped_text {
                // Text held to its staff cannot stack over a direction already
                // placed there, so it takes a free lane beside it.
                // Between two staves of one instrument, directions placed for
                // either staff share the lane.
                // Side by side, two directions keep a word space between them.
                for &(r, s, l, h, top, bottom) in &marks.placed {
                    if r == row
                        && (s == staff || s + 1 == staff)
                        && y + metrics.bottom_mm + CLEARANCE > top
                        && y + metrics.top_mm - CLEARANCE < bottom
                    {
                        blocked.push((l - width - SPACE, h + SPACE));
                    }
                }
                for &(r, s, x, top, bottom) in &row_ink.stems {
                    if r == row
                        && s == staff
                        && y + metrics.bottom_mm + CLEARANCE > top
                        && y + metrics.top_mm - CLEARANCE < bottom
                    {
                        blocked.push((x - width - CLEARANCE, x + CLEARANCE));
                    }
                }
            }
            let next = crate::render::nearest_text_gap(
                left,
                minimum_left,
                rows.row_widths[row] - 0.25 * SPACE - width,
                blocked,
            )
            .or_else(|| {
                // Keep the former outward escape when no horizontal lane exists.
                // This remains a known placement limitation for crowded scores.
                staff_scoped_text = false;
                crate::render::nearest_text_gap(
                    left,
                    minimum_left,
                    rows.row_widths[row] - 0.25 * SPACE - width,
                    ordinary_blocked,
                )
            })
            .or_else(|| {
                // A direction wider than every bar it overlaps (a long
                // tempo caption pushed between the staves of a dense
                // system) may cross barlines, as engraved captions do,
                // instead of failing the whole score.
                crate::render::nearest_text_gap(
                    left,
                    minimum_left,
                    rows.row_widths[row] - 0.25 * SPACE - width,
                    unbarred_blocked,
                )
            });
            let next = next.filter(|&next| {
                let shift = (next - left).abs();
                (!pedal_sign || shift <= 1.5 * SPACE)
                    && (!drawn_trill || shift <= 0.5 * SPACE)
                    && (!fingering || shift <= 0.001)
                    && (!gap_chord || beside_neighbour_slur || shift <= SPACE)
            });
            if let Some(next) = next {
                shift_x += next - left;
                left = next;
                right = left + width;
            } else {
                // Every lane at this height crosses a cross-staff curve or an
                // arpeggio, as a slur spanning a whole piano system does. Clear
                // that ink vertically at the authored position instead of
                // failing the score.
                let before = y;
                let mut obstacles: Vec<(f32, f32)> = row_ink
                    .rolls
                    .iter()
                    .filter(|&&(r, l, h, _, _)| {
                        r == row && left < h + CLEARANCE && right > l - CLEARANCE
                    })
                    .map(|&(_, _, _, t, b)| (t, b))
                    .collect();
                obstacles.extend(
                    row_ink
                        .curves
                        .iter()
                        .filter(|c| {
                            c.row == row
                                && c.first_staff != c.last_staff
                                && c.first_staff <= staff
                                && staff <= c.last_staff
                        })
                        .filter_map(|c| c.range(left - CLEARANCE, right + CLEARANCE)),
                );
                // Take the nearer side, so a direction below the lowest staff
                // is not pushed off the page when room exists above the curve.
                let clear = |downward: bool| {
                    let mut sorted = obstacles.clone();
                    sorted.sort_by(|a, b| {
                        if downward {
                            a.0.total_cmp(&b.0)
                        } else {
                            b.1.total_cmp(&a.1)
                        }
                    });
                    let mut y = before;
                    for (top, bottom) in sorted {
                        if y + metrics.bottom_mm + CLEARANCE > top
                            && y + metrics.top_mm - CLEARANCE < bottom
                        {
                            y = if downward {
                                bottom + CLEARANCE - metrics.top_mm
                            } else {
                                top - CLEARANCE - metrics.bottom_mm
                            };
                        }
                    }
                    y
                };
                let (down, up) = (clear(true), clear(false));
                // With no curve or roll in its way, the lane is closed by
                // notes, stems or other directions: keep the authored
                // position and let the vertical passes below clear that ink.
                if (down - before).abs() >= 0.001 || (up - before).abs() >= 0.001 {
                    under = (down - before).abs() <= (before - up).abs();
                    y = if under { down } else { up };
                    continue;
                }
            }
            // A slur of the neighbouring staff of the same instrument that sags
            // into the lane between them (an upper-staff slur under its notes)
            // is cleared on the nearer side that meets no other slur there.
            let lane_curves: Vec<(f32, f32, bool)> = row_ink
                .curves
                .iter()
                .filter(|c| {
                    c.row == row
                        && rows.refs[c.first_staff].0 == p
                        && ((c.first_staff <= staff && staff <= c.last_staff)
                            || (c.first_staff == c.last_staff
                                && if under {
                                    c.first_staff == staff + 1
                                } else {
                                    c.last_staff + 1 == staff
                                }))
                })
                .filter_map(|c| {
                    c.range(left - CLEARANCE, right + CLEARANCE)
                        .map(|(low, high)| {
                            (
                                low,
                                high,
                                c.first_staff == c.last_staff && c.first_staff != staff,
                            )
                        })
                })
                .collect();
            let hits = |y: f32, (low, high): (f32, f32)| {
                y + metrics.bottom_mm + CLEARANCE > low && y + metrics.top_mm - CLEARANCE < high
            };
            if let Some(&(low, high, _)) = lane_curves.iter().find(|&&(low, high, neighbour)| {
                // Only ink actually crossed counts; a curve merely within the
                // clearance of the mark leaves it where it was placed.
                neighbour && y + metrics.bottom_mm > low && y + metrics.top_mm < high
            }) {
                // The mark stays in the lane: it never crosses to the far side of
                // the neighbouring staff's slur beyond that staff's edge. Reaching a
                // little past the edge is allowed; the gap then grows to clear it.
                let in_lane = |candidate: f32| {
                    if under {
                        candidate + metrics.bottom_mm <= rows.tops[row][staff + 1] + 2.0 * SPACE
                    } else {
                        candidate + metrics.top_mm >= rows.bottoms[row][staff - 1] - 2.0 * SPACE
                    }
                };
                // Nor may it land on its own staff's notes, stems, marks placed there
                // or other fixed ink, which would push it straight back.
                let across = |l: f32, h: f32| left < h + CLEARANCE && right > l - CLEARANCE;
                let notes: Vec<(f32, f32)> = row_ink
                    .note_bounds
                    .iter()
                    .chain(&marks.placed)
                    .filter(|&&(r, s, l, h, _, _)| r == row && s == staff && across(l, h))
                    .map(|&(.., t, b)| (t, b))
                    .chain(
                        row_ink
                            .ink_obstacles
                            .iter()
                            .chain(&row_ink.floating_obstacles)
                            .filter(|&&(r, l, h, _, _)| r == row && across(l, h))
                            .map(|&(.., t, b)| (t, b)),
                    )
                    .chain(
                        row_ink
                            .stems
                            .iter()
                            .filter(|&&(r, s, x, _, _)| r == row && s == staff && across(x, x))
                            .map(|&(.., t, b)| (t, b)),
                    )
                    .collect();
                let off_staff = |candidate: f32| {
                    if under {
                        candidate + metrics.top_mm - CLEARANCE >= rows.bottoms[row][staff]
                    } else {
                        candidate + metrics.bottom_mm + CLEARANCE <= rows.tops[row][staff]
                    }
                };
                let free = |candidate: f32| {
                    in_lane(candidate)
                        && off_staff(candidate)
                        && lane_curves
                            .iter()
                            .map(|&(l, h, _)| (l, h))
                            .chain(notes.iter().copied())
                            .all(|range| !hits(candidate, range))
                };
                let up = low - CLEARANCE - metrics.bottom_mm;
                let down = high + CLEARANCE - metrics.top_mm;
                let mut options = [up, down];
                options.sort_by(|a, b| (a - y).abs().total_cmp(&(b - y).abs()));
                if let Some(&clear) = options.iter().find(|&&candidate| free(candidate)) {
                    y = clear;
                } else if !beside_neighbour_slur
                    && text.attribute("class") == Some("acorde-chord-symbol")
                {
                    beside_neighbour_slur = true;
                    continue;
                }
            }
            for curve in row_ink
                .curves
                .iter()
                .filter(|c| c.row == row && c.first_staff == staff && c.last_staff == staff)
            {
                if let Some((low, high)) = curve.range(left - CLEARANCE, right + CLEARANCE)
                    && y + metrics.bottom_mm + CLEARANCE > low
                    && y + metrics.top_mm - CLEARANCE < high
                {
                    y = if under {
                        high + CLEARANCE - metrics.top_mm
                    } else {
                        low - CLEARANCE - metrics.bottom_mm
                    };
                }
            }
            let analysis = text.attribute("class") == Some("acorde-chord-symbol");
            // A label beside a tuplet digit of its own or the neighbouring
            // staff moves past the digit, away from the digit's staff, so the
            // two never share a line; the gap reservation below then makes
            // room for both.
            // Words of the neighbouring staff in the same gap ("cresc." under
            // the upper staff beside "V/VII" over the lower one, read as
            // "V/VIIcresc." in the v61 print holdout) are passed the same way.
            let facing_words = marks
                .words
                .iter()
                .filter(|&&(_, s, ..)| s != staff)
                .map(|&ink| (ink, WORD_BESIDE_LABEL_U * SPACE));
            for ((r, s, l, h, t, b), reach) in marks
                .tuplet_ink
                .iter()
                .map(|&ink| (ink, 2.0 * SPACE))
                .chain(facing_words)
                .filter(|_| analysis)
            {
                let digit_under = t >= rows.bottoms[row][s];
                let digit_over = b <= rows.tops[row][s];
                let near =
                    s == staff || (digit_under && s + 1 == staff) || (digit_over && s == staff + 1);
                if r == row
                    && near
                    && (digit_under || digit_over)
                    && left < h + reach
                    && right > l - reach
                    && y + metrics.bottom_mm > t - CLEARANCE
                    && y + metrics.top_mm < b + CLEARANCE
                {
                    y = if digit_under {
                        b + CLEARANCE - metrics.top_mm
                    } else {
                        t - CLEARANCE - metrics.bottom_mm
                    };
                }
            }
            for &(r, s, l, h, t, b) in marks
                .placed
                .iter()
                .chain(&row_ink.note_bounds)
                .chain(&acc.rest_bounds)
            {
                if r == row
                    && s == staff
                    && left < h + CLEARANCE
                    && right > l - CLEARANCE
                    && y + metrics.bottom_mm > t - CLEARANCE
                    && y + metrics.top_mm < b + CLEARANCE
                {
                    y = if under {
                        b + CLEARANCE - metrics.top_mm
                    } else {
                        t - CLEARANCE - metrics.bottom_mm
                    };
                }
            }
            for &(r, l, h, top, bottom) in row_ink
                .ink_obstacles
                .iter()
                .chain(&row_ink.floating_obstacles)
            {
                if r == row
                    && left < h + CLEARANCE
                    && right > l - CLEARANCE
                    && y + metrics.bottom_mm + CLEARANCE > top
                    && y + metrics.top_mm - CLEARANCE < bottom
                {
                    y = if under {
                        bottom + CLEARANCE - metrics.top_mm
                    } else {
                        top - CLEARANCE - metrics.bottom_mm
                    };
                }
            }
            // A word whose dashed line runs on past a tuplet bracket of its staff
            // on its side stands beyond the bracket, so the line passes it rather
            // than running into it and reading as part of it ("cresc." level with
            // a violin triplet's bracket in Villa-Lobos's Bachianas Brasileiras
            // no. 4, v114 print holdout).
            if let Some(line_end) = dash_end {
                for &(r, s, l, h, top, bottom) in &acc.tuplet_bounds {
                    let bracket_under =
                        (top + bottom) / 2.0 > (rows.tops[row][s] + rows.bottoms[row][s]) / 2.0;
                    if r == row
                        && s == staff
                        && bracket_under == under
                        && l < line_end
                        && h > right
                        && y + metrics.bottom_mm + CLEARANCE > top
                        && y + metrics.top_mm - CLEARANCE < bottom
                    {
                        y = if under {
                            bottom + CLEARANCE - metrics.top_mm
                        } else {
                            top - CLEARANCE - metrics.bottom_mm
                        };
                    }
                }
            }
            for &(r, s, x, top, bottom) in &row_ink.stems {
                if r == row
                    && s == staff
                    && left - CLEARANCE < x
                    && x < right + CLEARANCE
                    && y + metrics.bottom_mm + CLEARANCE > top
                    && y + metrics.top_mm - CLEARANCE < bottom
                {
                    y = if under {
                        bottom + CLEARANCE - metrics.top_mm
                    } else {
                        top - CLEARANCE - metrics.bottom_mm
                    };
                }
            }
            // A direction must not land on a syllable, hyphen or melisma line.
            // One pushed down onto
            // the lyrics of its own staff, which would read as belonging to
            // the staff below them, moves above its staff once; otherwise it
            // clears the syllable on its side.
            if let Some(&(.., top, bottom)) =
                acc.lyric_ink
                    .iter()
                    .chain(&acc.lyric_lines)
                    .find(|&&(r, l, h, top, bottom)| {
                        !reserve_lyrics
                            && r == row
                            && left < h
                            && right > l
                            && y + metrics.bottom_mm + CLEARANCE > top
                            && y + metrics.top_mm - CLEARANCE < bottom
                    })
            {
                if under && !lyric_flipped && top > rows.bottoms[row][staff] {
                    lyric_flipped = true;
                    under = false;
                    y = rows.tops[row][staff] - CLEARANCE - metrics.bottom_mm;
                    continue;
                }
                y = if under {
                    bottom + CLEARANCE - metrics.top_mm
                } else {
                    top - CLEARANCE - metrics.bottom_mm
                };
            }
            // Note-owned marks can escape an interior lane when it cannot fit.
            // Measure text belongs to its written staff: reserve its ink against
            // that staff so reflow opens the lane instead of changing ownership.
            if staff_scoped_text
                && under
                && staff + 1 < rows.refs.len()
                && rows.refs[staff + 1].0 == p
                && y + metrics.bottom_mm + CLEARANCE > rows.tops[row][staff + 1]
            {
                y = rows.bottoms[row][staff] + CLEARANCE - metrics.top_mm;
            } else if (staff_scoped_text || gap_chord)
                && !under
                && staff > 0
                && rows.refs[staff - 1].0 == p
                && y + metrics.top_mm - CLEARANCE < rows.bottoms[row][staff - 1]
            {
                // Sit over the staff's own notes and slurs, not only its top
                // line; the reservation below then opens the gap above for
                // this text. (A slur rising over the top line otherwise
                // touched the text, as in a v18 print holdout song.)
                let ink_top = row_ink
                    .note_bounds
                    .iter()
                    .filter(|&&(r, s, l, h, ..)| {
                        r == row && s == staff && left < h + CLEARANCE && right > l - CLEARANCE
                    })
                    .map(|&(.., t, _)| t)
                    .chain(
                        row_ink
                            .curves
                            .iter()
                            .filter(|c| {
                                c.row == row && c.first_staff == staff && c.last_staff == staff
                            })
                            .filter_map(|c| c.range(left - CLEARANCE, right + CLEARANCE))
                            .map(|(low, _)| low),
                    )
                    .fold(rows.tops[row][staff], f32::min);
                let ink_top = if gap_chord {
                    row_ink
                        .stems
                        .iter()
                        .filter(|&&(r, s, x, ..)| {
                            r == row && s == staff && left < x + CLEARANCE && right > x - CLEARANCE
                        })
                        .map(|&(.., t, _)| t)
                        .fold(ink_top, f32::min)
                } else {
                    ink_top
                };
                // The marks at those notes count with them: a chord name stands over
                // a staccato dot, not on it.
                let ink_top = if gap_chord {
                    let mut marks: Vec<(f32, f32)> = row_ink
                        .ink_obstacles
                        .iter()
                        .filter(|&&(r, l, h, _, _)| {
                            r == row && left < h + CLEARANCE && right > l - CLEARANCE
                        })
                        .map(|&(.., t, b)| (t, b))
                        .collect();
                    marks.sort_by(|a, b| b.1.total_cmp(&a.1));
                    marks.into_iter().fold(ink_top, |top, (t, b)| {
                        if t < top && b > top - SPACE { t } else { top }
                    })
                } else {
                    ink_top
                };
                y = ink_top - CLEARANCE - metrics.bottom_mm;
            } else if !staff_scoped_text
                && !ornament
                && !gap_dynamic
                && under
                && staff + 1 < rows.refs.len()
                && rows.refs[staff + 1].0 == p
                && y + metrics.bottom_mm + CLEARANCE > rows.tops[row][staff + 1]
            {
                staff += 1;
                y = y.max(rows.bottoms[row][staff] + CLEARANCE - metrics.top_mm);
            } else if !staff_scoped_text
                && !ornament
                && !gap_dynamic
                && !under
                && staff > 0
                && rows.refs[staff - 1].0 == p
                && y + metrics.top_mm - CLEARANCE < rows.bottoms[row][staff - 1]
            {
                staff -= 1;
                y = y.min(rows.tops[row][staff] - CLEARANCE - metrics.bottom_mm);
            }
            // A text handed to the next staff must still clear what is
            // already placed there, even when its height did not change.
            if (y - previous).abs() < 0.001 && staff == previous_staff {
                break;
            }
        }
        // A dynamic between the staves of its instrument that was cleared
        // vertically past the other staff over a cross-staff stem that spans
        // the gap is no longer in the gap: its reservation then
        // grows the gap on every pass, and it lands on the other staff's
        // notes (a bass "p" at a beam rising to the treble in Schoenberg's
        // op. 15 no. 9, bar 20, v99 print holdout). It goes back to the gap
        // and moves sideways past the ink there.
        if gap_dynamic && staff == written_staff {
            let other = if under {
                staff + 1
            } else {
                staff.wrapping_sub(1)
            };
            // Wholly past the other staff's near line: a mark merely reaching
            // under a low note of that staff (a bass "p" beneath a treble
            // ledger note) stays where it was cleared.
            let escaped = if under {
                other < rows.refs.len() && y + metrics.top_mm >= rows.tops[row][other]
            } else {
                other < rows.refs.len() && y + metrics.bottom_mm <= rows.bottoms[row][other]
            };
            // Only a stem crossing the whole gap at the mark closes every
            // height there.
            let (gap_top, gap_bottom) = if under {
                (
                    rows.bottoms[row][staff],
                    rows.tops[row][other.min(rows.refs.len() - 1)],
                )
            } else {
                (
                    rows.bottoms[row][other.min(rows.refs.len() - 1)],
                    rows.tops[row][staff],
                )
            };
            let spanned = row_ink.stems.iter().any(|&(r, _, x, t, b)| {
                r == row
                    && left - CLEARANCE < x
                    && x < right + CLEARANCE
                    && t <= gap_top
                    && b >= gap_bottom
            });
            if escaped && spanned {
                let lane_y = if under {
                    rows.bottoms[row][staff] + CLEARANCE - metrics.top_mm
                } else {
                    rows.tops[row][staff] - CLEARANCE - metrics.bottom_mm
                };
                let width = right - left;
                let overlaps = |t: f32, b: f32| {
                    lane_y + metrics.bottom_mm + CLEARANCE > t
                        && lane_y + metrics.top_mm - CLEARANCE < b
                };
                let mut blocked: Vec<(f32, f32)> = row_ink
                    .note_bounds
                    .iter()
                    .chain(&acc.rest_bounds)
                    .chain(&marks.placed)
                    .filter(|&&(r, _, _, _, t, b)| r == row && overlaps(t, b))
                    .map(|&(_, _, l, h, _, _)| (l - width - CLEARANCE, h + CLEARANCE))
                    .collect();
                blocked.extend(
                    row_ink
                        .stems
                        .iter()
                        .filter(|&&(r, _, _, t, b)| r == row && overlaps(t, b))
                        .map(|&(_, _, x, _, _)| (x - width - CLEARANCE, x + CLEARANCE)),
                );
                blocked.extend(
                    row_ink
                        .rolls
                        .iter()
                        .chain(&row_ink.ink_obstacles)
                        .chain(&row_ink.floating_obstacles)
                        .filter(|&&(r, _, _, t, b)| r == row && overlaps(t, b))
                        .map(|&(_, l, h, _, _)| (l - width - CLEARANCE, h + CLEARANCE)),
                );
                if let Some(next) = crate::render::nearest_text_gap(
                    left,
                    minimum_left,
                    rows.row_widths[row] - 0.25 * SPACE - width,
                    blocked,
                ) {
                    shift_x += next - left;
                    left = next;
                    right = left + width;
                    y = lane_y;
                }
            }
        }
        // A direction in the gap above another staff of its instrument must
        // not touch that staff's notes. Lift it, by no more than the
        // clearance it keeps from its own staff's ink.
        if under && staff + 1 < rows.refs.len() && rows.refs[staff + 1].0 == p {
            let lift = row_ink
                .note_bounds
                .iter()
                .filter(|&&(r, s, l, h, t, b)| {
                    r == row
                        && s == staff + 1
                        && left < h
                        && right > l
                        && y + metrics.bottom_mm > t
                        && y + metrics.top_mm < b
                })
                .map(|&(.., t, _)| y + metrics.bottom_mm - t + 0.1 * SPACE)
                .fold(0.0_f32, f32::max);
            if lift > 0.0 && lift <= CLEARANCE {
                y -= lift;
            }
        }
        if let Some(line_end) = dash_end {
            let middle = y + (metrics.top_mm + metrics.bottom_mm) / 2.0;
            let neighbour = if under {
                staff + 1
            } else {
                staff.wrapping_sub(1)
            };
            if neighbour < rows.refs.len() {
                for &(r, s, l, h, ..) in &acc.tuplet_bounds {
                    if r == row && s == neighbour && l < line_end && h > right {
                        marks.dash_ink.push((
                            row,
                            staff,
                            l.max(right),
                            h.min(line_end),
                            middle - 0.3 * SPACE,
                            middle + 0.3 * SPACE,
                        ));
                    }
                }
            }
        }
        if text.attribute("class") == Some("acorde-chord-symbol") {
            marks.analysis_ink.push((
                row,
                staff,
                left,
                right,
                y + metrics.top_mm,
                y + metrics.bottom_mm,
            ));
        }
        marks.placed.push((
            row,
            staff,
            left,
            right,
            y + metrics.top_mm,
            y + metrics.bottom_mm,
        ));
        if text
            .attribute("class")
            .is_some_and(|c| c.contains("acorde-measure-text-expression"))
        {
            marks.words.push((
                row,
                staff,
                left,
                right,
                y + metrics.top_mm,
                y + metrics.bottom_mm,
            ));
            marks.word_staves.push(written_staff);
        }
        acc.above[row][staff] =
            acc.above[row][staff].max((rows.tops[row][staff] - y - metrics.top_mm) / SPACE + 0.45);
        acc.below[row][staff] = acc.below[row][staff]
            .max((y + metrics.bottom_mm - rows.bottoms[row][staff]) / SPACE + 0.45);
        if reserve_lyrics && acc.lyric_verses[row][staff] > 0 {
            geometry[row].lyric_baselines_u[staff] = geometry[row].lyric_baselines_u[staff].max(
                (y + metrics.bottom_mm - rows.bottoms[row][staff] + CLEARANCE) / SPACE
                    + crate::render::print_lyric_ascent_u(),
            );
        }
        if (y - original_y).abs() > 0.001 || shift_x.abs() > 0.001 {
            let range = text.range().start..mark.map_or(text.range().end, |m| m.range().end);
            marks.replacements.push((
                range.clone(),
                format!(
                    "<g transform=\"translate({} {})\">{}</g>",
                    shift_x / local,
                    (y - original_y) / local,
                    &svg[range]
                ),
            ));
        }
    }
    Ok(())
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

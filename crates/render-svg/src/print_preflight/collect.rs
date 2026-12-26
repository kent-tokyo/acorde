//! Gathers the ink drawn on each measured print page, one kind of mark per function.
use super::*;

/// What the passes read: the score and where each system's staves stand.
pub(super) struct Rows<'a> {
    pub(super) score: &'a Score,
    pub(super) refs: &'a [(usize, usize)],
    pub(super) tops: &'a [Vec<f32>],
    pub(super) bottoms: &'a [Vec<f32>],
    pub(super) row_for_measure: &'a super::IndexMap<usize>,
    pub(super) old: &'a [MeasuredRowGeometry],
    pub(super) font: &'a TextFont<'a>,
    pub(super) system_insets_mm: &'a [f32],
    pub(super) row_widths: &'a [f32],
}

/// An ottava waiting for the slurs: (page, source range, placed above, owned boxes).
pub(super) type PendingOttava = (usize, std::ops::Range<usize>, bool, Vec<OwnedBox>);
pub(super) type OwnedBox = (usize, usize, bool, f32, f32, f32, f32);

/// Ink boxes and reserved room, in renderer units, accumulated over all pages.
pub(super) struct PageInk {
    pub(super) barlines: Vec<(usize, f32, f32, f32, f32)>,
    pub(super) above: Vec<Vec<f32>>,
    pub(super) below: Vec<Vec<f32>>,
    pub(super) upper_ink: Vec<Vec<Vec<EdgeInk>>>,
    pub(super) lower_ink: Vec<Vec<Vec<EdgeInk>>>,
    pub(super) lyric_line_ink: Vec<Vec<Vec<EdgeInk>>>,
    pub(super) lyric_verses: Vec<Vec<u8>>,
    pub(super) curves: Vec<Curve>,
    pub(super) stems: Vec<(usize, usize, f32, f32, f32)>,
    pub(super) note_bounds: Vec<(usize, usize, f32, f32, f32, f32)>,
    pub(super) rest_bounds: Vec<(usize, usize, f32, f32, f32, f32)>,
    pub(super) rolls: Vec<(usize, f32, f32, f32, f32)>,
    pub(super) ink_obstacles: Vec<(usize, f32, f32, f32, f32)>,
    pub(super) gap_ink: Vec<GapInk>,
    pub(super) floating_obstacles: Vec<(usize, f32, f32, f32, f32)>,
    pub(super) cross_beams: Vec<(usize, usize, f32, f32, f32, f32, f32)>,
    pub(super) lyric_ink: Vec<(usize, f32, f32, f32, f32)>,
    pub(super) lyric_lines: Vec<(usize, f32, f32, f32, f32)>,
    pub(super) pending_ottavas: Vec<PendingOttava>,
    pub(super) signature_ink: Vec<(usize, usize, f32, f32, f32, f32)>,
    pub(super) tuplet_bounds: Vec<(usize, usize, f32, f32, f32, f32)>,
}

pub(super) fn barlines(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    acc: &mut PageInk,
) -> Result<(), Error> {
    // System barlines can span the spaces between staves. Their geometry is
    // emitted outside measure groups, so associate each with its physical row.
    for line in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-barline"))
    {
        let number = |name: &str| {
            line.attribute(name)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or(Error::InvalidGeneratedGeometry)
        };
        let x1 = number("x1")?;
        let x2 = number("x2")?;
        let y1 = number("y1")?;
        let y2 = number("y2")?;
        let half = number("stroke-width")? / 2.0;
        let (top, bottom) = (y1.min(y2), y1.max(y2));
        for row in 0..rows.tops.len() {
            if top <= rows.bottoms[row][rows.bottoms[row].len() - 1] && bottom >= rows.tops[row][0]
            {
                acc.barlines
                    .push((row, x1.min(x2) - half, x1.max(x2) + half, top, bottom));
            }
        }
    }
    Ok(())
}

pub(super) fn key_and_clef_ink(doc: &roxmltree::Document<'_>, rows: &Rows<'_>, acc: &mut PageInk) {
    // Key signatures and clefs are drawn outside measure groups. A sharp high on a
    // bass staff reaches above it, where a direction at the system start would sit;
    // a label moved left to the system start was set on the treble clef (Mozart,
    // K. 533, bar 81).
    for accidental in doc
        .descendants()
        .filter(|n| {
            n.attribute("class").is_some_and(|c| {
                c == "acorde-key-sig" || (c.starts_with("acorde-clef ") && n.has_tag_name("g"))
            })
        })
        .flat_map(|n| n.descendants())
        .filter(|n| n.has_tag_name("path"))
    {
        let values: Vec<f32> = accidental
            .attribute("d")
            .unwrap_or("")
            .split(|c: char| c == ',' || c.is_whitespace() || c.is_ascii_alphabetic())
            .filter_map(|v| v.parse::<f32>().ok())
            .collect();
        if values.len() < 2 || values.iter().any(|v| !v.is_finite()) {
            continue;
        }
        let (xs, ys) = values.as_chunks::<2>().0.iter().fold(
            (
                (f32::INFINITY, f32::NEG_INFINITY),
                (f32::INFINITY, f32::NEG_INFINITY),
            ),
            |((l, r), (t, b)), p| ((l.min(p[0]), r.max(p[0])), (t.min(p[1]), b.max(p[1]))),
        );
        let centre = (ys.0 + ys.1) / 2.0;
        let row = (0..rows.tops.len())
            .filter(|&row| !rows.tops[row].is_empty())
            .min_by(|&a, &b| {
                let distance = |row: usize| {
                    (rows.tops[row][0] - centre)
                        .max(centre - rows.bottoms[row][rows.bottoms[row].len() - 1])
                        .max(0.0)
                };
                distance(a).total_cmp(&distance(b))
            });
        if let Some(row) = row {
            acc.ink_obstacles.push((row, xs.0, xs.1, ys.0, ys.1));
            // A sharp rising over its staff is kept for an ottava or pedal hung
            // in the gap above (below): it holds that ink too, below.
            if let Some(staff) = (0..rows.tops[row].len()).min_by(|&a, &b| {
                let distance = |s: usize| {
                    (rows.tops[row][s] - centre)
                        .max(centre - rows.bottoms[row][s])
                        .max(0.0)
                };
                distance(a).total_cmp(&distance(b))
            }) {
                acc.signature_ink.push((row, staff, xs.0, xs.1, ys.0, ys.1));
            }
        }
    }
}

pub(super) fn volta_brackets(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    acc: &mut PageInk,
) -> Result<(), Error> {
    // Continued volta brackets are drawn outside their originating measure and can
    // extend above a later system's notes. Reserve the actual bracket height on
    // every system, including systems with no local start or stop marker.
    for volta in doc
        .descendants()
        .filter(|node| node.attribute("class") == Some("acorde-volta"))
    {
        let coordinates = volta
            .attribute("d")
            .unwrap_or("")
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|value| value.parse::<f32>().ok())
            .collect::<Vec<_>>();
        if coordinates.len() < 4
            || coordinates.len() % 2 != 0
            || coordinates.iter().any(|value| !value.is_finite())
        {
            return Err(Error::InvalidGeneratedGeometry);
        }
        let top = coordinates
            .as_chunks::<2>()
            .0
            .iter()
            .map(|point| point[1])
            .fold(f32::INFINITY, f32::min);
        let row = rows
            .tops
            .iter()
            .enumerate()
            .filter_map(|(row, staves)| {
                staves
                    .first()
                    .map(|staff_top| (row, (staff_top - top).abs()))
            })
            .min_by(|left, right| left.1.total_cmp(&right.1))
            .map(|(row, _)| row)
            .ok_or(Error::InvalidGeneratedGeometry)?;
        acc.above[row][0] = acc.above[row][0].max((rows.tops[row][0] - top) / SPACE + 0.2);
        // Words placed beside the bracket (a tempo change inside an ending) must not
        // sit on its line.
        let (left, right) = coordinates
            .as_chunks::<2>()
            .0
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), point| {
                (l.min(point[0]), r.max(point[0]))
            });
        acc.ink_obstacles
            .push((row, left, right, top - 0.1 * SPACE, top + 0.1 * SPACE));
        // The ending number under the bracket is ink that directions and
        // chord symbols must clear, as they clear notes.
        if let Some(label) = volta
            .next_siblings()
            .skip(1)
            .find(|n| n.is_element())
            .filter(|n| n.attribute("class") == Some("acorde-volta-number"))
        {
            let value = |name: &str| {
                label
                    .attribute(name)
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .ok_or(Error::InvalidGeneratedGeometry)
            };
            let (x, y) = (value("x")?, value("y")?);
            let ink = rows
                .font
                .measure(label.text().unwrap_or(""), value("font-size")?)?;
            acc.ink_obstacles.push((
                row,
                x + ink.left_mm,
                x + ink.right_mm,
                y + ink.top_mm,
                y + ink.bottom_mm,
            ));
        }
    }
    Ok(())
}

/// A trill drawn as an outline: a group with its own ink box, placed like a word.
pub(super) fn is_drawn_trill(node: &roxmltree::Node<'_, '_>) -> bool {
    node.has_tag_name("g") && node.attribute("class") == Some("acorde-articulation acorde-trill")
}

pub(super) fn measure_marks(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    geometry: &mut [MeasuredRowGeometry],
    acc: &mut PageInk,
) -> Result<(), Error> {
    for mark in doc
        .descendants()
        .filter(|n| n.attribute("data-print-articulation") == Some("true"))
    {
        // Text ornaments are moved by the text pass; do not make their own
        // original boxes into obstacles against that same text.
        if mark
            .descendants()
            .any(|n| n.has_tag_name("text") || is_drawn_trill(&n))
        {
            continue;
        }
        let row = *rows
            .row_for_measure
            .get(&index(mark, "data-measure")?)
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let number = |name: &str| {
            mark.attribute(name)
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or(Error::InvalidGeneratedGeometry)
        };
        let left = number("data-print-left")?;
        let right = number("data-print-right")?;
        let top = number("data-print-top")?;
        let bottom = number("data-print-bottom")?;
        acc.ink_obstacles.push((row, left, right, top, bottom));
        let part = index(mark, "data-part")?;
        let source_staff = index(mark, "data-staff")?;
        let physical_staff = mark
            .attribute("data-print-note-addr")
            .and_then(|value| {
                let fields = value
                    .split(':')
                    .map(str::parse::<usize>)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()?;
                let [p, s, m, v, n] = fields.as_slice() else {
                    return None;
                };
                rows.score
                    .parts
                    .get(*p)?
                    .staves
                    .get(*s)?
                    .measures
                    .get(*m)?
                    .voices
                    .get(*v)?
                    .get(*n)?
                    .cross_staff
                    .as_ref()
                    .map(|cross| cross.target_staff)
            })
            .unwrap_or(source_staff);
        let staff = rows
            .refs
            .iter()
            .position(|r| *r == (part, physical_staff))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        reserve_ink(
            &mut acc.upper_ink,
            &mut acc.lower_ink,
            rows.tops,
            rows.bottoms,
            (row, staff, left, right, top, bottom),
        );
        // A mark under a note sits between it and the words: the lyric line
        // goes below it (Mahler, "Gieng heut morgen", bar 2: a staccato under
        // a low A was pushed beneath its syllable, away from the note).
        if top > rows.bottoms[row][staff] && acc.lyric_verses[row][staff] > 0 {
            geometry[row].lyric_baselines_u[staff] = geometry[row].lyric_baselines_u[staff].max(
                (bottom - rows.bottoms[row][staff] + CLEARANCE) / SPACE
                    + crate::render::print_lyric_ascent_u(),
            );
        }
    }
    Ok(())
}

pub(super) fn beams(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    acc: &mut PageInk,
) -> Result<(), Error> {
    for beam in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-beam"))
    {
        let Some(owner) = beam
            .ancestors()
            .find(|n| n.attribute("data-acorde-kind") == Some("measure"))
        else {
            continue;
        };
        let row = *rows
            .row_for_measure
            .get(&index(owner, "data-measure")?)
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let numbers: Vec<f32> = beam
            .attribute("points")
            .unwrap_or("")
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|s| s.parse().ok())
            .collect();
        if numbers.len() != 8 || numbers.iter().any(|v| !v.is_finite()) {
            return Err(Error::InvalidGeneratedGeometry);
        }
        let x = numbers.as_chunks::<2>().0.iter().map(|p| p[0]);
        let y = numbers.as_chunks::<2>().0.iter().map(|p| p[1]);
        let (left, right, top, bottom) = (
            x.clone().fold(f32::INFINITY, f32::min),
            x.fold(f32::NEG_INFINITY, f32::max),
            y.clone().fold(f32::INFINITY, f32::min),
            y.fold(f32::NEG_INFINITY, f32::max),
        );
        let part = index(owner, "data-part")?;
        // A beam joining two staves moves with their gap by the fraction the
        // renderer records; it sizes that gap with the marks placed in it.
        let anchor = beam
            .ancestors()
            .find(|n| n.attribute("data-print-gap-anchor").is_some())
            .map(|group| -> Result<_, Error> {
                let f = group
                    .attribute("data-print-gap-anchor")
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .ok_or(Error::InvalidGeneratedGeometry)?;
                let upper = rows
                    .refs
                    .iter()
                    .position(|r| {
                        *r == (
                            part,
                            index(group, "data-print-gap-staff").unwrap_or(usize::MAX),
                        )
                    })
                    .ok_or(Error::InvalidGeneratedGeometry)?;
                Ok((upper, f.clamp(0.0, 1.0)))
            })
            .transpose()?
            .filter(|&(upper, _)| upper + 1 < rows.refs.len() && rows.refs[upper + 1].0 == part);
        if let Some((upper, f)) = anchor {
            acc.cross_beams
                .push((row, upper, left, right, top, bottom, f));
            if f > 0.001 && f < 0.999 {
                acc.gap_ink
                    .push((row, upper, left, right, top, f, bottom, f));
                acc.floating_obstacles.push((row, left, right, top, bottom));
            } else {
                acc.ink_obstacles.push((row, left, right, top, bottom));
                reserve_ink(
                    &mut acc.upper_ink,
                    &mut acc.lower_ink,
                    rows.tops,
                    rows.bottoms,
                    (
                        row,
                        upper + usize::from(f >= 0.999),
                        left,
                        right,
                        top,
                        bottom,
                    ),
                );
            }
            continue;
        }
        acc.ink_obstacles.push((row, left, right, top, bottom));
        let staff = index(owner, "data-staff")?;
        let measure = index(owner, "data-measure")?;
        let bar = rows
            .score
            .parts
            .get(part)
            .and_then(|p| p.staves.get(staff))
            .and_then(|s| s.measures.get(measure))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        // A beam joining staves belongs in their gap; assigning it to one
        // side as exterior ink could make reflow diverge. Ordinary beams
        // must reserve their actual overhang against neighboring lyrics.
        if !bar
            .voices
            .iter()
            .flatten()
            .any(|note| note.cross_staff.is_some())
        {
            let physical = rows
                .refs
                .iter()
                .position(|r| *r == (part, staff))
                .ok_or(Error::InvalidGeneratedGeometry)?;
            reserve_ink(
                &mut acc.upper_ink,
                &mut acc.lower_ink,
                rows.tops,
                rows.bottoms,
                (row, physical, left, right, top, bottom),
            );
        }
    }
    Ok(())
}

pub(super) fn lyric_text(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    acc: &mut PageInk,
) -> Result<(), Error> {
    // Individual syllables can be moved below the nominal verse baseline
    // by annotation collision resolution. Reserve their actual ink.
    for text in doc.descendants().filter(|n| {
        n.has_tag_name("text")
            && matches!(
                n.attribute("class"),
                Some("acorde-lyric" | "acorde-lyric-verse")
            )
    }) {
        let Some(owner) = text
            .ancestors()
            .find(|n| n.attribute("data-acorde-kind") == Some("measure"))
        else {
            continue;
        };
        let part = index(owner, "data-part")?;
        let staff = index(owner, "data-staff")?;
        let row = *rows
            .row_for_measure
            .get(&index(owner, "data-measure")?)
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let target = text
            .ancestors()
            .find_map(|n| {
                n.attribute("data-print-note-addr")
                    .or_else(|| n.attribute("data-note-addr"))
            })
            .and_then(|address| {
                let indices = address
                    .split(':')
                    .map(str::parse::<usize>)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()?;
                let [p, s, m, v, n] = indices.as_slice() else {
                    return None;
                };
                rows.score
                    .parts
                    .get(*p)?
                    .staves
                    .get(*s)?
                    .measures
                    .get(*m)?
                    .voices
                    .get(*v)?
                    .get(*n)?
                    .cross_staff
                    .as_ref()
                    .map(|c| c.target_staff)
            })
            .unwrap_or(staff);
        let physical = rows
            .refs
            .iter()
            .position(|r| *r == (part, target))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let number = |name| {
            text.attribute(name)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or(Error::InvalidGeneratedGeometry)
        };
        let (x, y, size) = (number("x")?, number("y")?, number("font-size")?);
        let ink = rows.font.measure(text.text().unwrap_or(""), size)?;
        let start = x - match text.attribute("text-anchor") {
            Some("middle") => ink.advance_mm / 2.0,
            Some("end") => ink.advance_mm,
            _ => 0.0,
        };
        if ink.has_ink {
            let bottom = y + ink.bottom_mm;
            if bottom > rows.bottoms[row][physical] && sung_word(text.text().unwrap_or("")) {
                acc.lyric_line_ink[row][physical].push((
                    start + ink.left_mm - LYRIC_LINE_PAD,
                    start + ink.right_mm + LYRIC_LINE_PAD,
                    bottom - rows.bottoms[row][physical],
                ));
            }
            acc.lyric_ink.push((
                row,
                start + ink.left_mm,
                start + ink.right_mm,
                y + ink.top_mm,
                y + ink.bottom_mm,
            ));
            acc.above[row][physical] =
                acc.above[row][physical].max((rows.tops[row][physical] - (y + ink.top_mm)) / SPACE);
            reserve_ink(
                &mut acc.upper_ink,
                &mut acc.lower_ink,
                rows.tops,
                rows.bottoms,
                (
                    row,
                    physical,
                    start + ink.left_mm,
                    start + ink.right_mm,
                    y + ink.top_mm,
                    y + ink.bottom_mm,
                ),
            );
        }
    }
    Ok(())
}

pub(super) fn tuplet_marks(doc: &roxmltree::Document<'_>, rows: &Rows<'_>, acc: &mut PageInk) {
    // A tuplet's digit and bracket stand next to their notes, inside an
    // ottava line on the same side: the line keeps clear of them like the
    // notes themselves.
    for mark in doc
        .descendants()
        .filter(|n| n.attribute("data-print-tuplet") == Some("true"))
    {
        let under = mark.attribute("data-print-above") == Some("false");
        let value = |name: &str| mark.attribute(name).and_then(|v| v.parse::<f32>().ok());
        let part = mark
            .attribute("data-part")
            .and_then(|v| v.parse::<usize>().ok());
        let staff = mark
            .attribute(if under {
                "data-last-staff"
            } else {
                "data-first-staff"
            })
            .and_then(|v| v.parse::<usize>().ok());
        let row = mark
            .attribute("data-measure")
            .and_then(|v| v.parse::<usize>().ok())
            .and_then(|m| rows.row_for_measure.get(&m).copied());
        if let (Some(part), Some(staff), Some(row), Some(l), Some(r), Some(t), Some(b)) = (
            part,
            staff,
            row,
            value("data-print-left"),
            value("data-print-right"),
            value("data-print-top"),
            value("data-print-bottom"),
        ) && let Some(physical) = rows.refs.iter().position(|s| *s == (part, staff))
            && [l, r, t, b].iter().all(|v| v.is_finite())
        {
            acc.tuplet_bounds.push((row, physical, l, r, t, b));
        }
    }
}

pub(super) fn pedal_and_ottava_marks(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    page_index: usize,
    acc: &mut PageInk,
) -> Result<(), Error> {
    // Pedal and ottava marks belong to the staff on their side. They are placed
    // once the slurs are known, below, so a long slur on their side does not
    // run through a label or line (a pedal under Debussy's "Ondine", bars
    // 49–52); then their ink is reserved so a neighboring staff's lyrics or
    // notes keep clear of them when the gap shrinks to the ink it needs.
    for mark in doc.descendants().filter(|n| {
        matches!(n.attribute("class"), Some("acorde-pedal" | "acorde-ottava"))
            && n.attribute("data-above").is_some()
    }) {
        let place_above = mark.attribute("data-above") == Some("true");
        let mark_above = place_above;
        let mut owned: Vec<OwnedBox> = Vec::new();
        let mut boxes: Vec<(f32, f32, f32, f32)> = Vec::new();
        for node in mark.descendants() {
            let number = |name| {
                node.attribute(name)
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .ok_or(Error::InvalidGeneratedGeometry)
            };
            if node.has_tag_name("line") {
                let (x1, y1, x2, y2) = (number("x1")?, number("y1")?, number("x2")?, number("y2")?);
                boxes.push((
                    x1.min(x2),
                    x1.max(x2),
                    y1.min(y2) - 0.1 * SPACE,
                    y1.max(y2) + 0.1 * SPACE,
                ));
            } else if node.has_tag_name("text") {
                let (x, y, size) = (number("x")?, number("y")?, number("font-size")?);
                let ink = rows.font.measure(node.text().unwrap_or(""), size)?;
                if ink.has_ink {
                    boxes.push((
                        x + ink.left_mm,
                        x + ink.right_mm,
                        y + ink.top_mm,
                        y + ink.bottom_mm,
                    ));
                }
            }
        }
        for (left, right, top, bottom) in boxes {
            let center = (top + bottom) / 2.0;
            let mut owner: Option<(usize, usize, f32)> = None;
            for (row, (row_tops, row_bottoms)) in rows.tops.iter().zip(rows.bottoms).enumerate() {
                for (physical, (&staff_top, &staff_bottom)) in
                    row_tops.iter().zip(row_bottoms).enumerate()
                {
                    let distance = if place_above {
                        staff_top - center
                    } else {
                        center - staff_bottom
                    };
                    if distance >= 0.0 && owner.is_none_or(|(.., best)| distance < best) {
                        owner = Some((row, physical, distance));
                    }
                }
            }
            let Some((row, mut physical, _)) = owner else {
                continue;
            };
            // The renderer cleared this mark's lane over one staff's ink: it moves
            // with that staff (or with a beam over it, found below), whichever
            // staff it now sits nearer.
            let anchor = mark
                .ancestors()
                .find_map(|n| n.attribute("data-print-anchor-staff"))
                .and_then(|v| v.parse::<usize>().ok())
                .and_then(|s| {
                    let part = rows.refs[physical].0;
                    rows.refs.iter().position(|r| *r == (part, s))
                });
            if let Some(staff) = anchor {
                owned.push((row, staff, place_above, left, right, top, bottom));
                continue;
            }
            // A mark drawn from a cross-staff note can sit in the gap nearer the
            // other staff. It moves with that staff, so it reserves room on that
            // staff's side; owning it here would grow the gap without end.
            let mut place_above = place_above;
            if place_above
                && physical > 0
                && rows.refs[physical - 1].0 == rows.refs[physical].0
                && center - rows.bottoms[row][physical - 1] < rows.tops[row][physical] - center
            {
                physical -= 1;
                place_above = false;
            } else if !place_above
                && physical + 1 < rows.tops[row].len()
                && rows.refs[physical + 1].0 == rows.refs[physical].0
                && rows.tops[row][physical + 1] - center < center - rows.bottoms[row][physical]
            {
                physical += 1;
                place_above = true;
            }
            owned.push((row, physical, place_above, left, right, top, bottom));
        }
        if !owned.is_empty() {
            acc.pending_ottavas
                .push((page_index, mark.range(), mark_above, owned));
        }
    }
    Ok(())
}

pub(super) fn ties(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    acc: &mut PageInk,
) -> Result<(), Error> {
    for tie in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-tie"))
    {
        let p: Vec<f32> = tie
            .attribute("d")
            .unwrap_or("")
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|s| s.parse().ok())
            .collect();
        if p.len() != 14 || p.iter().any(|v| !v.is_finite()) {
            return Err(Error::InvalidGeneratedGeometry);
        }
        let Some(row) = rows
            .tops
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let distance = |staves: &Vec<f32>| {
                    staves
                        .iter()
                        .map(|y| (y + 2.0 * SPACE - (p[1] + p[7]) / 2.0).abs())
                        .fold(f32::INFINITY, f32::min)
                };
                distance(a).total_cmp(&distance(b))
            })
            .map(|(i, _)| i)
        else {
            continue;
        };
        let point = |t: f32| {
            let c = |offset| {
                (1.0 - t).powi(3) * p[offset]
                    + 3.0 * (1.0 - t).powi(2) * t * p[offset + 2]
                    + 3.0 * (1.0 - t) * t * t * p[offset + 4]
                    + t.powi(3) * p[offset + 6]
            };
            (c(0), c(1))
        };
        // A tie over a high note or under a low one stands outside its
        // staff like the note it joins: the gap to a neighbouring staff
        // and that staff's lyrics must clear it too.
        let nearest = |y: f32| {
            rows.tops[row]
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    (*a + 2.0 * SPACE - y)
                        .abs()
                        .total_cmp(&(*b + 2.0 * SPACE - y).abs())
                })
                .map(|(i, _)| i)
        };
        // A tie from a cross-staff note to the next staff crosses the gap
        // between them and moves with both: reserving it on one side would
        // widen the gap it spans, which widens it again.
        let staff = nearest((p[1] + p[7]) / 2.0).filter(|_| nearest(p[1]) == nearest(p[7]));
        for segment in 0..32 {
            let (x, y) = point(segment as f32 / 32.0);
            let (a, b) = point((segment + 1) as f32 / 32.0);
            acc.ink_obstacles.push((
                row,
                x.min(a) - 0.15 * SPACE,
                x.max(a) + 0.15 * SPACE,
                y.min(b) - 0.15 * SPACE,
                y.max(b) + 0.15 * SPACE,
            ));
            if let Some(staff) = staff {
                reserve_ink(
                    &mut acc.upper_ink,
                    &mut acc.lower_ink,
                    rows.tops,
                    rows.bottoms,
                    (row, staff, x.min(a), x.max(a), y.min(b), y.max(b)),
                );
            }
        }
    }
    Ok(())
}

pub(super) fn slur_curves_lines(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    acc: &mut PageInk,
) -> Result<(), Error> {
    for line in doc.descendants().filter(|n| {
        matches!(
            n.attribute("class"),
            Some("acorde-lyric-extender" | "acorde-lyric-hyphen")
        )
    }) {
        let row = index(line, "data-row")?;
        let p = index(line, "data-part")?;
        let s = if line.attribute("data-print-staff").is_some() {
            index(line, "data-print-staff")?
        } else {
            index(line, "data-staff")?
        };
        let staff = rows
            .refs
            .iter()
            .position(|r| *r == (p, s))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let verse = u8::try_from(index(line, "data-verse")?)
            .map_err(|_| Error::InvalidGeneratedGeometry)?;
        let y = line
            .attribute("y1")
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let x1 = line
            .attribute("x1")
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let x2 = line
            .attribute("x2")
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .ok_or(Error::InvalidGeneratedGeometry)?;
        if y + 0.1 * SPACE > rows.bottoms[row][staff] {
            acc.lyric_line_ink[row][staff].push((
                x1.min(x2) - LYRIC_LINE_PAD,
                x1.max(x2) + LYRIC_LINE_PAD,
                y + 0.1 * SPACE - rows.bottoms[row][staff],
            ));
        }
        acc.lyric_lines.push((
            row,
            x1.min(x2),
            x1.max(x2),
            y - 0.1 * SPACE,
            y + 0.1 * SPACE,
        ));
        reserve_ink(
            &mut acc.upper_ink,
            &mut acc.lower_ink,
            rows.tops,
            rows.bottoms,
            (
                row,
                staff,
                x1.min(x2),
                x1.max(x2),
                y - 0.1 * SPACE,
                y + 0.1 * SPACE,
            ),
        );
        if y < rows.tops[row][staff] {
            acc.above[row][staff] =
                acc.above[row][staff].max((rows.tops[row][staff] - y) / SPACE + 0.1);
        } else {
            acc.lyric_verses[row][staff] = acc.lyric_verses[row][staff].max(verse);
        }
    }
    Ok(())
}

pub(super) fn arpeggios(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    acc: &mut PageInk,
) -> Result<(), Error> {
    for roll in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-arpeggio"))
    {
        let owner = roll
            .parent_element()
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let row = *rows
            .row_for_measure
            .get(&index(owner, "data-measure")?)
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let values: Vec<f32> = roll
            .attribute("d")
            .unwrap_or("")
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if values.len() < 4 || !values.len().is_multiple_of(2) {
            return Err(Error::InvalidGeneratedGeometry);
        }
        let (mut l, mut r, mut t, mut b) = (
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
        );
        for point in values.as_chunks::<2>().0 {
            l = l.min(point[0]);
            r = r.max(point[0]);
            t = t.min(point[1]);
            b = b.max(point[1]);
        }
        acc.rolls.push((row, l, r, t, b));
    }
    Ok(())
}

pub(super) fn note_ink(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    acc: &mut PageInk,
) -> Result<(), Error> {
    for mark in doc.descendants().filter(|n| {
        n.attribute("class").is_some_and(|c| {
            c == "acorde-notehead"
                || c.starts_with("acorde-notehead acorde-notehead-")
                || c.starts_with("acorde-accidental ")
                || c == "acorde-ledger"
        })
    }) {
        if mark
            .ancestors()
            .any(|n| n.attribute("visibility") == Some("hidden"))
        {
            continue;
        }
        let Some(note) = mark
            .ancestors()
            .find(|n| n.attribute("data-acorde-kind") == Some("note"))
        else {
            continue;
        };
        let p = index(note, "data-part")?;
        let s = index(note, "data-staff")?;
        let m = index(note, "data-measure")?;
        let v = index(note, "data-voice")?;
        let i = index(note, "data-note")?;
        let source = rows
            .score
            .parts
            .get(p)
            .and_then(|p| p.staves.get(s))
            .and_then(|s| s.measures.get(m))
            .and_then(|m| m.voices.get(v))
            .and_then(|v| v.get(i))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let physical = source.cross_staff.as_ref().map_or(s, |c| c.target_staff);
        let staff = rows
            .refs
            .iter()
            .position(|r| *r == (p, physical))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let row = *rows
            .row_for_measure
            .get(&m)
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let num = |name: &str| {
            mark.attribute(name)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or(Error::InvalidGeneratedGeometry)
        };
        let (x, y, rx, ry) = if mark.has_tag_name("ellipse") {
            let radius = num("rx")?.max(num("ry")?);
            (num("cx")?, num("cy")?, radius, radius)
        } else if let Some(d) = mark.attribute("d") {
            // Open noteheads are outlines.
            let Some([l, t, r, b]) = crate::system_skyline::path_box(d) else {
                continue;
            };
            ((l + r) / 2.0, (t + b) / 2.0, (r - l) / 2.0, (b - t) / 2.0)
        } else if mark.has_tag_name("line") {
            // A ledger line reaches past its notehead on both sides: text set
            // beside the note keeps clear of it too (a label ran into the ledger
            // line of a high note in Bach's English Suite no. 1, Courante II).
            let (x1, x2) = (num("x1")?, num("x2")?);
            (
                (x1 + x2) / 2.0,
                num("y1")?,
                (x2 - x1).abs() / 2.0,
                LEDGER_HALF_THICKNESS_U * SPACE,
            )
        } else if mark.attribute("data-y").is_some() {
            (num("data-x")?, num("data-y")?, 0.55 * SPACE, 1.5 * SPACE)
        } else if let Some(points) = mark.attribute("points") {
            // Shaped noteheads (diamond harmonics and the like) are polygons.
            let values = points
                .split([' ', ','])
                .filter(|v| !v.is_empty())
                .map(str::parse::<f32>)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| Error::InvalidGeneratedGeometry)?;
            let (xs, ys): (Vec<f32>, Vec<f32>) = values
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| (p[0], p[1]))
                .unzip();
            let fold = |v: &[f32], max: bool| {
                v.iter().copied().fold(
                    if max {
                        f32::NEG_INFINITY
                    } else {
                        f32::INFINITY
                    },
                    if max { f32::max } else { f32::min },
                )
            };
            let (l, r, t, b) = (
                fold(&xs, false),
                fold(&xs, true),
                fold(&ys, false),
                fold(&ys, true),
            );
            if !(l.is_finite() && r.is_finite() && t.is_finite() && b.is_finite()) {
                continue;
            }
            ((l + r) / 2.0, (t + b) / 2.0, (r - l) / 2.0, (b - t) / 2.0)
        } else {
            continue;
        };
        let (x, y, rx, ry) = match note_scale(mark) {
            Some((cx, cy, k)) => (cx + (x - cx) * k, cy + (y - cy) * k, rx * k, ry * k),
            None => (x, y, rx, ry),
        };
        acc.note_bounds
            .push((row, staff, x - rx, x + rx, y - ry, y + ry));
        acc.above[row][staff] = acc.above[row][staff].max((rows.tops[row][staff] - y + ry) / SPACE);
        acc.below[row][staff] =
            acc.below[row][staff].max((y + ry - rows.bottoms[row][staff]) / SPACE);
    }
    Ok(())
}

pub(super) fn rests(doc: &roxmltree::Document<'_>, rows: &Rows<'_>, acc: &mut PageInk) {
    // A rest raised over its staff for a second voice reaches where text over the
    // staff sits: an analysis label was set on such a rest (Grieg, Lyric Pieces
    // op. 57 no. 2, v71 print holdout).
    for rest in doc.descendants().filter(|n| {
        n.has_tag_name("g")
            && n.attribute("class") == Some("acorde-rest")
            && n.attribute("data-acorde-kind") == Some("rest")
    }) {
        if rest
            .ancestors()
            .any(|n| n.attribute("visibility") == Some("hidden"))
        {
            continue;
        }
        let (mut l, mut r, mut t, mut b) = (
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
        );
        for ink in rest.descendants() {
            let number = |name: &str| {
                ink.attribute(name)
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
            };
            let pad = number("stroke-width").unwrap_or(0.0) / 2.0;
            if ink.has_tag_name("path") {
                let values: Vec<f32> = ink
                    .attribute("d")
                    .unwrap_or("")
                    .split(|c: char| c == ',' || c.is_whitespace() || c.is_ascii_alphabetic())
                    .filter_map(|v| v.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .collect();
                for point in values.as_chunks::<2>().0 {
                    l = l.min(point[0] - pad);
                    r = r.max(point[0] + pad);
                    t = t.min(point[1] - pad);
                    b = b.max(point[1] + pad);
                }
            } else if ink.has_tag_name("circle")
                && let (Some(cx), Some(cy), Some(radius)) =
                    (number("cx"), number("cy"), number("r"))
            {
                l = l.min(cx - radius);
                r = r.max(cx + radius);
                t = t.min(cy - radius);
                b = b.max(cy + radius);
            } else if ink.has_tag_name("rect")
                && let (Some(x), Some(y), Some(w), Some(h)) =
                    (number("x"), number("y"), number("width"), number("height"))
            {
                l = l.min(x);
                r = r.max(x + w);
                t = t.min(y);
                b = b.max(y + h);
            }
        }
        if !(l.is_finite() && r.is_finite() && t.is_finite() && b.is_finite()) {
            continue;
        }
        let (Some(p), Some(s), Some(m)) = (
            index(rest, "data-part").ok(),
            index(rest, "data-staff").ok(),
            index(rest, "data-measure").ok(),
        ) else {
            continue;
        };
        let (Some(staff), Some(&row)) = (
            rows.refs.iter().position(|r| *r == (p, s)),
            rows.row_for_measure.get(&m),
        ) else {
            continue;
        };
        acc.rest_bounds.push((row, staff, l, r, t, b));
    }
}

pub(super) fn stems(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    acc: &mut PageInk,
) -> Result<(), Error> {
    for stem in doc
        .descendants()
        .filter(|n| n.attribute("class") == Some("acorde-stem"))
    {
        let Some(owner) = stem
            .ancestors()
            .find(|n| n.attribute("data-acorde-kind") == Some("measure"))
        else {
            continue;
        };
        let part = index(owner, "data-part")?;
        let staff = index(owner, "data-staff")?;
        let measure = index(owner, "data-measure")?;
        let row = *rows
            .row_for_measure
            .get(&measure)
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let staff = rows
            .refs
            .iter()
            .position(|r| *r == (part, staff))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let value = |name: &str| {
            stem.attribute(name)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or(Error::InvalidGeneratedGeometry)
        };
        let x = value("x1")?;
        let y1 = value("y1")?;
        let y2 = value("y2")?;
        // A cross-staff stem may intersect an annotation attached to either
        // staff of the part. Its actual vertical extent decides the collision.
        acc.stems.extend(
            rows.refs
                .iter()
                .enumerate()
                .filter(|(_, (p, _))| *p == part)
                .map(|(physical, _)| (row, physical, x, y1.min(y2), y1.max(y2))),
        );
        let cross_staff = stem
            .ancestors()
            .find(|n| n.attribute("data-acorde-kind") == Some("note"))
            .and_then(|note| {
                let voice = index(note, "data-voice").ok()?;
                let i = index(note, "data-note").ok()?;
                let notes = rows
                    .score
                    .parts
                    .get(part)?
                    .staves
                    .get(rows.refs[staff].1)?
                    .measures
                    .get(measure)?
                    .voices
                    .get(voice)?;
                let note = notes.get(i)?;
                let mut first = i;
                let mut last = i;
                if matches!(
                    note.beam,
                    acorde_core::BeamState::Begin
                        | acorde_core::BeamState::Continue
                        | acorde_core::BeamState::End
                ) {
                    while first > 0
                        && matches!(
                            notes[first].beam,
                            acorde_core::BeamState::Continue | acorde_core::BeamState::End
                        )
                    {
                        first -= 1;
                    }
                    while last + 1 < notes.len()
                        && matches!(
                            notes[last].beam,
                            acorde_core::BeamState::Begin | acorde_core::BeamState::Continue
                        )
                    {
                        last += 1;
                    }
                }
                Some(notes[first..=last].iter().any(|n| n.cross_staff.is_some()))
            })
            .unwrap_or(false);
        if !cross_staff {
            reserve_ink(
                &mut acc.upper_ink,
                &mut acc.lower_ink,
                rows.tops,
                rows.bottoms,
                (
                    row,
                    staff,
                    x - 0.3 * SPACE,
                    x + 0.3 * SPACE,
                    y1.min(y2) - 0.3 * SPACE,
                    y1.max(y2) + 0.3 * SPACE,
                ),
            );
            acc.above[row][staff] =
                acc.above[row][staff].max((rows.tops[row][staff] - y1.min(y2)) / SPACE);
            acc.below[row][staff] =
                acc.below[row][staff].max((y1.max(y2) - rows.bottoms[row][staff]) / SPACE);
        } else if let Some(note) = stem
            .ancestors()
            .find(|n| n.attribute("data-acorde-kind") == Some("note"))
        {
            // A cross-staff stem runs from its note, which stays with the staff it
            // is drawn on, to its beam, which moves with the gap as the beam does.
            // A flagged stem has no beam: all of it stays with its note's staff.
            let physical = rows
                .score
                .parts
                .get(part)
                .and_then(|p| p.staves.get(rows.refs[staff].1))
                .and_then(|s| s.measures.get(measure))
                .and_then(|m| m.voices.get(index(note, "data-voice").ok()?))
                .and_then(|v| v.get(index(note, "data-note").ok()?))
                .map(|n| {
                    n.cross_staff
                        .as_ref()
                        .map_or(rows.refs[staff].1, |c| c.target_staff)
                })
                .and_then(|s| rows.refs.iter().position(|r| *r == (part, s)))
                .ok_or(Error::InvalidGeneratedGeometry)?;
            let (top, bottom) = (y1.min(y2), y1.max(y2));
            let beam = acc.cross_beams.iter().find(|&&(r, _, l, h, t, b, _)| {
                r == row
                    && l - 0.5 * SPACE <= x
                    && x <= h + 0.5 * SPACE
                    && ((t - SPACE..=b + SPACE).contains(&top)
                        || (t - SPACE..=b + SPACE).contains(&bottom))
            });
            let flagged = stem.parent().is_some_and(|p| {
                p.children()
                    .any(|n| n.attribute("class") == Some("acorde-flag"))
            });
            let ink = (x - 0.15 * SPACE, x + 0.15 * SPACE);
            match beam {
                Some(&(_, upper, .., t, b, f))
                    if !flagged && (physical == upper || physical == upper + 1) =>
                {
                    let side = if physical == upper { 0.0 } else { 1.0 };
                    let beam_at_top = (top - (t + b) / 2.0).abs() < (bottom - (t + b) / 2.0).abs();
                    let (ft, fb) = if beam_at_top { (f, side) } else { (side, f) };
                    if (ft - fb).abs() < 0.001 && !(0.001..=0.999).contains(&ft) {
                        reserve_ink(
                            &mut acc.upper_ink,
                            &mut acc.lower_ink,
                            rows.tops,
                            rows.bottoms,
                            (
                                row,
                                upper + usize::from(ft > 0.999),
                                ink.0,
                                ink.1,
                                top,
                                bottom,
                            ),
                        );
                    } else {
                        acc.gap_ink
                            .push((row, upper, ink.0, ink.1, top, ft, bottom, fb));
                    }
                }
                _ if flagged => reserve_ink(
                    &mut acc.upper_ink,
                    &mut acc.lower_ink,
                    rows.tops,
                    rows.bottoms,
                    (row, physical, ink.0, ink.1, top, bottom),
                ),
                _ => {}
            }
        }
    }
    Ok(())
}

pub(super) fn note_groups(
    doc: &roxmltree::Document<'_>,
    rows: &Rows<'_>,
    geometry: &mut [MeasuredRowGeometry],
    acc: &mut PageInk,
) -> Result<(), Error> {
    for group in doc
        .descendants()
        .filter(|n| n.attribute("data-print-slur") == Some("true"))
    {
        let row = index(group, "data-row")?;
        let part = index(group, "data-part")?;
        let s = index(group, "data-staff")?;
        let end = index(group, "data-end-staff")?;
        let first = rows
            .refs
            .iter()
            .position(|r| *r == (part, s.min(end)))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        let last = rows
            .refs
            .iter()
            .position(|r| *r == (part, s.max(end)))
            .ok_or(Error::InvalidGeneratedGeometry)?;
        if row >= rows.old.len() {
            return Err(Error::InvalidGeneratedGeometry);
        }
        for path in group
            .children()
            .filter(|n| n.attribute("class") == Some("acorde-slur"))
        {
            let values: Vec<f32> = path
                .attribute("d")
                .unwrap_or("")
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter_map(|v| v.parse().ok())
                .collect();
            if values.len() != 10 || values.iter().any(|v| !v.is_finite()) {
                return Err(Error::InvalidGeneratedGeometry);
            }
            // A slur whose end notes are drawn on another staff (cross-staff notes in
            // one voice) joins those staves even when its voice belongs to one; its
            // interior ink moves with their gap and must not reserve it. Only the
            // slur's own part has such staves: an end high above its staff is still
            // its staff's, however close another part's staff sits.
            let nearest = |y: f32| {
                (0..rows.refs.len())
                    .filter(|&staff| rows.refs[staff].0 == part)
                    .min_by(|&a, &b| {
                        let distance = |staff: usize| {
                            (rows.tops[row][staff] - y)
                                .max(y - rows.bottoms[row][staff])
                                .max(0.0)
                        };
                        distance(a).total_cmp(&distance(b))
                    })
                    .unwrap_or(first)
            };
            let written = (first, last);
            let (mut first, mut last) = (
                first.min(nearest(values[1])).min(nearest(values[5])),
                last.max(nearest(values[1])).max(nearest(values[5])),
            );
            let curve = Curve {
                row,
                first_staff: first,
                last_staff: last,
                written,
                p: [
                    values[0], values[1], values[2], values[3], values[4], values[5],
                ],
            };
            // A slur arched over cross-staff notes reaches toward the other
            // staff and moves with their gap. Its apex then joins both staves
            // for the room it reserves; marks placed later still avoid it.
            // An apex that only dips into the gap, nearer the other staff than
            // its own, stays its own staff's ink: only one that reaches that
            // staff (over notes drawn there) joins it.
            if let Some((low, high)) = curve.range(f32::NEG_INFINITY, f32::INFINITY) {
                let same_part = |s: usize| rows.refs[s].0 == part;
                let (a, b) = (nearest(low), nearest(high));
                if same_part(a) && (a >= first || low <= rows.bottoms[row][a]) {
                    first = first.min(a);
                }
                if same_part(b) && (b <= last || high >= rows.tops[row][b]) {
                    last = last.max(b);
                }
            }
            if let Some((low, high)) = curve.range(f32::NEG_INFINITY, f32::INFINITY) {
                acc.above[row][first] =
                    acc.above[row][first].max((rows.tops[row][first] - low) / SPACE);
                acc.below[row][last] =
                    acc.below[row][last].max((high - rows.bottoms[row][last]) / SPACE);
                if first == last && acc.lyric_verses[row][first] > 0 {
                    geometry[row].lyric_baselines_u[first] = geometry[row].lyric_baselines_u[first]
                        .max(
                            (high - rows.bottoms[row][first] + CLEARANCE) / SPACE
                                + crate::render::print_lyric_ascent_u(),
                        );
                }
            }
            for segment in 0..32 {
                let left = curve.p[0] + (curve.p[4] - curve.p[0]) * segment as f32 / 32.0;
                let right = curve.p[0] + (curve.p[4] - curve.p[0]) * (segment + 1) as f32 / 32.0;
                if let Some((top, bottom)) = curve.range(left.min(right), left.max(right)) {
                    // A cross-staff connector intentionally occupies the interior gap.
                    // Only its exterior edges reserve room beyond its endpoint staves.
                    reserve_ink(
                        &mut acc.upper_ink,
                        &mut acc.lower_ink,
                        rows.tops,
                        rows.bottoms,
                        (
                            row,
                            first,
                            left.min(right),
                            left.max(right),
                            top,
                            if first == last {
                                bottom
                            } else {
                                rows.bottoms[row][first]
                            },
                        ),
                    );
                    if first != last {
                        reserve_ink(
                            &mut acc.upper_ink,
                            &mut acc.lower_ink,
                            rows.tops,
                            rows.bottoms,
                            (
                                row,
                                last,
                                left.min(right),
                                left.max(right),
                                rows.tops[row][last],
                                bottom,
                            ),
                        );
                    }
                }
            }
            acc.curves.push(curve);
        }
    }
    Ok(())
}

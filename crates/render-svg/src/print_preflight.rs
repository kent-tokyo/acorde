//! Final-curve clearance for measured print, before physical pagination is frozen.
//! Coordinates here are the renderer's internal units; only staff-space deltas leave this pass.
use crate::render::MeasuredRowGeometry;
use crate::{MeasuredEngravingError as Error, TextFont};
use acorde_core::Score;
use acorde_layout::PrintLayoutResult;

const SPACE: f32 = 1.8 * 4.0;
const CLEARANCE: f32 = 0.45 * SPACE;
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
    let mut row_for_measure = std::collections::HashMap::new();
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
    let mut above = vec![vec![0.0_f32; refs.len()]; old.len()];
    let mut below = above.clone();
    let mut upper_ink = vec![vec![Vec::new(); refs.len()]; old.len()];
    let mut lower_ink = upper_ink.clone();
    let mut lyric_line_ink = upper_ink.clone();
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
    let mut curves = Vec::new();
    let mut stems = Vec::new();
    let mut note_bounds = Vec::new();
    // Drawn rests: (row, staff, left, right, top, bottom).
    let mut rest_bounds: Vec<(usize, usize, f32, f32, f32, f32)> = Vec::new();
    let mut rolls = Vec::new();
    let mut ink_obstacles = Vec::new();
    // Ink between two staves of a part that moves with the gap between them (cross-staff
    // beams, their stems and marks placed against them), and its boxes for text placement.
    let mut gap_ink: Vec<GapInk> = Vec::new();
    let mut floating_obstacles = Vec::new();
    // Beams of cross-staff groups: (row, upper staff, left, right, top, bottom, anchor).
    let mut cross_beams: Vec<(usize, usize, f32, f32, f32, f32, f32)> = Vec::new();
    let mut lyric_ink = Vec::new();
    // Lyric hyphens and melisma lines: (row, left, right, top, bottom).
    let mut lyric_lines: Vec<(usize, f32, f32, f32, f32)> = Vec::new();
    let mut barlines = Vec::new();
    // Ottava marks wait for the slurs: (page, source range, placed above, owned boxes).
    type OwnedBox = (usize, usize, bool, f32, f32, f32, f32);
    let mut pending_ottavas: Vec<(usize, std::ops::Range<usize>, bool, Vec<OwnedBox>)> = Vec::new();
    // Clef and key signature ink beside each staff: (row, staff, left, right, top, bottom).
    let mut signature_ink: Vec<(usize, usize, f32, f32, f32, f32)> = Vec::new();
    // Tuplet digits and brackets as drawn: (row, staff, left, right, top, bottom).
    let mut tuplet_bounds: Vec<(usize, usize, f32, f32, f32, f32)> = Vec::new();
    for (page_index, svg) in pages.iter().enumerate() {
        let doc = roxmltree::Document::parse(svg).map_err(|_| Error::InvalidGeneratedGeometry)?;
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
            for row in 0..tops.len() {
                if top <= bottoms[row][bottoms[row].len() - 1] && bottom >= tops[row][0] {
                    barlines.push((row, x1.min(x2) - half, x1.max(x2) + half, top, bottom));
                }
            }
        }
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
            let row = (0..tops.len())
                .filter(|&row| !tops[row].is_empty())
                .min_by(|&a, &b| {
                    let distance = |row: usize| {
                        (tops[row][0] - centre)
                            .max(centre - bottoms[row][bottoms[row].len() - 1])
                            .max(0.0)
                    };
                    distance(a).total_cmp(&distance(b))
                });
            if let Some(row) = row {
                ink_obstacles.push((row, xs.0, xs.1, ys.0, ys.1));
                // A sharp rising over its staff is kept for an ottava or pedal hung
                // in the gap above (below): it holds that ink too, below.
                if let Some(staff) = (0..tops[row].len()).min_by(|&a, &b| {
                    let distance = |s: usize| {
                        (tops[row][s] - centre)
                            .max(centre - bottoms[row][s])
                            .max(0.0)
                    };
                    distance(a).total_cmp(&distance(b))
                }) {
                    signature_ink.push((row, staff, xs.0, xs.1, ys.0, ys.1));
                }
            }
        }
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
            let row = tops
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
            above[row][0] = above[row][0].max((tops[row][0] - top) / SPACE + 0.2);
            // Words placed beside the bracket (a tempo change inside an ending) must not
            // sit on its line.
            let (left, right) = coordinates
                .as_chunks::<2>()
                .0
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), point| {
                    (l.min(point[0]), r.max(point[0]))
                });
            ink_obstacles.push((row, left, right, top - 0.1 * SPACE, top + 0.1 * SPACE));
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
                let ink = font.measure(label.text().unwrap_or(""), value("font-size")?)?;
                ink_obstacles.push((
                    row,
                    x + ink.left_mm,
                    x + ink.right_mm,
                    y + ink.top_mm,
                    y + ink.bottom_mm,
                ));
            }
        }
        for mark in doc
            .descendants()
            .filter(|n| n.attribute("data-print-articulation") == Some("true"))
        {
            // Text ornaments are moved by the text pass; do not make their own
            // original boxes into obstacles against that same text.
            if mark.descendants().any(|n| n.has_tag_name("text")) {
                continue;
            }
            let row = *row_for_measure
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
            ink_obstacles.push((row, left, right, top, bottom));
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
                    score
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
            let staff = refs
                .iter()
                .position(|r| *r == (part, physical_staff))
                .ok_or(Error::InvalidGeneratedGeometry)?;
            reserve_ink(
                &mut upper_ink,
                &mut lower_ink,
                &tops,
                &bottoms,
                (row, staff, left, right, top, bottom),
            );
            // A mark under a note sits between it and the words: the lyric line
            // goes below it (Mahler, "Gieng heut morgen", bar 2: a staccato under
            // a low A was pushed beneath its syllable, away from the note).
            if top > bottoms[row][staff] && lyric_verses[row][staff] > 0 {
                geometry[row].lyric_baselines_u[staff] = geometry[row].lyric_baselines_u[staff]
                    .max(
                        (bottom - bottoms[row][staff] + CLEARANCE) / SPACE
                            + crate::render::print_lyric_ascent_u(),
                    );
            }
        }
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
            let row = *row_for_measure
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
                    let upper = refs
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
                .filter(|&(upper, _)| upper + 1 < refs.len() && refs[upper + 1].0 == part);
            if let Some((upper, f)) = anchor {
                cross_beams.push((row, upper, left, right, top, bottom, f));
                if f > 0.001 && f < 0.999 {
                    gap_ink.push((row, upper, left, right, top, f, bottom, f));
                    floating_obstacles.push((row, left, right, top, bottom));
                } else {
                    ink_obstacles.push((row, left, right, top, bottom));
                    reserve_ink(
                        &mut upper_ink,
                        &mut lower_ink,
                        &tops,
                        &bottoms,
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
            ink_obstacles.push((row, left, right, top, bottom));
            let staff = index(owner, "data-staff")?;
            let measure = index(owner, "data-measure")?;
            let bar = score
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
                let physical = refs
                    .iter()
                    .position(|r| *r == (part, staff))
                    .ok_or(Error::InvalidGeneratedGeometry)?;
                reserve_ink(
                    &mut upper_ink,
                    &mut lower_ink,
                    &tops,
                    &bottoms,
                    (row, physical, left, right, top, bottom),
                );
            }
        }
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
            let row = *row_for_measure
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
                    score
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
            let physical = refs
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
            let ink = font.measure(text.text().unwrap_or(""), size)?;
            let start = x - match text.attribute("text-anchor") {
                Some("middle") => ink.advance_mm / 2.0,
                Some("end") => ink.advance_mm,
                _ => 0.0,
            };
            if ink.has_ink {
                let bottom = y + ink.bottom_mm;
                if bottom > bottoms[row][physical] && sung_word(text.text().unwrap_or("")) {
                    lyric_line_ink[row][physical].push((
                        start + ink.left_mm - LYRIC_LINE_PAD,
                        start + ink.right_mm + LYRIC_LINE_PAD,
                        bottom - bottoms[row][physical],
                    ));
                }
                lyric_ink.push((
                    row,
                    start + ink.left_mm,
                    start + ink.right_mm,
                    y + ink.top_mm,
                    y + ink.bottom_mm,
                ));
                above[row][physical] =
                    above[row][physical].max((tops[row][physical] - (y + ink.top_mm)) / SPACE);
                reserve_ink(
                    &mut upper_ink,
                    &mut lower_ink,
                    &tops,
                    &bottoms,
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
                .and_then(|m| row_for_measure.get(&m).copied());
            if let (Some(part), Some(staff), Some(row), Some(l), Some(r), Some(t), Some(b)) = (
                part,
                staff,
                row,
                value("data-print-left"),
                value("data-print-right"),
                value("data-print-top"),
                value("data-print-bottom"),
            ) && let Some(physical) = refs.iter().position(|s| *s == (part, staff))
                && [l, r, t, b].iter().all(|v| v.is_finite())
            {
                tuplet_bounds.push((row, physical, l, r, t, b));
            }
        }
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
                    let (x1, y1, x2, y2) =
                        (number("x1")?, number("y1")?, number("x2")?, number("y2")?);
                    boxes.push((
                        x1.min(x2),
                        x1.max(x2),
                        y1.min(y2) - 0.1 * SPACE,
                        y1.max(y2) + 0.1 * SPACE,
                    ));
                } else if node.has_tag_name("text") {
                    let (x, y, size) = (number("x")?, number("y")?, number("font-size")?);
                    let ink = font.measure(node.text().unwrap_or(""), size)?;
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
                for (row, (row_tops, row_bottoms)) in tops.iter().zip(&bottoms).enumerate() {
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
                        let part = refs[physical].0;
                        refs.iter().position(|r| *r == (part, s))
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
                    && refs[physical - 1].0 == refs[physical].0
                    && center - bottoms[row][physical - 1] < tops[row][physical] - center
                {
                    physical -= 1;
                    place_above = false;
                } else if !place_above
                    && physical + 1 < tops[row].len()
                    && refs[physical + 1].0 == refs[physical].0
                    && tops[row][physical + 1] - center < center - bottoms[row][physical]
                {
                    physical += 1;
                    place_above = true;
                }
                owned.push((row, physical, place_above, left, right, top, bottom));
            }
            if !owned.is_empty() {
                pending_ottavas.push((page_index, mark.range(), mark_above, owned));
            }
        }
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
            let Some(row) = tops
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
                tops[row]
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
                ink_obstacles.push((
                    row,
                    x.min(a) - 0.15 * SPACE,
                    x.max(a) + 0.15 * SPACE,
                    y.min(b) - 0.15 * SPACE,
                    y.max(b) + 0.15 * SPACE,
                ));
                if let Some(staff) = staff {
                    reserve_ink(
                        &mut upper_ink,
                        &mut lower_ink,
                        &tops,
                        &bottoms,
                        (row, staff, x.min(a), x.max(a), y.min(b), y.max(b)),
                    );
                }
            }
        }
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
            let staff = refs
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
            if y + 0.1 * SPACE > bottoms[row][staff] {
                lyric_line_ink[row][staff].push((
                    x1.min(x2) - LYRIC_LINE_PAD,
                    x1.max(x2) + LYRIC_LINE_PAD,
                    y + 0.1 * SPACE - bottoms[row][staff],
                ));
            }
            lyric_lines.push((
                row,
                x1.min(x2),
                x1.max(x2),
                y - 0.1 * SPACE,
                y + 0.1 * SPACE,
            ));
            reserve_ink(
                &mut upper_ink,
                &mut lower_ink,
                &tops,
                &bottoms,
                (
                    row,
                    staff,
                    x1.min(x2),
                    x1.max(x2),
                    y - 0.1 * SPACE,
                    y + 0.1 * SPACE,
                ),
            );
            if y < tops[row][staff] {
                above[row][staff] = above[row][staff].max((tops[row][staff] - y) / SPACE + 0.1);
            } else {
                lyric_verses[row][staff] = lyric_verses[row][staff].max(verse);
            }
        }
        for roll in doc
            .descendants()
            .filter(|n| n.attribute("class") == Some("acorde-arpeggio"))
        {
            let owner = roll
                .parent_element()
                .ok_or(Error::InvalidGeneratedGeometry)?;
            let row = *row_for_measure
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
            rolls.push((row, l, r, t, b));
        }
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
            let source = score
                .parts
                .get(p)
                .and_then(|p| p.staves.get(s))
                .and_then(|s| s.measures.get(m))
                .and_then(|m| m.voices.get(v))
                .and_then(|v| v.get(i))
                .ok_or(Error::InvalidGeneratedGeometry)?;
            let physical = source.cross_staff.as_ref().map_or(s, |c| c.target_staff);
            let staff = refs
                .iter()
                .position(|r| *r == (p, physical))
                .ok_or(Error::InvalidGeneratedGeometry)?;
            let row = *row_for_measure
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
            note_bounds.push((row, staff, x - rx, x + rx, y - ry, y + ry));
            above[row][staff] = above[row][staff].max((tops[row][staff] - y + ry) / SPACE);
            below[row][staff] = below[row][staff].max((y + ry - bottoms[row][staff]) / SPACE);
        }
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
                refs.iter().position(|r| *r == (p, s)),
                row_for_measure.get(&m),
            ) else {
                continue;
            };
            rest_bounds.push((row, staff, l, r, t, b));
        }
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
            let row = *row_for_measure
                .get(&measure)
                .ok_or(Error::InvalidGeneratedGeometry)?;
            let staff = refs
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
            stems.extend(
                refs.iter()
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
                    let notes = score
                        .parts
                        .get(part)?
                        .staves
                        .get(refs[staff].1)?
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
                    &mut upper_ink,
                    &mut lower_ink,
                    &tops,
                    &bottoms,
                    (
                        row,
                        staff,
                        x - 0.3 * SPACE,
                        x + 0.3 * SPACE,
                        y1.min(y2) - 0.3 * SPACE,
                        y1.max(y2) + 0.3 * SPACE,
                    ),
                );
                above[row][staff] = above[row][staff].max((tops[row][staff] - y1.min(y2)) / SPACE);
                below[row][staff] =
                    below[row][staff].max((y1.max(y2) - bottoms[row][staff]) / SPACE);
            } else if let Some(note) = stem
                .ancestors()
                .find(|n| n.attribute("data-acorde-kind") == Some("note"))
            {
                // A cross-staff stem runs from its note, which stays with the staff it
                // is drawn on, to its beam, which moves with the gap as the beam does.
                // A flagged stem has no beam: all of it stays with its note's staff.
                let physical = score
                    .parts
                    .get(part)
                    .and_then(|p| p.staves.get(refs[staff].1))
                    .and_then(|s| s.measures.get(measure))
                    .and_then(|m| m.voices.get(index(note, "data-voice").ok()?))
                    .and_then(|v| v.get(index(note, "data-note").ok()?))
                    .map(|n| {
                        n.cross_staff
                            .as_ref()
                            .map_or(refs[staff].1, |c| c.target_staff)
                    })
                    .and_then(|s| refs.iter().position(|r| *r == (part, s)))
                    .ok_or(Error::InvalidGeneratedGeometry)?;
                let (top, bottom) = (y1.min(y2), y1.max(y2));
                let beam = cross_beams.iter().find(|&&(r, _, l, h, t, b, _)| {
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
                        let beam_at_top =
                            (top - (t + b) / 2.0).abs() < (bottom - (t + b) / 2.0).abs();
                        let (ft, fb) = if beam_at_top { (f, side) } else { (side, f) };
                        if (ft - fb).abs() < 0.001 && !(0.001..=0.999).contains(&ft) {
                            reserve_ink(
                                &mut upper_ink,
                                &mut lower_ink,
                                &tops,
                                &bottoms,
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
                            gap_ink.push((row, upper, ink.0, ink.1, top, ft, bottom, fb));
                        }
                    }
                    _ if flagged => reserve_ink(
                        &mut upper_ink,
                        &mut lower_ink,
                        &tops,
                        &bottoms,
                        (row, physical, ink.0, ink.1, top, bottom),
                    ),
                    _ => {}
                }
            }
        }
        for group in doc
            .descendants()
            .filter(|n| n.attribute("data-print-slur") == Some("true"))
        {
            let row = index(group, "data-row")?;
            let part = index(group, "data-part")?;
            let s = index(group, "data-staff")?;
            let end = index(group, "data-end-staff")?;
            let first = refs
                .iter()
                .position(|r| *r == (part, s.min(end)))
                .ok_or(Error::InvalidGeneratedGeometry)?;
            let last = refs
                .iter()
                .position(|r| *r == (part, s.max(end)))
                .ok_or(Error::InvalidGeneratedGeometry)?;
            if row >= old.len() {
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
                    (0..refs.len())
                        .filter(|&staff| refs[staff].0 == part)
                        .min_by(|&a, &b| {
                            let distance = |staff: usize| {
                                (tops[row][staff] - y).max(y - bottoms[row][staff]).max(0.0)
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
                    let same_part = |s: usize| refs[s].0 == part;
                    let (a, b) = (nearest(low), nearest(high));
                    if same_part(a) && (a >= first || low <= bottoms[row][a]) {
                        first = first.min(a);
                    }
                    if same_part(b) && (b <= last || high >= tops[row][b]) {
                        last = last.max(b);
                    }
                }
                if let Some((low, high)) = curve.range(f32::NEG_INFINITY, f32::INFINITY) {
                    above[row][first] = above[row][first].max((tops[row][first] - low) / SPACE);
                    below[row][last] = below[row][last].max((high - bottoms[row][last]) / SPACE);
                    if first == last && lyric_verses[row][first] > 0 {
                        geometry[row].lyric_baselines_u[first] =
                            geometry[row].lyric_baselines_u[first].max(
                                (high - bottoms[row][first] + CLEARANCE) / SPACE
                                    + crate::render::print_lyric_ascent_u(),
                            );
                    }
                }
                for segment in 0..32 {
                    let left = curve.p[0] + (curve.p[4] - curve.p[0]) * segment as f32 / 32.0;
                    let right =
                        curve.p[0] + (curve.p[4] - curve.p[0]) * (segment + 1) as f32 / 32.0;
                    if let Some((top, bottom)) = curve.range(left.min(right), left.max(right)) {
                        // A cross-staff connector intentionally occupies the interior gap.
                        // Only its exterior edges reserve room beyond its endpoint staves.
                        reserve_ink(
                            &mut upper_ink,
                            &mut lower_ink,
                            &tops,
                            &bottoms,
                            (
                                row,
                                first,
                                left.min(right),
                                left.max(right),
                                top,
                                if first == last {
                                    bottom
                                } else {
                                    bottoms[row][first]
                                },
                            ),
                        );
                        if first != last {
                            reserve_ink(
                                &mut upper_ink,
                                &mut lower_ink,
                                &tops,
                                &bottoms,
                                (
                                    row,
                                    last,
                                    left.min(right),
                                    left.max(right),
                                    tops[row][last],
                                    bottom,
                                ),
                            );
                        }
                    }
                }
                curves.push(curve);
            }
        }
    }
    for &ink in &note_bounds {
        reserve_ink(&mut upper_ink, &mut lower_ink, &tops, &bottoms, ink);
    }
    // An ottava's label and line sit at a fixed lane over the notes, but a slur
    // or a note on its side may rise past that lane: move the whole mark out
    // beyond them, then reserve it where it is drawn.
    let mut ottava_shifts: Vec<(usize, std::ops::Range<usize>, f32)> = Vec::new();
    // A tuplet's digit later moves past the slurs over it (below), so the
    // ottava keeps clear of it where it will stand, not where it is drawn now
    // (Medtner, op. 35 no. 4, bar 75: an "8va" set on a "3" lifted over a slur).
    let cleared_tuplets: Vec<(usize, usize, f32, f32, f32, f32)> = tuplet_bounds
        .iter()
        .map(|&(row, staff, left, right, top, bottom)| {
            let under = (top + bottom) / 2.0 > (tops[row][staff] + bottoms[row][staff]) / 2.0;
            let mut shift = 0.0_f32;
            for _ in 0..=curves.len().min(256) {
                let previous = shift;
                for curve in curves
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
    for (page_index, range, mark_above, owned) in pending_ottavas {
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
                    &gap_ink,
                    &upper_ink,
                    &lower_ink,
                )
            })
            .collect();
        let movable = floating.iter().all(Option::is_none)
            && owned.iter().all(|&(_, _, above, ..)| above == mark_above);
        for _ in 0..if movable { 64 } else { 0 } {
            let previous = dy;
            for &(row, physical, place_above, left, right, top, bottom) in &owned {
                let (top, bottom) = (top + dy, bottom + dy);
                let obstacles = curves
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
                        note_bounds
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
                gap_ink.push((row, u, left, right, top, f, bottom, f));
                floating_obstacles.push((row, left, right, top, bottom));
                continue;
            }
            let (top, bottom) = (top + dy, bottom + dy);
            placed.push((page_index, row, physical, left, right, top, bottom));
            // Directions and dynamics placed later keep clear of the label and line, by
            // a word's gap beside them: "tenuto" set flush against a "Ped." starting
            // with it read as "tenutoPed." (Medtner, op. 35 no. 3, bar 65).
            let beside = WORD_BESIDE_LABEL_U * SPACE;
            ink_obstacles.push((row, left - beside, right + beside, top, bottom));
            if place_above {
                above[row][physical] =
                    above[row][physical].max((tops[row][physical] - top) / SPACE);
            } else {
                below[row][physical] =
                    below[row][physical].max((bottom - bottoms[row][physical]) / SPACE);
            }
            reserve_ink(
                &mut upper_ink,
                &mut lower_ink,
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
                for &ink in signature_ink.iter().filter(|&&(r, s, l, h, ..)| {
                    r == row && s == across && l < right + CLEARANCE && h > left - CLEARANCE
                }) {
                    reserve_ink(&mut upper_ink, &mut lower_ink, &tops, &bottoms, ink);
                }
            }
        }
        if dy.abs() > 0.001 {
            ottava_shifts.push((page_index, range, dy));
        }
    }
    for (page_index, svg) in pages.iter_mut().enumerate() {
        let doc = roxmltree::Document::parse(svg).map_err(|_| Error::InvalidGeneratedGeometry)?;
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
        let mut placed: Vec<(usize, usize, f32, f32, f32, f32)> = Vec::new();
        // Tuplet digits and analysis labels (harmony text), kept apart for the
        // gap reservation below.
        let mut tuplet_ink: Vec<(usize, usize, f32, f32, f32, f32)> = Vec::new();
        let mut analysis_ink: Vec<(usize, usize, f32, f32, f32, f32)> = Vec::new();
        // Placed expression words ("cresc.", "dim."), for the dashed lines that continue them.
        let mut words: Vec<(usize, usize, f32, f32, f32, f32)> = Vec::new();
        // The staff each word was written on, which it may have left for the next
        // staff of its instrument to clear the notes between them.
        let mut word_staves: Vec<usize> = Vec::new();
        // Fermatas, as drawn: (row, left, right, top, bottom). A tuplet's digit
        // moves past one rather than through it (Liszt, Sonetto 123, bar 48: a
        // fermata on a rest stood on the "6" of a group from the staff below).
        let mut fermatas: Vec<(usize, f32, f32, f32, f32)> = Vec::new();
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
                .and_then(|m| row_for_measure.get(&m).copied())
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
                fermatas.push((row, l, r, t, b));
            }
        }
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
            let staff = refs
                .iter()
                .position(|r| *r == (part, source_staff))
                .ok_or(Error::InvalidGeneratedGeometry)?;
            let row = *row_for_measure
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
            let staff = (0..refs.len())
                .filter(|&s| {
                    refs[s].0 == part
                        && (s == staff
                            || if under {
                                top >= tops[row][s]
                            } else {
                                bottom <= bottoms[row][s]
                            })
                })
                .min_by(|&a, &b| {
                    let distance = |s: usize| {
                        let center = (top + bottom) / 2.0;
                        (tops[row][s] - center)
                            .max(center - bottoms[row][s])
                            .max(0.0)
                    };
                    distance(a)
                        .total_cmp(&distance(b))
                        .then_with(|| (a != staff).cmp(&(b != staff)))
                })
                .unwrap_or(staff);
            let mut shift = if under {
                (bottoms[row][staff] + CLEARANCE - top).max(0.0)
            } else {
                (tops[row][staff] - CLEARANCE - bottom).min(0.0)
            };
            let mut past_fermata = false;
            for _ in 0..=curves.len().min(256) {
                let previous = shift;
                for curve in curves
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
                let notes = note_bounds
                    .iter()
                    .filter(|_| past_fermata)
                    .filter(|n| n.0 == row)
                    .map(|&(_, _, l, r, t, b)| (row, l, r, t, b));
                for (_, l, r, t, b) in fermatas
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
            if under && staff + 1 < refs.len() && refs[staff + 1].0 == part {
                let limit = bottoms[row][staff] + 0.5 * geometry[row].minimum_gaps_u[staff] * SPACE;
                if top + shift > limit {
                    shift = (limit - top).max(0.0);
                }
            } else if !under && staff > 0 && refs[staff - 1].0 == part {
                let limit =
                    tops[row][staff] - 0.5 * geometry[row].minimum_gaps_u[staff - 1] * SPACE;
                if bottom + shift < limit {
                    shift = (limit - bottom).min(0.0);
                }
            }
            let ink = (row, staff, left, right, top + shift, bottom + shift);
            // Reserve a cross-staff tuplet against the exterior staff on its
            // authored side, rather than increasing the interior beam gap.
            above[row][staff] = above[row][staff].max((tops[row][staff] - ink.4) / SPACE);
            below[row][staff] = below[row][staff].max((ink.5 - bottoms[row][staff]) / SPACE);
            if lyric_verses[row][staff] > 0 {
                geometry[row].lyric_baselines_u[staff] = geometry[row].lyric_baselines_u[staff]
                    .max(
                        (ink.5 - bottoms[row][staff] + CLEARANCE) / SPACE
                            + crate::render::print_lyric_ascent_u(),
                    );
            }
            tuplet_ink.push(ink);
            placed.push(ink);
            if shift.abs() > 0.001 {
                replacements.push((mark.range(), format!("<g data-print-tuplet-shift=\"{shift}\" transform=\"translate(0 {shift})\">{}</g>", &svg[mark.range()])));
            }
        }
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
            let source = score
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
            let staff = refs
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
            let first = *row_for_measure
                .get(&start[2])
                .ok_or(Error::InvalidGeneratedGeometry)?;
            let last = *row_for_measure
                .get(&end[2])
                .ok_or(Error::InvalidGeneratedGeometry)?;
            let row = (first..=last)
                .min_by(|&a, &b| {
                    let distance =
                        |r: usize| ((top + bottom) - (tops[r][staff] + bottoms[r][staff])).abs();
                    distance(a).total_cmp(&distance(b))
                })
                .ok_or(Error::InvalidGeneratedGeometry)?;
            // The rendered span may be one of several numbered wedges starting on the
            // same note. Its actual side is encoded by the placement geometry; the
            // note's single legacy flag cannot describe every wedge.
            let under = top + bottom >= tops[row][staff] + bottoms[row][staff];
            let mut shift = if under {
                (bottoms[row][staff] + CLEARANCE - top).max(0.0)
            } else {
                (tops[row][staff] - CLEARANCE - bottom).min(0.0)
            };
            // A dynamic written on the note where the wedge starts comes first and
            // the wedge follows it on the same line, as engravers set "p <". Drawn
            // from the note itself the wedge ran under the letters, and the "pp"
            // was pushed below it, nearer the next system than its own staff
            // (Morricone, "The Mission", double bass, bar 1, v113 print holdout).
            let start_address = owner.attribute("data-start-note-addr");
            let mut trimmed_path = None;
            if let Some((dynamic_right, dynamic_top, dynamic_bottom)) = doc
                .descendants()
                .filter(|n| n.attribute("class") == Some("acorde-dynamic"))
                .filter(|n| {
                    n.ancestors()
                        .find_map(|a| a.attribute("data-print-note-addr"))
                        .is_some_and(|a| Some(a) == start_address)
                })
                .filter_map(|n| {
                    let number = |name: &str| {
                        n.attribute(name)
                            .and_then(|v| v.parse::<f32>().ok())
                            .filter(|v| v.is_finite())
                    };
                    Some((
                        number("data-print-left")?,
                        number("data-print-right")?,
                        number("data-print-top")?,
                        number("data-print-bottom")?,
                    ))
                })
                .find(|&(l, r, t, b)| {
                    l <= left + 0.5 * SPACE
                        && r > left
                        && (t + b >= tops[row][staff] + bottoms[row][staff]) == under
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
                        moved[0],
                        moved[1],
                        moved[2],
                        moved[3],
                        moved[4],
                        moved[5],
                        moved[6],
                        moved[7]
                    ));
                    left = start;
                    let level = (dynamic_top + dynamic_bottom) / 2.0 - (top + bottom) / 2.0;
                    // Level with the letters, but never into the staff or onto a
                    // stem the wedge passes; the passes below clear other ink.
                    let mut floor = if under {
                        bottoms[row][staff] + CLEARANCE - top
                    } else {
                        tops[row][staff] - CLEARANCE - bottom
                    };
                    for &(r, s, x, t, b) in &stems {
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
                (0..refs.len())
                    .min_by(|&x, &y| {
                        let distance = |s: usize| {
                            let center = (t + b) / 2.0;
                            (tops[row][s] - center)
                                .max(center - bottoms[row][s])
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
                note_bounds.iter().any(|&(r, s, l, h, t, b)| {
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
            for _ in
                0..=(curves.len() + note_bounds.len() + placed.len() + ink_obstacles.len()).min(256)
            {
                let previous = shift;
                for curve in curves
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
                for &(r, s, l, h, t, b) in note_bounds.iter().chain(&placed) {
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
                for &(r, l, h, t, b) in ink_obstacles.iter().chain(&floating_obstacles) {
                    if r == row
                        && (if under {
                            t >= bottoms[row][staff] - 0.5 * SPACE
                        } else {
                            b <= tops[row][staff] + 0.5 * SPACE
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
                let verses = lyric_verses[row][staff];
                if under && verses > 0 {
                    let lyric_bottom = bottoms[row][staff]
                        + (geometry[row].lyric_baselines_u[staff]
                            + f32::from(verses - 1) * crate::render::lyric_verse_spacing_u()
                            + 0.25 * crate::render::print_lyric_font_size_u())
                            * SPACE;
                    let lyric_top = bottoms[row][staff]
                        + (geometry[row].lyric_baselines_u[staff]
                            - crate::render::print_lyric_ascent_u())
                            * SPACE;
                    if top + shift - CLEARANCE < lyric_bottom
                        && bottom + shift + CLEARANCE > lyric_top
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
            let own_ink = note_bounds
                .iter()
                .filter(|&&(r, s, l, h, ..)| {
                    r == row && s == staff && left < h + CLEARANCE && right > l - CLEARANCE
                })
                .map(|&(.., t, b)| (t, b))
                .chain(
                    ink_obstacles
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
                    curves
                        .iter()
                        .filter(|c| c.row == row && c.first_staff != c.last_staff && own_curve(c))
                        .filter_map(|c| c.range(left - CLEARANCE, right + CLEARANCE)),
                );
            let (own_top, own_bottom) = own_ink.fold(
                (tops[row][staff], bottoms[row][staff]),
                |(lo, hi), (t, b)| (lo.min(t), hi.max(b)),
            );
            // A wedge resting on a beam joining the staves moves with it as the gap
            // grows, and the gap clears it: the bound does not apply.
            let floating = resting_on_gap_ink(
                (row, left, right, top + shift, bottom + shift),
                !under,
                &refs,
                &tops,
                &bottoms,
                &gap_ink,
                &upper_ink,
                &lower_ink,
            )
            .is_some();
            if floating {
            } else if under && staff + 1 < refs.len() && refs[staff + 1].0 == start[0] {
                let limit = own_bottom + 0.5 * geometry[row].minimum_gaps_u[staff] * SPACE;
                if top + shift > limit {
                    shift = limit - top;
                }
            } else if !under && staff > 0 && refs[staff - 1].0 == start[0] {
                let limit = own_top - 0.5 * geometry[row].minimum_gaps_u[staff - 1] * SPACE;
                if bottom + shift < limit {
                    shift = limit - bottom;
                }
            }
            above[row][staff] =
                above[row][staff].max((tops[row][staff] - top - shift) / SPACE + 0.45);
            below[row][staff] =
                below[row][staff].max((bottom + shift - bottoms[row][staff]) / SPACE + 0.45);
            placed.push((row, staff, left, right, top + shift, bottom + shift));
            let element = match (&trimmed_path, hairpin.attribute("d")) {
                (Some(path), Some(original)) => svg[hairpin.range()].replacen(
                    &format!("d=\"{original}\""),
                    &format!("d=\"{path}\""),
                    1,
                ),
                _ => svg[hairpin.range()].to_string(),
            };
            if shift.abs() > 0.001 {
                replacements.push((hairpin.range(), format!("<g data-print-hairpin-shift=\"{shift}\" transform=\"translate(0 {shift})\">{element}</g>")));
            } else if trimmed_path.is_some() {
                replacements.push((hairpin.range(), element));
            }
        }
        // A dashed line's own height, reserved where it passes a neighbouring staff's
        // tuplet bracket in the gap, which otherwise stood level with it.
        let mut dash_ink: Vec<(usize, usize, f32, f32, f32, f32)> = Vec::new();
        // Dashed lines continuing words ("cresc. - - -"), by the written part and staff
        // of their start note, their side and their drawn extent on one system.
        let dash_lines: Vec<(usize, usize, bool, usize, f32, f32, f32)> = doc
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
        for text in doc.descendants().filter(|n| {
            (n.has_tag_name("text") || n.attribute("class") == Some("acorde-dynamic"))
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
            let mut staff = refs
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
                    && let Some(target) = score
                        .parts
                        .get(*part)
                        .and_then(|p| p.staves.get(*source_staff))
                        .and_then(|s| s.measures.get(*measure))
                        .and_then(|m| m.voices.get(*voice))
                        .and_then(|v| v.get(*note))
                        .and_then(|n| n.cross_staff.as_ref())
                        .map(|c| c.target_staff)
                {
                    staff = refs
                        .iter()
                        .position(|r| *r == (*part, target))
                        .ok_or(Error::InvalidGeneratedGeometry)?;
                }
            }
            let row = *row_for_measure
                .get(&m)
                .ok_or(Error::InvalidGeneratedGeometry)?;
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
                font.measure(text.text().unwrap_or(""), number("font-size")?)?
            };
            if let Some(shape @ ("rectangle" | "square")) = text.attribute("data-acorde-enclosure")
            {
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
            let (mut left, mut right) =
                (x - anchor + metrics.left_mm, x - anchor + metrics.right_mm);
            let mark = text
                .next_siblings()
                .skip(1)
                .find(|n| n.is_element())
                .filter(|n| {
                    matches!(
                        n.attribute("class"),
                        Some("acorde-metronome" | "acorde-navigation-sign")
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
            let row_left = system_insets_mm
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
            if right - left > row_widths[row] - minimum_left - 0.25 * SPACE {
                minimum_left = row_minimum_left;
            }
            if right - left > row_widths[row] - minimum_left - 0.25 * SPACE {
                return Err(Error::DirectionTooWide);
            }
            let mut shift_x = (row_widths[row] - 0.25 * SPACE - right)
                .min(0.0)
                .max(minimum_left - left);
            left += shift_x;
            right += shift_x;
            let mut y = original_y;
            let mut under = original_y > bottoms[row][staff];
            let written_staff = staff;
            if text.attribute("class") == Some("acorde-fingering") {
                // Start next to the owning staff instead of carrying the screen
                // renderer's fixed five-space note offset into a crowded score.
                // The following pass clears actual notes, stems and other marks.
                y = if under {
                    bottoms[row][staff] + CLEARANCE - metrics.top_mm
                } else {
                    tops[row][staff] - CLEARANCE - metrics.bottom_mm
                };
            }
            if text.attribute("class") == Some("acorde-dynamic") {
                // A note may keep its voice address while moving to another staff.
                // A dynamic inside that staff follows its physical note, not the voice's staff.
                for (candidate, &(part, _)) in refs.iter().enumerate() {
                    if part == p
                        && original_y + metrics.bottom_mm > tops[row][candidate]
                        && original_y + metrics.top_mm < bottoms[row][candidate]
                    {
                        // A dynamic of one staff reaching into its neighbour stays in
                        // the gap between them, not on the neighbour's far side.
                        under = match candidate.cmp(&staff) {
                            std::cmp::Ordering::Less => true,
                            std::cmp::Ordering::Greater => false,
                            std::cmp::Ordering::Equal => {
                                original_y > (tops[row][candidate] + bottoms[row][candidate]) / 2.0
                            }
                        };
                        staff = candidate;
                        y = if under {
                            bottoms[row][staff] + CLEARANCE - metrics.top_mm
                        } else {
                            tops[row][staff] - CLEARANCE - metrics.bottom_mm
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
                && lyric_verses[row][staff] > 0;
            if reserve_lyrics {
                y = bottoms[row][staff] + CLEARANCE - metrics.top_mm;
            }
            let mut lyric_flipped = false;
            let mut staff_scoped_text = text
                .attribute("class")
                .is_some_and(|class| class.starts_with("acorde-measure-text"))
                && !under
                && staff > 0
                && refs[staff - 1].0 == p;
            let between_own_staves = staff_scoped_text;
            // A text ornament ("tr") stays with its note: in a gap too narrow for
            // it the gap opens, rather than the mark escaping past the next staff
            // (a lower voice's trill in Bach's French Suite no. 1, Gigue, bar 2,
            // was set under the bass staff).
            let ornament = text
                .attribute("class")
                .is_some_and(|c| c.contains("acorde-trill") || c.contains("acorde-ornament"));
            // A dynamic set above the lower staff of its instrument, or moved into the
            // gap from below it, belongs to the lower staff: it opens the gap instead
            // of escaping past either staff (a bass "p" was set over the treble staff,
            // beside its tempo word, in Beethoven's Sonata no. 1, finale, bar 1).
            let gap_dynamic = text.attribute("class") == Some("acorde-dynamic")
                && if under {
                    staff < written_staff
                } else {
                    staff > 0 && refs[staff - 1].0 == p
                };
            // A pedal sign marks the beat it is written at: carried sideways past a
            // beam to the next free lane it pressed or released the pedal a bar
            // later ("Ped." set two beats late and stacked under the next one in
            // Hensel's "Nachtwanderer", bar 13). It moves aside a little at most,
            // and otherwise clears the ink vertically.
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
                    dash_lines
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
            for _ in 0..=(curves.len() + placed.len() + note_bounds.len() + rolls.len()).min(256) {
                let previous = y;
                let previous_staff = staff;
                let width = right - left;
                // Key signatures and other fixed ink also close a lane: a word moved to a
                // system's start must not land on its signature.
                let mut blocked: Vec<_> = rolls
                    .iter()
                    .chain(&ink_obstacles)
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
                for &(r, s, l, h, top, bottom) in &placed {
                    if r == row
                        && refs[s].0 == p
                        && ((under && s == staff + 1 && bottom <= tops[row][s])
                            || (!under && s + 1 == staff && top >= bottoms[row][s]))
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
                    && let Some(next_bar) = barlines
                        .iter()
                        .filter(|&&(r, l, ..)| r == row && l > bar_left + CLEARANCE)
                        .map(|&(_, l, ..)| l)
                        .min_by(f32::total_cmp)
                    && next_bar - bar_left > width + 2.0 * CLEARANCE
                {
                    blocked.push((next_bar - width - CLEARANCE, f32::INFINITY));
                }
                let mut unbarred_blocked = blocked.clone();
                for &(bar_row, bar_left, bar_right, bar_top, bar_bottom) in &barlines {
                    if bar_row == row
                        && y + metrics.bottom_mm + CLEARANCE > bar_top
                        && y + metrics.top_mm - CLEARANCE < bar_bottom
                    {
                        blocked.push((bar_left - width - CLEARANCE, bar_right + CLEARANCE));
                    }
                }
                for curve in curves.iter().filter(|c| {
                    c.row == row
                        && ((c.first_staff != c.last_staff
                            && c.first_staff <= staff
                            && staff <= c.last_staff)
                            || (beside_neighbour_slur
                                && c.first_staff == c.last_staff
                                && refs[c.first_staff].0 == p
                                && if under {
                                    c.first_staff == staff + 1
                                } else {
                                    c.last_staff + 1 == staff
                                }))
                }) {
                    for segment in 0..32 {
                        let a = curve.p[0] + (curve.p[4] - curve.p[0]) * segment as f32 / 32.0;
                        let b =
                            curve.p[0] + (curve.p[4] - curve.p[0]) * (segment + 1) as f32 / 32.0;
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
                    for &(r, s, l, h, top, bottom) in &placed {
                        if r == row
                            && (s == staff || s + 1 == staff)
                            && y + metrics.bottom_mm + CLEARANCE > top
                            && y + metrics.top_mm - CLEARANCE < bottom
                        {
                            blocked.push((l - width - SPACE, h + SPACE));
                        }
                    }
                    for &(r, s, x, top, bottom) in &stems {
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
                    row_widths[row] - 0.25 * SPACE - width,
                    blocked,
                )
                .or_else(|| {
                    // Keep the former outward escape when no horizontal lane exists.
                    // This remains a known placement limitation for crowded scores.
                    staff_scoped_text = false;
                    crate::render::nearest_text_gap(
                        left,
                        minimum_left,
                        row_widths[row] - 0.25 * SPACE - width,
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
                        row_widths[row] - 0.25 * SPACE - width,
                        unbarred_blocked,
                    )
                });
                let next = next.filter(|&next| !pedal_sign || (next - left).abs() <= 1.5 * SPACE);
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
                    let mut obstacles: Vec<(f32, f32)> = rolls
                        .iter()
                        .filter(|&&(r, l, h, _, _)| {
                            r == row && left < h + CLEARANCE && right > l - CLEARANCE
                        })
                        .map(|&(_, _, _, t, b)| (t, b))
                        .collect();
                    obstacles.extend(
                        curves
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
                let lane_curves: Vec<(f32, f32, bool)> = curves
                    .iter()
                    .filter(|c| {
                        c.row == row
                            && refs[c.first_staff].0 == p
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
                if let Some(&(low, high, _)) =
                    lane_curves.iter().find(|&&(low, high, neighbour)| {
                        // Only ink actually crossed counts; a curve merely within the
                        // clearance of the mark leaves it where it was placed.
                        neighbour && y + metrics.bottom_mm > low && y + metrics.top_mm < high
                    })
                {
                    // The mark stays in the lane: it never crosses to the far side of
                    // the neighbouring staff's slur beyond that staff's edge. Reaching a
                    // little past the edge is allowed; the gap then grows to clear it.
                    let in_lane = |candidate: f32| {
                        if under {
                            candidate + metrics.bottom_mm <= tops[row][staff + 1] + 2.0 * SPACE
                        } else {
                            candidate + metrics.top_mm >= bottoms[row][staff - 1] - 2.0 * SPACE
                        }
                    };
                    // Nor may it land on its own staff's notes, stems, marks placed there
                    // or other fixed ink, which would push it straight back.
                    let across = |l: f32, h: f32| left < h + CLEARANCE && right > l - CLEARANCE;
                    let notes: Vec<(f32, f32)> = note_bounds
                        .iter()
                        .chain(&placed)
                        .filter(|&&(r, s, l, h, _, _)| r == row && s == staff && across(l, h))
                        .map(|&(.., t, b)| (t, b))
                        .chain(
                            ink_obstacles
                                .iter()
                                .chain(&floating_obstacles)
                                .filter(|&&(r, l, h, _, _)| r == row && across(l, h))
                                .map(|&(.., t, b)| (t, b)),
                        )
                        .chain(
                            stems
                                .iter()
                                .filter(|&&(r, s, x, _, _)| r == row && s == staff && across(x, x))
                                .map(|&(.., t, b)| (t, b)),
                        )
                        .collect();
                    let off_staff = |candidate: f32| {
                        if under {
                            candidate + metrics.top_mm - CLEARANCE >= bottoms[row][staff]
                        } else {
                            candidate + metrics.bottom_mm + CLEARANCE <= tops[row][staff]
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
                for curve in curves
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
                let facing_words = words
                    .iter()
                    .filter(|&&(_, s, ..)| s != staff)
                    .map(|&ink| (ink, WORD_BESIDE_LABEL_U * SPACE));
                for ((r, s, l, h, t, b), reach) in tuplet_ink
                    .iter()
                    .map(|&ink| (ink, 2.0 * SPACE))
                    .chain(facing_words)
                    .filter(|_| analysis)
                {
                    let digit_under = t >= bottoms[row][s];
                    let digit_over = b <= tops[row][s];
                    let near = s == staff
                        || (digit_under && s + 1 == staff)
                        || (digit_over && s == staff + 1);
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
                for &(r, s, l, h, t, b) in placed.iter().chain(&note_bounds).chain(&rest_bounds) {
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
                for &(r, l, h, top, bottom) in ink_obstacles.iter().chain(&floating_obstacles) {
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
                    for &(r, s, l, h, top, bottom) in &tuplet_bounds {
                        let bracket_under =
                            (top + bottom) / 2.0 > (tops[row][s] + bottoms[row][s]) / 2.0;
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
                for &(r, s, x, top, bottom) in &stems {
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
                    lyric_ink
                        .iter()
                        .chain(&lyric_lines)
                        .find(|&&(r, l, h, top, bottom)| {
                            !reserve_lyrics
                                && r == row
                                && left < h
                                && right > l
                                && y + metrics.bottom_mm + CLEARANCE > top
                                && y + metrics.top_mm - CLEARANCE < bottom
                        })
                {
                    if under && !lyric_flipped && top > bottoms[row][staff] {
                        lyric_flipped = true;
                        under = false;
                        y = tops[row][staff] - CLEARANCE - metrics.bottom_mm;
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
                    && staff + 1 < refs.len()
                    && refs[staff + 1].0 == p
                    && y + metrics.bottom_mm + CLEARANCE > tops[row][staff + 1]
                {
                    y = bottoms[row][staff] + CLEARANCE - metrics.top_mm;
                } else if staff_scoped_text
                    && !under
                    && staff > 0
                    && refs[staff - 1].0 == p
                    && y + metrics.top_mm - CLEARANCE < bottoms[row][staff - 1]
                {
                    // Sit over the staff's own notes and slurs, not only its top
                    // line; the reservation below then opens the gap above for
                    // this text. (A slur rising over the top line otherwise
                    // touched the text, as in a v18 print holdout song.)
                    let ink_top = note_bounds
                        .iter()
                        .filter(|&&(r, s, l, h, ..)| {
                            r == row && s == staff && left < h + CLEARANCE && right > l - CLEARANCE
                        })
                        .map(|&(.., t, _)| t)
                        .chain(
                            curves
                                .iter()
                                .filter(|c| {
                                    c.row == row && c.first_staff == staff && c.last_staff == staff
                                })
                                .filter_map(|c| c.range(left - CLEARANCE, right + CLEARANCE))
                                .map(|(low, _)| low),
                        )
                        .fold(tops[row][staff], f32::min);
                    y = ink_top - CLEARANCE - metrics.bottom_mm;
                } else if !staff_scoped_text
                    && !ornament
                    && !gap_dynamic
                    && under
                    && staff + 1 < refs.len()
                    && refs[staff + 1].0 == p
                    && y + metrics.bottom_mm + CLEARANCE > tops[row][staff + 1]
                {
                    staff += 1;
                    y = y.max(bottoms[row][staff] + CLEARANCE - metrics.top_mm);
                } else if !staff_scoped_text
                    && !ornament
                    && !gap_dynamic
                    && !under
                    && staff > 0
                    && refs[staff - 1].0 == p
                    && y + metrics.top_mm - CLEARANCE < bottoms[row][staff - 1]
                {
                    staff -= 1;
                    y = y.min(tops[row][staff] - CLEARANCE - metrics.bottom_mm);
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
                    other < refs.len() && y + metrics.top_mm >= tops[row][other]
                } else {
                    other < refs.len() && y + metrics.bottom_mm <= bottoms[row][other]
                };
                // Only a stem crossing the whole gap at the mark closes every
                // height there.
                let (gap_top, gap_bottom) = if under {
                    (bottoms[row][staff], tops[row][other.min(refs.len() - 1)])
                } else {
                    (bottoms[row][other.min(refs.len() - 1)], tops[row][staff])
                };
                let spanned = stems.iter().any(|&(r, _, x, t, b)| {
                    r == row
                        && left - CLEARANCE < x
                        && x < right + CLEARANCE
                        && t <= gap_top
                        && b >= gap_bottom
                });
                if escaped && spanned {
                    let lane_y = if under {
                        bottoms[row][staff] + CLEARANCE - metrics.top_mm
                    } else {
                        tops[row][staff] - CLEARANCE - metrics.bottom_mm
                    };
                    let width = right - left;
                    let overlaps = |t: f32, b: f32| {
                        lane_y + metrics.bottom_mm + CLEARANCE > t
                            && lane_y + metrics.top_mm - CLEARANCE < b
                    };
                    let mut blocked: Vec<(f32, f32)> = note_bounds
                        .iter()
                        .chain(&rest_bounds)
                        .chain(&placed)
                        .filter(|&&(r, _, _, _, t, b)| r == row && overlaps(t, b))
                        .map(|&(_, _, l, h, _, _)| (l - width - CLEARANCE, h + CLEARANCE))
                        .collect();
                    blocked.extend(
                        stems
                            .iter()
                            .filter(|&&(r, _, _, t, b)| r == row && overlaps(t, b))
                            .map(|&(_, _, x, _, _)| (x - width - CLEARANCE, x + CLEARANCE)),
                    );
                    blocked.extend(
                        rolls
                            .iter()
                            .chain(&ink_obstacles)
                            .chain(&floating_obstacles)
                            .filter(|&&(r, _, _, t, b)| r == row && overlaps(t, b))
                            .map(|&(_, l, h, _, _)| (l - width - CLEARANCE, h + CLEARANCE)),
                    );
                    if let Some(next) = crate::render::nearest_text_gap(
                        left,
                        minimum_left,
                        row_widths[row] - 0.25 * SPACE - width,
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
            if under && staff + 1 < refs.len() && refs[staff + 1].0 == p {
                let lift = note_bounds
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
                if neighbour < refs.len() {
                    for &(r, s, l, h, ..) in &tuplet_bounds {
                        if r == row && s == neighbour && l < line_end && h > right {
                            dash_ink.push((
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
                analysis_ink.push((
                    row,
                    staff,
                    left,
                    right,
                    y + metrics.top_mm,
                    y + metrics.bottom_mm,
                ));
            }
            placed.push((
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
                words.push((
                    row,
                    staff,
                    left,
                    right,
                    y + metrics.top_mm,
                    y + metrics.bottom_mm,
                ));
                word_staves.push(written_staff);
            }
            above[row][staff] =
                above[row][staff].max((tops[row][staff] - y - metrics.top_mm) / SPACE + 0.45);
            below[row][staff] =
                below[row][staff].max((y + metrics.bottom_mm - bottoms[row][staff]) / SPACE + 0.45);
            if reserve_lyrics && lyric_verses[row][staff] > 0 {
                geometry[row].lyric_baselines_u[staff] = geometry[row].lyric_baselines_u[staff]
                    .max(
                        (y + metrics.bottom_mm - bottoms[row][staff] + CLEARANCE) / SPACE
                            + crate::render::print_lyric_ascent_u(),
                    );
            }
            if (y - original_y).abs() > 0.001 || shift_x.abs() > 0.001 {
                let range = text.range().start..mark.map_or(text.range().end, |m| m.range().end);
                replacements.push((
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
        // A dashed line continuing a word ("cresc. - - -") is drawn from its note at a fixed
        // depth, which can run through notes the word itself was moved clear of. Continue it
        // from the word's placed middle instead, below any noteheads it passes over.
        // Lines whose word left its staff for the next one; their later systems follow.
        let mut handed_lines: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::new();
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
                    refs.iter().position(|r| *r == (part, source_staff))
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
                    (0..tops.len())
                        .filter(|&r| staff < tops[r].len() && drawn_row.is_none_or(|d| d == r))
                        .min_by(|&a, &b| {
                            let d = |r: usize| {
                                if y1 < tops[r][staff] {
                                    tops[r][staff] - y1
                                } else {
                                    (y1 - bottoms[r][staff]).max(0.0)
                                }
                            };
                            d(a).total_cmp(&d(b))
                        })
                        .map(|row| (row, staff))
                })
            };
            let word_at = |at: Option<(usize, usize)>| {
                words
                    .iter()
                    .zip(&word_staves)
                    .filter(|&(&(r, s, left, right, top, bottom), &written)| {
                        // Only a word on the line's own side of its staff: "accel." over
                        // a bar does not carry the "cresc." line written under it.
                        let staff_middle = (tops[r][s] + bottoms[r][s]) / 2.0;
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
                (None, Some((row, _)), Some(&handed)) if handed < tops[row].len() => {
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
                        tops[row][staff] - 2.0 * SPACE
                    } else {
                        bottoms[row][staff] + 2.0 * SPACE
                    };
                    (row, staff, x1, middle)
                }
                (None, None) => continue,
            };
            // Ink hanging from the staff on the line's side (staccato dots, accents) is
            // passed under or over as noteheads are.
            let (staff_top, staff_bottom) = (tops[row][staff], bottoms[row][staff]);
            let hanging = ink_obstacles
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
                note_bounds
                    .iter()
                    .copied()
                    .filter(|&(r, s, l, h, _, _)| r == row && s == staff && h > start && l < x2)
                    .chain(hanging)
                    .map(|(.., b)| b + 0.5 * SPACE)
                    .fold(middle, f32::max)
            } else {
                note_bounds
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
                    ink_obstacles
                        .iter()
                        .map(|&(r, l, h, t, b)| (r, l, h, t, b))
                        .chain(
                            tuplet_bounds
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
            let others: Vec<_> = placed
                .iter()
                .filter(|&&(r, _, l, h, t, b)| {
                    r == row && t < y + 0.2 * SPACE && b > y - 0.2 * SPACE && h > start && l < end
                })
                .collect();
            // A line level with a lyric row (an upper staff's syllables over the word's
            // staff) stops before the next syllable, hyphen or melisma line.
            let mut others: Vec<(f32, f32)> = others.iter().map(|o| (o.2, o.3)).collect();
            others.extend(
                lyric_ink
                    .iter()
                    .chain(&lyric_lines)
                    .filter(|&&(r, l, h, t, b)| {
                        r == row
                            && t < y + 0.3 * SPACE
                            && b > y - 0.3 * SPACE
                            && h > start
                            && l < end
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
                replacements.push((line.range(), String::new()));
                continue;
            }
            // The line stays level with its word; a stem hanging through that height
            // (a lower voice's down-stem) interrupts it rather than being crossed, as
            // does a beam or tuplet bracket there.
            let mut blocked: Vec<(f32, f32)> = stems
                .iter()
                .filter(|&&(r, s, x, top, bottom)| {
                    r == row && s == staff && x > start && x < end && top < y && bottom > y
                })
                // A flag hangs to the right of its stem.
                .map(|&(.., x, _, _)| (x - 0.4 * SPACE, x + 1.2 * SPACE))
                .collect();
            blocked.extend(
                ink_obstacles
                    .iter()
                    .map(|&(r, l, h, t, b)| (r, l, h, t, b))
                    .chain(
                        tuplet_bounds
                            .iter()
                            .filter(|&&(_, s, ..)| s == staff)
                            .map(|&(r, _, l, h, t, b)| (r, l, h, t, b)),
                    )
                    .filter(|&(r, l, h, t, b)| {
                        r == row
                            && h > start
                            && l < end
                            && t < y + 0.2 * SPACE
                            && b > y - 0.2 * SPACE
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
            replacements.push((line.range(), moved));
        }
        for &ink in &placed {
            // A mark resting on ink that moves with a gap, rather than on its staff or
            // the staff's own ink, moves with it: the gap grows to clear it instead.
            let (row, staff, mut left, mut right, mut top, mut bottom) = ink;
            // An analysis label in the gap between two staves does not share a line
            // with the other staff's tuplet digits beside it, where "viio6 3" read as
            // "viio63" (v56 print holdout, a Presto with Roman-numeral analysis): it
            // reserves across them, so the gap stacks the label beyond the digits.
            if analysis_ink.contains(&ink) {
                let over = bottom <= tops[row][staff];
                for ((r, s, l, h, t, b), reach) in tuplet_ink
                    .iter()
                    .map(|&ink| (ink, 2.0 * SPACE))
                    .chain(words.iter().map(|&ink| (ink, WORD_BESIDE_LABEL_U * SPACE)))
                {
                    let facing = if over {
                        s + 1 == staff && t >= bottoms[row][s]
                    } else {
                        s == staff + 1 && b <= tops[row][s]
                    };
                    if r == row && facing && left < h + reach && right > l - reach {
                        left = left.min(l);
                        right = right.max(h);
                        // It keeps its own height clear of its staff.
                        if over {
                            top = top.min(tops[row][staff] - CLEARANCE - (bottom - top));
                        } else {
                            bottom = bottom.max(bottoms[row][staff] + CLEARANCE + (bottom - top));
                        }
                    }
                }
            }
            let ink = (row, staff, left, right, top, bottom);
            // Under its staff a mark rests on the ink above it; over it, on the ink below.
            let on_below = (top + bottom) / 2.0 < tops[row][staff];
            if let Some((u, f)) = resting_on_gap_ink(
                (row, left, right, top, bottom),
                on_below,
                &refs,
                &tops,
                &bottoms,
                &gap_ink,
                &upper_ink,
                &lower_ink,
            ) {
                gap_ink.push((row, u, left, right, top, f, bottom, f));
            } else {
                reserve_ink(&mut upper_ink, &mut lower_ink, &tops, &bottoms, ink);
            }
        }
        for &ink in &dash_ink {
            reserve_ink(&mut upper_ink, &mut lower_ink, &tops, &bottoms, ink);
        }
        replacements.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        for (range, replacement) in replacements {
            svg.replace_range(range, &replacement);
        }
    }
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

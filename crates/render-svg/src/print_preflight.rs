//! Final-curve clearance for measured print, before physical pagination is frozen.
//! Coordinates here are the renderer's internal units; only staff-space deltas leave this pass.
use crate::render::MeasuredRowGeometry;
use crate::{MeasuredEngravingError as Error, TextFont};
use acorde_core::Score;
use acorde_layout::PrintLayoutResult;

mod collect;
mod stages;
use stages::*;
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
    let RowFrames {
        tops,
        bottoms,
        row_for_measure,
        row_widths,
    } = row_frames(score, layout, &old)?;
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
    let mut acc = empty_ink(score, &refs, &row_for_measure, old.len())?;
    // Both passes below read the same unchanged pages, so each is parsed once.
    let docs = pages
        .iter()
        .map(|svg| roxmltree::Document::parse(svg).map_err(|_| Error::InvalidGeneratedGeometry))
        .collect::<Result<Vec<_>, _>>()?;
    collect_ink(&docs, &rows, geometry, &mut acc)?;
    let ottava_shifts = place_ottavas(&rows, &mut acc);
    let replacements = place_marks(
        pages,
        &docs,
        &rows,
        layout,
        geometry,
        &mut acc,
        &ottava_shifts,
    )?;
    drop(docs);
    for (svg, replacements) in pages.iter_mut().zip(replacements) {
        replace_ranges(svg, replacements);
    }
    Ok(reflow_gaps(geometry, &old, &refs, &tops, &bottoms, acc))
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

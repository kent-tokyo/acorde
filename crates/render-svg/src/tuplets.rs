//! Tuplet geometry: turns one `acorde_layout::TupletGroup` (already-decided grouping — this
//! module never re-infers which notes form a tuplet, and never invents new rhythm semantics
//! beyond what `TupletGroup.actual_notes` already says) into a bracket + number, or just a
//! number when the group is already fully beamed (the beam itself provides the visual
//! grouping in that case — a redundant bracket line would only clutter it).
//!
//! Generalizes to any actual:normal ratio (triplets, quintuplets, septuplets, …) through the
//! same code path — only the displayed digit(s) change; no per-ratio special-casing.

use crate::glyphs;
use std::fmt::Write as _;

const BRACKET_CLEARANCE_U: f32 = 0.8; // gap beyond the outermost stem/rest tip
const HOOK_LEN_U: f32 = 0.6; // vertical hook at each bracket end
const NUMBER_HALF_GAP_U: f32 = 1.0; // half-width of the gap left in the bracket line for the number
const NUMBER_HEIGHT_U: f32 = 1.1;

pub(crate) struct TupletPlan {
    pub svg: String,
    pub bounds: [f32; 4],
}

/// `xs`/`ref_ys` are parallel arrays, one per note in the group (already sliced to just this
/// group by the caller). `ref_ys` is each note's "far" reference point — the stem tip (or
/// beam-adjusted tip) for a pitched note, or an approximate vertical center for a rest —
/// i.e. however far the bracket must clear on the `stem_up` side.
#[cfg(test)]
pub(crate) fn plan_tuplet(
    xs: &[f32],
    ref_ys: &[f32],
    actual_notes: u8,
    stem_up: bool,
    beamed_fully: bool,
    space: f32,
) -> TupletPlan {
    plan_tuplet_with_display(
        xs,
        ref_ys,
        actual_notes,
        0,
        stem_up,
        beamed_fully,
        space,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_tuplet_with_display(
    xs: &[f32],
    ref_ys: &[f32],
    actual_notes: u8,
    normal_notes: u8,
    stem_up: bool,
    beamed_fully: bool,
    space: f32,
    display: Option<&acorde_core::TupletDisplay>,
) -> TupletPlan {
    let stem_up = display.and_then(|d| d.above).unwrap_or(stem_up);
    let beamed_fully = display
        .and_then(|d| d.bracket)
        .map_or(beamed_fully, |bracket| !bracket);
    let show_number = display.map_or(acorde_core::TupletNumberDisplay::Actual, |d| d.number);
    if beamed_fully && show_number == acorde_core::TupletNumberDisplay::None {
        return TupletPlan {
            svg: String::new(),
            bounds: [0.0; 4],
        };
    }
    let dir = if stem_up { -1.0 } else { 1.0 };
    let extreme =
        ref_ys.iter().copied().fold(
            ref_ys[0],
            |acc, y| if stem_up { acc.min(y) } else { acc.max(y) },
        );
    let bracket_y = extreme + dir * BRACKET_CLEARANCE_U * space;

    let x_first = xs[0];
    let x_last = xs[xs.len() - 1];
    let x_mid = (x_first + x_last) / 2.0;

    let mut svg = String::new();

    if !beamed_fully {
        let hook_end_y = bracket_y - dir * HOOK_LEN_U * space;
        svg.push_str(&glyphs::tuplet_line(
            x_first, hook_end_y, x_first, bracket_y, space,
        ));
        svg.push_str(&glyphs::tuplet_line(
            x_last, hook_end_y, x_last, bracket_y, space,
        ));
        let gap = match show_number {
            acorde_core::TupletNumberDisplay::None => 0.0,
            acorde_core::TupletNumberDisplay::Both => 2.0 * NUMBER_HALF_GAP_U * space,
            _ => NUMBER_HALF_GAP_U * space,
        };
        if x_mid - gap > x_first {
            svg.push_str(&glyphs::tuplet_line(
                x_first,
                bracket_y,
                x_mid - gap,
                bracket_y,
                space,
            ));
        }
        if x_mid + gap < x_last {
            svg.push_str(&glyphs::tuplet_line(
                x_mid + gap,
                bracket_y,
                x_last,
                bracket_y,
                space,
            ));
        }
    }

    // The number's vertical center sits on the bracket line itself (the gap cut into the
    // bracket above is centered the same way), or — when there's no bracket line at all
    // (beamed case) — offset just clear of the beam on the stem side.
    let number_y = if beamed_fully {
        bracket_y + dir * NUMBER_HEIGHT_U * 0.5 * space
    } else {
        bracket_y
    };
    match show_number {
        acorde_core::TupletNumberDisplay::Actual => {
            svg.push_str(&glyphs::tuplet_number(actual_notes, x_mid, number_y, space))
        }
        acorde_core::TupletNumberDisplay::Both => {
            svg.push_str(&glyphs::tuplet_number(
                actual_notes,
                x_mid - 0.9 * space,
                number_y,
                space,
            ));
            svg.push_str(&glyphs::tuplet_number(
                normal_notes,
                x_mid + 0.9 * space,
                number_y,
                space,
            ));
            for dy in [-0.18, 0.35] {
                let _ = write!(
                    svg,
                    "<circle class=\"acorde-tuplet-colon\" cx=\"{x_mid}\" cy=\"{}\" r=\"{}\" fill=\"black\"/>",
                    number_y + dy * space,
                    0.1 * space
                );
            }
        }
        acorde_core::TupletNumberDisplay::Written(number) => {
            svg.push_str(&glyphs::tuplet_number(number, x_mid, number_y, space))
        }
        acorde_core::TupletNumberDisplay::None => {}
        _ => {}
    }

    // Room above and below the number, a little more than its ink.
    let digit_space = 0.65 * space;
    let shown = match show_number {
        acorde_core::TupletNumberDisplay::Written(number) => number,
        _ => actual_notes,
    };
    let mut half_width =
        f32::from(shown.max(1).ilog10() as u8 + 1) * glyphs::TUPLET_DIGIT_WIDTH_U * space / 2.0;
    if show_number == acorde_core::TupletNumberDisplay::Both {
        half_width = half_width.max(
            f32::from(normal_notes.max(1).ilog10() as u8 + 1)
                * glyphs::TUPLET_DIGIT_WIDTH_U
                * space
                / 2.0,
        ) + 0.9 * space;
    }
    let number_top = number_y - 0.92 * digit_space;
    let number_bottom = number_y + 1.42 * digit_space;
    let hook_y = bracket_y - dir * HOOK_LEN_U * space;
    let bounds = if show_number == acorde_core::TupletNumberDisplay::None {
        [
            x_first,
            x_last,
            bracket_y.min(hook_y) - 0.05 * space,
            bracket_y.max(hook_y) + 0.05 * space,
        ]
    } else if beamed_fully {
        [
            x_mid - half_width,
            x_mid + half_width,
            number_top,
            number_bottom,
        ]
    } else {
        [
            x_first.min(x_mid - half_width),
            x_last.max(x_mid + half_width),
            number_top.min(bracket_y.min(hook_y) - 0.05 * space),
            number_bottom.max(bracket_y.max(hook_y) + 0.05 * space),
        ]
    };
    TupletPlan { svg, bounds }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unbeamed_triplet_draws_bracket_and_number() {
        let xs = vec![0.0, 20.0, 40.0];
        let ref_ys = vec![50.0, 50.0, 50.0];
        let plan = plan_tuplet(&xs, &ref_ys, 3, true, false, 20.0);
        assert!(plan.svg.contains("acorde-tuplet-bracket"));
        assert!(plan.svg.contains("acorde-tuplet-number"));
    }

    #[test]
    fn beamed_tuplet_omits_bracket() {
        let xs = vec![0.0, 20.0, 40.0];
        let ref_ys = vec![50.0, 50.0, 50.0];
        let plan = plan_tuplet(&xs, &ref_ys, 3, true, true, 20.0);
        assert!(!plan.svg.contains("acorde-tuplet-bracket"));
        assert!(plan.svg.contains("acorde-tuplet-number"));
    }

    #[test]
    fn bracket_sits_above_for_stem_up_and_below_for_stem_down() {
        let xs = vec![0.0, 20.0];
        let ref_ys = vec![50.0, 50.0];
        let up = plan_tuplet(&xs, &ref_ys, 3, true, false, 20.0);
        let down = plan_tuplet(&xs, &ref_ys, 3, false, false, 20.0);
        // Just confirm both render distinct, non-empty geometry; exact y assertions live in
        // the crate's integration geometry tests where real notehead coordinates exist.
        assert_ne!(up.svg, down.svg);
    }

    #[test]
    fn written_number_replaces_a_ratio_inferred_from_rounded_durations() {
        use acorde_core::{TupletDisplay, TupletNumberDisplay};
        let display = TupletDisplay {
            bracket: None,
            number: TupletNumberDisplay::Written(3),
            above: None,
        };
        let xs = [0.0, 100.0];
        let ys = [50.0, 50.0];
        let written = plan_tuplet_with_display(&xs, &ys, 105, 47, true, true, 10.0, Some(&display));
        let three = plan_tuplet(&xs, &ys, 3, true, true, 10.0);
        assert_eq!(written.svg, three.svg);
        assert_eq!(written.bounds, three.bounds);
    }

    #[test]
    fn authored_hidden_ratio_and_placement_override_automatic_tuplet_display() {
        use acorde_core::{TupletDisplay, TupletNumberDisplay};
        let xs = [0.0, 100.0];
        let ys = [50.0, 50.0];
        let mut display = TupletDisplay {
            bracket: Some(false),
            number: TupletNumberDisplay::None,
            above: Some(false),
        };
        let hidden = plan_tuplet_with_display(&xs, &ys, 3, 2, true, false, 10.0, Some(&display));
        assert!(hidden.svg.is_empty());
        display.bracket = Some(true);
        let bracket = plan_tuplet_with_display(&xs, &ys, 3, 2, true, true, 10.0, Some(&display));
        assert!(bracket.svg.contains("acorde-tuplet-bracket"));
        assert!(!bracket.svg.contains("acorde-tuplet-number"));
        assert!(bracket.bounds[2] > 50.0);
        display.number = TupletNumberDisplay::Both;
        let ratio = plan_tuplet_with_display(&xs, &ys, 3, 2, true, true, 10.0, Some(&display));
        assert_eq!(
            ratio.svg.matches("class=\"acorde-tuplet-number\"").count(),
            2
        );
        assert_eq!(
            ratio.svg.matches("class=\"acorde-tuplet-colon\"").count(),
            2
        );
        assert!(ratio.svg.contains("acorde-tuplet-bracket"));
    }
}

//! Vector glyphs: plain SVG elements that need no notation font. Clefs, accidentals, flags,
//! rests, numerals and dynamics come from the outlines in [`crate::smufl`]; the simple shapes
//! here (black noteheads, stems, beams, barlines, dots) are generated from parametric math, so
//! native Rust and WASM/browser output are byte-identical.
//!
//! Shapes are placed via `ox`/`oy` (px) and scaled by `space` (px per staff space, i.e.
//! `SvgRenderOptions::staff_size`). Coordinates are formatted to 2 decimal places everywhere
//! (see [`f`]) to keep output stable across platforms.

use acorde_core::NoteHead;

use crate::smufl;

const NUM_CAPACITY: usize = 48;

/// A coordinate written by [`f`], held on the stack.
#[derive(Clone, Copy)]
pub(crate) struct Num {
    buf: [u8; NUM_CAPACITY],
    start: usize,
}

impl std::ops::Deref for Num {
    type Target = str;

    fn deref(&self) -> &str {
        std::str::from_utf8(&self.buf[self.start..]).unwrap_or_default()
    }
}

impl std::fmt::Display for Num {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(self)
    }
}

/// Format a coordinate/length with fixed precision — keeps `sin`/`cos`-derived glyph
/// geometry stable across platforms (ULP-level differences vanish at 2 decimals).
/// A coordinate with two decimals: the text of `format!("{v:.2}")`, written without the
/// general float formatter, which was a tenth of engraving a long score.
pub(crate) fn f(v: f32) -> Num {
    let mut buf = [0u8; NUM_CAPACITY];
    if !v.is_finite() || v.abs() >= 1e9 {
        use std::io::Write;
        let mut rest = &mut buf[..];
        // The longest `f32` is 39 digits, a sign and two decimals.
        let _ = write!(rest, "{v:.2}");
        let len = NUM_CAPACITY - rest.len();
        buf.copy_within(..len, NUM_CAPACITY - len);
        return Num {
            buf,
            start: NUM_CAPACITY - len,
        };
    }
    // `f32 * 100` is exact in `f64`, so this rounds the exact value, ties to even, as `{:.2}` does.
    let mut rest = (f64::from(v) * 100.0).round_ties_even().abs() as u64;
    let mut at = buf.len();
    let mut digits = 0;
    while rest > 0 || digits < 3 {
        if digits == 2 {
            at -= 1;
            buf[at] = b'.';
        }
        at -= 1;
        buf[at] = b'0' + (rest % 10) as u8;
        rest /= 10;
        digits += 1;
    }
    if v.is_sign_negative() {
        at -= 1;
        buf[at] = b'-';
    }
    Num { buf, start: at }
}

// ── noteheads / stems / flags ───────────────────────────────────────────────────

/// Notehead ellipse centered at `(cx, cy)` px. `filled` = quarter/eighth (solid); otherwise
/// whole/half (hollow outline).
///
/// Proportions follow SMuFL's Bravura `noteheadBlack`: a tilted oval about 1.15 spaces wide and
/// 0.9 spaces tall, so a head fills the space between two staff lines.
pub(crate) fn notehead(cx: f32, cy: f32, space: f32, filled: bool) -> String {
    let rx = f(NOTEHEAD_OVAL_RX_U * space);
    let ry = f(NOTEHEAD_OVAL_RY_U * space);
    let (tx, ty) = (f(cx), f(cy));
    if filled {
        format!(
            r#"<ellipse class="acorde-notehead" cx="{x}" cy="{y}" rx="{rx}" ry="{ry}" transform="rotate(-20 {tx} {ty})" fill="black"/>"#,
            x = f(cx),
            y = f(cy)
        )
    } else {
        let sw = f(0.13 * space);
        format!(
            r#"<ellipse class="acorde-notehead" cx="{x}" cy="{y}" rx="{rx}" ry="{ry}" transform="rotate(-20 {tx} {ty})" fill="none" stroke="black" stroke-width="{sw}"/>"#,
            x = f(cx),
            y = f(cy)
        )
    }
}

/// Semi-axes of the (untilted) notehead oval, in staff spaces.
pub(crate) const NOTEHEAD_OVAL_RX_U: f32 = 0.56;
pub(crate) const NOTEHEAD_OVAL_RY_U: f32 = 0.4;

/// Render the model-selected notehead without relying on a notation font.
pub(crate) fn notehead_shape(
    head: &NoteHead,
    cx: f32,
    cy: f32,
    space: f32,
    filled: bool,
) -> String {
    match head {
        NoteHead::Normal => notehead(cx, cy, space, filled),
        NoteHead::Diamond => {
            let w = 0.6 * space;
            let h = 0.5 * space;
            let points = format!(
                "{},{} {},{} {},{} {},{}",
                f(cx),
                f(cy - h),
                f(cx + w),
                f(cy),
                f(cx),
                f(cy + h),
                f(cx - w),
                f(cy)
            );
            let fill = if filled { "black" } else { "none" };
            format!(
                r#"<polygon class="acorde-notehead acorde-notehead-diamond" points="{points}" fill="{fill}" stroke="black" stroke-width="{}"/>"#,
                f(0.12 * space)
            )
        }
        NoteHead::Triangle => {
            let points = format!(
                "{},{} {},{} {},{}",
                f(cx),
                f(cy - 0.5 * space),
                f(cx + 0.6 * space),
                f(cy + 0.42 * space),
                f(cx - 0.6 * space),
                f(cy + 0.42 * space)
            );
            let fill = if filled { "black" } else { "none" };
            format!(
                r#"<polygon class="acorde-notehead acorde-notehead-triangle" points="{points}" fill="{fill}" stroke="black" stroke-width="{}"/>"#,
                f(0.12 * space)
            )
        }
        NoteHead::X | NoteHead::Cross => {
            let r = if matches!(head, NoteHead::X) {
                0.45
            } else {
                0.58
            } * space;
            let sw = f(0.16 * space);
            format!(
                r#"<g class="acorde-notehead acorde-notehead-{}" stroke="black" stroke-width="{sw}" stroke-linecap="round"><line x1="{}" y1="{}" x2="{}" y2="{}"/><line x1="{}" y1="{}" x2="{}" y2="{}"/></g>"#,
                if matches!(head, NoteHead::X) {
                    "x"
                } else {
                    "cross"
                },
                f(cx - r),
                f(cy - r),
                f(cx + r),
                f(cy + r),
                f(cx - r),
                f(cy + r),
                f(cx + r),
                f(cy - r)
            )
        }
        NoteHead::Slash => {
            format!(
                r#"<line class="acorde-notehead acorde-notehead-slash" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}" stroke-linecap="round"/>"#,
                f(cx - 0.6 * space),
                f(cy + 0.5 * space),
                f(cx + 0.6 * space),
                f(cy - 0.5 * space),
                f(0.22 * space)
            )
        }
        _ => notehead(cx, cy, space, filled),
    }
}

/// Half the horizontal extent of the tilted `notehead()` oval, in staff spaces.
pub(crate) const NOTEHEAD_RX_U: f32 = 0.56;
pub(crate) const DEFAULT_STEM_LEN_U: f32 = 3.5;
/// Stem line width, in staff spaces.
pub(crate) const STEM_WIDTH_U: f32 = 0.11;

/// Stem of the default fixed length (unbeamed notes). Returns `(svg, tip_y)`.
pub(crate) fn stem(cx: f32, cy: f32, space: f32, up: bool) -> (String, f32) {
    let tip_y = if up {
        cy - DEFAULT_STEM_LEN_U * space
    } else {
        cy + DEFAULT_STEM_LEN_U * space
    };
    (stem_to(cx, cy, tip_y, space, up), tip_y)
}

/// Stem from the notehead to an explicit `tip_y` (beamed notes: the tip follows the beam
/// line, not the default fixed length).
pub(crate) fn stem_to(cx: f32, cy: f32, tip_y: f32, space: f32, up: bool) -> String {
    let x_off = NOTEHEAD_RX_U * space * 0.92;
    let x = if up { cx + x_off } else { cx - x_off };
    let sw = f(STEM_WIDTH_U * space);
    format!(
        r#"<line class="acorde-stem" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="black" stroke-width="{sw}"/>"#,
        x1 = f(x),
        y1 = f(cy),
        x2 = f(x),
        y2 = f(tip_y)
    )
}

// ── ledger lines / barlines ─────────────────────────────────────────────────────

pub(crate) fn ledger_line(cx: f32, y: f32, space: f32) -> String {
    // A ledger line extends a little beyond the notehead on both sides.
    let half_w = (NOTEHEAD_RX_U + 0.22) * space;
    let sw = f(0.15 * space);
    format!(
        r#"<line class="acorde-ledger" x1="{x1}" y1="{y}" x2="{x2}" y2="{y}" stroke="black" stroke-width="{sw}"/>"#,
        x1 = f(cx - half_w),
        x2 = f(cx + half_w),
        y = f(y)
    )
}

/// Widths of the two kinds of barline, in staff spaces.
pub(crate) const THIN_BARLINE_U: f32 = 0.15;
const THICK_BARLINE_U: f32 = 0.45;

pub(crate) fn barline(x: f32, top_y: f32, bottom_y: f32, space: f32, thick: bool) -> String {
    let sw = f(if thick {
        THICK_BARLINE_U
    } else {
        THIN_BARLINE_U
    } * space);
    format!(
        r#"<line class="acorde-barline" x1="{x}" y1="{y1}" x2="{x}" y2="{y2}" stroke="black" stroke-width="{sw}"/>"#,
        x = f(x),
        y1 = f(top_y),
        y2 = f(bottom_y)
    )
}

// ── beams ────────────────────────────────────────────────────────────────────────

/// One beam segment (one beam level, spanning `(x1,y1)` to `(x2,y2)`), drawn as a filled
/// parallelogram of constant *vertical* thickness — not a true perpendicular offset, but
/// beam slopes are always shallow enough (see `beams::MAX_BEAM_RISE_U`) that the visual
/// difference is negligible, and this avoids trigonometry for a purely cosmetic gain.
pub(crate) fn beam_segment(x1: f32, y1: f32, x2: f32, y2: f32, thickness: f32) -> String {
    let ht = thickness / 2.0;
    format!(
        r#"<polygon class="acorde-beam" points="{x1},{y1a} {x2},{y2a} {x2},{y2b} {x1},{y1b}" fill="black"/>"#,
        x1 = f(x1),
        x2 = f(x2),
        y1a = f(y1 - ht),
        y2a = f(y2 - ht),
        y2b = f(y2 + ht),
        y1b = f(y1 + ht),
    )
}

// ── accidentals ──────────────────────────────────────────────────────────────────

/// Accidental glyph for `alter` (-2..=2), vertically centered on `cy` (the notehead's y).
/// Returns `None` for `alter == 0` when no explicit natural is being drawn by the caller
/// (callers decide whether alter=0 means "draw a natural sign" or "draw nothing").
pub(crate) fn accidental(alter: i8, cx: f32, cy: f32, space: f32) -> String {
    if let Some(glyph) = smufl::accidental(alter, cx, cy, space) {
        let kind = match alter {
            -2 => "double-flat",
            -1 => "flat",
            0 => "natural",
            1 => "sharp",
            _ => "double-sharp",
        };
        return format!(
            r#"<g class="acorde-accidental acorde-{kind}" data-x="{}" data-y="{}">{glyph}</g>"#,
            f(cx),
            f(cy)
        );
    }
    String::new()
}

/// Horizontal footprint an accidental glyph occupies (u-units), for layout spacing.
pub(crate) fn accidental_width_u(alter: i8) -> f32 {
    match alter {
        -2 => 1.48,
        2 => 1.1,
        1 => 0.98,
        -1 => 0.8,
        _ => 0.68,
    }
}

// ── rests ────────────────────────────────────────────────────────────────────────

/// Rest glyph for a duration, centered horizontally at `cx`. `staff_mid_y` is the y of the
/// staff's middle line (position 4).
pub(crate) fn rest_whole(cx: f32, staff_mid_y: f32, space: f32) -> String {
    // Hangs below the 4th line, one space above the middle line: a filled block.
    let y = staff_mid_y - space;
    rest_block(cx, y, space, true)
}

pub(crate) fn rest_half(cx: f32, staff_mid_y: f32, space: f32) -> String {
    // Sits on top of the middle line (position 4).
    rest_block(cx, staff_mid_y, space, false)
}

fn rest_block(cx: f32, line_y: f32, space: f32, hangs_below: bool) -> String {
    // SMuFL restWhole/restHalf proportions (Bravura): about 1.13 spaces wide, half a space tall.
    let w = 1.13 * space;
    let h = 0.5 * space;
    let y = if hangs_below { line_y } else { line_y - h };
    format!(
        r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="black"/>"#,
        x = f(cx - w / 2.0),
        y = f(y),
        w = f(w),
        h = f(h)
    )
}

/// Augmentation dot.
pub(crate) fn augmentation_dot(cx: f32, cy: f32, space: f32) -> String {
    format!(
        r#"<circle cx="{x}" cy="{y}" r="{r}" fill="black"/>"#,
        x = f(cx),
        y = f(cy),
        r = f(0.17 * space)
    )
}

/// Width (u) of one time-signature digit's box.
pub(crate) const DIGIT_WIDTH_U: f32 = 1.55;

/// Width (u) of one tuplet digit, for the clearance of its bracket.
pub(crate) const TUPLET_DIGIT_WIDTH_U: f32 = 0.95;

// ── tuplets ──────────────────────────────────────────────────────────────────────

/// One bracket segment of a tuplet bracket (a hook or a horizontal run).
pub(crate) fn tuplet_line(x1: f32, y1: f32, x2: f32, y2: f32, space: f32) -> String {
    let sw = f(0.09 * space);
    format!(
        r#"<line class="acorde-tuplet-bracket" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="black" stroke-width="{sw}"/>"#,
        x1 = f(x1),
        y1 = f(y1),
        x2 = f(x2),
        y2 = f(y2)
    )
}

/// Tuplet ratio number (just `actual_notes` — e.g. "3" for a triplet — matching standard
/// notation practice; the full N:M ratio is implied by context and not printed), centered
/// horizontally on `cx` and vertically on `cy`.
pub(crate) fn tuplet_number(n: u8, cx: f32, cy: f32, space: f32) -> String {
    let digits = smufl::tuplet_number(n, cx, cy, space).unwrap_or_default();
    format!(r#"<g class="acorde-tuplet-number">{digits}</g>"#)
}

// ── dynamics ─────────────────────────────────────────────────────────────────────

/// Bounding box `(left, top, width, height)` of the symbol [`dynamic_mark`] draws, in staff
/// spaces around its centre and baseline.
pub(crate) fn dynamic_extents(text: &str) -> Option<(f32, f32, f32, f32)> {
    let [left, top, right, bottom] = smufl::dynamic_ink(text)?;
    Some((left, top, right - left, bottom - top))
}

/// A dynamic mark (`p`, `mf`, `sfz`, …) centred on `cx` with its baseline at `baseline`, or
/// `None` when it has a letter outside p, m, f, n, r, s, z.
pub(crate) fn dynamic_mark(
    class: &str,
    text: &str,
    cx: f32,
    baseline: f32,
    space: f32,
) -> Option<String> {
    let [left, top, right, bottom] = smufl::dynamic_ink(text)?;
    let letters = smufl::dynamic_letters(text, cx, baseline, space)?;
    Some(format!(
        r#"<g class="{class}" data-text="{text}" data-x="{}" data-baseline="{}" data-print-left="{}" data-print-right="{}" data-print-top="{}" data-print-bottom="{}">{letters}</g>"#,
        f(cx),
        f(baseline),
        f(cx + left * space),
        f(cx + right * space),
        f(baseline + top * space),
        f(baseline + bottom * space)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f_formats_two_decimals() {
        assert_eq!(&*f(1.0), "1.00");
        assert_eq!(&*f(1.005), "1.00"); // ties-to-even at f32 precision, just check length/format
    }

    #[test]
    fn every_built_in_symbol_has_an_outline() {
        for d in 0..=9u8 {
            assert!(smufl::time_digit(d, 0.0, 0.0, 20.0).is_some(), "digit {d}");
            assert!(
                smufl::tuplet_number(d, 0.0, 0.0, 20.0).is_some(),
                "tuplet {d}"
            );
        }
        for flags in 1..=5 {
            for up in [true, false] {
                assert!(smufl::flags(0.0, 0.0, 20.0, up, flags).is_some());
            }
        }
        for clef in [
            smufl::clef_treble(0.0, 0.0, 20.0),
            smufl::clef_bass(0.0, 0.0, 20.0),
            smufl::clef_c(0.0, 0.0, 20.0, 2.0),
            smufl::clef_percussion(0.0, 0.0, 20.0),
        ] {
            assert!(clef.unwrap().contains("<path"));
        }
    }

    #[test]
    fn accidental_covers_supported_range() {
        for alter in [-2, -1, 0, 1, 2] {
            assert!(!accidental(alter, 0.0, 0.0, 20.0).is_empty());
        }
    }

    #[test]
    fn every_supported_dynamic_has_a_self_contained_vector_mark() {
        for dynamic in acorde_core::Dynamic::ALL {
            let name = dynamic.to_musicxml_str();
            let svg = dynamic_mark("acorde-dynamic", name, 48.0, 64.0, 20.0)
                .unwrap_or_else(|| panic!("{name} has no vector glyph"));
            assert!(svg.starts_with("<g class=\"acorde-dynamic\""), "{name}");
            assert!(svg.contains("<path"), "{name}");
            assert!(svg.ends_with("</g>"), "{name}");
            assert!(!svg.contains("NaN"), "{name}");
        }
    }
}

#[cfg(test)]
mod coordinate_tests {
    #[test]
    fn coordinates_read_as_two_decimal_formatting() {
        let edges = [
            0.0, -0.0, 0.004, -0.004, 0.005, -0.005, 0.125, 0.375, -2.675, 1e-30, 1e9, -1e9,
        ];
        let special = [f32::MAX, f32::MIN_POSITIVE, f32::INFINITY, f32::NAN];
        // A spread of bit patterns; all of them were compared once when this was written.
        let spread = (0..200_000_u32).map(|i| f32::from_bits(i.wrapping_mul(21_401)));
        for v in edges.into_iter().chain(special).chain(spread) {
            assert_eq!(&*super::f(v), format!("{v:.2}"), "{v:?}");
        }
    }
}

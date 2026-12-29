//! Music symbols, addressed by SMuFL code point.
//!
//! Every SMuFL code point the renderer uses lives in this file. By default a symbol is a filled
//! `<path>` from the built-in outlines ([`crate::outlines`]), so output needs no font. When the
//! host selects a SMuFL font (Bravura, Leipzig, Petaluma, …) the same symbol is a `<text>` code
//! point in that family. Glyphs are placed at their SMuFL origin (baseline at the staff-line /
//! pitch anchor; font size = 4 staff spaces, the SMuFL em). Horizontal advances come from the
//! built-in metrics either way: layout never reflows for a font.
//!
//! An emitter returns `None` when the symbol has no mapping (or no built-in outline while no font
//! is selected); the caller then draws its simple vector shape.

use std::cell::RefCell;
use std::fmt::Write as _;

use acorde_core::{Articulation, Duration, NoteHead};

use crate::glyphs::{DIGIT_WIDTH_U, NOTEHEAD_OVAL_RX_U, NOTEHEAD_OVAL_RY_U, STEM_WIDTH_U, f};
use crate::outlines::{Outline, UNITS, outline};

thread_local! {
    /// The XML-escaped font family selected for the render in progress on this thread.
    static FAMILY: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Selects the SMuFL family for one render and restores the previous selection on drop.
// ponytail: thread-local instead of threading a parameter through ~60 glyph call sites. Renders
// are synchronous and the guard nests, so the ceiling is only a render that hands work to another
// thread mid-render; pass the source explicitly if that ever happens.
pub(crate) struct Scope(Option<String>);

pub(crate) fn scope(family: Option<&str>) -> Scope {
    let next = family.map(crate::render::escape_xml);
    Scope(FAMILY.with(|cell| cell.replace(next)))
}

impl Drop for Scope {
    fn drop(&mut self) {
        let previous = self.0.take();
        FAMILY.with(|cell| *cell.borrow_mut() = previous);
    }
}

/// `glyphs` with their SMuFL origin at `(x, y)`: one `<text>` element in the selected font, or
/// one `<path>` of built-in outlines. `centered` anchors the advance on `x` instead of the left
/// edge.
fn glyph_run(
    class: &str,
    glyphs: &[char],
    x: f32,
    y: f32,
    em: f32,
    centered: bool,
) -> Option<String> {
    FAMILY.with(|cell| {
        let family = cell.borrow();
        let Some(family) = family.as_deref() else {
            return outline_run(class, glyphs, x, y, em / 4.0, centered);
        };
        let class = if class.is_empty() {
            String::new()
        } else {
            format!(r#" class="{class}""#)
        };
        let anchor = if centered {
            r#" text-anchor="middle""#
        } else {
            ""
        };
        let mut code_points = String::new();
        for glyph in glyphs {
            code_points.push_str(&format!("&#x{:X};", u32::from(*glyph)));
        }
        Some(format!(
            r#"<text{class} x="{}" y="{}" font-family="{family}" font-size="{}"{anchor}>{code_points}</text>"#,
            f(x),
            f(y),
            f(em)
        ))
    })
}

/// Outlines with the advance to the next one, in outline units. A letter after a dynamic `f`
/// tucks under its hook, as in the font's own `ff`, `fp` and `sfz`.
fn spaced_outlines(glyphs: &[char]) -> Option<Vec<(&'static Outline, f32)>> {
    glyphs
        .iter()
        .enumerate()
        .map(|(index, &glyph)| {
            let outline = outline(glyph)?;
            let kern = if glyph == '\u{E522}' && index + 1 < glyphs.len() {
                -0.45 * UNITS
            } else {
                0.0
            };
            Some((outline, f32::from(outline.advance) + kern))
        })
        .collect()
}

fn outline_run(
    class: &str,
    glyphs: &[char],
    x: f32,
    y: f32,
    space: f32,
    centered: bool,
) -> Option<String> {
    let outlines = spaced_outlines(glyphs)?;
    let unit = space / UNITS;
    let mut left = x;
    if centered {
        left -= outlines.iter().map(|(_, advance)| advance).sum::<f32>() * unit / 2.0;
    }
    let mut svg = String::from("<path");
    if !class.is_empty() {
        let _ = write!(svg, r#" class="{class}""#);
    }
    svg.push_str(r#" d=""#);
    for (index, (glyph, advance)) in outlines.iter().enumerate() {
        if index > 0 {
            svg.push(' ');
        }
        write_outline(&mut svg, glyph, |px, py| (left + px * unit, y + py * unit));
        left += advance * unit;
    }
    svg.push_str(r#"" fill="black"/>"#);
    Some(svg)
}

/// Path data of an outline: print preflight and the PDF writer read the ink of a symbol from
/// it. Moves are absolute, lines and curves relative to the current point and repeated
/// commands are left out, which halves the size. Every point is rounded to two decimals
/// first, so the points are exactly those of absolute two-decimal coordinates.
fn write_outline(d: &mut String, glyph: &Outline, place: impl Fn(f32, f32) -> (f32, f32)) {
    let hundredths = |v: f32| (f64::from(v) * 100.0).round_ties_even() as i64;
    let mut points = glyph.points.iter();
    let (mut current, mut start) = ((0, 0), (0, 0));
    let mut previous = ' ';
    for command in glyph.commands.chars() {
        let count = match command {
            'C' => 3,
            'Z' => 0,
            _ => 1,
        };
        let mut pairs = [(0, 0); 3];
        for (pair, &(px, py)) in pairs.iter_mut().zip(points.by_ref().take(count)) {
            let (px, py) = place(f32::from(px), f32::from(py));
            *pair = (hundredths(px), hundredths(py));
        }
        let letter = match command {
            'M' | 'Z' => command,
            other => other.to_ascii_lowercase(),
        };
        // A number needs a separator only when it does not start with a minus sign.
        let mut needs_space = letter == previous && !matches!(letter, 'M' | 'Z');
        if !needs_space {
            d.push(letter);
        }
        for &(x, y) in pairs.iter().take(count) {
            let (x, y) = if letter == 'M' {
                (x, y)
            } else {
                (x - current.0, y - current.1)
            };
            if letter == 'M' {
                d.push(' ');
                push_hundredths(d, x);
                d.push(',');
                push_hundredths(d, y);
            } else {
                for value in [x, y] {
                    if needs_space && value >= 0 {
                        d.push(' ');
                    }
                    push_hundredths(d, value);
                    needs_space = true;
                }
            }
        }
        match command {
            'Z' => current = start,
            _ => {
                current = pairs[count - 1];
                if command == 'M' {
                    start = current;
                }
            }
        }
        previous = letter;
    }
}

/// `value` hundredths as the shortest decimal.
fn push_hundredths(d: &mut String, value: i64) {
    if value < 0 {
        d.push('-');
    }
    let value = value.unsigned_abs();
    let (whole, fraction) = (value / 100, value % 100);
    if whole > 0 || fraction == 0 {
        let _ = write!(d, "{whole}");
    }
    if fraction > 0 {
        let _ = if fraction % 10 == 0 {
            write!(d, ".{}", fraction / 10)
        } else {
            write!(d, ".{fraction:02}")
        };
    }
}

/// Ink box `[left, top, right, bottom]` of a built-in outline around its origin, in staff spaces
/// (curve control points included).
fn ink(cp: char) -> Option<[f32; 4]> {
    let xs = || outline(cp).into_iter().flat_map(|o| o.points).map(|p| p.0);
    let ys = || outline(cp).into_iter().flat_map(|o| o.points).map(|p| p.1);
    Some([xs().min()?, ys().min()?, xs().max()?, ys().max()?].map(|v| f32::from(v) / UNITS))
}

/// A segno or coda filling the box around `(cx, cy)`, always the built-in outline: words are
/// placed against that box.
pub(crate) fn navigation_sign(
    segno: bool,
    (cx, cy): (f32, f32),
    (width, height): (f32, f32),
) -> String {
    let cp = if segno { '\u{E047}' } else { '\u{E048}' };
    let mut svg = String::new();
    if let (Some(glyph), Some([left, top, right, bottom])) = (outline(cp), ink(cp)) {
        let scale = (width / (right - left)).min(height / (bottom - top));
        svg.push_str(r#"<path d=""#);
        write_outline(&mut svg, glyph, |px, py| {
            (
                cx + (px / UNITS - (left + right) / 2.0) * scale,
                cy + (py / UNITS - (top + bottom) / 2.0) * scale,
            )
        });
        svg.push_str(r#"" fill="black"/>"#);
    }
    svg
}

/// A trill's wavy line from `left` to `right`, centred on `y`: whole waves of `wiggleTrill`.
pub(crate) fn trill_line(left: f32, right: f32, y: f32, space: f32) -> Option<String> {
    let cp = '\u{EAA4}';
    let [_, top, _, bottom] = ink(cp)?;
    let advance = f32::from(outline(cp)?.advance) / UNITS * space;
    let waves = ((right - left) / advance).floor().max(1.0) as usize;
    let baseline = y - (top + bottom) / 2.0 * space;
    outline_run(
        "acorde-trill-line",
        &vec![cp; waves],
        left,
        baseline,
        space,
        false,
    )
}

/// Path data of a brace from `top` to `bottom` with its point `width` left of `right`. A brace
/// is always the built-in outline: a font glyph cannot be stretched to the staves it joins.
pub(crate) fn brace_path(right: f32, width: f32, top: f32, bottom: f32) -> String {
    let mut d = String::new();
    if let Some(glyph) = outline('\u{E000}') {
        let ys = || glyph.points.iter().map(|p| f32::from(p.1));
        let (ink_top, ink_bottom) = (ys().fold(0.0, f32::min), ys().fold(f32::MIN, f32::max));
        let x_scale = width / f32::from(glyph.advance);
        let y_scale = (bottom - top) / (ink_bottom - ink_top);
        write_outline(&mut d, glyph, |px, py| {
            (right - width + px * x_scale, top + (py - ink_top) * y_scale)
        });
    }
    d
}

/// A glyph at the staff size: one SMuFL em is four staff spaces.
fn glyph(class: &str, cp: char, x: f32, y: f32, space: f32, centered: bool) -> Option<String> {
    glyph_run(class, &[cp], x, y, 4.0 * space, centered)
}

// ── clefs: origin at the left edge, baseline on the clef's reference line ─────────────

/// A clef, its outline wrapped in the group that print preflight reads clef ink from.
fn clef(class: &str, cp: char, x: f32, y: f32, space: f32) -> Option<String> {
    if FAMILY.with(|cell| cell.borrow().is_some()) {
        return glyph(class, cp, x, y, space, false);
    }
    let path = glyph("", cp, x, y, space, false)?;
    Some(format!(r#"<g class="{class}">{path}</g>"#))
}

/// `gClef`, baseline on the G line (one space above the bottom line).
pub(crate) fn clef_treble(ox: f32, oy: f32, space: f32) -> Option<String> {
    let class = "acorde-clef acorde-clef-treble";
    clef(class, '\u{E050}', ox, oy - space, space)
}

/// `fClef`, baseline on the F line (the fourth line).
pub(crate) fn clef_bass(ox: f32, oy: f32, space: f32) -> Option<String> {
    let class = "acorde-clef acorde-clef-bass";
    clef(class, '\u{E062}', ox, oy - 3.0 * space, space)
}

/// `cClef`, centred on its reference line.
pub(crate) fn clef_c(ox: f32, oy: f32, space: f32, mid_position_u: f32) -> Option<String> {
    let y = oy - mid_position_u * space;
    clef("acorde-clef acorde-clef-c", '\u{E05C}', ox, y, space)
}

/// `unpitchedPercussionClef1`, centred on the middle line.
pub(crate) fn clef_percussion(ox: f32, oy: f32, space: f32) -> Option<String> {
    let class = "acorde-clef acorde-clef-percussion";
    clef(class, '\u{E069}', ox, oy - 2.0 * space, space)
}

// ── noteheads, flags ────────────────────────────────────────────────────────────────

/// Notehead centred on `(cx, cy)`. Longa and non-normal breve heads fall back to vector.
pub(crate) fn notehead(
    head: &NoteHead,
    duration: &Duration,
    filled: bool,
    cx: f32,
    cy: f32,
    space: f32,
) -> Option<String> {
    let long = matches!(duration, Duration::Breve | Duration::Longa);
    let (class, cp) = match head {
        NoteHead::Normal => (
            "acorde-notehead",
            match duration {
                Duration::Longa => return None,
                Duration::Breve => '\u{E0A0}', // noteheadDoubleWhole
                Duration::Whole => '\u{E0A2}', // noteheadWhole
                _ if filled => '\u{E0A4}',     // noteheadBlack
                _ => '\u{E0A3}',               // noteheadHalf
            },
        ),
        _ if long => return None,
        NoteHead::Diamond => (
            "acorde-notehead acorde-notehead-diamond",
            if filled { '\u{E0DB}' } else { '\u{E0D9}' }, // noteheadDiamondBlack / Half
        ),
        NoteHead::Triangle => (
            "acorde-notehead acorde-notehead-triangle",
            if filled { '\u{E0BE}' } else { '\u{E0BC}' }, // noteheadTriangleUpBlack / Half
        ),
        NoteHead::X => ("acorde-notehead acorde-notehead-x", '\u{E0A9}'), // noteheadXBlack
        NoteHead::Cross => ("acorde-notehead acorde-notehead-cross", '\u{E0AF}'), // noteheadPlusBlack
        NoteHead::Slash => ("acorde-notehead acorde-notehead-slash", '\u{E101}'), // noteheadSlashHorizontalEnds,
        _ => return None,
    };
    let svg = glyph(class, cp, cx, cy, space, true)?;
    // An open head is an outline, a black one an ellipse. Both name their oval alike, so a host
    // finds the notes the same way whatever their duration.
    Some(match svg.split_once(" d=") {
        Some((head, d)) => format!(
            r#"{head} cx="{}" cy="{}" rx="{}" ry="{}" d={d}"#,
            f(cx),
            f(cy),
            f(NOTEHEAD_OVAL_RX_U * space),
            f(NOTEHEAD_OVAL_RY_U * space)
        ),
        None => svg,
    })
}

/// One combined `flagNth{Up,Down}` glyph for `count` flags, origin at the stem end's left edge.
/// The built-in outlines hang every flag from the stem's end; fonts grow past it by design.
pub(crate) fn flags(stem_x: f32, tip_y: f32, space: f32, up: bool, count: usize) -> Option<String> {
    let index = u32::try_from(count.checked_sub(1)?)
        .ok()
        .filter(|i| *i < 5)?;
    let cp = char::from_u32(0xE240 + 2 * index + u32::from(!up))?; // flag8thUp … flag128thDown
    let x = stem_x - STEM_WIDTH_U * space / 2.0;
    glyph("acorde-flag", cp, x, tip_y, space, false)
}

// ── rests: centred on `cx`, `mid_y` is the middle line ──────────────────────────────

pub(crate) fn rest(duration: &Duration, cx: f32, mid_y: f32, space: f32) -> Option<String> {
    let (class, cp, y) = match duration {
        Duration::Breve => ("acorde-rest-breve", '\u{E4E2}', mid_y),
        Duration::Whole => ("acorde-rest-whole", '\u{E4E3}', mid_y - space), // hangs from line 4
        Duration::Half => ("acorde-rest-half", '\u{E4E4}', mid_y),
        Duration::Quarter => ("acorde-rest-quarter", '\u{E4E5}', mid_y),
        Duration::Eighth => ("acorde-rest-short", '\u{E4E6}', mid_y),
        Duration::Sixteenth => ("acorde-rest-short", '\u{E4E7}', mid_y),
        Duration::ThirtySecond => ("acorde-rest-short", '\u{E4E8}', mid_y),
        Duration::SixtyFourth => ("acorde-rest-short", '\u{E4E9}', mid_y),
        Duration::HundredTwentyEighth => ("acorde-rest-short", '\u{E4EA}', mid_y),
        Duration::Longa => return None,
        _ => return None,
    };
    glyph(class, cp, cx, y, space, true)
}

// ── accidentals: centred on `cx`, baseline on the pitch line ───────────────────────

/// The bare accidental glyph; the caller keeps its `acorde-accidental` wrapper group.
pub(crate) fn accidental(alter: i8, cx: f32, cy: f32, space: f32) -> Option<String> {
    let cp = match alter {
        -2 => '\u{E264}', // accidentalDoubleFlat
        -1 => '\u{E260}', // accidentalFlat
        0 => '\u{E261}',  // accidentalNatural
        1 => '\u{E262}',  // accidentalSharp
        2 => '\u{E263}',  // accidentalDoubleSharp
        _ => return None,
    };
    glyph("", cp, cx, cy, space, true)
}

// ── time signatures ─────────────────────────────────────────────────────────────────

/// `timeSigN` in a [`DIGIT_WIDTH_U`] × 2 space box (top-left `ox, oy`): the numerator fills the top
/// half of the staff. SMuFL time-signature digits are centred on their baseline.
pub(crate) fn time_digit(d: u8, ox: f32, oy: f32, space: f32) -> Option<String> {
    let cp = char::from_u32(0xE080 + u32::from(d.min(9)))?;
    glyph(
        "acorde-digit",
        cp,
        ox + DIGIT_WIDTH_U / 2.0 * space,
        oy + space,
        space,
        true,
    )
}

/// `timeSigCommon` / `timeSigCutCommon`, centred on the middle line.
pub(crate) fn time_symbol(cut: bool, x: f32, middle_y: f32, space: f32) -> Option<String> {
    let cp = if cut { '\u{E08B}' } else { '\u{E08A}' };
    glyph("", cp, x, middle_y, space, false)
}

// ── dynamics ────────────────────────────────────────────────────────────────────────

fn dynamic_glyph(letter: char) -> Option<char> {
    Some(match letter {
        'p' => '\u{E520}',
        'm' => '\u{E521}',
        'f' => '\u{E522}',
        'r' => '\u{E523}',
        's' => '\u{E524}',
        'z' => '\u{E525}',
        'n' => '\u{E526}',
        _ => return None,
    })
}

/// Dynamic letters as one run of `dynamic*` glyphs centred on `cx`.
pub(crate) fn dynamic_letters(text: &str, cx: f32, baseline: f32, space: f32) -> Option<String> {
    let glyphs = text
        .chars()
        .map(dynamic_glyph)
        .collect::<Option<Vec<_>>>()?;
    let class = "acorde-dynamic-letter";
    glyph_run(class, &glyphs, cx, baseline, 4.0 * space, true)
}

/// Ink box `(left, top, right, bottom)` of a dynamic drawn with the built-in outlines, in staff
/// spaces around its centre and baseline (curve control points included).
pub(crate) fn dynamic_ink(text: &str) -> Option<[f32; 4]> {
    let letters: Vec<char> = text.chars().map(dynamic_glyph).collect::<Option<_>>()?;
    let outlines = spaced_outlines(&letters)?;
    let mut x = -outlines.iter().map(|(_, advance)| advance).sum::<f32>() / 2.0;
    let mut ink = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (glyph, advance) in &outlines {
        for &(px, py) in glyph.points {
            let (px, py) = (x + f32::from(px), f32::from(py));
            ink = [
                ink[0].min(px),
                ink[1].min(py),
                ink[2].max(px),
                ink[3].max(py),
            ];
        }
        x += advance;
    }
    (!outlines.is_empty()).then(|| ink.map(|v| v / UNITS))
}

// ── tuplet numbers ──────────────────────────────────────────────────────────────────

/// A tuplet number centred on `(cx, cy)`, always in the built-in outlines.
pub(crate) fn tuplet_number(n: u8, cx: f32, cy: f32, space: f32) -> Option<String> {
    let digits: Vec<char> = n
        .to_string()
        .bytes()
        .map(|digit| char::from_u32(0xE880 + u32::from(digit - b'0')))
        .collect::<Option<_>>()?;
    let baseline = cy + TUPLET_DIGIT_HEIGHT_U / 2.0 * space;
    outline_run("acorde-digit", &digits, cx, baseline, space, true)
}

/// Height of the built-in tuplet digits.
const TUPLET_DIGIT_HEIGHT_U: f32 = 1.23;

// ── articulations and ornaments ─────────────────────────────────────────────────────

/// Articulation centred on `(x, y)`; `dir < 0` means above the note. `centre` is the glyph's
/// vertical bounding-box centre above its baseline (Bravura metrics, staff spaces), so the glyph
/// sits on the vector anchor regardless of whether it hangs from or sits on its baseline.
pub(crate) fn articulation(
    articulation: &Articulation,
    x: f32,
    y: f32,
    dir: f32,
    space: f32,
) -> Option<String> {
    // (class, above glyph, below glyph, bbox centre); ornaments use one glyph either side.
    let (class, above, below, centre) = match articulation {
        Articulation::Staccato => ("acorde-staccato", '\u{E4A2}', '\u{E4A3}', 0.168), // articStaccatoAbove/Below
        Articulation::Accent => ("acorde-accent", '\u{E4A0}', '\u{E4A1}', 0.49), // articAccentAbove/Below
        Articulation::Tenuto => ("acorde-tenuto", '\u{E4A4}', '\u{E4A5}', 0.096), // articTenutoAbove/Below
        Articulation::Marcato => (
            "acorde-accent acorde-marcato",
            '\u{E4AC}',
            '\u{E4AD}',
            0.506,
        ), // articMarcatoAbove/Below
        Articulation::Fermata => ("acorde-fermata", '\u{E4C0}', '\u{E4C1}', 0.658), // fermataAbove/Below
        Articulation::Trill => ("acorde-trill", '\u{E566}', '\u{E566}', 0.76),      // ornamentTrill
        Articulation::Turn => ("acorde-ornament acorde-turn", '\u{E567}', '\u{E567}', 0.436), // ornamentTurn
        Articulation::InvertedTurn => (
            "acorde-ornament acorde-inverted-turn",
            '\u{E568}',
            '\u{E568}',
            0.436,
        ), // ornamentTurnInverted
        // Acorde's `Mordent` is the lower mordent (with the vertical stroke).
        Articulation::Mordent => (
            "acorde-ornament acorde-mordent",
            '\u{E56D}',
            '\u{E56D}',
            0.492,
        ), // ornamentMordent
        Articulation::InvertedMordent => (
            "acorde-ornament acorde-inverted-mordent",
            '\u{E56C}',
            '\u{E56C}',
            0.49,
        ), // ornamentShortTrill
        Articulation::Shake => (
            "acorde-ornament acorde-shake",
            '\u{E56E}',
            '\u{E56E}',
            0.488,
        ), // ornamentTremblement
        Articulation::Staccatissimo => ("acorde-staccatissimo", '\u{E4A6}', '\u{E4A7}', 0.586), // articStaccatissimoAbove/Below
        Articulation::BreathMark => ("acorde-breath-mark", '\u{E4CE}', '\u{E4CE}', 0.506), // breathMarkComma
        Articulation::Caesura => ("acorde-caesura", '\u{E4D1}', '\u{E4D1}', 1.062), // caesura
        Articulation::DownBow => ("acorde-down-bow", '\u{E610}', '\u{E610}', 0.636), // stringsDownBow
        Articulation::UpBow => ("acorde-up-bow", '\u{E612}', '\u{E612}', 0.992),     // stringsUpBow
        Articulation::Harmonic => ("acorde-harmonic", '\u{E614}', '\u{E614}', 0.4), // stringsHarmonic
        Articulation::OpenString => ("acorde-open-string", '\u{E5E7}', '\u{E5E7}', 0.608), // brassMuteOpen
        Articulation::Stopped => ("acorde-stopped", '\u{E5E5}', '\u{E5E5}', 0.544), // brassMuteClosed
        Articulation::SnapPizzicato => ("acorde-snap-pizzicato", '\u{E631}', '\u{E630}', 0.6), // pluckedSnapPizzicatoAbove/Below
        _ => return None,
    };
    let class = format!("acorde-articulation {class}");
    if FAMILY.with(|cell| cell.borrow().is_none()) {
        let cp = if dir < 0.0 { above } else { below };
        let [left, top, right, bottom] = ink(cp)?;
        if !matches!(articulation, Articulation::Trill) {
            return glyph(&class, cp, x, y - (top + bottom) / 2.0 * space, space, true);
        }
        // Taller than the lane of a mark: it stands in the lane and reaches away from the staff.
        // Its box lets print preflight move it like the words and dynamics around it.
        let baseline = if dir < 0.0 {
            y + (0.48 - bottom) * space
        } else {
            y - (0.48 + top) * space
        };
        let path = glyph(
            "",
            cp,
            x - (left + right) / 2.0 * space,
            baseline,
            space,
            false,
        )?;
        return Some(format!(
            r#"<g class="{class}" data-x="{}" data-baseline="{}" data-print-left="{}" data-print-right="{}" data-print-top="{}" data-print-bottom="{}">{path}</g>"#,
            f(x),
            f(baseline),
            f(x + (left - right) / 2.0 * space),
            f(x + (right - left) / 2.0 * space),
            f(baseline + top * space),
            f(baseline + bottom * space)
        ));
    }
    // An "above" glyph sits on its baseline; a "below" glyph hangs from it.
    let (cp, baseline) = if dir < 0.0 || above == below {
        (above, y + centre * space)
    } else {
        (below, y - centre * space)
    };
    glyph(&class, cp, x, baseline, space, true)
}
#[cfg(test)]
pub(crate) mod path_tests {
    use super::*;

    /// The points of the relative form must be exactly the two-decimal points of the outline.
    #[test]
    fn relative_paths_keep_every_point() {
        for code_point in ['\u{E050}', '\u{E062}', '\u{E0A3}', '\u{E520}', '\u{E000}'] {
            let glyph = outline(code_point).unwrap();
            let place = |px: f32, py: f32| (123.45 + px * 0.0371, 67.89 + py * 0.0371);
            let mut d = String::new();
            write_outline(&mut d, glyph, place);
            let expected: Vec<(i64, i64)> = glyph
                .points
                .iter()
                .map(|&(px, py)| {
                    let (x, y) = place(f32::from(px), f32::from(py));
                    let h = |v: f32| (f64::from(v) * 100.0).round_ties_even() as i64;
                    (h(x), h(y))
                })
                .collect();
            let read = absolute_points(&d);
            assert_eq!(read, expected, "{code_point:?}");
        }
    }

    /// Every point of path data as `write_outline` writes it, in hundredths, absolute.
    pub(crate) fn absolute_points(d: &str) -> Vec<(i64, i64)> {
        let (mut points, mut current, mut start) = (Vec::new(), (0, 0), (0, 0));
        let mut rest = d;
        while let Some(command) = rest.chars().next() {
            let end = rest[1..]
                .find(|c: char| c.is_ascii_alphabetic())
                .map_or(rest.len(), |i| i + 1);
            let mut numbers = Vec::new();
            let text = &rest[1..end];
            let mut from = 0;
            let bytes = text.as_bytes();
            for i in 1..=bytes.len() {
                let split = i == bytes.len()
                    || matches!(bytes[i], b' ' | b',' | b'-')
                    || (bytes[i] == b'.' && text[from..i].contains('.'));
                if split {
                    let piece = text[from..i].trim_matches([' ', ',']);
                    if !piece.is_empty() {
                        let value: f64 = piece.parse().unwrap();
                        numbers.push((value * 100.0).round() as i64);
                    }
                    from = i;
                }
            }
            match command {
                'M' => {
                    current = (numbers[0], numbers[1]);
                    start = current;
                    points.push(current);
                }
                'l' => {
                    for pair in numbers.chunks(2) {
                        current = (current.0 + pair[0], current.1 + pair[1]);
                        points.push(current);
                    }
                }
                'c' => {
                    for six in numbers.chunks(6) {
                        for pair in six.chunks(2) {
                            points.push((current.0 + pair[0], current.1 + pair[1]));
                        }
                        current = (current.0 + six[4], current.1 + six[5]);
                    }
                }
                'Z' => current = start,
                other => panic!("unexpected command {other}"),
            }
            rest = &rest[end..];
        }
        points
    }
}

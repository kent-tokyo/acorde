//! Places the words, marks and symbols of one page.
use super::*;

/// One word, mark or symbol being placed: where it was written, where it is now,
/// and what it may and may not move past.
#[derive(Clone, Copy)]
struct Word<'a, 'd> {
    text: roxmltree::Node<'a, 'd>,
    p: usize,
    row: usize,
    staff: usize,
    written_staff: usize,
    metrics: crate::TextRunMetrics,
    local: f32,
    mark: Option<roxmltree::Node<'a, 'd>>,
    left: f32,
    right: f32,
    shift_x: f32,
    minimum_left: f32,
    y: f32,
    original_y: f32,
    under: bool,
    own_bar_left: Option<f32>,
    reserve_lyrics: bool,
    lyric_flipped: bool,
    staff_scoped_text: bool,
    between_own_staves: bool,
    ornament: bool,
    gap_chord: bool,
    fingering: bool,
    gap_dynamic: bool,
    drawn_trill: bool,
    pedal_sign: bool,
    beside_neighbour_slur: bool,
    dash_end: Option<f32>,
}

/// The measure a word belongs to, and the staff and system it is drawn on.
struct Address<'a, 'd> {
    owner: roxmltree::Node<'a, 'd>,
    p: usize,
    s: usize,
    staff: usize,
    row: usize,
}

/// The word's drawn extent where the screen renderer put it.
struct Extent<'a, 'd> {
    metrics: crate::TextRunMetrics,
    original_y: f32,
    local: f32,
    mark: Option<roxmltree::Node<'a, 'd>>,
    left: f32,
    right: f32,
}

fn address<'a, 'd>(
    text: roxmltree::Node<'a, 'd>,
    rows: &Rows<'_>,
) -> Result<Option<Address<'a, 'd>>, Error> {
    let Some(owner) = (text.attribute("class") == Some("acorde-measure-number"))
        .then_some(text)
        .or_else(|| {
            text.ancestors()
                .find(|n| n.attribute("data-acorde-kind") == Some("measure"))
        })
    else {
        return Ok(None);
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

    Ok(Some(Address {
        owner,
        p,
        s,
        staff,
        row,
    }))
}

fn extent<'a, 'd>(text: roxmltree::Node<'a, 'd>, rows: &Rows<'_>) -> Result<Extent<'a, 'd>, Error> {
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
    Ok(Extent {
        metrics,
        original_y,
        local,
        mark,
        left,
        right,
    })
}

/// Fits the word within its system and starts it at the height its kind asks for.
fn start<'a, 'd>(
    text: roxmltree::Node<'a, 'd>,
    rows: &Rows<'_>,
    acc: &PageInk,
    marks: &PageMarks,
    address: Address<'a, 'd>,
    extent: Extent<'a, 'd>,
) -> Result<Word<'a, 'd>, Error> {
    let Address {
        owner,
        p,
        s,
        mut staff,
        row,
    } = address;
    let Extent {
        metrics,
        original_y,
        local,
        mark,
        mut left,
        mut right,
    } = extent;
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
    let shift_x = (rows.row_widths[row] - 0.25 * SPACE - right)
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
    let lyric_flipped = false;
    let staff_scoped_text = text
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
    let beside_neighbour_slur = false;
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
    Ok(Word {
        text,
        p,
        row,
        staff,
        written_staff,
        metrics,
        local,
        mark,
        left,
        right,
        shift_x,
        minimum_left,
        y,
        original_y,
        under,
        own_bar_left,
        reserve_lyrics,
        lyric_flipped,
        staff_scoped_text,
        between_own_staves,
        ornament,
        gap_chord,
        fingering,
        gap_dynamic,
        drawn_trill,
        pedal_sign,
        beside_neighbour_slur,
        dash_end,
    })
}

pub(in crate::print_preflight) fn page_text(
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
        let Some(address) = address(text, rows)? else {
            continue;
        };
        // Each word is checked against its own system's ink only.
        let row_ink = page_ink.row(acc, address.row)?;
        let extent = extent(text, rows)?;
        let mut word = start(text, rows, acc, marks, address, extent)?;
        let passes =
            acc.curves.len() + marks.placed.len() + acc.note_bounds.len() + acc.rolls.len();
        for _ in 0..=passes.min(256) {
            let previous = word.y;
            let previous_staff = word.staff;
            if find_lane(&mut word, rows, acc, marks, row_ink)
                || clear_neighbour_slur(&mut word, rows, acc, marks, row_ink)
                || clear_ink(&mut word, rows, acc, marks, row_ink)
            {
                continue;
            }
            hold_to_staff(&mut word, rows, acc, marks, row_ink);
            // A text handed to the next staff must still clear what is
            // already placed there, even when its height did not change.
            if (word.y - previous).abs() < 0.001 && word.staff == previous_staff {
                break;
            }
        }
        settle_in_gap(&mut word, rows, acc, marks, row_ink);
        record(&word, svg, rows, geometry, acc, marks);
    }
    Ok(())
}

/// Moves the word sideways to a free lane; `true` asks for another pass after
/// clearing the ink vertically instead.
fn find_lane(
    w: &mut Word<'_, '_>,
    rows: &Rows<'_>,
    _acc: &PageInk,
    marks: &PageMarks,
    row_ink: &RowInk,
) -> bool {
    let Word {
        p,
        row,
        staff,
        metrics,
        minimum_left,
        own_bar_left,
        between_own_staves,
        gap_chord,
        fingering,
        drawn_trill,
        pedal_sign,
        beside_neighbour_slur,
        ..
    } = *w;
    let width = w.right - w.left;
    // Key signatures and other fixed ink also close a lane: a word moved to a
    // system's start must not land on its signature.
    let mut blocked: Vec<_> = row_ink
        .rolls
        .iter()
        .chain(&row_ink.ink_obstacles)
        .filter(|&&(r, _, _, t, b)| {
            r == row
                && w.y + metrics.bottom_mm + CLEARANCE > t
                && w.y + metrics.top_mm - CLEARANCE < b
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
            && ((w.under && s == staff + 1 && bottom <= rows.tops[row][s])
                || (!w.under && s + 1 == staff && top >= rows.bottoms[row][s]))
            && w.y + metrics.bottom_mm + CLEARANCE > top
            && w.y + metrics.top_mm - CLEARANCE < bottom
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
            && w.y + metrics.bottom_mm + CLEARANCE > bar_top
            && w.y + metrics.top_mm - CLEARANCE < bar_bottom
        {
            blocked.push((bar_left - width - CLEARANCE, bar_right + CLEARANCE));
        }
    }
    for curve in row_ink.curves.iter().filter(|c| {
        c.row == row
            && ((c.first_staff != c.last_staff && c.first_staff <= staff && staff <= c.last_staff)
                || (beside_neighbour_slur
                    && c.first_staff == c.last_staff
                    && rows.refs[c.first_staff].0 == p
                    && if w.under {
                        c.first_staff == staff + 1
                    } else {
                        c.last_staff + 1 == staff
                    }))
    }) {
        for segment in 0..32 {
            let a = curve.p[0] + (curve.p[4] - curve.p[0]) * segment as f32 / 32.0;
            let b = curve.p[0] + (curve.p[4] - curve.p[0]) * (segment + 1) as f32 / 32.0;
            if let Some((top, bottom)) = curve.range(a.min(b), a.max(b))
                && w.y + metrics.bottom_mm + CLEARANCE > top
                && w.y + metrics.top_mm - CLEARANCE < bottom
            {
                let lane = (a.min(b) - width - CLEARANCE, a.max(b) + CLEARANCE);
                blocked.push(lane);
                unbarred_blocked.push(lane);
            }
        }
    }
    let ordinary_blocked = blocked.clone();
    if w.staff_scoped_text {
        // Text held to its staff cannot stack over a direction already
        // placed there, so it takes a free lane beside it.
        // Between two staves of one instrument, directions placed for
        // either staff share the lane.
        // Side by side, two directions keep a word space between them.
        for &(r, s, l, h, top, bottom) in &marks.placed {
            if r == row
                && (s == staff || s + 1 == staff)
                && w.y + metrics.bottom_mm + CLEARANCE > top
                && w.y + metrics.top_mm - CLEARANCE < bottom
            {
                blocked.push((l - width - SPACE, h + SPACE));
            }
        }
        for &(r, s, x, top, bottom) in &row_ink.stems {
            if r == row
                && s == staff
                && w.y + metrics.bottom_mm + CLEARANCE > top
                && w.y + metrics.top_mm - CLEARANCE < bottom
            {
                blocked.push((x - width - CLEARANCE, x + CLEARANCE));
            }
        }
    }
    let next = crate::render::nearest_text_gap(
        w.left,
        minimum_left,
        rows.row_widths[row] - 0.25 * SPACE - width,
        blocked,
    )
    .or_else(|| {
        // Keep the former outward escape when no horizontal lane exists.
        // This remains a known placement limitation for crowded scores.
        w.staff_scoped_text = false;
        crate::render::nearest_text_gap(
            w.left,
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
            w.left,
            minimum_left,
            rows.row_widths[row] - 0.25 * SPACE - width,
            unbarred_blocked,
        )
    });
    let next = next.filter(|&next| {
        let shift = (next - w.left).abs();
        (!pedal_sign || shift <= 1.5 * SPACE)
            && (!drawn_trill || shift <= 0.5 * SPACE)
            && (!fingering || shift <= 0.001)
            && (!gap_chord || beside_neighbour_slur || shift <= SPACE)
    });
    if let Some(next) = next {
        w.shift_x += next - w.left;
        w.left = next;
        w.right = w.left + width;
    } else {
        // Every lane at this height crosses a cross-staff curve or an
        // arpeggio, as a slur spanning a whole piano system does. Clear
        // that ink vertically at the authored position instead of
        // failing the score.
        let before = w.y;
        let mut obstacles: Vec<(f32, f32)> = row_ink
            .rolls
            .iter()
            .filter(|&&(r, l, h, _, _)| {
                r == row && w.left < h + CLEARANCE && w.right > l - CLEARANCE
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
                .filter_map(|c| c.range(w.left - CLEARANCE, w.right + CLEARANCE)),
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
            w.under = (down - before).abs() <= (before - up).abs();
            w.y = if w.under { down } else { up };
            return true;
        }
    }
    false
}

/// Clears a neighbouring staff's slur sagging into the lane; `true` asks for another pass.
fn clear_neighbour_slur(
    w: &mut Word<'_, '_>,
    rows: &Rows<'_>,
    _acc: &PageInk,
    marks: &PageMarks,
    row_ink: &RowInk,
) -> bool {
    let Word {
        text,
        p,
        row,
        staff,
        metrics,
        left,
        right,
        under,
        ..
    } = *w;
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
        neighbour && w.y + metrics.bottom_mm > low && w.y + metrics.top_mm < high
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
        options.sort_by(|a, b| (a - w.y).abs().total_cmp(&(b - w.y).abs()));
        if let Some(&clear) = options.iter().find(|&&candidate| free(candidate)) {
            w.y = clear;
        } else if !w.beside_neighbour_slur && text.attribute("class") == Some("acorde-chord-symbol")
        {
            w.beside_neighbour_slur = true;
            return true;
        }
    }
    false
}

/// Clears slurs, digits, marks, stems and syllables vertically; `true` asks for another pass.
fn clear_ink(
    w: &mut Word<'_, '_>,
    rows: &Rows<'_>,
    acc: &PageInk,
    marks: &PageMarks,
    row_ink: &RowInk,
) -> bool {
    let Word {
        text,
        row,
        staff,
        metrics,
        left,
        right,
        reserve_lyrics,
        dash_end,
        ..
    } = *w;
    for curve in row_ink
        .curves
        .iter()
        .filter(|c| c.row == row && c.first_staff == staff && c.last_staff == staff)
    {
        if let Some((low, high)) = curve.range(left - CLEARANCE, right + CLEARANCE)
            && w.y + metrics.bottom_mm + CLEARANCE > low
            && w.y + metrics.top_mm - CLEARANCE < high
        {
            w.y = if w.under {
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
        let near = s == staff || (digit_under && s + 1 == staff) || (digit_over && s == staff + 1);
        if r == row
            && near
            && (digit_under || digit_over)
            && left < h + reach
            && right > l - reach
            && w.y + metrics.bottom_mm > t - CLEARANCE
            && w.y + metrics.top_mm < b + CLEARANCE
        {
            w.y = if digit_under {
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
            && w.y + metrics.bottom_mm > t - CLEARANCE
            && w.y + metrics.top_mm < b + CLEARANCE
        {
            w.y = if w.under {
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
            && w.y + metrics.bottom_mm + CLEARANCE > top
            && w.y + metrics.top_mm - CLEARANCE < bottom
        {
            w.y = if w.under {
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
                && bracket_under == w.under
                && l < line_end
                && h > right
                && w.y + metrics.bottom_mm + CLEARANCE > top
                && w.y + metrics.top_mm - CLEARANCE < bottom
            {
                w.y = if w.under {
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
            && w.y + metrics.bottom_mm + CLEARANCE > top
            && w.y + metrics.top_mm - CLEARANCE < bottom
        {
            w.y = if w.under {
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
                    && w.y + metrics.bottom_mm + CLEARANCE > top
                    && w.y + metrics.top_mm - CLEARANCE < bottom
            })
    {
        if w.under && !w.lyric_flipped && top > rows.bottoms[row][staff] {
            w.lyric_flipped = true;
            w.under = false;
            w.y = rows.tops[row][staff] - CLEARANCE - metrics.bottom_mm;
            return true;
        }
        w.y = if w.under {
            bottom + CLEARANCE - metrics.top_mm
        } else {
            top - CLEARANCE - metrics.bottom_mm
        };
    }
    false
}

/// Keeps the word with its own staff, or hands it to the next one.
fn hold_to_staff(
    w: &mut Word<'_, '_>,
    rows: &Rows<'_>,
    _acc: &PageInk,
    _marks: &PageMarks,
    row_ink: &RowInk,
) {
    let Word {
        p,
        row,
        metrics,
        left,
        right,
        under,
        staff_scoped_text,
        ornament,
        gap_chord,
        gap_dynamic,
        ..
    } = *w;
    // Note-owned marks can escape an interior lane when it cannot fit.
    // Measure text belongs to its written staff: reserve its ink against
    // that staff so reflow opens the lane instead of changing ownership.
    if staff_scoped_text
        && under
        && w.staff + 1 < rows.refs.len()
        && rows.refs[w.staff + 1].0 == p
        && w.y + metrics.bottom_mm + CLEARANCE > rows.tops[row][w.staff + 1]
    {
        w.y = rows.bottoms[row][w.staff] + CLEARANCE - metrics.top_mm;
    } else if (staff_scoped_text || gap_chord)
        && !under
        && w.staff > 0
        && rows.refs[w.staff - 1].0 == p
        && w.y + metrics.top_mm - CLEARANCE < rows.bottoms[row][w.staff - 1]
    {
        // Sit over the staff's own notes and slurs, not only its top
        // line; the reservation below then opens the gap above for
        // this text. (A slur rising over the top line otherwise
        // touched the text, as in a v18 print holdout song.)
        let ink_top = row_ink
            .note_bounds
            .iter()
            .filter(|&&(r, s, l, h, ..)| {
                r == row && s == w.staff && left < h + CLEARANCE && right > l - CLEARANCE
            })
            .map(|&(.., t, _)| t)
            .chain(
                row_ink
                    .curves
                    .iter()
                    .filter(|c| c.row == row && c.first_staff == w.staff && c.last_staff == w.staff)
                    .filter_map(|c| c.range(left - CLEARANCE, right + CLEARANCE))
                    .map(|(low, _)| low),
            )
            .fold(rows.tops[row][w.staff], f32::min);
        let ink_top = if gap_chord {
            row_ink
                .stems
                .iter()
                .filter(|&&(r, s, x, ..)| {
                    r == row && s == w.staff && left < x + CLEARANCE && right > x - CLEARANCE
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
            marks.into_iter().fold(
                ink_top,
                |top, (t, b)| {
                    if t < top && b > top - SPACE { t } else { top }
                },
            )
        } else {
            ink_top
        };
        w.y = ink_top - CLEARANCE - metrics.bottom_mm;
    } else if !staff_scoped_text
        && !ornament
        && !gap_dynamic
        && under
        && w.staff + 1 < rows.refs.len()
        && rows.refs[w.staff + 1].0 == p
        && w.y + metrics.bottom_mm + CLEARANCE > rows.tops[row][w.staff + 1]
    {
        w.staff += 1;
        w.y =
            w.y.max(rows.bottoms[row][w.staff] + CLEARANCE - metrics.top_mm);
    } else if !staff_scoped_text
        && !ornament
        && !gap_dynamic
        && !under
        && w.staff > 0
        && rows.refs[w.staff - 1].0 == p
        && w.y + metrics.top_mm - CLEARANCE < rows.bottoms[row][w.staff - 1]
    {
        w.staff -= 1;
        w.y =
            w.y.min(rows.tops[row][w.staff] - CLEARANCE - metrics.bottom_mm);
    }
}

/// Returns a gap dynamic pushed past the other staff, and lifts a word off its notes.
fn settle_in_gap(
    w: &mut Word<'_, '_>,
    rows: &Rows<'_>,
    acc: &PageInk,
    marks: &PageMarks,
    row_ink: &RowInk,
) {
    let Word {
        p,
        row,
        staff,
        written_staff,
        metrics,
        minimum_left,
        under,
        gap_dynamic,
        ..
    } = *w;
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
            other < rows.refs.len() && w.y + metrics.top_mm >= rows.tops[row][other]
        } else {
            other < rows.refs.len() && w.y + metrics.bottom_mm <= rows.bottoms[row][other]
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
                && w.left - CLEARANCE < x
                && x < w.right + CLEARANCE
                && t <= gap_top
                && b >= gap_bottom
        });
        if escaped && spanned {
            let lane_y = if under {
                rows.bottoms[row][staff] + CLEARANCE - metrics.top_mm
            } else {
                rows.tops[row][staff] - CLEARANCE - metrics.bottom_mm
            };
            let width = w.right - w.left;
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
                w.left,
                minimum_left,
                rows.row_widths[row] - 0.25 * SPACE - width,
                blocked,
            ) {
                w.shift_x += next - w.left;
                w.left = next;
                w.right = w.left + width;
                w.y = lane_y;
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
                    && w.left < h
                    && w.right > l
                    && w.y + metrics.bottom_mm > t
                    && w.y + metrics.top_mm < b
            })
            .map(|&(.., t, _)| w.y + metrics.bottom_mm - t + 0.1 * SPACE)
            .fold(0.0_f32, f32::max);
        if lift > 0.0 && lift <= CLEARANCE {
            w.y -= lift;
        }
    }
}

fn record(
    w: &Word<'_, '_>,
    svg: &str,
    rows: &Rows<'_>,
    geometry: &mut [MeasuredRowGeometry],
    acc: &mut PageInk,
    marks: &mut PageMarks,
) {
    let Word {
        text,
        row,
        staff,
        written_staff,
        metrics,
        left,
        right,
        shift_x,
        y,
        original_y,
        under,
        local,
        mark,
        reserve_lyrics,
        dash_end,
        ..
    } = *w;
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

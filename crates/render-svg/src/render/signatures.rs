use super::*;

pub(super) fn collect_staff_refs(score: &Score) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (pi, part) in score.parts.iter().enumerate() {
        for (si, staff) in part.staves.iter().enumerate() {
            if staff.presentation.visible {
                out.push((pi, si));
            }
        }
    }
    out
}

/// Whether a cutaway staff needs a visual representation in a given system.
/// Plain rests are intentionally omitted; all authored visual content remains visible.
pub(super) fn staff_has_visible_content(
    staff: &acorde_core::Staff,
    measure_indices: &[usize],
) -> bool {
    measure_indices.iter().any(|&measure_index| {
        let Some(measure) = staff.measures.get(measure_index) else {
            return false;
        };
        measure.voices.iter().flatten().any(|note| !note.is_rest)
            || !measure.timed_dynamics.is_empty()
            || measure.timed_pedals.iter().any(|pedal| !pedal.hide_sign)
            || !measure.texts.is_empty()
            || !measure.figured_bass.is_empty()
            || !measure.harp_pedal_diagrams.is_empty()
            || !measure.accordion_registrations.is_empty()
            || !measure.bellows_marks.is_empty()
            || measure.tempo_text.is_some()
            || measure.rehearsal.is_some()
            || measure.navigation.is_some()
            || measure.expression_text.is_some()
            || measure.multi_rest_count.is_some()
    })
}

#[derive(Clone)]
pub(super) struct EffectiveState {
    pub(super) clef: Clef,
    pub(super) key_fifths: i8,
    pub(super) time_sig: TimeSignature,
    pub(super) time_symbol: Option<TimeSymbol>,
    pub(super) time_sig_hidden: bool,
}

/// Whether a measure shows a meter: one written there that differs from the meter in
/// force before it. A source that restates an unchanged meter (an exporter writing
/// `<time>` again on a later staff or measure) draws nothing, as engravers print it.
pub(super) fn meter_changes_at(score: &Score, part: usize, staff: usize, measure: usize) -> bool {
    let Some(bar) = score.parts[part].staves[staff].measures.get(measure) else {
        return false;
    };
    if bar.time_sig_hidden || (bar.time_sig.is_none() && bar.time_symbol.is_none()) {
        return false;
    }
    if measure == 0 {
        return true;
    }
    let Ok(previous) = effective_state(score, part, staff, measure - 1) else {
        return true;
    };
    bar.time_sig
        .as_ref()
        .is_some_and(|t| *t != previous.time_sig)
        || bar
            .time_symbol
            .is_some_and(|symbol| Some(symbol) != previous.time_symbol)
        || (bar.time_symbol.is_none() && previous.time_symbol.is_some())
}

pub(super) fn effective_state(
    score: &Score,
    part: usize,
    staff: usize,
    up_to_measure: usize,
) -> Result<EffectiveState, RenderError> {
    let s = &score.parts[part].staves[staff];
    let cached = staff_facts::with_facts(s, |facts| {
        if facts.states.is_empty() {
            facts.states = signature_states(score, s);
        }
        facts.states[up_to_measure.min(facts.states.len() - 1)].clone()
    });
    let mut state = match cached {
        Some(state) => state,
        None => signature_states(score, s)
            .into_iter()
            .take(up_to_measure + 1)
            .next_back()
            .unwrap_or_else(|| opening_state(score, s)),
    };
    // Past the last bar a mid-bar clef of that bar is in force too.
    if up_to_measure >= s.measures.len()
        && let Some(change) = s
            .measures
            .last()
            .and_then(|measure| measure.mid_clefs.last())
    {
        state.clef = change.clef.clone();
    }
    geometry::clef_bottom_line(&state.clef)?;
    Ok(state)
}

fn opening_state(score: &Score, staff: &acorde_core::Staff) -> EffectiveState {
    EffectiveState {
        clef: staff.clef.clone(),
        key_fifths: score.settings.key_signature.fifths,
        time_sig: score.settings.time_signature.clone(),
        time_symbol: None,
        time_sig_hidden: false,
    }
}

/// The state at each bar: what it and the bars before it set, with the mid-bar clefs of
/// earlier bars only.
fn signature_states(score: &Score, staff: &acorde_core::Staff) -> Vec<EffectiveState> {
    let mut state = opening_state(score, staff);
    let mut states = Vec::with_capacity(staff.measures.len());
    for measure in &staff.measures {
        if let Some(c) = &measure.clef {
            state.clef = c.clone();
        }
        if let Some(k) = &measure.key_sig {
            state.key_fifths = k.fifths;
        }
        if let Some(t) = &measure.time_sig {
            state.time_sig = t.clone();
            state.time_symbol = measure.time_symbol;
            state.time_sig_hidden = measure.time_sig_hidden;
        } else if measure.time_symbol.is_some() {
            state.time_symbol = measure.time_symbol;
        }
        states.push(state.clone());
        if let Some(change) = measure.mid_clefs.last() {
            state.clef = change.clef.clone();
        }
    }
    states
}

pub(super) fn measure_total_beats(
    score: &Score,
    staff_ref: &(usize, usize),
    measure_idx: usize,
) -> f64 {
    staff_facts::measure_beats(
        &score.parts[staff_ref.0].staves[staff_ref.1],
        measure_idx,
        &score.settings.time_signature,
    )
}

// ── header widths ──────────────────────────────────────────────────────────────

pub(super) fn header_width_u(
    clef: &Clef,
    key_fifths: i8,
    time_sig: Option<&TimeSignature>,
    time_symbol: Option<TimeSymbol>,
) -> f32 {
    let clef_w = match clef.without_octave() {
        Clef::Treble => 2.2,
        Clef::Bass => 2.6,
        Clef::Percussion => 1.6,
        _ => 2.1,
    };
    let key_count = key_fifths.unsigned_abs().min(7) as f32;
    let key_w = if key_count > 0.0 {
        key_count * key_signature_step_u(key_fifths.signum()) + HEADER_GAP_U
    } else {
        0.0
    };
    let time_w = time_sig
        .map(|time| time_signature_width_u(time, time_symbol))
        .unwrap_or(0.0);
    clef_w + key_w + time_w
}

pub(super) fn time_signature_width_u(time: &TimeSignature, symbol: Option<TimeSymbol>) -> f32 {
    if matches!(
        (symbol, time.numerator, time.denominator),
        (Some(TimeSymbol::Common), 4, 4) | (Some(TimeSymbol::Cut), 2, 2)
    ) {
        return 1.7 + HEADER_GAP_U + 0.5;
    }
    // The bold numerals want a little more air before the first note.
    digit_count(time.numerator).max(digit_count(time.denominator)) as f32 * glyphs::DIGIT_WIDTH_U
        + HEADER_GAP_U
        + 0.5
}

/// "TAB" clef: the three letters stacked over the middle of a tablature staff.
pub(super) fn write_tab_clef(
    body: &mut String,
    x: f32,
    bottom_y: f32,
    space: f32,
    lines: u8,
) -> f32 {
    let span = f32::from(lines.max(2) - 1) * space;
    let letter = (span / 3.4).clamp(0.7 * space, 1.4 * space);
    let top = bottom_y - span / 2.0 - 1.5 * letter;
    let cx = x + 0.7 * space;
    let _ = write!(body, r#"<g class="acorde-clef acorde-clef-tab">"#);
    for (index, glyph) in ["T", "A", "B"].iter().enumerate() {
        let _ = write!(
            body,
            r#"<text x="{}" y="{}" text-anchor="middle" font-family="sans-serif" font-weight="bold" font-size="{}">{}</text>"#,
            f(cx),
            f(top + letter * (index as f32 + 1.0) - 0.1 * letter),
            f(letter * 1.05),
            glyph
        );
    }
    body.push_str("</g>");
    1.4 * space
}

pub(super) fn write_clef(
    body: &mut String,
    clef: &Clef,
    x: f32,
    bottom_y: f32,
    space: f32,
) -> Result<f32, RenderError> {
    match clef {
        // `middle=` remaps the written staff positions; it does not alter the conventional
        // glyph selected by the clef declaration.
        Clef::AbcMiddle { base, .. } => write_clef(body, base, x, bottom_y, space),
        Clef::Treble8vb | Clef::Treble8va | Clef::Bass8vb | Clef::Bass8va => {
            let advance = write_clef(body, &clef.without_octave(), x, bottom_y, space)?;
            // The small 8 below or above the clef.
            let treble = clef.without_octave() == Clef::Treble;
            let y = match (treble, clef.octave_change() < 0) {
                (true, true) => bottom_y + 2.45 * space,
                (true, false) => bottom_y - STAFF_HEIGHT_U * space - 2.0 * space,
                (false, true) => bottom_y + 1.35 * space,
                (false, false) => bottom_y - STAFF_HEIGHT_U * space - 0.45 * space,
            };
            let _ = write!(
                body,
                r#"<text class="acorde-clef-octave" x="{}" y="{}" text-anchor="middle" font-family="serif" font-style="italic" font-size="{}">8</text>"#,
                f(x + if treble { 1.05 } else { 0.9 } * space),
                f(y),
                f(1.25 * space)
            );
            Ok(advance)
        }
        Clef::Soprano => {
            body.push_str(&glyphs::clef_c(x, bottom_y, space, 0.0));
            Ok(1.95 * space)
        }
        Clef::MezzoSoprano => {
            body.push_str(&glyphs::clef_c(x, bottom_y, space, 1.0));
            Ok(1.95 * space)
        }
        Clef::Baritone => {
            body.push_str(&glyphs::clef_c(x, bottom_y, space, 4.0));
            Ok(1.95 * space)
        }
        Clef::Treble => {
            body.push_str(&glyphs::clef_treble(x, bottom_y, space));
            Ok(2.0 * space)
        }
        Clef::Bass => {
            body.push_str(&glyphs::clef_bass(x, bottom_y, space));
            Ok(2.4 * space)
        }
        Clef::Alto => {
            body.push_str(&glyphs::clef_c(x, bottom_y, space, 2.0));
            Ok(1.95 * space)
        }
        Clef::Tenor => {
            body.push_str(&glyphs::clef_c(x, bottom_y, space, 3.0));
            Ok(1.95 * space)
        }
        Clef::Percussion => {
            body.push_str(&glyphs::clef_percussion(x, bottom_y, space));
            Ok(1.2 * space)
        }
        _ => write_clef(body, &Clef::Treble, x, bottom_y, space),
    }
}

pub(super) fn cancellation_count(old: i8, new: i8) -> usize {
    let old_count = old.unsigned_abs().min(7) as usize;
    if old == 0 {
        0
    } else if new == 0 || old.signum() != new.signum() {
        old_count
    } else {
        old_count.saturating_sub(new.unsigned_abs().min(7) as usize)
    }
}

pub(super) fn write_key_cancellations(
    body: &mut String,
    clef: &Clef,
    old: i8,
    new: i8,
    x: f32,
    bottom_y: f32,
    space: f32,
) -> f32 {
    let count = cancellation_count(old, new);
    if count == 0 {
        return 0.0;
    }
    let positions = key_signature_positions(clef, old > 0);
    let skip = if old.signum() == new.signum() && new != 0 {
        new.unsigned_abs().min(7) as usize
    } else {
        0
    };
    let step = key_signature_step_u(0) * space;
    body.push_str(r#"<g class="acorde-key-sig acorde-key-cancellation">"#);
    for (i, &position) in positions.iter().skip(skip).take(count).enumerate() {
        body.push_str(&glyphs::accidental(
            0,
            x + (i as f32 + 0.5) * step,
            bottom_y + geometry::position_y(position, space),
            space,
        ));
    }
    body.push_str("</g>");
    count as f32 * step
}

/// Key signature accidentals at the conventional engraved staff positions for each clef
/// (position 0 = bottom line): the treble/bass zigzag, one step lower in the alto clef, and
/// the tenor clef's sharps starting low so none leaves the staff.
pub(super) fn write_key_signature(
    body: &mut String,
    clef: &Clef,
    fifths: i8,
    x: f32,
    bottom_y: f32,
    space: f32,
) -> Result<f32, RenderError> {
    let count = fifths.unsigned_abs().min(7) as usize;
    if count == 0 {
        return Ok(0.0);
    }
    let positions = key_signature_positions(clef, fifths > 0);
    let alter: i8 = if fifths > 0 { 1 } else { -1 };
    let step_u = key_signature_step_u(alter);
    body.push_str(r#"<g class="acorde-key-sig">"#);
    let mut cx = x;
    for &position in &positions[..count] {
        let y = bottom_y + geometry::position_y(position, space);
        cx += step_u / 2.0 * space;
        body.push_str(&glyphs::accidental(alter, cx, y, space));
        cx += step_u / 2.0 * space;
    }
    body.push_str("</g>");
    Ok(cx - x)
}

/// Horizontal advance of one key-signature accidental (u).
pub(super) fn key_signature_step_u(alter: i8) -> f32 {
    glyphs::accidental_width_u(alter) + 0.2
}

/// Staff positions (0 = bottom line) of the seven key-signature sharps or flats, in order.
pub(super) fn key_signature_positions(clef: &Clef, sharps: bool) -> [i32; 7] {
    // C clefs on the outer lines: the treble zigzag moved to the clef, each sign kept on the
    // staff.
    let shift = match clef {
        Clef::Soprano => Some(2),
        Clef::MezzoSoprano => Some(-3),
        Clef::Baritone => Some(3),
        _ => None,
    };
    if let Some(shift) = shift {
        let mut positions = key_signature_positions(&Clef::Treble, sharps);
        for position in &mut positions {
            *position += shift;
            while *position > 8 {
                *position -= 7;
            }
            while *position < 0 {
                *position += 7;
            }
        }
        return positions;
    }
    match (clef, sharps) {
        (Clef::Alto, true) => [7, 4, 8, 5, 2, 6, 3],
        (Clef::Alto, false) => [3, 6, 2, 5, 1, 4, 0],
        (Clef::Tenor, true) => [2, 6, 3, 7, 4, 8, 5],
        (Clef::Tenor, false) => [4, 7, 3, 6, 2, 5, 1],
        (_, true) => [8, 5, 9, 6, 3, 7, 4],
        (_, false) => [4, 7, 3, 6, 2, 5, 1],
    }
}

pub(super) fn write_time_signature(
    body: &mut String,
    ts: &TimeSignature,
    symbol: Option<TimeSymbol>,
    x: f32,
    bottom_y: f32,
    space: f32,
) {
    let top_y = bottom_y - STAFF_HEIGHT_U * space;
    if matches!(
        (symbol, ts.numerator, ts.denominator),
        (Some(TimeSymbol::Common), 4, 4) | (Some(TimeSymbol::Cut), 2, 2)
    ) {
        let cut = symbol == Some(TimeSymbol::Cut);
        if let Some(glyph) = smufl::time_symbol(cut, x, top_y + 2.0 * space, space) {
            let _ = write!(
                body,
                r#"<g class="acorde-time-sig acorde-time-symbol" data-symbol="{}">{glyph}</g>"#,
                if cut { "cut" } else { "common" }
            );
            return;
        }
        let _ = write!(
            body,
            r#"<g class="acorde-time-sig acorde-time-symbol" data-symbol="{}"><path d="M {} {} C {} {} {} {} {} {} C {} {} {} {} {} {} C {} {} {} {} {} {} C {} {} {} {} {} {}" fill="none" stroke="black" stroke-width="{}" stroke-linecap="round"/>"#,
            if cut { "cut" } else { "common" },
            f(x + 1.45 * space),
            f(top_y + 0.95 * space),
            f(x + 1.25 * space),
            f(top_y + 0.65 * space),
            f(x + 0.95 * space),
            f(top_y + 0.5 * space),
            f(x + 0.7 * space),
            f(top_y + 0.6 * space),
            f(x + 0.15 * space),
            f(top_y + 0.85 * space),
            f(x + 0.08 * space),
            f(top_y + 1.35 * space),
            f(x + 0.08 * space),
            f(top_y + 2.0 * space),
            f(x + 0.08 * space),
            f(top_y + 2.65 * space),
            f(x + 0.15 * space),
            f(top_y + 3.15 * space),
            f(x + 0.7 * space),
            f(top_y + 3.4 * space),
            f(x + 0.95 * space),
            f(top_y + 3.5 * space),
            f(x + 1.25 * space),
            f(top_y + 3.35 * space),
            f(x + 1.45 * space),
            f(top_y + 3.05 * space),
            f(0.24 * space),
        );
        if cut {
            let _ = write!(
                body,
                r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                f(x + 0.82 * space),
                f(top_y + 0.15 * space),
                f(x + 0.82 * space),
                f(top_y + 3.85 * space),
                f(0.15 * space),
            );
        }
        body.push_str("</g>");
        return;
    }
    // Numerator and denominator each fill half the staff, centred on the wider of the two.
    let width = |n: u8| digit_count(n) as f32 * glyphs::DIGIT_WIDTH_U;
    let column = width(ts.numerator).max(width(ts.denominator));
    body.push_str(r#"<g class="acorde-time-sig">"#);
    write_number(
        body,
        ts.numerator,
        x + (column - width(ts.numerator)) / 2.0 * space,
        top_y,
        space,
    );
    write_number(
        body,
        ts.denominator,
        x + (column - width(ts.denominator)) / 2.0 * space,
        top_y + 2.0 * space,
        space,
    );
    body.push_str("</g>");
}

pub(super) fn digit_count(n: u8) -> usize {
    n.to_string().len()
}

pub(super) fn write_number(body: &mut String, n: u8, x: f32, top_y: f32, space: f32) {
    let digits: Vec<u8> = if n == 0 {
        vec![0]
    } else {
        let mut d = Vec::new();
        let mut v = n;
        while v > 0 {
            d.push(v % 10);
            v /= 10;
        }
        d.reverse();
        d
    };
    let mut dx = x;
    for d in digits {
        body.push_str(
            &smufl::time_digit(d, dx, top_y, space)
                .unwrap_or_else(|| glyphs::digit(d, dx, top_y, space)),
        );
        dx += glyphs::DIGIT_WIDTH_U * space;
    }
}

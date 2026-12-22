use super::*;

/// Conservative width for a measure-level text entry. The renderer intentionally avoids host
/// font metrics; the bound is capped so a very long entry remains a host wrapping concern
/// instead of turning a bounded score into an unrenderable canvas.
pub(super) fn measure_text_width_u(text: &str) -> f32 {
    if is_navigation_sign(text) {
        return NAVIGATION_SIGN_WIDTH * 0.78 + 0.7;
    }
    #[cfg(feature = "font-metrics")]
    if let Some(width) = crate::font_metrics::print_text_width(text, 0.78) {
        return width + 0.7;
    }
    (text.chars().count() as f32 * 0.42 + 0.7).min(64.0)
}

/// Return the explicit measure text plus legacy semantic text fields in one renderer-facing
/// sequence. Explicit StyledText entries remain first; equal style/text pairs are not duplicated
/// when an importer retained both representations.
pub(super) fn navigation_display_label(navigation: &str) -> &str {
    match navigation {
        "DaCapo" => "D.C.",
        "DaCapoAlFine" => "D.C. al Fine",
        "DaCapoAlCoda" => "D.C. al Coda",
        "DalSegno" => "D.S.",
        "DalSegnoAlFine" => "D.S. al Fine",
        "DalSegnoAlCoda" => "D.S. al Coda",
        "ToCoda" => "To Coda",
        // The signs print as symbols, carried as their SMuFL code points.
        "Segno" => SEGNO,
        "Coda" => CODA,
        other => other,
    }
}

pub(super) const SEGNO: &str = "\u{E047}";
pub(super) const CODA: &str = "\u{E048}";
/// A sign's advance as a multiple of the measure-text font size.
pub(super) const NAVIGATION_SIGN_WIDTH: f32 = 1.45;

pub(super) fn is_navigation_sign(text: &str) -> bool {
    text == SEGNO || text == CODA
}

/// Draws a segno or coda sign standing on `baseline` from `x`, sized for measure text
/// of font size `size`, with its ink box for print collision review.
pub(super) fn render_navigation_sign(
    body: &mut String,
    text: &str,
    x: f32,
    baseline: f32,
    size: f32,
) {
    let s = 0.55 * size;
    let width = NAVIGATION_SIGN_WIDTH * size;
    let (cx, cy) = (x + width / 2.0, baseline - 2.0 * s);
    let (top, bottom) = (cy - 2.2 * s, cy + 2.2 * s);
    let _ = write!(
        body,
        r#"<g class="acorde-navigation-sign" data-sign="{}" data-print-left="{}" data-print-right="{}" data-print-top="{}" data-print-bottom="{}">"#,
        if text == SEGNO { "segno" } else { "coda" },
        f(x),
        f(x + width),
        f(top),
        f(bottom)
    );
    let p = |dx: f32, dy: f32| format!("{},{}", f(cx + dx * s), f(cy + dy * s));
    if text == SEGNO {
        let _ = write!(
            body,
            r#"<path d="M {} C {} {} {} C {} {} {} C {} {} {}" fill="none" stroke="black" stroke-width="{}" stroke-linecap="round"/><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/><circle cx="{}" cy="{}" r="{}"/><circle cx="{}" cy="{}" r="{}"/>"#,
            p(0.85, -1.25),
            p(0.5, -2.0),
            p(-1.0, -1.8),
            p(-0.8, -0.8),
            p(-0.6, 0.0),
            p(0.8, 0.0),
            p(0.8, 0.9),
            p(0.85, 1.85),
            p(-0.6, 2.0),
            p(-0.85, 1.25),
            f(0.32 * s),
            f(cx - 1.2 * s),
            f(cy + 2.0 * s),
            f(cx + 1.2 * s),
            f(cy - 2.0 * s),
            f(0.16 * s),
            f(cx - 1.05 * s),
            f(cy + 0.45 * s),
            f(0.24 * s),
            f(cx + 1.05 * s),
            f(cy - 0.45 * s),
            f(0.24 * s),
        );
    } else {
        let _ = write!(
            body,
            r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" fill="none" stroke="black" stroke-width="{}"/><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
            f(cx),
            f(cy),
            f(0.95 * s),
            f(1.3 * s),
            f(0.3 * s),
            f(cx),
            f(cy - 2.2 * s),
            f(cx),
            f(cy + 2.2 * s),
            f(0.16 * s),
            f(cx - 1.3 * s),
            f(cy),
            f(cx + 1.3 * s),
            f(cy),
            f(0.16 * s),
        );
    }
    body.push_str("</g>");
}

pub(super) fn navigation_text_key(text: &str) -> String {
    let normalized: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '.')
        .flat_map(char::to_lowercase)
        .collect();
    match normalized.as_str() {
        "dacapo" => "dc".into(),
        "dacapoalfine" => "dcalfine".into(),
        "dacapoalcoda" => "dcalcoda".into(),
        "dalsegno" => "ds".into(),
        "dalsegnoalfine" => "dsalfine".into(),
        "dalsegnoalcoda" => "dsalcoda".into(),
        _ => normalized,
    }
}

pub(super) fn default_expression_below(
    score: &Score,
    part: usize,
    staff: usize,
    measure: &Measure,
) -> bool {
    measured_print_active()
        && staff + 1 < score.parts[part].staves.len()
        && !measure
            .voices
            .iter()
            .flatten()
            .any(|n| n.lyric.is_some() || !n.additional_lyrics.is_empty())
}

/// A measure text's authored vertical offset in tenths, downward positive as drawn.
/// Measured print reflows the staves, so an unplaced word's upward `relative-y` nudge
/// is only a hint of the side (see [`measure_text_below`]), not a distance: applied as a
/// downward shift it pushed Grieg's "Allegro moderato" (op. 12 no. 2), nudged up
/// over its staff, under the bass staff.
///
/// A downward nudge of more than eight spaces places the text on the source's page, not
/// by its staff: the PDMX Verdi "Coro di Zingari" (v106 print holdout) moved a choir's name
/// seventy spaces down from the last bar to the page foot, and measured print set a
/// last system taller than the page.
pub(super) fn measure_text_offset_y_tenths(styled: &StyledText) -> f64 {
    let nudge = styled.relative_y.unwrap_or(0.0);
    styled.offset_y.unwrap_or(0.0)
        + if nudged_up_without_placement(styled)
            || (measured_print_active() && nudge < -MEASURED_TEXT_NUDGE_LIMIT_TENTHS)
        {
            0.0
        } else {
            nudge
        }
}

/// The largest downward `relative-y` nudge measured print keeps for a measure text.
pub(super) const MEASURED_TEXT_NUDGE_LIMIT_TENTHS: f64 = 80.0;

/// An unplaced word with no default position that the source engraver moved up:
/// measured print sets it above its staff, ignoring the nudge's distance.
pub(super) fn nudged_up_without_placement(styled: &StyledText) -> bool {
    measured_print_active()
        && styled.placement.is_none()
        && styled.offset_y.is_none()
        && styled.relative_y.is_some_and(|y| y > 0.0)
}

pub(super) fn measure_text_below(styled: &StyledText, expression_below: bool) -> bool {
    matches!(styled.style, TextStyle::FiguredBass | TextStyle::Lyrics)
        || styled
            .placement
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case("below"))
        || (expression_below
            && styled.style == TextStyle::Expression
            && styled.placement.is_none()
            && !nudged_up_without_placement(styled))
}

pub(crate) fn measure_text_entries(measure: &Measure) -> Vec<StyledText> {
    // Later metronome marks of a bar print in one line after its first mark.
    let mut entries = measure
        .texts
        .iter()
        .filter(|text| text.metronome.is_none() || measure.metronome_mark.is_none())
        .cloned()
        .collect::<Vec<_>>();
    let legacy = [
        (TextStyle::Generic, measure.tempo_text.as_deref()),
        (TextStyle::RehearsalMark, measure.rehearsal.as_deref()),
        (TextStyle::Expression, measure.expression_text.as_deref()),
        (
            TextStyle::Generic,
            measure.navigation.as_deref().map(navigation_display_label),
        ),
    ];
    for (style, text) in legacy {
        let Some(text) = text else {
            continue;
        };
        if entries
            .iter()
            .any(|entry| entry.style == style && entry.text == text)
            || (measure
                .navigation
                .as_deref()
                .is_some_and(|nav| navigation_display_label(nav) == text)
                && entries.iter().any(|entry| {
                    matches!(entry.style, TextStyle::Generic | TextStyle::Expression)
                        && navigation_text_key(&entry.text) == navigation_text_key(text)
                }))
        {
            continue;
        }
        entries.push(StyledText::new(style, text.to_owned()));
    }
    if measure.figured_bass_groups.is_empty() {
        if let Some(text) = figured_bass_display_text(measure)
            && !entries
                .iter()
                .any(|entry| entry.style == TextStyle::FiguredBass && entry.text == text)
        {
            entries.push({
                let mut value = StyledText::new(TextStyle::FiguredBass, text);
                value.placement = Some("below".to_owned());
                value
            });
        }
    } else {
        // Imported figures can have a styled text carrying source offsets, while
        // callers creating or editing groups need not maintain a parallel text.
        // Match each existing text once so equal simultaneous groups remain distinct.
        let mut used = vec![false; entries.len()];
        for group in &measure.figured_bass_groups {
            let Some(text) = figured_bass_figures_display_text(&group.figures) else {
                continue;
            };
            if let Some(index) = entries.iter().enumerate().find_map(|(index, entry)| {
                (!used[index]
                    && entry.style == TextStyle::FiguredBass
                    && entry.text == text
                    && (entry.position_beats.unwrap_or(0.0) - group.position_beats).abs() < 1e-7)
                    .then_some(index)
            }) {
                used[index] = true;
            } else {
                entries.push({
                    let mut value = StyledText::new(TextStyle::FiguredBass, text);
                    value.position_beats = Some(group.position_beats);
                    value.placement = Some("below".to_owned());
                    value
                });
                used.push(true);
            }
        }
    }
    // A figured-bass group's figures stand in one column, read top to bottom. Give each
    // figure its own entry at the group's position so the lane stacks them instead of
    // printing "4 2" as a row of separate figures.
    let mut index = 0;
    while index < entries.len() {
        if entries[index].style == TextStyle::FiguredBass {
            let figures: Vec<String> = entries[index]
                .text
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            if figures.len() > 1 {
                let template = entries[index].clone();
                for (offset, figure) in figures.into_iter().enumerate() {
                    if offset == 0 {
                        entries[index].text = figure;
                    } else {
                        let mut value = template.clone();
                        value.text = figure;
                        entries.insert(index + offset, value);
                    }
                }
            }
        }
        index += 1;
    }
    entries.extend(pedal_sign_entries(measure));
    entries
}

/// The drawn pedal signs of a bar, as words below (or above) its staff.
pub(super) fn pedal_sign_entries(measure: &Measure) -> Vec<StyledText> {
    let mut entries = Vec::new();
    let pedals: Vec<_> = measure
        .timed_pedals
        .iter()
        .filter(|pedal| !pedal.hide_sign)
        .collect();
    for (index, pedal) in pedals.iter().enumerate() {
        // A release and the next press on one beat (a pedal change) read as one
        // sign, "* Ped.", on one line: as separate words the lane stacked them
        // (Fauré's "Green", Holmès's "Sérénade d'hiver", v87 and v90).
        let changes = |a: &&acorde_core::TimedPedalDirection,
                       b: &&acorde_core::TimedPedalDirection| {
            !a.down
                && b.down
                && (a.position_beats - b.position_beats).abs() < 1e-9
                && a.placement == b.placement
        };
        if index > 0 && changes(&pedals[index - 1], pedal) {
            continue;
        }
        let change = pedals
            .get(index + 1)
            .is_some_and(|next| changes(pedal, next));
        entries.push({
            let mut value = StyledText::new(
                TextStyle::Technique,
                if change {
                    "* Ped."
                } else if pedal.down {
                    "Ped."
                } else {
                    "*"
                }
                .to_owned(),
            );
            value.position_beats = Some(pedal.position_beats);
            value.placement = pedal.placement.clone().or_else(|| Some("below".to_owned()));
            value
        });
    }
    entries
}

pub(super) fn figured_bass_modifier_display(value: &str) -> &str {
    acorde_core::FiguredBassFigure::modifier_display(value)
}

pub(super) fn figured_bass_display_text(measure: &Measure) -> Option<String> {
    figured_bass_figures_display_text(&measure.figured_bass)
}

pub(super) fn figured_bass_figures_display_text(
    figures: &[acorde_core::FiguredBassFigure],
) -> Option<String> {
    if figures.is_empty() {
        return None;
    }
    let text = figures
        .iter()
        .map(|figure| {
            let alter = match figure.alter.as_deref() {
                Some("1") => "#",
                Some("-1") => "b",
                Some("0") => "♮",
                Some(other) => other,
                None => "",
            };
            format!(
                "{}{}{}{}",
                figured_bass_modifier_display(figure.prefix.as_deref().unwrap_or("")),
                alter,
                figure.number,
                figured_bass_modifier_display(figure.suffix.as_deref().unwrap_or(""))
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then_some(text)
}

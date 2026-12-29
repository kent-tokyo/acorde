use super::*;

/// Keyboard names in the languages our licensed corpora use, plus a MuseScore-style
/// instrument id when import kept one.
// ponytail: fixed name list; extend it when a corpus shows another localized name.
pub(super) fn is_piano_part(part: &acorde_core::Part) -> bool {
    const NAMES: &[&str] = &[
        "piano",
        "harpsichord",
        "pianoforte",
        "fortepiano",
        "klavier",
        "clavier",
        "πιάνο",
        "фортепиано",
        "пианино",
        "ピアノ",
        "钢琴",
        "鋼琴",
        "피아노",
    ];
    let name = part.name.trim().to_lowercase();
    NAMES.contains(&name.as_str())
        || part.instrument.as_ref().is_some_and(|instrument| {
            let id = instrument.id.to_lowercase();
            id.ends_with("piano") || id == "harpsichord" || id.ends_with(".harpsichord")
        })
}

/// Draw part and intra-part staff connectors at the system edge.
pub(super) fn implicit_piano_brace(part: &acorde_core::Part) -> bool {
    part.staff_groups.is_empty()
        && is_piano_part(part)
        && part.staves.len() == 2
        && part.staves.iter().all(|staff| {
            staff.presentation.visible
                && staff.presentation.kind == acorde_core::StaffKind::Standard
        })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_part_groups(
    body: &mut String,
    score: &Score,
    staff_refs: &[(usize, usize)],
    staff_y: &[f32],
    staff_heights_u: &[f32],
    visible: &[bool],
    row_idx: usize,
    left_margin_u: f32,
    space: f32,
) {
    // A condensed system drops empty staves; a connector joins only the staves it keeps,
    // and a group with none of them kept draws nothing.
    let shown = |i: usize| visible.get(i).copied().unwrap_or(true);
    for group in &score.part_groups {
        if group.symbol == acorde_core::PartGroupSymbol::None {
            continue;
        }
        let indices: Vec<usize> = staff_refs
            .iter()
            .enumerate()
            .filter_map(|(i, &(part, _))| {
                (part >= group.first_part && part <= group.last_part && shown(i)).then_some(i)
            })
            .collect();
        let (Some(&first), Some(&last)) = (indices.first(), indices.last()) else {
            continue;
        };
        let top = staff_y[first];
        let bottom = staff_y[last] + staff_heights_u[last] * space;
        let x = (left_margin_u - 0.35) * space;
        write_group_connector(body, group.symbol.clone(), "part", x, top, bottom, space);
        // Print labels every part at the paper's text size; repeating the first part's
        // abbreviation here at 0.7 space would print it below the text floor.
        if row_idx == 0 && !measured_print_active() {
            let label = score
                .parts
                .get(group.first_part)
                .filter(|p| !p.short_name_hidden)
                .map(|p| p.short_name.as_str())
                .unwrap_or("");
            if !label.is_empty() {
                let _ = write!(
                    body,
                    r#"<text class="acorde-part-label" x="{}" y="{}" text-anchor="end" font-family="serif" font-size="{}">{}</text>"#,
                    f(x - 0.25 * space),
                    f(top + 1.0 * space),
                    f(0.7 * space),
                    escape_xml(label)
                );
            }
        }
    }
    for (part_index, part) in score.parts.iter().enumerate() {
        let inferred = implicit_piano_brace(part);
        let groups = part
            .staff_groups
            .iter()
            .map(|group| (group.first_staff, group.last_staff, group.symbol.clone()))
            .chain(inferred.then_some((0, 1, acorde_core::PartGroupSymbol::Brace)));
        for (first_staff, last_staff, symbol) in groups {
            if symbol == acorde_core::PartGroupSymbol::None {
                continue;
            }
            let first = staff_refs
                .iter()
                .position(|&(pi, si)| pi == part_index && si == first_staff);
            let last = staff_refs
                .iter()
                .position(|&(pi, si)| pi == part_index && si == last_staff);
            let (Some(first), Some(last)) = (first, last) else {
                continue;
            };
            if first > last {
                continue;
            }
            let kept: Vec<usize> = (first..=last).filter(|&i| shown(i)).collect();
            let (Some(&first), Some(&last)) = (kept.first(), kept.last()) else {
                continue;
            };
            // A brace or bracket over one kept staff of a staff group would join nothing.
            if first == last && first_staff != last_staff {
                continue;
            }
            let top = staff_y[first];
            let bottom = staff_y[last] + staff_heights_u[last] * space;
            let x = (left_margin_u - 0.35) * space;
            write_group_connector(body, symbol, "staff", x, top, bottom, space);
        }
    }
}

pub(super) fn write_group_connector(
    body: &mut String,
    symbol: acorde_core::PartGroupSymbol,
    kind: &str,
    x: f32,
    top: f32,
    bottom: f32,
    space: f32,
) {
    let class = match symbol {
        acorde_core::PartGroupSymbol::None => return,
        acorde_core::PartGroupSymbol::Bracket => "bracket",
        acorde_core::PartGroupSymbol::Square => "square",
        acorde_core::PartGroupSymbol::Brace => "brace",
        acorde_core::PartGroupSymbol::Line => "line",
        _ => "none",
    };
    let middle = (top + bottom) / 2.0;
    let tip = x - 1.6 * space;
    let path = match symbol {
        acorde_core::PartGroupSymbol::Brace => format!(
            "M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{}",
            f(x),
            f(top),
            f(x - 1.6 * space),
            f(top + 1.0 * space),
            f(x - 1.6 * space),
            f(middle - 1.0 * space),
            f(tip),
            f(middle),
            f(x - 1.6 * space),
            f(middle + 1.0 * space),
            f(x - 1.6 * space),
            f(bottom - 1.0 * space),
            f(x),
            f(bottom),
            // Back up the inner side: the brace swells between its tips and its point.
            f(x - 1.1 * space),
            f(bottom - 1.0 * space),
            f(x - 1.4 * space),
            f(middle + 1.0 * space),
            f(tip),
            f(middle),
            f(x - 1.4 * space),
            f(middle - 1.0 * space),
            f(x - 1.1 * space),
            f(top + 1.0 * space),
            f(x),
            f(top)
        ),
        acorde_core::PartGroupSymbol::Bracket => format!(
            "M {},{} Q {},{} {},{} L {},{} Q {},{} {},{}",
            f(x + 0.3 * space),
            f(top - 0.2 * space),
            f(x),
            f(top - 0.2 * space),
            f(x),
            f(top + 0.3 * space),
            f(x),
            f(bottom - 0.3 * space),
            f(x),
            f(bottom + 0.2 * space),
            f(x + 0.3 * space),
            f(bottom + 0.2 * space)
        ),
        acorde_core::PartGroupSymbol::Square => format!(
            "M {},{} L {},{} L {},{} L {},{}",
            f(x + 0.3 * space),
            f(top),
            f(x),
            f(top),
            f(x),
            f(bottom),
            f(x + 0.3 * space),
            f(bottom)
        ),
        _ => format!("M {},{} L {},{}", f(x), f(top), f(x), f(bottom)),
    };
    let _ = write!(
        body,
        r#"<path class="acorde-{}-{}" d="{}" fill="{}" stroke="black" stroke-width="{}"/>"#,
        kind,
        class,
        path,
        if class == "brace" { "black" } else { "none" },
        f(match symbol {
            acorde_core::PartGroupSymbol::None => return,
            acorde_core::PartGroupSymbol::Bracket => 0.16 * space,
            acorde_core::PartGroupSymbol::Square => 0.16 * space,
            acorde_core::PartGroupSymbol::Brace => 0.15 * space,
            acorde_core::PartGroupSymbol::Line => 0.1 * space,
            _ => 0.1 * space,
        })
    );
}

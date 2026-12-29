//! Grouping staves into systems and finding barlines.

use super::image::Binary;
use super::staff::Trace;

/// Longest run of ink in column `x` between rows `from` and `to`, bridging
/// one-pixel breaks, as a fraction of that span.
fn coverage(binary: &Binary, x: usize, from: f32, to: f32) -> f32 {
    let (from, to) = (from.max(0.0) as usize, to.max(0.0) as usize);
    if to <= from {
        return 0.0;
    }
    let filled = (from..=to)
        .filter(|&y| binary.get(x, y) || (x > 0 && binary.get(x - 1, y)) || binary.get(x + 1, y))
        .count();
    filled as f32 / (to - from + 1) as f32
}

/// Indices of staves that belong together: a vertical line joins them at the
/// left edge.
pub(crate) fn group(binary: &Binary, staves: &[Trace]) -> Vec<Vec<usize>> {
    let mut systems: Vec<Vec<usize>> = Vec::new();
    for index in 0..staves.len() {
        let joined = systems
            .last()
            .and_then(|system| system.last())
            .is_some_and(|&previous| joined(binary, &staves[previous], &staves[index]));
        match systems.last_mut() {
            Some(system) if joined => system.push(index),
            _ => systems.push(vec![index]),
        }
    }
    systems
}

fn joined(binary: &Binary, upper: &Trace, lower: &Trace) -> bool {
    let left = upper.left.min(lower.left);
    let right = upper.left.max(lower.left) + (upper.pitch * 2.0) as usize;
    if upper.left.abs_diff(lower.left) > (upper.pitch * 4.0) as usize {
        return false;
    }
    let reach = (upper.pitch * 1.5) as usize;
    (left.saturating_sub(reach)..right.min(binary.width)).any(|x| {
        let from = upper.top(x as f32) + 4.0 * upper.pitch;
        let to = lower.top(x as f32);
        coverage(binary, x, from, to) >= 0.93
    })
}

/// Barline centres for one system, left to right.
pub(crate) fn barlines(binary: &Binary, staves: &[Trace], system: &[usize]) -> Vec<usize> {
    let traces: Vec<&Trace> = system.iter().map(|&i| &staves[i]).collect();
    let Some(first) = traces.first() else {
        return Vec::new();
    };
    let pitch = first.pitch;
    let left = traces.iter().map(|t| t.left).min().unwrap_or(0);
    let right = traces.iter().map(|t| t.right).max().unwrap_or(0);
    let columns: Vec<usize> = (left..=right.min(binary.width.saturating_sub(1)))
        .filter(|&x| {
            // Allow residual slant: each staff may hit within a few pixels.
            traces.iter().all(|trace| {
                let top = trace.top(x as f32);
                (x.saturating_sub(2)..=x + 2)
                    .any(|c| coverage(binary, c, top, top + 4.0 * trace.pitch) >= 0.9)
            })
        })
        .collect();
    let mut bars = Vec::new();
    let mut start = 0;
    while start < columns.len() {
        let mut end = start + 1;
        while end < columns.len() && columns[end] - columns[end - 1] <= 2 {
            end += 1;
        }
        let (from, to) = (columns[start], columns[end - 1]);
        start = end;
        if (to - from) as f32 > pitch * 2.5 {
            continue;
        }
        let centre = (from + to) / 2;
        // A line running unbroken through the gaps of a system is a barline,
        // even with a paper crease or other dark ink beside it.
        let joined_through = traces.len() > 1
            && traces.windows(2).all(|pair| {
                let top = pair[0].top(centre as f32) + 4.0 * pair[0].pitch;
                let bottom = pair[1].top(centre as f32);
                (from..=to).any(|x| coverage(binary, x, top, bottom) >= 0.98)
            });
        // Barlines stop at the outer staff lines; stems usually do not.
        if !joined_through && overshoots(binary, &traces, from, to) {
            continue;
        }
        // A barline cannot be a stem on every staff of a system at once.
        if !joined_through
            && traces
                .iter()
                .all(|trace| has_notehead(binary, trace, from, to))
        {
            continue;
        }
        bars.push(centre);
    }
    // Double and repeat barlines count once.
    let mut merged: Vec<usize> = Vec::new();
    for bar in bars {
        match merged.last_mut() {
            Some(last) if ((bar - *last) as f32) < pitch * 1.6 => *last = bar,
            _ => merged.push(bar),
        }
    }
    merged
}

fn overshoots(binary: &Binary, traces: &[&Trace], from: usize, to: usize) -> bool {
    let centre = (from + to) / 2;
    let (Some(first), Some(last)) = (traces.first(), traces.last()) else {
        return false;
    };
    let top = first.top(centre as f32);
    let bottom = last.top(centre as f32) + 4.0 * last.pitch;
    coverage(
        binary,
        centre,
        top - first.pitch * 1.6,
        top - first.pitch * 0.35,
    ) >= 0.95
        || coverage(
            binary,
            centre,
            bottom + last.pitch * 0.35,
            bottom + last.pitch * 1.6,
        ) >= 0.95
}

/// A stem is a full-height vertical line with a filled head touching it; a
/// barline has only staff lines and separate symbols beside it.
fn has_notehead(binary: &Binary, trace: &Trace, from: usize, to: usize) -> bool {
    let pitch = trace.pitch;
    let reach = (pitch * 0.9) as usize;
    let top = trace.top(from as f32) - pitch * 1.5;
    let bottom = trace.top(from as f32) + pitch * 5.5;
    let sides = [
        from.saturating_sub(reach + 1)..from.saturating_sub(1),
        (to + 2)..(to + reach + 2),
    ];
    sides.into_iter().any(|side| {
        let width = side.len();
        if width == 0 {
            return false;
        }
        let touch = if side.start > to {
            side.start
        } else {
            side.end.saturating_sub(1)
        };
        let mut solid_rows = 0;
        let mut y = top.max(0.0) as usize;
        while y <= bottom as usize && y < binary.height {
            let filled = side.clone().filter(|&x| binary.get(x, y)).count();
            if filled * 10 >= width * 8 && binary.get(touch, y) {
                solid_rows += 1;
                if solid_rows as f32 > pitch * 0.55 {
                    return true;
                }
            } else {
                solid_rows = 0;
            }
            y += 1;
        }
        false
    })
}

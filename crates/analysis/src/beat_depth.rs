//! music21's metrical beat depth (`analysis.metrical.labelBeatDepth`): how
//! many levels of a time signature's nested beat hierarchy start at an
//! offset in the bar.

/// A meter part `n/d`.
type Part = (u32, u32);

/// music21 `subdividePartitionsEqual(None)`: two for 1, 2, 4 …, three for
/// 3, a third of a multiple of three, otherwise the numerator.
fn nested_divisions(numerator: u32) -> u32 {
    match numerator {
        1 | 2 | 4 | 8 | 16 | 32 | 64 => 2,
        3 => 3,
        6 | 9 | 12 | 15 | 18 | 21 | 24 | 27 => numerator / 3,
        n => n,
    }
}

fn subdivide((numerator, denominator): Part, count: u32) -> Vec<Part> {
    let part = if numerator % count == 0 {
        (numerator / count, denominator)
    } else {
        (numerator, denominator * count)
    };
    vec![part; count as usize]
}

/// The levels music21's `subdivideNestedHierarchy(depth=3)` builds: the
/// bar, its first division, then two nested divisions with denominators
/// evened out. `None` when a part would be shorter than 1/128.
fn levels(numerator: u32, denominator: u32) -> Option<Vec<Vec<Part>>> {
    let first = match numerator {
        1 | 2 | 4 | 8 | 16 | 32 => 2,
        3 => 3,
        n => n,
    };
    let mut post = subdivide((numerator, denominator), first);
    let mut levels = vec![vec![(numerator, denominator)], post.clone()];
    for _ in 0..2 {
        post = post
            .iter()
            .flat_map(|&part| subdivide(part, nested_divisions(part.0)))
            .collect();
        loop {
            let smallest = post.iter().map(|p| p.1).min()?;
            if post.iter().all(|p| p.1 == smallest) {
                break;
            }
            post = post
                .iter()
                .flat_map(|&part| {
                    if part.1 == smallest {
                        subdivide(part, nested_divisions(part.0))
                    } else {
                        vec![part]
                    }
                })
                .collect();
        }
        levels.push(post.clone());
    }
    if levels.iter().flatten().any(|p| p.1 > 128) {
        return None;
    }
    Some(levels)
}

/// Start offsets (in quarter notes) of the parts of a level.
fn starts(level: &[Part]) -> Vec<f64> {
    let mut position = 0.0;
    level
        .iter()
        .map(|&(n, d)| {
            let start = position;
            position += 4.0 * f64::from(n) / f64::from(d);
            start
        })
        .collect()
}

/// music21 10.5.2's beat depth of `offset` (quarter notes from the bar
/// start) in an `n/d` bar, as `labelBeatDepth` counts it: a copy of the
/// time signature subdivided with `subdivideNestedHierarchy(depth=3)`, then
/// `getBeatDepth(offset)`, which moves the offset back to the start of its
/// smallest part and counts the levels that have a part starting there.
///
/// `None` where music21 raises: an offset outside the bar, or a meter whose
/// parts would get shorter than 1/128 (`1/32`).
pub fn beat_depth(numerator: u32, denominator: u32, offset: f64) -> Option<u8> {
    const EPSILON: f64 = 1e-9;
    if numerator == 0 || denominator == 0 {
        return None;
    }
    let levels = levels(numerator, denominator)?;
    let bar = 4.0 * f64::from(numerator) / f64::from(denominator);
    if offset < 0.0 || offset >= bar - EPSILON {
        return None;
    }
    let smallest = starts(levels.last().expect("four levels"));
    let start = *smallest
        .iter()
        .rev()
        .find(|&&s| s <= offset + EPSILON)
        .expect("the bar starts at zero");
    let depth = levels
        .iter()
        .filter(|level| starts(level).iter().any(|&s| (s - start).abs() < EPSILON))
        .count();
    Some(depth as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// music21's `labelBeatDepth` docstring for 4/4 in eighths.
    #[test]
    fn four_four_in_eighths() {
        let depths: Vec<u8> = (0..8)
            .map(|i| beat_depth(4, 4, f64::from(i) * 0.5).unwrap())
            .collect();
        assert_eq!(depths, [4, 1, 2, 1, 3, 1, 2, 1]);
        assert_eq!(beat_depth(1, 32, 0.0), None);
        assert_eq!(beat_depth(3, 4, 3.0), None);
    }
}

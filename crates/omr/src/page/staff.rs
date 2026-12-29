//! Five-line staff tracking. Lines are followed strip by strip, so residual
//! skew and page curl are tolerated.

use super::geometry::LineMetrics;
use super::image::Binary;

/// A tracked staff. `points` holds `(x, top line y)` in increasing `x`.
#[derive(Debug, Clone)]
pub(crate) struct Trace {
    pub points: Vec<(f32, f32)>,
    /// Distance between neighbouring line centres.
    pub pitch: f32,
    pub left: usize,
    pub right: usize,
}

impl Trace {
    /// Top line position at `x`, held constant beyond the traced ends.
    pub fn top(&self, x: f32) -> f32 {
        let after = self.points.partition_point(|&(px, _)| px < x);
        match (after.checked_sub(1), self.points.get(after)) {
            (Some(before), Some(&(x1, y1))) => {
                let (x0, y0) = self.points[before];
                y0 + (y1 - y0) * (x - x0) / (x1 - x0).max(1.0)
            }
            (Some(before), None) => self.points[before].1,
            (None, Some(&(_, y))) => y,
            (None, None) => 0.0,
        }
    }

    pub fn middle(&self) -> f32 {
        self.points.iter().map(|&(_, y)| y).sum::<f32>() / self.points.len() as f32
            + 2.0 * self.pitch
    }
}

#[derive(Debug, Clone, Copy)]
struct Candidate {
    y: f32,
    pitch: f32,
}

/// Row strength of horizontal ink within a vertical strip.
fn profile(binary: &Binary, x0: usize, x1: usize) -> Vec<f32> {
    let width = (x1 - x0) as f32;
    let mut rows = vec![0.0; binary.height];
    for (y, row) in rows.iter_mut().enumerate() {
        let count = (x0..x1).filter(|&x| binary.get(x, y)).count();
        *row = count as f32 / width;
    }
    rows
}

/// Centres of thin, strong rows.
fn line_peaks(rows: &[f32], metrics: LineMetrics) -> Vec<(f32, f32)> {
    let limit = (metrics.thickness * 2.5 + 2.0) as usize;
    let mut peaks = Vec::new();
    let mut y = 0;
    while y < rows.len() {
        if rows[y] < 0.55 {
            y += 1;
            continue;
        }
        let start = y;
        let mut weight = 0.0;
        let mut sum = 0.0;
        while y < rows.len() && rows[y] >= 0.55 {
            weight += rows[y];
            sum += rows[y] * y as f32;
            y += 1;
        }
        if y - start <= limit {
            peaks.push((sum / weight, weight / (y - start) as f32));
        }
    }
    peaks
}

/// Groups of five evenly spaced peaks near the expected pitch. Where a stray
/// line next to a staff allows several groups, the strongest one wins.
fn staves_in(peaks: &[(f32, f32)], metrics: LineMetrics) -> Vec<Candidate> {
    let expected = metrics.pitch();
    let tolerance = expected * 0.22 + 1.0;
    let mut chains: Vec<(f32, Candidate, f32)> = Vec::new();
    for (index, &(first, strength)) in peaks.iter().enumerate() {
        let mut lines = vec![first];
        let mut total = strength;
        let mut cursor = index;
        while lines.len() < 5 {
            let last = *lines.last().unwrap_or(&first);
            let pitch = if lines.len() > 1 {
                (last - first) / (lines.len() - 1) as f32
            } else {
                expected
            };
            let target = last + pitch;
            let next = peaks
                .iter()
                .enumerate()
                .skip(cursor + 1)
                .filter(|(_, (p, _))| (p - target).abs() <= tolerance)
                .min_by(|a, b| (a.1.0 - target).abs().total_cmp(&(b.1.0 - target).abs()));
            match next {
                Some((position, &(value, weight))) => {
                    lines.push(value);
                    total += weight;
                    cursor = position;
                }
                None => break,
            }
        }
        if lines.len() == 5 {
            let pitch = (lines[4] - lines[0]) / 4.0;
            if (pitch - expected).abs() <= expected * 0.2 {
                chains.push((total, Candidate { y: lines[0], pitch }, lines[4]));
            }
        }
    }
    chains.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut taken: Vec<(f32, f32)> = Vec::new();
    let mut found = Vec::new();
    for (_, candidate, bottom) in chains {
        if taken
            .iter()
            .all(|&(top, end)| bottom < top || candidate.y > end)
        {
            taken.push((candidate.y, bottom));
            found.push(candidate);
        }
    }
    found.sort_by(|a, b| a.y.total_cmp(&b.y));
    found
}

pub(crate) fn detect(binary: &Binary, metrics: LineMetrics) -> Vec<Trace> {
    let expected = metrics.pitch();
    let strip = ((expected * 6.0) as usize).clamp(24, binary.width.max(24));
    let step = strip / 2;
    struct Open {
        points: Vec<(f32, f32)>,
        pitches: f32,
        missed: usize,
    }
    let mut open: Vec<Open> = Vec::new();
    let mut x0 = 0;
    while x0 < binary.width {
        let x1 = (x0 + strip).min(binary.width);
        if x1 - x0 < step {
            break;
        }
        let candidates = staves_in(&line_peaks(&profile(binary, x0, x1), metrics), metrics);
        let centre = (x0 + x1) as f32 / 2.0;
        let mut taken = vec![false; open.len()];
        let mut fresh = Vec::new();
        for candidate in candidates {
            let best = open
                .iter()
                .enumerate()
                .filter(|(i, track)| !taken[*i] && track.missed <= 6)
                .map(|(i, track)| {
                    let last = track.points[track.points.len() - 1].1;
                    (i, (last - candidate.y).abs(), track.missed)
                })
                .filter(|&(_, distance, missed)| {
                    distance <= expected * (0.6 + 0.15 * missed as f32)
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            match best {
                Some((i, _, _)) => {
                    taken[i] = true;
                    open[i].points.push((centre, candidate.y));
                    open[i].pitches += candidate.pitch;
                    open[i].missed = 0;
                }
                None => fresh.push(Open {
                    points: vec![(centre, candidate.y)],
                    pitches: candidate.pitch,
                    missed: 0,
                }),
            }
        }
        for (i, track) in open.iter_mut().enumerate() {
            if !taken[i] {
                track.missed += 1;
            }
        }
        open.extend(fresh);
        x0 += step;
    }
    let mut traces: Vec<Trace> = open
        .into_iter()
        .filter(|track| track.points.len() >= 3)
        .map(|track| {
            let pitch = track.pitches / track.points.len() as f32;
            let mut trace = Trace {
                left: (track.points[0].0 - strip as f32 / 2.0).max(0.0) as usize,
                right: (track.points[track.points.len() - 1].0 + strip as f32 / 2.0)
                    .min(binary.width as f32 - 1.0) as usize,
                points: track.points,
                pitch,
            };
            extend(binary, &mut trace);
            trace
        })
        .filter(|trace| trace.right - trace.left >= (expected * 12.0) as usize)
        .collect();
    traces.sort_by(|a, b| a.middle().total_cmp(&b.middle()));
    drop_duplicates(&mut traces);
    traces
}

/// Fraction of the five lines present in column `x`.
fn support(binary: &Binary, trace: &Trace, x: usize) -> usize {
    let top = trace.top(x as f32);
    let reach = (trace.pitch * 0.2).max(1.0) as isize;
    (0..5)
        .filter(|&line| {
            let y = (top + line as f32 * trace.pitch).round() as isize;
            (-reach..=reach).any(|d| y + d >= 0 && binary.get(x, (y + d) as usize))
        })
        .count()
}

/// Grow the ends while at least four lines continue.
fn extend(binary: &Binary, trace: &mut Trace) {
    let gap = (trace.pitch * 1.5) as usize;
    let mut left = trace.left;
    let mut missed = 0;
    while left > 0 && missed <= gap {
        left -= 1;
        missed = if support(binary, trace, left) >= 4 {
            0
        } else {
            missed + 1
        };
    }
    trace.left = (left + missed).min(trace.left);
    let mut right = trace.right;
    missed = 0;
    while right + 1 < binary.width && missed <= gap {
        right += 1;
        missed = if support(binary, trace, right) >= 4 {
            0
        } else {
            missed + 1
        };
    }
    trace.right = right.saturating_sub(missed).max(trace.right);
    while trace.left < trace.right && support(binary, trace, trace.left) < 4 {
        trace.left += 1;
    }
    while trace.right > trace.left && support(binary, trace, trace.right) < 4 {
        trace.right -= 1;
    }
}

/// Keep the longest of tracks that describe the same lines.
fn drop_duplicates(traces: &mut Vec<Trace>) {
    let mut kept: Vec<Trace> = Vec::new();
    for trace in traces.drain(..) {
        let overlapping = kept.iter().position(|other| {
            let lo = trace.left.max(other.left);
            let hi = trace.right.min(other.right);
            let x = ((lo + hi) / 2) as f32;
            lo < hi && (trace.top(x) - other.top(x)).abs() < trace.pitch * 3.0
        });
        match overlapping {
            Some(i) => {
                if trace.right - trace.left > kept[i].right - kept[i].left {
                    kept[i] = trace;
                }
            }
            None => kept.push(trace),
        }
    }
    *traces = kept;
}

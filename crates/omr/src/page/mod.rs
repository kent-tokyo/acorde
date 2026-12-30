//! Page layout analysis for real scans: skew, staves, systems and barlines.

mod assemble;
mod detect;
mod geometry;
mod image;
mod net;
mod staff;
mod systems;

use crate::Error;
use acorde_core::Score;
use serde::{Deserialize, Serialize};

/// One staff on a page, in the coordinates of the deskewed image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageStaff {
    /// Top line height at the left end.
    pub top_left: f32,
    /// Top line height at the right end.
    pub top_right: f32,
    /// Distance between neighbouring line centres.
    pub line_spacing: f32,
    pub left: u32,
    pub right: u32,
}

/// Staves played together, with their barlines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageSystem {
    pub staves: Vec<PageStaff>,
    /// Barline positions, left to right. A line at the left edge is included
    /// when the page has one.
    pub barlines: Vec<u32>,
}

impl PageSystem {
    /// Column ranges of the measures. The first includes the clef and signatures.
    fn intervals(&self) -> Vec<(f32, f32)> {
        let Some(staff) = self.staves.first() else {
            return Vec::new();
        };
        let margin = staff.left as f32 + staff.line_spacing * 3.0;
        let mut from = staff.left as f32 - staff.line_spacing;
        let mut found = Vec::new();
        for &bar in self.barlines.iter().filter(|&&x| x as f32 > margin) {
            found.push((from, bar as f32));
            from = bar as f32;
        }
        let end = staff.right as f32;
        if end - from > staff.line_spacing * 2.0 {
            found.push((from, end + staff.line_spacing));
        }
        found
    }

    /// Measures between barlines, not counting the line that opens the system.
    pub fn measure_count(&self) -> usize {
        let Some(staff) = self.staves.first() else {
            return 0;
        };
        let margin = staff.left as f32 + staff.line_spacing * 3.0;
        let inner = self.barlines.iter().filter(|&&x| x as f32 > margin).count();
        let end = self
            .barlines
            .last()
            .is_some_and(|&x| x as f32 >= staff.right as f32 - staff.line_spacing * 2.0);
        if end { inner } else { inner + 1 }
    }
}

/// The layout of one page image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageLayout {
    pub width: u32,
    pub height: u32,
    /// Rotation removed before analysis, in degrees.
    pub skew_degrees: f32,
    pub systems: Vec<PageSystem>,
}

/// Everything found on one page before symbols are interpreted.
struct Analysis {
    layout: PageLayout,
    gray: image::Gray,
    binary: image::Binary,
    traces: Vec<staff::Trace>,
    /// Trace indices of each system, parallel to `layout.systems`.
    groups: Vec<Vec<usize>>,
}

/// Analyze a PNG or JPEG page. A page without any staff has no systems.
pub fn analyze_page(data: &[u8]) -> Result<PageLayout, Error> {
    Ok(analyze(data)?.layout)
}

/// A score read from page images, with the measures that need a look first.
#[derive(Debug, Clone)]
pub struct Draft {
    pub score: Score,
    pub doubts: Vec<Doubt>,
}

/// A measure whose reading did not agree with its meter.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Doubt {
    /// Staff, counted from the top starting at 0.
    pub staff: usize,
    /// Measure number as written in the draft.
    pub measure: u32,
    pub reason: DoubtReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DoubtReason {
    /// The lengths read were short of the bar; rests fill it.
    Short,
    /// The lengths read were longer than the bar; the end was cut.
    Long,
    /// One length was changed to fit the bar.
    Changed,
}

/// How sure the symbol detector was of one note or rest of a draft.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[non_exhaustive]
pub struct NoteConfidence {
    pub note: acorde_core::NoteAddr,
    /// The detector's score, 0 to 1: the least certain head of a chord. It ranks notes for
    /// review and is not a probability that the note is right; pitch and length can be
    /// wrong where it is high.
    pub confidence: f32,
}

/// Read the notes of a score from page images (PNG or JPEG) in reading order.
///
/// The result is a draft: check it before relying on it. Measures that are not
/// listed in `doubts` can still be wrong.
pub fn read_pages(pages: &[&[u8]]) -> Result<Draft, Error> {
    Ok(read_pages_with_confidence(pages)?.0)
}

/// As [`read_pages`], also scoring every note and rest that was read from a symbol. Rests
/// that only fill a bar have no entry.
pub fn read_pages_with_confidence(pages: &[&[u8]]) -> Result<(Draft, Vec<NoteConfidence>), Error> {
    let net = net::Net::load();
    let mut analyses = Vec::with_capacity(pages.len());
    for data in pages {
        analyses.push(analyze(data)?);
    }
    let symbols: Vec<Vec<Vec<detect::Symbol>>> = analyses
        .iter()
        .map(|page| {
            page.traces
                .iter()
                .enumerate()
                .map(|(index, trace)| {
                    let mut found = detect::symbols(&net, &page.gray, trace, SYMBOL_THRESHOLD);
                    found.retain(|s| {
                        (s.class > 2 || s.score >= HEAD_THRESHOLD)
                            && belongs(&page.binary, &page.traces, index, s)
                    });
                    found
                })
                .collect()
        })
        .collect();
    let inputs: Vec<assemble::PageInput<'_>> = analyses
        .iter()
        .zip(symbols)
        .map(|(page, mut found)| assemble::PageInput {
            systems: page
                .groups
                .iter()
                .zip(&page.layout.systems)
                .map(|(group, system)| assemble::SystemInput {
                    measures: system.intervals(),
                    staves: group
                        .iter()
                        .map(|&i| assemble::StaffInput {
                            trace: &page.traces[i],
                            symbols: std::mem::take(&mut found[i]),
                        })
                        .collect(),
                })
                .collect(),
        })
        .collect();
    if inputs.iter().all(|page| page.systems.is_empty()) {
        return Err(Error::NoStaff);
    }
    Ok(assemble::score(&inputs))
}

/// A strip reaches into its neighbours, so keep a symbol only on the nearest
/// staff, and not left of where the staff starts.
fn belongs(
    binary: &image::Binary,
    traces: &[staff::Trace],
    index: usize,
    symbol: &detect::Symbol,
) -> bool {
    let trace = &traces[index];
    let y = trace.top(symbol.x) + symbol.position * trace.pitch / 2.0;
    let distance = |t: &staff::Trace| (y - t.top(symbol.x) - 2.0 * t.pitch).abs();
    // Ledger notes between two staves can sit a little nearer the other one.
    let nearest = traces
        .iter()
        .all(|other| distance(trace) <= distance(other) + 2.0 * trace.pitch);
    // Whole notes far from the staff are usually text.
    let plausible =
        symbol.class != 2 || (-4.0..=12.0).contains(&symbol.position) && symbol.score > 0.6;
    // A note well above or below the staff hangs on ledger lines.
    let ledger = |position: f32| {
        let row = (trace.top(symbol.x) + position * trace.pitch / 2.0).round();
        let reach = (trace.pitch * 0.75) as isize;
        (-2..=2).any(|dy| {
            let hits = (-reach..=reach)
                .filter(|dx| {
                    let (x, y) = (symbol.x as isize + dx, row as isize + dy);
                    x >= 0 && y >= 0 && binary.get(x as usize, y as usize)
                })
                .count();
            hits as isize * 10 >= (2 * reach + 1) * 9
        })
    };
    let hanging = symbol.class > 1
        || (symbol.position > -2.5 || ledger(-2.0)) && (symbol.position < 10.5 || ledger(10.0));
    // A dot is a small blob with paper around it, unlike a beam end or a stem.
    let isolated = symbol.class != assemble::DOT || {
        let reach = trace.pitch * 0.4;
        let dark = [
            (1.0, 0.0),
            (-1.0, 0.0),
            (0.0, 1.0),
            (0.0, -1.0),
            (0.7, 0.7),
            (-0.7, 0.7),
            (0.7, -0.7),
            (-0.7, -0.7),
        ]
        .iter()
        .filter(|&&(dx, dy): &&(f32, f32)| {
            let (x, y) = (symbol.x + dx * reach, y + dy * reach);
            x >= 0.0 && y >= 0.0 && binary.get(x as usize, y as usize)
        })
        .count();
        dark <= 2
    };
    nearest && plausible && hanging && isolated && symbol.x > trace.left as f32 - trace.pitch * 0.3
}

/// Minimum probability for a detected symbol.
const SYMBOL_THRESHOLD: f32 = 0.35;
/// Noteheads need more: paper marks and text pass for them at low scores.
const HEAD_THRESHOLD: f32 = 0.55;

fn analyze(data: &[u8]) -> Result<Analysis, Error> {
    let gray = image::decode(data)?;
    let binary = image::binarize(&gray);
    let skew = geometry::skew(&binary);
    let (gray, binary) = if skew.abs() > 0.05 {
        let gray = geometry::rotate(&gray, skew);
        let binary = image::binarize(&gray);
        (gray, binary)
    } else {
        (gray, binary)
    };
    let mut layout = PageLayout {
        width: gray.width as u32,
        height: gray.height as u32,
        skew_degrees: skew,
        systems: Vec::new(),
    };
    let Some(metrics) = geometry::line_metrics(&binary) else {
        return Ok(Analysis {
            layout,
            gray,
            binary,
            traces: Vec::new(),
            groups: Vec::new(),
        });
    };
    let staves = staff::detect(&binary, metrics);
    let groups = systems::group(&binary, &staves);
    for system in &groups {
        let barlines = systems::barlines(&binary, &staves, system);
        layout.systems.push(PageSystem {
            staves: system
                .iter()
                .map(|&i| {
                    let trace = &staves[i];
                    PageStaff {
                        top_left: trace.top(trace.left as f32),
                        top_right: trace.top(trace.right as f32),
                        line_spacing: trace.pitch,
                        left: trace.left as u32,
                        right: trace.right as u32,
                    }
                })
                .collect(),
            barlines: barlines.into_iter().map(|x| x as u32).collect(),
        });
    }
    Ok(Analysis {
        layout,
        gray,
        binary,
        traces: staves,
        groups,
    })
}

#[cfg(test)]
mod tests;

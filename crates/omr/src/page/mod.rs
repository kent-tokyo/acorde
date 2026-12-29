//! Page layout analysis for real scans: skew, staves, systems and barlines.

mod geometry;
mod image;
mod staff;
mod systems;

use crate::Error;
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

/// Analyze a PNG or JPEG page. A page without any staff has no systems.
pub fn analyze_page(data: &[u8]) -> Result<PageLayout, Error> {
    let gray = image::decode(data)?;
    let skew = geometry::skew(&image::binarize(&gray));
    let gray = if skew.abs() > 0.05 {
        geometry::rotate(&gray, skew)
    } else {
        gray
    };
    let binary = image::binarize(&gray);
    let mut layout = PageLayout {
        width: gray.width as u32,
        height: gray.height as u32,
        skew_degrees: skew,
        systems: Vec::new(),
    };
    let Some(metrics) = geometry::line_metrics(&binary) else {
        return Ok(layout);
    };
    let staves = staff::detect(&binary, metrics);
    for system in systems::group(&binary, &staves) {
        let barlines = systems::barlines(&binary, &staves, &system);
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
    Ok(layout)
}

#[cfg(test)]
mod tests;

//! Line thickness, staff spacing and page skew.

use super::image::{Binary, Gray};

/// Typical staff line thickness and clear space between lines, in pixels.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LineMetrics {
    pub thickness: f32,
    pub space: f32,
}

impl LineMetrics {
    /// Distance between the centres of neighbouring staff lines.
    pub fn pitch(&self) -> f32 {
        self.thickness + self.space
    }
}

/// Most common black and white vertical run lengths. On a score page these
/// are the staff line thickness and the space between lines.
pub(crate) fn line_metrics(binary: &Binary) -> Option<LineMetrics> {
    let mut black = [0u32; 64];
    let mut pairs = [0u32; 256];
    for x in (0..binary.width).step_by(3) {
        let mut y = 0;
        let mut previous_black = 0usize;
        while y < binary.height {
            let value = binary.get(x, y);
            let start = y;
            while y < binary.height && binary.get(x, y) == value {
                y += 1;
            }
            let length = y - start;
            if value {
                if length < black.len() {
                    black[length] += 1;
                }
                previous_black = length;
            } else if previous_black > 0 && previous_black <= 8 && length < 100 {
                // white run following a thin black run: add the pair distance
                let total = previous_black + length;
                pairs[total.min(255)] += 1;
            }
        }
    }
    let thickness = (1..black.len()).max_by_key(|&i| black[i])?;
    if black[thickness] == 0 {
        return None;
    }
    let pitch = (6..pairs.len() - 1).max_by_key(|&i| pairs[i - 1] + 2 * pairs[i] + pairs[i + 1])?;
    if pairs[pitch] == 0 {
        return None;
    }
    Some(LineMetrics {
        thickness: thickness as f32,
        space: (pitch as f32 - thickness as f32).max(3.0),
    })
}

/// Pixels that belong to a long horizontal run, allowing for `slope_step`
/// rows of drift. They are dominated by staff lines.
fn horizontal_pixels(binary: &Binary, minimum: usize) -> Vec<(u32, u32)> {
    let mut found = Vec::new();
    for y in 0..binary.height {
        let mut x = 0;
        while x < binary.width {
            if !binary.get(x, y) {
                x += 1;
                continue;
            }
            let start = x;
            while x < binary.width && binary.get(x, y) {
                x += 1;
            }
            if x - start >= minimum {
                for px in (start..x).step_by(4) {
                    found.push((px as u32, y as u32));
                }
            }
        }
    }
    found
}

/// Angle in degrees (positive when lines fall towards the right) at which the
/// horizontal projection of line pixels is sharpest.
pub(crate) fn skew(binary: &Binary) -> f32 {
    let points = horizontal_pixels(binary, 8);
    if points.len() < 200 {
        return 0.0;
    }
    let offset = binary.width as f32 * 0.2;
    let mut histogram = vec![0u32; binary.height + 2 * offset as usize + 2];
    let mut score = |degrees: f32| {
        histogram.fill(0);
        let slope = degrees.to_radians().tan();
        for &(x, y) in &points {
            let row = y as f32 - x as f32 * slope + offset;
            if row >= 0.0 && (row as usize) < histogram.len() {
                histogram[row as usize] += 1;
            }
        }
        histogram
            .iter()
            .map(|&n| u64::from(n) * u64::from(n))
            .sum::<u64>()
    };
    let mut best = (score(0.0), 0.0f32);
    for step in -40..=40 {
        let degrees = step as f32 * 0.25;
        let value = score(degrees);
        if value > best.0 {
            best = (value, degrees);
        }
    }
    let coarse = best.1;
    for step in -5..=5 {
        let degrees = coarse + step as f32 * 0.04;
        let value = score(degrees);
        if value > best.0 {
            best = (value, degrees);
        }
    }
    best.1
}

/// Rotate about the image centre so that a line at `degrees` becomes level.
pub(crate) fn rotate(gray: &Gray, degrees: f32) -> Gray {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let cx = gray.width as f32 / 2.0;
    let cy = gray.height as f32 / 2.0;
    let mut pixels = vec![255u8; gray.width * gray.height];
    let sample = |x: usize, y: usize| f32::from(gray.pixels[y * gray.width + x]);
    for y in 0..gray.height {
        let dy = y as f32 - cy;
        for x in 0..gray.width {
            let dx = x as f32 - cx;
            let sx = dx * cos - dy * sin + cx;
            let sy = dx * sin + dy * cos + cy;
            if sx < 0.0
                || sy < 0.0
                || sx >= (gray.width - 1) as f32
                || sy >= (gray.height - 1) as f32
            {
                continue;
            }
            let (ix, iy) = (sx as usize, sy as usize);
            let (fx, fy) = (sx - ix as f32, sy - iy as f32);
            let top = sample(ix, iy) * (1.0 - fx) + sample(ix + 1, iy) * fx;
            let bottom = sample(ix, iy + 1) * (1.0 - fx) + sample(ix + 1, iy + 1) * fx;
            pixels[y * gray.width + x] = (top * (1.0 - fy) + bottom * fy + 0.5) as u8;
        }
    }
    Gray {
        width: gray.width,
        height: gray.height,
        pixels,
    }
}

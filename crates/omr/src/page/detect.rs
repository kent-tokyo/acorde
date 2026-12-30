//! Run the symbol detector along each tracked staff.

use super::image::Gray;
use super::net::{CLASSES, Net};
use super::staff::Trace;

/// Network input pixels per staff space.
const SCALE: f32 = 8.0;
/// Input rows and the staff spaces above the top line, as used in training.
const ROWS: usize = 112;
const ABOVE: f32 = 5.0;
/// Columns processed at once, with an overlap that covers the receptive field.
const TILE: usize = 512;
const OVERLAP: usize = 48;
/// Side of the square blocks used to estimate paper brightness.
const BLOCK: usize = 16;

/// A symbol found on one staff.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Symbol {
    pub class: usize,
    /// Column in the deskewed page.
    pub x: f32,
    /// Half staff spaces below the top line.
    pub position: f32,
    pub score: f32,
}

fn sample(gray: &Gray, x: f32, y: f32) -> f32 {
    let x = x.clamp(0.0, (gray.width - 1) as f32);
    let y = y.clamp(0.0, (gray.height - 1) as f32);
    let (ix, iy) = (x as usize, y as usize);
    let (jx, jy) = ((ix + 1).min(gray.width - 1), (iy + 1).min(gray.height - 1));
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let at = |x: usize, y: usize| f32::from(gray.pixels[y * gray.width + x]);
    let top = at(ix, iy) * (1.0 - fx) + at(jx, iy) * fx;
    let bottom = at(ix, jy) * (1.0 - fx) + at(jx, jy) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// The straightened strip around a staff at the network scale.
fn strip(gray: &Gray, trace: &Trace, start: f32, width: usize) -> Vec<f32> {
    let step = trace.pitch / SCALE;
    let n = (step.ceil() as usize).clamp(1, 4);
    let mut out = vec![0.0; width * ROWS];
    for column in 0..width {
        for row in 0..ROWS {
            let mut sum = 0.0;
            for i in 0..n {
                let x = start + (column as f32 + (i as f32 + 0.5) / n as f32) * step - 0.5;
                let top = trace.top(x);
                for j in 0..n {
                    let y = top
                        + ((row as f32 + (j as f32 + 0.5) / n as f32) / SCALE - ABOVE)
                            * trace.pitch;
                    sum += sample(gray, x, y);
                }
            }
            out[row * width + column] = sum / (n * n) as f32;
        }
    }
    out
}

/// Darkness relative to the local paper brightness, `0` paper and `1` black.
fn normalise(pixels: &[f32], width: usize) -> Vec<f32> {
    let cols = width.div_ceil(BLOCK);
    let rows = ROWS.div_ceil(BLOCK);
    let mut paper = vec![0.0; cols * rows];
    let mut block = Vec::with_capacity(BLOCK * BLOCK);
    for by in 0..rows {
        for bx in 0..cols {
            block.clear();
            for y in by * BLOCK..((by + 1) * BLOCK).min(ROWS) {
                for x in bx * BLOCK..((bx + 1) * BLOCK).min(width) {
                    block.push(pixels[y * width + x]);
                }
            }
            block.sort_by(f32::total_cmp);
            paper[by * cols + bx] = block[(block.len() * 85 / 100).min(block.len() - 1)];
        }
    }
    let cell = |position: usize, count: usize| {
        let f =
            ((position as f32 - BLOCK as f32 / 2.0) / BLOCK as f32).clamp(0.0, (count - 1) as f32);
        let low = f as usize;
        (low, (low + 1).min(count - 1), f - low as f32)
    };
    let mut out = vec![0.0; pixels.len()];
    for y in 0..ROWS {
        let (y0, y1, ty) = cell(y, rows);
        for x in 0..width {
            let (x0, x1, tx) = cell(x, cols);
            let top = paper[y0 * cols + x0] * (1.0 - tx) + paper[y0 * cols + x1] * tx;
            let bottom = paper[y1 * cols + x0] * (1.0 - tx) + paper[y1 * cols + x1] * tx;
            let level = (top * (1.0 - ty) + bottom * ty).max(60.0);
            out[y * width + x] = ((level - pixels[y * width + x]) / level).clamp(0.0, 1.0);
        }
    }
    out
}

/// Symbols on one staff, left to right.
pub(crate) fn symbols(net: &Net, gray: &Gray, trace: &Trace, threshold: f32) -> Vec<Symbol> {
    let step = trace.pitch / SCALE;
    let margin = 2.0 * trace.pitch;
    let start = (trace.left as f32 - margin).max(0.0);
    let end = (trace.right as f32 + margin).min(gray.width as f32);
    // Multiple of two so that output cells line up across tiles.
    let total = (((end - start) / step) as usize / 2 * 2).max(BLOCK * 2);
    let full = normalise(&strip(gray, trace, start, total), total);
    let mut found: Vec<Symbol> = Vec::new();
    let mut tile_start = 0;
    while tile_start < total {
        let from = tile_start.saturating_sub(OVERLAP);
        let to = (tile_start + TILE + OVERLAP).min(total);
        let width = to - from;
        let mut input = Vec::with_capacity(width * ROWS);
        for row in 0..ROWS {
            input.extend_from_slice(&full[row * total + from..row * total + to]);
        }
        let output = net.run(input, width, ROWS, threshold);
        let area = output.width * output.height;
        for class in 0..CLASSES {
            let plane = &output.values[class * area..(class + 1) * area];
            for y in 0..output.height {
                for x in 0..output.width {
                    let score = plane[y * output.width + x];
                    if score < threshold {
                        continue;
                    }
                    let column = from + 2 * x + 1;
                    if column < tile_start || column >= tile_start + TILE {
                        continue;
                    }
                    let peak = (y.saturating_sub(1)..(y + 2).min(output.height)).all(|ny| {
                        (x.saturating_sub(1)..(x + 2).min(output.width))
                            .all(|nx| plane[ny * output.width + nx] <= score)
                    });
                    if peak {
                        found.push(Symbol {
                            class,
                            x: start + column as f32 * step,
                            position: ((2 * y + 1) as f32 / SCALE - ABOVE) * 2.0,
                            score,
                        });
                    }
                }
            }
        }
        tile_start += TILE;
    }
    found.sort_by(|a, b| a.x.total_cmp(&b.x));
    found
}

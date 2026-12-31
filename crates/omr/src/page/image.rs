//! Grayscale page loading (PNG or JPEG) and illumination-independent binarization.

use crate::{Error, MAX_IMAGE_PIXELS, MAX_PNG_BYTES, MAX_SOURCE_IMAGE_PIXELS};
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

#[derive(Debug, Clone)]
pub(crate) struct Gray {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Binary page: `true` is ink.
#[derive(Debug, Clone)]
pub(crate) struct Binary {
    pub width: usize,
    pub height: usize,
    pub ink: Vec<bool>,
}

impl Binary {
    pub fn get(&self, x: usize, y: usize) -> bool {
        x < self.width && y < self.height && self.ink[y * self.width + x]
    }
}

pub(crate) fn decode(data: &[u8]) -> Result<Gray, Error> {
    if data.is_empty() {
        return Err(Error::Empty);
    }
    if data.len() > MAX_PNG_BYTES {
        return Err(Error::TooLarge(data.len()));
    }
    let gray = if data.starts_with(&[0xFF, 0xD8]) {
        decode_jpeg(data)?
    } else {
        let image = crate::decode_png(data)?;
        Gray {
            width: image.width as usize,
            height: image.height as usize,
            pixels: image.luminance,
        }
    };
    Ok(shrink(gray))
}

fn decode_jpeg(data: &[u8]) -> Result<Gray, Error> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options);
    decoder
        .decode_headers()
        .map_err(|error| Error::Jpeg(error.to_string()))?;
    let (width, height) = decoder
        .dimensions()
        .ok_or_else(|| Error::Jpeg("missing dimensions".into()))?;
    let pixels = width as u64 * height as u64;
    if pixels > MAX_SOURCE_IMAGE_PIXELS {
        return Err(Error::TooManyPixels(pixels));
    }
    let pixels = decoder
        .decode()
        .map_err(|error| Error::Jpeg(error.to_string()))?;
    if pixels.len() != width * height {
        return Err(Error::UnsupportedColor);
    }
    Ok(Gray {
        width,
        height,
        pixels,
    })
}

/// Box-average oversized pages down to the working pixel budget.
pub(crate) fn shrink(image: Gray) -> Gray {
    let total = image.width as u64 * image.height as u64;
    if total <= MAX_IMAGE_PIXELS {
        return image;
    }
    let factor = (total as f64 / MAX_IMAGE_PIXELS as f64).sqrt();
    let width = ((image.width as f64 / factor) as usize).max(1);
    let height = ((image.height as f64 / factor) as usize).max(1);
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let y0 = y * image.height / height;
        let y1 = ((y + 1) * image.height).div_ceil(height).min(image.height);
        for x in 0..width {
            let x0 = x * image.width / width;
            let x1 = ((x + 1) * image.width).div_ceil(width).min(image.width);
            let mut sum = 0u32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    sum += u32::from(image.pixels[sy * image.width + sx]);
                }
            }
            pixels.push((sum / ((y1 - y0) * (x1 - x0)) as u32) as u8);
        }
    }
    Gray {
        width,
        height,
        pixels,
    }
}

const BLOCK: usize = 32;
/// Half-width of the neighbourhood that a faint thin line is compared with.
const RIDGE_REACH: usize = 8;
const RIDGE_CONTRAST: i32 = 14;
/// Ink is darker than this fraction of the surrounding paper.
const INK_RATIO: f32 = 0.88;

/// Binarize against a smooth estimate of the paper brightness, so stains,
/// shadows and uneven exposure do not turn into ink.
pub(crate) fn binarize(gray: &Gray) -> Binary {
    let cols = gray.width.div_ceil(BLOCK);
    let rows = gray.height.div_ceil(BLOCK);
    let mut paper = vec![255f32; cols * rows];
    for by in 0..rows {
        for bx in 0..cols {
            let mut histogram = [0u32; 256];
            let mut count = 0u32;
            for y in by * BLOCK..((by + 1) * BLOCK).min(gray.height) {
                for x in bx * BLOCK..((bx + 1) * BLOCK).min(gray.width) {
                    histogram[usize::from(gray.pixels[y * gray.width + x])] += 1;
                    count += 1;
                }
            }
            // 85th percentile: paper, even in blocks that are partly ink.
            let mut seen = 0u32;
            let mut level = 255usize;
            for value in (0..256).rev() {
                seen += histogram[value];
                if seen * 100 >= count * 15 {
                    level = value;
                    break;
                }
            }
            paper[by * cols + bx] = level as f32;
        }
    }
    let mut ink = vec![false; gray.width * gray.height];
    let last_col = cols.saturating_sub(1);
    let last_row = rows.saturating_sub(1);
    // Where each column lies between the block centres; the same for every row.
    let columns: Vec<(usize, usize, f32)> = (0..gray.width)
        .map(|x| {
            let fx = ((x as f32 - BLOCK as f32 / 2.0) / BLOCK as f32).max(0.0);
            let x0 = (fx as usize).min(last_col);
            let x1 = (x0 + 1).min(last_col);
            (x0, x1, (fx - x0 as f32).clamp(0.0, 1.0))
        })
        .collect();
    for y in 0..gray.height {
        let fy = ((y as f32 - BLOCK as f32 / 2.0) / BLOCK as f32).max(0.0);
        let y0 = (fy as usize).min(last_row);
        let y1 = (y0 + 1).min(last_row);
        let ty = (fy - y0 as f32).clamp(0.0, 1.0);
        let pixels = &gray.pixels[y * gray.width..][..gray.width];
        let target = &mut ink[y * gray.width..][..gray.width];
        for (x, &(x0, x1, tx)) in columns.iter().enumerate() {
            let top = paper[y0 * cols + x0] * (1.0 - tx) + paper[y0 * cols + x1] * tx;
            let bottom = paper[y1 * cols + x0] * (1.0 - tx) + paper[y1 * cols + x1] * tx;
            let level = (top * (1.0 - ty) + bottom * ty).max(60.0);
            let value = f32::from(pixels[x]);
            target[x] =
                value < level * INK_RATIO || (value < level * 0.96 && faint_line(gray, x, y));
        }
    }
    Binary {
        width: gray.width,
        height: gray.height,
        ink,
    }
}

/// A thin line too pale for the global level: clearly darker than the paper on
/// both sides of it, either above and below or left and right.
fn faint_line(gray: &Gray, x: usize, y: usize) -> bool {
    let r = RIDGE_REACH;
    if x < r || y < r || x + r >= gray.width || y + r >= gray.height {
        return false;
    }
    let at = |x: usize, y: usize| i32::from(gray.pixels[y * gray.width + x]);
    let value = at(x, y);
    let darker = |a: i32, b: i32| a - value > RIDGE_CONTRAST && b - value > RIDGE_CONTRAST;
    darker(at(x, y - r), at(x, y + r)) || darker(at(x - r, y), at(x + r, y))
}

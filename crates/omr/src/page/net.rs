//! A small fully convolutional symbol detector.
//!
//! The weights are trained on synthetic staff strips drawn from the SIL OFL
//! Leland outlines (see `crates/omr/training/`); no third-party score data or
//! model is involved.

/// Input channels, output channels, stride and dilation of each 3×3 layer.
const LAYERS: [(usize, usize, usize, usize); 6] = [
    (1, 12, 1, 1),
    (12, 16, 2, 1),
    (16, 16, 1, 1),
    (16, 16, 1, 2),
    (16, 16, 1, 4),
    (16, 24, 1, 1),
];
/// Symbol classes predicted by the final 1×1 layer.
pub(crate) const CLASSES: usize = 28;

static WEIGHTS: &[u8] = include_bytes!("model.bin");

/// A stack of equally sized planes.
pub(crate) struct Planes {
    pub width: usize,
    pub height: usize,
    pub values: Vec<f32>,
}

impl Planes {
    fn zeros(channels: usize, width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            values: vec![0.0; channels * width * height],
        }
    }
}

struct Reader<'a>(std::slice::Iter<'a, [u8; 4]>);

impl Reader<'_> {
    fn take(&mut self, count: usize) -> Vec<f32> {
        self.0
            .by_ref()
            .take(count)
            .map(|&b| f32::from_le_bytes(b))
            .collect()
    }
}

struct Layer {
    weights: Vec<f32>,
    bias: Vec<f32>,
}

pub(crate) struct Net {
    layers: Vec<Layer>,
    head: Layer,
}

impl Net {
    pub fn load() -> Self {
        let mut reader = Reader(WEIGHTS.as_chunks::<4>().0.iter());
        let layers = LAYERS
            .iter()
            .map(|&(input, output, _, _)| Layer {
                weights: reader.take(input * output * 9),
                bias: reader.take(output),
            })
            .collect();
        let last = LAYERS[LAYERS.len() - 1].1;
        let head = Layer {
            weights: reader.take(last * CLASSES),
            bias: reader.take(CLASSES),
        };
        Self { layers, head }
    }

    /// Class probabilities at half the input resolution. Those that are certainly below
    /// `threshold` are given as 0.
    pub fn run(&self, input: Vec<f32>, width: usize, height: usize, threshold: f32) -> Planes {
        let mut current = Planes {
            width,
            height,
            values: input,
        };
        for (layer, &(channels_in, channels_out, stride, dilation)) in
            self.layers.iter().zip(LAYERS.iter())
        {
            current = convolve(layer, &current, channels_in, channels_out, stride, dilation);
        }
        let (width, height) = (current.width, current.height);
        let area = width * height;
        let channels = current.values.len() / area.max(1);
        // The logit of the threshold, less a margin far above rounding error.
        let floor = (threshold / (1.0 - threshold)).ln() - 0.01;
        let mut out = Planes::zeros(CLASSES, width, height);
        for class in 0..CLASSES {
            let plane = &mut out.values[class * area..(class + 1) * area];
            plane.fill(self.head.bias[class]);
            for channel in 0..channels {
                let weight = self.head.weights[class * channels + channel];
                for (o, &v) in plane
                    .iter_mut()
                    .zip(&current.values[channel * area..(channel + 1) * area])
                {
                    *o += weight * v;
                }
            }
            for value in plane {
                *value = if *value < floor {
                    0.0
                } else {
                    1.0 / (1.0 + (-*value).exp())
                };
            }
        }
        out
    }
}

/// Output columns computed together.
const LANES: usize = 16;

/// Input planes with a zero border, split into the column phases of the stride so that the
/// columns one tap reads for neighbouring outputs lie next to each other.
struct Padded {
    /// Values per row of one phase.
    row: usize,
    /// Rows of one channel, border included.
    rows: usize,
    /// Column phases.
    phases: usize,
    values: Vec<f32>,
}

impl Padded {
    fn new(input: &Planes, channels: usize, stride: usize, border: usize) -> Self {
        // A whole block may be read past the last column.
        let row = (input.width + 2 * border).div_ceil(stride) + LANES + 2 * border;
        let rows = input.height + 2 * border;
        let mut values = vec![0.0; channels * rows * stride * row];
        for (channel, source) in input
            .values
            .chunks_exact(input.width * input.height)
            .enumerate()
        {
            for (y, line) in source.chunks_exact(input.width).enumerate() {
                let at = (channel * rows + y + border) * stride * row;
                let target = &mut values[at..at + stride * row];
                if stride == 1 {
                    target[border..border + line.len()].copy_from_slice(line);
                } else {
                    for (x, &value) in line.iter().enumerate() {
                        let column = x + border;
                        target[column % stride * row + column / stride] = value;
                    }
                }
            }
        }
        Self {
            row,
            rows,
            phases: stride,
            values,
        }
    }

    /// The inputs of `LANES` outputs from output column `x`, `column` being the tap's
    /// distance from the left border and `y` its row, border included.
    fn block(&self, channel: usize, y: usize, column: usize, x: usize) -> &[f32; LANES] {
        let at = ((channel * self.rows + y) * self.phases + column % self.phases) * self.row
            + column / self.phases
            + x;
        self.values[at..].first_chunk().expect("padded row")
    }
}

/// Zero-padded 3×3 convolution followed by ReLU.
///
/// Every output sums its terms in the order of input channel, tap row, tap column, so the
/// result does not depend on how the columns are grouped.
fn convolve(
    layer: &Layer,
    input: &Planes,
    channels_in: usize,
    channels_out: usize,
    stride: usize,
    dilation: usize,
) -> Planes {
    let width = (input.width - 1) / stride + 1;
    let height = (input.height - 1) / stride + 1;
    let mut out = Planes::zeros(channels_out, width, height);
    let area = width * height;
    let padded = Padded::new(input, channels_in, stride, dilation);
    // The taps with ink under them: a row of zeros adds nothing to any output.
    let mut taps: Vec<(usize, [&[f32; LANES]; 3])> = Vec::with_capacity(channels_in * 3);
    for y in 0..height {
        for x in (0..width).step_by(LANES) {
            taps.clear();
            for ci in 0..channels_in {
                for ky in 0..3 {
                    let rows = std::array::from_fn(|kx| {
                        padded.block(ci, y * stride + ky * dilation, kx * dilation, x)
                    });
                    let empty = rows
                        .iter()
                        .all(|block| block.iter().fold(0, |bits, v| bits | v.to_bits()) == 0);
                    if !empty {
                        taps.push((ci * 9 + ky * 3, rows));
                    }
                }
            }
            let count = LANES.min(width - x);
            for co in 0..channels_out {
                let weights = &layer.weights[co * channels_in * 9..][..channels_in * 9];
                let mut sum = [layer.bias[co]; LANES];
                for (at, [a, b, c]) in &taps {
                    let [wa, wb, wc] = *weights[*at..].first_chunk().expect("tap weights");
                    for lane in 0..LANES {
                        sum[lane] = sum[lane] + wa * a[lane] + wb * b[lane] + wc * c[lane];
                    }
                }
                let target = &mut out.values[co * area + y * width + x..][..count];
                for (o, v) in target.iter_mut().zip(sum) {
                    *o = v.max(0.0);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grouped convolution gives the same bits as the plain sum.
    #[test]
    fn convolve_matches_the_plain_sum() {
        let value = |i: usize| ((i * 7919 % 101) as f32 - 50.0) / 37.0;
        for (stride, dilation, width, height) in [(1, 1, 37, 9), (2, 1, 40, 8), (1, 4, 19, 11)] {
            let (channels_in, channels_out) = (3, 2);
            let mut values: Vec<f32> = (0..channels_in * width * height).map(value).collect();
            // A blank stretch, which is skipped.
            for row in values.chunks_exact_mut(width) {
                row[..width / 2].fill(0.0);
            }
            let input = Planes {
                width,
                height,
                values,
            };
            let layer = Layer {
                weights: (0..channels_in * channels_out * 9)
                    .map(|i| value(i + 3))
                    .collect(),
                bias: vec![0.25, -0.5],
            };
            let out = convolve(&layer, &input, channels_in, channels_out, stride, dilation);
            for co in 0..channels_out {
                for y in 0..out.height {
                    for x in 0..out.width {
                        let mut sum = layer.bias[co];
                        for ci in 0..channels_in {
                            for ky in 0..3 {
                                for kx in 0..3 {
                                    let sy = (y * stride + ky * dilation).checked_sub(dilation);
                                    let sx = (x * stride + kx * dilation).checked_sub(dilation);
                                    if let (Some(sy), Some(sx)) = (sy, sx)
                                        && sy < height
                                        && sx < width
                                    {
                                        sum += layer.weights
                                            [(co * channels_in + ci) * 9 + ky * 3 + kx]
                                            * input.values[(ci * height + sy) * width + sx];
                                    }
                                }
                            }
                        }
                        let got = out.values[(co * out.height + y) * out.width + x];
                        assert_eq!(got.to_bits(), sum.max(0.0).to_bits());
                    }
                }
            }
        }
    }
}

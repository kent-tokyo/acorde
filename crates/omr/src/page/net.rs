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

    /// Class probabilities at half the input resolution.
    pub fn run(&self, input: Vec<f32>, width: usize, height: usize) -> Planes {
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
                *value = 1.0 / (1.0 + (-*value).exp());
            }
        }
        out
    }
}

/// Zero-padded 3×3 convolution followed by ReLU.
fn convolve(
    layer: &Layer,
    input: &Planes,
    channels_in: usize,
    channels_out: usize,
    stride: usize,
    dilation: usize,
) -> Planes {
    let (in_width, in_height) = (input.width, input.height);
    let width = (in_width - 1) / stride + 1;
    let height = (in_height - 1) / stride + 1;
    let mut out = Planes::zeros(channels_out, width, height);
    let in_area = in_width * in_height;
    let area = width * height;
    for co in 0..channels_out {
        let plane = &mut out.values[co * area..(co + 1) * area];
        plane.fill(layer.bias[co]);
        for ci in 0..channels_in {
            let source = &input.values[ci * in_area..(ci + 1) * in_area];
            for ky in 0..3 {
                for kx in 0..3 {
                    let weight = layer.weights[(co * channels_in + ci) * 9 + ky * 3 + kx];
                    let dy = (ky as isize - 1) * dilation as isize;
                    let dx = (kx as isize - 1) * dilation as isize;
                    for y in 0..height {
                        let sy = (y * stride) as isize + dy;
                        if sy < 0 || sy >= in_height as isize {
                            continue;
                        }
                        let row = &source[sy as usize * in_width..][..in_width];
                        let target = &mut plane[y * width..][..width];
                        // Columns whose source column is inside the image.
                        let first = ((-dx).max(0) as usize).div_ceil(stride);
                        let limit = in_width as isize - dx;
                        if limit <= 0 {
                            continue;
                        }
                        let end = (limit as usize).div_ceil(stride).min(width);
                        if first >= end {
                            continue;
                        }
                        let offset = (first as isize * stride as isize + dx) as usize;
                        if stride == 1 {
                            for (o, &v) in target[first..end].iter_mut().zip(&row[offset..]) {
                                *o += weight * v;
                            }
                        } else {
                            for (o, &v) in target[first..end]
                                .iter_mut()
                                .zip(row[offset..].iter().step_by(stride))
                            {
                                *o += weight * v;
                            }
                        }
                    }
                }
            }
        }
        for value in plane {
            *value = value.max(0.0);
        }
    }
    out
}

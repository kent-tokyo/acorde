//! Bounded first-pass OMR image analysis.
//!
//! This crate is intentionally a narrow, deterministic adapter rather than an AI model. It
//! decodes PNG bytes in memory, finds a single five-line staff and bar boundaries, and recognizes
//! whole and quarter notes in a high-contrast printed 4/4 treble staff. The result is a reviewable
//! [`OmrProposal`], never a silently accepted score.

pub mod page;

use acorde_core::{
    Clef, Duration, Measure, OmrCommandPlan, OmrMeasureProposal, OmrMeasureTarget, OmrPage,
    OmrProposal, OmrRegion, OmrRhythmicEvent, OmrUnresolvedItem, Pitch, Score, Staff, Step,
    TimeSignature,
};
use png::{BitDepth, ColorType, Transformations};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Cursor;
mod staff_lines;
use staff_lines::*;
mod notes;
use notes::*;

/// Maximum accepted encoded PNG size. Hosts should apply a stricter limit when appropriate.
pub const MAX_PNG_BYTES: usize = 64 * 1024 * 1024;
/// Maximum decoded source pixels. Larger images are rejected before allocating a full page buffer.
pub const MAX_SOURCE_IMAGE_PIXELS: u64 = 32_000_000;
/// Maximum working pixels after deterministic downsampling, limiting analysis buffers.
pub const MAX_IMAGE_PIXELS: u64 = 16_000_000;

/// Errors returned by the bounded PNG boundary.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("image is empty")]
    Empty,
    #[error("image is too large ({0} bytes)")]
    TooLarge(usize),
    #[error("decoded source image has too many pixels ({0})")]
    TooManyPixels(u64),
    #[error("PNG decoding failed: {0}")]
    Png(#[from] png::DecodingError),
    #[error("PNG colour type is outside the supported 8-bit subset")]
    UnsupportedColor,
    #[error("invalid recognition configuration: {0}")]
    InvalidConfiguration(&'static str),
    #[error("no five-line staff was detected")]
    NoStaff,
    #[error("cannot decode JPEG: {0}")]
    Jpeg(String),
}

/// Tunables for the deliberately narrow first-pass recognizer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecognitionConfig {
    /// Meter supplied by the host. The local adapter does not infer a time signature from pixels.
    #[serde(default)]
    pub time_signature: TimeSignature,
    /// A pixel is dark when its 8-bit luminance is at or below this threshold.
    pub darkness_threshold: u8,
    /// Minimum fraction of a page row that must be dark to classify it as a staff line.
    pub minimum_staff_line_coverage: f32,
    /// Confidence attached to a geometrically recognized note or rest candidate.
    pub recognized_confidence: f32,
}

impl Default for RecognitionConfig {
    fn default() -> Self {
        Self {
            time_signature: TimeSignature::default(),
            darkness_threshold: 160,
            minimum_staff_line_coverage: 0.35,
            recognized_confidence: 0.95,
        }
    }
}

/// Pixel geometry of one detected five-line staff system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectedStaffSystem {
    pub line_rows: [u32; 5],
    pub staff_space: f32,
    pub barlines: Vec<u32>,
    pub region: OmrRegion,
}

/// Non-fatal result details for a host review UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RecognitionDiagnosticKind {
    MultipleStaves,
    MissingBarlines,
    IncompleteMeasure,
    UnsupportedRhythm,
    AmbiguousVoices,
}

/// A non-fatal condition retained alongside the proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecognitionDiagnostic {
    pub kind: RecognitionDiagnosticKind,
    pub message: String,
}

/// Image-analysis result. `draft` supplies the score addresses used by `proposal`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecognitionReport {
    pub draft: Score,
    pub proposal: OmrProposal,
    pub systems: Vec<DetectedStaffSystem>,
    pub diagnostics: Vec<RecognitionDiagnostic>,
}

impl RecognitionReport {
    /// Build an all-or-nothing command plan for this report's draft score.
    pub fn command_plan(&self, minimum_confidence: f32) -> OmrCommandPlan {
        self.proposal.command_plan(&self.draft, minimum_confidence)
    }
}

#[derive(Debug, Clone)]
struct GrayImage {
    source_width: u32,
    source_height: u32,
    width: u32,
    height: u32,
    luminance: Vec<u8>,
}

impl GrayImage {
    fn dark(&self, x: u32, y: u32, threshold: u8) -> bool {
        self.luminance[y as usize * self.width as usize + x as usize] <= threshold
    }
}

#[derive(Debug, Clone)]
struct NoteCandidate {
    x: f32,
    y: f32,
    region: OmrRegion,
    duration: Duration,
    stem_direction: Option<StemDirection>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StemDirection {
    Up,
    Down,
}

/// Recognize the initial supported subset from in-memory PNG bytes.
///
/// The returned report may contain incomplete measures and diagnostics. Call
/// [`RecognitionReport::command_plan`] and apply only when it is ready.
pub fn recognize_png(data: &[u8], config: &RecognitionConfig) -> Result<RecognitionReport, Error> {
    validate_config(config)?;
    if data.is_empty() {
        return Err(Error::Empty);
    }
    if data.len() > MAX_PNG_BYTES {
        return Err(Error::TooLarge(data.len()));
    }
    let image = decode_png(data)?;
    let systems = detect_staff_systems(&image, config);
    if systems.is_empty() {
        return Err(Error::NoStaff);
    }

    let groups = staff_system_groups(&image, &systems, config.darkness_threshold);
    let supported_staff_count = groups.first().map_or(0, Vec::len);
    let supported_group_count = groups
        .iter()
        .take_while(|group| group.len() == supported_staff_count)
        .count();
    let supported_groups = &groups[..supported_group_count];

    let mut diagnostics = Vec::new();
    let mut unresolved = Vec::new();
    if supported_group_count != groups.len() {
        diagnostics.push(RecognitionDiagnostic {
            kind: RecognitionDiagnosticKind::MultipleStaves,
            message: "all system rows must have the same one- or two-staff grouping".to_string(),
        });
    }
    for group in groups.iter().skip(supported_group_count) {
        for &system_index in group {
            unresolved.push(OmrUnresolvedItem {
                page_index: 0,
                kind: "unsupported-staff-system".to_string(),
                region: systems[system_index].region,
                confidence: config.recognized_confidence,
            });
        }
    }

    let total_measures = supported_groups
        .iter()
        .map(|group| measure_ranges(&systems[group[0]], image.width).len())
        .sum::<usize>();
    let meter = &config.time_signature;
    let mut draft = Score::new(
        "OMR draft",
        120,
        meter.numerator,
        meter.denominator,
        0,
        total_measures as u32,
    );
    for _ in 1..supported_staff_count {
        let mut staff = Staff::new(Clef::Treble);
        for measure_index in 0..total_measures {
            let mut measure = Measure::empty(meter.numerator, meter.denominator);
            measure.number = measure_index as u32 + 1;
            staff.measures.push(measure);
        }
        draft.parts[0].staves.push(staff);
    }
    let mut measures = Vec::with_capacity(total_measures * supported_staff_count * 2);
    let mut measure_offset = 0;
    for group in supported_groups {
        let primary = &systems[group[0]];
        let primary_ranges = measure_ranges(primary, image.width);
        if primary.barlines.len() < 2 {
            diagnostics.push(RecognitionDiagnostic {
                kind: RecognitionDiagnosticKind::MissingBarlines,
                message: "barlines were not detected; one system row is treated as one measure"
                    .to_string(),
            });
        }
        for (staff_index, &system_index) in group.iter().enumerate() {
            let system = &systems[system_index];
            let ranges = measure_ranges(system, image.width);
            let candidates = note_candidates(&image, system, config);
            for (row_measure_index, (start, end)) in ranges.into_iter().enumerate() {
                let measure_index = measure_offset + row_measure_index;
                let (voice_events, ambiguous_voices) = events_for_measure_voices(
                    &candidates,
                    start,
                    end,
                    system,
                    &image,
                    config.recognized_confidence,
                );
                if ambiguous_voices {
                    diagnostics.push(RecognitionDiagnostic {
                        kind: RecognitionDiagnosticKind::AmbiguousVoices,
                        message: format!(
                            "staff {} measure {} mixes opposed stems with an unclassified notehead",
                            staff_index + 1,
                            measure_index + 1
                        ),
                    });
                }
                for (voice_index, events) in voice_events {
                    let beats = events
                        .iter()
                        .map(|event| event.duration.beats(event.dot_count))
                        .sum::<f64>();
                    let expected_beats =
                        f64::from(meter.numerator) * 4.0 / f64::from(meter.denominator);
                    let complete = !events.is_empty() && (beats - expected_beats).abs() <= 1e-9;
                    if !complete {
                        diagnostics.push(RecognitionDiagnostic {
                            kind: if events.is_empty() {
                                RecognitionDiagnosticKind::IncompleteMeasure
                            } else {
                                RecognitionDiagnosticKind::UnsupportedRhythm
                            },
                            message: format!(
                                "staff {} voice {} measure {} is not a complete whole/quarter-note {}/{} measure",
                                staff_index + 1,
                                voice_index + 1,
                                measure_index + 1,
                                meter.numerator,
                                meter.denominator
                            ),
                        });
                    }
                    measures.push({
                        let mut value = OmrMeasureProposal::default();
                        value.target = OmrMeasureTarget {
                            part_index: 0,
                            staff_index,
                            measure_index,
                            voice_index,
                        };
                        value.page_index = 0;
                        value.region = pixel_region(
                            start,
                            system.line_rows[0],
                            end.saturating_sub(start),
                            system.line_rows[4] - system.line_rows[0] + 1,
                            &image,
                        );
                        value.complete = complete;
                        value.confidence = config.recognized_confidence;
                        value.events = events;
                        value
                    });
                }
            }
        }
        measure_offset += primary_ranges.len();
    }
    let proposal = {
        let mut value = OmrProposal::default();
        value.pages = vec![OmrPage {
            source_id: "image-0".to_string(),
            page_index: 0,
            pixel_width: image.source_width,
            pixel_height: image.source_height,
        }];
        value.measures = measures;
        value.unresolved = unresolved;
        value
    };
    Ok(RecognitionReport {
        draft,
        proposal,
        systems,
        diagnostics,
    })
}

fn validate_config(config: &RecognitionConfig) -> Result<(), Error> {
    if config.time_signature.numerator == 0 || !config.time_signature.denominator.is_power_of_two()
    {
        return Err(Error::InvalidConfiguration(
            "time_signature must have a non-zero numerator and power-of-two denominator",
        ));
    }
    if !config.minimum_staff_line_coverage.is_finite()
        || config.minimum_staff_line_coverage <= 0.0
        || config.minimum_staff_line_coverage > 1.0
    {
        return Err(Error::InvalidConfiguration(
            "minimum_staff_line_coverage must be finite and in (0, 1]",
        ));
    }
    if !config.recognized_confidence.is_finite()
        || config.recognized_confidence < 0.0
        || config.recognized_confidence > 1.0
    {
        return Err(Error::InvalidConfiguration(
            "recognized_confidence must be finite and in [0, 1]",
        ));
    }
    Ok(())
}

fn decode_png(data: &[u8]) -> Result<GrayImage, Error> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info()?;
    let width = reader.info().width;
    let height = reader.info().height;
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_SOURCE_IMAGE_PIXELS {
        return Err(Error::TooManyPixels(pixels));
    }
    let output_size = reader
        .output_buffer_size()
        .ok_or(png::DecodingError::LimitsExceeded)?;
    let mut buffer = vec![0; output_size];
    let output = reader.next_frame(&mut buffer)?;
    if output.bit_depth != BitDepth::Eight {
        return Err(Error::UnsupportedColor);
    }
    let bytes = &buffer[..output.buffer_size()];
    let luminance = match output.color_type {
        ColorType::Grayscale => bytes.to_vec(),
        ColorType::GrayscaleAlpha => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pixel| blend_over_white(pixel[0], pixel[1]))
            .collect(),
        ColorType::Rgb => bytes
            .as_chunks::<3>()
            .0
            .iter()
            .map(|pixel| luma(pixel[0], pixel[1], pixel[2]))
            .collect(),
        ColorType::Rgba => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| blend_over_white(luma(pixel[0], pixel[1], pixel[2]), pixel[3]))
            .collect(),
        ColorType::Indexed => return Err(Error::UnsupportedColor),
    };
    let (width, height, luminance) = downsample_if_needed(width, height, luminance);
    Ok(GrayImage {
        source_width: reader.info().width,
        source_height: reader.info().height,
        width,
        height,
        luminance,
    })
}

fn downsample_if_needed(width: u32, height: u32, luminance: Vec<u8>) -> (u32, u32, Vec<u8>) {
    let (target_width, target_height) = downsample_dimensions(width, height);
    if (target_width, target_height) == (width, height) {
        return (width, height, luminance);
    }
    let mut scaled = Vec::with_capacity(target_width as usize * target_height as usize);
    for y in 0..target_height {
        let source_y_start =
            ((u64::from(y) * u64::from(height)) / u64::from(target_height)) as usize;
        let source_y_end =
            ((u64::from(y + 1) * u64::from(height)).div_ceil(u64::from(target_height))) as usize;
        for x in 0..target_width {
            let source_x_start =
                ((u64::from(x) * u64::from(width)) / u64::from(target_width)) as usize;
            let source_x_end =
                ((u64::from(x + 1) * u64::from(width)).div_ceil(u64::from(target_width))) as usize;
            let mut darkest = 255;
            for source_y in source_y_start..source_y_end.min(height as usize) {
                for source_x in source_x_start..source_x_end.min(width as usize) {
                    darkest = darkest.min(luminance[source_y * width as usize + source_x]);
                }
            }
            scaled.push(darkest);
        }
    }
    (target_width, target_height, scaled)
}

fn downsample_dimensions(width: u32, height: u32) -> (u32, u32) {
    let pixels = u64::from(width) * u64::from(height);
    if pixels <= MAX_IMAGE_PIXELS {
        return (width, height);
    }
    let scale = (MAX_IMAGE_PIXELS as f64 / pixels as f64).sqrt();
    (
        ((width as f64 * scale).floor() as u32).max(1),
        ((height as f64 * scale).floor() as u32).max(1),
    )
}

fn luma(red: u8, green: u8, blue: u8) -> u8 {
    ((u32::from(red) * 2126 + u32::from(green) * 7152 + u32::from(blue) * 722) / 10_000) as u8
}

fn blend_over_white(value: u8, alpha: u8) -> u8 {
    ((u32::from(value) * u32::from(alpha) + 255 * u32::from(255 - alpha)) / 255) as u8
}

#[cfg(test)]
mod tests;

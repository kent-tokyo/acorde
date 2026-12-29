use super::*;
use acorde_core::ScoreEngine;

fn write_png(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(ColorType::Grayscale);
    encoder.set_depth(BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    drop(writer);
    bytes
}

fn set_black(pixels: &mut [u8], width: u32, x: u32, y: u32) {
    pixels[y as usize * width as usize + x as usize] = 0;
}

fn synthetic_two_measure_whole_note_png() -> Vec<u8> {
    let (width, height) = (240, 100);
    let mut pixels = vec![255; width as usize * height as usize];
    for y in [30, 40, 50, 60, 70] {
        for x in 10..=230 {
            set_black(&mut pixels, width, x, y);
        }
    }
    for x in [10, 120, 230] {
        for y in 30..=70 {
            set_black(&mut pixels, width, x, y);
        }
    }
    for (center_x, center_y) in [(65, 55), (175, 55)] {
        for y in center_y - 3..=center_y + 3 {
            for x in center_x - 5..=center_x + 5 {
                let dx = x as i32 - center_x as i32;
                let dy = y as i32 - center_y as i32;
                if dx * dx * 2 + dy * dy * 5 <= 45 {
                    set_black(&mut pixels, width, x, y);
                }
            }
        }
    }
    write_png(width, height, &pixels)
}

fn encode(width: u32, height: u32, color: ColorType, data: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(color);
    encoder.set_depth(BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    drop(writer);
    bytes
}

/// A page saved as gray, gray with alpha, RGB or RGBA reads to the same luminance, so
/// recognition does not depend on the scanner's color mode. Transparent pixels are paper.
#[test]
fn every_png_color_mode_reads_to_the_same_page() {
    let gray = decode_png(&synthetic_two_measure_whole_note_png()).unwrap();
    let (width, height) = (gray.width, gray.height);
    let pixels = &gray.luminance;
    let gray_alpha: Vec<u8> = pixels.iter().flat_map(|&v| [v, 255]).collect();
    let rgb: Vec<u8> = pixels.iter().flat_map(|&v| [v, v, v]).collect();
    let rgba: Vec<u8> = pixels.iter().flat_map(|&v| [v, v, v, 255]).collect();
    let config = RecognitionConfig::default();
    let expected = recognize_png(&synthetic_two_measure_whole_note_png(), &config).unwrap();
    for (label, color, data) in [
        ("gray-alpha", ColorType::GrayscaleAlpha, gray_alpha),
        ("rgb", ColorType::Rgb, rgb),
        ("rgba", ColorType::Rgba, rgba),
    ] {
        let png = encode(width, height, color, &data);
        assert_eq!(decode_png(&png).unwrap().luminance, *pixels, "{label}");
        let report = recognize_png(&png, &config).unwrap();
        assert_eq!(
            format!("{:?}{:?}", report.systems, report.diagnostics),
            format!("{:?}{:?}", expected.systems, expected.diagnostics),
            "{label}"
        );
    }
    // A fully transparent black pixel is white paper; half-transparent black is mid gray.
    let png = encode(2, 1, ColorType::Rgba, &[0, 0, 0, 0, 0, 0, 0, 128]);
    assert_eq!(decode_png(&png).unwrap().luminance, [255, 127]);
}

/// A page above the analysis pixel budget is scaled down keeping its aspect ratio, and a
/// thin dark line survives because each scaled pixel keeps the darkest source pixel.
#[test]
fn oversized_pages_are_downsampled_keeping_dark_lines() {
    let (width, height) = (8_000, 2_001);
    let (scaled_width, scaled_height) = downsample_dimensions(width, height);
    assert!(u64::from(scaled_width) * u64::from(scaled_height) <= MAX_IMAGE_PIXELS);
    let ratio = f64::from(width) / f64::from(height);
    let scaled_ratio = f64::from(scaled_width) / f64::from(scaled_height);
    assert!(
        (ratio - scaled_ratio).abs() < 0.01,
        "{scaled_width}x{scaled_height}"
    );
    let mut luminance = vec![255; width as usize * height as usize];
    let line = 1_000;
    luminance[line * width as usize..(line + 1) * width as usize].fill(0);
    let (w, h, scaled) = downsample_if_needed(width, height, luminance);
    assert_eq!((w, h), (scaled_width, scaled_height));
    let dark_rows = (0..h as usize)
        .filter(|&row| {
            scaled[row * w as usize..(row + 1) * w as usize]
                .iter()
                .all(|&v| v == 0)
        })
        .count();
    assert!(dark_rows >= 1);
    assert!(scaled.iter().filter(|&&v| v == 255).count() > scaled.len() / 2);
    assert_eq!(downsample_dimensions(100, 100), (100, 100));
}

fn synthetic_quarter_note_png() -> Vec<u8> {
    let (width, height) = (240, 100);
    let mut pixels = vec![255; width as usize * height as usize];
    for y in [30, 40, 50, 60, 70] {
        for x in 10..=230 {
            set_black(&mut pixels, width, x, y);
        }
    }
    for x in [10, 230] {
        for y in 30..=70 {
            set_black(&mut pixels, width, x, y);
        }
    }
    for center_x in [45, 90, 135, 180] {
        for y in 52..=58 {
            for x in center_x - 5..=center_x + 5 {
                let dx = x as i32 - center_x as i32;
                let dy = y as i32 - 55;
                if dx * dx * 2 + dy * dy * 5 <= 45 {
                    set_black(&mut pixels, width, x, y);
                }
            }
        }
        for y in 24..=55 {
            set_black(&mut pixels, width, center_x + 4, y);
        }
    }
    write_png(width, height, &pixels)
}

fn synthetic_three_quarter_note_png() -> Vec<u8> {
    let (width, height) = (240, 100);
    let mut pixels = vec![255; width as usize * height as usize];
    for y in [30, 40, 50, 60, 70] {
        for x in 10..=230 {
            set_black(&mut pixels, width, x, y);
        }
    }
    for x in [10, 230] {
        for y in 30..=70 {
            set_black(&mut pixels, width, x, y);
        }
    }
    for center_x in [55, 120, 185] {
        for y in 52..=58 {
            for x in center_x - 5..=center_x + 5 {
                let dx = x as i32 - center_x as i32;
                let dy = y as i32 - 55;
                if dx * dx * 2 + dy * dy * 5 <= 45 {
                    set_black(&mut pixels, width, x, y);
                }
            }
        }
        for y in 24..=55 {
            set_black(&mut pixels, width, center_x + 4, y);
        }
    }
    write_png(width, height, &pixels)
}

fn synthetic_two_voice_quarter_note_png() -> Vec<u8> {
    let (width, height) = (240, 120);
    let mut pixels = vec![255; width as usize * height as usize];
    for y in [30, 40, 50, 60, 70] {
        for x in 10..=230 {
            set_black(&mut pixels, width, x, y);
        }
    }
    for x in [10, 230] {
        for y in 30..=70 {
            set_black(&mut pixels, width, x, y);
        }
    }
    for (centers, center_y, stem_x_offset, stem_range) in [
        ([35_u32, 75, 115, 155], 55_u32, 4_i32, 24..=55),
        ([55_u32, 95, 135, 175], 65_u32, -4_i32, 65..=96),
    ] {
        for center_x in centers {
            for y in center_y - 3..=center_y + 3 {
                for x in center_x - 5..=center_x + 5 {
                    let dx = x as i32 - center_x as i32;
                    let dy = y as i32 - center_y as i32;
                    if dx * dx * 2 + dy * dy * 5 <= 45 {
                        set_black(&mut pixels, width, x, y);
                    }
                }
            }
            let stem_x = center_x.saturating_add_signed(stem_x_offset);
            for y in stem_range.clone() {
                set_black(&mut pixels, width, stem_x, y);
            }
        }
    }
    write_png(width, height, &pixels)
}

fn synthetic_two_staff_png() -> Vec<u8> {
    let (width, height) = (240, 150);
    let mut pixels = vec![255; width as usize * height as usize];
    for line_start in [20, 85] {
        for offset in [0, 10, 20, 30, 40] {
            for x in 10..=230 {
                set_black(&mut pixels, width, x, line_start + offset);
            }
        }
        for x in [10, 120, 230] {
            for y in line_start..=line_start + 40 {
                set_black(&mut pixels, width, x, y);
            }
        }
        for (center_x, center_y) in [(65, line_start + 25), (175, line_start + 25)] {
            for y in center_y - 3..=center_y + 3 {
                for x in center_x - 5..=center_x + 5 {
                    let dx = x as i32 - center_x as i32;
                    let dy = y as i32 - center_y as i32;
                    if dx * dx * 2 + dy * dy * 5 <= 45 {
                        set_black(&mut pixels, width, x, y);
                    }
                }
            }
        }
    }
    write_png(width, height, &pixels)
}

fn synthetic_wide_two_staff_png() -> Vec<u8> {
    let (width, height) = (240, 220);
    let mut pixels = vec![255; width as usize * height as usize];
    for line_start in [20, 130] {
        for offset in [0, 10, 20, 30, 40] {
            for x in 10..=230 {
                set_black(&mut pixels, width, x, line_start + offset);
            }
        }
        for (center_x, center_y) in [(65, line_start + 25), (175, line_start + 25)] {
            for y in center_y - 3..=center_y + 3 {
                for x in center_x - 5..=center_x + 5 {
                    let dx = x as i32 - center_x as i32;
                    let dy = y as i32 - center_y as i32;
                    if dx * dx * 2 + dy * dy * 5 <= 45 {
                        set_black(&mut pixels, width, x, y);
                    }
                }
            }
        }
    }
    // Grand-staff barlines span the gap. Sequential rows intentionally do not (see below).
    for x in [10, 120, 230] {
        for y in 20..=170 {
            set_black(&mut pixels, width, x, y);
        }
    }
    write_png(width, height, &pixels)
}

fn synthetic_two_row_single_staff_png() -> Vec<u8> {
    let (width, height) = (240, 220);
    let mut pixels = vec![255; width as usize * height as usize];
    for line_start in [20, 130] {
        for offset in [0, 10, 20, 30, 40] {
            for x in 10..=230 {
                set_black(&mut pixels, width, x, line_start + offset);
            }
        }
        for x in [10, 120, 230] {
            for y in line_start..=line_start + 40 {
                set_black(&mut pixels, width, x, y);
            }
        }
        for (center_x, center_y) in [(65, line_start + 25), (175, line_start + 25)] {
            for y in center_y - 3..=center_y + 3 {
                for x in center_x - 5..=center_x + 5 {
                    let dx = x as i32 - center_x as i32;
                    let dy = y as i32 - center_y as i32;
                    if dx * dx * 2 + dy * dy * 5 <= 45 {
                        set_black(&mut pixels, width, x, y);
                    }
                }
            }
        }
    }
    write_png(width, height, &pixels)
}

#[test]
fn single_staff_whole_notes_become_a_reviewable_mscz_ready_plan() {
    let report = recognize_png(
        &synthetic_two_measure_whole_note_png(),
        &RecognitionConfig::default(),
    )
    .unwrap();
    assert_eq!(report.systems.len(), 1);
    assert_eq!(report.proposal.measures.len(), 2);
    let plan = report.command_plan(0.9);
    assert!(plan.is_ready(), "{:#?}", plan.diagnostics);
    let mut engine = ScoreEngine::new();
    engine.replace_score(report.draft);
    engine
        .batch_apply_labeled(plan.commands, "ApplyOMR")
        .unwrap();
    for measure in &engine.score.parts[0].staves[0].measures {
        assert_eq!(measure.voices[0].len(), 1);
        assert_eq!(measure.voices[0][0].duration, Duration::Whole);
    }
    let mscz = acorde_io::serialize_mscz(&engine.score).unwrap();
    let reparsed = acorde_io::parse_mscz(&mscz).unwrap();
    assert_eq!(reparsed.parts[0].staves[0].measures.len(), 2);
    assert!(
        reparsed.parts[0].staves[0]
            .measures
            .iter()
            .all(|measure| measure.voices[0][0].duration == Duration::Whole)
    );
}

#[test]
fn malformed_png_is_a_typed_error() {
    assert!(matches!(
        recognize_png(b"not a png", &RecognitionConfig::default()),
        Err(Error::Png(_))
    ));
}

#[test]
fn invalid_recognition_configuration_is_rejected_before_decoding() {
    let error = recognize_png(
        b"not a png",
        &RecognitionConfig {
            minimum_staff_line_coverage: 0.0,
            ..RecognitionConfig::default()
        },
    )
    .expect_err("invalid configuration must be rejected");
    assert!(matches!(error, Error::InvalidConfiguration(_)));
}

#[test]
fn oversized_source_dimensions_fit_the_working_pixel_budget() {
    let source = (4_000, 5_000);
    let target = downsample_dimensions(source.0, source.1);
    assert!(u64::from(target.0) * u64::from(target.1) <= MAX_IMAGE_PIXELS);
    assert!(target.0 < source.0);
    assert!(target.1 < source.1);
}

#[test]
fn four_stemmed_notes_fill_a_quarter_note_measure() {
    let report =
        recognize_png(&synthetic_quarter_note_png(), &RecognitionConfig::default()).unwrap();
    let plan = report.command_plan(0.9);
    assert!(plan.is_ready(), "{:#?}", plan.diagnostics);
    let mut engine = ScoreEngine::new();
    engine.replace_score(report.draft);
    engine
        .batch_apply_labeled(plan.commands, "ApplyOMR")
        .unwrap();
    let notes = &engine.score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes.len(), 4);
    assert!(notes.iter().all(|note| note.duration == Duration::Quarter));
}

#[test]
fn opposed_stems_become_two_complete_voices() {
    let report = recognize_png(
        &synthetic_two_voice_quarter_note_png(),
        &RecognitionConfig::default(),
    )
    .unwrap();
    let plan = report.command_plan(0.9);
    assert!(plan.is_ready(), "{:#?}", plan.diagnostics);
    assert_eq!(plan.commands.len(), 2);
    let mut engine = ScoreEngine::new();
    engine.replace_score(report.draft);
    engine
        .batch_apply_labeled(plan.commands, "ApplyOMR")
        .unwrap();
    let voices = &engine.score.parts[0].staves[0].measures[0].voices;
    assert!(voices[..2].iter().all(|voice| {
        voice.len() == 4 && voice.iter().all(|note| note.duration == Duration::Quarter)
    }));
}

#[test]
fn mixed_stem_directions_with_an_unclassified_note_are_not_proposed() {
    let system = DetectedStaffSystem {
        line_rows: [20, 30, 40, 50, 60],
        staff_space: 10.0,
        barlines: vec![0, 100],
        region: OmrRegion {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
    };
    let candidate = |stem_direction| NoteCandidate {
        x: 50.0,
        y: 40.0,
        region: system.region,
        duration: Duration::Quarter,
        stem_direction,
    };
    let image = GrayImage {
        source_width: 100,
        source_height: 100,
        width: 100,
        height: 100,
        luminance: vec![255; 10_000],
    };
    let (voices, ambiguous) = events_for_measure_voices(
        &[
            candidate(Some(StemDirection::Up)),
            candidate(Some(StemDirection::Down)),
            candidate(None),
        ],
        0,
        99,
        &system,
        &image,
        0.95,
    );
    assert!(ambiguous);
    assert!(voices.is_empty());
}

#[test]
fn aligned_two_staff_system_becomes_two_draft_staves() {
    let report = recognize_png(&synthetic_two_staff_png(), &RecognitionConfig::default()).unwrap();
    assert_eq!(report.systems.len(), 2);
    assert_eq!(report.draft.parts[0].staves.len(), 2);
    let plan = report.command_plan(0.9);
    assert!(plan.is_ready(), "{:#?}", plan.diagnostics);
    let mut engine = ScoreEngine::new();
    engine.replace_score(report.draft);
    engine
        .batch_apply_labeled(plan.commands, "ApplyOMR")
        .unwrap();
    assert!(engine.score.parts[0].staves.iter().all(|staff| {
        staff.measures.len() == 2
            && staff
                .measures
                .iter()
                .all(|measure| measure.voices[0][0].duration == Duration::Whole)
    }));
}

#[test]
fn connected_wide_grand_staff_becomes_two_draft_staves() {
    let report = recognize_png(
        &synthetic_wide_two_staff_png(),
        &RecognitionConfig::default(),
    )
    .unwrap();
    assert_eq!(report.systems.len(), 2);
    assert_eq!(report.draft.parts[0].staves.len(), 2);
    let plan = report.command_plan(0.9);
    assert!(plan.is_ready(), "{:#?}", plan.diagnostics);
}

#[test]
fn explicit_three_four_meter_accepts_three_quarter_notes() {
    let config = RecognitionConfig {
        time_signature: TimeSignature {
            numerator: 3,
            denominator: 4,
        },
        ..RecognitionConfig::default()
    };
    let report = recognize_png(&synthetic_three_quarter_note_png(), &config).unwrap();
    assert_eq!(report.draft.settings.time_signature, config.time_signature);
    assert!(report.command_plan(0.9).is_ready());
}

#[test]
fn successive_staff_rows_become_successive_measures() {
    let report = recognize_png(
        &synthetic_two_row_single_staff_png(),
        &RecognitionConfig::default(),
    )
    .unwrap();
    assert_eq!(report.systems.len(), 2);
    assert_eq!(report.draft.parts[0].staves.len(), 1);
    assert_eq!(report.draft.parts[0].staves[0].measures.len(), 4);
    let plan = report.command_plan(0.9);
    assert!(plan.is_ready(), "{:#?}", plan.diagnostics);
    let mut engine = ScoreEngine::new();
    engine.replace_score(report.draft);
    engine
        .batch_apply_labeled(plan.commands, "ApplyOMR")
        .unwrap();
    assert!(
        engine.score.parts[0].staves[0]
            .measures
            .iter()
            .all(|measure| measure.voices[0][0].duration == Duration::Whole)
    );
}

#[test]
fn no_staff_is_not_misrepresented_as_a_score() {
    let data = write_png(20, 20, &vec![255; 400]);
    assert!(matches!(
        recognize_png(&data, &RecognitionConfig::default()),
        Err(Error::NoStaff)
    ));
}

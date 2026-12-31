use super::*;

const WIDTH: usize = 1200;
const HEIGHT: usize = 900;
const SPACE: usize = 20;
const LEFT: usize = 80;
const RIGHT: usize = 1120;

struct Canvas(Vec<u8>);

impl Canvas {
    fn new() -> Self {
        Self(vec![235; WIDTH * HEIGHT])
    }

    fn fill(&mut self, x: usize, y: usize, width: usize, height: usize) {
        for row in y..(y + height).min(HEIGHT) {
            for column in x..(x + width).min(WIDTH) {
                self.0[row * WIDTH + column] = 20;
            }
        }
    }

    fn staff(&mut self, top: usize) {
        for line in 0..5 {
            self.fill(LEFT, top + line * SPACE, RIGHT - LEFT, 2);
        }
    }

    fn barlines(&mut self, xs: &[usize], top: usize, bottom: usize) {
        for &x in xs {
            self.fill(x, top, 3, bottom - top);
        }
    }

    /// Rotate so that lines fall towards the right by `degrees`, as a scan does.
    fn skewed(&self, degrees: f32) -> Vec<u8> {
        let gray = image::Gray {
            width: WIDTH,
            height: HEIGHT,
            pixels: self.0.clone(),
        };
        geometry::rotate(&gray, -degrees).pixels
    }
}

fn png_of(pixels: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("header");
        writer.write_image_data(pixels).expect("pixels");
    }
    bytes
}

/// A grand staff system above a single staff system.
fn page() -> Canvas {
    let mut canvas = Canvas::new();
    for top in [100, 240, 500] {
        canvas.staff(top);
    }
    canvas.barlines(&[LEFT, 400, 760, RIGHT - 3], 100, 322);
    canvas.barlines(&[LEFT, 600, RIGHT - 3], 500, 582);
    canvas
}

fn check(layout: &PageLayout) {
    let shape: Vec<usize> = layout.systems.iter().map(|s| s.staves.len()).collect();
    assert_eq!(shape, [2, 1]);
    let measures: Vec<usize> = layout
        .systems
        .iter()
        .map(PageSystem::measure_count)
        .collect();
    assert_eq!(measures, [3, 2]);
    for staff in layout.systems.iter().flat_map(|s| &s.staves) {
        assert!((staff.line_spacing - SPACE as f32).abs() < 1.5);
    }
}

#[test]
fn level_page_gives_systems_and_measures() {
    let layout = analyze_page(&png_of(&page().0)).expect("layout");
    assert!(layout.skew_degrees.abs() < 0.3);
    check(&layout);
}

#[test]
fn skewed_pages_are_straightened() {
    for degrees in [-4.0, 2.0, 5.0] {
        let layout = analyze_page(&png_of(&page().skewed(degrees))).expect("layout");
        assert!(
            (layout.skew_degrees - degrees).abs() < 0.3,
            "{degrees}: {}",
            layout.skew_degrees
        );
        check(&layout);
    }
}

#[test]
fn uneven_illumination_does_not_become_ink() {
    let mut pixels = page().0;
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let shade = (x * 110 / WIDTH) as u8;
            pixels[y * WIDTH + x] = pixels[y * WIDTH + x].saturating_sub(shade);
        }
    }
    check(&analyze_page(&png_of(&pixels)).expect("layout"));
}

#[test]
fn blank_and_broken_inputs_are_safe() {
    let blank = analyze_page(&png_of(&vec![255; WIDTH * HEIGHT])).expect("blank");
    assert!(blank.systems.is_empty());
    let black = analyze_page(&png_of(&vec![0; WIDTH * HEIGHT])).expect("black");
    assert!(black.systems.is_empty());
    assert!(analyze_page(&[]).is_err());
    assert!(analyze_page(&[0xFF, 0xD8, 0xFF, 0x00]).is_err());
    assert!(analyze_page(b"not an image").is_err());
}

#[test]
fn a_page_of_staves_becomes_a_draft_with_one_measure_per_bar() {
    let png = png_of(&page().0);
    let (draft, confidences) = read_pages_with_confidence(&[&png]).expect("draft");
    let measures = draft.score.parts[0].staves[0].measures.len();
    // Each system's silent lead (clef and signatures) is not counted as a measure.
    assert_eq!(measures, 3);
    // Empty staves hold no symbols to be sure of.
    assert!(confidences.is_empty());
    assert!(draft.doubts.is_empty());
    assert_eq!(
        read_pages(&[&png]).expect("draft").score.parts.len(),
        draft.score.parts.len()
    );
    assert!(matches!(
        read_pages(&[&png_of(&vec![255; WIDTH * HEIGHT])]),
        Err(Error::NoStaff)
    ));
}

#[test]
fn oversized_pages_are_box_averaged_and_bad_jpegs_are_typed_errors() {
    let (width, height) = (3000usize, 2000usize);
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width as u32, height as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("header");
        writer
            .write_image_data(&vec![200; width * height])
            .expect("pixels");
    }
    let gray = image::decode(&bytes).expect("decode");
    assert!((gray.width * gray.height) as u64 <= crate::MAX_IMAGE_PIXELS);
    assert_eq!(gray.pixels.len(), gray.width * gray.height);
    assert!(gray.pixels.iter().all(|&p| p == 200));
    assert!(matches!(
        image::decode(&[0xFF, 0xD8, 0xFF]),
        Err(Error::Jpeg(_))
    ));
    assert!(matches!(image::decode(&[]), Err(Error::Empty)));
    assert!(matches!(
        image::decode(&vec![0; crate::MAX_PNG_BYTES + 1]),
        Err(Error::TooLarge(_))
    ));
}

#[test]
fn a_jpeg_scan_is_read_like_a_png() {
    let layout = analyze_page(include_bytes!("testdata/staff.jpg")).expect("layout");
    assert_eq!(layout.systems.len(), 1);
    assert_eq!(layout.systems[0].staves.len(), 1);
    assert_eq!(layout.systems[0].measure_count(), 2);
}

#[test]
fn an_oversized_gray_image_is_averaged_down() {
    let (width, height) = (5000usize, 4000usize);
    let shrunk = image::shrink(image::Gray {
        width,
        height,
        pixels: vec![200; width * height],
    });
    assert!((shrunk.width * shrunk.height) as u64 <= crate::MAX_IMAGE_PIXELS);
    assert!(shrunk.width < width);
    assert!(shrunk.pixels.iter().all(|&p| p == 200));
}

#[test]
fn drawn_noteheads_are_read_as_notes_with_confidence() {
    let mut canvas = page();
    // Filled ellipses with up stems, one per beat of the first staff's second measure.
    for x in [450usize, 530, 610, 690] {
        for dy in -9i32..=9 {
            let half = (13.0 * (1.0 - (dy as f32 / 10.0).powi(2)).sqrt()) as usize;
            canvas.fill(x - half, (140 + dy) as usize, 2 * half, 1);
        }
        canvas.fill(x + 11, 80, 3, 60);
    }
    let (draft, confidences) = read_pages_with_confidence(&[&png_of(&canvas.0)]).expect("draft");
    let found: usize = draft.score.parts[0].staves[0]
        .measures
        .iter()
        .flat_map(|measure| &measure.voices[0])
        .filter(|note| !note.pitches.is_empty() && !note.is_rest)
        .count();
    assert_eq!(found, 4);
    assert!(
        confidences
            .iter()
            .all(|c| c.confidence > 0.0 && c.confidence <= 1.0)
    );
    assert_eq!(confidences.len(), 4);
}

#[test]
fn a_symbol_belongs_to_the_nearest_staff_it_hangs_on() {
    let staff_at = |top: f32| staff::Trace {
        points: vec![(0.0, top)],
        pitch: 10.0,
        left: 100,
        right: 500,
    };
    let traces = [staff_at(100.0), staff_at(300.0)];
    let mut binary = image::Binary {
        width: 600,
        height: 500,
        ink: vec![false; 600 * 500],
    };
    let symbol = |class, x, position| detect::Symbol {
        class,
        x,
        position,
        score: 0.9,
    };
    let keep = |binary: &image::Binary, s| belongs(binary, &traces, 0, &s);
    assert!(keep(&binary, symbol(0, 200.0, 4.0)));
    // Left of where the staff starts.
    assert!(!keep(&binary, symbol(0, 50.0, 4.0)));
    // Closer to the lower staff.
    assert!(!keep(&binary, symbol(0, 200.0, 36.0)));
    // A whole note far from the staff is usually text.
    assert!(!keep(&binary, symbol(2, 200.0, 16.0)));
    // A low note needs its ledger line.
    assert!(!keep(&binary, symbol(0, 200.0, 12.0)));
    for x in 185..216 {
        binary.ink[150 * 600 + x] = true;
    }
    assert!(keep(&binary, symbol(0, 200.0, 12.0)));
    // A dot has paper around it.
    assert!(keep(&binary, symbol(assemble::DOT, 300.0, 3.0)));
    for y in 100..130 {
        for x in 290..311 {
            binary.ink[y * 600 + x] = true;
        }
    }
    assert!(!keep(&binary, symbol(assemble::DOT, 300.0, 3.0)));
}

/// Draft assembly from hand-placed symbols, without the image and the network.
mod assembly {
    use super::super::assemble::{PageInput, StaffInput, SystemInput, score};
    use super::super::detect::Symbol;
    use super::super::staff::Trace;
    use super::super::{DoubtReason, Draft};
    use acorde_core::{Clef, Duration, Note, Step};

    const BLACK: usize = 0;
    const HALF: usize = 1;
    const WHOLE: usize = 2;
    const SHARP: usize = 3;
    const FLAT: usize = 4;
    const NATURAL: usize = 5;
    const REST_QUARTER: usize = 6;
    const REST_BLOCK: usize = 10;
    const G_CLEF: usize = 11;
    const F_CLEF: usize = 12;
    const C_CLEF: usize = 13;
    const FLAG_8: usize = 14;
    const FLAG_16: usize = 15;
    const DOT: usize = 16;
    const DIGIT: usize = 17;
    const COMMON: usize = 24;
    const BEAM_1: usize = 25;

    fn trace() -> Trace {
        Trace {
            points: vec![(0.0, 100.0), (2000.0, 100.0)],
            pitch: 20.0,
            left: 0,
            right: 2000,
        }
    }

    fn at(class: usize, x: f32, position: f32) -> Symbol {
        Symbol {
            class,
            x,
            position,
            score: 0.9,
        }
    }

    fn staff(trace: &Trace, mut symbols: Vec<Symbol>) -> StaffInput<'_> {
        symbols.sort_by(|a, b| a.x.total_cmp(&b.x));
        StaffInput { trace, symbols }
    }

    fn one_staff(trace: &Trace, symbols: Vec<Symbol>, measures: &[(f32, f32)]) -> Draft {
        let page = PageInput {
            systems: vec![SystemInput {
                staves: vec![staff(trace, symbols)],
                measures: measures.to_vec(),
            }],
        };
        score(&[page]).0
    }

    fn bar(draft: &Draft, part: usize, staff: usize, measure: usize) -> &[Note] {
        &draft.score.parts[part].staves[staff].measures[measure].voices[0]
    }

    fn lengths(notes: &[Note]) -> Vec<(Duration, u8, bool)> {
        notes
            .iter()
            .map(|n| (n.duration.clone(), n.dot_count, n.is_rest))
            .collect()
    }

    #[test]
    fn printed_signatures_clefs_and_accidentals_set_the_pitches() {
        let trace = trace();
        let draft = one_staff(
            &trace,
            vec![
                at(G_CLEF, 10.0, 6.0),
                at(SHARP, 40.0, 0.0),
                at(DIGIT + 3, 70.0, 2.0),
                at(DIGIT + 3, 70.0, 6.0),
                // F in G major, then F natural, which lasts for the bar.
                at(HALF, 150.0, 0.0),
                at(NATURAL, 270.0, 0.0),
                at(HALF, 300.0, 0.0),
                // The next bar starts again from the key.
                at(WHOLE, 500.0, 0.0),
                // A new clef and a flat in a later bar.
                at(F_CLEF, 710.0, 2.0),
                at(FLAT, 760.0, 4.0),
                at(WHOLE, 800.0, 4.0),
                at(C_CLEF, 910.0, 4.0),
                at(WHOLE, 1000.0, 4.0),
                at(C_CLEF, 1110.0, 2.0),
                at(WHOLE, 1200.0, 2.0),
            ],
            &[
                (0.0, 400.0),
                (400.0, 700.0),
                (700.0, 900.0),
                (900.0, 1100.0),
                (1100.0, 1300.0),
            ],
        );
        let pitch = |m: usize, n: usize| {
            let p = &bar(&draft, 0, 0, m)[n].pitches[0];
            (p.step.clone(), p.alter)
        };
        assert_eq!(pitch(0, 0), (Step::F, 1));
        assert_eq!(pitch(0, 1), (Step::F, 0));
        assert_eq!(pitch(1, 0), (Step::F, 1));
        assert_eq!(pitch(2, 0).1, -1);
        let measures = &draft.score.parts[0].staves[0].measures;
        assert_eq!(measures[2].clef, Some(Clef::Bass));
        assert_eq!(measures[3].clef, Some(Clef::Alto));
        assert_eq!(measures[4].clef, Some(Clef::Tenor));
        assert_eq!(draft.score.settings.key_signature.fifths, 1);
    }

    #[test]
    fn flags_beams_dots_chords_and_rests_give_the_lengths() {
        let trace = trace();
        let draft = one_staff(
            &trace,
            vec![
                at(COMMON, 40.0, 4.0),
                // Dotted quarter chord, then a flagged eighth.
                at(BLACK, 100.0, 4.0),
                at(BLACK, 110.0, 5.0),
                at(DOT, 135.0, 3.0),
                at(BLACK, 200.0, 4.0),
                at(FLAG_8, 215.0, 0.0),
                // Two beamed eighths, stems up.
                at(BLACK, 300.0, 6.0),
                at(BEAM_1, 311.0, -1.0),
                at(BLACK, 370.0, 6.0),
                at(BEAM_1, 381.0, -1.0),
                // A quarter rest closes the bar.
                at(REST_QUARTER, 450.0, 4.0),
                // Sixteenths by flag and by two beams, stems down, then shorter rests.
                at(BLACK, 600.0, 2.0),
                at(FLAG_16, 610.0, 2.0),
                at(BLACK, 660.0, 2.0),
                at(BEAM_1 + 1, 649.0, 9.0),
                at(8, 700.0, 4.0),
                at(9, 730.0, 4.0),
                at(9, 760.0, 4.0),
                at(7, 790.0, 4.0),
                at(DOT, 815.0, 3.0),
                at(REST_BLOCK, 850.0, 3.5),
                // A rest that fills its bar.
                at(REST_BLOCK, 1000.0, 2.0),
            ],
            &[(0.0, 500.0), (500.0, 900.0), (900.0, 1100.0)],
        );
        use Duration::{Eighth, Half, Quarter, Sixteenth, Whole};
        assert_eq!(
            lengths(bar(&draft, 0, 0, 0)),
            [
                (Quarter, 1, false),
                (Eighth, 0, false),
                (Eighth, 0, false),
                (Eighth, 0, false),
                (Quarter, 0, true),
            ]
        );
        assert_eq!(bar(&draft, 0, 0, 0)[0].pitches.len(), 2);
        assert_eq!(bar(&draft, 0, 0, 0)[2].stem_up, Some(true));
        let second = lengths(bar(&draft, 0, 0, 1));
        assert_eq!(second[0], (Sixteenth, 0, false));
        assert_eq!(second[1], (Sixteenth, 0, false));
        assert!(second.contains(&(Half, 0, true)), "{second:?}");
        assert_eq!(lengths(bar(&draft, 0, 0, 2)), [(Whole, 0, true)]);
    }

    #[test]
    fn a_meter_is_read_from_the_bars_when_none_is_printed() {
        let trace = trace();
        let symbols = vec![
            at(BLACK, 100.0, 4.0),
            at(BLACK, 200.0, 4.0),
            at(BLACK, 300.0, 4.0),
            at(HALF, 500.0, 4.0),
            at(BLACK, 600.0, 4.0),
            // Too long for three beats: the last note is cut to what is left.
            at(HALF, 800.0, 4.0),
            at(HALF, 900.0, 4.0),
        ];
        let draft = one_staff(
            &trace,
            symbols,
            &[(0.0, 400.0), (400.0, 700.0), (700.0, 1000.0)],
        );
        assert_eq!(draft.score.settings.time_signature.numerator, 3);
        assert_eq!(bar(&draft, 0, 0, 2).len(), 2);
        assert!(!draft.doubts.is_empty());
    }

    #[test]
    fn hidden_staves_and_an_empty_lead_bar_keep_each_part_in_place() {
        let trace = trace();
        let full = SystemInput {
            staves: vec![
                staff(
                    &trace,
                    vec![
                        at(G_CLEF, 10.0, 6.0),
                        at(DIGIT + 1, 60.0, 2.0),
                        at(DIGIT + 3, 60.0, 6.0),
                        at(HALF, 200.0, 4.0),
                    ],
                ),
                staff(&trace, vec![at(G_CLEF, 10.0, 6.0), at(HALF, 200.0, 4.0)]),
                staff(&trace, vec![at(F_CLEF, 10.0, 2.0), at(HALF, 200.0, 4.0)]),
            ],
            // Only a clef and a signature stand before the first barline.
            measures: vec![(0.0, 100.0), (100.0, 400.0)],
        };
        let reduced = SystemInput {
            staves: vec![staff(
                &trace,
                vec![
                    at(F_CLEF, 10.0, 2.0),
                    at(FLAT, 40.0, 4.0),
                    // A new meter, three digits wide at most two are read.
                    at(DIGIT + 2, 70.0, 2.0),
                    at(DIGIT + 3, 70.0, 6.0),
                    at(HALF, 200.0, 4.0),
                    at(DOT, 230.0, 3.0),
                ],
            )],
            measures: vec![(0.0, 400.0)],
        };
        let page = PageInput {
            systems: vec![full, reduced],
        };
        let (draft, confidences) = score(&[page]);
        assert_eq!(draft.score.parts.len(), 3);
        let bass = &draft.score.parts[2].staves[0];
        assert_eq!(bass.measures.len(), 2);
        assert_eq!(bass.clef, Clef::Bass);
        assert_eq!(bass.measures[1].voices[0][0].dot_count, 1);
        assert!(bass.measures[1].key_sig.is_some());
        assert!(bass.measures[1].time_sig.is_some());
        assert!(
            confidences
                .iter()
                .any(|c| c.note.part == 2 && c.note.measure == 1)
        );
        assert!(draft.doubts.iter().all(|d| d.reason != DoubtReason::Long));
    }

    #[test]
    fn two_staves_make_one_piano_part() {
        let trace = trace();
        let page = PageInput {
            systems: vec![SystemInput {
                staves: vec![
                    staff(&trace, vec![at(WHOLE, 100.0, 4.0)]),
                    staff(&trace, vec![at(BLACK, 100.0, 4.0), at(BLACK, 200.0, 4.0)]),
                ],
                measures: vec![(0.0, 400.0)],
            }],
        };
        let (draft, confidences) = score(&[page]);
        assert_eq!(draft.score.parts.len(), 1);
        assert_eq!(draft.score.parts[0].staves.len(), 2);
        assert!(confidences.iter().any(|c| c.note.staff == 1));
    }
}

/// A filled oval about one staff space high.
fn head(canvas: &mut Canvas, x: usize, y: usize) {
    for dy in -9i32..=9 {
        for dx in -12i32..=12 {
            if (dx * dx) as f32 / 144.0 + (dy * dy) as f32 / 81.0 <= 1.0 {
                canvas.fill((x as i32 + dx) as usize, (y as i32 + dy) as usize, 1, 1);
            }
        }
    }
}

#[test]
fn drawn_pages_are_read_into_a_draft_with_one_bar_per_measure() {
    let mut canvas = page();
    for x in [200, 300, 500, 850] {
        head(&mut canvas, x, 140);
        canvas.fill(x + 10, 70, 3, 70);
        head(&mut canvas, x, 540);
        canvas.fill(x + 10, 470, 3, 70);
    }
    let png = png_of(&canvas.0);
    let (draft, confidences) = read_pages_with_confidence(&[&png, &png]).expect("read");
    let measures = draft.score.parts[0].staves[0].measures.len();
    assert_eq!(measures, 10);
    assert!(
        confidences
            .iter()
            .all(|c| (0.0..=1.0).contains(&c.confidence))
    );
    assert_eq!(
        read_pages(&[&png]).expect("read").score.parts[0].staves[0]
            .measures
            .len(),
        5
    );
}

#[test]
fn blank_and_unreadable_pages_are_refused() {
    let blank = png_of(&Canvas::new().0);
    assert!(matches!(read_pages(&[&blank]), Err(Error::NoStaff)));
    assert!(matches!(analyze_page(&[]), Err(Error::Empty)));
    assert!(matches!(
        analyze_page(&[0xFF, 0xD8, 0, 0]),
        Err(Error::Jpeg(_))
    ));
}

#[test]
fn an_oversized_page_is_shrunk_before_it_is_read() {
    let side = 4500usize;
    let pixels = vec![235u8; side * side];
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, side as u32, side as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("header");
        writer.write_image_data(&pixels).expect("pixels");
    }
    let gray = image::decode(&bytes).expect("decode");
    assert!(gray.width < side && gray.width * gray.height == gray.pixels.len());
}

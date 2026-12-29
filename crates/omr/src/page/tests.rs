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

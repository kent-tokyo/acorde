//! Reading SVG path data. Used with and without measured print.

#[cfg(feature = "font-metrics")]
pub(crate) fn numbers(text: &str) -> Vec<f32> {
    let mut values = Vec::new();
    read_numbers(text, &mut values);
    values
}

/// Append the numbers in `text` to `values`.
fn read_numbers(text: &str, values: &mut Vec<f32>) {
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let start = index;
        let c = bytes[index];
        if c == b'-' || c == b'+' || c == b'.' || c.is_ascii_digit() {
            index += 1;
            let mut seen_dot = c == b'.';
            let mut mantissa = u32::from(c.wrapping_sub(b'0'));
            let mut digits = u32::from(c.is_ascii_digit());
            if digits == 0 {
                mantissa = 0;
            }
            let mut decimals = 0;
            let mut exponent = false;
            while index < bytes.len() {
                let d = bytes[index];
                if d.is_ascii_digit() {
                    index += 1;
                    digits += 1;
                    if digits <= EXACT_DIGITS {
                        mantissa = mantissa * 10 + u32::from(d - b'0');
                        decimals += u32::from(seen_dot);
                    }
                } else if d == b'.' && !seen_dot {
                    seen_dot = true;
                    index += 1;
                } else if (d == b'e' || d == b'E') && index + 1 < bytes.len() {
                    exponent = true;
                    index += 1;
                    if bytes[index] == b'-' || bytes[index] == b'+' {
                        index += 1;
                    }
                } else {
                    break;
                }
            }
            if !exponent && (1..=EXACT_DIGITS).contains(&digits) {
                // Both operands are exact, so the one division rounds correctly: the same
                // value `str::parse` gives, without its cost.
                let value = mantissa as f32 / POWERS[decimals as usize];
                values.push(if c == b'-' { -value } else { value });
            } else if let Ok(value) = text[start..index].parse::<f32>() {
                values.push(value);
            }
        } else {
            index += 1;
        }
    }
}

/// Digits whose integer value an `f32` always holds exactly.
const EXACT_DIGITS: u32 = 7;
const POWERS: [f32; 8] = [1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7];

/// Control points of a path. Curves lie inside the hull of their control points,
/// and each arc is padded by its radii, so the box is conservative.
pub(crate) fn path_points(d: &str) -> Vec<(f32, f32, f32)> {
    let mut points = Vec::new();
    // The arguments of one command at a time.
    let mut args = Vec::new();
    let bytes = d.as_bytes();
    let is_command = |b: &u8| b.is_ascii_alphabetic() && *b != b'e' && *b != b'E';
    let mut next = bytes.iter().position(is_command);
    let (mut x, mut y) = (0.0_f32, 0.0_f32);
    let (mut sx, mut sy) = (0.0_f32, 0.0_f32);
    while let Some(at) = next {
        let command = char::from(bytes[at]);
        next = bytes[at + 1..]
            .iter()
            .position(is_command)
            .map(|offset| at + 1 + offset);
        args.clear();
        read_numbers(&d[at + 1..next.unwrap_or(d.len())], &mut args);
        let relative = command.is_ascii_lowercase();
        match command.to_ascii_uppercase() {
            'M' | 'L' | 'T' => {
                for (n, pair) in args.as_chunks::<2>().0.iter().enumerate() {
                    let (bx, by) = if relative { (x, y) } else { (0.0, 0.0) };
                    x = bx + pair[0];
                    y = by + pair[1];
                    if n == 0 && command.eq_ignore_ascii_case(&'M') {
                        sx = x;
                        sy = y;
                    }
                    points.push((x, y, 0.0));
                }
            }
            'H' => {
                for &v in &args {
                    x = if relative { x + v } else { v };
                    points.push((x, y, 0.0));
                }
            }
            'V' => {
                for &v in &args {
                    y = if relative { y + v } else { v };
                    points.push((x, y, 0.0));
                }
            }
            'C' | 'S' | 'Q' => {
                let size = match command.to_ascii_uppercase() {
                    'C' => 6,
                    _ => 4,
                };
                for chunk in args.chunks_exact(size) {
                    let (bx, by) = if relative { (x, y) } else { (0.0, 0.0) };
                    for pair in chunk.as_chunks::<2>().0 {
                        points.push((bx + pair[0], by + pair[1], 0.0));
                    }
                    x = bx + chunk[size - 2];
                    y = by + chunk[size - 1];
                }
            }
            'A' => {
                for chunk in args.as_chunks::<7>().0 {
                    let (bx, by) = if relative { (x, y) } else { (0.0, 0.0) };
                    let radius = chunk[0].abs().max(chunk[1].abs());
                    points.push((x, y, radius));
                    x = bx + chunk[5];
                    y = by + chunk[6];
                    points.push((x, y, radius));
                }
            }
            'Z' => {
                x = sx;
                y = sy;
            }
            _ => {}
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_the_same_values_as_str_parse() {
        let mut texts = Vec::new();
        for n in 0..200_000_u32 {
            let spread = n.wrapping_mul(2_654_435_761);
            for scale in [1, 10, 100, 1000] {
                let value = spread % 3_000_000;
                texts.push(format!("-{}.{:0w$}", value / scale, value % scale, w = 2));
            }
            texts.push(format!("{}.{}", spread % 100_000, spread % 997));
        }
        for text in [
            "0",
            "-0",
            ".5",
            "-.5",
            "+3.",
            "1e3",
            "-2.5E-2",
            "123456789.25",
            "0000001.5",
        ] {
            texts.push(text.to_string());
        }
        for text in texts {
            let expected: f32 = text.parse().expect("number");
            let mut read = Vec::new();
            read_numbers(&text, &mut read);
            assert_eq!(read.len(), 1, "{text}");
            assert_eq!(read[0].to_bits(), expected.to_bits(), "{text}");
        }
        let mut read = Vec::new();
        read_numbers("- . + -.", &mut read);
        assert!(read.is_empty());
    }
}

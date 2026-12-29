//! Reading SVG path data. Used with and without measured print.

pub(crate) fn numbers(text: &str) -> Vec<f32> {
    let mut values = Vec::new();
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let start = index;
        let c = bytes[index];
        if c == b'-' || c == b'+' || c == b'.' || c.is_ascii_digit() {
            index += 1;
            let mut seen_dot = c == b'.';
            while index < bytes.len() {
                let d = bytes[index];
                if d.is_ascii_digit() {
                    index += 1;
                } else if d == b'.' && !seen_dot {
                    seen_dot = true;
                    index += 1;
                } else if (d == b'e' || d == b'E') && index + 1 < bytes.len() {
                    index += 1;
                    if bytes[index] == b'-' || bytes[index] == b'+' {
                        index += 1;
                    }
                } else {
                    break;
                }
            }
            if let Ok(value) = text[start..index].parse::<f32>() {
                values.push(value);
            }
        } else {
            index += 1;
        }
    }
    values
}

/// Control points of a path. Curves lie inside the hull of their control points,
/// and each arc is padded by its radii, so the box is conservative.
pub(crate) fn path_points(d: &str) -> Vec<(f32, f32, f32)> {
    let mut points = Vec::new();
    let mut tokens: Vec<(char, Vec<f32>)> = Vec::new();
    let mut start = None;
    for (index, c) in d.char_indices() {
        if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
            if let Some((command, from)) = start {
                tokens.push((command, numbers(&d[from..index])));
            }
            start = Some((c, index + c.len_utf8()));
        }
    }
    if let Some((command, from)) = start {
        tokens.push((command, numbers(&d[from..])));
    }
    let (mut x, mut y) = (0.0_f32, 0.0_f32);
    let (mut sx, mut sy) = (0.0_f32, 0.0_f32);
    for (command, args) in tokens {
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

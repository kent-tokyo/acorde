//! Reading the renderer's compact outline paths: moves are absolute, lines and curves are
//! relative and repeated commands are left out.

use std::fmt::Write;

/// `svg` with every such path written as absolute `M x,y C x,y x,y x,y Z`, which is what
/// tests that measure ink read.
pub fn absolute_paths(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(start) = rest.find(" d=\"") {
        let data = &rest[start + 4..];
        let end = data.find('"').unwrap_or(data.len());
        out.push_str(&rest[..start + 4]);
        let d = &data[..end];
        if d.contains(['c', 'l']) {
            absolute(&mut out, d);
        } else {
            out.push_str(d);
        }
        rest = &data[end..];
    }
    out.push_str(rest);
    out
}

fn numbers(text: &str) -> Vec<f64> {
    let (mut values, mut from) = (Vec::new(), 0);
    let bytes = text.as_bytes();
    for at in 1..=bytes.len() {
        let ends = at == bytes.len()
            || matches!(bytes[at], b' ' | b',' | b'-')
            || (bytes[at] == b'.' && text[from..at].contains('.'));
        if ends {
            let piece = text[from..at].trim_matches([' ', ',']);
            if !piece.is_empty() {
                values.push(piece.parse().unwrap());
            }
            from = at;
        }
    }
    values
}

fn absolute(out: &mut String, d: &str) {
    let (mut current, mut start) = ((0.0, 0.0), (0.0, 0.0));
    let mut rest = d;
    let mut first = true;
    while let Some(command) = rest.chars().next() {
        let end = rest[1..]
            .find(|c: char| c.is_ascii_alphabetic())
            .map_or(rest.len(), |at| at + 1);
        let values = numbers(&rest[1..end]);
        let mut put = |out: &mut String, letter: char, points: &[(f64, f64)]| {
            if !first {
                out.push(' ');
            }
            first = false;
            out.push(letter);
            for (x, y) in points {
                let _ = write!(out, " {x:.2},{y:.2}");
            }
        };
        match command {
            'M' => {
                current = (values[0], values[1]);
                start = current;
                put(out, 'M', &[current]);
            }
            'l' => {
                for pair in values.chunks(2) {
                    current = (current.0 + pair[0], current.1 + pair[1]);
                    put(out, 'L', &[current]);
                }
            }
            'c' => {
                for six in values.chunks(6) {
                    let points: Vec<_> = six
                        .chunks(2)
                        .map(|p| (current.0 + p[0], current.1 + p[1]))
                        .collect();
                    current = points[2];
                    put(out, 'C', &points);
                }
            }
            'Z' | 'z' => {
                current = start;
                put(out, 'Z', &[]);
            }
            other => {
                // Not an outline: keep it as it is.
                out.push_str(&rest[..end]);
                let _ = other;
            }
        }
        rest = &rest[end..];
    }
}

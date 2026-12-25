//! Reading the parts of a figure: brackets, front alteration, numeral and quality.

use super::*;

/// Remove every `[noN]` run; the first one supplies the omitted chord steps.
pub(super) fn take_omitted(working: &mut String) -> Vec<i32> {
    // `(\[(no[1-9]+)+]\s*)+`: the first run supplies the steps; every run is removed.
    let mut omitted = Vec::new();
    let mut first_run = true;
    let mut kept = String::new();
    let chars_now: Vec<char> = working.chars().collect();
    let mut i = 0;
    while i < chars_now.len() {
        let mut j = i;
        let mut steps = Vec::new();
        while let Some((len, numbers)) = omitted_group_at(&chars_now[j..]) {
            j += len;
            steps.extend(numbers);
        }
        if j > i {
            if first_run {
                omitted = steps;
                first_run = false;
            }
            i = j;
        } else {
            kept.push(chars_now[i]);
            i += 1;
        }
    }
    *working = kept;
    omitted
}

/// Remove the `[addN]` groups, returning (alteration, step) pairs.
pub(super) fn take_added(working: &mut String) -> Vec<(i32, i32)> {
    // [addN] with an optional alteration.
    let mut added = Vec::new();
    while let Some(start) = working.find("[add") {
        let tail = &working[start + 4..];
        let accidental: String = match tail.chars().next() {
            Some(c @ ('b' | '-' | '#')) => tail.chars().take_while(|&x| x == c).collect(),
            _ => String::new(),
        };
        let after = &tail[accidental.len()..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() || !after[digits.len()..].starts_with(']') {
            break;
        }
        let alteration = if accidental.contains('#') {
            accidental.len() as i32
        } else {
            -(accidental.len() as i32)
        };
        added.push((alteration, digits.parse::<i32>().unwrap_or(0)));
        let end = start + 4 + accidental.len() + digits.len() + 1;
        *working = format!("{}{}", &working[..start], &working[end..]);
    }
    added
}

/// Remove the bracketed alterations of chord steps, returning (alteration, step) pairs.
pub(super) fn take_bracketed(working: &mut String) -> Vec<(i32, i32)> {
    // [#5], [b3] alterations of chord steps.
    let mut bracketed: Vec<(i32, i32)> = Vec::new();
    let mut search = 0;
    while let Some(found) = working[search..].find('[') {
        let start = search + found;
        let tail = &working[start + 1..];
        let accidental: String = match tail.chars().next() {
            Some(c @ ('b' | '-' | '#')) => tail.chars().take_while(|&x| x == c).collect(),
            _ => String::new(),
        };
        let after = &tail[accidental.len()..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        if accidental.is_empty() || digits.is_empty() || !after[digits.len()..].starts_with(']') {
            search = start + 1;
            continue;
        }
        let alteration = if accidental.contains('#') {
            accidental.len() as i32
        } else {
            -(accidental.len() as i32)
        };
        bracketed.push((alteration, digits.parse::<i32>().unwrap_or(0)));
        let end = start + 1 + accidental.len() + digits.len() + 1;
        *working = format!("{}{}", &working[..start], &working[end..]);
        search = start;
    }
    bracketed
}

/// Remove the leading flats or sharps, returning their signed count.
pub(super) fn take_front_alteration(working: &mut String) -> Result<i32, RomanFigureError> {
    // Front alteration: `^(b+|-+|#+)`.
    let mut front = 0;
    if let Some(c) = working
        .chars()
        .next()
        .filter(|c| matches!(c, 'b' | '-' | '#'))
    {
        let count = working.chars().take_while(|&x| x == c).count();
        let alteration = if c == '#' {
            count as i32
        } else {
            -(count as i32)
        };
        if count > 4 {
            return Err(RomanFigureError::UnsupportedModifier);
        }
        front = alteration;
        *working = working[count..].to_string();
    }
    Ok(front)
}

/// Read the roman numeral or augmented-sixth name, returning the scale degree and the name.
pub(super) fn take_numeral(
    working: &mut String,
    scale: &mut SpelledKey,
    secondary_key: &mut Option<SpelledKey>,
    front_alter: &mut i32,
    bracketed: &mut Vec<(i32, i32)>,
) -> Result<(i32, String), RomanFigureError> {
    let working_chars: Vec<char> = working.chars().collect();
    let scale_degree;
    let alone;
    if let Some((aug6, _)) = aug6_at(&working_chars) {
        if !scale.minor {
            scale.minor = true;
            if let Some(secondary) = secondary_key.as_mut() {
                secondary.minor = true;
            }
        }
        scale_degree = if matches!(aug6, "It" | "Ger") { 4 } else { 2 };
        if matches!(aug6, "It" | "Ger" | "Sw") {
            *front_alter = 1;
        }
        *working = remove_all(working, |s| aug6_at(s).map(|(_, len)| len));
        // `(\d)/(\d)` → `\1\2`
        let c: Vec<char> = working.chars().collect();
        let mut joined = String::new();
        for (i, &ch) in c.iter().enumerate() {
            let between_digits = ch == '/'
                && i > 0
                && c[i - 1].is_ascii_digit()
                && c.get(i + 1).is_some_and(char::is_ascii_digit);
            if !between_digits {
                joined.push(ch);
            }
        }
        *working = joined;
        let default = match aug6 {
            "It" => "6",
            "Fr" => "43",
            "Ger" => "65",
            _ => "43",
        };
        let first = working.chars().next();
        if !first.is_some_and(|c| c.is_ascii_digit()) {
            *working = format!("{default}{working}");
        } else if aug6 != "It"
            && first == Some('6')
            && !working.chars().nth(1).is_some_and(|c| c.is_ascii_digit())
        {
            *working = format!("{default}{}", &working[1..]);
        }
        alone = aug6.to_string();
        if aug6 != "Fr" {
            bracketed.push((1, 1));
        }
        if matches!(aug6, "Fr" | "Sw") {
            bracketed.push((1, 3));
        }
    } else {
        let len = roman_alone_at(&working_chars).ok_or(RomanFigureError::NoRomanNumeral)?;
        alone = working_chars[..len].iter().collect::<String>();
        scale_degree = from_roman(&alone);
        if scale_degree == 0 {
            // An `N` after an alteration (`bN6`) is not read as the Neapolitan.
            return Err(RomanFigureError::NoRomanNumeral);
        }
        *working = remove_all(working, roman_alone_at);
    }
    Ok((scale_degree, alone))
}

/// Remove the quality sign and return the quality it (or the numeral's case) implies.
pub(super) fn take_quality(working: &mut String, alone: &str) -> Result<Quality, RomanFigureError> {
    // Implied quality.
    let mut quality = Quality::Unspecified;
    if let Some(rest) = working
        .strip_prefix('o')
        .or_else(|| working.strip_prefix('°'))
    {
        *working = rest.to_string();
        quality = Quality::Diminished;
    } else if let Some(rest) = working.strip_prefix("/o") {
        *working = rest.to_string();
        quality = Quality::HalfDiminished;
    } else if let Some(rest) = working.strip_prefix('ø') {
        *working = rest.to_string();
        quality = Quality::HalfDiminished;
    } else if let Some(rest) = working.strip_prefix('+') {
        *working = rest.to_string();
        quality = Quality::Augmented;
    } else if working.contains('d') {
        let found = working.rmatch_indices('d').find_map(|(i, _)| {
            let tail = &working[i + 1..];
            ["7", "65", "6/5", "43", "4/3", "42", "4/2", "2"]
                .contains(&tail)
                .then(|| format!("{}{tail}", &working[..i]))
        });
        *working = found.ok_or(RomanFigureError::InvalidDominantSeventh)?;
        quality = Quality::DominantSeventh;
    } else if alone.to_uppercase() == alone {
        quality = Quality::Major;
    } else if alone.to_lowercase() == alone {
        quality = Quality::Minor;
    }
    Ok(quality)
}

//! Realizing a Roman numeral figure (`V65/V`, `It6`, `viio7`, `bVI`,
//! `I[add6]`) in a key as pitches, as music21's `roman.RomanNumeral(figure,
//! key).pitches` does with its default settings.

use crate::chord_identity::{
    STEPS, SpelledChord, SpelledKey, diatonic_number, pitch_name, semitone, step_index,
};
use acorde_core::Pitch;
use serde::{Deserialize, Serialize};

/// Why a figure cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RomanFigureError {
    /// A character outside letters, digits and `#+-/[]o°ø`.
    InvalidCharacter,
    /// No Roman numeral or augmented-sixth name where one should start.
    NoRomanNumeral,
    /// A `d` (dominant seventh) not followed by `7`, `65`, `43`, `42` or `2`.
    InvalidDominantSeventh,
    /// A figure such as `6#4#` with more than one number or modifier per part.
    InvalidNotation,
    /// A figure accidental music21 cannot read (`o7`, `bbbb5`, `#-5`), or
    /// an accidental beyond quadruple.
    UnsupportedModifier,
    /// The figure leaves no pitch.
    NoPitches,
}

impl std::fmt::Display for RomanFigureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::InvalidCharacter => "invalid character in Roman numeral figure",
            Self::NoRomanNumeral => "no Roman numeral found in figure",
            Self::InvalidDominantSeventh => "a `d` must be followed by 7, 65, 43, 42 or 2",
            Self::InvalidNotation => "invalid figured-bass notation in figure",
            Self::UnsupportedModifier => "unsupported figure accidental",
            Self::NoPitches => "figure leaves no pitches",
        };
        f.write_str(text)
    }
}

impl std::error::Error for RomanFigureError {}

/// A Roman numeral figure realized in a key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RomanNumeralChord {
    pub figure: String,
    pub key: SpelledKey,
    /// Scale degree of the root in the key it is read in (the secondary key
    /// for `V/V`), 1–7.
    pub scale_degree: u8,
    /// The numeral with its alteration (`bVI`, `#vii`, `Ger`), as music21's
    /// `romanNumeral`.
    pub roman_numeral: String,
    /// Pitches from the bass up, in music21's octaves (tonic at octave 4).
    pub pitches: Vec<Pitch>,
    pub root: Pitch,
    /// The key a secondary figure is read in (`G major` for `V/V` in C).
    pub secondary_key: Option<SpelledKey>,
}

impl RomanNumeralChord {
    /// The realized pitches as a chord.
    pub fn chord(&self) -> SpelledChord {
        SpelledChord::new(self.pitches.clone())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quality {
    Unspecified,
    Major,
    Minor,
    Diminished,
    HalfDiminished,
    Augmented,
    DominantSeventh,
}

impl Quality {
    fn semitones(self) -> &'static [i32] {
        match self {
            Quality::Major => &[4, 7],
            Quality::Minor => &[3, 7],
            Quality::Diminished => &[3, 6, 9],
            Quality::HalfDiminished => &[3, 6, 10],
            Quality::Augmented => &[4, 8],
            Quality::DominantSeventh => &[4, 7, 10],
            Quality::Unspecified => &[],
        }
    }
}

const FIGURES_IMPLYING_ROOT: &[&[i32]] = &[
    &[6],
    &[6, 3],
    &[6, 4],
    &[6, 5, 3],
    &[6, 5],
    &[6, 4, 3],
    &[4, 3],
    &[6, 4, 2],
    &[4, 2],
    &[2],
    &[7, 6, 5, 3],
    &[6, 5, 4, 3],
    &[6, 4, 3, 2],
    &[7, 5, 3, 2],
    &[9, 7, 6, 5, 3],
    &[7, 6, 5, 4, 3],
    &[9, 6, 5, 4, 3],
    &[9, 7, 6, 4, 3],
    &[7, 6, 5, 4, 2],
];

/// Reads a Roman numeral figure in a key and gives its pitches, as music21's
/// `RomanNumeral(figure, key)` does: inversion figures (`6`, `64`, `65`,
/// `43`, `42`), qualities (`o`, `ø`, `+`, `d7`), front alterations (`bVI`),
/// secondary numerals (`V7/V`, `viio7/V/V`), augmented sixths (`It6`,
/// `Ger65`, `Fr43`, `Sw43`), the Neapolitan (`N6`), `Cad64`, figured-bass
/// alterations (`V7b9`, `V[b5]`), `[addN]` and `[noN]`. In minor, `vi` and
/// `vii` with a minor or diminished quality are read on the raised degree.
pub fn roman_numeral_chord(
    figure: &str,
    key: &SpelledKey,
) -> Result<RomanNumeralChord, RomanFigureError> {
    roman_numeral_chord_with(
        figure,
        key,
        Minor67Default::Quality,
        Minor67Default::Quality,
    )
}

/// How a minor key reads the sixth and seventh degrees of a Roman numeral
/// (music21 `roman.Minor67Default`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Minor67Default {
    /// The chord quality decides: minor and diminished chords sit on the
    /// raised degree (`vi` = A C E in c minor), major ones on the lowered
    /// degree. music21's default for `RomanNumeral`.
    Quality,
    /// As `Quality`, but a written `#` or `b` only confirms that reading
    /// (`#vi` and `bVI` mean `vi` and `VI`). music21's default for RomanText.
    Cautionary,
    /// Always the lowered degree; `#` raises it.
    Flat,
    /// Always the raised degree; `b` lowers it.
    Sharp,
}

/// [`roman_numeral_chord`] with a chosen reading of the minor sixth and
/// seventh degrees, as music21 `RomanNumeral(figure, key, sixthMinor=…,
/// seventhMinor=…)`.
pub fn roman_numeral_chord_with(
    figure: &str,
    key: &SpelledKey,
    sixth_minor: Minor67Default,
    seventh_minor: Minor67Default,
) -> Result<RomanNumeralChord, RomanFigureError> {
    let minor67 = (sixth_minor, seventh_minor);
    let figure = normalize_figure(figure);
    if !figure
        .chars()
        .all(|c| c.is_alphanumeric() || "#°+-/[]".contains(c))
    {
        return Err(RomanFigureError::InvalidCharacter);
    }
    let realized = realize(&figure, key, minor67, None)?;
    Ok(RomanNumeralChord {
        figure,
        key: key.clone(),
        scale_degree: realized.scale_degree as u8,
        roman_numeral: realized.roman_numeral(),
        root: realized.root(),
        pitches: realized.pitches,
        secondary_key: realized.secondary_key,
    })
}

/// music21's `RomanNumeral.key` setter: the figure stays parsed as it was
/// in `parsed_key` (the minor sixth and seventh, augmented sixths, `Cad64`),
/// and only the pitches are taken again from `new_key`.
pub(crate) fn roman_numeral_chord_rekeyed(
    figure: &str,
    parsed_key: &SpelledKey,
    new_key: &SpelledKey,
    minor67: (Minor67Default, Minor67Default),
) -> Result<RomanNumeralChord, RomanFigureError> {
    let figure = normalize_figure(figure);
    let realized = realize(&figure, parsed_key, minor67, Some(new_key))?;
    Ok(RomanNumeralChord {
        figure,
        key: new_key.clone(),
        scale_degree: realized.scale_degree as u8,
        roman_numeral: realized.roman_numeral(),
        root: realized.root(),
        pitches: realized.pitches,
        secondary_key: realized.secondary_key,
    })
}

fn normalize_figure(figure: &str) -> String {
    let mut out = String::new();
    let mut previous: Option<char> = None;
    for c in figure.chars() {
        let c = match c {
            '0' if !previous.is_some_and(|p| p.is_ascii_digit()) => 'o',
            'º' | '°' => 'o',
            other => other,
        };
        out.push(c);
        previous = Some(c);
    }
    out.replace("/o", "ø")
}

struct Realized {
    scale_degree: i32,
    alone: String,
    front_alter: i32,
    pitches: Vec<Pitch>,
    root_override: Option<Pitch>,
    secondary_key: Option<SpelledKey>,
}

impl Realized {
    fn root(&self) -> Pitch {
        root_of(&self.pitches, self.root_override.as_ref()).expect("pitches are not empty")
    }

    fn roman_numeral(&self) -> String {
        if matches!(self.alone.as_str(), "It" | "Ger" | "Fr" | "Sw") || self.front_alter == 0 {
            return self.alone.clone();
        }
        let sign = if self.front_alter > 0 { "#" } else { "b" };
        format!(
            "{}{}",
            sign.repeat(self.front_alter.unsigned_abs() as usize),
            self.alone
        )
    }
}

fn root_of(pitches: &[Pitch], root_override: Option<&Pitch>) -> Option<Pitch> {
    if let Some(root) = root_override {
        return Some(root.clone());
    }
    SpelledChord::new(pitches.to_vec()).root().cloned()
}

fn chord_step_index(pitches: &[Pitch], root: &Pitch, step: i32) -> Option<usize> {
    let step = if step >= 8 { step - 7 } else { step };
    let root = diatonic_number(root);
    pitches
        .iter()
        .position(|p| (diatonic_number(p) - root).rem_euclid(7) + 1 == step)
}

/// Whether music21 can name the interval from `from` to `to` (at most a
/// quadruply augmented or diminished interval; music21's specifier lookup
/// also wraps around for some larger offsets).
fn nameable(from: &Pitch, to: &Pitch) -> bool {
    let steps = diatonic_number(to) - diatonic_number(from);
    let generic = if steps >= 0 { steps + 1 } else { steps - 1 };
    let undirected = generic.abs();
    let simple = (undirected - 1) % 7 + 1;
    let octaves = (undirected - 1) / 7;
    let semis = semitone(to) - semitone(from);
    let generic_direction = if generic == 1 { 0 } else { generic.signum() };
    let chromatic_direction = semis.signum();
    let these = if generic_direction != chromatic_direction
        && generic_direction != 0
        && chromatic_direction != 0
    {
        -semis.abs()
    } else if undirected == 1 {
        semis
    } else {
        semis.abs()
    };
    const NORMAL: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    let normal = NORMAL[(simple - 1) as usize] + 12 * octaves;
    let (offset, len) = if matches!(simple, 1 | 4 | 5) {
        (4, 9)
    } else {
        (5, 10)
    };
    let index = offset + these - normal;
    (-len..len).contains(&index)
}

/// music21 `semitonesFromChordStep`, which builds an interval from the root
/// to every pitch up to the one found and fails on one it cannot name.
fn semitones_from_chord_step(
    pitches: &[Pitch],
    root: &Pitch,
    step: i32,
) -> Result<Option<i32>, RomanFigureError> {
    let step = if step >= 8 { step - 7 } else { step };
    for p in pitches {
        if !nameable(root, p) {
            return Err(RomanFigureError::UnsupportedModifier);
        }
        if (diatonic_number(p) - diatonic_number(root)).rem_euclid(7) + 1 == step {
            return Ok(Some((semitone(p) - semitone(root)).rem_euclid(12)));
        }
    }
    Ok(None)
}

/// music21 `Chord.quality` with a given root: `Some(true)` major, `Some(false)` minor.
fn major_or_minor(pitches: &[Pitch], root: &Pitch) -> Result<Option<bool>, RomanFigureError> {
    let repeated = |step: i32| -> Result<bool, RomanFigureError> {
        let first = semitones_from_chord_step(pitches, root, step)?.unwrap_or(0);
        let mut found = false;
        for p in pitches {
            if !nameable(root, p) {
                return Err(RomanFigureError::UnsupportedModifier);
            }
            if (diatonic_number(p) - diatonic_number(root)).rem_euclid(7) + 1 == step
                && (semitone(p) - semitone(root)).rem_euclid(12) != first
            {
                found = true;
            }
        }
        Ok(found)
    };
    let third = semitones_from_chord_step(pitches, root, 3)?;
    let fifth = semitones_from_chord_step(pitches, root, 5)?;
    let Some(third) = third else {
        return Ok(None);
    };
    if repeated(1)? || repeated(3)? {
        return Ok(None);
    }
    Ok(match fifth {
        None => match third {
            4 => Some(true),
            3 => Some(false),
            _ => None,
        },
        Some(_) if repeated(5)? => None,
        Some(7) if third == 4 => Some(true),
        Some(7) if third == 3 => Some(false),
        _ => None,
    })
}

/// The scale pitch on a degree with music21's octaves: the tonic at octave
/// 4 and the other degrees ascending from it; degrees wrap modulo 7.
fn scale_pitch(scale: &SpelledKey, degree: i32) -> Pitch {
    let offset = (degree - 1).rem_euclid(7);
    let number = 4 * 7 + step_index(&scale.tonic.step) + offset;
    let mut pitch = Pitch::new(
        STEPS[number.rem_euclid(7) as usize].clone(),
        (number / 7) as i8,
    );
    pitch.alter = scale.pitch_from_degree((offset + 1) as u8).alter;
    pitch
}

fn from_roman(numeral: &str) -> i32 {
    match numeral.to_ascii_uppercase().as_str() {
        "I" => 1,
        "II" => 2,
        "III" => 3,
        "IV" => 4,
        "V" => 5,
        "VI" => 6,
        "VII" => 7,
        _ => 0,
    }
}

/// Length of music21's `(IV|I{1,3}|VI{0,2}|iv|i{1,3}|vi{0,2}|N)` at the
/// start of `s` (alternatives tried in order).
fn roman_alone_at(s: &[char]) -> Option<usize> {
    let run = |from: usize, c: char, max: usize| {
        s[from..].iter().take(max).take_while(|&&x| x == c).count()
    };
    let first = *s.first()?;
    match first {
        'I' if s.get(1) == Some(&'V') => Some(2),
        'I' => Some(run(0, 'I', 3)),
        'V' => Some(1 + run(1, 'I', 2)),
        'i' if s.get(1) == Some(&'v') => Some(2),
        'i' => Some(run(0, 'i', 3)),
        'v' => Some(1 + run(1, 'i', 2)),
        'N' => Some(1),
        _ => None,
    }
}

fn remove_all(s: &str, matcher: impl Fn(&[char]) -> Option<usize>) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        match matcher(&chars[i..]) {
            Some(len) if len > 0 => i += len,
            _ => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out
}

fn aug6_at(s: &[char]) -> Option<(&'static str, usize)> {
    let text: String = s.iter().take(3).collect();
    let name = ["It", "Ger", "Fr", "Sw"]
        .into_iter()
        .find(|name| text.starts_with(name))?;
    let len = name.len() + usize::from(s.get(name.len()) == Some(&'+'));
    Some((name, len))
}

/// Alteration string of a figure modifier (`#`, `b`, `--`), as music21's
/// figured-bass `Modifier`; `Some(0)` is a natural.
fn modifier_alter(text: &str) -> Result<Option<i32>, RomanFigureError> {
    if text.is_empty() {
        return Ok(None);
    }
    let count = text.chars().count() as i32;
    let all = |c: char| text.chars().all(|x| x == c);
    let alter = if text == "n" {
        0
    } else if all('#') && count <= 4 {
        count
    } else if (all('-') && count <= 4) || (all('b') && count <= 3) {
        -count
    } else {
        return Err(RomanFigureError::UnsupportedModifier);
    };
    Ok(Some(alter))
}

/// music21 `expandShortHand`: the figure groups of a written figure.
fn expand_shorthand(figure: &str) -> Vec<String> {
    let mut text = figure.replace('/', "");
    if text.ends_with('b') || text.ends_with('-') {
        text.push('3');
    }
    let text = text
        .replace("11", "x")
        .replace("13", "y")
        .replace("15", "z");
    let chars: Vec<char> = text.chars().collect();
    let mut groups = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let mut j = i;
        for c in ['#', '-', 'b', 'o'] {
            while chars.get(j) == Some(&c) {
                j += 1;
            }
        }
        if chars
            .get(j)
            .is_some_and(|c| matches!(c, '1'..='9' | 'x' | 'y' | 'z'))
        {
            groups.push(chars[i..=j].iter().collect::<String>());
            i = j + 1;
        } else {
            i += 1;
        }
    }
    if groups.len() == 1 && groups[0].ends_with('3') {
        groups.insert(0, "5".to_string());
    }
    groups
        .into_iter()
        .map(|g| g.replace('x', "11").replace('y', "13").replace('z', "15"))
        .collect()
}

/// music21 figured-bass `Notation` of the expanded groups: longhand numbers
/// and the modifier alteration of each.
#[allow(clippy::type_complexity)]
fn notation(groups: &[String]) -> Result<(Vec<i32>, Vec<Option<i32>>), RomanFigureError> {
    let mut numbers: Vec<Option<i32>> = Vec::new();
    let mut modifiers: Vec<Option<i32>> = Vec::new();
    let parts: Vec<&str> = if groups.is_empty() {
        vec![""]
    } else {
        groups.iter().map(String::as_str).collect()
    };
    for part in parts {
        let digit_runs = part
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .count();
        let other_runs = part
            .split(|c: char| c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .count();
        if digit_runs > 1 && other_runs > 1 {
            return Err(RomanFigureError::InvalidNotation);
        }
        let first_digits = part
            .split(|c: char| !c.is_ascii_digit())
            .find(|s| !s.is_empty());
        numbers.push(first_digits.map(|d| d.parse().unwrap_or(0)));
        let first_other = part
            .split(|c: char| c.is_ascii_digit())
            .find(|s| !s.is_empty())
            .map(str::trim)
            .unwrap_or("");
        modifiers.push(modifier_alter(first_other)?);
    }
    let longhand: Option<&[i32]> = match numbers.as_slice() {
        [None] | [Some(5)] => Some(&[5, 3]),
        [Some(6)] => Some(&[6, 3]),
        [Some(7)] => Some(&[7, 5, 3]),
        [Some(9)] => Some(&[9, 7, 5, 3]),
        [Some(11)] => Some(&[11, 9, 7, 5, 3]),
        [Some(13)] => Some(&[13, 11, 9, 7, 5, 3]),
        [Some(6), Some(5)] => Some(&[6, 5, 3]),
        [Some(4), Some(3)] => Some(&[6, 4, 3]),
        [Some(4), Some(2)] | [Some(2)] => Some(&[6, 4, 2]),
        _ => None,
    };
    let old: Vec<i32> = numbers.iter().map(|n| n.unwrap_or(3)).collect();
    match longhand {
        Some(new) => {
            let mods = new
                .iter()
                .map(|n| old.iter().position(|o| o == n).and_then(|i| modifiers[i]))
                .collect();
            Ok((new.to_vec(), mods))
        }
        None => Ok((old, modifiers)),
    }
}

/// One `[no3]` or `[no3no5]` group: its length and its steps (mod 7, 7 for 0).
fn omitted_group_at(s: &[char]) -> Option<(usize, Vec<i32>)> {
    if s.first() != Some(&'[') {
        return None;
    }
    let mut i = 1;
    let mut steps = Vec::new();
    while s.get(i) == Some(&'n') && s.get(i + 1) == Some(&'o') {
        let digits: String = s[i + 2..]
            .iter()
            .take_while(|c| matches!(c, '1'..='9'))
            .collect();
        if digits.is_empty() {
            return None;
        }
        let number: i32 = digits.parse().unwrap_or(0);
        steps.push(if number % 7 == 0 { 7 } else { number % 7 });
        i += 2 + digits.len();
    }
    (!steps.is_empty() && s.get(i) == Some(&']')).then_some((i + 1, steps))
}

/// music21 transposing a pitch by an altered unison: beyond a quadruple
/// accidental the pitch is respelled from its pitch space value.
fn transpose_unison(pitch: &mut Pitch, alteration: i32) {
    let alter = i32::from(pitch.alter) + alteration;
    if alter.abs() <= 4 {
        pitch.alter = alter as i8;
        return;
    }
    let natural = Pitch::new(pitch.step.clone(), pitch.octave);
    let midi = semitone(&natural) + alter;
    const NAMES: [(usize, i8); 12] = [
        (0, 0),
        (0, 1),
        (1, 0),
        (2, -1),
        (2, 0),
        (3, 0),
        (3, 1),
        (4, 0),
        (4, 1),
        (5, 0),
        (6, -1),
        (6, 0),
    ];
    let (step, alter) = NAMES[midi.rem_euclid(12) as usize];
    let mut respelled = Pitch::new(STEPS[step].clone(), (midi.div_euclid(12) - 1) as i8);
    respelled.alter = alter;
    respelled.microtone_cents = pitch.microtone_cents;
    *pitch = respelled;
}

fn normalize_semitones(value: i32) -> i32 {
    if value >= 6 {
        value - 12
    } else if value <= -6 {
        value + 12
    } else {
        value
    }
}

fn check_alter(pitch: &Pitch) -> Result<(), RomanFigureError> {
    if pitch.alter.abs() > 4 {
        Err(RomanFigureError::UnsupportedModifier)
    } else {
        Ok(())
    }
}

fn add_alter(pitch: &mut Pitch, delta: i32) -> Result<(), RomanFigureError> {
    let alter = i32::from(pitch.alter) + delta;
    pitch.alter = i8::try_from(alter).map_err(|_| RomanFigureError::UnsupportedModifier)?;
    check_alter(pitch)
}

fn same_pitch(a: &Pitch, b: &Pitch) -> bool {
    a.step == b.step && a.octave == b.octave && a.alter == b.alter
}

fn realize(
    figure: &str,
    key: &SpelledKey,
    minor67: (Minor67Default, Minor67Default),
    pitch_key: Option<&SpelledKey>,
) -> Result<Realized, RomanFigureError> {
    // Secondary numeral: `(.*?)/([#a-np-zA-NP-Z].*)`.
    let chars: Vec<char> = figure.chars().collect();
    let slash = (0..chars.len()).find(|&i| {
        chars[i] == '/'
            && chars
                .get(i + 1)
                .is_some_and(|&c| c == '#' || (c.is_ascii_alphabetic() && c != 'o' && c != 'O'))
    });
    let mut scale = key.clone();
    let mut secondary_key = None;
    let mut working: String = match slash {
        Some(i) => {
            let secondary: String = chars[i + 1..].iter().collect();
            let secondary = realize(&secondary, key, minor67, None)?;
            let root = secondary.root();
            let minor = match major_or_minor(&secondary.pitches, &root)? {
                Some(major) => !major,
                None => semitones_from_chord_step(&secondary.pitches, &root, 3)? == Some(3),
            };
            let mut tonic = Pitch::new(root.step.clone(), 4);
            tonic.alter = root.alter;
            scale = SpelledKey { tonic, minor };
            secondary_key = Some(scale.clone());
            chars[..i].iter().collect()
        }
        None => figure.to_string(),
    };
    if working == "Cad64" {
        working = if scale.minor { "i64" } else { "I64" }.to_string();
    }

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
    working = kept;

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
        working = format!("{}{}", &working[..start], &working[end..]);
    }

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
        working = format!("{}{}", &working[..start], &working[end..]);
        search = start;
    }

    if let Some(rest) = working.strip_prefix("N6") {
        working = format!("bII6{rest}");
    } else if let Some(rest) = working.strip_prefix("N53") {
        working = format!("bII{rest}");
    } else if let Some(rest) = working.strip_prefix('N') {
        working = format!("bII6{rest}");
    }

    // Front alteration: `^(b+|-+|#+)`.
    let mut front_transpose = 0;
    let mut front_alter = 0;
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
        front_transpose = alteration;
        front_alter = alteration;
        working = working[count..].to_string();
    }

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
            front_alter = 1;
        }
        working = remove_all(&working, |s| aug6_at(s).map(|(_, len)| len));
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
        working = joined;
        let default = match aug6 {
            "It" => "6",
            "Fr" => "43",
            "Ger" => "65",
            _ => "43",
        };
        let first = working.chars().next();
        if !first.is_some_and(|c| c.is_ascii_digit()) {
            working = format!("{default}{working}");
        } else if aug6 != "It"
            && first == Some('6')
            && !working.chars().nth(1).is_some_and(|c| c.is_ascii_digit())
        {
            working = format!("{default}{}", &working[1..]);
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
        working = remove_all(&working, roman_alone_at);
    }

    // Implied quality.
    let mut quality = Quality::Unspecified;
    if let Some(rest) = working
        .strip_prefix('o')
        .or_else(|| working.strip_prefix('°'))
    {
        working = rest.to_string();
        quality = Quality::Diminished;
    } else if let Some(rest) = working.strip_prefix("/o") {
        working = rest.to_string();
        quality = Quality::HalfDiminished;
    } else if let Some(rest) = working.strip_prefix('ø') {
        working = rest.to_string();
        quality = Quality::HalfDiminished;
    } else if let Some(rest) = working.strip_prefix('+') {
        working = rest.to_string();
        quality = Quality::Augmented;
    } else if working.contains('d') {
        let found = working.rmatch_indices('d').find_map(|(i, _)| {
            let tail = &working[i + 1..];
            ["7", "65", "6/5", "43", "4/3", "42", "4/2", "2"]
                .contains(&tail)
                .then(|| format!("{}{tail}", &working[..i]))
        });
        working = found.ok_or(RomanFigureError::InvalidDominantSeventh)?;
        quality = Quality::DominantSeventh;
    } else if alone.to_uppercase() == alone {
        quality = Quality::Major;
    } else if alone.to_lowercase() == alone {
        quality = Quality::Minor;
    }

    // Minor-key sixth and seventh degrees (music21 `Minor67Default`).
    let normally_raised = matches!(
        quality,
        Quality::Minor | Quality::Diminished | Quality::HalfDiminished
    );
    let rule = if scale_degree == 6 {
        minor67.0
    } else {
        minor67.1
    };
    let sharpen = match rule {
        Minor67Default::Flat => false,
        Minor67Default::Sharp => true,
        Minor67Default::Quality => normally_raised,
        Minor67Default::Cautionary if front_alter == 0 => normally_raised,
        Minor67Default::Cautionary => front_alter <= -1,
    };
    if scale.minor && matches!(scale_degree, 6 | 7) && sharpen {
        if front_transpose != 0 {
            if front_transpose >= 4 {
                return Err(RomanFigureError::UnsupportedModifier);
            }
            front_transpose += 1;
            front_alter += 1;
            if front_alter == 0 {
                front_transpose = 0;
            }
        } else {
            front_transpose = 1;
            front_alter = 1;
        }
        working = if working.contains("##") {
            working.replace("##8", "#8")
        } else if working.contains("#2") {
            working.replace("#2", "2")
        } else if working.contains("#4") {
            working.replace("#4", "4")
        } else if working.contains("#6") {
            working.replace("#6", "6")
        } else {
            working.replace("#8", "")
        };
    }

    // A re-keyed numeral keeps every reading above and takes its pitches
    // from the new key as it is, so an augmented sixth set in a major key
    // is no longer lowered (a secondary numeral keeps its secondary key).
    if let Some(new_key) = pitch_key.filter(|_| secondary_key.is_none()) {
        scale = new_key.clone();
    }

    let (numbers, modifiers) = notation(&expand_shorthand(&working))?;
    let skip = |step: i32| {
        numbers
            .iter()
            .zip(&modifiers)
            .any(|(&n, m)| n == step && m.is_some_and(|a| a != 0))
    };
    let implies_root = FIGURES_IMPLYING_ROOT.contains(&numbers.as_slice());

    // Pitches from the bass up.
    let bass_degree = if implies_root {
        let mut white = vec![Pitch::new(acorde_core::Step::C, 3)];
        for &n in &numbers {
            let number = 21 + n - 1;
            white.push(Pitch::new(
                STEPS[number.rem_euclid(7) as usize].clone(),
                number.div_euclid(7) as i8,
            ));
        }
        let chord = SpelledChord::new(white);
        let root = chord.root().map_or(22, diatonic_number);
        let degree = (scale_degree - (root - 22)).rem_euclid(7);
        if degree == 0 { 7 } else { degree }
    } else {
        scale_degree
    };
    let bass = scale_pitch(&scale, bass_degree);
    let mut pitches = vec![bass.clone()];
    let mut last = bass;
    for i in (0..numbers.len()).rev() {
        let mut pitch = scale_pitch(&scale, bass_degree + numbers[i] - 1);
        match modifiers[i] {
            Some(0) => pitch.alter = 0,
            Some(a) => add_alter(&mut pitch, a)?,
            None => {}
        }
        if semitone(&pitch) < semitone(&last) {
            pitch.octave += 1;
        }
        pitches.push(pitch.clone());
        last = pitch;
    }

    if front_transpose != 0 {
        let root = root_of(&pitches, None).ok_or(RomanFigureError::NoPitches)?;
        let mut first_of_step: [Option<Pitch>; 8] = Default::default();
        for p in &pitches {
            let step = ((diatonic_number(p) - diatonic_number(&root)).rem_euclid(7) + 1) as usize;
            if first_of_step[step].is_none() {
                first_of_step[step] = Some(p.clone());
            }
        }
        let keep: Vec<Pitch> = [7, 2, 4, 6]
            .iter()
            .filter_map(|&s| first_of_step[s].clone())
            .collect();
        for p in &mut pitches {
            if !keep.iter().any(|k| same_pitch(k, p)) {
                transpose_unison(p, front_transpose);
            }
        }
    }

    // From here music21 keeps pitch objects: the root it fixes is the bass
    // object itself, so later alterations of that pitch move the root too.
    let mut arena = pitches;
    let mut order: Vec<usize> = (0..arena.len()).collect();
    let current = |arena: &[Pitch], order: &[usize]| -> Vec<Pitch> {
        order.iter().map(|&i| arena[i].clone()).collect()
    };
    let computed_root = |arena: &[Pitch], order: &[usize]| -> Option<usize> {
        let chord = SpelledChord::new(current(arena, order));
        let root = chord.root()?;
        let index = chord.pitches().iter().position(|p| std::ptr::eq(p, root))?;
        Some(order[index])
    };
    let bass_id = {
        let chord = SpelledChord::new(current(&arena, &order));
        chord
            .bass()
            .and_then(|b| chord.pitches().iter().position(|p| std::ptr::eq(p, b)))
            .map(|i| order[i])
    };
    let mut root_override: Option<usize> = if implies_root { None } else { bass_id };
    let root_id = |arena: &[Pitch], order: &[usize], over: Option<usize>| -> Option<usize> {
        over.or_else(|| computed_root(arena, order))
    };
    let step_id = |arena: &[Pitch], order: &[usize], root: usize, step: i32| -> Option<usize> {
        chord_step_index(&current(arena, order), &arena[root], step).map(|i| order[i])
    };

    // Whether a pitch carries an explicit natural (music21 compares
    // accidental objects, so a natural differs from no accidental).
    let mut natural = vec![false; arena.len()];
    // Match the third, fifth and seventh to the implied quality.
    let correct = |pitch: &mut Pitch, natural: &mut bool, semitones: i32| {
        let had_accidental = pitch.alter != 0 || *natural;
        let alter = normalize_semitones(normalize_semitones(semitones) + i32::from(pitch.alter));
        pitch.alter = alter as i8;
        *natural = had_accidental && alter == 0;
    };
    for (&step, &target) in [3, 5, 7].iter().zip(quality.semitones()) {
        if skip(step) {
            continue;
        }
        let root = root_id(&arena, &order, root_override).ok_or(RomanFigureError::NoPitches)?;
        let pitches = current(&arena, &order);
        let Some(semis) = semitones_from_chord_step(&pitches, &arena[root], step)? else {
            continue;
        };
        if semis != target {
            let id = step_id(&arena, &order, root, step).expect("step was found");
            correct(&mut arena[id], &mut natural[id], target - semis);
        }
    }
    if quality == Quality::Minor && numbers.len() >= 3 {
        let root = root_id(&arena, &order, root_override).ok_or(RomanFigureError::NoPitches)?;
        let pitches = current(&arena, &order);
        if semitones_from_chord_step(&pitches, &arena[root], 7)? == Some(11) && !skip(7) {
            let id = step_id(&arena, &order, root, 7).expect("step was found");
            correct(&mut arena[id], &mut natural[id], -1);
        }
    }

    for &(alteration, step) in &bracketed {
        let Some(root) = root_id(&arena, &order, root_override) else {
            continue;
        };
        if let Some(id) = step_id(&arena, &order, root, step) {
            let had_accidental = arena[id].alter != 0 || natural[id];
            add_alter(&mut arena[id], alteration)?;
            natural[id] = had_accidental && arena[id].alter == 0;
        }
    }

    let bass_value = arena[0].clone();
    if !omitted.is_empty() || !added.is_empty() {
        root_override = root_id(&arena, &order, root_override);
    }
    if !omitted.is_empty() {
        let root = root_override.ok_or(RomanFigureError::NoPitches)?;
        let names: Vec<String> = omitted
            .iter()
            .filter_map(|&s| step_id(&arena, &order, root, s))
            .map(|id| pitch_name(&arena[id]))
            .collect();
        order.retain(|&id| !names.contains(&pitch_name(&arena[id])));
    }
    for &(alteration, step) in &added {
        let mut pitch = scale_pitch(&scale, scale_degree + step - 1);
        add_alter(&mut pitch, alteration)?;
        while semitone(&pitch) < semitone(&bass_value) {
            pitch.octave += 1;
        }
        if semitone(&pitch) == semitone(&bass_value)
            && diatonic_number(&pitch) < diatonic_number(&bass_value)
        {
            pitch.octave += 1;
        }
        // The added pitch always carries an accidental object.
        let present = order
            .iter()
            .any(|&id| same_pitch(&arena[id], &pitch) && (arena[id].alter != 0 || natural[id]));
        if !present {
            arena.push(pitch);
            // It carries an accidental, so a later equal [addN] is not added again.
            natural.push(true);
            order.push(arena.len() - 1);
            order.sort_by_key(|&id| (diatonic_number(&arena[id]), semitone(&arena[id])));
        }
    }
    if order.is_empty() {
        return Err(RomanFigureError::NoPitches);
    }
    let pitches = current(&arena, &order);
    for p in &pitches {
        check_alter(p)?;
    }
    let root_override = root_override.map(|id| arena[id].clone());
    Ok(Realized {
        scale_degree,
        alone,
        front_alter,
        pitches,
        root_override,
        secondary_key,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(figure: &str, key: &str) -> Vec<String> {
        roman_numeral_chord(figure, &SpelledKey::parse(key).unwrap())
            .unwrap()
            .pitches
            .iter()
            .map(|p| format!("{}{}", pitch_name(p), p.octave))
            .collect()
    }

    #[test]
    fn music21_examples() {
        assert_eq!(names("V7", "C"), ["G4", "B4", "D5", "F5"]);
        assert_eq!(names("viio7", "a"), ["G#5", "B5", "D6", "F6"]);
        assert_eq!(names("V65/V", "C"), ["F#5", "A5", "C6", "D6"]);
        assert_eq!(names("It6", "C"), ["A-4", "C5", "F#5"]);
        assert_eq!(names("Ger65", "a"), ["F5", "A5", "C6", "D#6"]);
        assert_eq!(names("N6", "c"), ["F4", "A-4", "D-5"]);
        assert_eq!(names("vii", "a"), ["G#5", "B5", "D#6"]);
        assert_eq!(names("VII", "a"), ["G5", "B5", "D6"]);
        assert_eq!(names("I[add6]", "C"), ["C4", "E4", "G4", "A4"]);
        // music21 adds B4 once for both [add9] and [add2].
        assert_eq!(names("iv[add9][add2]", "e"), ["A4", "B4", "C5", "E5"]);
        assert_eq!(names("V7[no5]", "C"), ["G4", "B4", "F5"]);
        assert_eq!(names("Cad64", "a"), ["E5", "A5", "C6"]);
        assert_eq!(names("ii/o7", "C"), ["D4", "F4", "A-4", "C5"]);
        assert_eq!(names("V7b9", "C"), ["G4", "A-4", "F5"]);
        assert_eq!(names("Fr43/V", "C"), ["E-5", "G5", "A5", "C#6"]);
        let secondary = roman_numeral_chord("viio7/V", &SpelledKey::parse("a").unwrap()).unwrap();
        assert_eq!(secondary.secondary_key.unwrap().name(), "E major");
        assert_eq!(secondary.roman_numeral, "vii");
        assert_eq!(
            roman_numeral_chord("bVI", &SpelledKey::parse("C").unwrap())
                .unwrap()
                .roman_numeral,
            "bVI"
        );
        assert_eq!(
            roman_numeral_chord("V 7", &SpelledKey::parse("C").unwrap()),
            Err(RomanFigureError::InvalidCharacter)
        );
        assert_eq!(
            roman_numeral_chord("Vd9", &SpelledKey::parse("C").unwrap()),
            Err(RomanFigureError::InvalidDominantSeventh)
        );
    }
}

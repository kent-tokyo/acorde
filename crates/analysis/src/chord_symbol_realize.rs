//! Chord-symbol figures (`Cmaj7`, `F#m7b5/E`, `G7add9 omit3`, `B-13#11`)
//! realized as pitches, as music21's `harmony.ChordSymbol(figure)` does.
//!
//! music21 builds the chord from its `CHORD_TYPES` table as a figured-bass
//! realization over the root in octave 3, places the slash bass, applies
//! `add`, `omit`/`subtract` and `alter` steps, and moves the result into the
//! range from A1 to D4. Its quirks are kept, because the point is to agree
//! with it: a figure such as `7b9` adds a flat ninth, a slash bass that is
//! not a usual inversion is placed below the chord, an `alter` of a degree
//! the chord lacks becomes an `add`, and an `omit` of a degree the chord
//! lacks is refused.

use crate::chord_identity::{diatonic_number, pitch_name, step_index};
use acorde_core::{Pitch, Step};
use serde::{Deserialize, Serialize};

/// music21 `harmony.CHORD_TYPES`: kind, figured-bass notation, abbreviations.
const CHORD_TYPES: &[(&str, &str, &[&str])] = &[
    ("major", "1,3,5", &["", "M", "maj"]),
    ("minor", "1,-3,5", &["m", "min"]),
    ("augmented", "1,3,#5", &["+", "aug"]),
    ("diminished", "1,-3,-5", &["dim", "o"]),
    ("dominant-seventh", "1,3,5,-7", &["7", "dom7"]),
    ("major-seventh", "1,3,5,7", &["maj7", "M7"]),
    (
        "minor-major-seventh",
        "1,-3,5,7",
        &["mM7", "m#7", "minmaj7"],
    ),
    ("minor-seventh", "1,-3,5,-7", &["m7", "min7"]),
    ("augmented-major-seventh", "1,3,#5,7", &["+M7", "augmaj7"]),
    ("augmented-seventh", "1,3,#5,-7", &["7+", "+7", "aug7"]),
    ("half-diminished-seventh", "1,-3,-5,-7", &["ø7", "m7b5"]),
    ("diminished-seventh", "1,-3,-5,--7", &["o7", "dim7"]),
    ("seventh-flat-five", "1,3,-5,-7", &["dom7dim5"]),
    ("major-sixth", "1,3,5,6", &["6"]),
    ("minor-sixth", "1,-3,5,6", &["m6", "min6"]),
    ("major-ninth", "1,3,5,7,9", &["M9", "Maj9"]),
    ("dominant-ninth", "1,3,5,-7,9", &["9", "dom9"]),
    ("minor-major-ninth", "1,-3,5,7,9", &["mM9", "minmaj9"]),
    ("minor-ninth", "1,-3,5,-7,9", &["m9", "min9"]),
    ("augmented-major-ninth", "1,3,#5,7,9", &["+M9", "augmaj9"]),
    (
        "augmented-dominant-ninth",
        "1,3,#5,-7,9",
        &["9#5", "+9", "aug9"],
    ),
    ("half-diminished-ninth", "1,-3,-5,-7,9", &["ø9"]),
    ("half-diminished-minor-ninth", "1,-3,-5,-7,-9", &["øb9"]),
    ("diminished-ninth", "1,-3,-5,--7,9", &["o9", "dim9"]),
    (
        "diminished-minor-ninth",
        "1,-3,-5,--7,-9",
        &["ob9", "dimb9"],
    ),
    ("dominant-11th", "1,3,5,-7,9,11", &["11", "dom11"]),
    ("major-11th", "1,3,5,7,9,11", &["M11", "Maj11"]),
    ("minor-major-11th", "1,-3,5,7,9,11", &["mM11", "minmaj11"]),
    ("minor-11th", "1,-3,5,-7,9,11", &["m11", "min11"]),
    (
        "augmented-major-11th",
        "1,3,#5,7,9,11",
        &["+M11", "augmaj11"],
    ),
    ("augmented-11th", "1,3,#5,-7,9,11", &["+11", "aug11"]),
    ("half-diminished-11th", "1,-3,-5,-7,9,11", &["ø11"]),
    ("diminished-11th", "1,-3,-5,--7,9,11", &["o11", "dim11"]),
    ("major-13th", "1,3,5,7,9,11,13", &["M13", "Maj13"]),
    ("dominant-13th", "1,3,5,-7,9,11,13", &["13", "dom13"]),
    (
        "minor-major-13th",
        "1,-3,5,7,9,11,13",
        &["mM13", "minmaj13"],
    ),
    ("minor-13th", "1,-3,5,-7,9,11,13", &["m13", "min13"]),
    (
        "augmented-major-13th",
        "1,3,#5,7,9,11,13",
        &["+M13", "augmaj13"],
    ),
    (
        "augmented-dominant-13th",
        "1,3,#5,-7,9,11,13",
        &["+13", "aug13"],
    ),
    ("half-diminished-13th", "1,-3,-5,-7,9,11,13", &["ø13"]),
    ("suspended-second", "1,2,5", &["sus2"]),
    ("suspended-fourth", "1,4,5", &["sus", "sus4"]),
    ("suspended-fourth-seventh", "1,4,5,-7", &["7sus", "7sus4"]),
    ("Neapolitan", "1,-2,3,-5", &["N6"]),
    ("Italian", "1,#4,-6", &["It+6", "It"]),
    ("French", "1,2,#4,-6", &["Fr+6", "Fr"]),
    ("German", "1,-3,#4,-6", &["Gr+6", "Ger"]),
    ("pedal", "1", &["pedal"]),
    ("power", "1,5", &["power"]),
    ("Tristan", "1,#4,#6,#9", &["tristan"]),
];

const ALTER_TYPES: [&str; 4] = ["add", "alter", "omit", "subtract"];
const MAJOR_SEMITONES: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const NATURAL_SEMITONES: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const STEPS: [Step; 7] = [
    Step::C,
    Step::D,
    Step::E,
    Step::F,
    Step::G,
    Step::A,
    Step::B,
];

/// What a chord step modification does (music21 `ChordStepModification`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ChordStepAction {
    Add,
    /// `omit` and `subtract`.
    Subtract,
    Alter,
}

/// One `add`, `omit`/`subtract` or `alter` step of a chord symbol, or a
/// figured alteration such as the `b9` of `C7b9` (an `add`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ChordStepModification {
    pub action: ChordStepAction,
    /// The degree above the root, 1 to 13 (or more, as written).
    pub degree: u32,
    /// Semitones: 1 sharp, -1 flat, 0 as in a dominant chord.
    pub alter: i32,
}

/// A chord-symbol figure realized as music21's `ChordSymbol` realizes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RealizedChordSymbol {
    /// music21 `chordKind` (`dominant-seventh`, `minor`, …); `None` when no
    /// abbreviation matched and the chord is built from its figures alone
    /// (`C5` is a root and a fifth).
    pub kind: Option<String>,
    pub root: Pitch,
    pub bass: Pitch,
    /// Pitches in music21's order: diatonically ascending, except that a
    /// slash bass that is not a chord member is put first.
    pub pitches: Vec<Pitch>,
    pub modifications: Vec<ChordStepModification>,
}

/// A figure music21's `ChordSymbol` cannot read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ChordSymbolParseError {
    /// The figure does not begin with a note name (music21 `ValueError`).
    #[error("chord symbol {0:?} does not begin with a valid root note")]
    InvalidRoot(String),
    /// Text that is neither an abbreviation nor an alteration (`ValueError`).
    #[error("invalid chord abbreviation {0:?}")]
    InvalidAbbreviation(String),
    /// A `#` or `add`/`omit`/`alter` with nothing after it (`IndexError`).
    #[error("chord symbol {0:?} ends in the middle of an alteration")]
    Truncated(String),
    /// `omit`/`subtract` of a degree the chord does not have
    /// (`ChordStepModificationException`).
    #[error("degree not in specified chord: {0}")]
    DegreeNotInChord(u32),
    /// An empty figure (music21 `ChordException` once the root is asked for).
    #[error("empty chord symbol")]
    Empty,
    /// A pitch would need more than four sharps or flats.
    #[error("chord symbol {0:?} needs an accidental beyond four sharps or flats")]
    Accidental(String),
}

impl ChordSymbolParseError {
    /// The exception music21 raises for the same figure.
    pub fn music21_exception(&self) -> &'static str {
        match self {
            Self::InvalidRoot(_) | Self::InvalidAbbreviation(_) => "ValueError",
            Self::Truncated(_) => "IndexError",
            Self::DegreeNotInChord(_) => "ChordStepModificationException",
            Self::Accidental(_) => "AccidentalException",
            Self::Empty => "ChordException",
        }
    }
}

fn natural_ps(step: i32, octave: i32) -> i32 {
    (octave + 1) * 12 + NATURAL_SEMITONES[step as usize]
}

fn ps(pitch: &Pitch) -> i32 {
    natural_ps(step_index(&pitch.step), i32::from(pitch.octave)) + i32::from(pitch.alter)
}

fn same(a: &Pitch, b: &Pitch) -> bool {
    a.step == b.step && a.octave == b.octave && a.alter == b.alter
}

fn same_name(a: &Pitch, b: &Pitch) -> bool {
    a.step == b.step && a.alter == b.alter
}

fn make(step: i32, octave: i32, alter: i32, figure: &str) -> Result<Pitch, ChordSymbolParseError> {
    if alter.abs() > 4 {
        return Err(ChordSymbolParseError::Accidental(figure.to_string()));
    }
    Ok(Pitch::with_alter(
        STEPS[step.rem_euclid(7) as usize].clone(),
        octave as i8,
        alter as i8,
    ))
}

/// A note name: letter, then `#` and `-` (music21 also reads `b` only
/// after a letter in other contexts; the figure grammar never passes one).
fn note_name(text: &str, figure: &str) -> Result<Pitch, ChordSymbolParseError> {
    let mut chars = text.chars();
    let letter = chars
        .next()
        .and_then(|c| Step::from_char(c.to_ascii_uppercase()))
        .ok_or_else(|| ChordSymbolParseError::InvalidRoot(figure.to_string()))?;
    let mut alter = 0;
    for c in chars {
        alter += match c {
            '#' => 1,
            '-' => -1,
            _ => return Err(ChordSymbolParseError::InvalidRoot(figure.to_string())),
        };
    }
    let accidentals = &text[1..];
    if accidentals.contains('#') && accidentals.contains('-') {
        // music21 reads only one kind of accidental in a pitch name.
        return Err(ChordSymbolParseError::Accidental(figure.to_string()));
    }
    make(step_index(&letter), 3, alter, figure)
}

/// The length of `[A-Ga-g][#-]*` at the start of `text`.
fn note_name_len(text: &str) -> usize {
    let mut chars = text.char_indices();
    match chars.next() {
        Some((_, c)) if matches!(c.to_ascii_uppercase(), 'A'..='G') => {}
        _ => return 0,
    }
    1 + text[1..]
        .chars()
        .take_while(|c| matches!(c, '#' | '-'))
        .count()
}

/// music21 `ChordSymbol._getKindFromShortHand`.
fn kind_from_shorthand(
    text: &str,
    figure: &str,
) -> Result<(Option<&'static str>, String), ChordSymbolParseError> {
    let mut shorthand = text;
    for alter_type in ALTER_TYPES {
        if let Some(i) = shorthand.find(alter_type) {
            shorthand = &shorthand[..i];
        }
    }
    if let Some(i) = shorthand.find('#') {
        match shorthand[i + 1..].chars().next() {
            None => return Err(ChordSymbolParseError::Truncated(figure.to_string())),
            Some(c) if c.is_ascii_digit() => shorthand = &shorthand[..i],
            Some(_) => {}
        }
    }
    if let Some(i) = shorthand.find('b')
        && i + 1 < shorthand.len()
        && shorthand[i + 1..].starts_with(|c: char| c.is_ascii_digit())
        && !shorthand.contains("ob9")
        && !shorthand.contains("øb9")
    {
        shorthand = &shorthand[..i];
    }
    for (kind, _, abbreviations) in CHORD_TYPES {
        if abbreviations.contains(&shorthand) {
            return Ok((Some(kind), text[shorthand.len()..].to_string()));
        }
    }
    Ok((None, text.to_string()))
}

/// music21 `addChordStepModification`: an equal modification is kept once.
fn add_modification(modifications: &mut Vec<ChordStepModification>, new: ChordStepModification) {
    if !modifications.contains(&new) {
        modifications.push(new);
    }
}

/// music21 `ChordSymbol._parseAddAlterSubtract`.
fn parse_add_alter_subtract(
    remaining: &str,
    mod_type: &str,
    modifications: &mut Vec<ChordStepModification>,
    figure: &str,
) -> Result<String, ChordSymbolParseError> {
    let start = remaining.find(mod_type).unwrap_or(0) + mod_type.len();
    let mut rest = &remaining[start..];
    let mut alter = 0;
    if let Some(tail) = rest.strip_prefix('b') {
        alter = -1;
        rest = tail;
    } else if let Some(tail) = rest.strip_prefix('#') {
        alter = 1;
        rest = tail;
    }
    let first_two: String = rest.chars().take(2).collect();
    let degree: String;
    if !first_two.is_empty() && first_two.chars().all(char::is_numeric) {
        degree = first_two;
        rest = &rest[degree.len()..];
    } else {
        match rest.chars().next() {
            None => return Err(ChordSymbolParseError::Truncated(figure.to_string())),
            Some(c) if c.is_numeric() => {
                degree = c.to_string();
                rest = &rest[c.len_utf8()..];
            }
            Some(_) => degree = String::new(),
        }
    }
    if !degree.is_empty() {
        let degree = degree
            .parse()
            .map_err(|_| ChordSymbolParseError::InvalidAbbreviation(figure.to_string()))?;
        let action = match mod_type {
            "add" => ChordStepAction::Add,
            "alter" => ChordStepAction::Alter,
            _ => ChordStepAction::Subtract,
        };
        add_modification(
            modifications,
            ChordStepModification {
                action,
                degree,
                alter,
            },
        );
    }
    Ok(rest.to_string())
}

/// Python's `int()` on the digits left once `b` and `#` are removed.
fn python_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// `re.split('([b#]+[^b#]+)', text)`, without the empty pieces.
fn split_alterations(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let accidental = |c: char| matches!(c, 'b' | '#');
    let mut pieces = Vec::new();
    let (mut last, mut k) = (0, 0);
    while k < chars.len() {
        if accidental(chars[k]) {
            let mut j = k;
            while j < chars.len() && accidental(chars[j]) {
                j += 1;
            }
            if j == chars.len() {
                break;
            }
            let mut end = j;
            while end < chars.len() && !accidental(chars[end]) {
                end += 1;
            }
            pieces.push(chars[last..k].iter().collect::<String>());
            pieces.push(chars[k..end].iter().collect::<String>());
            last = end;
            k = end;
        } else {
            k += 1;
        }
    }
    pieces.push(chars[last..].iter().collect::<String>());
    pieces.retain(|piece| !piece.is_empty());
    pieces
}

struct Parsed {
    root: Pitch,
    bass: Option<Pitch>,
    kind: Option<&'static str>,
    modifications: Vec<ChordStepModification>,
}

/// music21 `ChordSymbol._parseFigure`.
fn parse_figure(figure: &str) -> Result<Parsed, ChordSymbolParseError> {
    let mut prelim: String = figure.chars().filter(|c| !c.is_whitespace()).collect();
    let root_text;
    let st;
    if let Some(i) = prelim.find(',') {
        root_text = prelim[..i].to_string();
        st = prelim.replace(',', "").replace(&root_text, "");
        prelim = prelim.replace(',', "");
    } else {
        let len = note_name_len(&prelim);
        if len == 0 {
            return Err(ChordSymbolParseError::InvalidRoot(figure.to_string()));
        }
        root_text = prelim[..len].to_string();
        st = prelim.replacen(&root_text, "", 1);
    }
    if root_text.is_empty() {
        return Err(ChordSymbolParseError::InvalidRoot(figure.to_string()));
    }
    let root = note_name(&root_text, figure)?;
    let mut remaining = st.clone();
    let mut bass = None;
    if let Some(slash) = prelim
        .match_indices('/')
        .map(|(i, _)| i)
        .find(|&i| note_name_len(&prelim[i + 1..]) > 0)
    {
        let len = note_name_len(&prelim[slash + 1..]);
        let matched = &prelim[slash..slash + 1 + len];
        bass = Some(note_name(&matched[1..], figure)?);
        remaining = st.replace(matched, "");
    }
    let (kind, st) = kind_from_shorthand(&remaining, figure)?;

    let mut modifications = Vec::new();
    let search_start = ALTER_TYPES
        .iter()
        .filter_map(|alter_type| remaining.find(alter_type))
        .min();
    let mut search = search_start.map_or(String::new(), |start| remaining[start..].to_string());
    let mut substring = String::new();
    while !search.is_empty() {
        let mut parsed = None;
        for c in search.chars() {
            if c.is_alphabetic() {
                substring.push(c);
            }
            if ALTER_TYPES.contains(&substring.as_str()) {
                parsed = Some(parse_add_alter_subtract(
                    &search,
                    &substring,
                    &mut modifications,
                    figure,
                )?);
                break;
            }
        }
        match parsed {
            Some(rest) => {
                search = rest;
                substring.clear();
            }
            None => break,
        }
    }

    let mut st = st.replace(',', "");
    for alter_type in ALTER_TYPES {
        if let Some(i) = st.find(alter_type) {
            st.truncate(i);
        }
    }
    let alterations = if st.contains(['b', '#']) {
        split_alterations(&st)
    } else {
        vec![st.clone()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect()
    };
    let mut kept = Vec::new();
    let mut indexes = Vec::new();
    for item in alterations {
        let just_ints: String = item.chars().filter(|c| !matches!(c, 'b' | '#')).collect();
        let value = python_int(&just_ints)
            .ok_or_else(|| ChordSymbolParseError::InvalidAbbreviation(figure.to_string()))?;
        if value > 20 {
            let chars: Vec<char> = item.chars().collect();
            let mut skip_next = false;
            let mut accidentals = String::new();
            for (i, &c) in chars.iter().enumerate() {
                if skip_next {
                    skip_next = false;
                    continue;
                }
                if c == '1' {
                    let next = chars
                        .get(i + 1)
                        .ok_or_else(|| ChordSymbolParseError::Truncated(figure.to_string()))?;
                    indexes.push(format!("{c}{next}"));
                    skip_next = true;
                } else if matches!(c, 'b' | '#') {
                    accidentals.push(c);
                } else {
                    accidentals.push(c);
                    indexes.push(std::mem::take(&mut accidentals));
                }
            }
        } else {
            kept.push(item);
        }
    }
    kept.extend(indexes);
    for alteration in kept.iter().filter(|a| !a.is_empty()) {
        let alter = if alteration.contains('b') {
            -(alteration.matches('b').count() as i32)
        } else {
            alteration.matches('#').count() as i32
        };
        let digits: String = alteration
            .chars()
            .skip_while(|c| !matches!(c, '1'..='9'))
            .take_while(|c| matches!(c, '1'..='9'))
            .collect();
        if let Ok(degree) = digits.parse() {
            add_modification(
                &mut modifications,
                ChordStepModification {
                    action: ChordStepAction::Add,
                    degree,
                    alter,
                },
            );
        }
    }
    Ok(Parsed {
        root,
        bass,
        kind,
        modifications,
    })
}

/// The major-scale pitch of `degree` (wrapping by octaves) at or above `root`.
fn major_degree(root: &Pitch, degree: u32, figure: &str) -> Result<Pitch, ChordSymbolParseError> {
    let k = (degree as i32 - 1).rem_euclid(7);
    let root_step = step_index(&root.step);
    let step = root_step + k;
    let octave = i32::from(root.octave) + step / 7;
    let alter = ps(root) + MAJOR_SEMITONES[k as usize] - natural_ps(step % 7, octave);
    make(step % 7, octave, alter, figure)
}

/// music21 `MajorScale(root).getScaleDegreeFromPitch(pitch)` (by name).
fn major_scale_degree(root: &Pitch, pitch: &Pitch) -> Option<u32> {
    (1..=7).find(|&degree| major_degree(root, degree, "").is_ok_and(|p| same_name(&p, pitch)))
}

/// A pitch number spelled as music21 spells a bare semitone count:
/// C C# D E- E F F# G G# A B- B.
fn default_spelling(target: i32) -> Pitch {
    const SPELLING: [(i32, i32); 12] = [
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
    let (step, alter) = SPELLING[target.rem_euclid(12) as usize];
    Pitch::with_alter(
        STEPS[step as usize].clone(),
        (target.div_euclid(12) - 1) as i8,
        alter as i8,
    )
}

fn inversion_is_valid(inversion: u32, kind: Option<&str>) -> bool {
    let kind = kind.unwrap_or("");
    let sevenths = [
        "French",
        "German",
        "Italian",
        "Neapolitan",
        "Tristan",
        "augmented-seventh",
        "diminished-seventh",
        "dominant-seventh",
        "half-diminished",
        "major-minor",
        "major-seventh",
        "minor-seventh",
    ];
    let ninths = ["dominant-ninth", "major-ninth", "minor-ninth"];
    let elevenths = ["dominant-11th", "major-11th", "minor-11th"];
    let thirteenths = ["dominant-13th", "major-13th", "minor-13th"];
    match inversion {
        5 => thirteenths.contains(&kind) || elevenths.contains(&kind),
        4 => elevenths.contains(&kind) || thirteenths.contains(&kind) || ninths.contains(&kind),
        3 => {
            sevenths.contains(&kind)
                || ninths.contains(&kind)
                || elevenths.contains(&kind)
                || thirteenths.contains(&kind)
        }
        1 | 2 => kind != "pedal",
        _ => false,
    }
}

fn degree_number(text: &str) -> Option<u32> {
    text.chars()
        .filter(|c| !matches!(c, '-' | '#' | 'A'))
        .collect::<String>()
        .parse()
        .ok()
}

/// Pitches by object, as music21 keeps them: the same object can be both a
/// chord member and the root or bass, so changing one changes the other.
/// `inferred` marks a spelling music21 chose itself from a semitone count;
/// it respells such a pitch again when it is transposed.
struct Arena {
    pitches: Vec<Pitch>,
    inferred: Vec<bool>,
}

impl Arena {
    fn add(&mut self, pitch: Pitch, inferred: bool) -> usize {
        self.pitches.push(pitch);
        self.inferred.push(inferred);
        self.pitches.len() - 1
    }

    fn get(&self, id: usize) -> &Pitch {
        &self.pitches[id]
    }

    fn first_equal(&self, ids: &[usize], id: usize) -> usize {
        ids.iter()
            .position(|&other| same(self.get(other), self.get(id)))
            .unwrap_or(0)
    }

    fn dnn(&self, id: usize) -> i32 {
        diatonic_number(self.get(id))
    }

    fn shift(&mut self, id: usize, octaves: i32) {
        self.pitches[id].octave = (i32::from(self.pitches[id].octave) + octaves) as i8;
    }

    /// `transpose(alter semitones)` in place, keeping the letter unless the
    /// spelling was inferred.
    fn alter(&mut self, id: usize, alter: i32, figure: &str) -> Result<(), ChordSymbolParseError> {
        let pitch = self.get(id);
        self.pitches[id] = if self.inferred[id] {
            let mut respelled = default_spelling(ps(pitch) + alter);
            respelled.octave = (ps(pitch) + alter).div_euclid(12) as i8 - 1;
            respelled
        } else {
            make(
                step_index(&pitch.step),
                i32::from(pitch.octave),
                i32::from(pitch.alter) + alter,
                figure,
            )?
        };
        Ok(())
    }

    /// music21 `bass(p, allow_add=True)` / `root(p)`: the chord's own object
    /// for `id`, by identity, then by name and octave, then by name.
    fn find(&self, pitches: &[usize], id: usize) -> Option<usize> {
        if pitches.contains(&id) {
            return Some(id);
        }
        pitches
            .iter()
            .copied()
            .find(|&other| same(self.get(other), self.get(id)))
            .or_else(|| {
                pitches
                    .iter()
                    .copied()
                    .find(|&other| same_name(self.get(other), self.get(id)))
            })
    }
}

/// One pass of music21 `ChordSymbol._updatePitches`, which `ChordSymbol`
/// runs twice when the figure names a chord kind. Returns the chord's
/// pitches and its root and bass objects.
fn update_pitches(
    arena: &mut Arena,
    parsed: &Parsed,
    root_id: usize,
    bass_id: usize,
    figure: &str,
) -> Result<(Vec<usize>, usize, usize), ChordSymbolParseError> {
    arena.pitches[root_id].octave = 3;
    arena.pitches[bass_id].octave = 3;
    let notation = parsed
        .kind
        .and_then(|kind| CHORD_TYPES.iter().find(|(k, _, _)| *k == kind))
        .map_or("", |(_, notation, _)| notation);
    let mut degrees: Vec<String> = notation
        .split(',')
        .filter(|d| !d.is_empty())
        .map(str::to_string)
        .collect();

    let root = arena.get(root_id).clone();
    let mut pitches: Vec<usize> = if notation.is_empty() {
        let mut pitches = vec![root_id];
        if !same(arena.get(bass_id), &root) {
            pitches.push(bass_id);
        }
        pitches
    } else {
        // FiguredBassScale(root, 'major').getSamplePitches(root, notation):
        // the root's name, then each figure's from the last, in every
        // octave from the root up to a diminished octave above it.
        let mut names = vec![(step_index(&root.step), i32::from(root.alter))];
        for figure_text in notation.split(',').rev() {
            let modifier = figure_text.trim_end_matches(|c: char| c.is_ascii_digit());
            let number: u32 = figure_text[modifier.len()..].parse().unwrap_or(3);
            let sample = major_degree(&root, number, figure)?;
            let change: i32 = modifier
                .chars()
                .map(|c| if c == '#' { 1 } else { -1 })
                .sum();
            names.push((step_index(&sample.step), i32::from(sample.alter) + change));
        }
        let low = ps(&root);
        let max = make(
            step_index(&root.step),
            i32::from(root.octave) + 1,
            i32::from(root.alter) - 1,
            figure,
        )?;
        let high = ps(&max);
        let mut samples = Vec::new();
        for &(step, alter) in &names {
            for octave in 0..=i32::from(max.octave) {
                let sample = make(step, octave, alter, figure)?;
                if ps(&sample) >= low && ps(&sample) <= high {
                    samples.push(sample);
                }
            }
        }
        samples.sort_by_key(ps);
        if !samples.is_empty() {
            samples.remove(0);
        }
        samples.into_iter().map(|p| arena.add(p, false)).collect()
    };

    // _adjustOctaves
    let raised: &[usize] = match parsed.kind.unwrap_or("") {
        "dominant-ninth" | "major-ninth" | "minor-ninth" => &[1],
        "dominant-11th" | "major-11th" | "minor-11th" => &[1, 3],
        "dominant-13th" | "major-13th" | "minor-13th" => &[1, 3, 5],
        _ => &[],
    };
    if !raised.is_empty() {
        for &index in raised {
            let id = *pitches
                .get(index)
                .ok_or_else(|| ChordSymbolParseError::Truncated(figure.to_string()))?;
            let mut copy = arena.get(id).clone();
            copy.octave += 1;
            pitches[index] = arena.add(copy, false);
        }
        pitches.sort_by_key(|&id| (arena.dnn(id), ps(arena.get(id))));
    }

    let mut inversion = None;
    if !same_name(arena.get(root_id), arena.get(bass_id)) {
        let distance = (step_index(&arena.get(root_id).step)
            - step_index(&arena.get(bass_id).step))
        .rem_euclid(7);
        let found = [0, 3, 6, 2, 5, 1, 4][distance as usize];
        if inversion_is_valid(found, parsed.kind) {
            inversion = Some(found);
        } else {
            arena.pitches[bass_id].octave = 2;
            pitches.push(bass_id);
        }
    }

    for modification in &parsed.modifications {
        let mut action = modification.action;
        if action == ChordStepAction::Alter {
            let mut found = false;
            let matching: Vec<usize> = pitches
                .iter()
                .zip(&degrees)
                .filter(|(_, degree)| degree_number(degree) == Some(modification.degree))
                .map(|(&id, _)| id)
                .collect();
            for id in matching {
                arena.alter(id, modification.alter, figure)?;
                found = true;
            }
            if !found {
                action = ChordStepAction::Add;
            }
        }
        match action {
            ChordStepAction::Add => {
                let root = arena.get(root_id).clone();
                let mut added = major_degree(&root, modification.degree, figure)?;
                let mut inferred = false;
                if modification.alter != 0 {
                    if modification.degree == 7 && modification.alter > 0 && parsed.kind.is_some() {
                        // A semitone down first, spelled by music21 itself.
                        let target = ps(&added) - 1 + modification.alter;
                        added = default_spelling(target);
                        inferred = true;
                    } else {
                        added = make(
                            step_index(&added.step),
                            i32::from(added.octave),
                            i32::from(added.alter) + modification.alter,
                            figure,
                        )?;
                    }
                }
                if modification.degree >= 7 {
                    added.octave += 1;
                }
                let added = arena.add(added, inferred);
                if degrees.contains(&modification.degree.to_string()) {
                    let mut i = 0;
                    while i < pitches.len() {
                        let id = pitches[i];
                        if major_scale_degree(&root, arena.get(id)) == Some(modification.degree) {
                            let first = arena.first_equal(&pitches, id);
                            pitches.remove(first);
                            pitches.push(added);
                        }
                        i += 1;
                    }
                } else {
                    pitches.push(added);
                }
            }
            ChordStepAction::Subtract => {
                if degrees.is_empty() {
                    continue;
                }
                let mut found = false;
                let mut i = 0;
                while i < pitches.len() && i < degrees.len() {
                    let id = pitches[i];
                    let degree = degrees[i].clone();
                    i += 1;
                    if degree_number(&degree) == Some(modification.degree) {
                        let first = arena.first_equal(&pitches, id);
                        pitches.remove(first);
                        found = true;
                        let text = modification.degree.to_string();
                        if let Some(at) = degrees.iter().position(|d| d.contains(&text)) {
                            degrees.remove(at);
                        }
                    }
                }
                if !found {
                    return Err(ChordSymbolParseError::DegreeNotInChord(modification.degree));
                }
            }
            ChordStepAction::Alter => {}
        }
    }

    if let Some(inversion) = inversion.filter(|&i| i != 0) {
        let count = (inversion as usize).min(pitches.len());
        for &id in &pitches[..count] {
            arena.shift(id, if inversion > 3 { 2 } else { 1 });
        }
        for &id in &pitches {
            if arena.dnn(id) < arena.dnn(bass_id) {
                arena.shift(id, 1);
            }
        }
    }
    while pitches.iter().any(|&id| arena.dnn(id) > 30) {
        for &id in &pitches {
            arena.shift(id, -1);
        }
    }
    while pitches.iter().any(|&id| arena.dnn(id) < 13) {
        for &id in &pitches {
            arena.shift(id, 1);
        }
    }
    pitches.sort_by_key(|&id| (arena.dnn(id), ps(arena.get(id))));

    // bass(bass(), allow_add=True), then root(root())
    let bass_id = match arena.find(&pitches, bass_id) {
        Some(found) => found,
        None => {
            pitches.insert(0, bass_id);
            bass_id
        }
    };
    let root_id = arena.find(&pitches, root_id).unwrap_or(root_id);
    Ok((pitches, root_id, bass_id))
}

/// Realize a chord-symbol figure as music21 10.5.2's
/// `harmony.ChordSymbol(figure)` does: its pitches (from the bass up, as
/// music21 orders them), root, bass, chord kind and step modifications.
///
/// It agrees with music21 on every figure of the test oracle (11,590
/// figures): each root spelling to double sharps and flats with every
/// abbreviation, slash basses, figured alterations, `add`/`omit`/`alter`
/// steps, and the figures music21 refuses.
pub fn realize_chord_symbol(figure: &str) -> Result<RealizedChordSymbol, ChordSymbolParseError> {
    if figure.is_empty() {
        return Err(ChordSymbolParseError::Empty);
    }
    let parsed = parse_figure(figure)?;
    let mut arena = Arena {
        pitches: Vec::new(),
        inferred: Vec::new(),
    };
    let root_id = arena.add(parsed.root.clone(), false);
    let bass_id = match &parsed.bass {
        Some(bass) => arena.add(bass.clone(), false),
        None => root_id,
    };
    let (mut pitches, mut root_id, mut bass_id) =
        update_pitches(&mut arena, &parsed, root_id, bass_id, figure)?;
    if parsed.kind.is_some() {
        (pitches, root_id, bass_id) =
            update_pitches(&mut arena, &parsed, root_id, bass_id, figure)?;
    }
    Ok(RealizedChordSymbol {
        kind: parsed.kind.map(str::to_string),
        root: arena.get(root_id).clone(),
        bass: arena.get(bass_id).clone(),
        pitches: pitches.iter().map(|&id| arena.get(id).clone()).collect(),
        modifications: parsed.modifications,
    })
}

impl RealizedChordSymbol {
    /// Pitch names with octaves as music21 prints them (`B-3`).
    pub fn pitch_names(&self) -> Vec<String> {
        self.pitches.iter().map(name_with_octave).collect()
    }
}

/// `nameWithOctave`: `B-3`, `F#2`.
pub(crate) fn name_with_octave(pitch: &Pitch) -> String {
    format!("{}{}", pitch_name(pitch), pitch.octave)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(figure: &str) -> String {
        realize_chord_symbol(figure)
            .unwrap()
            .pitch_names()
            .join(" ")
    }

    #[test]
    fn figures_realize_as_music21_does() {
        assert_eq!(names("C7"), "C3 E3 G3 B-3");
        assert_eq!(names("C13"), "C2 E2 G2 B-2 D3 F3 A3");
        assert_eq!(names("C/E-"), "E-3 E3 G3 C4");
        assert_eq!(names("C/D"), "D2 C3 E3 G3");
        assert_eq!(names("Cmaj7/E"), "E3 G3 B3 C4");
        assert_eq!(names("Gomit3"), "G3 D4");
        assert_eq!(names("C7alter#5"), "C3 E3 G#3 B-3");
        assert_eq!(names("Calter#1"), "C3 C#3 E3 G3");
        assert_eq!(names("Cadd#7"), "C2 E2 G2 B3");
        let cs = realize_chord_symbol("Cm7b5").unwrap();
        assert_eq!(cs.kind.as_deref(), Some("minor-seventh"));
        assert_eq!(cs.pitch_names().join(" "), "C3 E-3 G-3 B-3");
        assert_eq!(
            realize_chord_symbol("C7add")
                .unwrap_err()
                .music21_exception(),
            "IndexError"
        );
        assert_eq!(
            realize_chord_symbol("Bb").unwrap_err().music21_exception(),
            "ValueError"
        );
    }
}

//! Roman numerals for arbitrary spelled chords and their harmonic functions,
//! following music21 10.5.2 `roman.romanNumeralFromChord`,
//! `RomanNumeral.functionalityScore` and
//! `analysis.harmonicFunction.romanToFunction`.

use crate::chord_identity::{STEPS, SpelledChord, SpelledKey, semitone, step_index};
use acorde_core::Pitch;
use serde::{Deserialize, Serialize};

/// A Roman numeral reading of a chord in a key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RomanNumeralLabel {
    /// Full figure such as `V65`, `viio7`, `bVI`, `Ger65` or `V7/V`.
    pub figure: String,
    /// Numeral with its front alteration (`V`, `#vii`, `bII`, `Ger`); for a
    /// secondary figure, the numeral before the slash.
    pub roman_numeral: String,
    /// Scale degree of the numeral (1–7).
    pub scale_degree: u8,
    /// The key the figure is read in. Without a requested key this is the
    /// chord's own root key, as in music21.
    pub key: SpelledKey,
}

impl RomanNumeralLabel {
    /// music21's `functionalityScore`: how typical the figure is of
    /// common-practice tonal harmony (0–100).
    pub fn functionality_score(&self) -> u32 {
        let score = |figure: &str| {
            FUNCTIONALITY_SCORES
                .iter()
                .find(|(name, _)| *name == figure)
                .map_or(0, |(_, score)| *score)
        };
        if self.figure.contains('/') {
            let mut total = 100.0_f64;
            for part in self.figure.split('/') {
                total *= f64::from(score(part)) / 100.0;
            }
            total as u32
        } else {
            score(&self.figure)
        }
    }

    /// music21's `romanToFunction`: the Riemannian function label of the
    /// numeral, or only its main function (T/t, S/s, D/d).
    pub fn harmonic_function(&self, main_only: bool) -> Option<HarmonicFunction> {
        let table: &[(HarmonicFunction, &str)] = if self.key.minor {
            &MINOR_FUNCTIONS
        } else {
            &MAJOR_FUNCTIONS
        };
        let (function, _) = table
            .iter()
            .find(|(_, numeral)| *numeral == self.roman_numeral)?;
        if !main_only {
            return Some(*function);
        }
        Some(match function.label().chars().next()? {
            'T' => HarmonicFunction::TonicMajor,
            't' => HarmonicFunction::TonicMinor,
            'S' => HarmonicFunction::SubdominantMajor,
            's' => HarmonicFunction::SubdominantMinor,
            'D' => HarmonicFunction::DominantMajor,
            _ => HarmonicFunction::DominantMinor,
        })
    }
}

/// Riemannian harmonic function labels from music21's `HarmonicFunction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum HarmonicFunction {
    TonicMajor,
    TonicMajorParallelklangMinor,
    TonicMajorGegenklangMinor,
    TonicMinor,
    TonicMinorParallelklangMajor,
    TonicMinorGegenklangMajor,
    SubdominantMajor,
    SubdominantMajorParallelklangMinor,
    SubdominantMajorGegenklangMinor,
    SubdominantMinor,
    SubdominantMinorParallelklangMajor,
    SubdominantMinorGegenklangMajor,
    DominantMajor,
    DominantMajorParallelklangMinor,
    DominantMajorGegenklangMinor,
    DominantMinor,
    DominantMinorParallelklangMajor,
    DominantMinorGegenklangMajor,
}

impl HarmonicFunction {
    /// The usual label: `T`, `Tp`, `tG`, `S`, `sP`, `D`, `Dg` and so on.
    pub fn label(self) -> &'static str {
        use HarmonicFunction::*;
        match self {
            TonicMajor => "T",
            TonicMajorParallelklangMinor => "Tp",
            TonicMajorGegenklangMinor => "Tg",
            TonicMinor => "t",
            TonicMinorParallelklangMajor => "tP",
            TonicMinorGegenklangMajor => "tG",
            SubdominantMajor => "S",
            SubdominantMajorParallelklangMinor => "Sp",
            SubdominantMajorGegenklangMinor => "Sg",
            SubdominantMinor => "s",
            SubdominantMinorParallelklangMajor => "sP",
            SubdominantMinorGegenklangMajor => "sG",
            DominantMajor => "D",
            DominantMajorParallelklangMinor => "Dp",
            DominantMajorGegenklangMinor => "Dg",
            DominantMinor => "d",
            DominantMinorParallelklangMajor => "dP",
            DominantMinorGegenklangMajor => "dG",
        }
    }
}

use HarmonicFunction as H;

const NEUTRAL_FUNCTIONS: [(HarmonicFunction, &str); 11] = [
    (H::TonicMajor, "I"),
    (H::TonicMinor, "i"),
    (H::SubdominantMinorGegenklangMajor, "bII"),
    (H::SubdominantMajorParallelklangMinor, "ii"),
    (H::SubdominantMajor, "IV"),
    (H::SubdominantMinor, "iv"),
    (H::DominantMajor, "V"),
    (H::DominantMinor, "v"),
    (H::TonicMajorParallelklangMinor, "vi"),
    (H::SubdominantMajorGegenklangMinor, "vi"),
    (H::DominantMajorGegenklangMinor, "bvii"),
];

const fn with_neutral(
    own: [(HarmonicFunction, &'static str); 7],
) -> [(HarmonicFunction, &'static str); 18] {
    let mut all = [(H::TonicMajor, ""); 18];
    let mut i = 0;
    while i < 7 {
        all[i] = own[i];
        i += 1;
    }
    while i < 18 {
        all[i] = NEUTRAL_FUNCTIONS[i - 7];
        i += 1;
    }
    all
}

const MAJOR_FUNCTIONS: [(HarmonicFunction, &str); 18] = with_neutral([
    (H::TonicMinorParallelklangMajor, "bIII"),
    (H::DominantMinorGegenklangMajor, "bIII"),
    (H::DominantMajorParallelklangMinor, "iii"),
    (H::TonicMajorGegenklangMinor, "iii"),
    (H::SubdominantMinorParallelklangMajor, "bVI"),
    (H::TonicMinorGegenklangMajor, "bVI"),
    (H::DominantMinorParallelklangMajor, "bVII"),
]);

const MINOR_FUNCTIONS: [(HarmonicFunction, &str); 18] = with_neutral([
    (H::TonicMinorParallelklangMajor, "III"),
    (H::DominantMinorGegenklangMajor, "III"),
    (H::DominantMajorParallelklangMinor, "#iii"),
    (H::TonicMajorGegenklangMinor, "#iii"),
    (H::SubdominantMinorParallelklangMajor, "VI"),
    (H::TonicMinorGegenklangMajor, "VI"),
    (H::DominantMinorParallelklangMajor, "VII"),
]);

const FUNCTIONALITY_SCORES: [(&str, u32); 48] = [
    ("I", 100),
    ("i", 90),
    ("V7", 80),
    ("V", 70),
    ("V65", 68),
    ("I6", 65),
    ("V6", 63),
    ("V43", 61),
    ("I64", 60),
    ("IV", 59),
    ("i6", 58),
    ("viio7", 57),
    ("V42", 55),
    ("viio65", 53),
    ("viio6", 52),
    ("#viio65", 51),
    ("ii", 50),
    ("#viio6", 49),
    ("ii65", 48),
    ("ii43", 47),
    ("ii42", 46),
    ("IV6", 45),
    ("ii6", 43),
    ("VI", 42),
    ("#VI", 41),
    ("vi", 40),
    ("viio", 39),
    ("#viio", 38),
    ("iio", 37),
    ("iio42", 36),
    ("bII6", 35),
    ("It6", 34),
    ("Ger65", 33),
    ("iio43", 32),
    ("iio65", 31),
    ("Fr43", 30),
    ("#vio", 28),
    ("#vio6", 27),
    ("III", 22),
    ("Sw43", 21),
    ("v", 20),
    ("VII", 19),
    ("VII7", 18),
    ("IV65", 17),
    ("IV7", 16),
    ("iii", 15),
    ("iii6", 12),
    ("vi6", 10),
];

const FIGURE_SHORTHANDS: [(&str, &str); 20] = [
    ("53", ""),
    ("3", ""),
    ("63", "6"),
    ("753", "7"),
    ("75", "7"),
    ("73", "7"),
    ("9753", "9"),
    ("975", "9"),
    ("953", "9"),
    ("97", "9"),
    ("95", "9"),
    ("93", "9"),
    ("653", "65"),
    ("6b53", "6b5"),
    ("643", "43"),
    ("642", "42"),
    ("bb7b5b3", "o7"),
    ("b7b5b3", "ø7"),
    ("bb7b53", "o7"),
    ("b7b53", "ø7"),
];

const AUG6_SUBS: [(&str, &str); 27] = [
    ("#ivo6b3", "It6"),
    ("#ivob64", "It64"),
    ("#ivobb64", "It64"),
    ("#ivob5b3", "It53"),
    ("#ivob5bb3", "It53"),
    ("IIø#643", "Fr43"),
    ("IIø75#3", "Fr7"),
    ("IIø7b5#3", "Fr7"),
    ("IIø6#42", "Fr42"),
    ("IIøb6#42", "Fr42"),
    ("IIø65", "Fr65"),
    ("IIø65b3", "Fr65"),
    ("#ii64b3", "Sw43"),
    ("#iiø7", "Sw7"),
    ("#iib7bb53", "Sw7"),
    ("#iib642", "Sw42"),
    ("#iibb642", "Sw42"),
    ("#ii6b5b3", "Sw65"),
    ("#ii6b5bb3", "Sw65"),
    ("#ivo6b5b3", "Ger65"),
    ("#ivo6bb5b3", "Ger65"),
    ("#ivob64b3", "Ger43"),
    ("#ivobb64bb3", "Ger43"),
    ("#ivob6b42", "Ger42"),
    ("#ivob6bb42", "Ger42"),
    ("#ivø7", "Ger7"),
    ("#ivobb7b5bb3", "Ger7"),
];

const AUG6_NO_KEY_SUBS: [(&str, &str); 14] = [
    ("io6b3", "It6"),
    ("iob64", "It64"),
    ("iob5b3", "It53"),
    ("Iø64b3", "Fr43"),
    ("Iøb7b53", "Fr7"),
    ("Iøb642", "Fr42"),
    ("Iø6b5b3", "Fr65"),
    ("i64b3", "Sw43"),
    ("ib7bb53", "Sw7"),
    ("ibb642", "Sw42"),
    ("i6b5bb3", "Sw65"),
    ("io6b5b3", "Ger65"),
    ("iob64b3", "Ger43"),
    ("iob6b42", "Ger42"),
];

const MINOR_SEVENTH_SUBS: [(&str, &str); 4] = [
    ("b75b3", "7"),
    ("6b5", "65"),
    ("b64b3", "43"),
    ("6b42", "42"),
];

const MINOR_MAJOR_SEVENTH_SUBS: [(&str, &str); 8] = [
    ("75b3", "7[#7]"),
    ("65", "65[#7]"),
    ("b643", "43[#7]"),
    ("6b42", "42[#7]"),
    ("#753", "#7"),
    ("6#53", "65[#7]"),
    ("64#3", "43[#7]"),
    ("42", "42[#7]"),
];

fn lookup<'a>(table: &[(&str, &'a str)], key: &str) -> Option<&'a str> {
    table
        .iter()
        .find(|(from, _)| *from == key)
        .map(|(_, to)| *to)
}

fn shorthand(figure: &str) -> Option<&'static str> {
    lookup(&FIGURE_SHORTHANDS, figure)
}

const ROMAN: [&str; 7] = ["I", "II", "III", "IV", "V", "VI", "VII"];

fn alteration_prefix(alter: i32) -> String {
    if alter < 0 {
        "b".repeat((-alter) as usize)
    } else {
        "#".repeat(alter as usize)
    }
}

#[derive(Debug, Clone)]
struct FigureTuple {
    above_bass: i32,
    alter: i32,
    prefix: String,
}

fn figure_tuple(pitch: &Pitch, key: &SpelledKey, bass: &Pitch) -> FigureTuple {
    let (_, alter) = key.degree_and_alteration(pitch);
    FigureTuple {
        above_bass: (step_index(&pitch.step) - step_index(&bass.step)).rem_euclid(7) + 1,
        alter,
        prefix: alteration_prefix(alter),
    }
}

fn correct_for_minor(ft: FigureTuple, key: &SpelledKey) -> FigureTuple {
    if !key.minor || !matches!(ft.above_bass, 6 | 7) {
        return ft;
    }
    let (alter, prefix) = match ft.alter {
        1 => (0, String::new()),
        0 => (0, "b".to_string()),
        a if a > 1 => (a - 1, ft.prefix[1..].to_string()),
        a => (a, format!("b{}", ft.prefix)),
    };
    FigureTuple {
        above_bass: ft.above_bass,
        alter,
        prefix,
    }
}

fn transpose_up_fourth(pitch: &Pitch) -> Pitch {
    const NATURAL: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    let from = step_index(&pitch.step);
    let to = (from + 3) % 7;
    let natural = (NATURAL[to as usize] - NATURAL[from as usize]).rem_euclid(12);
    let mut result = Pitch::new(STEPS[to as usize].clone(), pitch.octave);
    result.alter = (i32::from(pitch.alter) + 5 - natural) as i8;
    result
}

fn key_on(pitch: &Pitch, minor: bool) -> SpelledKey {
    let mut tonic = Pitch::new(pitch.step.clone(), 4);
    tonic.alter = pitch.alter;
    SpelledKey { tonic, minor }
}

fn correct_suffix_for_quality(chord: &SpelledChord, inversion: String) -> String {
    let fifth = chord.semitones_from_chord_step(5);
    let mut quality = match fifth {
        Some(6) => "o",
        Some(8) => "+",
        _ => "",
    };
    if ["o", "°", "/o", "ø"]
        .iter()
        .any(|p| inversion.starts_with(p))
        && quality == "o"
    {
        quality = "";
    }
    if let Some(seventh) = chord.semitones_from_chord_step(7)
        && seventh != 0
        && fifth == Some(6)
        && seventh == 10
        && quality == "o"
    {
        quality = "ø";
    }
    format!("{quality}{inversion}")
}

fn post_figure(chord: &SpelledChord, key: &SpelledKey) -> String {
    let pitches = chord.pitches();
    let Some(bass) = chord.bass() else {
        return String::new();
    };
    let tuples: Vec<FigureTuple> = pitches.iter().map(|p| figure_tuple(p, key, bass)).collect();
    let bass_alter = tuples[0].alter;
    let index_of =
        |pitch: Option<&Pitch>| pitch.and_then(|t| pitches.iter().position(|p| std::ptr::eq(p, t)));
    let third = index_of(chord.third());
    let fifth = index_of(chord.fifth());
    let (is_major, is_minor, is_standard) = if chord.pitch_class_cardinality() != 3 {
        (false, false, false)
    } else {
        let major = chord.is_major_triad();
        let minor = !major && chord.is_minor_triad();
        (
            major,
            minor,
            major || minor || chord.is_diminished_triad() || chord.is_augmented_triad(),
        )
    };
    let mut order: Vec<usize> = (0..pitches.len()).collect();
    order.sort_by(|&a, &b| {
        let key = |i: usize| {
            (
                -tuples[i].above_bass,
                tuples[i].alter,
                semitone(&pitches[i]),
                pitches[i].microtone_cents,
            )
        };
        key(a).cmp(&key(b))
    });
    let mut figures: Vec<String> = Vec::new();
    for i in order {
        let ft = &tuples[i];
        let mut prefix = ft.prefix.as_str();
        if ft.above_bass != 1 && Some(i) == third {
            if is_major || is_minor {
                prefix = "";
            }
        } else if ft.above_bass != 1 && Some(i) == fifth && is_standard {
            prefix = "";
        }
        if ft.above_bass == 1 {
            if ft.alter != bass_alter && !prefix.is_empty() {
                let figure = format!("{prefix}8");
                if !figures.contains(&figure) {
                    figures.insert(0, figure);
                }
            }
        } else {
            let figure = format!("{prefix}{}", ft.above_bass);
            if !figures.contains(&figure) {
                figures.push(figure);
            }
        }
    }
    let mut all = figures.concat();
    if let Some(short) = shorthand(&all) {
        all = short.to_string();
    }
    if all == "75" || all == "73" {
        all = "7".to_string();
    }
    correct_suffix_for_quality(chord, all)
}

fn is_augmented_sixth(chord: &SpelledChord) -> bool {
    chord.is_italian_augmented_sixth(true)
        || chord.is_french_augmented_sixth(true)
        || chord.is_german_augmented_sixth(true)
        || chord.is_swiss_augmented_sixth(true)
}

/// music21's `romanNumeralFromChord`. Without a key the chord's root (major
/// with a major third, else minor) is the key. With
/// `prefer_secondary_dominants`, major triads and dominant sevenths that are
/// not already V are read as V of the degree a fourth above their root.
pub fn roman_numeral_from_chord(
    chord: &SpelledChord,
    key: Option<&SpelledKey>,
    prefer_secondary_dominants: bool,
) -> Option<RomanNumeralLabel> {
    let root = chord.root()?;
    let major_third = chord.semitones_from_chord_step(3) == Some(4);
    let no_key = key.is_none();
    let mut key = key.cloned().unwrap_or_else(|| key_on(root, !major_third));
    let ft = correct_for_minor(figure_tuple(root, &key, &key.tonic), &key);
    let mut altered_key = key.clone();
    altered_key.tonic.alter = (i32::from(altered_key.tonic.alter) + ft.alter) as i8;
    let mut step_roman = ROMAN[(ft.above_bass - 1) as usize].to_string();
    if !major_third {
        step_roman = step_roman.to_lowercase();
    }
    let inversion = post_figure(chord, &altered_key);
    let mut figure = format!("{}{step_roman}{inversion}", ft.prefix);
    let mut aug6 = None;
    if !major_third
        && let Some(sub) = lookup(&MINOR_SEVENTH_SUBS, &inversion)
        && chord.is_seventh_of_type([0, 3, 7, 10])
    {
        figure = format!("{}{step_roman}{sub}", ft.prefix);
    } else if !major_third
        && let Some(sub) = lookup(&MINOR_MAJOR_SEVENTH_SUBS, &inversion)
        && chord.is_seventh_of_type([0, 3, 7, 11])
    {
        figure = format!("{}{step_roman}{sub}", ft.prefix);
    } else if !no_key
        && let Some(sub) = lookup(&AUG6_SUBS, &figure)
        && is_augmented_sixth(chord)
    {
        figure = sub.to_string();
        aug6 = Some(sub);
    } else if no_key
        && let Some(sub) = lookup(&AUG6_NO_KEY_SUBS, &figure)
        && is_augmented_sixth(chord)
    {
        figure = sub.to_string();
        aug6 = Some(sub);
        let tonic = if sub.starts_with("It") || sub.starts_with("Ge") {
            chord.fifth()
        } else {
            chord.seventh()
        };
        key = key_on(tonic?, true);
    }
    if prefer_secondary_dominants
        && step_roman != "V"
        && (chord.is_dominant_seventh() || chord.is_major_triad())
    {
        let secondary_tonic = transpose_up_fourth(root);
        if let Some(degree) = key.scale_degree(&secondary_tonic, false) {
            const MAJOR: [&str; 7] = ["I", "ii", "iii", "IV", "V", "vi", "vii"];
            const MINOR: [&str; 7] = ["i", "ii", "III", "iv", "v", "VI", "VII"];
            let secondary = if key.minor { MINOR } else { MAJOR }[usize::from(degree) - 1];
            let primary =
                roman_numeral_from_chord(chord, Some(&key_on(&secondary_tonic, false)), false)?;
            return Some(RomanNumeralLabel {
                figure: format!("{}/{secondary}", primary.figure),
                roman_numeral: primary.roman_numeral,
                scale_degree: primary.scale_degree,
                key,
            });
        }
    }
    if let Some(sub) = aug6 {
        let numeral = ["It", "Ger", "Fr", "Sw"]
            .into_iter()
            .find(|n| sub.starts_with(n))?;
        let scale_degree = if matches!(numeral, "It" | "Ger") {
            4
        } else {
            2
        };
        return Some(RomanNumeralLabel {
            figure,
            roman_numeral: numeral.to_string(),
            scale_degree,
            key,
        });
    }
    let scale_degree = ft.above_bass as u8;
    let rest = &figure[ft.prefix.len() + step_roman.len()..];
    let normally_raised = if rest.starts_with('o') || rest.starts_with('ø') {
        true
    } else if rest.starts_with('+') {
        false
    } else {
        !major_third
    };
    let mut alter =
        ft.prefix.chars().count() as i32 * if ft.prefix.starts_with('b') { -1 } else { 1 };
    if key.minor && matches!(scale_degree, 6 | 7) {
        if alter == 0 {
            if normally_raised {
                alter = 1;
            }
        } else if alter <= -1 {
            alter += 1;
        }
    }
    Some(RomanNumeralLabel {
        roman_numeral: format!("{}{step_roman}", alteration_prefix(alter)),
        figure,
        scale_degree,
        key,
    })
}

/// One chordified slice of a score read as a Roman numeral.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RomanNumeralObservation {
    pub measure: usize,
    pub beat: f64,
    pub offset: f64,
    pub duration: f64,
    /// Spelled concert pitches of the slice, low to high (`F#3`, `B-4`).
    pub pitches: Vec<String>,
    /// The key the slice is read in, as music21 prints it (`f# minor`).
    pub key: String,
    pub figure: String,
    pub roman_numeral: String,
    pub scale_degree: u8,
    pub functionality_score: u32,
    /// Riemannian function label (`T`, `Sp`, `dP`, …) when music21 names one.
    pub harmonic_function: Option<String>,
    /// music21 `commonName` of the slice (`dominant seventh chord`, …).
    pub common_name: String,
    pub sources: Vec<acorde_core::NoteAddr>,
}

/// Where [`analyze_roman_numerals`] takes its key from.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum RomanKeySource {
    /// One key for the whole score, as music21 `Score.analyze('key')`
    /// (Aarden–Essen profile) finds it.
    Global,
    /// A key estimated per measure from a centered window of this many
    /// measures on each side (Aarden–Essen profile).
    Local(usize),
    /// A key given by the caller.
    Fixed(SpelledKey),
}

/// Read every [`crate::chordify`] slice as a Roman numeral, as music21's
/// `roman.romanNumeralFromChord(chord, key)` does for each chord of
/// `Score.chordify()`.
pub fn analyze_roman_numerals(
    score: &acorde_core::Score,
    key_source: &RomanKeySource,
    prefer_secondary_dominants: bool,
) -> Vec<RomanNumeralObservation> {
    use std::collections::BTreeMap;
    let global = || {
        crate::estimate_key_with_profile(score, crate::KeyProfile::AardenEssen)
            .first()
            .map(|best| SpelledKey::from_key_signature(&best.key))
    };
    let (fixed, local): (Option<SpelledKey>, BTreeMap<usize, SpelledKey>) = match key_source {
        RomanKeySource::Fixed(key) => (Some(key.clone()), BTreeMap::new()),
        RomanKeySource::Global => (global(), BTreeMap::new()),
        RomanKeySource::Local(radius) => (
            None,
            crate::estimate_local_keys_with_aarden_essen_profile(score, *radius)
                .into_iter()
                .map(|estimate| {
                    (
                        estimate.measure,
                        SpelledKey::from_key_signature(&estimate.key),
                    )
                })
                .collect(),
        ),
    };
    let mut out = Vec::new();
    for slice in crate::chordify(score) {
        let Some(key) = fixed.as_ref().or_else(|| local.get(&slice.measure)) else {
            continue;
        };
        let chord = SpelledChord::new(slice.pitches.clone());
        let Some(label) = roman_numeral_from_chord(&chord, Some(key), prefer_secondary_dominants)
        else {
            continue;
        };
        out.push(RomanNumeralObservation {
            measure: slice.measure,
            beat: slice.beat,
            offset: slice.offset,
            duration: slice.duration,
            pitches: slice
                .pitches
                .iter()
                .map(|p| format!("{}{}", crate::pitch_name(p), p.octave))
                .collect(),
            key: label.key.name(),
            functionality_score: label.functionality_score(),
            harmonic_function: label
                .harmonic_function(false)
                .map(|f| f.label().to_string()),
            common_name: chord.common_name(),
            figure: label.figure,
            roman_numeral: label.roman_numeral,
            scale_degree: label.scale_degree,
            sources: slice.sources,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(text: &str) -> Pitch {
        let step = STEPS["CDEFGAB".find(&text[..1]).unwrap()].clone();
        let rest = &text[1..];
        let alter = rest.matches('#').count() as i8 - rest.matches('-').count() as i8;
        let mut pitch = Pitch::new(step, rest.trim_start_matches(['#', '-']).parse().unwrap());
        pitch.alter = alter;
        pitch
    }

    fn rn(names: &str, key: Option<(&str, bool)>, secondary: bool) -> RomanNumeralLabel {
        let chord = SpelledChord::new(names.split(' ').map(p).collect());
        let key = key.map(|(tonic, minor)| SpelledKey {
            tonic: p(&format!("{tonic}4")),
            minor,
        });
        roman_numeral_from_chord(&chord, key.as_ref(), secondary).unwrap()
    }

    #[test]
    fn music21_examples() {
        let c = Some(("C", false));
        assert_eq!(rn("C4 E4 G4", c, false).figure, "I");
        assert_eq!(rn("C4 E4 G4", c, true).figure, "V/IV");
        assert_eq!(rn("A-3 C4 E-4 F#4", c, false).figure, "Ger65");
        assert_eq!(rn("D4 F#4 A4 C5", c, false).figure, "II75#3");
        assert_eq!(rn("D4 F#4 A4 C5", c, true).figure, "V7/V");
        let g = rn("G3 B3 D4 F4", c, false);
        assert_eq!((g.figure.as_str(), g.functionality_score()), ("V7", 80));
        assert_eq!(
            g.harmonic_function(false),
            Some(HarmonicFunction::DominantMajor)
        );
        let vii = rn("B3 D4 F4 A-4", Some(("C", true)), false);
        assert_eq!(
            (vii.figure.as_str(), vii.roman_numeral.as_str()),
            ("viio7", "#vii")
        );
        let seven = rn("G4 B4 D5", Some(("A", true)), false);
        assert_eq!(
            (seven.figure.as_str(), seven.roman_numeral.as_str()),
            ("bVII", "VII")
        );
        assert_eq!(
            seven.harmonic_function(false).map(HarmonicFunction::label),
            Some("dP")
        );
        assert_eq!(
            seven.harmonic_function(true).map(HarmonicFunction::label),
            Some("d")
        );
        assert_eq!(rn("E4 G4 C5", None, false).figure, "I6");
    }

    #[test]
    fn score_slices_read_in_given_estimated_and_local_keys() {
        use acorde_core::{Duration, Note, Score};
        let chord = |names: &str| {
            let mut pitches = names.split(' ').map(p);
            let mut note = Note::new(pitches.next().unwrap(), Duration::Whole);
            note.pitches.extend(pitches);
            note
        };
        let mut score = Score::new("roman", 120, 4, 4, 0, 3);
        for (measure, names) in ["C4 E4 G4", "G3 B3 D4 F4", "C4 E4 G4"].iter().enumerate() {
            score.parts[0].staves[0].measures[measure].voices[0] = vec![chord(names)];
        }
        let figures = |source: &RomanKeySource, secondary: bool| -> Vec<(String, String)> {
            analyze_roman_numerals(&score, source, secondary)
                .into_iter()
                .map(|o| (o.figure, o.key))
                .collect()
        };
        let in_c: Vec<(String, String)> = ["I", "V7", "I"]
            .iter()
            .map(|f| (f.to_string(), "C major".to_string()))
            .collect();
        assert_eq!(figures(&RomanKeySource::Global, false), in_c);
        assert_eq!(figures(&RomanKeySource::Local(1), false), in_c);
        let g = RomanKeySource::Fixed(SpelledKey::parse("G major").unwrap());
        assert_eq!(figures(&g, false)[0].0, "IV");
        assert_eq!(figures(&g, true)[1].0, "V7/IV");
        let first = &analyze_roman_numerals(&score, &RomanKeySource::Global, false)[1];
        assert_eq!(first.pitches, ["G3", "B3", "D4", "F4"]);
        assert_eq!((first.measure, first.offset, first.duration), (1, 4.0, 4.0));
        assert_eq!(first.functionality_score, 80);
        assert_eq!(first.harmonic_function.as_deref(), Some("D"));
        assert_eq!(first.common_name, "dominant seventh chord");
    }
}

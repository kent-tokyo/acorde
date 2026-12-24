//! DCML harmony tables (the `harmonies/*.tsv` files of the DCML corpora,
//! standard v2) read as Roman numerals, as music21's
//! `romanText.tsvConverter.TsvHandler(path, dcml_version=2)` reads them.
//!
//! Each row's label becomes a music21 figure: `%` is half-diminished,
//! added and replaced tones in parentheses become `[addN]` and `[noN]`
//! (`V(64)` is `Cad64`), a major-minor seventh on a numeral other than `V`
//! gets music21's `d` prefix, and the local key (a numeral relative to the
//! global key) becomes a key of its own. The figure is then realized with
//! [`roman_numeral_chord_with`] with lowered sixth and seventh degrees in
//! minor, as music21 does for DCML labels.

use crate::chord_identity::{SpelledChord, SpelledKey, pitch_name};
use crate::roman_figure::{Minor67Default, RomanNumeralChord, roman_numeral_chord_with};
use serde::{Deserialize, Serialize};

/// One row of a DCML harmony table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DcmlHarmony {
    /// Measure number (`mn`).
    pub measure_number: i64,
    /// First or second ending (`volta`), when the row is in one.
    pub volta: Option<u32>,
    /// Beat as music21 counts it: quarter notes from the bar start, plus one.
    pub beat: f64,
    /// The label as written (`chord`).
    pub label: String,
    /// What music21 makes of the row.
    pub reading: DcmlReading,
}

/// A row read as a Roman numeral, as no chord, or not at all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum DcmlReading {
    /// The music21 figure, the key it is read in (the local key, or the
    /// key a `/` tonicizes is part of the figure), and the realized chord.
    Roman {
        figure: String,
        key: SpelledKey,
        chord: Box<RomanNumeralChord>,
    },
    /// `@none`: no harmony.
    NoChord,
    /// A row with no chord in it (only a phrase or pedal marker), read in
    /// `key`; music21 makes it a Roman numeral without pitches.
    Empty { key: SpelledKey },
    /// A label or key music21 cannot read (it raises).
    Unreadable { reason: String },
}

/// A table that is not a DCML v2 harmony table.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DcmlTsvError {
    #[error("the table has no `{0}` column")]
    MissingColumn(&'static str),
    #[error("row {row}: cannot read `{column}` value {value:?}")]
    Value {
        row: usize,
        column: &'static str,
        value: String,
    },
}

fn tsv_fields(line: &str) -> Vec<String> {
    line.split('\t')
        .map(|field| {
            let field = field.strip_suffix('\r').unwrap_or(field);
            match field
                .strip_prefix('"')
                .and_then(|inner| inner.strip_suffix('"'))
            {
                Some(inner) => inner.replace("\"\"", "\""),
                None => field.to_string(),
            }
        })
        .collect()
}

/// music21's `characterSwaps(..., direction='DCML-m21')`.
fn character_swaps(text: &str) -> String {
    text.replace('%', "ø").replace("M7", "7")
}

/// `re.sub(r'(\d+)(?![]\d])', r'd\1', chord)`: a `d` before every run of
/// digits that is not closed by `]`.
fn prefix_dominant_figures(chord: &str) -> String {
    let chars: Vec<char> = chord.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let mut j = i;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            if chars.get(j) != Some(&']') {
                out.push('d');
            }
            out.extend(&chars[i..j]);
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn is_figure(text: &str) -> bool {
    // `\d*(?:/\d+)*`, the whole text.
    let mut parts = text.split('/');
    let first = parts.next().unwrap_or("");
    first.chars().all(|c| c.is_ascii_digit())
        && parts.all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

/// music21's `handleAddedTones`: DCML `(…)` added and replaced tones as
/// `[noN]` and `[addN]`.
fn handle_added_tones(chord: &str) -> String {
    let Some(open) = chord.find('(') else {
        return chord.to_string();
    };
    let Some(close) = chord.rfind(')').filter(|&close| close > open) else {
        return chord.to_string();
    };
    let primary = &chord[..open];
    let added = &chord[open + 1..close];
    let rest = &chord[close + 1..];
    let secondary = if rest.starts_with('/') { rest } else { "" };
    let figure_start = (0..=primary.len())
        .filter(|&k| primary.is_char_boundary(k))
        .find(|&k| is_figure(&primary[k..]))
        .unwrap_or(primary.len());
    let figure = &primary[figure_start..];
    if primary == "V" && added == "64" {
        return format!("Cad64{secondary}");
    }
    let threshold = if matches!(figure, "" | "5" | "53" | "5/3" | "3" | "7") {
        7
    } else {
        8
    };
    let chars: Vec<char> = added.chars().collect();
    let (mut additions, mut omissions) = (String::new(), String::new());
    let mut i = 0;
    while i < chars.len() {
        let mut j = i;
        let sign = chars.get(j).copied().filter(|c| matches!(c, '+' | '-'));
        j += usize::from(sign.is_some());
        let direction = chars.get(j).copied().filter(|c| matches!(c, '^' | 'v'));
        j += usize::from(direction.is_some());
        let mut alteration = String::new();
        if let Some(&first) = chars.get(j).filter(|c| matches!(c, '#' | 'b')) {
            while chars.get(j) == Some(&first) {
                alteration.push(first);
                j += 1;
            }
        }
        let Some(digit) = chars.get(j).and_then(|c| c.to_digit(10)) else {
            i += 1;
            continue;
        };
        let mut factor = digit;
        j += 1;
        if digit == 1
            && let Some(next) = chars.get(j).and_then(|c| c.to_digit(10))
        {
            factor = 10 + next;
            j += 1;
        }
        i = j;
        if sign == Some('-') {
            omissions.push_str(&format!("[no{factor}]"));
            continue;
        }
        let replace_above =
            if sign == Some('+') || factor >= threshold || matches!(factor, 1 | 3 | 5) {
                None
            } else if matches!(factor, 2 | 4 | 6) {
                Some(alteration == "#" || direction == Some('^'))
            } else {
                Some(alteration != "b" && direction != Some('v'))
            };
        match replace_above {
            Some(true) => omissions.push_str(&format!("[no{}]", factor + 1)),
            Some(false) => omissions.push_str(&format!("[no{}]", i64::from(factor) - 1)),
            None => {}
        }
        let factor = if factor == 0 { 7 } else { factor };
        additions.push_str(&format!("[add{alteration}{factor}]"));
    }
    format!("{primary}{omissions}{additions}{secondary}")
}

fn flat_chord(figure: &str, key: &SpelledKey) -> Result<RomanNumeralChord, String> {
    roman_numeral_chord_with(figure, key, Minor67Default::Flat, Minor67Default::Flat)
        .map_err(|error| format!("{figure} in {}: {error}", key.name()))
}

/// music21's `getLocalKey`: a numeral read in `global` as a key of its own.
fn local_key(numeral: &str, global: &SpelledKey) -> Result<SpelledKey, String> {
    let chord = flat_chord(numeral, global)?;
    let spelled = SpelledChord::new(chord.pitches.clone());
    let minor = if spelled.is_major_triad() {
        false
    } else if spelled.is_minor_triad() {
        true
    } else {
        return Err(format!("local key {numeral} is not a major or minor triad"));
    };
    Ok(SpelledKey {
        tonic: chord.root,
        minor,
    })
}

struct Columns {
    chord: usize,
    mn: usize,
    mn_onset: usize,
    volta: Option<usize>,
    globalkey: usize,
    localkey: usize,
    numeral: Option<usize>,
    form: Option<usize>,
    figbass: Option<usize>,
    relativeroot: Option<usize>,
    chord_type: Option<usize>,
}

fn onset(value: &str) -> Option<f64> {
    if let Ok(value) = value.parse::<f64>() {
        return Some(value);
    }
    let (numerator, denominator) = value.split_once('/')?;
    let numerator: f64 = numerator.parse().ok()?;
    let denominator: f64 = denominator.parse().ok()?;
    (denominator != 0.0).then_some(numerator / denominator)
}

fn read_row(fields: &[String], columns: &Columns) -> DcmlReading {
    let get = |index: Option<usize>| index.and_then(|i| fields.get(i)).map_or("", String::as_str);
    let numeral = get(columns.numeral);
    if numeral == "@none" {
        return DcmlReading::NoChord;
    }
    let global_text = get(Some(columns.globalkey));
    let Some(global) = SpelledKey::parse(global_text) else {
        return DcmlReading::Unreadable {
            reason: format!("global key {global_text:?}"),
        };
    };
    let local_text = character_swaps(get(Some(columns.localkey)));
    let mut chord = get(Some(columns.chord)).replace('%', "ø");
    chord = handle_added_tones(&chord);
    if get(columns.chord_type) == "Mm7" && numeral != "V" {
        chord = prefix_dominant_figures(&chord);
    }
    let figure = if chord.is_empty() {
        let numeral = character_swaps(numeral);
        let relative = character_swaps(get(columns.relativeroot));
        let mut combined = format!(
            "{numeral}{}{}",
            get(columns.form).replace('%', "ø"),
            get(columns.figbass)
        );
        if !relative.is_empty() {
            combined.push('/');
            combined.push_str(&relative);
        }
        combined
    } else {
        chord
    };
    let key = if local_text
        .chars()
        .any(|c| matches!(c.to_ascii_lowercase(), 'i' | 'v'))
    {
        match local_key(&local_text, &global) {
            Ok(key) => key,
            Err(reason) => return DcmlReading::Unreadable { reason },
        }
    } else {
        match SpelledKey::parse(&local_text) {
            Some(key) => key,
            None => {
                return DcmlReading::Unreadable {
                    reason: format!("local key {local_text:?}"),
                };
            }
        }
    };
    if figure.is_empty() {
        return DcmlReading::Empty { key };
    }
    match flat_chord(&figure, &key) {
        Ok(chord) => DcmlReading::Roman {
            figure: chord.figure.clone(),
            key,
            chord: Box::new(chord),
        },
        Err(reason) => DcmlReading::Unreadable { reason },
    }
}

/// Read a DCML v2 harmony table (tab-separated, with a header row) as
/// music21's `TsvHandler(path, dcml_version=2)` does.
///
/// On the harmony tables of 19 DCML corpora (608 tables, 112,478 rows)
/// every row agrees with music21 10.5.2: measure, ending, beat, figure,
/// key and pitches, or no chord.
pub fn read_dcml_harmonies(text: &str) -> Result<Vec<DcmlHarmony>, DcmlTsvError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    let header = tsv_fields(lines.next().unwrap_or(""));
    let find = |name: &'static str| header.iter().position(|column| column == name);
    let need = |name: &'static str| find(name).ok_or(DcmlTsvError::MissingColumn(name));
    let columns = Columns {
        chord: need("chord")?,
        mn: need("mn")?,
        mn_onset: need("mn_onset")?,
        volta: find("volta"),
        globalkey: need("globalkey")?,
        localkey: need("localkey")?,
        numeral: find("numeral"),
        form: find("form"),
        figbass: find("figbass"),
        relativeroot: find("relativeroot"),
        chord_type: find("chord_type"),
    };
    let mut rows = Vec::new();
    for (index, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let fields = tsv_fields(line);
        let field = |i: usize| fields.get(i).map_or("", String::as_str);
        let bad = |column: &'static str, value: &str| DcmlTsvError::Value {
            row: index + 2,
            column,
            value: value.to_string(),
        };
        let measure_number = field(columns.mn)
            .parse()
            .map_err(|_| bad("mn", field(columns.mn)))?;
        let mn_onset = onset(field(columns.mn_onset))
            .ok_or_else(|| bad("mn_onset", field(columns.mn_onset)))?;
        let volta = match columns.volta.map(field).filter(|value| !value.is_empty()) {
            Some(value) => Some(value.parse().map_err(|_| bad("volta", value))?),
            None => None,
        };
        rows.push(DcmlHarmony {
            measure_number,
            volta,
            beat: mn_onset * 4.0 + 1.0,
            label: field(columns.chord).to_string(),
            reading: read_row(&fields, &columns),
        });
    }
    Ok(rows)
}

impl DcmlHarmony {
    /// `figure`, `key` (`E- major`) and pitch names with octaves (`B-4`),
    /// as music21 prints them; `None` for no chord or an unreadable row.
    pub fn music21_names(&self) -> Option<(String, String, Vec<String>)> {
        match &self.reading {
            DcmlReading::Roman { figure, key, chord } => Some((
                figure.clone(),
                music21_key_name(key),
                chord
                    .pitches
                    .iter()
                    .map(|p| format!("{}{}", pitch_name(p), p.octave))
                    .collect(),
            )),
            DcmlReading::Empty { key } => Some((String::new(), music21_key_name(key), Vec::new())),
            _ => None,
        }
    }
}

fn music21_key_name(key: &SpelledKey) -> String {
    format!(
        "{} {}",
        pitch_name(&key.tonic),
        if key.minor { "minor" } else { "major" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn added_tones_follow_music21() {
        for (dcml, music21) in [
            ("V(64)", "Cad64"),
            ("i(4+2)", "i[no3][add4][add2]"),
            ("Viio7(b4-5)/V", "Viio7[no3][no5][addb4]/V"),
            ("vi(#74)", "vi[no3][add#7][add4]"),
            ("ii6(11#7b6)", "ii6[no8][no5][add11][add#7][addb6]"),
            ("i(#0)", "i[no1][add#7]"),
            ("I(b0)", "I[no-1][addb7]"),
            ("V(64)/V", "Cad64/V"),
            ("IV", "IV"),
            ("I(9", "I(9"),
        ] {
            assert_eq!(handle_added_tones(dcml), music21, "{dcml}");
        }
        assert_eq!(prefix_dominant_figures("IV65"), "IVd65");
        assert_eq!(prefix_dominant_figures("I7[add13]"), "Id7[add13]");
        assert_eq!(character_swaps("ii%M7"), "iiø7");
    }

    #[test]
    fn rows_read_as_music21_reads_them() {
        let table = "mc\tmn\tmn_onset\ttimesig\tvolta\tlabel\tglobalkey\tlocalkey\tpedal\tchord\tnumeral\tform\tfigbass\tchanges\trelativeroot\tcadence\tchord_type\n\
            1\t1\t0\t4/4\t\tF.I\tF\tI\t\tI\tI\t\t\t\t\t\tM\n\
            1\t1\t1/4\t4/4\t\tviio6\tF\tI\t\tviio6\tvii\to\t6\t\t\t\to\n\
            2\t2\t1/2\t4/4\t1\tV7/vi\tF\tI\t\tV7/vi\tV\t\t7\t\tvi\tPAC\tMm7\n\
            3\t3\t0\t4/4\t\tii%7(6)\tF\tvi\t\tii%7(6)\tii\t%\t7\t6\t\t\t%7\n\
            4\t4\t0\t4/4\t\t@none\tF\tI\t\t@none\t@none\t\t\t\t\t\t\n\
            5\t5\t0\t4/4\t\tIV7\tF\tI\t\tIV7\tIV\t\t7\t\t\t\tMm7\n";
        let rows = read_dcml_harmonies(table).unwrap();
        assert_eq!(rows.len(), 6);
        let names: Vec<_> = rows.iter().map(DcmlHarmony::music21_names).collect();
        assert_eq!(
            names[0],
            Some((
                "I".into(),
                "F major".into(),
                vec!["F4".into(), "A4".into(), "C5".into()]
            ))
        );
        assert_eq!(rows[1].beat, 2.0);
        assert_eq!(names[1].as_ref().unwrap().0, "viio6");
        assert_eq!(rows[2].volta, Some(1));
        assert_eq!(names[2].as_ref().unwrap().0, "V7/vi");
        let (figure, key, _) = names[3].clone().unwrap();
        assert_eq!(
            (figure.as_str(), key.as_str()),
            ("iiø7[no5][add6]", "D minor")
        );
        assert_eq!(rows[4].reading, DcmlReading::NoChord);
        assert_eq!(names[5].as_ref().unwrap().0, "IVd7");
        assert!(matches!(
            read_dcml_harmonies("mn\tchord\n"),
            Err(DcmlTsvError::MissingColumn("mn_onset"))
        ));
        let bad = table.replace("1\t1\t1/4", "1\tx\t1/4");
        assert!(matches!(
            read_dcml_harmonies(&bad),
            Err(DcmlTsvError::Value {
                row: 3,
                column: "mn",
                ..
            })
        ));
    }
}

//! Bagpipe Music Writer (`.bww`) import: Highland pipe tunes with their embellishments.

use crate::report::Diagnostic;
use crate::stream::{Bar, Item, MAX_NOTES, StreamStaff, assemble};
use crate::{Error, ImportReport, MAX_INPUT_BYTES, REPORT_SCHEMA_VERSION};
use acorde_core::{
    Articulation, Duration, Note, Pitch, Score, Step, TimeSignature, TimeSymbol, TupletBoundary,
    TupletInfo,
};
use std::collections::{BTreeMap, HashMap};

mod table;
#[cfg(test)]
mod tests;

/// General MIDI bagpipe.
const PROGRAM: u8 = 109;

/// Parse a `.bww` file into a Score, discarding diagnostics.
pub fn parse_bww(data: &[u8]) -> Result<Score, Error> {
    parse_bww_with_report(data).map(|report| report.score)
}

/// Parse a `.bww` file, reporting what is not imported.
pub fn parse_bww_with_report(data: &[u8]) -> Result<ImportReport, Error> {
    if data.len() > MAX_INPUT_BYTES {
        return Err(Error::TooLarge(data.len()));
    }
    let text = match std::str::from_utf8(data) {
        Ok(text) => text.to_string(),
        Err(_) => data.iter().map(|&b| char::from(b)).collect(),
    };
    let mut reader = Reader {
        embellishments: table::EMBELLISHMENTS
            .split_whitespace()
            .filter_map(|entry| entry.split_once('='))
            .collect(),
        items: Vec::new(),
        notes: 0,
        written: 0,
        title: None,
        composer: None,
        tempo: None,
        tie: false,
        triplet: 0,
        losses: BTreeMap::new(),
    };
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if let Some(quoted) = line.strip_prefix('"') {
            reader.heading(quoted);
        } else if let Some(tempo) = line.strip_prefix("TuneTempo,") {
            reader.tempo = tempo.trim().parse().ok().filter(|t| *t > 0);
        } else if !line.starts_with("Bagpipe") && !line.contains(',') {
            for token in line.split_whitespace() {
                reader.token(token)?;
            }
        }
    }
    if reader.written == 0 {
        return Err(Error::Empty);
    }
    let mut items = std::mem::take(&mut reader.items);
    if let Some(tempo) = reader.tempo {
        items.insert(0, Item::Tempo(tempo));
    }
    let stream = StreamStaff {
        name: "Bagpipe".to_string(),
        midi_program: Some(PROGRAM),
        voices: vec![items],
        ..StreamStaff::default()
    };
    let (mut score, _) = assemble(vec![stream], false);
    score.metadata.title = reader.title.take().unwrap_or_default();
    score.metadata.composer = reader.composer.take().unwrap_or_default();
    Ok(ImportReport {
        schema_version: REPORT_SCHEMA_VERSION,
        format: "bww".to_string(),
        score,
        diagnostics: reader
            .losses
            .iter()
            .map(|(code, (reason, count))| {
                Diagnostic::warning(*code, format!("{reason} ({count}×)"))
            })
            .collect(),
    })
}

struct Reader {
    embellishments: HashMap<&'static str, &'static str>,
    items: Vec<Item>,
    /// Notes including grace notes, and the melody notes among them.
    notes: usize,
    written: usize,
    title: Option<String>,
    composer: Option<String>,
    tempo: Option<u16>,
    /// The next note starts a tie.
    tie: bool,
    /// Notes still to be read in an open triplet: non-zero inside one.
    triplet: usize,
    losses: BTreeMap<&'static str, (&'static str, usize)>,
}

impl Reader {
    fn loss(&mut self, code: &'static str, reason: &'static str) {
        self.losses.entry(code).or_insert((reason, 0)).1 += 1;
    }

    /// `"Title",(T,…)`: T is the title, M the composer.
    fn heading(&mut self, quoted: &str) {
        let Some((value, kind)) = quoted.split_once("\",(") else {
            return;
        };
        match kind.split(',').next() {
            Some("T") => self.title = Some(value.to_string()),
            Some("M") => self.composer = Some(value.to_string()),
            _ => {}
        }
    }

    fn last_note(&mut self) -> Option<&mut Note> {
        self.items.iter_mut().rev().find_map(|item| match item {
            Item::Note(note) if !note.is_grace => Some(&mut **note),
            _ => None,
        })
    }

    fn push(&mut self, note: Note) -> Result<(), Error> {
        self.notes += 1;
        if self.notes > MAX_NOTES {
            return Err(Error::Bww(format!("more than {MAX_NOTES} notes")));
        }
        self.items.push(Item::Note(Box::new(note)));
        Ok(())
    }

    fn token(&mut self, token: &str) -> Result<(), Error> {
        match token {
            "&" | "sharpf" | "sharpc" => {
                // The pipe's scale: every tune is written with F and C sharp.
                if token == "&" && self.items.is_empty() {
                    self.items.push(Item::Key(2));
                }
            }
            "!" | "!t" => self.items.push(Item::Bar(Bar::Single)),
            "!!" | "!!t" => self.items.push(Item::Bar(Bar::Double)),
            "!I" => self.items.push(Item::Bar(Bar::Final)),
            "I!" => {}
            "I!''" => self.items.push(Item::Bar(Bar::RepeatStart)),
            "''!I" => self.items.push(Item::Bar(Bar::RepeatEnd)),
            "'1" => self.items.push(Item::Volta(vec![1])),
            "'2" => self.items.push(Item::Volta(vec![2])),
            "_'" | "space" => {}
            "segno" => self.items.push(Item::Navigation("Segno")),
            "dalsegno" => self.items.push(Item::Navigation("DalSegno")),
            "C" => self.time(4, 4, Some(TimeSymbol::Common)),
            "C_" => self.time(2, 2, Some(TimeSymbol::Cut)),
            "^ts" => self.tie = true,
            "^te" => {}
            "^3s" => self.triplet = 1,
            "^3e" => self.close_triplet(),
            _ => self.other(token)?,
        }
        Ok(())
    }

    fn time(&mut self, numerator: u8, denominator: u8, symbol: Option<TimeSymbol>) {
        self.items.push(Item::Time(
            Some(TimeSignature {
                numerator,
                denominator,
            }),
            symbol,
        ));
    }

    fn close_triplet(&mut self) {
        let count = self.triplet.saturating_sub(1);
        self.triplet = 0;
        let mut seen = 0;
        for item in self.items.iter_mut().rev() {
            if seen == count {
                break;
            }
            if let Item::Note(note) = item
                && !note.is_grace
            {
                if seen == 0 {
                    note.tuplet_boundary = Some(TupletBoundary::Stop);
                } else if seen + 1 == count {
                    note.tuplet_boundary = Some(TupletBoundary::Start);
                }
                seen += 1;
            }
        }
    }

    /// Time signatures, notes, rests, dots and embellishments.
    fn other(&mut self, token: &str) -> Result<(), Error> {
        if let Some((head, tail)) = token.split_once('_') {
            if let (Ok(numerator), Ok(denominator)) = (head.parse::<u8>(), tail.parse::<u8>())
                && numerator > 0
                && denominator.is_power_of_two()
            {
                self.time(numerator, denominator, None);
                return Ok(());
            }
            let value = match tail {
                "1" => Some(Duration::Whole),
                "2" => Some(Duration::Half),
                "4" => Some(Duration::Quarter),
                "8" => Some(Duration::Eighth),
                "16" => Some(Duration::Sixteenth),
                "32" => Some(Duration::ThirtySecond),
                _ => None,
            };
            // `r` and `l` only say which way the flag or beam points.
            let name = head.strip_suffix(['r', 'l']).unwrap_or(head);
            if let Some(value) = value {
                if name == "REST" {
                    return self.note(Note::rest(value));
                }
                if let Some(pitch) = pipe_pitch(name) {
                    return self.note(Note::new(pitch, value));
                }
            }
        }
        let dots = token.chars().take_while(|&c| c == '\'').count();
        if dots > 0
            && token[dots..].chars().all(|c| c.is_ascii_lowercase())
            && let Some(note) = self.last_note()
        {
            note.dot_count = dots.min(2) as u8;
            return Ok(());
        }
        if token.starts_with("fermat")
            && let Some(note) = self.last_note()
        {
            note.articulations.push(Articulation::Fermata);
            return Ok(());
        }
        if let Some(graces) = self.embellishments.get(token).copied() {
            for letter in graces.chars() {
                let Some(pitch) = grace_pitch(letter) else {
                    continue;
                };
                let mut note = Note::new(pitch, Duration::ThirtySecond);
                note.is_grace = true;
                self.push(note)?;
            }
            return Ok(());
        }
        self.loss(
            "bww.unsupported-token",
            "an embellishment or mark is not imported",
        );
        Ok(())
    }

    fn note(&mut self, mut note: Note) -> Result<(), Error> {
        self.written += 1;
        if std::mem::take(&mut self.tie) {
            note.tie_start = true;
        } else if self.last_note().is_some_and(|previous| previous.tie_start) {
            note.tie_end = true;
        }
        if self.triplet > 0 {
            note.tuplet = Some(TupletInfo {
                actual_notes: 3,
                normal_notes: 2,
            });
            self.triplet += 1;
        }
        self.push(note)
    }
}

fn pipe_pitch(name: &str) -> Option<Pitch> {
    grace_pitch(match name {
        "LG" => 'g',
        "LA" => 'a',
        "B" => 'b',
        "C" => 'c',
        "D" => 'd',
        "E" => 'e',
        "F" => 'f',
        "HG" => 'G',
        "HA" => 'A',
        _ => return None,
    })
}

fn grace_pitch(letter: char) -> Option<Pitch> {
    let (step, octave, alter) = match letter {
        'g' => (Step::G, 4, 0),
        'a' => (Step::A, 4, 0),
        'b' => (Step::B, 4, 0),
        'c' => (Step::C, 5, 1),
        'd' => (Step::D, 5, 0),
        'e' => (Step::E, 5, 0),
        'f' => (Step::F, 5, 1),
        'G' => (Step::G, 5, 0),
        'A' => (Step::A, 5, 0),
        _ => return None,
    };
    Some(Pitch::with_alter(step, octave, alter))
}

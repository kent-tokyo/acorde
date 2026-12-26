//! Humdrum `**kern` export.
//!
//! Every staff is one top-level spine, the lowest first. A staff with several voices splits its
//! spine with `*^` for the bars that need it. Clef, key and meter changes are written at the
//! barline that starts their bar. Lyrics, dynamics and other spines are not written.

use crate::Error;
use crate::fraction::Fraction;
use crate::report::Diagnostic;
use acorde_core::{
    Articulation, Barline, BeamState, Clef, Duration, KeySignature, Measure, Note, Pitch, Score,
    Staff, Step, TimeSymbol,
};
use std::fmt::Write;

const MAX_DIAGNOSTICS: usize = 1_024;

/// Serialize a score to Humdrum `**kern`.
pub fn serialize_kern(score: &Score) -> Result<String, Error> {
    Ok(write_score(score)?.0)
}

struct Spine<'a> {
    staff: &'a Staff,
    part_index: usize,
    staff_index: usize,
    name: &'a str,
    short_name: &'a str,
    /// Sub-spines open at this point of the output.
    open: usize,
}

pub(crate) fn write_score(score: &Score) -> Result<(String, Vec<Diagnostic>), Error> {
    let materialized = score.with_legacy_spanner_flags();
    let score: &Score = &materialized;
    let mut spines: Vec<Spine<'_>> = score
        .parts
        .iter()
        .enumerate()
        .flat_map(|(part_index, part)| {
            part.staves
                .iter()
                .enumerate()
                .map(move |(staff_index, staff)| Spine {
                    staff,
                    part_index,
                    staff_index,
                    name: &part.name,
                    short_name: &part.short_name,
                    open: 1,
                })
        })
        .collect();
    // Humdrum lists the lowest staff first.
    spines.reverse();
    if spines.is_empty() {
        return Err(Error::Empty);
    }
    let mut writer = Writer {
        out: String::new(),
        diagnostics: Vec::new(),
    };
    writer.score(score, &mut spines);
    Ok((writer.out, writer.diagnostics))
}

struct Writer {
    out: String,
    diagnostics: Vec<Diagnostic>,
}

/// A token at an onset within a bar.
struct Event {
    onset: Fraction,
    grace: bool,
    token: String,
}

impl Writer {
    fn loss(&mut self, code: &str, reason: &str, location: String) {
        if self.diagnostics.len() >= MAX_DIAGNOSTICS
            || self
                .diagnostics
                .iter()
                .any(|d| d.code == code && d.source_location.as_deref() == Some(&location))
        {
            return;
        }
        let mut diagnostic = Diagnostic::warning(code, reason);
        diagnostic.source_location = Some(location);
        self.diagnostics.push(diagnostic);
    }

    fn row(&mut self, tokens: &[String]) {
        self.out.push_str(&tokens.join("\t"));
        self.out.push('\n');
    }

    /// One token per spine, repeated over its open sub-spines.
    fn spread(&mut self, spines: &[Spine<'_>], token: impl Fn(usize, &Spine<'_>) -> String) {
        let mut tokens = Vec::new();
        for (index, spine) in spines.iter().enumerate() {
            let value = token(index, spine);
            tokens.extend(std::iter::repeat_n(value, spine.open));
        }
        self.row(&tokens);
    }

    fn score(&mut self, score: &Score, spines: &mut [Spine<'_>]) {
        let metadata = &score.metadata;
        for (key, value) in [
            ("COM", &metadata.composer),
            ("LYR", &metadata.lyricist),
            ("OTL", &metadata.title),
        ] {
            if !value.is_empty() {
                let _ = writeln!(self.out, "!!!{key}: {}", value.replace(['\n', '\r'], " "));
            }
        }
        if score.parts.iter().any(|part| part.staves.len() > 1) {
            self.loss(
                "humdrum.export-split-part",
                "each staff of a multi-staff part is written as its own spine",
                "/score".to_string(),
            );
        }
        self.spread(spines, |_, _| "**kern".to_string());
        if spines.iter().any(|s| !s.name.is_empty()) {
            self.spread(spines, |_, s| tandem("I\"", s.name));
        }
        if spines.iter().any(|s| !s.short_name.is_empty()) {
            self.spread(spines, |_, s| tandem("I'", s.short_name));
        }

        let measure_count = spines
            .iter()
            .map(|s| s.staff.measures.len())
            .max()
            .unwrap_or(0);
        let mut meter = score.settings.time_signature.clone();
        let mut key = score.settings.key_signature.clone();
        let mut tempo_written = false;
        let empty = Measure::default();
        for index in 0..measure_count {
            let bars: Vec<&Measure> = spines
                .iter()
                .map(|s| s.staff.measures.get(index).unwrap_or(&empty))
                .collect();
            if index > 0 {
                let previous: Vec<&Measure> = spines
                    .iter()
                    .map(|s| s.staff.measures.get(index - 1).unwrap_or(&empty))
                    .collect();
                self.barline(spines, index, previous[0], bars[0]);
            }
            self.signatures(spines, index, &bars, &meter, &key);
            if let Some(time) = bars.iter().find_map(|m| m.time_sig.as_ref()) {
                meter = time.clone();
            }
            if let Some(signature) = bars.iter().find_map(|m| m.key_sig.as_ref()) {
                key = signature.clone();
            }
            let tempo = bars
                .iter()
                .find_map(|m| m.tempo)
                .or((!tempo_written && index == 0).then_some(score.settings.tempo_bpm));
            if let Some(bpm) = tempo {
                tempo_written = true;
                self.spread(spines, |_, _| format!("*MM{bpm}"));
            }
            let counts: Vec<usize> = bars
                .iter()
                .map(|m| {
                    (0..4)
                        .rev()
                        .find(|&v| !m.voices[v].is_empty())
                        .map_or(1, |v| v + 1)
                })
                .collect();
            self.resize(spines, &counts);
            let length = bars
                .iter()
                .map(|m| Fraction::from_beats(m.duration_beats(&meter)))
                .next()
                .unwrap_or(Fraction::ZERO);
            self.measure(spines, &bars, length, index);
        }
        if let Some(last) = spines.first().and_then(|s| s.staff.measures.last()) {
            let token = match last.barline_right {
                Barline::RepeatEnd | Barline::RepeatBoth => "=:|!",
                _ => "==",
            };
            self.spread(spines, |_, _| token.to_string());
        }
        self.spread(spines, |_, _| "*-".to_string());
    }

    /// Split or join sub-spines so each staff has `counts` of them.
    fn resize(&mut self, spines: &mut [Spine<'_>], counts: &[usize]) {
        // Join first, one staff per row: adjacent `*v` of two staves would merge them.
        for target in 0..spines.len() {
            if spines[target].open <= counts[target] {
                continue;
            }
            let mut tokens = Vec::new();
            for (index, spine) in spines.iter().enumerate() {
                let token = if index == target { "*v" } else { "*" };
                tokens.extend(std::iter::repeat_n(token.to_string(), spine.open));
            }
            self.row(&tokens);
            spines[target].open = 1;
        }
        while spines
            .iter()
            .zip(counts)
            .any(|(spine, &count)| spine.open < count)
        {
            let mut tokens = Vec::new();
            let mut grown = Vec::new();
            for (index, spine) in spines.iter().enumerate() {
                let split = spine.open < counts[index];
                for sub in 0..spine.open {
                    let last = sub + 1 == spine.open;
                    tokens.push(if split && last { "*^" } else { "*" }.to_string());
                }
                if split {
                    grown.push(index);
                }
            }
            self.row(&tokens);
            for index in grown {
                spines[index].open += 1;
            }
        }
    }

    fn barline(&mut self, spines: &[Spine<'_>], index: usize, previous: &Measure, next: &Measure) {
        let end = matches!(
            previous.barline_right,
            Barline::RepeatEnd | Barline::RepeatBoth
        );
        let start = matches!(
            next.barline_left,
            Barline::RepeatStart | Barline::RepeatBoth
        );
        let style = match (end, start) {
            (true, true) => ":|!|:",
            (true, false) => ":|!",
            (false, true) => "!|:",
            _ => match previous.barline_right {
                Barline::Final => "=",
                Barline::Double => "||",
                Barline::Invisible => "-",
                _ => "",
            },
        };
        let number = index + 1;
        let token = if style == "=" {
            format!("=={number}")
        } else {
            format!("={number}{style}")
        };
        self.spread(spines, |_, _| token.clone());
        if previous.volta.is_some() || next.volta.is_some() {
            self.loss(
                "humdrum.export-unsupported-volta",
                "first and second endings are not written",
                format!("/score/measure/{number}"),
            );
        }
    }

    fn signatures(
        &mut self,
        spines: &[Spine<'_>],
        index: usize,
        bars: &[&Measure],
        meter: &acorde_core::TimeSignature,
        key: &KeySignature,
    ) {
        let opening = index == 0;
        if opening || bars.iter().any(|m| m.clef.is_some()) {
            self.spread(spines, |i, spine| {
                match bars[i]
                    .clef
                    .as_ref()
                    .or(opening.then_some(&spine.staff.clef))
                {
                    Some(clef) => format!("*clef{}", clef_code(clef)),
                    None => "*".to_string(),
                }
            });
        }
        if opening || bars.iter().any(|m| m.key_sig.is_some()) {
            let signature = bars.iter().find_map(|m| m.key_sig.as_ref()).unwrap_or(key);
            self.spread(spines, |_, _| key_signature(signature));
            if let Some(token) = key_designation(signature) {
                self.spread(spines, |_, _| token.clone());
            }
        }
        if opening || bars.iter().any(|m| m.time_sig.is_some()) {
            let time = bars
                .iter()
                .find_map(|m| m.time_sig.as_ref())
                .unwrap_or(meter);
            self.spread(spines, |_, _| {
                format!("*M{}/{}", time.numerator, time.denominator)
            });
            if let Some(symbol) = bars.iter().find_map(|m| m.time_symbol) {
                let code = match symbol {
                    TimeSymbol::Cut => "c|",
                    _ => "c",
                };
                self.spread(spines, |_, _| format!("*met({code})"));
            }
        }
    }

    fn measure(
        &mut self,
        spines: &[Spine<'_>],
        bars: &[&Measure],
        length: Fraction,
        measure_index: usize,
    ) {
        // Every sub-spine's events, in the order the columns are written.
        let mut columns: Vec<Vec<Event>> = Vec::new();
        for (index, spine) in spines.iter().enumerate() {
            for (voice, notes) in bars[index].voices.iter().enumerate().take(spine.open) {
                let location = format!(
                    "/score/part/{}/staff/{}/measure/{}/voice/{}",
                    spine.part_index + 1,
                    spine.staff_index + 1,
                    measure_index + 1,
                    voice + 1
                );
                columns.push(self.voice(notes, length, &location));
            }
        }
        let mut onsets: Vec<Fraction> = columns.iter().flatten().map(|event| event.onset).collect();
        onsets.sort_by(|a, b| {
            if a == b {
                std::cmp::Ordering::Equal
            } else if a.less_than(*b) {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            }
        });
        onsets.dedup();
        for onset in onsets {
            let at = |column: &Vec<Event>, grace: bool| -> Vec<String> {
                column
                    .iter()
                    .filter(|e| e.onset == onset && e.grace == grace)
                    .map(|e| e.token.clone())
                    .collect()
            };
            // Grace notes take their own rows before the notes they ornament.
            let graces: Vec<Vec<String>> = columns.iter().map(|c| at(c, true)).collect();
            let rows = graces.iter().map(Vec::len).max().unwrap_or(0);
            for row in 0..rows {
                let tokens: Vec<String> = graces
                    .iter()
                    .map(|g| {
                        // Right-aligned: the last grace note sits next to its main note.
                        (row + g.len())
                            .checked_sub(rows)
                            .and_then(|i| g.get(i))
                            .cloned()
                            .unwrap_or_else(|| ".".to_string())
                    })
                    .collect();
                self.row(&tokens);
            }
            let tokens: Vec<String> = columns
                .iter()
                .map(|c| at(c, false).pop().unwrap_or_else(|| ".".to_string()))
                .collect();
            if tokens.iter().any(|t| t != ".") {
                self.row(&tokens);
            }
        }
    }

    fn voice(&mut self, notes: &[Note], length: Fraction, location: &str) -> Vec<Event> {
        let mut events = Vec::new();
        let mut onset = Fraction::ZERO;
        // A lone whole rest is a bar rest in any meter: it lasts the bar, not four beats.
        let bar_rest = matches!(notes, [rest] if rest.is_rest
            && rest.tuplet.is_none()
            && rest.duration == Duration::Whole
            && rest.dot_count == 0
            && Fraction::of(rest) != length);
        for note in notes.iter().filter(|_| !bar_rest) {
            if note.is_cue {
                self.loss(
                    "humdrum.export-unsupported-cue",
                    "cue notes are left out",
                    location.to_string(),
                );
                continue;
            }
            let token = self.token(note, location);
            events.push(Event {
                onset,
                grace: note.is_grace,
                token,
            });
            onset = onset.add(Fraction::of(note));
        }
        // Fill the rest of the bar so every spine lasts as long as the others.
        if onset.less_than(length) {
            let mut missing = length.minus(onset);
            for duration in [
                Duration::Whole,
                Duration::Half,
                Duration::Quarter,
                Duration::Eighth,
                Duration::Sixteenth,
                Duration::ThirtySecond,
                Duration::SixtyFourth,
                Duration::HundredTwentyEighth,
            ] {
                let (num, den) = duration.as_fraction();
                let unit = Fraction::new(num.into(), den.into());
                while !missing.less_than(unit) {
                    events.push(Event {
                        onset,
                        grace: false,
                        token: format!("{}{}", den / num, if bar_rest { "r" } else { "ryy" }),
                    });
                    onset = onset.add(unit);
                    missing = missing.minus(unit);
                }
            }
        }
        events
    }

    /// The reciprocal of a note's length: `4` for a quarter, `12` for a triplet eighth.
    fn reciprocal(&mut self, note: &Note, location: &str) -> String {
        let (actual, normal) = note.tuplet.as_ref().map_or((1, 1), |t| {
            (
                u32::from(t.actual_notes.max(1)),
                u32::from(t.normal_notes.max(1)),
            )
        });
        let (num, den) = note.duration.as_fraction();
        if num > 1 && note.tuplet.is_none() {
            return if num == 4 { "00" } else { "0" }.to_string();
        }
        let top = den * actual;
        let bottom = num * normal;
        if top % bottom != 0 {
            self.loss(
                "humdrum.export-unsupported-duration",
                "a tuplet length has no reciprocal value and was rounded",
                location.to_string(),
            );
        }
        (top / bottom).max(1).to_string()
    }

    fn token(&mut self, note: &Note, location: &str) -> String {
        let mut length = self.reciprocal(note, location);
        length.push_str(&".".repeat(usize::from(note.dot_count.min(4))));
        if note.is_rest || note.pitches.is_empty() {
            let mut token = format!("{length}r");
            if note.hidden {
                token.push_str("yy");
            }
            if note.articulations.contains(&Articulation::Fermata) {
                token.push(';');
            }
            return token;
        }
        let per_pitch_start = note.pitch_tie_starts.len() == note.pitches.len();
        let per_pitch_end = note.pitch_tie_ends.len() == note.pitches.len();
        let mut chord = Vec::new();
        for (index, pitch) in note.pitches.iter().enumerate() {
            let tie_start = if per_pitch_start {
                note.pitch_tie_starts[index]
            } else {
                note.tie_start
            };
            let tie_end = if per_pitch_end {
                note.pitch_tie_ends[index]
            } else {
                note.tie_end
            };
            let mut token = String::new();
            if note.slur_start && index == 0 {
                token.push('(');
            }
            if tie_start && !tie_end {
                token.push('[');
            }
            token.push_str(&length);
            token.push_str(&self.pitch(pitch, location));
            if note.is_grace {
                token.push(if note.grace_slash { 'q' } else { 'Q' });
            }
            for articulation in &note.articulations {
                match articulation {
                    Articulation::Staccato => token.push('\''),
                    Articulation::Accent => token.push('^'),
                    Articulation::Tenuto => token.push('~'),
                    Articulation::Fermata => token.push(';'),
                    Articulation::Trill => token.push('T'),
                    _ => self.loss(
                        "humdrum.export-unsupported-articulation",
                        "an articulation is not written",
                        location.to_string(),
                    ),
                }
            }
            if index == 0 {
                match note.beam {
                    BeamState::Begin => token.push('L'),
                    BeamState::End => token.push('J'),
                    _ => {}
                }
            }
            if tie_end && tie_start {
                token.push('_');
            } else if tie_end {
                token.push(']');
            }
            if note.slur_end && index == 0 {
                token.push(')');
            }
            chord.push(token);
        }
        if note.lyric.is_some() {
            self.loss(
                "humdrum.export-unsupported-lyric",
                "lyrics are not written",
                location.to_string(),
            );
        }
        if note.dynamic.is_some() || note.hairpin_start.is_some() {
            self.loss(
                "humdrum.export-unsupported-dynamic",
                "dynamics and hairpins are not written",
                location.to_string(),
            );
        }
        chord.join(" ")
    }

    fn pitch(&mut self, pitch: &Pitch, location: &str) -> String {
        if pitch.microtone_cents != 0 {
            self.loss(
                "humdrum.export-microtone",
                "microtonal offsets are not written",
                location.to_string(),
            );
        }
        let letter = match pitch.step {
            Step::C => 'c',
            Step::D => 'd',
            Step::E => 'e',
            Step::F => 'f',
            Step::G => 'g',
            Step::A => 'a',
            Step::B => 'b',
        };
        let octave = i32::from(pitch.octave);
        let mut text = if octave >= 4 {
            letter
                .to_string()
                .repeat(usize::try_from(octave - 3).unwrap_or(1))
        } else {
            letter
                .to_ascii_uppercase()
                .to_string()
                .repeat(usize::try_from(4 - octave).unwrap_or(1))
        };
        let sign = if pitch.alter > 0 { "#" } else { "-" };
        text.push_str(&sign.repeat(usize::from(pitch.alter.unsigned_abs())));
        text
    }
}

fn tandem(prefix: &str, value: &str) -> String {
    if value.is_empty() {
        "*".to_string()
    } else {
        format!("*{prefix}{}", value.replace(['\t', '\n', '\r'], " "))
    }
}

fn clef_code(clef: &Clef) -> &'static str {
    match clef {
        Clef::Bass => "F4",
        Clef::Alto => "C3",
        Clef::Tenor => "C4",
        Clef::Percussion => "X",
        Clef::Treble8vb => "Gv2",
        Clef::Treble8va => "G^2",
        Clef::Bass8vb => "Fv4",
        Clef::Soprano => "C1",
        Clef::MezzoSoprano => "C2",
        Clef::Baritone => "C5",
        Clef::AbcMiddle { base, .. } => clef_code(base),
        _ => "G2",
    }
}

fn key_signature(key: &KeySignature) -> String {
    const SHARPS: [&str; 7] = ["f#", "c#", "g#", "d#", "a#", "e#", "b#"];
    const FLATS: [&str; 7] = ["b-", "e-", "a-", "d-", "g-", "c-", "f-"];
    let count = usize::from(key.fifths.unsigned_abs()).min(7);
    let list = if key.fifths >= 0 {
        &SHARPS[..count]
    } else {
        &FLATS[..count]
    };
    format!("*k[{}]", list.concat())
}

/// `*G:` or `*e:`; other modes are left to the key signature.
fn key_designation(key: &KeySignature) -> Option<String> {
    let offset = match key.mode.as_str() {
        "major" => 0,
        "minor" => 3,
        _ => return None,
    };
    let position = i32::from(key.fifths) + offset + 1;
    let step = ["F", "C", "G", "D", "A", "E", "B"][position.rem_euclid(7) as usize];
    let accidental = match position.div_euclid(7) {
        1 => "#",
        -1 => "-",
        _ => "",
    };
    let step = if offset == 3 {
        step.to_ascii_lowercase()
    } else {
        step.to_string()
    };
    Some(format!("*{step}{accidental}:"))
}

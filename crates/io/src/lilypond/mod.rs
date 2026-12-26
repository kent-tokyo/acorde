//! LilyPond (`.ly`) export. There is no import: reading LilyPond needs LilyPond itself.
//!
//! Each staff's four voice slots become parallel `Voice` contexts for the whole piece, so ties,
//! slurs and lyrics stay attached across barlines. Pitches are written absolutely. Everything
//! this writer cannot express is reported by [`crate::serialize_lilypond_with_report`].

mod notes;
#[cfg(test)]
mod tests;

use crate::Error;
use crate::fraction::Fraction;
use crate::report::Diagnostic;
use acorde_core::{Barline, Clef, KeySignature, Measure, Part, Score, Staff, TimeSignature};
use std::fmt::Write;

/// The LilyPond version the output declares; newer releases read it unchanged.
const LILYPOND_VERSION: &str = "2.24.0";
const MAX_DIAGNOSTICS: usize = 1_024;

/// Serialize a score to LilyPond source.
pub fn serialize_lilypond(score: &Score) -> Result<String, Error> {
    Ok(write_score(score)?.0)
}

pub(crate) fn write_score(score: &Score) -> Result<(String, Vec<Diagnostic>), Error> {
    // Writers read span endpoints from note flags; include spans held only as typed spanners.
    let materialized = score.with_legacy_spanner_flags();
    let mut writer = Writer {
        out: String::new(),
        diagnostics: Vec::new(),
    };
    writer.score(&materialized)?;
    Ok((writer.out, writer.diagnostics))
}

struct Writer {
    out: String,
    diagnostics: Vec<Diagnostic>,
}

impl Writer {
    fn loss(&mut self, code: &str, reason: &str, location: String) {
        if self.diagnostics.len() >= MAX_DIAGNOSTICS {
            return;
        }
        let mut diagnostic = Diagnostic::warning(code, reason);
        diagnostic.source_location = Some(location);
        self.diagnostics.push(diagnostic);
    }

    fn score(&mut self, score: &Score) -> Result<(), Error> {
        let _ = writeln!(self.out, "\\version \"{LILYPOND_VERSION}\"\n");
        self.header(score);
        if !score.spanners.is_empty()
            && score
                .spanners
                .iter()
                .any(|s| s.kind == acorde_core::NotationSpannerKind::Dashes)
        {
            self.loss(
                "lilypond.export-unsupported-dashes",
                "dashed continuation lines after text are not written",
                "/score/spanners".to_string(),
            );
        }
        self.out.push_str("\\score {\n  <<\n");
        for (part_index, part) in score.parts.iter().enumerate() {
            self.part(score, part_index, part)?;
        }
        self.out.push_str("  >>\n  \\layout { }\n  \\midi { }\n}\n");
        Ok(())
    }

    fn header(&mut self, score: &Score) {
        let metadata = &score.metadata;
        let fields = [
            ("title", &metadata.title),
            ("composer", &metadata.composer),
            ("poet", &metadata.lyricist),
        ];
        self.out.push_str("\\header {\n");
        for (name, value) in fields {
            if !value.is_empty() {
                let _ = writeln!(self.out, "  {name} = {}", quoted(value));
            }
        }
        self.out.push_str("  tagline = ##f\n}\n\n");
    }

    fn part(&mut self, score: &Score, part_index: usize, part: &Part) -> Result<(), Error> {
        let grouped = part.staves.len() > 1;
        if grouped {
            self.out.push_str("    \\new PianoStaff \\with {\n");
            self.instrument_names(part, "      ");
            self.out.push_str("    } <<\n");
        }
        for (staff_index, staff) in part.staves.iter().enumerate() {
            self.staff(score, part, part_index, staff_index, staff, grouped)?;
        }
        if grouped {
            self.out.push_str("    >>\n");
        }
        Ok(())
    }

    fn instrument_names(&mut self, part: &Part, indent: &str) {
        if !part.name.is_empty() && !part.name_hidden {
            let _ = writeln!(self.out, "{indent}instrumentName = {}", quoted(&part.name));
        }
        if !part.short_name.is_empty() && !part.short_name_hidden {
            let _ = writeln!(
                self.out,
                "{indent}shortInstrumentName = {}",
                quoted(&part.short_name)
            );
        }
    }

    fn staff(
        &mut self,
        score: &Score,
        part: &Part,
        part_index: usize,
        staff_index: usize,
        staff: &Staff,
        grouped: bool,
    ) -> Result<(), Error> {
        let id = format!("p{}s{}", part_index + 1, staff_index + 1);
        let _ = write!(self.out, "    \\new Staff = \"{id}\"");
        if !grouped {
            self.out.push_str(" \\with {\n");
            self.instrument_names(part, "      ");
            self.out.push_str("    }");
        }
        self.out.push_str(" <<\n");
        if staff.tablature.is_some() {
            self.loss(
                "lilypond.export-unsupported-tablature",
                "tablature is written as ordinary notation",
                format!("/score/part/{}/staff/{}", part_index + 1, staff_index + 1),
            );
        }
        let used: Vec<usize> = (0..4)
            .filter(|&v| staff.measures.iter().any(|m| !m.voices[v].is_empty()))
            .collect();
        let used = if used.is_empty() { vec![0] } else { used };
        let beamed = staff.measures.iter().any(|m| {
            m.voices
                .iter()
                .flatten()
                .any(|n| n.beam != acorde_core::BeamState::None || n.explicit_unbeamed)
        });
        let mut lyrics = Vec::new();
        for (position, &voice) in used.iter().enumerate() {
            let voice_id = format!("{id}v{}", voice + 1);
            let _ = writeln!(self.out, "      \\new Voice = \"{voice_id}\" {{");
            if position == 0 {
                self.staff_opening(score, staff);
            }
            if used.len() > 1 {
                let name = ["\\voiceOne", "\\voiceTwo", "\\voiceThree", "\\voiceFour"][voice];
                let _ = writeln!(self.out, "        {name}");
            }
            if beamed {
                self.out.push_str("        \\autoBeamOff\n");
            }
            let verses = self.voice(score, staff, part_index, staff_index, voice, position == 0)?;
            self.out.push_str("      }\n");
            lyrics.push((voice_id, verses));
        }
        self.out.push_str("    >>\n");
        for (voice_id, verses) in lyrics {
            for verse in verses {
                let _ = writeln!(
                    self.out,
                    "    \\new Lyrics \\lyricsto \"{voice_id}\" {{\n      \\set ignoreMelismata = ##t\n      {verse}\n    }}"
                );
            }
        }
        Ok(())
    }

    fn staff_opening(&mut self, score: &Score, staff: &Staff) {
        let first = staff.measures.first();
        let clef = first
            .and_then(|m| m.clef.clone())
            .unwrap_or_else(|| staff.clef.clone());
        let _ = writeln!(self.out, "        \\clef {}", clef_name(&clef));
        if let Some(name) = transposition_pitch(staff.transpose_semitones) {
            let _ = writeln!(self.out, "        \\transposition {name}");
        }
        let key = first
            .and_then(|m| m.key_sig.as_ref())
            .unwrap_or(&score.settings.key_signature);
        let _ = writeln!(self.out, "        {}", key_command(key));
        self.out.push_str("        \\numericTimeSignature\n");
    }

    /// Write one voice slot's bars and return its lyric lines, one per verse.
    #[allow(clippy::too_many_arguments)]
    fn voice(
        &mut self,
        score: &Score,
        staff: &Staff,
        part_index: usize,
        staff_index: usize,
        voice_index: usize,
        leading: bool,
    ) -> Result<Vec<String>, Error> {
        let mut state = notes::VoiceState::default();
        let mut meter = score.settings.time_signature.clone();
        let mut common_symbol = false;
        let mut restore_meter = false;
        for (measure_index, measure) in staff.measures.iter().enumerate() {
            let location = format!(
                "/score/part/{}/staff/{}/measure/{}/voice/{}",
                part_index + 1,
                staff_index + 1,
                measure_index + 1,
                voice_index + 1
            );
            self.out.push_str("        ");
            if leading {
                self.measure_opening(
                    measure,
                    measure_index,
                    &mut meter,
                    &mut common_symbol,
                    &mut restore_meter,
                );
                if measure_index == 0 && part_index == 0 && staff_index == 0 {
                    self.tempo(score, measure, true);
                } else {
                    self.tempo(score, measure, false);
                }
                self.directions(measure, &location);
            } else if let Some(time) = &measure.time_sig {
                meter = time.clone();
            }
            self.measure_notes(&mut state, measure, &meter, voice_index, leading, &location);
            if leading {
                self.measure_closing(measure, staff.measures.get(measure_index + 1));
            }
            self.out.push_str("|\n");
        }
        Ok(state.lyric_lines())
    }

    fn measure_opening(
        &mut self,
        measure: &Measure,
        measure_index: usize,
        meter: &mut TimeSignature,
        common_symbol: &mut bool,
        restore_meter: &mut bool,
    ) {
        // Undo the temporary meter of an irregular bar.
        if std::mem::take(restore_meter) && measure.time_sig.is_none() {
            let _ = write!(
                self.out,
                "\\time {}/{} ",
                meter.numerator, meter.denominator
            );
        }
        if measure_index == 0 {
            if let Some(time) = &measure.time_sig {
                *meter = time.clone();
            }
            *common_symbol = measure.time_symbol.is_some();
            if *common_symbol {
                self.out.push_str("\\defaultTimeSignature ");
            }
            let _ = write!(
                self.out,
                "\\time {}/{} ",
                meter.numerator, meter.denominator
            );
        } else {
            if let Some(clef) = &measure.clef {
                let _ = write!(self.out, "\\clef {} ", clef_name(clef));
            }
            if let Some(key) = &measure.key_sig {
                let _ = write!(self.out, "{} ", key_command(key));
            }
            if let Some(time) = &measure.time_sig {
                *meter = time.clone();
                let common = measure.time_symbol.is_some();
                if common != *common_symbol {
                    self.out.push_str(if common {
                        "\\defaultTimeSignature "
                    } else {
                        "\\numericTimeSignature "
                    });
                    *common_symbol = common;
                }
                let _ = write!(self.out, "\\time {}/{} ", time.numerator, time.denominator);
            }
        }
        // A bar whose written length differs from its meter.
        if let Some(length) = measure.actual_length.and_then(|l| l.beats()) {
            let full = meter.total_beats();
            if (length - full).abs() > 1e-9 {
                let fraction = Fraction::from_beats(length);
                if measure_index == 0 && length < full {
                    let _ = write!(self.out, "\\partial {} ", skip_duration(fraction));
                } else {
                    let _ = write!(
                        self.out,
                        "\\once \\omit Staff.TimeSignature \\time {}/{} ",
                        fraction.num, fraction.den
                    );
                    *restore_meter = true;
                }
            }
        }
        if let Some(volta) = &measure.volta
            && matches!(volta.kind.as_str(), "begin" | "begin_end")
            && !measure.volta_hidden
        {
            let label = volta
                .passes()
                .iter()
                .map(|p| format!("{p}."))
                .collect::<Vec<_>>()
                .join(" ");
            let _ = write!(
                self.out,
                "\\set Score.repeatCommands = #'((volta \"{label}\")) "
            );
        }
        match measure.barline_left {
            Barline::RepeatStart | Barline::RepeatBoth => self.out.push_str("\\bar \".|:\" "),
            _ => {}
        }
    }

    fn measure_closing(&mut self, measure: &Measure, next: Option<&Measure>) {
        if measure
            .volta
            .as_ref()
            .is_some_and(|v| matches!(v.kind.as_str(), "end" | "begin_end"))
            && !measure.volta_hidden
        {
            self.out
                .push_str("\\set Score.repeatCommands = #'((volta #f)) ");
        }
        let next_repeats = next
            .is_some_and(|n| matches!(n.barline_left, Barline::RepeatStart | Barline::RepeatBoth));
        let bar = match (&measure.barline_right, next_repeats) {
            (Barline::RepeatEnd | Barline::RepeatBoth, true) => Some(":..:"),
            (Barline::RepeatEnd | Barline::RepeatBoth, false) => Some(":|."),
            (Barline::RepeatStart, _) => None,
            (Barline::Double, _) => Some("||"),
            (Barline::Final, _) => Some("|."),
            (Barline::Dashed, _) => Some("!"),
            (Barline::Dotted, _) => Some(";"),
            (Barline::Invisible, _) => Some(""),
            _ => None,
        };
        if let Some(bar) = bar {
            let _ = write!(self.out, "\\bar \"{bar}\" ");
        }
    }

    fn tempo(&mut self, score: &Score, measure: &Measure, opening: bool) {
        let bpm = measure
            .tempo
            .or_else(|| opening.then_some(score.settings.tempo_bpm));
        match (&measure.tempo_text, bpm) {
            (Some(text), Some(bpm)) => {
                let _ = write!(self.out, "\\tempo {} 4 = {bpm} ", quoted(text));
            }
            (Some(text), None) => {
                let _ = write!(self.out, "\\tempo {} ", quoted(text));
            }
            (None, Some(bpm)) => {
                let _ = write!(self.out, "\\tempo 4 = {bpm} ");
            }
            (None, None) => {}
        }
    }

    fn directions(&mut self, measure: &Measure, location: &str) {
        if let Some(rehearsal) = &measure.rehearsal {
            let _ = write!(self.out, "\\mark {} ", quoted(rehearsal));
        }
        if let Some(navigation) = &measure.navigation {
            let mark = match navigation.as_str() {
                "Segno" => "\\markup { \\musicglyph \"scripts.segno\" }".to_string(),
                "Coda" => "\\markup { \\musicglyph \"scripts.coda\" }".to_string(),
                other => quoted(measure.navigation_text.as_deref().unwrap_or(other)),
            };
            let _ = write!(self.out, "\\mark {mark} ");
        }
        let unsupported: [(bool, &str); 5] = [
            (
                !measure.figured_bass.is_empty() || !measure.figured_bass_groups.is_empty(),
                "figured bass",
            ),
            (
                !measure.harp_pedal_diagrams.is_empty(),
                "harp pedal diagrams",
            ),
            (
                !measure.accordion_registrations.is_empty() || !measure.bellows_marks.is_empty(),
                "accordion registration and bellows marks",
            ),
            (
                !measure.timed_pedals.is_empty() || !measure.timed_dynamics.is_empty(),
                "directions placed between notes",
            ),
            (!measure.mid_clefs.is_empty(), "clef changes inside a bar"),
        ];
        for (present, what) in unsupported {
            if present {
                self.loss(
                    "lilypond.export-unsupported-direction",
                    &format!("{what} are not written"),
                    location.to_string(),
                );
            }
        }
    }
}

/// A LilyPond string literal.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\n' | '\r' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A skip or partial length as a LilyPond duration expression.
fn skip_duration(length: Fraction) -> String {
    format!("1*{}/{}", length.num, length.den)
}

fn clef_name(clef: &Clef) -> &'static str {
    match clef {
        Clef::Treble => "treble",
        Clef::Bass => "bass",
        Clef::Alto => "alto",
        Clef::Tenor => "tenor",
        Clef::Percussion => "percussion",
        Clef::Treble8vb => "\"treble_8\"",
        Clef::Treble8va => "\"treble^8\"",
        Clef::Bass8vb => "\"bass_8\"",
        Clef::Bass8va => "\"bass^8\"",
        Clef::Soprano => "soprano",
        Clef::MezzoSoprano => "mezzosoprano",
        Clef::Baritone => "baritone",
        Clef::AbcMiddle { base, .. } => clef_name(base),
        _ => "treble",
    }
}

fn key_command(key: &KeySignature) -> String {
    let (mode, offset) = match key.mode.to_ascii_lowercase().as_str() {
        "minor" => ("minor", 3),
        "aeolian" => ("aeolian", 3),
        "dorian" => ("dorian", 2),
        "phrygian" => ("phrygian", 4),
        "lydian" => ("lydian", -1),
        "mixolydian" => ("mixolydian", 1),
        "locrian" => ("locrian", 5),
        "ionian" => ("ionian", 0),
        _ => ("major", 0),
    };
    // Position on the line of fifths: F C G D A E B, then the same letters sharpened.
    let position = i32::from(key.fifths) + offset + 1;
    let step = [3, 0, 4, 1, 5, 2, 6][position.rem_euclid(7) as usize];
    let alter = position.div_euclid(7);
    format!("\\key {} \\{mode}", notes::note_name(step, alter * 100))
}

/// The pitch that sounds when the part's `c'` is written, for a transposing instrument.
fn transposition_pitch(semitones: i8) -> Option<String> {
    if semitones == 0 {
        return None;
    }
    let midi = 60 + i32::from(semitones);
    let (step, alter) = [
        (0, 0),
        (1, -1),
        (1, 0),
        (2, -1),
        (2, 0),
        (3, 0),
        (3, 1),
        (4, 0),
        (5, -1),
        (5, 0),
        (6, -1),
        (6, 0),
    ][midi.rem_euclid(12) as usize];
    Some(format!(
        "{}{}",
        notes::note_name(step, alter * 100),
        notes::octave_marks(midi.div_euclid(12) - 1)
    ))
}

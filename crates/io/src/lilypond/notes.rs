//! Notes, chords, tuplets, grace notes and lyrics of one voice.

use super::{Writer, quoted, skip_duration};
use crate::fraction::Fraction;
use acorde_core::{
    Articulation, Duration, Dynamic, HairpinKind, Measure, Note, NoteHead, OttavaKind, Pitch, Step,
    TimeSignature, tuplet_group_ranges,
};
use std::fmt::Write;

/// What carries across barlines within one voice.
#[derive(Default)]
pub(super) struct VoiceState {
    /// Syllables of each verse, in verse order, one per non-rest, non-grace note.
    verses: Vec<Vec<String>>,
    notes_sung: usize,
}

impl VoiceState {
    fn sing(&mut self, note: &Note) {
        let mut entries: Vec<(usize, &acorde_core::Lyric)> = note
            .lyric
            .iter()
            .map(|lyric| (1, lyric))
            .chain(
                note.additional_lyrics
                    .iter()
                    .map(|entry| (usize::from(entry.verse), &entry.lyric)),
            )
            .collect();
        entries.sort_by_key(|(verse, _)| *verse);
        for (verse, lyric) in entries {
            while self.verses.len() < verse {
                self.verses.push(Vec::new());
            }
            let line = &mut self.verses[verse - 1];
            line.resize(self.notes_sung, "_".to_string());
            let mut syllable = quoted(&lyric.text);
            if matches!(lyric.syllabic.as_str(), "begin" | "middle") {
                syllable.push_str(" --");
            } else if lyric.extend {
                syllable.push_str(" __");
            }
            line.push(syllable);
        }
        self.notes_sung += 1;
    }

    pub(super) fn lyric_lines(&self) -> Vec<String> {
        self.verses
            .iter()
            .filter(|line| !line.is_empty())
            .map(|line| line.join(" "))
            .collect()
    }
}

/// The Dutch-style note name LilyPond uses by default, from a step (0 = C) and an alteration
/// in cents. Quarter tones use `ih`/`eh`.
pub(super) fn note_name(step: usize, cents: i32) -> String {
    let letter = ["c", "d", "e", "f", "g", "a", "b"][step % 7];
    let suffix = match cents {
        -200 => "eses",
        -150 => "eseh",
        -100 => "es",
        -50 => "eh",
        50 => "ih",
        100 => "is",
        150 => "isih",
        200 => "isis",
        _ => "",
    };
    format!("{letter}{suffix}")
}

/// Steps above C.
pub(super) fn step_index(step: &Step) -> usize {
    match step {
        Step::C => 0,
        Step::D => 1,
        Step::E => 2,
        Step::F => 3,
        Step::G => 4,
        Step::A => 5,
        Step::B => 6,
    }
}

/// Apostrophes and commas for a scientific octave: `c'` is C4.
pub(super) fn octave_marks(octave: i32) -> String {
    if octave >= 3 {
        "'".repeat(usize::try_from(octave - 3).unwrap_or(0))
    } else {
        ",".repeat(usize::try_from(3 - octave).unwrap_or(0))
    }
}

fn duration_name(duration: &Duration) -> &'static str {
    match duration {
        Duration::Longa => "\\longa",
        Duration::Breve => "\\breve",
        Duration::Whole => "1",
        Duration::Half => "2",
        Duration::Quarter => "4",
        Duration::Eighth => "8",
        Duration::Sixteenth => "16",
        Duration::ThirtySecond => "32",
        Duration::SixtyFourth => "64",
        Duration::HundredTwentyEighth => "128",
        _ => "4",
    }
}

fn flags(duration: &Duration) -> u32 {
    match duration {
        Duration::Eighth => 1,
        Duration::Sixteenth => 2,
        Duration::ThirtySecond => 3,
        Duration::SixtyFourth => 4,
        Duration::HundredTwentyEighth => 5,
        _ => 0,
    }
}

fn dynamic_name(dynamic: &Dynamic) -> Option<&'static str> {
    Some(match dynamic {
        Dynamic::Pppp => "\\pppp",
        Dynamic::Ppp => "\\ppp",
        Dynamic::Pp => "\\pp",
        Dynamic::P => "\\p",
        Dynamic::Mp => "\\mp",
        Dynamic::Mf => "\\mf",
        Dynamic::F => "\\f",
        Dynamic::Ff => "\\ff",
        Dynamic::Fff => "\\fff",
        Dynamic::Ffff => "\\ffff",
        Dynamic::Sfz => "\\sfz",
        Dynamic::Rfz => "\\rfz",
        Dynamic::Fz => "\\fz",
        Dynamic::Sf => "\\sf",
        Dynamic::Fp => "\\fp",
        Dynamic::Sfp => "\\sfp",
        Dynamic::Sfpp => "\\markup { \\dynamic sfpp }",
        Dynamic::Pf => "\\markup { \\dynamic pf }",
        Dynamic::Sffz => "\\sffz",
        Dynamic::Sfzp => "\\markup { \\dynamic sfzp }",
        Dynamic::N => "\\n",
        _ => return None,
    })
}

fn articulation_command(articulation: &Articulation) -> Option<&'static str> {
    Some(match articulation {
        Articulation::Staccato => "-.",
        Articulation::Staccatissimo => "-!",
        Articulation::Accent => "->",
        Articulation::Tenuto => "--",
        Articulation::Marcato => "-^",
        Articulation::Fermata => "\\fermata",
        Articulation::Trill => "\\trill",
        Articulation::Mordent => "\\mordent",
        Articulation::InvertedMordent => "\\prall",
        Articulation::Turn => "\\turn",
        Articulation::InvertedTurn => "\\reverseturn",
        Articulation::UpBow => "\\upbow",
        Articulation::DownBow => "\\downbow",
        Articulation::Harmonic => "\\flageolet",
        Articulation::OpenString => "\\open",
        Articulation::Stopped => "\\stopped",
        Articulation::SnapPizzicato => "\\snappizzicato",
        Articulation::Caesura => "\\caesura",
        _ => return None,
    })
}

impl Writer {
    fn pitch(&mut self, pitch: &Pitch, location: &str) -> String {
        let mut cents = i32::from(pitch.alter) * 100 + i32::from(pitch.microtone_cents);
        if cents % 50 != 0 || !(-200..=200).contains(&cents) {
            self.loss(
                "lilypond.export-microtone",
                "a microtonal offset was rounded to the nearest semitone",
                location.to_string(),
            );
            cents = i32::from(pitch.alter).clamp(-2, 2) * 100;
        }
        format!(
            "{}{}",
            note_name(step_index(&pitch.step), cents),
            octave_marks(i32::from(pitch.octave))
        )
    }

    /// One bar of one voice, ending in a space; empty slots are skipped over.
    pub(super) fn measure_notes(
        &mut self,
        state: &mut VoiceState,
        measure: &Measure,
        meter: &TimeSignature,
        voice_index: usize,
        leading: bool,
        location: &str,
    ) {
        let full = Fraction::from_beats(measure.duration_beats(meter));
        let notes = &measure.voices[voice_index];
        if notes.is_empty() {
            let _ = write!(self.out, "s{} ", skip_duration(full));
            return;
        }
        let groups = tuplet_group_ranges(notes);
        let mut length = Fraction::ZERO;
        let mut index = 0;
        // A lone rest that fills the bar, or a whole rest in any meter, is a bar rest.
        if let [rest] = notes.as_slice()
            && rest.is_rest
            && rest.tuplet.is_none()
            && !rest.is_grace
            && (Fraction::of(rest) == full
                || (rest.duration == Duration::Whole && rest.dot_count == 0))
        {
            let length = skip_duration(full);
            if rest.hidden {
                let _ = write!(self.out, "s{length} ");
            } else if rest.articulations.contains(&Articulation::Fermata) {
                let _ = write!(self.out, "r{length}\\fermata ");
            } else if leading && full == Fraction::from_beats(meter.total_beats()) {
                let _ = write!(self.out, "R{length} ");
            } else {
                let _ = write!(self.out, "r{length} ");
            }
            return;
        }
        while index < notes.len() {
            if notes[index].is_grace {
                let end = (index..notes.len())
                    .find(|&i| !notes[i].is_grace)
                    .unwrap_or(notes.len());
                self.out.push_str(if notes[index].grace_slash {
                    "\\slashedGrace { "
                } else {
                    "\\grace { "
                });
                for note in &notes[index..end] {
                    self.note(state, note, location);
                }
                self.out.push_str("} ");
                index = end;
                continue;
            }
            if let Some(&(start, end)) = groups.iter().find(|(start, _)| *start == index) {
                let ratio = notes[start]
                    .tuplet
                    .as_ref()
                    .map_or((3, 2), |t| (t.actual_notes.max(1), t.normal_notes.max(1)));
                let _ = write!(self.out, "\\tuplet {}/{} {{ ", ratio.0, ratio.1);
                for note in &notes[start..=end.min(notes.len() - 1)] {
                    length = length.add(Fraction::of(note));
                    self.note(state, note, location);
                }
                self.out.push_str("} ");
                index = end + 1;
                continue;
            }
            length = length.add(Fraction::of(&notes[index]));
            self.note(state, &notes[index], location);
            index += 1;
        }
        if length.less_than(full) {
            let _ = write!(self.out, "s{} ", skip_duration(full.minus(length)));
        }
    }

    fn note(&mut self, state: &mut VoiceState, note: &Note, location: &str) {
        if note.ottava_start.is_some() {
            let octaves = match note.ottava_start {
                Some(OttavaKind::Va8) => 1,
                Some(OttavaKind::Ma15) => 2,
                Some(OttavaKind::Vb8) => -1,
                _ => -2,
            };
            let _ = write!(self.out, "\\ottava #{octaves} ");
        }
        if note.note_head == NoteHead::Diamond {
            self.out
                .push_str("\\once \\override NoteHead.style = #'harmonic ");
        } else if note.note_head == NoteHead::X {
            self.out
                .push_str("\\once \\override NoteHead.style = #'cross ");
        } else if note.note_head != NoteHead::Normal || note.notehead_name.is_some() {
            self.loss(
                "lilypond.export-unsupported-notehead",
                "this notehead shape is written as a normal head",
                location.to_string(),
            );
        }
        if note.hidden && !note.is_rest {
            self.out.push_str("\\once \\hideNotes ");
        }
        if note.is_cue {
            self.loss(
                "lilypond.export-unsupported-cue",
                "cue notes are left out",
                location.to_string(),
            );
            return;
        }
        let head = self.head(note, location);
        self.out.push_str(&head);
        self.attachments(note, location);
        self.out.push(' ');
        if note.ottava_end {
            self.out.push_str("\\ottava #0 ");
        }
        if !note.is_rest && !note.is_grace {
            state.sing(note);
        }
    }

    /// Pitches and duration.
    fn head(&mut self, note: &Note, location: &str) -> String {
        let mut text = String::new();
        if note.is_rest || note.pitches.is_empty() {
            text.push(if note.hidden { 's' } else { 'r' });
        } else if note.pitches.len() == 1 {
            text = self.pitch(&note.pitches[0], location);
        } else {
            text.push('<');
            let per_pitch = note.pitch_tie_starts.len() == note.pitches.len();
            for (index, pitch) in note.pitches.iter().enumerate() {
                if index > 0 {
                    text.push(' ');
                }
                let name = self.pitch(pitch, location);
                text.push_str(&name);
                if per_pitch && note.pitch_tie_starts[index] {
                    text.push('~');
                }
            }
            text.push('>');
        }
        text.push_str(duration_name(&note.duration));
        for _ in 0..note.dot_count {
            text.push('.');
        }
        text
    }

    fn attachments(&mut self, note: &Note, location: &str) {
        let per_pitch = note.pitches.len() > 1 && note.pitch_tie_starts.len() == note.pitches.len();
        if !note.is_rest && note.tie_start && !per_pitch {
            self.out.push('~');
        }
        for articulation in &note.articulations {
            match articulation {
                Articulation::Tremolo(marks) => {
                    let value =
                        8u32 << (u32::from((*marks).clamp(1, 4)) - 1 + flags(&note.duration));
                    let _ = write!(self.out, ":{value}");
                }
                Articulation::BreathMark => {}
                other => match articulation_command(other) {
                    Some(command) => self.out.push_str(command),
                    None => self.loss(
                        "lilypond.export-unsupported-articulation",
                        "an articulation is not written",
                        location.to_string(),
                    ),
                },
            }
        }
        if let Some(dynamic) = &note.dynamic {
            match dynamic_name(dynamic) {
                Some(name) => self.out.push_str(name),
                None => self.loss(
                    "lilypond.export-unsupported-dynamic",
                    "a dynamic is not written",
                    location.to_string(),
                ),
            }
        }
        if note.hairpin_end {
            self.out.push_str("\\!");
        }
        match note.hairpin_start {
            Some(HairpinKind::Crescendo) => self.out.push_str("\\<"),
            Some(HairpinKind::Decrescendo) => self.out.push_str("\\>"),
            None => {}
        }
        if note.slur_end {
            self.out.push(')');
        }
        if note.slur_start {
            self.out.push('(');
        }
        match note.beam {
            acorde_core::BeamState::Begin => self.out.push('['),
            acorde_core::BeamState::End => self.out.push(']'),
            _ => {}
        }
        if note.glissando_start {
            self.out.push_str("\\glissando");
        }
        if note.trill_line_start {
            self.out.push_str("\\startTrillSpan");
        }
        if note.trill_line_end {
            self.out.push_str("\\stopTrillSpan");
        }
        if note.pedal_end {
            self.out.push_str("\\sustainOff");
        }
        if note.pedal_start {
            self.out.push_str("\\sustainOn");
        }
        if note.arpeggiate.is_some() {
            self.out.push_str("\\arpeggio");
        }
        if let Some(text) = &note.technique_text {
            let _ = write!(self.out, "^{}", quoted(text));
        }
        if let Some(chord) = &note.chord_symbol {
            let text = format!(
                "{}{}{}",
                chord.root,
                chord_suffix(&chord.kind),
                chord
                    .bass
                    .as_ref()
                    .map_or_else(String::new, |bass| format!("/{bass}"))
            );
            let _ = write!(self.out, "^{}", quoted(&text));
            self.loss(
                "lilypond.export-chord-symbol-as-text",
                "chord symbols are written as text above the note",
                location.to_string(),
            );
        }
        if note.articulations.contains(&Articulation::BreathMark) {
            self.out.push_str(" \\breathe");
        }
        if let Some(fingering) = note.fingering {
            let _ = write!(self.out, "-{fingering}");
        }
        if let Some(string) = note.string_number {
            let _ = write!(self.out, "\\{string}");
        }
        if note.guitar_technique.is_some() || note.tremolo_pair.is_some() || note.slide_stop {
            self.loss(
                "lilypond.export-unsupported-technique",
                "guitar techniques and two-note tremolos are not written",
                location.to_string(),
            );
        }
    }
}

fn chord_suffix(kind: &str) -> &str {
    match kind {
        "major" => "",
        "minor" => "m",
        "dominant" => "7",
        "major-seventh" => "maj7",
        "minor-seventh" => "m7",
        "diminished" => "dim",
        "diminished-seventh" => "dim7",
        "augmented" => "aug",
        "half-diminished" => "m7b5",
        "suspended-fourth" => "sus4",
        "suspended-second" => "sus2",
        "major-sixth" => "6",
        "minor-sixth" => "m6",
        other => other,
    }
}

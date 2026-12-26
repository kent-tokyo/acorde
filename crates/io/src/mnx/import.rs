//! MNX reader.

use super::{staff_distance, transpose, value_of};
use crate::fraction::Fraction;
use crate::report::Diagnostic;
use crate::{Error, ImportReport, MAX_INPUT_BYTES, REPORT_SCHEMA_VERSION};
use acorde_core::{
    Articulation, Barline, BeamState, Clef, Duration, Dynamic, HairpinKind, KeySignature, Lyric,
    Measure, MeasureLength, MidMeasureClef, Note, OttavaKind, Part, Pitch, Score, Staff, Step,
    TimeSignature, TimeSymbol, TupletBoundary, TupletInfo, VerseLyric, VoltaBracket,
};
use serde_json::Value;
use std::collections::HashMap;

const MAX_DIAGNOSTICS: usize = 1_024;
const MAX_NOTES: usize = 200_000;
const MAX_MEASURES: usize = 10_000;
const MAX_PARTS: usize = 256;
const MAX_STAVES: usize = 16;
const MAX_DEPTH: usize = 8;

/// Parse an MNX document into a Score, discarding diagnostics.
pub fn parse_mnx(text: &str) -> Result<Score, Error> {
    parse_mnx_with_report(text).map(|report| report.score)
}

/// Where an event or note ended up: part, staff, measure, voice, index.
type Address = (usize, usize, usize, usize, usize);

#[derive(Default)]
struct Reader {
    diagnostics: Vec<Diagnostic>,
    events: HashMap<String, Address>,
    /// Note id to its event address and pitch index.
    notes: HashMap<String, (Address, usize)>,
    ties: Vec<((Address, usize), String)>,
    slurs: Vec<(Address, String)>,
    note_count: usize,
}

fn malformed(message: impl Into<String>) -> Error {
    Error::Mnx(message.into())
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value[key].as_str()
}

fn small(value: &Value) -> Option<i32> {
    value.as_i64().and_then(|v| i32::try_from(v).ok())
}

/// A `[numerator, denominator]` pair, in whole notes.
fn pair(value: &Value) -> Option<Fraction> {
    let num = value.get(0)?.as_u64()?;
    let den = value.get(1)?.as_u64()?;
    (den > 0 && den <= 1 << 20 && num <= 1 << 20).then(|| Fraction::new(num, den))
}

fn position(value: &Value) -> Fraction {
    pair(&value["fraction"]).unwrap_or(Fraction::ZERO)
}

fn beats(value: Fraction) -> f64 {
    value.num as f64 * 4.0 / value.den as f64
}

impl Reader {
    fn loss(&mut self, code: &str, reason: &str, location: String) {
        if self.diagnostics.len() >= MAX_DIAGNOSTICS {
            return;
        }
        let mut diagnostic = Diagnostic::warning(code, reason);
        diagnostic.source_location = Some(location);
        self.diagnostics.push(diagnostic);
    }
}

/// Parse an MNX document, reporting what the score model does not keep.
pub fn parse_mnx_with_report(input: &str) -> Result<ImportReport, Error> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(Error::TooLarge(input.len()));
    }
    let root: Value = serde_json::from_str(input.trim_start_matches('\u{feff}'))
        .map_err(|e| malformed(format!("invalid JSON: {e}")))?;
    let version = root["mnx"]["version"]
        .as_u64()
        .ok_or_else(|| malformed("missing mnx.version"))?;
    let mut reader = Reader::default();
    if version != 1 {
        reader.loss(
            "mnx.unknown-version",
            "this MNX version is read with the rules of version 1",
            "/mnx/version".to_string(),
        );
    }
    let global = list(&root["global"], "measures");
    let parts = list(&root, "parts");
    if parts.is_empty() {
        return Err(Error::Empty);
    }
    let measure_count = parts
        .iter()
        .map(|p| list(p, "measures").len())
        .max()
        .unwrap_or(0)
        .max(global.len());
    if measure_count == 0 {
        return Err(Error::Empty);
    }
    if measure_count > MAX_MEASURES || parts.len() > MAX_PARTS {
        return Err(malformed("too many measures or parts"));
    }
    for key in ["layouts", "scores", "performers"] {
        if !root[key].is_null() {
            reader.loss(
                "mnx.unsupported-layout",
                "layouts, scores and performers are not imported",
                format!("/{key}"),
            );
        }
    }

    let mut score = Score::default();
    score.parts.clear();
    for (part_index, source) in parts.iter().enumerate() {
        let part = reader.part(part_index, source, global, measure_count)?;
        score.parts.push(part);
    }
    fit_lengths(&mut score, measure_count);
    reader.connect(&mut score);
    reader.spans(&mut score, parts, global);

    if let Some(first) = score
        .parts
        .first()
        .and_then(|p| p.staves.first())
        .and_then(|s| s.measures.first())
    {
        if let Some(time) = &first.time_sig {
            score.settings.time_signature = time.clone();
        }
        if let Some(key) = &first.key_sig {
            score.settings.key_signature = key.clone();
        }
        if let Some(bpm) = first.tempo {
            score.settings.tempo_bpm = bpm;
        }
    }
    Ok(ImportReport {
        schema_version: REPORT_SCHEMA_VERSION,
        format: "mnx".to_string(),
        score,
        diagnostics: reader.diagnostics,
    })
}

impl Reader {
    fn part(
        &mut self,
        part_index: usize,
        source: &Value,
        global: &[Value],
        measure_count: usize,
    ) -> Result<Part, Error> {
        let name = text(source, "name").unwrap_or_default();
        let mut part = Part::new(name, text(source, "shortName").unwrap_or_default());
        let measures = list(source, "measures");
        let staff_count = usize::try_from(source["staves"].as_u64().unwrap_or(1))
            .unwrap_or(1)
            .clamp(1, MAX_STAVES);
        let interval = &source["transposition"]["interval"];
        // The interval leads from sounding to written pitch; acorde stores the reverse.
        let half_steps = small(&interval["halfSteps"]).unwrap_or(0).clamp(-48, 48);
        let letters = small(&interval["staffDistance"])
            .unwrap_or_else(|| staff_distance(half_steps))
            .clamp(-28, 28);
        if !source["kit"].is_null() {
            self.loss(
                "mnx.unsupported-kit",
                "percussion kits are not imported; their notes keep only their staff position",
                format!("/parts/{part_index}/kit"),
            );
        }
        for staff_index in 0..staff_count {
            let mut staff = Staff::new(Clef::Treble);
            staff.transpose_semitones = i8::try_from(-half_steps).unwrap_or(0);
            let mut voices: Vec<String> = Vec::new();
            let mut first_clef = true;
            for index in 0..measure_count {
                let empty = Value::Null;
                let shared = global.get(index).unwrap_or(&empty);
                let body = measures.get(index).unwrap_or(&empty);
                let mut measure = Measure::default();
                measure.number = u32::try_from(index + 1).unwrap_or(u32::MAX);
                self.global_measure(&mut measure, shared, index, half_steps, letters);
                for clef in list(body, "clefs") {
                    if usize::try_from(clef["staff"].as_u64().unwrap_or(1)).ok()
                        != Some(staff_index + 1)
                    {
                        continue;
                    }
                    let Some(value) = read_clef(&clef["clef"]) else {
                        self.loss(
                            "mnx.unsupported-clef",
                            "a clef outside the supported set is ignored",
                            format!("/parts/{part_index}/measures/{index}/clefs"),
                        );
                        continue;
                    };
                    let at = position(&clef["position"]);
                    if at == Fraction::ZERO {
                        if first_clef {
                            staff.clef = value.clone();
                        }
                        measure.clef = Some(value);
                    } else if let Some(offset) = MeasureLength::from_beats(beats(at)) {
                        measure.mid_clefs.push(MidMeasureClef {
                            offset,
                            clef: value,
                        });
                    }
                    first_clef = false;
                }
                let mut slot = 0;
                for sequence in list(body, "sequences") {
                    if usize::try_from(sequence["staff"].as_u64().unwrap_or(1)).ok()
                        != Some(staff_index + 1)
                    {
                        continue;
                    }
                    // A named voice keeps its slot from bar to bar.
                    let voice = match text(sequence, "voice") {
                        Some(name) => match voices.iter().position(|v| v == name) {
                            Some(voice) => voice,
                            None => {
                                voices.push(name.to_string());
                                voices.len() - 1
                            }
                        },
                        None => slot,
                    };
                    slot += 1;
                    let voice = if voice < 4 && measure.voices[voice].is_empty() {
                        voice
                    } else if let Some(free) = (0..4).find(|&v| measure.voices[v].is_empty()) {
                        free
                    } else {
                        self.loss(
                            "mnx.too-many-voices",
                            "more than four voices on a staff; the rest are left out",
                            format!("/parts/{part_index}/measures/{index}"),
                        );
                        continue;
                    };
                    let address = (part_index, staff_index, index, voice, 0);
                    let mut notes = Vec::new();
                    if sequence["fullMeasure"].is_object() {
                        let mut rest = Note::rest(Duration::Whole);
                        if sequence["fullMeasure"]["fermata"].is_object() {
                            rest.articulations.push(Articulation::Fermata);
                        }
                        notes.push(rest);
                    } else {
                        self.content(
                            list(sequence, "content"),
                            &mut notes,
                            address,
                            None,
                            (letters, half_steps),
                            0,
                        )?;
                    }
                    measure.voices[voice] = notes;
                }
                self.beams(&mut measure, body, (part_index, staff_index, index));
                staff.measures.push(measure);
            }
            part.staves.push(staff);
        }
        Ok(part)
    }

    fn global_measure(
        &mut self,
        measure: &mut Measure,
        shared: &Value,
        index: usize,
        half_steps: i32,
        letters: i32,
    ) {
        let location = || format!("/global/measures/{index}");
        if let (Some(count), Some(unit)) = (
            shared["time"]["count"].as_u64(),
            shared["time"]["unit"].as_u64(),
        ) {
            match (u8::try_from(count), u8::try_from(unit)) {
                (Ok(numerator), Ok(denominator)) if numerator > 0 && unit.is_power_of_two() => {
                    measure.time_sig = Some(TimeSignature {
                        numerator,
                        denominator,
                    });
                    measure.time_symbol = match text(&shared["time"], "display") {
                        Some("common") => Some(TimeSymbol::Common),
                        Some("cut") => Some(TimeSymbol::Cut),
                        _ => None,
                    };
                }
                _ => self.loss("mnx.unsupported-time", "unsupported meter", location()),
            }
        }
        if let Some(fifths) = small(&shared["key"]["fifths"]) {
            let written = fifths.clamp(-7, 7) + 7 * half_steps - 12 * letters;
            let written = if (-7..=7).contains(&written) {
                written
            } else {
                (written + 7).rem_euclid(12) - 7
            };
            measure.key_sig = Some(KeySignature {
                fifths: written as i8,
                mode: "major".to_string(),
            });
        }
        measure.barline_right = match text(&shared["barline"], "type") {
            Some("double") => Barline::Double,
            Some("final") => Barline::Final,
            Some("dashed") => Barline::Dashed,
            Some("dotted") => Barline::Dotted,
            Some("noBarline") => Barline::Invisible,
            _ => Barline::Normal,
        };
        if shared["repeatStart"].is_object() {
            measure.barline_left = Barline::RepeatStart;
        }
        if shared["repeatEnd"].is_object() {
            measure.barline_right = Barline::RepeatEnd;
            if shared["repeatEnd"]["times"].as_u64().is_some_and(|t| t > 2) {
                self.loss(
                    "mnx.unsupported-repeat-times",
                    "a repeat played more than twice plays twice",
                    location(),
                );
            }
        }
        if let Some(tempo) = list(shared, "tempos").first() {
            let value = text(&tempo["value"], "base").and_then(value_of);
            let dots = tempo["value"]["dots"].as_u64().unwrap_or(0).min(4) as u8;
            if let (Some(bpm), Some(value)) = (tempo["bpm"].as_f64(), value) {
                let quarters = bpm * value.beats(dots);
                if quarters.is_finite() && (1.0..=f64::from(u16::MAX)).contains(&quarters) {
                    measure.tempo = Some(quarters.round() as u16);
                }
            }
        }
        for (key, name) in [("segno", "Segno"), ("coda", "Coda"), ("fine", "Fine")] {
            if shared[key].is_object() {
                measure.navigation = Some(name.to_string());
            }
        }
        if let Some(kind) = text(&shared["jump"], "type") {
            let name = match kind {
                "dc" => Some("DaCapo"),
                "dcAlFine" => Some("DaCapoAlFine"),
                "dcAlCoda" => Some("DaCapoAlCoda"),
                "dsAlFine" => Some("DalSegnoAlFine"),
                "dsAlCoda" => Some("DalSegnoAlCoda"),
                "toCoda" => Some("ToCoda"),
                "segno" => Some("Segno"),
                _ => None,
            };
            measure.navigation = name.map(str::to_string);
        }
        if shared["caesura"].is_object() || shared["fermata"].is_object() {
            self.loss(
                "mnx.unsupported-barline-mark",
                "a fermata or caesura on a barline is not imported",
                location(),
            );
        }
    }

    /// Read events, tuplets, grace groups and spaces into one voice.
    fn content(
        &mut self,
        items: &[Value],
        notes: &mut Vec<Note>,
        address: Address,
        tuplet: Option<&TupletInfo>,
        interval: (i32, i32),
        depth: usize,
    ) -> Result<(), Error> {
        if depth > MAX_DEPTH {
            return Err(malformed("content is nested too deeply"));
        }
        for item in items {
            match text(item, "type").unwrap_or("event") {
                "event" => {
                    let note = self.event(item, notes.len(), address, interval)?;
                    if let Some(mut note) = note {
                        note.tuplet = tuplet.cloned();
                        notes.push(note);
                    }
                }
                "grace" => {
                    let slash = item["slash"].as_bool().unwrap_or(true);
                    for event in list(item, "content") {
                        if let Some(mut note) = self.event(event, notes.len(), address, interval)? {
                            note.is_grace = true;
                            note.grace_slash = slash;
                            notes.push(note);
                        }
                    }
                }
                "tuplet" => {
                    let ratio = tuplet_info(item);
                    if ratio.is_none() || tuplet.is_some() {
                        self.loss(
                            "mnx.unsupported-tuplet",
                            "a nested or unusual tuplet may play with the wrong length",
                            format!("/parts/{}/measures/{}", address.0, address.2),
                        );
                    }
                    let first = notes.len();
                    self.content(
                        list(item, "content"),
                        notes,
                        address,
                        ratio.as_ref().or(tuplet),
                        interval,
                        depth + 1,
                    )?;
                    let last = notes.len();
                    if ratio.is_some() && last > first {
                        if last - first == 1 {
                            notes[first].tuplet_boundary = Some(TupletBoundary::StartStop);
                        } else {
                            notes[first].tuplet_boundary = Some(TupletBoundary::Start);
                            notes[last - 1].tuplet_boundary = Some(TupletBoundary::Stop);
                        }
                    }
                }
                "space" => {
                    if let Some(mut length) = pair(&item["duration"]) {
                        for value in [
                            Duration::Whole,
                            Duration::Half,
                            Duration::Quarter,
                            Duration::Eighth,
                            Duration::Sixteenth,
                            Duration::ThirtySecond,
                            Duration::SixtyFourth,
                            Duration::HundredTwentyEighth,
                        ] {
                            let (num, den) = value.as_fraction();
                            let unit = Fraction::new(num.into(), den.into());
                            while !length.less_than(unit) && notes.len() < MAX_NOTES {
                                let mut rest = Note::rest(value.clone());
                                rest.hidden = true;
                                notes.push(rest);
                                length = length.minus(unit);
                            }
                        }
                    }
                }
                "tremolo" => {
                    let first = notes.len();
                    let marks = item["marks"].as_u64().unwrap_or(1).clamp(1, 4) as u8;
                    for event in list(item, "content") {
                        if let Some(note) = self.event(event, notes.len(), address, interval)? {
                            notes.push(note);
                        }
                    }
                    // Each note of the pair is written with the whole value and sounds half.
                    if notes.len() == first + 2 {
                        for (note, end) in notes[first..].iter_mut().zip(["start", "stop"]) {
                            note.tremolo_pair = Some(end.to_string());
                            note.articulations.push(Articulation::Tremolo(marks));
                            note.tuplet = Some(TupletInfo {
                                actual_notes: 2,
                                normal_notes: 1,
                            });
                        }
                    }
                }
                _ => self.loss(
                    "mnx.unsupported-content",
                    "a kind of sequence content is not imported",
                    format!("/parts/{}/measures/{}", address.0, address.2),
                ),
            }
        }
        Ok(())
    }

    fn event(
        &mut self,
        source: &Value,
        index: usize,
        mut address: Address,
        (letters, half_steps): (i32, i32),
    ) -> Result<Option<Note>, Error> {
        address.4 = index;
        self.note_count += 1;
        if self.note_count > MAX_NOTES {
            return Err(malformed(format!("more than {MAX_NOTES} events")));
        }
        let location = format!("/parts/{}/measures/{}", address.0, address.2);
        let Some(duration) = text(&source["duration"], "base").and_then(value_of) else {
            self.loss(
                "mnx.unsupported-duration",
                "an event with a missing or unsupported note value is left out",
                location,
            );
            return Ok(None);
        };
        let mut pitches: Vec<(Pitch, &Value)> = Vec::new();
        for note in list(source, "notes") {
            let pitch = &note["pitch"];
            let step = text(pitch, "step")
                .and_then(|s| s.chars().next())
                .and_then(Step::from_char);
            let octave = small(&pitch["octave"]).filter(|o| (-1..=10).contains(o));
            let (Some(step), Some(octave)) = (step, octave) else {
                self.loss(
                    "mnx.invalid-pitch",
                    "an invalid pitch is left out",
                    location.clone(),
                );
                continue;
            };
            let alter = small(&pitch["alter"]).unwrap_or(0).clamp(-3, 3);
            let sounding = Pitch::with_alter(step, octave as i8, alter as i8);
            pitches.push((transpose(&sounding, letters, half_steps), note));
        }
        let mut note = match pitches.split_first() {
            Some(((first, _), rest)) => {
                let mut note = Note::new(first.clone(), duration);
                note.pitches.extend(rest.iter().map(|(p, _)| p.clone()));
                note
            }
            None => {
                let mut note = Note::rest(duration);
                if let Some(kit) = list(source, "kitNotes").first() {
                    note.is_rest = false;
                    note.is_unpitched = true;
                    note.pitches = vec![Pitch::new(Step::B, 4)];
                    note.instrument_id = text(kit, "kitComponent").map(str::to_string);
                }
                note
            }
        };
        note.dot_count = source["duration"]["dots"].as_u64().unwrap_or(0).min(4) as u8;

        let mut tie_starts = vec![false; pitches.len()];
        for (i, (_, raw)) in pitches.iter().enumerate() {
            if let Some(id) = text(raw, "id") {
                self.notes.insert(id.to_string(), (address, i));
            }
            for tie in list(raw, "ties") {
                tie_starts[i] = true;
                if let Some(target) = text(tie, "target") {
                    self.ties.push(((address, i), target.to_string()));
                }
            }
        }
        note.tie_start = !tie_starts.is_empty() && tie_starts.iter().all(|&t| t);
        if !note.tie_start && tie_starts.contains(&true) {
            note.tie_start = true;
            note.pitch_tie_starts = tie_starts;
        }
        if let Some(id) = text(source, "id") {
            self.events.insert(id.to_string(), address);
        }
        for slur in list(source, "slurs") {
            if let Some(target) = text(slur, "target") {
                self.slurs.push((address, target.to_string()));
            }
        }
        if source["fermata"].is_object() {
            note.articulations.push(Articulation::Fermata);
        }
        if let Some(markings) = source["markings"].as_object() {
            for (name, value) in markings {
                let articulation = match name.as_str() {
                    "accent" => Articulation::Accent,
                    "staccato" => Articulation::Staccato,
                    "staccatissimo" => Articulation::Staccatissimo,
                    "tenuto" => Articulation::Tenuto,
                    "strongAccent" => Articulation::Marcato,
                    "breath" => Articulation::BreathMark,
                    "caesura" => Articulation::Caesura,
                    "tremolo" => {
                        Articulation::Tremolo(value["marks"].as_u64().unwrap_or(1).clamp(1, 4) as u8)
                    }
                    "bowDirection" if value["direction"] == "up" => Articulation::UpBow,
                    "bowDirection" => Articulation::DownBow,
                    _ => {
                        self.loss(
                            "mnx.unsupported-marking",
                            "a marking is not imported",
                            location.clone(),
                        );
                        continue;
                    }
                };
                note.articulations.push(articulation);
            }
        }
        note.stem_up = match text(source, "stemDirection") {
            Some("up") => Some(true),
            Some("down") => Some(false),
            _ => None,
        };
        if let Some(lines) = source["lyrics"]["lines"].as_object() {
            let mut verses: Vec<(Option<u8>, Lyric)> = lines
                .iter()
                .filter_map(|(id, line)| {
                    let syllabic = match text(line, "type") {
                        Some("start") => "begin",
                        Some("middle") => "middle",
                        Some("end") => "end",
                        _ => "single",
                    };
                    Some((
                        id.parse().ok(),
                        Lyric {
                            placement_above: None,
                            text: text(line, "text")?.to_string(),
                            syllabic: syllabic.to_string(),
                            extend: line["extender"].is_object(),
                        },
                    ))
                })
                .collect();
            verses.sort_by_key(|(verse, _)| verse.unwrap_or(u8::MAX));
            let mut next = 1;
            for (verse, lyric) in verses {
                let verse = verse
                    .filter(|v| (next..=VerseLyric::MAX_VERSE).contains(v))
                    .unwrap_or(next);
                if verse == 1 {
                    note.lyric = Some(lyric);
                } else if verse <= VerseLyric::MAX_VERSE {
                    note.additional_lyrics.push(VerseLyric { verse, lyric });
                }
                next = verse.saturating_add(1);
            }
        }
        Ok(Some(note))
    }

    fn beams(&mut self, measure: &mut Measure, body: &Value, place: (usize, usize, usize)) {
        for beam in list(body, "beams") {
            let members: Vec<Address> = list(beam, "events")
                .iter()
                .filter_map(|id| self.events.get(id.as_str()?).copied())
                .filter(|a| (a.0, a.1, a.2) == place)
                .collect();
            if members.len() < 2 {
                continue;
            }
            for (position, member) in members.iter().enumerate() {
                if let Some(note) = measure.voices[member.3].get_mut(member.4) {
                    note.beam = if position == 0 {
                        BeamState::Begin
                    } else if position + 1 == members.len() {
                        BeamState::End
                    } else {
                        BeamState::Continue
                    };
                }
            }
        }
    }

    /// Mark the far ends of ties and slurs.
    fn connect(&mut self, score: &mut Score) {
        for (_, target) in std::mem::take(&mut self.ties) {
            let Some(&(address, pitch)) = self.notes.get(&target) else {
                continue;
            };
            if let Some(note) = note_at(score, address) {
                if note.pitches.len() > 1 {
                    if note.pitch_tie_ends.len() != note.pitches.len() {
                        note.pitch_tie_ends = vec![false; note.pitches.len()];
                    }
                    note.pitch_tie_ends[pitch] = true;
                }
                note.tie_end = true;
            }
        }
        for (start, target) in std::mem::take(&mut self.slurs) {
            let Some(&end) = self.events.get(&target) else {
                self.loss(
                    "mnx.unresolved-slur",
                    "a slur names an event that does not exist",
                    format!("/parts/{}/measures/{}", start.0, start.2),
                );
                continue;
            };
            if let Some(note) = note_at(score, start) {
                note.slur_start = true;
            }
            if let Some(note) = note_at(score, end) {
                note.slur_end = true;
            }
        }
    }

    /// Endings, dynamics, hairpins and ottavas, which name positions rather than notes.
    fn spans(&mut self, score: &mut Score, parts: &[Value], global: &[Value]) {
        let ids: HashMap<&str, usize> = global
            .iter()
            .enumerate()
            .filter_map(|(i, m)| Some((text(m, "id")?, i)))
            .collect();
        for staff in score.parts.iter_mut().flat_map(|p| &mut p.staves) {
            for (index, shared) in global.iter().enumerate() {
                let ending = &shared["ending"];
                if !ending.is_object() {
                    continue;
                }
                let numbers: Vec<u8> = list(ending, "numbers")
                    .iter()
                    .filter_map(|n| n.as_u64().and_then(|n| u8::try_from(n).ok()))
                    .collect();
                let number = numbers.first().copied().unwrap_or(1);
                let length = usize::try_from(ending["duration"].as_u64().unwrap_or(1))
                    .unwrap_or(1)
                    .max(1);
                let last = index
                    .saturating_add(length - 1)
                    .min(staff.measures.len().saturating_sub(1));
                for (offset, measure) in staff.measures[index..=last].iter_mut().enumerate() {
                    let kind = match (offset == 0, index + offset == last) {
                        (true, true) => "begin_end",
                        (true, false) => "begin",
                        (false, true) => "end",
                        (false, false) => "mid",
                    };
                    measure.volta = Some(VoltaBracket {
                        number,
                        kind: kind.to_string(),
                        numbers: if numbers.len() > 1 {
                            numbers.clone()
                        } else {
                            Vec::new()
                        },
                    });
                    measure.volta_discontinue = ending["open"].as_bool().unwrap_or(false);
                }
            }
        }
        for (part, source) in score.parts.iter_mut().zip(parts) {
            for (index, body) in list(source, "measures").iter().enumerate() {
                for dynamic in list(body, "dynamics") {
                    let Some(staff) = staff_of(part, dynamic) else {
                        continue;
                    };
                    let at = position(&dynamic["position"]);
                    match text(dynamic, "type") {
                        Some("gradual") => {
                            let kind = if dynamic["wedgeType"] == "increasing" {
                                HairpinKind::Crescendo
                            } else {
                                HairpinKind::Decrescendo
                            };
                            let end = text(&dynamic["end"], "measure")
                                .and_then(|id| ids.get(id).copied())
                                .unwrap_or(index);
                            let end_at = position(&dynamic["end"]["position"]);
                            if let Some(note) = note_near(staff, index, at, false) {
                                note.hairpin_start = Some(kind);
                            }
                            if let Some(note) = note_near(staff, end, end_at, true) {
                                note.hairpin_end = true;
                            }
                        }
                        _ => {
                            let value = text(dynamic, "value").and_then(dynamic_of);
                            match (value, note_near(staff, index, at, false)) {
                                (Some(value), Some(note)) => note.dynamic = Some(value),
                                _ => self.loss(
                                    "mnx.unsupported-dynamic",
                                    "a dynamic is not imported",
                                    format!("/measures/{index}/dynamics"),
                                ),
                            }
                        }
                    }
                }
                for ottava in list(body, "ottavas") {
                    let Some(staff) = staff_of(part, ottava) else {
                        continue;
                    };
                    let kind = match small(&ottava["value"]) {
                        Some(1) => OttavaKind::Va8,
                        Some(-1) => OttavaKind::Vb8,
                        Some(2) => OttavaKind::Ma15,
                        Some(-2) => OttavaKind::Mb15,
                        _ => {
                            self.loss(
                                "mnx.unsupported-ottava",
                                "a three-octave ottava is not imported",
                                format!("/measures/{index}/ottavas"),
                            );
                            continue;
                        }
                    };
                    let end = text(&ottava["end"], "measure")
                        .and_then(|id| ids.get(id).copied())
                        .unwrap_or(index);
                    let end_at = position(&ottava["end"]["position"]);
                    if let Some(note) =
                        note_near(staff, index, position(&ottava["position"]), false)
                    {
                        note.ottava_start = Some(kind);
                    }
                    if let Some(note) = note_near(staff, end, end_at, false) {
                        note.ottava_end = true;
                    }
                }
            }
        }
    }
}

fn note_at(score: &mut Score, address: Address) -> Option<&mut Note> {
    let (part, staff, measure, voice, index) = address;
    score
        .parts
        .get_mut(part)?
        .staves
        .get_mut(staff)?
        .measures
        .get_mut(measure)?
        .voices[voice]
        .get_mut(index)
}

fn staff_of<'a>(part: &'a mut Part, direction: &Value) -> Option<&'a mut Staff> {
    let number = usize::try_from(direction["staff"].as_u64().unwrap_or(1)).ok()?;
    part.staves.get_mut(number.checked_sub(1)?)
}

/// The note of the first voice sounding at `at`; with `ending`, the last one starting before it.
fn note_near(staff: &mut Staff, measure: usize, at: Fraction, ending: bool) -> Option<&mut Note> {
    let voice = &mut staff.measures.get_mut(measure)?.voices[0];
    let mut onset = Fraction::ZERO;
    let mut found = None;
    for (index, note) in voice.iter().enumerate() {
        if note.is_grace {
            continue;
        }
        let starts_in_range = if ending {
            onset.less_than(at)
        } else {
            !at.less_than(onset)
        };
        if starts_in_range || found.is_none() {
            found = Some(index);
        }
        onset = onset.add(Fraction::of(note));
    }
    voice.get_mut(found?)
}

/// MNX has no bar length: a bar lasts as long as its longest voice on any staff. Record that
/// where it differs from the meter (a pickup or an irregular bar), and give an empty bar a rest.
fn fit_lengths(score: &mut Score, measure_count: usize) {
    let mut meter = TimeSignature::default();
    for index in 0..measure_count {
        let staves = || score.parts.iter().flat_map(|p| &p.staves);
        if let Some(time) = staves()
            .filter_map(|s| s.measures.get(index))
            .find_map(|m| m.time_sig.as_ref())
        {
            meter = time.clone();
        }
        // A lone whole rest stands for the whole bar, whatever its length.
        let longest = staves()
            .filter_map(|s| s.measures.get(index))
            .flat_map(|m| &m.voices)
            .filter(|voice| !is_bar_rest(voice))
            .map(|voice| voice.iter().map(Note::beats).sum::<f64>())
            .fold(0.0, f64::max);
        let length = (longest > 0.0 && (longest - meter.total_beats()).abs() > 1e-6)
            .then(|| MeasureLength::from_beats(longest))
            .flatten();
        for staff in score.parts.iter_mut().flat_map(|p| &mut p.staves) {
            if let Some(measure) = staff.measures.get_mut(index) {
                measure.actual_length = length;
                if measure.voices.iter().all(Vec::is_empty) {
                    measure.voices[0].push(Note::rest(Duration::Whole));
                }
            }
        }
    }
}

fn is_bar_rest(voice: &[Note]) -> bool {
    matches!(voice, [rest] if rest.is_rest && rest.duration == Duration::Whole)
}

fn read_clef(value: &Value) -> Option<Clef> {
    let sign = match text(value, "sign")? {
        "P" => "percussion",
        other => other,
    };
    let line = small(&value["staffPosition"])
        .filter(|p| (-4..=4).contains(p) && p % 2 == 0)
        .and_then(|p| u8::try_from(p / 2 + 3).ok());
    if line.is_none() && sign != "percussion" {
        return None;
    }
    let octave = small(&value["octave"]).unwrap_or(0).clamp(-3, 3) as i8;
    Clef::from_sign(sign, line, octave)
}

/// The ratio of a tuplet whose inner and outer values may differ (three eighths in the time of
/// one quarter is 3 in 2).
fn tuplet_info(item: &Value) -> Option<TupletInfo> {
    let side = |key: &str| {
        let value = &item[key];
        let duration = text(&value["duration"], "base").and_then(value_of)?;
        let dots = value["duration"]["dots"].as_u64().unwrap_or(0).min(4) as u8;
        let multiple = value["multiple"]
            .as_u64()
            .filter(|m| (1..=255).contains(m))?;
        Some((multiple, duration.beats(dots)))
    };
    let (inner, inner_value) = side("inner")?;
    let (outer, outer_value) = side("outer")?;
    let normal = outer as f64 * outer_value / inner_value;
    ((normal.fract() == 0.0) && (1.0..=255.0).contains(&normal)).then_some(TupletInfo {
        actual_notes: inner as u8,
        normal_notes: normal as u8,
    })
}

fn dynamic_of(name: &str) -> Option<Dynamic> {
    Some(match name {
        "pppp" => Dynamic::Pppp,
        "ppp" => Dynamic::Ppp,
        "pp" => Dynamic::Pp,
        "p" => Dynamic::P,
        "mp" => Dynamic::Mp,
        "mf" => Dynamic::Mf,
        "f" => Dynamic::F,
        "ff" => Dynamic::Ff,
        "fff" => Dynamic::Fff,
        "ffff" => Dynamic::Ffff,
        "n" => Dynamic::N,
        _ => return None,
    })
}

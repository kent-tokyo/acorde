//! MNX writer.

use super::{staff_distance, transpose, value_name};
use crate::Error;
use crate::fraction::Fraction;
use crate::report::Diagnostic;
use acorde_core::{
    Articulation, Barline, BeamState, Clef, Dynamic, HairpinKind, Measure, Note, OttavaKind, Part,
    Score, Staff, tuplet_group_ranges,
};
use serde_json::{Map, Value, json};

const MAX_DIAGNOSTICS: usize = 1_024;

/// Serialize a score to an MNX JSON document.
pub fn serialize_mnx(score: &Score) -> Result<String, Error> {
    Ok(write_score(score)?.0)
}

pub(crate) fn write_score(score: &Score) -> Result<(String, Vec<Diagnostic>), Error> {
    let materialized = score.with_legacy_spanner_flags();
    let score: &Score = &materialized;
    let mut writer = Writer {
        diagnostics: Vec::new(),
        next_id: 0,
        lyric_lines: std::collections::BTreeSet::new(),
    };
    let document = writer.document(score);
    let text = serde_json::to_string_pretty(&document)
        .map_err(|e| Error::Mnx(format!("serialization failed: {e}")))?;
    Ok((text, writer.diagnostics))
}

struct Writer {
    diagnostics: Vec<Diagnostic>,
    next_id: u64,
    lyric_lines: std::collections::BTreeSet<u8>,
}

/// The ids one note of a voice gets before anything refers to them.
#[derive(Clone)]
struct Ids {
    event: String,
    notes: Vec<String>,
}

/// A spanner that started and waits for its end note.
struct Open {
    measure: usize,
    position: Fraction,
}

fn fraction(value: Fraction) -> Value {
    json!({ "fraction": [value.num, value.den] })
}

fn measure_id(index: usize) -> String {
    format!("m{}", index + 1)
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

    fn id(&mut self, prefix: &str) -> String {
        self.next_id += 1;
        format!("{prefix}{}", self.next_id)
    }

    fn document(&mut self, score: &Score) -> Value {
        let parts: Vec<Value> = score
            .parts
            .iter()
            .enumerate()
            .map(|(index, part)| self.part(index, part))
            .collect();
        let mut global = Map::new();
        global.insert("measures".into(), Value::Array(self.global_measures(score)));
        if !self.lyric_lines.is_empty() {
            let order: Vec<String> = self.lyric_lines.iter().map(u8::to_string).collect();
            global.insert("lyrics".into(), json!({ "lineOrder": order }));
        }
        let beams = score.parts.iter().flat_map(|p| &p.staves).any(|staff| {
            staff
                .measures
                .iter()
                .flat_map(|m| m.voices.iter().flatten())
                .any(|n| n.beam != BeamState::None)
        });
        let mut mnx = json!({ "version": 1 });
        if beams {
            mnx["support"] = json!({ "useBeams": true });
        }
        if !score.metadata.title.is_empty() || !score.metadata.composer.is_empty() {
            self.loss(
                "mnx.export-unsupported-metadata",
                "MNX has no title or composer fields yet",
                "/score/metadata".to_string(),
            );
        }
        object([
            ("mnx", mnx),
            ("global", Value::Object(global)),
            ("parts", Value::Array(parts)),
        ])
    }

    fn global_measures(&mut self, score: &Score) -> Vec<Value> {
        let Some(staff) = score.parts.first().and_then(|p| p.staves.first()) else {
            return Vec::new();
        };
        // Keys are sounding keys: undo the first staff's transposition.
        let semitones = -i32::from(staff.transpose_semitones);
        let shift = 7 * semitones - 12 * staff_distance(semitones);
        let count = score
            .parts
            .iter()
            .flat_map(|p| &p.staves)
            .map(|s| s.measures.len())
            .max()
            .unwrap_or(0);
        let empty = Measure::default();
        let mut out = Vec::with_capacity(count);
        for index in 0..count {
            let measure = staff.measures.get(index).unwrap_or(&empty);
            let mut object = Map::new();
            object.insert("id".into(), json!(measure_id(index)));
            let time = measure
                .time_sig
                .as_ref()
                .or((index == 0).then_some(&score.settings.time_signature));
            if let Some(time) = time {
                let mut value = json!({ "count": time.numerator, "unit": time.denominator });
                if let Some(symbol) = measure.time_symbol {
                    value["display"] = json!(match symbol {
                        acorde_core::TimeSymbol::Cut => "cut",
                        _ => "common",
                    });
                }
                object.insert("time".into(), value);
            }
            let key = measure
                .key_sig
                .as_ref()
                .or((index == 0).then_some(&score.settings.key_signature));
            if let Some(key) = key {
                let fifths = (i32::from(key.fifths) - shift).clamp(-7, 7);
                object.insert("key".into(), json!({ "fifths": fifths }));
            }
            let barline = match measure.barline_right {
                Barline::Double => Some("double"),
                Barline::Final => Some("final"),
                Barline::Dashed => Some("dashed"),
                Barline::Dotted => Some("dotted"),
                Barline::Invisible => Some("noBarline"),
                _ => None,
            };
            // The last bar draws a final barline unless told otherwise.
            if let Some(kind) = barline {
                object.insert("barline".into(), json!({ "type": kind }));
            } else if index + 1 == count {
                object.insert("barline".into(), json!({ "type": "regular" }));
            }
            if matches!(
                measure.barline_left,
                Barline::RepeatStart | Barline::RepeatBoth
            ) {
                object.insert("repeatStart".into(), json!({}));
            }
            if matches!(
                measure.barline_right,
                Barline::RepeatEnd | Barline::RepeatBoth
            ) {
                object.insert("repeatEnd".into(), json!({}));
            }
            if let Some(volta) = &measure.volta
                && matches!(volta.kind.as_str(), "begin" | "begin_end")
            {
                let mut length = 1;
                let mut open = false;
                if volta.kind == "begin" {
                    match staff.measures[index + 1..].iter().position(|m| {
                        m.volta
                            .as_ref()
                            .is_some_and(|v| matches!(v.kind.as_str(), "end" | "begin_end"))
                    }) {
                        Some(offset) => length = offset + 2,
                        None => open = true,
                    }
                }
                let mut ending = json!({ "duration": length, "numbers": volta.passes() });
                if open || measure.volta_discontinue {
                    ending["open"] = json!(true);
                }
                object.insert("ending".into(), ending);
            }
            if let Some(bpm) = measure
                .tempo
                .or((index == 0).then_some(score.settings.tempo_bpm))
            {
                object.insert(
                    "tempos".into(),
                    json!([{ "bpm": bpm, "value": { "base": "quarter" } }]),
                );
            }
            if let Some(navigation) = &measure.navigation {
                self.navigation(&mut object, navigation, measure, staff, index);
            }
            if measure.rehearsal.is_some() || measure.tempo_text.is_some() {
                self.loss(
                    "mnx.export-unsupported-text",
                    "rehearsal marks and tempo words are not written",
                    format!("/score/measure/{}", index + 1),
                );
            }
            out.push(Value::Object(object));
        }
        out
    }

    fn navigation(
        &mut self,
        object: &mut Map<String, Value>,
        navigation: &str,
        measure: &Measure,
        staff: &Staff,
        index: usize,
    ) {
        let at = measure.navigation_position_beats.map_or_else(
            || {
                if matches!(navigation, "Segno" | "Coda") {
                    Fraction::ZERO
                } else {
                    Fraction::from_beats(staff.measure_beats(index, &Default::default()))
                }
            },
            Fraction::from_beats,
        );
        let location = fraction(at);
        match navigation {
            "Segno" => object.insert("segno".into(), json!({ "location": location })),
            "Coda" => object.insert("coda".into(), json!({ "location": location })),
            "Fine" => object.insert("fine".into(), json!({ "location": location })),
            other => {
                let kind = match other {
                    "DaCapo" => "dc",
                    "DaCapoAlFine" => "dcAlFine",
                    "DaCapoAlCoda" => "dcAlCoda",
                    "DalSegnoAlFine" => "dsAlFine",
                    "DalSegno" | "DalSegnoAlCoda" => "dsAlCoda",
                    "ToCoda" => "toCoda",
                    _ => {
                        self.loss(
                            "mnx.export-unsupported-navigation",
                            "a navigation mark is not written",
                            format!("/score/measure/{}", index + 1),
                        );
                        return;
                    }
                };
                object.insert("jump".into(), json!({ "type": kind, "location": location }))
            }
        };
    }

    fn part(&mut self, part_index: usize, part: &Part) -> Value {
        let mut object = Map::new();
        object.insert("id".into(), json!(format!("P{}", part_index + 1)));
        if !part.name.is_empty() {
            object.insert("name".into(), json!(part.name));
        }
        if !part.short_name.is_empty() {
            object.insert("shortName".into(), json!(part.short_name));
        }
        if part.staves.len() > 1 {
            object.insert("staves".into(), json!(part.staves.len()));
        }
        let semitones = part
            .staves
            .first()
            .map_or(0, |s| i32::from(s.transpose_semitones));
        if semitones != 0 {
            object.insert(
                "transposition".into(),
                json!({ "interval": {
                    "halfSteps": -semitones,
                    "staffDistance": staff_distance(-semitones),
                } }),
            );
        }
        let count = part
            .staves
            .iter()
            .map(|s| s.measures.len())
            .max()
            .unwrap_or(0);
        let mut measures: Vec<Map<String, Value>> = (0..count).map(|_| Map::new()).collect();
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let number = (part.staves.len() > 1).then_some(staff_index + 1);
            self.staff(part_index, staff_index, number, staff, &mut measures);
        }
        for measure in &mut measures {
            measure
                .entry("sequences")
                .or_insert_with(|| Value::Array(Vec::new()));
        }
        object.insert(
            "measures".into(),
            Value::Array(measures.into_iter().map(Value::Object).collect()),
        );
        Value::Object(object)
    }

    fn staff(
        &mut self,
        part_index: usize,
        staff_index: usize,
        number: Option<usize>,
        staff: &Staff,
        measures: &mut [Map<String, Value>],
    ) {
        // Ids first, so ties and slurs can name notes that come later.
        let ids: Vec<[Vec<Ids>; 4]> = staff
            .measures
            .iter()
            .map(|measure| {
                std::array::from_fn(|v| {
                    measure.voices[v]
                        .iter()
                        .map(|note| Ids {
                            event: self.id("ev"),
                            notes: note.pitches.iter().map(|_| self.id("n")).collect(),
                        })
                        .collect()
                })
            })
            .collect();
        let flat: [Vec<(&Note, &Ids)>; 4] = std::array::from_fn(|v| {
            staff
                .measures
                .iter()
                .zip(&ids)
                .flat_map(|(m, i)| m.voices[v].iter().zip(&i[v]))
                .collect()
        });
        let mut cursor = [0usize; 4];
        let mut meter = Default::default();
        let mut open_hairpin: Option<(HairpinKind, usize, Open)> = None;
        let mut open_ottava: Option<(OttavaKind, Open)> = None;
        let semitones = i32::from(staff.transpose_semitones);
        for (index, measure) in staff.measures.iter().enumerate() {
            if let Some(time) = &measure.time_sig {
                meter = time.clone();
            }
            let location = format!(
                "/score/part/{}/staff/{}/measure/{}",
                part_index + 1,
                staff_index + 1,
                index + 1
            );
            let mut clefs = Vec::new();
            let opening = measure
                .clef
                .as_ref()
                .or((index == 0).then_some(&staff.clef));
            if let Some(clef) = opening {
                clefs.push(clef_object(clef, number, None));
            }
            for change in &measure.mid_clefs {
                if let Some(beats) = change.offset.beats() {
                    clefs.push(clef_object(
                        &change.clef,
                        number,
                        Some(Fraction::from_beats(beats)),
                    ));
                }
            }
            push_all(&mut measures[index], "clefs", clefs);

            let full = Fraction::from_beats(measure.duration_beats(&meter));
            for (voice_index, voice) in measure.voices.iter().enumerate() {
                if voice.is_empty() {
                    continue;
                }
                let mut sequence = Map::new();
                if let Some(number) = number {
                    sequence.insert("staff".into(), json!(number));
                }
                if measure.voices[1..].iter().any(|v| !v.is_empty()) {
                    sequence.insert(
                        "voice".into(),
                        json!(format!("{}", staff_index * 4 + voice_index + 1)),
                    );
                }
                // A lone whole rest is a bar rest in any meter.
                if let [rest] = voice.as_slice()
                    && rest.is_rest
                    && !rest.hidden
                    && rest.tuplet.is_none()
                    && ((rest.duration == acorde_core::Duration::Whole && rest.dot_count == 0)
                        || Fraction::of(rest) == full)
                {
                    let mut bar_rest = json!({});
                    if rest.articulations.contains(&Articulation::Fermata) {
                        bar_rest["fermata"] = json!({});
                    }
                    sequence.insert("content".into(), json!([]));
                    sequence.insert("fullMeasure".into(), bar_rest);
                    push_all(
                        &mut measures[index],
                        "sequences",
                        vec![Value::Object(sequence)],
                    );
                    cursor[voice_index] += 1;
                    continue;
                }
                let start = cursor[voice_index];
                let content = self.content(
                    voice,
                    &flat[voice_index],
                    start,
                    semitones,
                    number,
                    &location,
                );
                cursor[voice_index] += voice.len();
                sequence.insert("content".into(), Value::Array(content));
                push_all(
                    &mut measures[index],
                    "sequences",
                    vec![Value::Object(sequence)],
                );
                push_all(
                    &mut measures[index],
                    "beams",
                    beams(voice, &ids[index][voice_index]),
                );

                // Dynamics, hairpins and ottavas sit at positions, not on events.
                let mut onset = Fraction::ZERO;
                for note in voice {
                    let end = onset.add(Fraction::of(note));
                    if let Some(dynamic) = &note.dynamic {
                        match dynamic_name(dynamic) {
                            Some(value) => {
                                let mut object = json!({
                                    "type": "immediate",
                                    "value": value,
                                    "position": fraction(onset),
                                });
                                if let Some(number) = number {
                                    object["staff"] = json!(number);
                                }
                                push_all(&mut measures[index], "dynamics", vec![object]);
                            }
                            None => self.loss(
                                "mnx.export-unsupported-dynamic",
                                "a combined dynamic is not written",
                                location.clone(),
                            ),
                        }
                    }
                    if note.hairpin_end
                        && open_hairpin
                            .as_ref()
                            .is_some_and(|(_, voice, _)| *voice == voice_index)
                        && let Some((kind, _, open)) = open_hairpin.take()
                    {
                        let mut object = json!({
                            "type": "gradual",
                            "wedgeType": match kind {
                                HairpinKind::Crescendo => "increasing",
                                HairpinKind::Decrescendo => "decreasing",
                            },
                            "position": fraction(open.position),
                            "end": { "measure": measure_id(index), "position": fraction(end) },
                        });
                        if let Some(number) = number {
                            object["staff"] = json!(number);
                        }
                        push_all(&mut measures[open.measure], "dynamics", vec![object]);
                    }
                    if let Some(kind) = note.hairpin_start {
                        open_hairpin = Some((
                            kind,
                            voice_index,
                            Open {
                                measure: index,
                                position: onset,
                            },
                        ));
                    }
                    if let Some(kind) = note.ottava_start {
                        open_ottava = Some((
                            kind,
                            Open {
                                measure: index,
                                position: onset,
                            },
                        ));
                    }
                    if note.ottava_end
                        && let Some((kind, open)) = open_ottava.take()
                    {
                        let value = match kind {
                            OttavaKind::Va8 => 1,
                            OttavaKind::Vb8 => -1,
                            OttavaKind::Ma15 => 2,
                            _ => -2,
                        };
                        let mut object = json!({
                            "value": value,
                            "position": fraction(open.position),
                            "end": { "measure": measure_id(index), "position": fraction(onset) },
                        });
                        if let Some(number) = number {
                            object["staff"] = json!(number);
                        }
                        push_all(&mut measures[open.measure], "ottavas", vec![object]);
                    }
                    onset = end;
                }
            }
            if !measure.texts.is_empty()
                || measure.expression_text.is_some()
                || !measure.figured_bass.is_empty()
                || !measure.timed_pedals.is_empty()
                || !measure.timed_dynamics.is_empty()
            {
                self.loss(
                    "mnx.export-unsupported-direction",
                    "text, figured bass and directions placed between notes are not written",
                    location.clone(),
                );
            }
        }
        if staff.tablature.is_some() {
            self.loss(
                "mnx.export-unsupported-tablature",
                "tablature is written as ordinary notation",
                format!("/score/part/{}/staff/{}", part_index + 1, staff_index + 1),
            );
        }
    }

    /// The events, tuplets and grace groups of one voice in one bar.
    fn content(
        &mut self,
        voice: &[Note],
        flat: &[(&Note, &Ids)],
        start: usize,
        semitones: i32,
        staff: Option<usize>,
        location: &str,
    ) -> Vec<Value> {
        let groups = tuplet_group_ranges(voice);
        let mut content = Vec::new();
        let mut index = 0;
        while index < voice.len() {
            let note = &voice[index];
            if note.is_cue {
                self.loss(
                    "mnx.export-unsupported-cue",
                    "cue notes are left out",
                    location.to_string(),
                );
                index += 1;
                continue;
            }
            if note.is_grace {
                let end = (index..voice.len())
                    .find(|&i| !voice[i].is_grace)
                    .unwrap_or(voice.len());
                let events: Vec<Value> = (index..end)
                    .map(|i| self.event(flat, start + i, semitones, location))
                    .collect();
                content.push(object([
                    ("type", json!("grace")),
                    ("slash", json!(note.grace_slash)),
                    ("content", Value::Array(events)),
                ]));
                index = end;
                continue;
            }
            if let Some(&(first, last)) = groups.iter().find(|(first, _)| *first == index) {
                let last = last.min(voice.len() - 1);
                let events: Vec<Value> = (first..=last)
                    .map(|i| self.event(flat, start + i, semitones, location))
                    .collect();
                match tuplet_ratio(&voice[first..=last]) {
                    Some((inner, outer)) => {
                        let mut tuplet = object([
                            ("type", json!("tuplet")),
                            ("inner", inner),
                            ("outer", outer),
                            ("content", Value::Array(events)),
                        ]);
                        if let Some(staff) = staff {
                            tuplet["staff"] = json!(staff);
                        }
                        content.push(tuplet);
                    }
                    None => {
                        self.loss(
                            "mnx.export-unsupported-tuplet",
                            "an incomplete tuplet is written without its ratio",
                            location.to_string(),
                        );
                        content.extend(events);
                    }
                }
                index = last + 1;
                continue;
            }
            if note.is_rest && note.hidden {
                let length = Fraction::of(note);
                content.push(json!({
                    "type": "space",
                    "duration": [length.num, length.den],
                }));
            } else {
                content.push(self.event(flat, start + index, semitones, location));
            }
            index += 1;
        }
        content
    }

    fn event(
        &mut self,
        flat: &[(&Note, &Ids)],
        at: usize,
        semitones: i32,
        location: &str,
    ) -> Value {
        let (note, ids) = flat[at];
        let mut duration = json!({ "base": value_name(&note.duration) });
        if note.dot_count > 0 {
            duration["dots"] = json!(note.dot_count);
        }
        let mut event = object([("id", json!(ids.event)), ("duration", duration)]);
        if note.is_rest || note.pitches.is_empty() {
            event["rest"] = json!({});
        } else {
            let notes: Vec<Value> = note
                .pitches
                .iter()
                .enumerate()
                .map(|(i, pitch)| {
                    let sounding = transpose(pitch, staff_distance(semitones), semitones);
                    let mut value = json!({
                        "step": sounding.step.to_char().to_string(),
                        "octave": sounding.octave,
                    });
                    if sounding.alter != 0 {
                        value["alter"] = json!(sounding.alter);
                    }
                    if pitch.microtone_cents != 0 {
                        self.loss(
                            "mnx.export-microtone",
                            "microtonal offsets are not written",
                            location.to_string(),
                        );
                    }
                    let mut object = object([("id", json!(ids.notes[i])), ("pitch", value)]);
                    let tied = note
                        .pitch_tie_starts
                        .get(i)
                        .copied()
                        .filter(|_| note.pitch_tie_starts.len() == note.pitches.len())
                        .unwrap_or(note.tie_start);
                    if tied {
                        // The tie goes to the same pitch in the next note that has it.
                        let next = flat[at + 1..].iter().find(|(n, _)| !n.is_grace);
                        let target = next.and_then(|(n, ids)| {
                            n.pitches
                                .iter()
                                .position(|p| p == pitch)
                                .map(|j| ids.notes[j].clone())
                        });
                        object["ties"] = match target {
                            Some(target) => json!([{ "target": target }]),
                            None => json!([{ "lv": true }]),
                        };
                    }
                    object
                })
                .collect();
            event["notes"] = Value::Array(notes);
        }
        if note.slur_start {
            // Slurs close in order: the first end not taken by a slur opened in between.
            let mut depth = 0;
            let target = flat[at + 1..].iter().find(|(n, _)| {
                if n.slur_end && depth == 0 {
                    return true;
                }
                depth += usize::from(n.slur_start);
                depth = depth.saturating_sub(usize::from(n.slur_end));
                false
            });
            match target {
                Some((_, ids)) => event["slurs"] = json!([{ "target": ids.event }]),
                None => self.loss(
                    "mnx.export-unsupported-slur",
                    "a slur without an end in its voice is not written",
                    location.to_string(),
                ),
            }
        }
        let mut markings = Map::new();
        for articulation in &note.articulations {
            let name = match articulation {
                Articulation::Accent => "accent",
                Articulation::Staccato => "staccato",
                Articulation::Staccatissimo => "staccatissimo",
                Articulation::Tenuto => "tenuto",
                Articulation::Marcato => "strongAccent",
                Articulation::BreathMark => "breath",
                Articulation::Caesura => "caesura",
                Articulation::Fermata => {
                    event["fermata"] = json!({});
                    continue;
                }
                Articulation::Tremolo(marks) => {
                    markings.insert("tremolo".into(), json!({ "marks": (*marks).max(1) }));
                    continue;
                }
                Articulation::UpBow => {
                    markings.insert("bowDirection".into(), json!({ "direction": "up" }));
                    continue;
                }
                Articulation::DownBow => {
                    markings.insert("bowDirection".into(), json!({ "direction": "down" }));
                    continue;
                }
                _ => {
                    self.loss(
                        "mnx.export-unsupported-articulation",
                        "an articulation or ornament is not written",
                        location.to_string(),
                    );
                    continue;
                }
            };
            markings.insert(name.into(), json!({}));
        }
        if !markings.is_empty() {
            event["markings"] = Value::Object(markings);
        }
        if let Some(up) = note.stem_up {
            event["stemDirection"] = json!(if up { "up" } else { "down" });
        }
        let mut lines = Map::new();
        let verses = note
            .lyric
            .iter()
            .map(|l| (1, l))
            .chain(note.additional_lyrics.iter().map(|v| (v.verse, &v.lyric)));
        for (verse, lyric) in verses {
            let kind = match lyric.syllabic.as_str() {
                "begin" => "start",
                "middle" => "middle",
                "end" => "end",
                _ => "whole",
            };
            let mut line = json!({ "text": lyric.text, "type": kind });
            if lyric.extend {
                line["extender"] = json!({});
            }
            lines.insert(verse.to_string(), line);
            self.lyric_lines.insert(verse);
        }
        if !lines.is_empty() {
            event["lyrics"] = object([("lines", Value::Object(lines))]);
        }
        if note.chord_symbol.is_some() || note.technique_text.is_some() {
            self.loss(
                "mnx.export-unsupported-text",
                "chord symbols and technique text are not written",
                location.to_string(),
            );
        }
        event
    }
}

/// A JSON object that takes its values: `json!` would copy a whole subtree at each level.
fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

fn push_all(object: &mut Map<String, Value>, key: &str, values: Vec<Value>) {
    if values.is_empty() {
        return;
    }
    if let Value::Array(list) = object
        .entry(key)
        .or_insert_with(|| Value::Array(Vec::new()))
    {
        list.extend(values);
    }
}

fn clef_object(clef: &Clef, staff: Option<usize>, position: Option<Fraction>) -> Value {
    let sign = match clef.to_musicxml_sign() {
        "G" => "G",
        "F" => "F",
        "C" => "C",
        _ => "P",
    };
    // Staff positions count up from the middle line; line 3 is 0.
    let line = i32::from(clef.musicxml_line());
    let staff_position = if sign == "P" { 0 } else { (line - 3) * 2 };
    let mut inner = json!({ "sign": sign, "staffPosition": staff_position });
    if clef.octave_change() != 0 {
        inner["octave"] = json!(clef.octave_change());
    }
    let mut object = object([("clef", inner)]);
    if let Some(staff) = staff {
        object["staff"] = json!(staff);
    }
    if let Some(position) = position {
        object["position"] = fraction(position);
    }
    object
}

/// Beam groups of a voice, from the authored begin and end marks.
fn beams(voice: &[Note], ids: &[Ids]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut group: Vec<&str> = Vec::new();
    for (note, id) in voice.iter().zip(ids) {
        match note.beam {
            BeamState::Begin => {
                group.clear();
                group.push(&id.event);
            }
            BeamState::Continue if !group.is_empty() => group.push(&id.event),
            BeamState::End if !group.is_empty() => {
                group.push(&id.event);
                out.push(json!({ "events": group }));
                group.clear();
            }
            _ => {}
        }
    }
    out
}

/// `inner` and `outer` of a tuplet holding `notes`: how many of which written value sound in
/// the time of how many.
fn tuplet_ratio(notes: &[Note]) -> Option<(Value, Value)> {
    let ratio = notes.iter().find_map(|n| n.tuplet.as_ref())?;
    let written = notes
        .iter()
        .filter(|n| !n.is_grace)
        .fold(Fraction::ZERO, |sum, note| {
            let mut plain = note.clone();
            plain.tuplet = None;
            sum.add(Fraction::of(&plain))
        });
    let actual = u64::from(ratio.actual_notes.max(1));
    let normal = u64::from(ratio.normal_notes.max(1));
    // The written group is `actual` units long; that unit must be a plain note value.
    let unit = Fraction::new(written.num, written.den * actual);
    if unit.num != 1 || !unit.den.is_power_of_two() || unit.den > 128 {
        return None;
    }
    let base = match unit.den {
        1 => "whole",
        2 => "half",
        4 => "quarter",
        8 => "eighth",
        16 => "16th",
        32 => "32nd",
        64 => "64th",
        _ => "128th",
    };
    let value = json!({ "base": base });
    Some((
        json!({ "multiple": actual, "duration": value }),
        json!({ "multiple": normal, "duration": value }),
    ))
}

fn dynamic_name(dynamic: &Dynamic) -> Option<&'static str> {
    Some(match dynamic {
        Dynamic::Pppp => "pppp",
        Dynamic::Ppp => "ppp",
        Dynamic::Pp => "pp",
        Dynamic::P => "p",
        Dynamic::Mp => "mp",
        Dynamic::Mf => "mf",
        Dynamic::F => "f",
        Dynamic::Ff => "ff",
        Dynamic::Fff => "fff",
        Dynamic::Ffff => "ffff",
        Dynamic::N => "n",
        _ => return None,
    })
}

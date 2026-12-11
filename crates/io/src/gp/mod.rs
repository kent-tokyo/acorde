//! Guitar Pro import: 3/4/5 (`.gp3`, `.gp4`, `.gp5`, see [`gp5`]), 6 (`.gpx`) and 7/8 (`.gp`).
//!
//! A `.gp` file (Guitar Pro 7/8) is a ZIP archive whose `Content/score.gpif` holds the score as
//! GPIF XML; a `.gpx` file (Guitar Pro 6) stores the same `score.gpif` in a "BCFZ"-compressed
//! sector file system. GPIF is
//! referential: master bars list one bar per staff, bars list voices, voices list beats, beats
//! reference a rhythm and notes, all by id. This importer resolves those references into the
//! canonical [`Score`]: one part per track, one staff per GPIF staff, tablature tuning and capo,
//! string/fret positions, and the guitar techniques acorde models. Everything else it meets is
//! reported as a typed diagnostic rather than dropped silently.

use crate::{Diagnostic, Error, ImportReport, REPORT_SCHEMA_VERSION};
use acorde_core::{
    Articulation, Barline, BeamState, Clef, Duration, Dynamic, GuitarBendPoint, GuitarTechnique,
    KeySignature, Lyric, Measure, MeasureLength, Note, NoteHead, Part, Pitch, Score, Staff,
    StaffKind, Step, StyledText, TabPosition, TablatureConfig, TextStyle, TimeSignature,
    TupletInfo, VoltaBracket, compute_beams,
};
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read};
use zip::ZipArchive;

const MAX_GP_COMPRESSED: usize = 64 * 1024 * 1024;
const MAX_GP_ENTRIES: usize = 4096;
const MAX_GPIF_BYTES: u64 = 64 * 1024 * 1024;
const MAX_GPIF_ELEMENTS: usize = 4_000_000;
const MAX_GPIF_DEPTH: usize = 128;
const MAX_GP_MEASURES: usize = 10_000;
const GPIF_ENTRY: &str = "Content/score.gpif";

/// Parse a Guitar Pro 3/4/5 (`.gp3`–`.gp5`), 6 (`.gpx`) or 7/8 (`.gp`) file; the format is
/// detected from its bytes.
pub fn parse_gp(data: &[u8]) -> Result<Score, Error> {
    Ok(parse_gp_with_report(data)?.score)
}

/// Parse a Guitar Pro 3–8 file, reporting content outside acorde's model.
pub fn parse_gp_with_report(data: &[u8]) -> Result<ImportReport, Error> {
    if gp5::is_gp5_family(data) {
        let (score, diagnostics) = gp5::parse_gp5(data)?;
        return Ok(ImportReport {
            schema_version: REPORT_SCHEMA_VERSION,
            format: "gp".to_string(),
            score,
            diagnostics,
        });
    }
    let xml = if data.starts_with(b"BCFZ") || data.starts_with(b"BCFS") {
        gpx::read_gpif(data)?
    } else {
        read_gpif(data)?
    };
    let (score, diagnostics) = parse_gpif(&xml)?;
    Ok(ImportReport {
        schema_version: REPORT_SCHEMA_VERSION,
        format: "gp".to_string(),
        score,
        diagnostics,
    })
}

/// Extract `Content/score.gpif` from a `.gp` archive, with size and entry-count limits.
fn read_gpif(data: &[u8]) -> Result<String, Error> {
    if data.len() > MAX_GP_COMPRESSED {
        return Err(Error::TooLarge(data.len()));
    }
    let mut archive = ZipArchive::new(Cursor::new(data))
        .map_err(|error| Error::Zip(format!("invalid Guitar Pro archive: {error}")))?;
    if archive.len() > MAX_GP_ENTRIES {
        return Err(Error::Zip("too many Guitar Pro archive entries".into()));
    }
    let entry = archive.by_name(GPIF_ENTRY).map_err(|_| {
        Error::Zip(format!(
            "'{GPIF_ENTRY}' not found; only Guitar Pro 6/7/8 (.gpx/.gp) files are supported"
        ))
    })?;
    if entry.size() > MAX_GPIF_BYTES {
        return Err(Error::TooLarge(entry.size() as usize));
    }
    let mut bytes = Vec::new();
    entry
        .take(MAX_GPIF_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| Error::Zip(format!("failed to read '{GPIF_ENTRY}': {error}")))?;
    if bytes.len() as u64 > MAX_GPIF_BYTES {
        return Err(Error::TooLarge(bytes.len()));
    }
    crate::decode_xml_text(&bytes)
}

mod gp5;
mod gpx;

// ── Minimal bounded DOM ─────────────────────────────────────────────────────

#[derive(Debug, Default)]
struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    text: String,
    children: Vec<Node>,
}

impl Node {
    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|child| child.name == name)
    }

    fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |child| child.name == name)
    }

    fn path(&self, path: &str) -> Option<&Node> {
        path.split('/')
            .try_fold(self, |node, name| node.child(name))
    }

    fn text_at(&self, path: &str) -> Option<&str> {
        self.path(path).map(|node| node.text.trim())
    }

    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    /// `<Properties><Property name="...">` lookup used by GPIF tracks, staves and notes.
    fn property(&self, name: &str) -> Option<&Node> {
        self.child("Properties")?
            .children_named("Property")
            .find(|property| property.attr("name") == Some(name))
    }
}

fn parse_dom(xml: &str) -> Result<Node, Error> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<Node> = vec![Node::default()];
    let mut elements = 0usize;
    let open = |event: &quick_xml::events::BytesStart<'_>| -> Result<Node, Error> {
        let mut node = Node {
            name: String::from_utf8_lossy(event.local_name().as_ref()).into_owned(),
            ..Node::default()
        };
        for attribute in event.attributes().flatten() {
            let value = attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map_err(|error| Error::Xml(error.to_string()))?;
            node.attrs.push((
                String::from_utf8_lossy(attribute.key.local_name().as_ref()).into_owned(),
                value.into_owned(),
            ));
        }
        Ok(node)
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                elements += 1;
                if elements > MAX_GPIF_ELEMENTS || stack.len() > MAX_GPIF_DEPTH {
                    return Err(Error::Xml("GPIF document is too large or too deep".into()));
                }
                stack.push(open(&event)?);
            }
            Ok(Event::Empty(event)) => {
                elements += 1;
                if elements > MAX_GPIF_ELEMENTS {
                    return Err(Error::Xml("GPIF document is too large".into()));
                }
                let node = open(&event)?;
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                }
            }
            Ok(Event::End(_)) => {
                let node = stack
                    .pop()
                    .ok_or_else(|| Error::Xml("unbalanced GPIF".into()))?;
                match stack.last_mut() {
                    Some(parent) => parent.children.push(node),
                    None => return Err(Error::Xml("unbalanced GPIF".into())),
                }
            }
            Ok(Event::Text(text)) => {
                if let Some(node) = stack.last_mut() {
                    let decoded = text
                        .decode()
                        .map_err(|error| Error::Xml(error.to_string()))?;
                    node.text.push_str(&decoded);
                }
            }
            Ok(Event::CData(data)) => {
                if let Some(node) = stack.last_mut() {
                    node.text.push_str(&String::from_utf8_lossy(data.as_ref()));
                }
            }
            Ok(Event::GeneralRef(reference)) => {
                if let Some(node) = stack.last_mut() {
                    let reference = format!("&{};", String::from_utf8_lossy(reference.as_ref()));
                    if let Ok(decoded) = quick_xml::escape::unescape(&reference) {
                        node.text.push_str(&decoded);
                    }
                }
            }
            Ok(Event::DocType(_)) => {
                return Err(Error::Xml(
                    "DOCTYPE declarations are not allowed in GPIF".into(),
                ));
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(Error::Xml(error.to_string())),
            _ => {}
        }
    }
    let mut document = stack
        .pop()
        .filter(|_| stack.is_empty())
        .ok_or_else(|| Error::Xml("unbalanced GPIF".into()))?;
    document
        .children
        .pop()
        .ok_or_else(|| Error::Xml("empty GPIF document".into()))
}

// ── Conversion ──────────────────────────────────────────────────────────────

/// Unsupported GPIF content, counted per kind and reported once per kind.
#[derive(Default)]
struct Losses(BTreeMap<&'static str, (usize, &'static str)>);

impl Losses {
    fn add(&mut self, code: &'static str, reason: &'static str) {
        self.0.entry(code).or_insert((0, reason)).0 += 1;
    }

    fn into_diagnostics(self) -> Vec<Diagnostic> {
        self.0
            .into_iter()
            .map(|(code, (count, reason))| {
                let mut diagnostic = Diagnostic::warning(code, reason);
                diagnostic.preserved_value = Some(count.to_string());
                diagnostic
            })
            .collect()
    }
}

struct StaffInfo {
    tuning: Option<Vec<i16>>,
    capo: u8,
    /// Chord names by id, from the staff's (or track's) diagram collection.
    chords: HashMap<String, String>,
}

/// Chord names by id in a `DiagramCollection`/`ChordCollection` property (GP 7.5+ keeps it on
/// the staff, earlier files on the track).
fn gp_chord_names(nodes: &[&Node]) -> HashMap<String, String> {
    let mut names = HashMap::new();
    for node in nodes {
        for collection in ["DiagramCollection", "ChordCollection"] {
            let Some(items) = node
                .property(collection)
                .and_then(|property| property.child("Items"))
            else {
                continue;
            };
            for item in items.children_named("Item") {
                if let (Some(id), Some(name)) = (item.attr("id"), item.attr("name")) {
                    names
                        .entry(id.to_string())
                        .or_insert_with(|| name.trim().to_string());
                }
            }
        }
    }
    names
}

fn ids(text: &str) -> Vec<i64> {
    text.split_whitespace()
        .filter_map(|value| value.parse::<i64>().ok())
        .collect()
}

fn index_by_id<'a>(root: &'a Node, container: &str, item: &'a str) -> HashMap<String, &'a Node> {
    root.child(container)
        .map(|node| {
            node.children_named(item)
                .filter_map(|child| Some((child.attr("id")?.to_string(), child)))
                .collect()
        })
        .unwrap_or_default()
}

fn gp_duration(value: &str, losses: &mut Losses) -> Duration {
    match value {
        "Whole" => Duration::Whole,
        "Half" => Duration::Half,
        "Quarter" => Duration::Quarter,
        "Eighth" => Duration::Eighth,
        "16th" => Duration::Sixteenth,
        "32nd" => Duration::ThirtySecond,
        "64th" => Duration::SixtyFourth,
        "128th" => Duration::HundredTwentyEighth,
        "DoubleWhole" => Duration::Breve,
        _ => {
            losses.add(
                "gp.unsupported-duration",
                "note values shorter than a 128th are imported as 128ths",
            );
            Duration::HundredTwentyEighth
        }
    }
}

fn gp_dynamic(value: &str) -> Option<Dynamic> {
    Some(match value {
        "PPP" => Dynamic::Ppp,
        "PP" => Dynamic::Pp,
        "P" => Dynamic::P,
        "MP" => Dynamic::Mp,
        "MF" => Dynamic::Mf,
        "F" => Dynamic::F,
        "FF" => Dynamic::Ff,
        "FFF" => Dynamic::Fff,
        _ => return None,
    })
}

/// Guitar Pro direction names (GPIF text, and the GP5 direction table) as acorde navigation marks.
fn gp_navigation(value: &str) -> Option<&'static str> {
    Some(match value {
        "Coda" => "Coda",
        "Segno" => "Segno",
        "Fine" => "Fine",
        "DaCapo" => "DaCapo",
        "DaCapoAlCoda" => "DaCapoAlCoda",
        "DaCapoAlFine" => "DaCapoAlFine",
        "DaSegno" | "DalSegno" => "DalSegno",
        "DaSegnoAlCoda" | "DalSegnoAlCoda" => "DalSegnoAlCoda",
        "DaSegnoAlFine" | "DalSegnoAlFine" => "DalSegnoAlFine",
        "DaCoda" => "ToCoda",
        _ => return None,
    })
}

fn gp_clef(value: &str) -> Option<Clef> {
    Some(match value {
        "G2" => Clef::Treble,
        "F4" => Clef::Bass,
        "C3" => Clef::Alto,
        "C4" => Clef::Tenor,
        "Neutral" => Clef::Percussion,
        _ => return None,
    })
}

fn gp_clef_ottava(clef: Clef, ottava: Option<&str>) -> Clef {
    let octave_change = match ottava.map(str::trim) {
        Some("8vb") => -1,
        Some("8va") => 1,
        _ => return clef,
    };
    Clef::from_sign(
        clef.to_musicxml_sign(),
        Some(clef.musicxml_line()),
        octave_change,
    )
    .unwrap_or(clef)
}

fn step_semitone(step: &Step) -> i16 {
    match step {
        Step::C => 0,
        Step::D => 2,
        Step::E => 4,
        Step::F => 5,
        Step::G => 7,
        Step::A => 9,
        Step::B => 11,
    }
}

/// The note's sounding pitch from its MIDI number, spelled with the GPIF concert-pitch step and
/// accidental when they agree with it.
fn gp_pitch(note: &Node, midi: u8) -> Pitch {
    let spelled = note.property("ConcertPitch").and_then(|property| {
        let pitch = property.child("Pitch")?;
        let step = pitch
            .text_at("Step")?
            .chars()
            .next()
            .and_then(Step::from_char)?;
        let alter: i16 = match pitch.text_at("Accidental").unwrap_or("") {
            "" => 0,
            "#" => 1,
            "b" => -1,
            "##" | "x" => 2,
            "bb" => -2,
            _ => return None,
        };
        let natural = i16::from(midi) - alter - step_semitone(&step);
        (natural.rem_euclid(12) == 0).then(|| {
            let octave = (natural / 12 - 1) as i8;
            let mut pitch = Pitch::new(step, octave);
            pitch.alter = alter as i8;
            pitch
        })
    });
    spelled
        .filter(|pitch| pitch.to_midi() == i16::from(midi))
        .unwrap_or_else(|| Pitch::from_midi(midi, false))
}

fn property_text<'a>(note: &'a Node, name: &str, child: &str) -> Option<&'a str> {
    note.property(name)?.text_at(child)
}

fn property_float(note: &Node, name: &str) -> Option<f64> {
    property_text(note, name, "Float")?.parse::<f64>().ok()
}

/// Fill `beats` of rests into `voice` using the largest note values that fit.
fn pad_with_rests(voice: &mut Vec<Note>, mut beats: f64) {
    const VALUES: [(Duration, f64); 8] = [
        (Duration::Whole, 4.0),
        (Duration::Half, 2.0),
        (Duration::Quarter, 1.0),
        (Duration::Eighth, 0.5),
        (Duration::Sixteenth, 0.25),
        (Duration::ThirtySecond, 0.125),
        (Duration::SixtyFourth, 0.0625),
        (Duration::HundredTwentyEighth, 0.03125),
    ];
    while beats > 1e-6 {
        let Some((duration, length)) = VALUES.iter().find(|(_, length)| *length <= beats + 1e-6)
        else {
            break;
        };
        voice.push(Note::rest(duration.clone()));
        beats -= length;
    }
}

/// Convert GPIF XML into a score and the diagnostics for what the model cannot hold.
pub fn parse_gpif(xml: &str) -> Result<(Score, Vec<Diagnostic>), Error> {
    let root = parse_dom(xml)?;
    if root.name != "GPIF" {
        return Err(Error::Xml(format!(
            "expected a GPIF document, found <{}>",
            root.name
        )));
    }
    let mut losses = Losses::default();
    let rhythms = index_by_id(&root, "Rhythms", "Rhythm");
    let notes = index_by_id(&root, "Notes", "Note");
    let beats = index_by_id(&root, "Beats", "Beat");
    let voices = index_by_id(&root, "Voices", "Voice");
    let bars = index_by_id(&root, "Bars", "Bar");

    let mut score = Score::default();
    score.parts.clear();
    if let Some(info) = root.child("Score") {
        let text = |name: &str| info.text_at(name).unwrap_or("").to_string();
        if !text("Title").is_empty() {
            score.metadata.title = text("Title");
        }
        score.metadata.movement_title = text("SubTitle");
        score.metadata.composer = if text("Music").is_empty() {
            text("Artist")
        } else {
            text("Music")
        };
        score.metadata.lyricist = text("Words");
        score.metadata.copyright = text("Copyright");
    }

    // Tracks → parts; GPIF staves → staves (flattened in master-bar order).
    let mut staff_infos: Vec<(usize, StaffInfo)> = Vec::new();
    let tracks = root
        .child("Tracks")
        .map(|tracks| tracks.children_named("Track").collect::<Vec<_>>())
        .unwrap_or_default();
    for track in &tracks {
        let name = track.text_at("Name").unwrap_or("Track");
        let mut part = Part::new(name, track.text_at("ShortName").unwrap_or(""));
        let program = track
            .text_at("Sounds/Sound/MIDI/Program")
            .or_else(|| track.text_at("GeneralMidi/Program"))
            .and_then(|value| value.parse::<u8>().ok());
        if let Some(program) = program.filter(|program| *program < 128) {
            part.midi_program = program;
        }
        let channel = track
            .text_at("MidiConnection/PrimaryChannel")
            .or_else(|| track.text_at("GeneralMidi/PrimaryChannel"))
            .and_then(|value| value.parse::<u8>().ok());
        if let Some(channel) = channel.filter(|channel| *channel < 16) {
            part.midi_channel = channel;
        }
        let drums = track.text_at("InstrumentSet/Type") == Some("drumKit");
        if drums {
            losses.add(
                "gp.drum-kit",
                "drum-kit tracks import as notes at each articulation's MIDI key, without a kit map",
            );
        }
        // GP 7.5+ stores staff properties per staff; GP 7.0 on the track.
        let staff_nodes: Vec<&Node> = match track.child("Staves") {
            Some(staves) => staves.children_named("Staff").collect(),
            None => vec![*track],
        };
        let part_index = score.parts.len();
        for staff_node in staff_nodes {
            let tuning = (!drums)
                .then(|| staff_node.property("Tuning"))
                .flatten()
                .and_then(|property| property.text_at("Pitches"))
                .map(|pitches| {
                    pitches
                        .split_whitespace()
                        .filter_map(|value| value.parse::<i16>().ok())
                        .collect::<Vec<_>>()
                })
                .filter(|tuning| !tuning.is_empty() && tuning.len() <= 16);
            let capo = staff_node
                .property("CapoFret")
                .and_then(|property| property.text_at("Fret"))
                .and_then(|value| value.parse::<u8>().ok())
                .unwrap_or(0);
            let mut staff = Staff::new(if drums {
                Clef::Percussion
            } else {
                Clef::Treble
            });
            if let Some(tuning) = &tuning {
                staff.tablature = Some(TablatureConfig {
                    lines: tuning.len() as u8,
                    tuning_midi: tuning.clone(),
                    capo,
                });
                staff.presentation.kind = StaffKind::Tablature;
                staff.presentation.lines = tuning.len() as u8;
            } else if drums {
                staff.presentation.kind = StaffKind::Percussion;
            }
            part.staves.push(staff);
            let chords = gp_chord_names(&[staff_node, *track]);
            staff_infos.push((
                part_index,
                StaffInfo {
                    tuning,
                    capo,
                    chords,
                },
            ));
        }
        score.parts.push(part);
    }
    if score.parts.is_empty() {
        return Err(Error::Empty);
    }
    let drum_tracks: Vec<bool> = tracks
        .iter()
        .map(|track| track.text_at("InstrumentSet/Type") == Some("drumKit"))
        .collect();
    let drum_keys: Vec<Vec<u8>> =
        tracks
            .iter()
            .map(|track| {
                track
                    .path("InstrumentSet/Elements")
                    .map(|elements| {
                        elements
                            .children_named("Element")
                            .flat_map(|element| {
                                element.child("Articulations").into_iter().flat_map(
                                    |articulations| articulations.children_named("Articulation"),
                                )
                            })
                            .map(|articulation| {
                                articulation
                                    .text_at("OutputMidiNumber")
                                    .and_then(|value| value.parse::<u8>().ok())
                                    .unwrap_or(38)
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .collect();

    // Tempo automations (bar index → quarter-note BPM).
    let mut tempos: BTreeMap<usize, u16> = BTreeMap::new();
    if let Some(automations) = root.path("MasterTrack/Automations") {
        for automation in automations.children_named("Automation") {
            if automation.text_at("Type") != Some("Tempo") {
                continue;
            }
            let bar = automation
                .text_at("Bar")
                .and_then(|value| value.parse::<usize>().ok());
            let bpm = automation
                .text_at("Value")
                .and_then(|value| value.split_whitespace().next())
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|bpm| bpm.is_finite() && (1.0..=999.0).contains(bpm));
            if let (Some(bar), Some(bpm)) = (bar, bpm) {
                tempos.entry(bar).or_insert(bpm.round() as u16);
            }
        }
    }

    let master_bars = root
        .child("MasterBars")
        .map(|node| node.children_named("MasterBar").collect::<Vec<_>>())
        .unwrap_or_default();
    if master_bars.len() > MAX_GP_MEASURES {
        return Err(Error::Xml("Guitar Pro file has too many bars".into()));
    }
    let staff_count = staff_infos.len();
    let mut current_time: Option<TimeSignature> = None;
    let mut current_key: Option<i8> = None;
    let mut current_clefs: Vec<Option<Clef>> = vec![None; staff_count];
    let mut last_dynamic: Vec<String> = vec!["F".to_string(); staff_count];
    let mut previous_ending: Option<String> = None;

    for (bar_index, master_bar) in master_bars.iter().enumerate() {
        let (numerator, denominator) = master_bar
            .text_at("Time")
            .and_then(|value| value.split_once('/'))
            .and_then(|(n, d)| Some((n.trim().parse::<u8>().ok()?, d.trim().parse::<u8>().ok()?)))
            .filter(|(n, d)| *n > 0 && *d > 0 && d.is_power_of_two())
            .unwrap_or((4, 4));
        let time = TimeSignature {
            numerator,
            denominator,
        };
        let time_changed = current_time.as_ref() != Some(&time);
        if bar_index == 0 {
            score.settings.time_signature = time.clone();
        }
        let fifths = master_bar
            .text_at("Key/AccidentalCount")
            .and_then(|value| value.parse::<i8>().ok())
            .filter(|fifths| (-7..=7).contains(fifths))
            .unwrap_or(0);
        let mode = if master_bar.text_at("Key/Mode") == Some("Minor") {
            "minor"
        } else {
            "major"
        };
        let key_changed = current_key != Some(fifths);
        if bar_index == 0 {
            score.settings.key_signature = KeySignature {
                fifths,
                mode: mode.to_string(),
            };
        }
        let repeat = master_bar.child("Repeat");
        let repeat_start = repeat.and_then(|node| node.attr("start")) == Some("true");
        let repeat_end = repeat.and_then(|node| node.attr("end")) == Some("true");
        let ending = master_bar
            .text_at("AlternateEndings")
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let next_ending = master_bars
            .get(bar_index + 1)
            .and_then(|next| next.text_at("AlternateEndings"))
            .filter(|value| !value.is_empty());
        let volta = ending.as_ref().and_then(|ending| {
            let numbers: Vec<u8> = ids(ending)
                .into_iter()
                .filter_map(|number| u8::try_from(number).ok())
                .collect();
            let number = *numbers.first()?;
            let starts = previous_ending.as_deref() != Some(ending.as_str());
            let ends = next_ending != Some(ending.as_str());
            Some(VoltaBracket {
                number,
                kind: match (starts, ends) {
                    (true, true) => "begin_end",
                    (true, false) => "begin",
                    (false, true) => "end",
                    (false, false) => "mid",
                }
                .to_string(),
                numbers: if numbers.len() > 1 {
                    numbers
                } else {
                    Vec::new()
                },
            })
        });
        previous_ending = ending;
        let section = master_bar.child("Section").and_then(|section| {
            let letter = section.text_at("Letter").unwrap_or("");
            let text = section.text_at("Text").unwrap_or("");
            let label = match (letter.is_empty(), text.is_empty()) {
                (false, false) => format!("{letter} {text}"),
                (false, true) => letter.to_string(),
                (true, false) => text.to_string(),
                (true, true) => return None,
            };
            Some(label)
        });
        // Bar fermatas sit at an offset in quarter notes; they land on the note sounding there.
        let fermata_offsets: Vec<f64> = master_bar
            .child("Fermatas")
            .map(|fermatas| {
                fermatas
                    .children
                    .iter()
                    .filter(|fermata| fermata.name == "Fermata")
                    .map(|fermata| {
                        fermata
                            .text_at("Offset")
                            .and_then(|offset| {
                                let (numerator, denominator) = offset.trim().split_once('/')?;
                                let numerator: f64 = numerator.trim().parse().ok()?;
                                let denominator: f64 = denominator.trim().parse().ok()?;
                                (denominator > 0.0).then(|| numerator / denominator)
                            })
                            .unwrap_or(0.0)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut navigation = None;
        if let Some(directions) = master_bar.child("Directions") {
            for direction in &directions.children {
                match (navigation.is_none(), gp_navigation(direction.text.trim())) {
                    (true, Some(mark)) => navigation = Some(mark.to_string()),
                    (false, Some(_)) => losses.add(
                        "gp.unsupported-direction",
                        "a bar with several directions keeps only the first",
                    ),
                    (_, None) => losses.add(
                        "gp.unsupported-direction",
                        "double coda and segno-segno directions are not imported",
                    ),
                }
            }
        }
        let bar_ids = master_bar.text_at("Bars").map(ids).unwrap_or_default();

        for staff_index in 0..staff_count {
            let (part_index, info) = &staff_infos[staff_index];
            let local_staff = staff_infos[..staff_index]
                .iter()
                .filter(|(part, _)| part == part_index)
                .count();
            let mut measure = Measure::empty(numerator, denominator);
            measure.number = (bar_index + 1) as u32;
            measure.voices = [vec![], vec![], vec![], vec![]];
            if time_changed && bar_index > 0 {
                measure.time_sig = Some(time.clone());
            }
            if key_changed && bar_index > 0 {
                measure.key_sig = Some(KeySignature {
                    fifths,
                    mode: mode.to_string(),
                });
            }
            if repeat_start {
                measure.barline_left = Barline::RepeatStart;
            }
            if repeat_end {
                measure.barline_right = Barline::RepeatEnd;
            } else if master_bar.child("DoubleBar").is_some() {
                measure.barline_right = Barline::Double;
            }
            measure.volta = volta.clone();
            if staff_index == 0 {
                measure.rehearsal = section.clone();
                measure.navigation = navigation.clone();
                measure.tempo = tempos.get(&bar_index).copied();
                if bar_index == 0
                    && let Some(bpm) = measure.tempo
                {
                    score.settings.tempo_bpm = bpm;
                }
            }
            let bar = bar_ids
                .get(staff_index)
                .filter(|id| **id >= 0)
                .and_then(|id| bars.get(&id.to_string()));
            if let Some(bar) = bar {
                // A bar's `<Ottavia>` next to its clef is the clef's octave mark (a guitar's
                // treble clef with an 8 below).
                if let Some(clef) = bar
                    .text_at("Clef")
                    .and_then(gp_clef)
                    .map(|clef| gp_clef_ottava(clef, bar.text_at("Ottavia")))
                {
                    if current_clefs[staff_index].is_none() {
                        score.parts[*part_index].staves[local_staff].clef = clef.clone();
                    } else if current_clefs[staff_index].as_ref() != Some(&clef) {
                        measure.clef = Some(clef.clone());
                    }
                    current_clefs[staff_index] = Some(clef);
                }
                if bar.child("SimileMark").is_some() {
                    losses.add(
                        "gp.unsupported-simile",
                        "simile (repeat-bar) marks are not imported; the bar keeps its notes",
                    );
                }
                let voice_ids = bar.text_at("Voices").map(ids).unwrap_or_default();
                for (voice_index, voice_id) in voice_ids.iter().enumerate().take(4) {
                    if *voice_id < 0 {
                        continue;
                    }
                    let Some(voice) = voices.get(&voice_id.to_string()) else {
                        continue;
                    };
                    let beat_ids = voice.text_at("Beats").map(ids).unwrap_or_default();
                    for beat_id in beat_ids {
                        let Some(beat) = beats.get(&beat_id.to_string()) else {
                            continue;
                        };
                        if let Some(note) = convert_beat(
                            beat,
                            &BeatContext {
                                rhythms: &rhythms,
                                notes: &notes,
                                tuning: info.tuning.as_deref(),
                                chords: &info.chords,
                                drum_keys: drum_tracks
                                    .get(*part_index)
                                    .copied()
                                    .unwrap_or(false)
                                    .then(|| drum_keys[*part_index].as_slice()),
                            },
                            &mut last_dynamic[staff_index],
                            &mut measure,
                            &mut losses,
                        ) {
                            measure.voices[voice_index].push(note);
                        }
                    }
                }
            }
            for &offset in &fermata_offsets {
                place_bar_fermata(&mut measure, offset);
            }
            let _ = info.capo;
            score.parts[*part_index].staves[local_staff]
                .measures
                .push(measure);
        }
        current_time = Some(time);
        current_key = Some(fifths);
    }
    if master_bars.is_empty() {
        return Err(Error::Empty);
    }
    let pickup = master_bars
        .first()
        .is_some_and(|bar| bar.child("Anacrusis").is_some());
    finish_measures(&mut score, pickup);
    resolve_hammer_pull(&mut score);
    resolve_beat_ottavas(&mut score);
    drop_single_pitch_fingerings(&mut score);
    Ok((score, losses.into_diagnostics()))
}

struct BeatContext<'a> {
    rhythms: &'a HashMap<String, &'a Node>,
    notes: &'a HashMap<String, &'a Node>,
    tuning: Option<&'a [i16]>,
    drum_keys: Option<&'a [u8]>,
    chords: &'a HashMap<String, String>,
}

/// Marker kept in `technique_text` until the hammer-on/pull-off direction is known.
const HOPO_MARK: &str = "\u{0}gp-hopo";

fn convert_beat(
    beat: &Node,
    context: &BeatContext<'_>,
    last_dynamic: &mut String,
    measure: &mut Measure,
    losses: &mut Losses,
) -> Option<Note> {
    let rhythm = beat
        .child("Rhythm")
        .and_then(|rhythm| rhythm.attr("ref"))
        .and_then(|id| context.rhythms.get(id));
    let duration = rhythm
        .and_then(|rhythm| rhythm.text_at("NoteValue"))
        .map(|value| gp_duration(value, losses))
        .unwrap_or(Duration::Quarter);
    let dots = rhythm
        .and_then(|rhythm| rhythm.child("AugmentationDot"))
        .and_then(|dot| dot.attr("count"))
        .and_then(|count| count.parse::<u8>().ok())
        .unwrap_or(0)
        .min(3);
    let tuplet = rhythm
        .and_then(|rhythm| rhythm.child("PrimaryTuplet"))
        .and_then(|tuplet| {
            let actual = tuplet.attr("num")?.parse::<u8>().ok()?;
            let normal = tuplet.attr("den")?.parse::<u8>().ok()?;
            (actual > 0 && normal > 0).then_some(TupletInfo {
                actual_notes: actual,
                normal_notes: normal,
            })
        });
    if rhythm
        .and_then(|rhythm| rhythm.child("SecondaryTuplet"))
        .is_some()
    {
        losses.add(
            "gp.nested-tuplet",
            "nested (secondary) tuplets keep only the outer ratio",
        );
    }

    let note_ids = beat.text_at("Notes").map(ids).unwrap_or_default();
    let mut result: Option<Note> = None;
    let mut member_ties: Vec<(bool, bool)> = Vec::new();
    for note_id in note_ids {
        let Some(node) = context.notes.get(&note_id.to_string()) else {
            continue;
        };
        let string = property_text(node, "String", "String").and_then(|v| v.parse::<u8>().ok());
        let fret = property_text(node, "Fret", "Fret").and_then(|v| v.parse::<u8>().ok());
        let midi = match context.drum_keys {
            Some(keys) => node
                .text_at("InstrumentArticulation")
                .and_then(|value| value.parse::<usize>().ok())
                .and_then(|index| keys.get(index).copied()),
            None => property_text(node, "Midi", "Number")
                .and_then(|value| value.parse::<u8>().ok())
                .or_else(|| {
                    let open = *context.tuning?.get(usize::from(string?))?;
                    u8::try_from(open + i16::from(fret?)).ok()
                }),
        }
        .filter(|midi| *midi <= 127);
        let Some(midi) = midi else {
            losses.add(
                "gp.note-without-pitch",
                "a note with neither a MIDI pitch nor a resolvable string/fret is skipped",
            );
            continue;
        };
        let pitch = if context.drum_keys.is_some() {
            Pitch::from_midi(midi, false)
        } else {
            gp_pitch(node, midi)
        };
        // GPIF strings count from 0 = lowest; acorde's string 1 is the lowest.
        let tab = match (context.tuning, string, fret) {
            (Some(tuning), Some(string), Some(fret)) if usize::from(string) < tuning.len() => {
                Some(TabPosition {
                    string: string + 1,
                    fret,
                })
            }
            _ => None,
        };
        let note = match result.as_mut() {
            Some(note) => {
                note.pitches.push(pitch);
                note
            }
            None => {
                result = Some(Note::new(pitch, duration.clone()));
                result.as_mut()?
            }
        };
        if context.drum_keys.is_some() {
            note.is_unpitched = true;
        }
        if let Some(tab) = tab {
            if note.tab_position.is_none() {
                note.tab_position = Some(tab.clone());
            }
            note.tab_positions.push(tab);
        }
        apply_note_effects(node, note, losses);
        // `<AntiAccent>Normal</AntiAccent>` is a ghost note: its notehead in parentheses.
        if node
            .text_at("AntiAccent")
            .is_some_and(|value| value.eq_ignore_ascii_case("normal"))
        {
            let member = note.pitches.len() - 1;
            note.set_parenthesized(member, true);
        }
        let tie = node.child("Tie");
        let flag = |name: &str| tie.and_then(|tie| tie.attr(name)) == Some("true");
        member_ties.push((flag("origin"), flag("destination")));
    }

    let mut note = match result {
        Some(note) => note,
        None => Note::rest(duration),
    };
    // Guitar Pro ties each note of a chord separately.
    if member_ties.len() == note.pitches.len() && !note.is_rest {
        let starts: Vec<bool> = member_ties.iter().map(|tie| tie.0).collect();
        let ends: Vec<bool> = member_ties.iter().map(|tie| tie.1).collect();
        note.set_pitch_ties(&starts, &ends);
    }
    note.dot_count = dots;
    note.tuplet = tuplet;
    if let Some(grace) = beat.text_at("GraceNotes") {
        note.is_grace = true;
        if grace == "OnBeat" {
            losses.add(
                "gp.on-beat-grace",
                "on-beat grace notes import as ordinary (before-beat) grace notes",
            );
        }
    }
    // Grace beats carry their own (usually default) dynamic; only main beats mark a change.
    if let Some(dynamic) = beat.text_at("Dynamic")
        && !note.is_rest
        && !note.is_grace
        && dynamic != last_dynamic.as_str()
    {
        note.dynamic = gp_dynamic(dynamic);
        *last_dynamic = dynamic.to_string();
    }
    if let Some(lyrics) = beat.child("Lyrics") {
        for (index, line) in lyrics.children_named("Line").enumerate() {
            let text = line.text.trim();
            if text.is_empty() || note.is_rest {
                continue;
            }
            let lyric = Lyric {
                placement_above: None,
                text: text.to_string(),
                syllabic: "single".to_string(),
                extend: false,
            };
            if index == 0 {
                note.lyric = Some(lyric);
            } else if let Ok(verse) = u8::try_from(index + 1) {
                note.additional_lyrics
                    .push(acorde_core::VerseLyric { verse, lyric });
            }
        }
    }
    if let Some(text) = beat.text_at("FreeText").filter(|text| !text.is_empty()) {
        measure.texts.push({
            let mut value = StyledText::new(TextStyle::Generic, text.to_string());
            value.placement = Some("above".to_string());
            value
        });
    }
    for (element, code, reason) in [
        (
            "Whammy",
            "gp.unsupported-whammy",
            "whammy-bar dives are not imported",
        ),
        (
            "Fadding",
            "gp.unsupported-volume-swell",
            "fade-in/volume swells are not imported",
        ),
    ] {
        if beat.child(element).is_some() {
            losses.add(code, reason);
        }
    }
    // Wah pedal: open "o" and closed "+", the marks MuseScore's guitar palette uses as well.
    if let Some(wah) = beat.text_at("Wah") {
        let mark = match wah.trim().to_ascii_lowercase().as_str() {
            "open" => Some(Articulation::OpenString),
            "closed" => Some(Articulation::Stopped),
            _ => None,
        };
        match mark {
            Some(mark) if !note.is_rest => {
                if !note.articulations.contains(&mark) {
                    note.articulations.push(mark);
                }
            }
            Some(_) => {}
            None => losses.add(
                "gp.unsupported-wah",
                "wah pedal marks other than open/closed are not imported",
            ),
        }
    }
    // Guitar Pro 6 stores whammy dives as beat properties instead of a <Whammy> element.
    if beat.child("Whammy").is_none() && beat.property("WhammyBar").is_some() {
        losses.add("gp.unsupported-whammy", "whammy-bar dives are not imported");
    }
    if !note.is_rest {
        apply_beat_strokes(beat, &mut note, losses);
    }
    // A beat's chord: its name becomes the chord symbol; the diagram's fret grid is not kept.
    if let Some(id) = beat.text_at("Chord") {
        losses.add(
            "gp.unsupported-chord-diagram",
            "chord diagrams (fret grids) attached to beats are not imported; their names are",
        );
        match context
            .chords
            .get(id.trim())
            .and_then(|name| crate::chord_label::parse_chord_label(name))
        {
            Some(mut chord) => {
                chord.placement = Some("above".to_string());
                note.chord_symbol = Some(chord);
            }
            None => losses.add(
                "gp.unsupported-chord-name",
                "a chord name that is not a chord symbol (root and kind) is not imported",
            ),
        }
    }
    // A beat's ottava is held per beat until `resolve_beat_ottavas` joins runs into spans.
    if let Some(value) = beat.text_at("Ottavia") {
        match gp_ottava(value) {
            Some(kind) => note.ottava_start = Some(kind),
            None => losses.add("gp.unsupported-beat-ottava", "unknown beat ottava mark"),
        }
    }
    Some(note)
}

/// Beat-level picking marks. Tremolo picking becomes stem slashes (`1/2` = one mark, `1/4` = two,
/// `1/8` = three, as Guitar Pro draws them). A pick stroke is written with the down-bow/up-bow
/// signs MusicXML also uses for picking. A brush (strum) becomes an arpeggio: a downstroke strikes
/// the low string first, so it rolls upwards in pitch.
fn apply_beat_strokes(beat: &Node, note: &mut Note, losses: &mut Losses) {
    if let Some(value) = beat.text_at("Tremolo") {
        let marks = match value {
            "1/2" => Some(1),
            "1/4" => Some(2),
            "1/8" => Some(3),
            _ => None,
        };
        match marks {
            Some(marks) => push_articulation(note, Articulation::Tremolo(marks)),
            None => losses.add(
                "gp.unsupported-tremolo-picking",
                "tremolo picking with an unknown speed is not imported",
            ),
        }
    }
    let direction = |name: &str| {
        beat.property(name)
            .map(|property| property.text_at("Direction").unwrap_or("Down") == "Up")
    };
    if let Some(up) = direction("PickStroke") {
        push_articulation(
            note,
            if up {
                Articulation::UpBow
            } else {
                Articulation::DownBow
            },
        );
    }
    if let Some(up) = direction("Brush") {
        note.arpeggiate = Some(!up);
    }
}

fn push_articulation(note: &mut Note, articulation: Articulation) {
    if !note.articulations.contains(&articulation) {
        note.articulations.push(articulation);
    }
}

fn apply_note_effects(node: &Node, note: &mut Note, losses: &mut Losses) {
    if let Some(tie) = node.child("Tie") {
        if tie.attr("origin") == Some("true") {
            note.tie_start = true;
        }
        if tie.attr("destination") == Some("true") {
            note.tie_end = true;
        }
    }
    if node.property("Muted").is_some() {
        note.note_head = NoteHead::X;
    }
    if node.property("PalmMuted").is_some() {
        note.technique_text = Some("P.M.".to_string());
    } else if node.child("LetRing").is_some() && note.technique_text.is_none() {
        note.technique_text = Some("let ring".to_string());
    }
    if let Some(flags) = node
        .text_at("Accent")
        .and_then(|value| value.parse::<u32>().ok())
    {
        let mut push = |articulation: Articulation| {
            if !note.articulations.contains(&articulation) {
                note.articulations.push(articulation);
            }
        };
        if flags & 0x01 != 0 {
            push(Articulation::Staccato);
        }
        if flags & 0x04 != 0 {
            push(Articulation::Marcato);
        }
        if flags & 0x08 != 0 {
            push(Articulation::Accent);
        }
        if flags & 0x10 != 0 {
            push(Articulation::Tenuto);
        }
    }
    // Guitar Pro writes `HarmonicType` (and `HarmonicFret`); older files a bare `Harmonic`.
    if (node.property("Harmonic").is_some() || node.property("HarmonicType").is_some())
        && !note.articulations.contains(&Articulation::Harmonic)
    {
        note.articulations.push(Articulation::Harmonic);
        if property_text(node, "HarmonicType", "HType").is_some_and(|kind| kind != "Natural") {
            losses.add(
                "gp.harmonic-type",
                "artificial, pinch, tap and semi harmonics import as natural harmonics",
            );
        }
    }
    if let Some(trill) = node.child("Trill") {
        if !note.articulations.contains(&Articulation::Trill) {
            note.articulations.push(Articulation::Trill);
        }
        // GPIF stores the auxiliary note as a MIDI pitch.
        if let (Some(target), Some(midi)) = (
            trill.text.trim().parse::<i16>().ok(),
            property_text(node, "Midi", "Number").and_then(|value| value.parse::<i16>().ok()),
        ) {
            let interval = target - midi;
            if interval != 0 {
                note.trill_interval_semitones = i8::try_from(interval).ok();
            }
        }
    }
    if node.property("Bended").is_some() && note.guitar_technique.is_none() {
        note.guitar_technique = Some(GuitarTechnique::Bend);
        // GPIF bend values are hundredths of a whole tone (100 = full bend = 200 cents); offsets
        // are percent of the note.
        let point = |value: &str, offset: &str| {
            let alter = property_float(node, value)?;
            let position = property_float(node, offset).unwrap_or(0.0);
            Some(GuitarBendPoint {
                position_per_mille: (position.clamp(0.0, 100.0) * 10.0).round() as u16,
                alter_cents: (alter * 2.0).round().clamp(-2400.0, 2400.0) as i16,
            })
        };
        note.guitar_bend_curve = [
            point("BendOriginValue", "BendOriginOffset"),
            point("BendMiddleValue", "BendMiddleOffset1"),
            point("BendMiddleValue", "BendMiddleOffset2"),
            point("BendDestinationValue", "BendDestinationOffset"),
        ]
        .into_iter()
        .flatten()
        .collect();
        finish_bend_curve(note);
    }
    if node.property("HopoOrigin").is_some() && note.guitar_technique.is_none() {
        note.guitar_technique = Some(GuitarTechnique::HammerOn);
        if note.technique_text.is_none() {
            note.technique_text = Some(HOPO_MARK.to_string());
        }
    }
    apply_note_effects_rest(node, note, losses);
}

/// Normalise a bend curve read from Guitar Pro: acorde curves span the whole note, strictly
/// increasing from 0 to 1000 per mille, and the summary alteration is the largest excursion.
fn finish_bend_curve(note: &mut Note) {
    {
        note.guitar_bend_curve
            .sort_by_key(|point| point.position_per_mille);
        note.guitar_bend_curve
            .dedup_by(|a, b| a.position_per_mille == b.position_per_mille);
        if let Some(first) = note.guitar_bend_curve.first().copied()
            && first.position_per_mille > 0
        {
            note.guitar_bend_curve.insert(
                0,
                GuitarBendPoint {
                    position_per_mille: 0,
                    alter_cents: first.alter_cents,
                },
            );
        }
        if let Some(last) = note.guitar_bend_curve.last().copied()
            && last.position_per_mille < 1000
        {
            note.guitar_bend_curve.push(GuitarBendPoint {
                position_per_mille: 1000,
                alter_cents: last.alter_cents,
            });
        }
        note.guitar_bend_alter_cents = note
            .guitar_bend_curve
            .iter()
            .map(|point| point.alter_cents)
            .max_by_key(|cents| cents.abs());
    }
}

fn apply_note_effects_rest(node: &Node, note: &mut Note, losses: &mut Losses) {
    if let Some(flags) = property_text(node, "Slide", "Flags").and_then(|v| v.parse::<u32>().ok()) {
        if flags & 0x03 != 0 && note.guitar_technique.is_none() {
            note.guitar_technique = Some(GuitarTechnique::Slide);
        }
        for articulation in gp_slide_marks(flags) {
            if !note.articulations.contains(&articulation) {
                note.articulations.push(articulation);
            }
        }
        if flags & !0x3f != 0 {
            losses.add(
                "gp.unsupported-slide-type",
                "pick slides are not imported (shift, legato and in/out slides are)",
            );
        }
    }
    if node.property("Tapped").is_some() && !note.articulations.contains(&Articulation::Tap) {
        note.articulations.push(Articulation::Tap);
    }
    if node.property("LeftHandTapped").is_some()
        && !note.articulations.contains(&Articulation::LeftHandTap)
    {
        note.articulations.push(Articulation::LeftHandTap);
    }
    if node.child("Vibrato").is_some() && !note.articulations.contains(&Articulation::Vibrato) {
        note.articulations.push(Articulation::Vibrato);
    }
    if node.child("RightFingering").is_some() {
        losses.add(
            "gp.unsupported-right-hand-fingering",
            "right-hand (p-i-m-a-c) fingering is not imported",
        );
    }
    // Left-hand fingering: GPIF letters I/M/A/C are fingers 1–4 and P the thumb (0), kept
    // per string of a chord.
    if let Some(finger) = node.text_at("LeftFingering") {
        let number = match finger {
            "P" => Some(0),
            "I" => Some(1),
            "M" => Some(2),
            "A" => Some(3),
            "C" => Some(4),
            _ => None,
        };
        match number {
            Some(number) => {
                let member = note.pitches.len().saturating_sub(1);
                note.set_pitch_fingering(member, number);
            }
            None => losses.add(
                "gp.unsupported-fingering",
                "fingering beyond the thumb and four fingers is not imported",
            ),
        }
    }
    if node.child("LetRing").is_some() && node.property("PalmMuted").is_some() {
        losses.add(
            "gp.let-ring-with-palm-mute",
            "a note both palm-muted and let ring keeps only the palm-mute text",
        );
    }
}

/// Decide hammer-on versus pull-off from the next note in the same voice, and clear the marker.
/// Put a bar fermata on the first voice's note or rest sounding at `offset` quarter notes.
fn place_bar_fermata(measure: &mut Measure, offset: f64) {
    let voice = &mut measure.voices[0];
    let mut onset = 0.0;
    let mut target = None;
    for (index, note) in voice.iter().enumerate() {
        if note.is_grace || note.is_cue {
            continue;
        }
        if onset > offset + 1e-6 {
            break;
        }
        target = Some(index);
        onset += note.beats();
    }
    if let Some(note) = target.and_then(|index| voice.get_mut(index))
        && !note.articulations.contains(&Articulation::Fermata)
    {
        note.articulations.push(Articulation::Fermata);
    }
}

/// Slides into and out of a note (Guitar Pro 5+ slide flags): out downwards is a fall-off, out
/// upwards a doit, in from below a scoop, in from above a plop.
pub(super) fn gp_slide_marks(flags: u32) -> Vec<Articulation> {
    [
        (0x04, Articulation::Falloff),
        (0x08, Articulation::Doit),
        (0x10, Articulation::Scoop),
        (0x20, Articulation::Plop),
    ]
    .into_iter()
    .filter(|(bit, _)| flags & bit != 0)
    .map(|(_, articulation)| articulation)
    .collect()
}

/// A Guitar Pro 7 `<Ottavia>` value.
fn gp_ottava(value: &str) -> Option<acorde_core::OttavaKind> {
    Some(match value.trim() {
        "8va" => acorde_core::OttavaKind::Va8,
        "8vb" => acorde_core::OttavaKind::Vb8,
        "15ma" => acorde_core::OttavaKind::Ma15,
        "15mb" => acorde_core::OttavaKind::Mb15,
        _ => return None,
    })
}

/// Fingerings are recorded per string while a chord is read; a single note keeps only its
/// plain fingering.
pub(super) fn drop_single_pitch_fingerings(score: &mut Score) {
    for note in score
        .parts
        .iter_mut()
        .flat_map(|part| part.staves.iter_mut())
        .flat_map(|staff| staff.measures.iter_mut())
        .flat_map(|measure| measure.voices.iter_mut().flatten())
    {
        if note.pitches.len() <= 1 {
            note.pitch_fingerings.clear();
        }
    }
}

/// An ottava over consecutive beats: its kind and the (measure, note) of its first and last note.
type OttavaRun = (acorde_core::OttavaKind, (usize, usize), (usize, usize));

/// Guitar Pro marks an ottava on every beat it covers; the model spans it from the first note
/// of a run of beats with the same mark to the last.
pub(super) fn resolve_beat_ottavas(score: &mut Score) {
    for staff in score
        .parts
        .iter_mut()
        .flat_map(|part| part.staves.iter_mut())
    {
        for voice_index in 0..4 {
            let mut run: Option<OttavaRun> = None;
            let mut runs = Vec::new();
            for (measure_index, measure) in staff.measures.iter_mut().enumerate() {
                for (note_index, note) in measure.voices[voice_index].iter_mut().enumerate() {
                    let kind = note.ottava_start.take();
                    let here = (measure_index, note_index);
                    match (&mut run, kind) {
                        (Some((current, _, last)), Some(kind)) if *current == kind => {
                            if !note.is_rest {
                                *last = here;
                            }
                        }
                        (_, kind) => {
                            if let Some(done) = run.take() {
                                runs.push(done);
                            }
                            run = kind
                                .filter(|_| !note.is_rest)
                                .map(|kind| (kind, here, here));
                        }
                    }
                }
            }
            runs.extend(run);
            for (kind, (start_measure, start_note), (end_measure, end_note)) in runs {
                staff.measures[start_measure].voices[voice_index][start_note].ottava_start =
                    Some(kind);
                staff.measures[end_measure].voices[voice_index][end_note].ottava_end = true;
            }
        }
    }
}

fn resolve_hammer_pull(score: &mut Score) {
    for part in &mut score.parts {
        for staff in &mut part.staves {
            for voice_index in 0..4 {
                let mut positions: Vec<(usize, usize)> = Vec::new();
                for (measure_index, measure) in staff.measures.iter().enumerate() {
                    for note_index in 0..measure.voices[voice_index].len() {
                        positions.push((measure_index, note_index));
                    }
                }
                for (index, &(measure_index, note_index)) in positions.iter().enumerate() {
                    let marked = staff.measures[measure_index].voices[voice_index][note_index]
                        .technique_text
                        .as_deref()
                        == Some(HOPO_MARK);
                    if !marked {
                        continue;
                    }
                    let next_midi = positions.get(index + 1).and_then(|&(m, n)| {
                        let next = &staff.measures[m].voices[voice_index][n];
                        (!next.is_rest)
                            .then(|| next.pitches.first().map(Pitch::to_midi))
                            .flatten()
                    });
                    let note = &mut staff.measures[measure_index].voices[voice_index][note_index];
                    let own = note.pitches.first().map(Pitch::to_midi);
                    if let (Some(own), Some(next)) = (own, next_midi)
                        && next < own
                    {
                        note.guitar_technique = Some(GuitarTechnique::PullOff);
                    }
                    note.technique_text = None;
                }
            }
        }
    }
}

/// Make every measure hold its time: an anacrusis keeps its short length, an overfull bar keeps
/// its content as an irregular length, and a short voice 1 is completed with rests (Guitar Pro
/// allows incomplete bars).
fn finish_measures(score: &mut Score, pickup: bool) {
    let mut time = score.settings.time_signature.clone();
    let measure_count = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map_or(0, |staff| staff.measures.len());
    let mut times = Vec::with_capacity(measure_count);
    if let Some(staff) = score.parts.first().and_then(|part| part.staves.first()) {
        for measure in &staff.measures {
            if let Some(changed) = measure.time_sig.clone() {
                time = changed;
            }
            times.push(time.clone());
        }
    }
    for (measure_index, time) in times.iter().enumerate() {
        let bar_beats = time.total_beats();
        let content = score
            .parts
            .iter()
            .flat_map(|part| part.staves.iter())
            .filter_map(|staff| staff.measures.get(measure_index))
            .flat_map(|measure| measure.voices.iter())
            .map(|voice| acorde_core::voice_duration_beats(voice, bar_beats))
            .fold(0.0_f64, f64::max);
        let length = if (measure_index == 0 && pickup && content > 0.0 && content < bar_beats)
            || content > bar_beats + 1e-9
        {
            MeasureLength::from_ticks((content * 960.0).round() as u32, 960)
        } else {
            None
        };
        let target = length
            .and_then(|length| length.beats())
            .unwrap_or(bar_beats);
        for part in &mut score.parts {
            for staff in &mut part.staves {
                let Some(measure) = staff.measures.get_mut(measure_index) else {
                    continue;
                };
                measure.actual_length = length;
                // Guitar Pro writes an empty bar as a lone placeholder rest beat (often a quarter)
                // and shows it as a bar rest. A bar holding only rests becomes a measure rest.
                if length.is_none()
                    && measure
                        .voices
                        .iter()
                        .flatten()
                        .all(|note| note.is_rest && !note.is_grace)
                {
                    for voice in &mut measure.voices {
                        voice.clear();
                    }
                    measure.voices[0].push(Note::rest(Duration::Whole));
                    continue;
                }
                let filled = acorde_core::voice_duration_beats(&measure.voices[0], target);
                if filled + 1e-9 < target {
                    pad_with_rests(&mut measure.voices[0], target - filled);
                }
                // Guitar Pro beams automatically by beat; GPIF stores no groups for that default.
                for voice in &mut measure.voices {
                    if voice.iter().all(|note| note.beam == BeamState::None) {
                        let beams = compute_beams(voice, time);
                        for (note, beam) in voice.iter_mut().zip(beams) {
                            note.beam = beam;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const GPIF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<GPIF>
<Score><Title><![CDATA[Riff & Roll]]></Title><Artist>Band</Artist><Music>Composer</Music><Words /></Score>
<MasterTrack><Automations><Automation><Type>Tempo</Type><Linear>false</Linear><Bar>0</Bar><Position>0</Position><Visible>true</Visible><Value>96 2</Value></Automation></Automations></MasterTrack>
<Tracks><Track id="0"><Name>Lead</Name><ShortName>Gt</ShortName>
<Staves><Staff><Properties><Property name="CapoFret"><Fret>2</Fret></Property><Property name="Tuning"><Pitches>38 45 50 55 59 64</Pitches></Property></Properties></Staff></Staves>
<Sounds><Sound><MIDI><Program>29</Program></MIDI></Sound></Sounds><MidiConnection><PrimaryChannel>3</PrimaryChannel></MidiConnection></Track></Tracks>
<MasterBars>
<MasterBar><Key><AccidentalCount>1</AccidentalCount><Mode>Minor</Mode></Key><Time>4/4</Time><Bars>0</Bars><Repeat start="true" end="false" count="0" /><Section><Letter>A</Letter><Text>Intro</Text></Section></MasterBar>
<MasterBar><Key><AccidentalCount>1</AccidentalCount><Mode>Minor</Mode></Key><Time>3/4</Time><Bars>1</Bars><Repeat start="false" end="true" count="2" /></MasterBar>
<MasterBar><Key><AccidentalCount>1</AccidentalCount><Mode>Minor</Mode></Key><Time>3/4</Time><Bars>2</Bars><Directions><Jump>DaSegnoAlFine</Jump></Directions></MasterBar>
</MasterBars>
<Bars><Bar id="0"><Clef>G2</Clef><Voices>0 -1 -1 -1</Voices></Bar><Bar id="1"><Clef>G2</Clef><Voices>1 -1 -1 -1</Voices></Bar><Bar id="2"><Clef>G2</Clef><Voices>2 -1 -1 -1</Voices></Bar></Bars>
<Voices><Voice id="0"><Beats>0 1 2 3</Beats></Voice><Voice id="1"><Beats>4</Beats></Voice><Voice id="2"><Beats>3</Beats></Voice></Voices>
<Beats>
<Beat id="0"><Dynamic>MF</Dynamic><Rhythm ref="0" /><Notes>0 1</Notes><Lyrics><Line>Hey</Line><Line /></Lyrics></Beat>
<Beat id="1"><Dynamic>MF</Dynamic><Rhythm ref="0" /><Notes>2</Notes><Tremolo>1/4</Tremolo><Properties><Property name="PickStroke"><Direction>Up</Direction></Property><Property name="Brush"><Direction>Down</Direction></Property></Properties></Beat>
<Beat id="2"><Dynamic>MF</Dynamic><Rhythm ref="0" /><Notes>3</Notes><Whammy /></Beat>
<Beat id="3"><Dynamic>F</Dynamic><Rhythm ref="1" /></Beat>
<Beat id="4"><Dynamic>F</Dynamic><Rhythm ref="2" /><Notes>4</Notes></Beat>
</Beats>
<Notes>
<Note id="0"><Tie origin="true" destination="false" /><Properties><Property name="ConcertPitch"><Pitch><Step>A</Step><Accidental /><Octave>3</Octave></Pitch></Property><Property name="Fret"><Fret>7</Fret></Property><Property name="Midi"><Number>45</Number></Property><Property name="String"><String>0</String></Property><Property name="PalmMuted"><Enable /></Property></Properties></Note>
<Note id="1"><Properties><Property name="Fret"><Fret>5</Fret></Property><Property name="Midi"><Number>55</Number></Property><Property name="String"><String>2</String></Property></Properties></Note>
<Note id="2"><Properties><Property name="ConcertPitch"><Pitch><Step>F</Step><Accidental>#</Accidental><Octave>4</Octave></Pitch></Property><Property name="Fret"><Fret>7</Fret></Property><Property name="Midi"><Number>66</Number></Property><Property name="String"><String>4</String></Property><Property name="HopoOrigin"><Enable /></Property></Properties><Accent>8</Accent></Note>
<Note id="3"><Properties><Property name="Fret"><Fret>5</Fret></Property><Property name="Midi"><Number>64</Number></Property><Property name="String"><String>4</String></Property><Property name="Bended"><Enable /></Property><Property name="BendOriginValue"><Float>0</Float></Property><Property name="BendOriginOffset"><Float>0</Float></Property><Property name="BendDestinationValue"><Float>100</Float></Property><Property name="BendDestinationOffset"><Float>60</Float></Property></Properties></Note>
<Note id="4"><LeftFingering>M</LeftFingering><Properties><Property name="Fret"><Fret>0</Fret></Property><Property name="Midi"><Number>40</Number></Property><Property name="String"><String>0</String></Property><Property name="Muted"><Enable /></Property></Properties></Note>
</Notes>
<Rhythms><Rhythm id="0"><NoteValue>Quarter</NoteValue></Rhythm><Rhythm id="1"><NoteValue>Eighth</NoteValue><PrimaryTuplet num="3" den="2" /></Rhythm><Rhythm id="2"><NoteValue>Half</NoteValue><AugmentationDot count="1" /></Rhythm></Rhythms>
</GPIF>"#;

    fn archive(gpif: &str) -> Vec<u8> {
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            zip.start_file("VERSION", options).unwrap();
            zip.write_all(b"7.0").unwrap();
            zip.start_file(GPIF_ENTRY, options).unwrap();
            zip.write_all(gpif.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        buffer.into_inner()
    }

    #[test]
    fn gp7_slide_articulations_survive_and_unknown_details_are_diagnosed() {
        let input = GPIF.replace(
            "<Note id=\"3\"><Properties>",
            "<Note id=\"3\"><RightFingering>p</RightFingering><LeftFingering>Z</LeftFingering><Vibrato>Wide</Vibrato><Properties><Property name=\"Slide\"><Flags>127</Flags></Property><Property name=\"Tapped\"><Enable/></Property><Property name=\"LeftHandTapped\"><Enable/></Property>",
        );
        assert_ne!(input, GPIF);
        let report = parse_gp_with_report(&archive(&input)).expect("GP7 imports");
        let note = &report.score.parts[0].staves[0].measures[0].voices[0][2];
        for mark in [
            Articulation::Falloff,
            Articulation::Doit,
            Articulation::Scoop,
            Articulation::Plop,
            Articulation::Tap,
            Articulation::LeftHandTap,
            Articulation::Vibrato,
        ] {
            assert!(note.articulations.contains(&mark), "missing {mark:?}");
        }
        for code in [
            "gp.unsupported-slide-type",
            "gp.unsupported-right-hand-fingering",
            "gp.unsupported-fingering",
        ] {
            assert!(
                report.diagnostics.iter().any(|d| d.code == code),
                "missing {code}: {:?}",
                report.diagnostics
            );
        }
    }

    #[test]
    fn gp7_drum_kit_articulation_uses_declared_midi_key_and_reports_map_loss() {
        let input = GPIF.replace(
            "<ShortName>Gt</ShortName>",
            "<ShortName>Gt</ShortName><InstrumentSet><Type>drumKit</Type><Elements><Element><Articulations><Articulation><OutputMidiNumber>42</OutputMidiNumber></Articulation></Articulations></Element></Elements></InstrumentSet>",
        ).replace("<Note id=\"2\">", "<Note id=\"2\"><InstrumentArticulation>0</InstrumentArticulation>");
        let report = parse_gp_with_report(&archive(&input)).expect("GP7 drum kit imports");
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == "gp.drum-kit" && d.is_loss())
        );
        let staff = &report.score.parts[0].staves[0];
        assert_eq!(staff.presentation.kind, StaffKind::Percussion);
        assert!(staff.tablature.is_none());
        assert!(
            staff
                .measures
                .iter()
                .flat_map(|m| &m.voices)
                .flatten()
                .any(|note| {
                    note.is_unpitched && note.pitches.iter().any(|pitch| pitch.to_midi() == 42)
                })
        );
    }

    #[test]
    fn gp7_adjacent_alternate_endings_keep_numbers_and_boundaries() {
        let input = GPIF
            .replace(
                "<Bars>0</Bars>",
                "<AlternateEndings>1 2</AlternateEndings><Bars>0</Bars>",
            )
            .replace(
                "<Bars>1</Bars>",
                "<AlternateEndings>1 2</AlternateEndings><Bars>1</Bars>",
            )
            .replace(
                "<Bars>2</Bars>",
                "<AlternateEndings>3</AlternateEndings><Bars>2</Bars>",
            );
        let score = parse_gp(&archive(&input)).expect("GP7 alternate endings import");
        let measures = &score.parts[0].staves[0].measures;
        let first = measures[0].volta.as_ref().expect("first ending begins");
        let second = measures[1].volta.as_ref().expect("first ending ends");
        let third = measures[2].volta.as_ref().expect("second ending");
        assert_eq!(
            (first.number, first.kind.as_str(), first.numbers.as_slice()),
            (1, "begin", &[1, 2][..])
        );
        assert_eq!(
            (
                second.number,
                second.kind.as_str(),
                second.numbers.as_slice()
            ),
            (1, "end", &[1, 2][..])
        );
        assert_eq!((third.number, third.kind.as_str()), (3, "begin_end"));
    }

    #[test]
    fn gp7_archive_imports_tracks_tab_and_techniques() {
        let report = parse_gp_with_report(&archive(GPIF)).expect("GP7 archive parses");
        let score = &report.score;
        assert_eq!(score.metadata.title, "Riff & Roll");
        assert_eq!(score.metadata.composer, "Composer");
        assert_eq!(score.settings.tempo_bpm, 96);
        assert_eq!(score.settings.key_signature.fifths, 1);
        assert_eq!(score.settings.key_signature.mode, "minor");
        let part = &score.parts[0];
        assert_eq!(
            (part.name.as_str(), part.midi_program, part.midi_channel),
            ("Lead", 29, 3)
        );
        let staff = &part.staves[0];
        let tab = staff.tablature.as_ref().expect("tuning becomes tablature");
        assert_eq!(tab.tuning_midi, vec![38, 45, 50, 55, 59, 64]);
        assert_eq!(tab.capo, 2);
        let first = &staff.measures[0];
        assert_eq!(first.barline_left, Barline::RepeatStart);
        assert_eq!(first.rehearsal.as_deref(), Some("A Intro"));
        let voice = &first.voices[0];
        // Chord: A2 (string 1 = lowest) + G3.
        assert_eq!(
            voice[0]
                .pitches
                .iter()
                .map(Pitch::to_midi)
                .collect::<Vec<_>>(),
            vec![45, 55]
        );
        assert_eq!(
            voice[0].tab_position,
            Some(TabPosition { string: 1, fret: 7 })
        );
        assert_eq!(voice[0].tab_positions.len(), 2);
        assert!(voice[0].tie_start);
        assert_eq!(voice[0].technique_text.as_deref(), Some("P.M."));
        assert_eq!(voice[0].dynamic, Some(Dynamic::Mf));
        assert_eq!(
            voice[0].lyric.as_ref().map(|l| l.text.as_str()),
            Some("Hey")
        );
        // F#4 spelled from ConcertPitch; hammer toward E4 is a pull-off.
        assert_eq!(voice[1].pitches[0].step, Step::F);
        assert_eq!(voice[1].pitches[0].alter, 1);
        assert_eq!(voice[1].guitar_technique, Some(GuitarTechnique::PullOff));
        assert!(voice[1].articulations.contains(&Articulation::Accent));
        assert!(voice[1].articulations.contains(&Articulation::Tremolo(2)));
        assert!(voice[1].articulations.contains(&Articulation::UpBow));
        assert_eq!(voice[1].arpeggiate, Some(true));
        assert_eq!(voice[1].dynamic, None);
        assert_eq!(voice[2].guitar_technique, Some(GuitarTechnique::Bend));
        assert_eq!(voice[2].guitar_bend_alter_cents, Some(200));
        assert!(voice[3].is_rest);
        assert!(voice[3].tuplet.is_some());
        // The incomplete bar is completed with rests so it validates.
        assert!(
            acorde_core::validate(score).errors.is_empty(),
            "{:?}",
            acorde_core::validate(score).errors
        );
        let second = &staff.measures[1];
        // A bar of only a placeholder rest beat is a measure rest, not a padded quarter rest.
        let third = &staff.measures[2].voices[0];
        assert_eq!(third.len(), 1);
        assert!(third[0].is_plain_whole_rest());
        assert_eq!(
            staff.measures[2].navigation.as_deref(),
            Some("DalSegnoAlFine")
        );
        assert_eq!(second.time_sig.as_ref().map(|t| t.numerator), Some(3));
        assert_eq!(second.barline_right, Barline::RepeatEnd);
        assert_eq!(second.voices[0][0].note_head, NoteHead::X);
        assert_eq!(second.voices[0][0].fingering, Some(2));
        assert_eq!(second.voices[0][0].dot_count, 1);
        assert!(
            report
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "gp.unsupported-whammy")
        );
        // Only the A of the first chord is tied.
        assert_eq!(voice[0].pitch_tie_starts, vec![true, false]);
    }

    #[test]
    fn gp7_beat_ottavas_become_spans_and_bar_fermatas_land_on_notes() {
        let gpif = GPIF
            .replace(
                "<Section><Letter>A</Letter>",
                "<Fermatas><Fermata><Type>Medium</Type><Length>0.5</Length><Offset>1/1</Offset></Fermata></Fermatas><Section><Letter>A</Letter>",
            )
            .replace("<Notes>0 1</Notes>", "<Notes>0 1</Notes><Ottavia>8va</Ottavia>")
            .replace("<Notes>2</Notes>", "<Notes>2</Notes><Ottavia>8va</Ottavia>")
            .replace("<Notes>3</Notes>", "<Notes>3</Notes><Ottavia>8va</Ottavia>")
            .replace("<Notes>4</Notes>", "<Notes>4</Notes><Ottavia>15mb</Ottavia>");
        let report = parse_gp_with_report(&archive(&gpif)).expect("GP7 archive parses");
        let staff = &report.score.parts[0].staves[0];
        let first = &staff.measures[0].voices[0];
        assert_eq!(first[0].ottava_start, Some(acorde_core::OttavaKind::Va8));
        assert!(!first[0].ottava_end);
        assert_eq!(first[1].ottava_start, None);
        assert!(!first[1].ottava_end);
        assert!(first[2].ottava_end);
        let second = &staff.measures[1].voices[0][0];
        assert_eq!(second.ottava_start, Some(acorde_core::OttavaKind::Mb15));
        assert!(second.ottava_end);
        assert!(first[1].articulations.contains(&Articulation::Fermata));
        assert!(!first[0].articulations.contains(&Articulation::Fermata));
        assert!(
            report
                .diagnostics
                .iter()
                .all(|d| d.code != "gp.unsupported-fermata"
                    && d.code != "gp.unsupported-beat-ottava")
        );
    }

    #[test]
    fn alphatab_exported_guitar_techniques_import() {
        // Written by alphaTab 1.9.0's Gp7Exporter from alphatab_guitar_techniques.atex.
        let bytes = include_bytes!("../../../../tests/fixtures/alphatab_guitar_techniques.gp");
        let score = parse_gp_with_report(bytes)
            .expect("GP7 archive parses")
            .score;
        let notes: Vec<&Note> = score.parts[0].staves[0]
            .measures
            .iter()
            .flat_map(|measure| measure.voices[0].iter())
            .collect();
        assert_eq!(notes[0].guitar_technique, Some(GuitarTechnique::Bend));
        assert!(notes[1].articulations.contains(&Articulation::Vibrato));
        assert_eq!(notes[2].guitar_technique, Some(GuitarTechnique::Slide));
        assert_eq!(notes[4].technique_text.as_deref(), Some("P.M."));
        assert_eq!(notes[6].note_head, NoteHead::X);
        assert!(notes[8].articulations.contains(&Articulation::Harmonic));
        assert!(notes[9].articulations.contains(&Articulation::Harmonic));
        assert_eq!(notes[10].technique_text.as_deref(), Some("let ring"));
        assert!(notes[12].articulations.contains(&Articulation::Trill));
        assert_eq!(notes[12].trill_interval_semitones, Some(2));
        assert!(notes[13].is_parenthesized(0));
    }

    #[test]
    fn gp7_tapping_and_vibrato_become_articulations() {
        let gpif = GPIF
            .replace(
                r#"<Property name="HopoOrigin"><Enable /></Property>"#,
                r#"<Property name="HopoOrigin"><Enable /></Property><Property name="Tapped"><Enable /></Property>"#,
            )
            .replace(
                r#"<Note id="3"><Properties>"#,
                r#"<Note id="3"><Vibrato>Slight</Vibrato><Properties><Property name="LeftHandTapped"><Enable /></Property>"#,
            )
            .replace("<Notes>2</Notes>", "<Notes>2</Notes><Wah>Closed</Wah>");
        let report = parse_gp_with_report(&archive(&gpif)).expect("GP7 archive parses");
        let voice = &report.score.parts[0].staves[0].measures[0].voices[0];
        assert!(voice[1].articulations.contains(&Articulation::Tap));
        assert!(voice[2].articulations.contains(&Articulation::Vibrato));
        assert!(voice[2].articulations.contains(&Articulation::LeftHandTap));
        assert!(voice[1].articulations.contains(&Articulation::Stopped));
        assert!(
            report
                .diagnostics
                .iter()
                .all(|d| d.code != "gp.unsupported-tapping" && d.code != "gp.unsupported-vibrato")
        );
    }

    /// A bend that starts after the note's onset still spans the whole note: the curve is held
    /// flat from the onset to the first point and from the last point to the end.
    #[test]
    fn gp7_late_bends_are_extended_to_span_the_note() {
        let gpif = GPIF.replace(
            r#"<Property name="BendOriginOffset"><Float>0</Float></Property>"#,
            r#"<Property name="BendOriginOffset"><Float>20</Float></Property>"#,
        );
        let report = parse_gp_with_report(&archive(&gpif)).expect("GP7 archive parses");
        let bent = report.score.parts[0].staves[0].measures[0].voices[0]
            .iter()
            .find(|note| !note.guitar_bend_curve.is_empty())
            .expect("the bent note");
        let curve: Vec<_> = bent
            .guitar_bend_curve
            .iter()
            .map(|point| (point.position_per_mille, point.alter_cents))
            .collect();
        assert_eq!(curve, [(0, 0), (200, 0), (600, 200), (1000, 200)]);
        assert_eq!(bent.guitar_bend_alter_cents, Some(200));
    }

    /// A key change on a later master bar is written on that bar; a secondary tuplet keeps
    /// only the outer ratio and is reported; a document that is not GPIF is refused.
    #[test]
    fn gp7_key_changes_nested_tuplets_and_foreign_roots() {
        let gpif = GPIF
            .replace(
                "<Key><AccidentalCount>1</AccidentalCount><Mode>Minor</Mode></Key><Time>3/4</Time><Bars>2</Bars>",
                "<Key><AccidentalCount>-2</AccidentalCount><Mode>Major</Mode></Key><Time>3/4</Time><Bars>2</Bars>",
            )
            .replace(
                r#"<PrimaryTuplet num="3" den="2" />"#,
                r#"<PrimaryTuplet num="3" den="2" /><SecondaryTuplet num="5" den="4" />"#,
            );
        let report = parse_gp_with_report(&archive(&gpif)).expect("GP7 archive parses");
        let bars = &report.score.parts[0].staves[0].measures;
        assert!(bars[1].key_sig.is_none());
        let key = bars[2].key_sig.as_ref().expect("bar 3 changes key");
        assert_eq!((key.fifths, key.mode.as_str()), (-2, "major"));
        let tuplet = bars[0].voices[0][3]
            .tuplet
            .as_ref()
            .expect("outer tuplet kept");
        assert_eq!((tuplet.actual_notes, tuplet.normal_notes), (3, 2));
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == "gp.nested-tuplet"),
            "{:?}",
            report.diagnostics
        );
        let error = parse_gpif("<Score/>").unwrap_err();
        assert!(
            error.to_string().contains("expected a GPIF document"),
            "{error}"
        );
    }

    #[test]
    fn gp7_beat_chords_become_chord_symbols() {
        let gpif = GPIF
            .replace(
                r#"<Property name="Tuning">"#,
                r#"<Property name="DiagramCollection"><Items><Item id="0" name="C#m7/E"><Diagram stringCount="6" fretCount="5" baseFret="3"/></Item></Items></Property><Property name="Tuning">"#,
            )
            .replace("<Notes>2</Notes>", "<Notes>2</Notes><Chord>0</Chord>");
        let report = parse_gp_with_report(&archive(&gpif)).expect("GP7 archive parses");
        let chord = report.score.parts[0].staves[0].measures[0].voices[0][1]
            .chord_symbol
            .as_ref()
            .expect("chord symbol");
        assert_eq!(chord.root, "C#");
        assert_eq!(chord.kind, "minor-seventh");
        assert_eq!(chord.bass.as_deref(), Some("E"));
        assert!(
            report
                .diagnostics
                .iter()
                .all(|d| d.code != "gp.unsupported-chord-name")
        );
    }

    #[test]
    fn non_gp7_input_is_rejected_cleanly() {
        assert!(parse_gp(b"not a zip").is_err());
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            zip.start_file("score.gpx", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"BCFZ").unwrap();
            zip.finish().unwrap();
        }
        let error = parse_gp(&buffer.into_inner()).unwrap_err();
        assert!(error.to_string().contains("Guitar Pro 6/7/8"));
        assert!(parse_gpif("<?xml version=\"1.0\"?><!DOCTYPE GPIF><GPIF/>").is_err());
    }

    #[test]
    fn gp7_concert_pitch_spelling_is_kept_only_when_it_matches_the_midi_number() {
        let sharp = r#"<Step>F</Step><Accidental>#</Accidental>"#;
        for (spelling, expected) in [
            ("<Step>G</Step><Accidental>b</Accidental>", (Step::G, -1)),
            ("<Step>E</Step><Accidental>##</Accidental>", (Step::E, 2)),
            ("<Step>E</Step><Accidental>x</Accidental>", (Step::E, 2)),
            ("<Step>A</Step><Accidental>bb</Accidental>", (Step::F, 1)),
            ("<Step>C</Step><Accidental>#</Accidental>", (Step::F, 1)),
            ("<Step>F</Step><Accidental>?</Accidental>", (Step::F, 1)),
        ] {
            let gpif = GPIF.replacen(sharp, spelling, 1);
            assert_ne!(gpif, GPIF);
            let score = parse_gp(&archive(&gpif)).expect("GP7 imports");
            let pitch = &score.parts[0].staves[0].measures[0].voices[0][1].pitches[0];
            assert_eq!(pitch.to_midi(), 66, "{spelling}");
            assert_eq!((pitch.step.clone(), pitch.alter), expected, "{spelling}");
        }
    }

    #[test]
    fn gp7_simile_on_beat_grace_and_artificial_harmonics_are_reported() {
        let gpif = GPIF
            .replacen(
                r#"<Bar id="1"><Clef>G2</Clef>"#,
                r#"<Bar id="1"><Clef>G2</Clef><SimileMark>Simple</SimileMark>"#,
                1,
            )
            .replacen(
                "<Notes>2</Notes>",
                "<Notes>2</Notes><GraceNotes>OnBeat</GraceNotes>",
                1,
            )
            .replacen(
                r#"<Property name="Bended"><Enable /></Property>"#,
                r#"<Property name="Harmonic"><Enable /></Property><Property name="HarmonicType"><HType>Artificial</HType></Property>"#,
                1,
            );
        let report = parse_gp_with_report(&archive(&gpif)).expect("GP7 archive parses");
        let voice = &report.score.parts[0].staves[0].measures[0].voices[0];
        assert!(voice[1].is_grace);
        assert!(voice[2].articulations.contains(&Articulation::Harmonic));
        let codes: Vec<_> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
        for code in [
            "gp.unsupported-simile",
            "gp.on-beat-grace",
            "gp.harmonic-type",
        ] {
            assert!(codes.contains(&code), "{code} in {codes:?}");
        }
    }

    #[test]
    fn gp7_free_text_and_second_lyric_line_read_with_their_xml_text() {
        let input = GPIF.replacen(
            "<Lyrics><Line>Hey</Line><Line /></Lyrics></Beat>",
            "<Lyrics><Line>Hey</Line><Line>Ho</Line></Lyrics>\
             <FreeText>Rit. &amp; <![CDATA[<fade>]]></FreeText></Beat>",
            1,
        );
        assert_ne!(input, GPIF);
        let score = parse_gp(&archive(&input)).expect("GP7 imports");
        let measure = &score.parts[0].staves[0].measures[0];
        assert_eq!(measure.texts.len(), 1);
        assert_eq!(measure.texts[0].text, "Rit. & <fade>");
        assert_eq!(measure.texts[0].placement.as_deref(), Some("above"));
        let note = &measure.voices[0][0];
        assert_eq!(
            note.lyric.as_ref().map(|lyric| lyric.text.as_str()),
            Some("Hey")
        );
        assert_eq!(note.additional_lyrics.len(), 1);
        assert_eq!(note.additional_lyrics[0].verse, 2);
        assert_eq!(note.additional_lyrics[0].lyric.text, "Ho");
    }

    #[test]
    fn gp7_clef_dynamic_duration_and_jump_names_map_to_the_model() {
        let first_bar = "<Bar id=\"0\"><Clef>G2</Clef>";
        for (clef, ottava, expected) in [
            ("G2", None, Clef::Treble),
            ("G2", Some("8vb"), Clef::Treble8vb),
            ("G2", Some("8va"), Clef::Treble8va),
            ("F4", None, Clef::Bass),
            ("F4", Some("8vb"), Clef::Bass8vb),
            ("C3", None, Clef::Alto),
            ("C4", None, Clef::Tenor),
            ("Neutral", None, Clef::Percussion),
        ] {
            let ottava = ottava.map_or(String::new(), |o| format!("<Ottavia>{o}</Ottavia>"));
            let input = GPIF.replace(
                first_bar,
                &format!("<Bar id=\"0\"><Clef>{clef}</Clef>{ottava}"),
            );
            let score = parse_gp(&archive(&input)).expect("GP7 imports");
            assert_eq!(score.parts[0].staves[0].clef, expected, "{clef} {ottava}");
        }
        for (name, dynamic) in [
            ("PPP", Dynamic::Ppp),
            ("PP", Dynamic::Pp),
            ("P", Dynamic::P),
            ("MP", Dynamic::Mp),
            ("FF", Dynamic::Ff),
            ("FFF", Dynamic::Fff),
        ] {
            let input = GPIF.replacen(
                "<Dynamic>MF</Dynamic>",
                &format!("<Dynamic>{name}</Dynamic>"),
                1,
            );
            let score = parse_gp(&archive(&input)).expect("GP7 imports");
            assert_eq!(
                score.parts[0].staves[0].measures[0].voices[0][0].dynamic,
                Some(dynamic),
                "{name}"
            );
        }
        for (name, duration) in [
            ("Whole", Duration::Whole),
            ("16th", Duration::Sixteenth),
            ("32nd", Duration::ThirtySecond),
            ("64th", Duration::SixtyFourth),
            ("128th", Duration::HundredTwentyEighth),
        ] {
            let input = GPIF.replace(
                "<Rhythm id=\"0\"><NoteValue>Quarter</NoteValue>",
                &format!("<Rhythm id=\"0\"><NoteValue>{name}</NoteValue>"),
            );
            let score = parse_gp(&archive(&input)).expect("GP7 imports");
            assert_eq!(
                score.parts[0].staves[0].measures[0].voices[0][0].duration, duration,
                "{name}"
            );
        }
        let input = GPIF.replace(
            "<Rhythm id=\"0\"><NoteValue>Quarter</NoteValue>",
            "<Rhythm id=\"0\"><NoteValue>256th</NoteValue>",
        );
        let report = parse_gp_with_report(&archive(&input)).unwrap();
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == "gp.unsupported-duration")
        );
        for (jump, navigation) in [
            ("Coda", "Coda"),
            ("Segno", "Segno"),
            ("Fine", "Fine"),
            ("DaCapo", "DaCapo"),
            ("DaCapoAlCoda", "DaCapoAlCoda"),
            ("DaCapoAlFine", "DaCapoAlFine"),
            ("DalSegno", "DalSegno"),
            ("DaSegnoAlCoda", "DalSegnoAlCoda"),
            ("DaCoda", "ToCoda"),
        ] {
            let input = GPIF.replace(
                "<Jump>DaSegnoAlFine</Jump>",
                &format!("<Jump>{jump}</Jump>"),
            );
            let score = parse_gp(&archive(&input)).expect("GP7 imports");
            assert_eq!(
                score.parts[0].staves[0].measures[2].navigation.as_deref(),
                Some(navigation),
                "{jump}"
            );
        }
    }
}

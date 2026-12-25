//! Reading the score, tracks and master bars of a GPIF document.

use super::*;

/// Title, composer and the other `<Score>` texts.
pub(super) fn read_metadata(root: &Node, score: &mut Score) {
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
}

/// Tracks become parts and GPIF staves become staves (flattened in master-bar order).
/// Returns each staff's part index and settings.
pub(super) fn read_tracks(
    tracks: &[&Node],
    score: &mut Score,
    losses: &mut Losses,
) -> Vec<(usize, StaffInfo)> {
    let mut staff_infos: Vec<(usize, StaffInfo)> = Vec::new();
    for track in tracks {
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
    staff_infos
}

/// The MIDI key of every articulation of each track, for drum kits.
pub(super) fn drum_keys(tracks: &[&Node]) -> Vec<Vec<u8>> {
    tracks
        .iter()
        .map(|track| {
            track
                .path("InstrumentSet/Elements")
                .map(|elements| {
                    elements
                        .children_named("Element")
                        .flat_map(|element| {
                            element
                                .child("Articulations")
                                .into_iter()
                                .flat_map(|articulations| {
                                    articulations.children_named("Articulation")
                                })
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
        .collect()
}

/// Tempo automations as bar index to quarter-note BPM.
pub(super) fn tempo_automations(root: &Node) -> BTreeMap<usize, u16> {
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
    tempos
}

/// The volta over a bar, from its alternate endings and its neighbours'.
pub(super) fn volta_bracket(
    ending: Option<&str>,
    previous_ending: Option<&str>,
    next_ending: Option<&str>,
) -> Option<VoltaBracket> {
    ending.and_then(|ending| {
        let numbers: Vec<u8> = ids(ending)
            .into_iter()
            .filter_map(|number| u8::try_from(number).ok())
            .collect();
        let number = *numbers.first()?;
        let starts = previous_ending != Some(ending);
        let ends = next_ending != Some(ending);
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
    })
}

/// The rehearsal label from the bar's section letter and text.
pub(super) fn section_label(master_bar: &Node) -> Option<String> {
    master_bar.child("Section").and_then(|section| {
        let letter = section.text_at("Letter").unwrap_or("");
        let text = section.text_at("Text").unwrap_or("");
        let label = match (letter.is_empty(), text.is_empty()) {
            (false, false) => format!("{letter} {text}"),
            (false, true) => letter.to_string(),
            (true, false) => text.to_string(),
            (true, true) => return None,
        };
        Some(label)
    })
}

/// Bar fermatas sit at an offset in quarter notes; they land on the note sounding there.
pub(super) fn fermata_offsets(master_bar: &Node) -> Vec<f64> {
    master_bar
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
                            (denominator > 0.0).then_some(numerator / denominator)
                        })
                        .unwrap_or(0.0)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The bar's navigation mark from its directions.
pub(super) fn navigation_mark(master_bar: &Node, losses: &mut Losses) -> Option<String> {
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
    navigation
}

/// One `<Bar>`: its clef and the beats of its voices.
#[allow(clippy::too_many_arguments)]
pub(super) fn read_bar(
    bar: &Node,
    measure: &mut Measure,
    staff_clef: &mut Clef,
    current_clef: &mut Option<Clef>,
    voices: &HashMap<String, &Node>,
    beats: &HashMap<String, &Node>,
    context: &BeatContext<'_>,
    last_dynamic: &mut String,
    losses: &mut Losses,
) {
    // A bar's `<Ottavia>` next to its clef is the clef's octave mark (a guitar's
    // treble clef with an 8 below).
    if let Some(clef) = bar
        .text_at("Clef")
        .and_then(gp_clef)
        .map(|clef| gp_clef_ottava(clef, bar.text_at("Ottavia")))
    {
        if current_clef.is_none() {
            *staff_clef = clef.clone();
        } else if current_clef.as_ref() != Some(&clef) {
            measure.clef = Some(clef.clone());
        }
        *current_clef = Some(clef);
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
            if let Some(note) = convert_beat(beat, context, last_dynamic, measure, losses) {
                measure.voices[voice_index].push(note);
            }
        }
    }
}

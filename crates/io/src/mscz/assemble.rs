use super::*;

// ── Assembly ──────────────────────────────────────────────────────────────────

/// A volta still open at the end of a staff runs to its last bar: MuseScore has no bar after
/// the final one to hold the closing `<prev>` marker.
pub(super) fn close_final_volta(measures: &mut [Measure]) {
    let mut open: Option<(usize, u8)> = None;
    for (index, measure) in measures.iter().enumerate() {
        if let Some(volta) = &measure.volta {
            open = (volta.kind == "begin").then_some((index, volta.number));
        }
    }
    let Some((start, number)) = open else {
        return;
    };
    let last = measures.len() - 1;
    if last > start {
        measures[last].volta = Some(VoltaBracket {
            number,
            kind: "end".to_string(),
            numbers: Vec::new(),
        });
    }
}

pub(super) fn assemble_score(
    mut score: Score,
    metadata: acorde_core::ScoreMetadata,
    score_texts: Vec<StyledText>,
    parts_meta: Vec<PartMeta>,
    mut staff_measures: HashMap<usize, Vec<Measure>>,
    mut staff_clefs: HashMap<usize, Clef>,
    staff_data: StaffAssemblyData,
) -> Result<(Score, Vec<Vec<usize>>), Error> {
    let mut staff_ids = Vec::new();
    // Replace the default Score parts with the parsed content.
    score.parts.clear();
    score.metadata = metadata;
    score.texts = score_texts;
    let StaffAssemblyData {
        tablature: staff_tablature,
        presentation_lines: staff_presentation_lines,
        transpose: staff_transpose,
        order: score_staff_order,
    } = staff_data;

    let build_staves = |ids: &[usize],
                        staff_measures: &mut HashMap<usize, Vec<Measure>>,
                        staff_clefs: &HashMap<usize, Clef>,
                        staff_tablature: &HashMap<usize, TablatureConfig>,
                        staff_presentation_lines: &HashMap<usize, u8>|
     -> Vec<Staff> {
        ids.iter()
            .map(|&sid| {
                let clef = staff_clefs.get(&sid).cloned().unwrap_or(Clef::Treble);
                let mut s = Staff::new(clef);
                s.tablature = staff_tablature.get(&sid).cloned();
                if let Some(&lines) = staff_presentation_lines.get(&sid) {
                    s.presentation.lines = lines;
                }
                if s.tablature.is_some() {
                    s.presentation.kind = StaffKind::Tablature;
                }
                s.measures = staff_measures.remove(&sid).unwrap_or_default();
                // Cross-staff targets were read as score-wide staff ids.
                for note in s
                    .measures
                    .iter_mut()
                    .flat_map(|measure| measure.voices.iter_mut().flatten())
                {
                    if let Some(cross) = note.cross_staff.take() {
                        note.cross_staff = ids.iter().position(|&id| id == cross.target_staff).map(
                            |target_staff| acorde_core::CrossStaff {
                                target_staff,
                                target_voice: None,
                            },
                        );
                    }
                }
                s
            })
            .collect()
    };

    if parts_meta.is_empty() {
        let mut all_ids: Vec<usize> = staff_measures.keys().copied().collect();
        all_ids.sort();
        let mut part = Part::new("Part 1", "P1");
        part.staves = build_staves(
            &all_ids,
            &mut staff_measures,
            &staff_clefs,
            &staff_tablature,
            &staff_presentation_lines,
        );
        score.parts.push(part);
        staff_ids.push(all_ids);
    } else {
        let explicit_ids: HashSet<usize> = parts_meta
            .iter()
            .flat_map(|meta| meta.staff_ids.iter().flatten().copied())
            .collect();
        let mut assigned_ids = HashSet::new();
        let mut ordered_ids = score_staff_order;
        let mut extra_ids: Vec<usize> = staff_measures
            .keys()
            .copied()
            .filter(|id| !ordered_ids.contains(id))
            .collect();
        extra_ids.sort_unstable();
        ordered_ids.extend(extra_ids);
        for meta in parts_meta {
            let mut part = Part::new(
                &meta.name,
                if meta.short_name.is_empty() {
                    &meta.name
                } else {
                    &meta.short_name
                },
            );
            part.midi_program = meta.midi_program;
            part.midi_channel = meta.midi_channel;
            part.named_channels = meta.named_channels;
            part.percussion_instruments = meta.percussion_instruments;
            let mut ids = Vec::new();
            for slot in 0..meta.staff_count.max(1) {
                let id = meta.staff_ids.get(slot).copied().flatten().or_else(|| {
                    ordered_ids
                        .iter()
                        .copied()
                        .find(|id| !explicit_ids.contains(id) && !assigned_ids.contains(id))
                });
                if let Some(id) = id {
                    assigned_ids.insert(id);
                    if let Some(clef) = meta.default_clefs.get(slot).and_then(Option::as_ref) {
                        staff_clefs.entry(id).or_insert_with(|| clef.clone());
                    }
                    ids.push(id);
                }
            }
            part.staves = build_staves(
                &ids,
                &mut staff_measures,
                &staff_clefs,
                &staff_tablature,
                &staff_presentation_lines,
            );
            for (staff, id) in part.staves.iter_mut().zip(&ids) {
                staff.transpose_semitones = staff_transpose.get(id).copied().unwrap_or(0);
            }
            let mut group_start = 0usize;
            for spec in meta.staff_group_specs {
                if spec.span >= 2 && group_start.saturating_add(spec.span) <= part.staves.len() {
                    part.staff_groups.push(StaffGroup {
                        first_staff: group_start,
                        last_staff: group_start + spec.span - 1,
                        symbol: spec.symbol,
                        barlines_connect: spec.barlines_connect,
                    });
                    group_start += spec.span;
                }
            }
            score.parts.push(part);
            staff_ids.push(ids);
        }
    }

    // Propagate first tempo/time/key to score settings
    if let Some(first_staff) = score.parts.first().and_then(|p| p.staves.first()) {
        let measures = &first_staff.measures;
        if let Some(bpm) = measures.iter().find_map(|m| m.tempo) {
            score.settings.tempo_bpm = bpm;
        }
        if let Some(ts) = measures.iter().find_map(|m| m.time_sig.clone()) {
            score.settings.time_signature = ts;
        }
        if let Some(ks) = measures.first().and_then(|m| m.key_sig.clone()) {
            score.settings.key_signature = ks;
        }
    }

    // MSCX percussion pitches are MIDI kit keys; display positions come from Drum.
    for part in &mut score.parts {
        if part.percussion_instruments.is_empty() {
            continue;
        }
        for staff in &mut part.staves {
            // Drum lines count down from the top line; MusicXML display steps keep the
            // bottom line at E4, so a one-line staff puts line 0 there.
            let below_top = 2 * (i16::from(staff.presentation.lines.clamp(1, 5)) - 5);
            for note in staff
                .measures
                .iter_mut()
                .flat_map(|m| &mut m.voices)
                .flatten()
            {
                if note.is_rest || note.pitches.len() != 1 {
                    continue;
                }
                let midi = note.pitches[0].to_midi();
                if let Some(d) = part
                    .percussion_instruments
                    .iter()
                    .find(|d| d.midi_unpitched.map(i16::from) == Some(midi))
                {
                    note.is_unpitched = true;
                    note.instrument_id = Some(d.id.clone());
                    if let Some(position) = d.staff_position {
                        let diatonic = 34 + i16::from(position) + below_top;
                        let steps = [
                            Step::C,
                            Step::D,
                            Step::E,
                            Step::F,
                            Step::G,
                            Step::A,
                            Step::B,
                        ];
                        note.pitches[0] = Pitch::new(
                            steps[diatonic.rem_euclid(7) as usize].clone(),
                            diatonic.div_euclid(7) as i8,
                        );
                    }
                    if let Some(head) = &d.notehead {
                        note.note_head = head.clone();
                    }
                }
            }
        }
    }
    convert_ottava_pitches(&mut score, true)?;
    Ok((score, staff_ids))
}

/// Dashed text lines without hooks become dashes.
pub(super) fn resolve_text_lines(score: &mut Score, ids: &[Vec<usize>], lines: Vec<MscxTextLine>) {
    use acorde_core::{NotationSpanner, NotationSpannerKind, NoteAddr};
    for (number, line) in lines.into_iter().enumerate() {
        // Lines with hooks are brackets, which have no spanner kind here.
        if !line.dashed || line.hooked {
            continue;
        }
        let Some((part, staff)) = ids.iter().enumerate().find_map(|(part, staves)| {
            staves
                .iter()
                .position(|id| *id == line.staff_id)
                .map(|staff| (part, staff))
        }) else {
            continue;
        };
        let address = |(measure, note): (usize, usize)| {
            score
                .parts
                .get(part)
                .and_then(|value| value.staves.get(staff))
                .and_then(|value| value.measures.get(measure))
                .and_then(|value| value.voices.get(line.voice))
                .filter(|voice| note < voice.len())
                .map(|_| NoteAddr {
                    part,
                    staff,
                    measure,
                    voice: line.voice,
                    note,
                })
        };
        let (Some(start), Some(end)) = (address(line.start), line.end.and_then(address)) else {
            continue;
        };
        let value = NotationSpanner::new(
            format!("mscx-line-{number}"),
            NotationSpannerKind::Dashes,
            start,
            end,
        );
        score.spanners.push(value);
    }
}

pub(super) fn resolve_cross_voice_slurs(
    score: &mut Score,
    ids: &[Vec<usize>],
    slurs: Vec<CrossVoiceSlur>,
) {
    use acorde_core::{NotationSpanner, NotationSpannerKind, NoteAddr};
    if slurs.is_empty() {
        return;
    }
    type VoiceKey = (usize, usize, usize, usize);
    type SlurEnd = (f64, usize, bool);
    let mut onsets: HashMap<VoiceKey, Vec<f64>> = HashMap::new();
    let mut endings: HashMap<VoiceKey, Vec<SlurEnd>> = HashMap::new();
    for (part, p) in score.parts.iter().enumerate() {
        for (staff, st) in p.staves.iter().enumerate() {
            for (measure, bar) in st.measures.iter().enumerate() {
                for (voice, notes) in bar.voices.iter().enumerate() {
                    if notes.is_empty() {
                        continue;
                    }
                    let key = (part, staff, measure, voice);
                    let mut time = 0.0_f64;
                    let mut times = Vec::with_capacity(notes.len());
                    let mut ends = Vec::new();
                    for (index, note) in notes.iter().enumerate() {
                        times.push(time);
                        if note.slur_end && time.is_finite() {
                            ends.push((time, index, note.is_grace || note.is_cue));
                        }
                        time += note.beats();
                    }
                    ends.sort_by(|a, b| a.0.total_cmp(&b.0));
                    onsets.insert(key, times);
                    endings.insert(key, ends);
                }
            }
        }
    }
    let staff_ids: HashMap<usize, (usize, usize)> = ids
        .iter()
        .enumerate()
        .flat_map(|(part, staves)| {
            staves
                .iter()
                .enumerate()
                .map(move |(staff, id)| (*id, (part, staff)))
        })
        .collect();
    for raw in slurs {
        let Some(&(part, staff)) = staff_ids.get(&raw.staff_id) else {
            continue;
        };
        let Some(target_staff) = staff.checked_add_signed(raw.location.staff_delta as isize) else {
            continue;
        };
        let Some(target_voice) = raw
            .voice
            .checked_add_signed(raw.location.voice_delta as isize)
            .filter(|v| *v < 4)
        else {
            continue;
        };
        let Some(target_measure) = raw
            .measure
            .checked_add_signed(raw.location.measure_delta as isize)
        else {
            continue;
        };
        let source_key = (part, staff, raw.measure, raw.voice);
        let Some(source_voice) = score
            .parts
            .get(part)
            .and_then(|p| p.staves.get(staff))
            .and_then(|s| s.measures.get(raw.measure))
            .and_then(|m| m.voices.get(raw.voice))
        else {
            continue;
        };
        let Some(source_note) = source_voice.get(raw.note) else {
            continue;
        };
        if source_note.is_grace || source_note.is_cue {
            continue;
        }
        let Some(&start_time) = onsets
            .get(&source_key)
            .and_then(|times| times.get(raw.note))
        else {
            continue;
        };
        let target_time = start_time + raw.location.beat_delta;
        if !target_time.is_finite() {
            continue;
        }
        let Some(ends) = endings.get(&(part, target_staff, target_measure, target_voice)) else {
            continue;
        };
        let first = ends.partition_point(|(time, _, _)| *time < target_time - 1e-7);
        let Some(&(time, note, grace)) = ends.get(first) else {
            continue;
        };
        if grace
            || (time - target_time).abs() >= 1e-7
            || ends
                .get(first + 1)
                .is_some_and(|(time, _, _)| (*time - target_time).abs() < 1e-7)
        {
            continue;
        }
        let start = NoteAddr {
            part,
            staff,
            measure: raw.measure,
            voice: raw.voice,
            note: raw.note,
        };
        let end = NoteAddr {
            part,
            staff: target_staff,
            measure: target_measure,
            voice: target_voice,
            note,
        };
        score.spanners.push({
            let mut value = NotationSpanner::new(format!("mscx-slur-{part}-{staff}-{}-{}-{}-{target_staff}-{target_measure}-{target_voice}-{note}", raw.measure, raw.voice, raw.note), NotationSpannerKind::Slur, start, end);
            value.placement = raw.location.placement;
            value
        });
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// Convert between MuseScore's written pitch and canonical sounding pitch.
pub(super) fn convert_ottava_pitches(score: &mut Score, to_sounding: bool) -> Result<(), Error> {
    for staff in score.parts.iter_mut().flat_map(|part| &mut part.staves) {
        let shifts = acorde_core::staff_ottava_octave_shifts(staff, &score.settings.time_signature);
        for ((measure, voice, index), active) in shifts {
            let note = &mut staff.measures[measure].voices[voice][index];
            let shift = if to_sounding { active } else { -active };
            if !note.is_unpitched {
                for pitch in &mut note.pitches {
                    pitch.octave = pitch
                        .octave
                        .checked_add(shift)
                        .ok_or_else(|| Error::Xml("MSCX ottava pitch overflows octave".into()))?;
                    if !(0..=127).contains(&pitch.to_midi()) {
                        return Err(Error::Xml("MSCX ottava pitch is outside MIDI range".into()));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Convert a MuseScore TPC value + MIDI number to a acorde Pitch.
///
/// TPC circle-of-fifths encoding:
/// - 6=Fb … 12=Bb (flats), 13=F … 19=B (naturals), 20=F# … 26=B# (sharps)
pub(super) fn tpc_midi_to_pitch(tpc: i32, midi: i32) -> Pitch {
    const STEPS: [Step; 7] = [
        Step::F,
        Step::C,
        Step::G,
        Step::D,
        Step::A,
        Step::E,
        Step::B,
    ];
    // MuseScore spells from -1 (F double flat) to 33 (B double sharp); percussion
    // notes can carry other values, which would move the note off its MIDI key.
    let tpc = if (-1..=33).contains(&tpc) {
        tpc
    } else {
        [14, 21, 16, 11, 18, 13, 20, 15, 22, 17, 12, 19][midi.rem_euclid(12) as usize]
    };
    let step_idx = (tpc - 13).rem_euclid(7) as usize;
    let step = STEPS[step_idx.min(6)].clone();
    let alter = (tpc - 13).div_euclid(7) as i8;
    let raw_oct = (midi / 12 - 1) as i8;
    for &oct in &[raw_oct, raw_oct - 1, raw_oct + 1] {
        let p = Pitch::with_alter(step.clone(), oct, alter);
        if p.to_midi() as i32 == midi {
            return p;
        }
    }
    Pitch::with_alter(step, raw_oct, alter)
}

/// Convert MuseScore's harmony root TPC and name subset to the canonical chord symbol.
///
/// MuseScore stores roots on the same circle-of-fifths TPC axis as notes.  The
/// canonical model intentionally keeps the kind vocabulary format-neutral; names
/// outside the known MusicXML-like subset are retained verbatim and remain eligible
/// for a source-located diagnostic in the report layer.
pub(super) fn mscx_chord_symbol(
    root_tpc: i32,
    name: &str,
    bass_tpc: Option<i32>,
    placement: Option<String>,
    harmony_function: Option<String>,
) -> ChordSymbol {
    const STEPS: [&str; 7] = ["F", "C", "G", "D", "A", "E", "B"];
    let step_index = (root_tpc - 13).rem_euclid(7) as usize;
    let alteration = (root_tpc - 13).div_euclid(7);
    let mut root = STEPS[step_index].to_string();
    if alteration > 0 {
        root.push_str(&"#".repeat(alteration as usize));
    } else if alteration < 0 {
        root.push_str(&"b".repeat((-alteration) as usize));
    }
    let trimmed_name = name.trim();
    let (kind_name, degrees) = mscx_harmony_kind_and_degrees(trimmed_name);
    let kind = match kind_name.as_str() {
        "" => "major",
        "m" => "minor",
        "7" => "dominant",
        "maj7" => "major-seventh",
        "maj" => "major",
        "min7" => "minor-seventh",
        "min" => "minor",
        "m7" => "minor-seventh",
        "dim" => "diminished",
        "dim7" => "diminished-seventh",
        "aug" => "augmented",
        "sus2" => "suspended-second",
        "sus4" => "suspended-fourth",
        "m7b5" => "half-diminished",
        "add9" => "major-add9",
        "madd9" => "minor-add9",
        "6" => "major-sixth",
        "m6" => "minor-sixth",
        other => other,
    };
    {
        let mut value = ChordSymbol::default();
        value.root = root;
        value.kind = kind.to_string();
        value.bass = bass_tpc.map(mscx_tpc_to_note_name);
        value.placement = placement;
        value.harmony_function = harmony_function;
        value.degrees = degrees;
        value
    }
}

/// Split the compact extension suffixes that MuseScore stores in Harmony/name.
///
/// The parser intentionally recognizes only unambiguous MusicXML-compatible
/// tokens. Unknown suffixes remain in the kind string instead of being guessed.
pub(super) fn mscx_harmony_kind_and_degrees(name: &str) -> (String, Vec<ChordDegree>) {
    // MuseScore's own shorthand for some qualities.
    let written = match name {
        "o" => "dim",
        "o7" => "dim7",
        "0" | "07" | "ø" | "ø7" => "m7b5",
        "+" => "aug",
        "^" | "^7" | "t" | "t7" => "maj7",
        "-" => "m",
        "-7" => "m7",
        other => other,
    };
    crate::chord_label::parse_chord_label(&format!("C{written}"))
        .map(|symbol| (symbol.kind, symbol.degrees))
        .unwrap_or_else(|| (name.to_string(), Vec::new()))
}

pub(super) fn mscx_tpc_to_note_name(tpc: i32) -> String {
    const STEPS: [&str; 7] = ["F", "C", "G", "D", "A", "E", "B"];
    let step_index = (tpc - 13).rem_euclid(7) as usize;
    let alteration = (tpc - 13).div_euclid(7);
    let mut note = STEPS[step_index].to_string();
    if alteration > 0 {
        note.push_str(&"#".repeat(alteration as usize));
    } else if alteration < 0 {
        note.push_str(&"b".repeat((-alteration) as usize));
    }
    note
}

pub(super) fn mscx_figured_bass_modifier(value: &str) -> Option<String> {
    match value.parse::<u8>().ok()? {
        0 => None,
        1 => Some("double-flat".to_string()),
        2 => Some("flat".to_string()),
        3 => Some("natural".to_string()),
        4 => Some("sharp".to_string()),
        5 => Some("double-sharp".to_string()),
        6 => Some("cross".to_string()),
        7 => Some("backslash".to_string()),
        8 => Some("slash".to_string()),
        _ => None,
    }
}

pub(super) fn mscx_figured_bass_display_modifier(value: Option<&str>) -> &str {
    match value {
        Some("double-flat") => "bb",
        Some("flat") => "b",
        Some("natural") => "♮",
        Some("sharp") => "#",
        Some("double-sharp") => "##",
        Some("cross") => "x",
        Some("backslash") => "\\",
        Some("slash") => "/",
        _ => "",
    }
}

pub(super) fn mscz_duration_type(s: &str) -> Duration {
    match s {
        "whole" => Duration::Whole,
        "half" => Duration::Half,
        "quarter" => Duration::Quarter,
        "eighth" => Duration::Eighth,
        "16th" => Duration::Sixteenth,
        "32nd" => Duration::ThirtySecond,
        "64th" => Duration::SixtyFourth,
        "128th" | "256th" | "512th" | "1024th" => Duration::HundredTwentyEighth,
        "longa" => Duration::Longa,
        "breve" => Duration::Breve,
        "long" => Duration::Longa,
        "measure" => Duration::Whole,
        _ => Duration::Quarter,
    }
}

pub(super) fn mscz_clef_type(s: &str) -> Clef {
    match s {
        "G8vb" | "G8vbo" | "G8vbp" => Clef::Treble8vb,
        "G8va" => Clef::Treble8va,
        "F8vb" => Clef::Bass8vb,
        "F8va" => Clef::Bass8va,
        "G" | "G15ma" | "G15mb" | "G1" => Clef::Treble,
        "F" | "F15mb" | "F15ma" | "F_C" => Clef::Bass,
        "C1" => Clef::Soprano,
        "C2" => Clef::MezzoSoprano,
        "C5" | "F_B" => Clef::Baritone,
        "C4" | "C4_8vb" => Clef::Tenor,
        "C" | "C3" => Clef::Alto,
        "TAB" | "TAB4" => Clef::Treble, // best approximation
        "PERC" | "PERC2" => Clef::Percussion,
        _ => Clef::Treble,
    }
}

pub(super) fn parse_dynamic_str(s: &str) -> Option<Dynamic> {
    Dynamic::from_musicxml_str(s)
}

/// Convert MuseScore's tremolo subtype to the canonical number of beams.
/// `r`/`c` identify one-note/two-note tremolos; the current model stores the
/// speed but not that pairing distinction, so both prefixes intentionally map
/// to the same level.
pub(super) fn mscx_tremolo_level(subtype: &str) -> u8 {
    let normalized = subtype.trim().to_ascii_lowercase();
    if normalized == "buzzroll" {
        return 0;
    }
    normalized
        .strip_prefix('r')
        .or_else(|| normalized.strip_prefix('c'))
        .and_then(|value| value.strip_prefix('8'))
        .map(|_| 1)
        .or_else(|| {
            normalized
                .strip_prefix('r')
                .or_else(|| normalized.strip_prefix('c'))
                .and_then(|value| value.strip_prefix("16"))
                .map(|_| 2)
        })
        .or_else(|| {
            normalized
                .strip_prefix('r')
                .or_else(|| normalized.strip_prefix('c'))
                .and_then(|value| value.strip_prefix("32"))
                .map(|_| 3)
        })
        .or_else(|| {
            normalized
                .strip_prefix('r')
                .or_else(|| normalized.strip_prefix('c'))
                .and_then(|value| value.strip_prefix("64"))
                .map(|_| 4)
        })
        .unwrap_or(1)
}

pub(super) fn mscx_articulation(subtype: &str) -> Option<Articulation> {
    let normalized = subtype
        .trim()
        .strip_prefix("artic")
        .unwrap_or(subtype.trim())
        .trim_end_matches("Above")
        .trim_end_matches("Below");
    match normalized {
        "Staccato" => Some(Articulation::Staccato),
        "Staccatissimo" => Some(Articulation::Staccatissimo),
        "Accent" => Some(Articulation::Accent),
        "Tenuto" => Some(Articulation::Tenuto),
        "Marcato" => Some(Articulation::Marcato),
        // MuseScore symbol names for string and brass technique articulations.
        "stringsUpBow" => Some(Articulation::UpBow),
        "stringsDownBow" => Some(Articulation::DownBow),
        "stringsHarmonic" => Some(Articulation::Harmonic),
        "brassMuteOpen" => Some(Articulation::OpenString),
        "brassMuteClosed" => Some(Articulation::Stopped),
        "pluckedSnapPizzicato" => Some(Articulation::SnapPizzicato),
        // MuseScore ornaments are articulation symbols too.
        "ornamentTrill" => Some(Articulation::Trill),
        "ornamentMordent" => Some(Articulation::Mordent),
        "ornamentShortTrill" | "ornamentMordentInverted" => Some(Articulation::InvertedMordent),
        "ornamentTurn" => Some(Articulation::Turn),
        "ornamentTurnInverted" => Some(Articulation::InvertedTurn),
        _ => None,
    }
}

pub(super) fn mscx_note_head(value: &str) -> NoteHead {
    match value.trim().to_ascii_lowercase().as_str() {
        "diamond" => NoteHead::Diamond,
        // MuseScore's "cross" is the x-shaped head; MusicXML's "cross" is its "plus".
        "x" | "cross" => NoteHead::X,
        "plus" => NoteHead::Cross,
        "slash" => NoteHead::Slash,
        "triangle" => NoteHead::Triangle,
        _ => NoteHead::Normal,
    }
}

pub(super) fn parse_volta_number(text: &str) -> u8 {
    text.chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .unwrap_or(1)
}

pub(super) fn local_name_str(name: &str) -> String {
    name.to_string()
}

/// The `x` and `y` of an `<offset>`, when either is set.
pub(super) fn point_attr(e: &quick_xml::events::BytesStart<'_>) -> Option<(f64, f64)> {
    let axis = |name| {
        attr_str(e, name)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
    };
    let (x, y) = (axis("x"), axis("y"));
    (x.is_some() || y.is_some()).then(|| (x.unwrap_or(0.0), y.unwrap_or(0.0)))
}

pub(super) fn attr_str(e: &quick_xml::events::BytesStart<'_>, key: &str) -> Option<String> {
    e.attributes()
        .filter_map(|a| a.ok())
        .find(|a| a.key.local_name().as_ref() == key)
        .map(|a| a.value.into_owned())
}

pub(super) fn push_harmony_attribute_diagnostics(
    diagnostics: &mut Vec<Diagnostic>,
    path: &[String],
    event: &quick_xml::events::BytesStart<'_>,
    element: &str,
) {
    for attribute in event.attributes().flatten() {
        let key = local_name_str(attribute.key.local_name().as_ref());
        let value = attribute.value.as_ref().to_string();
        let mut diagnostic = Diagnostic::warning(
            format!("mscx.unsupported-attribute.{element}.{key}"),
            format!("MSCX {element} attribute '{key}' is outside the canonical harmony subset"),
        );
        diagnostic.source_location = Some(format!("/{}/@{key}", path.join("/")));
        diagnostic.preserved_value = Some(value);
        diagnostics.push(diagnostic);
    }
}

pub(super) fn attr_usize(e: &quick_xml::events::BytesStart<'_>, key: &str) -> Option<usize> {
    attr_str(e, key)?.parse().ok()
}

/// Diatonic step number (C0 = 0) of a pitch's staff position.
pub(super) fn diatonic_step(pitch: &Pitch) -> i16 {
    let step = match pitch.step {
        Step::C => 0,
        Step::D => 1,
        Step::E => 2,
        Step::F => 3,
        Step::G => 4,
        Step::A => 5,
        Step::B => 6,
    };
    i16::from(pitch.octave) * 7 + step
}

/// The diatonic step on the middle line of a staff in `clef`.
pub(super) fn clef_middle_step(clef: &Clef) -> i16 {
    // B4 in treble clef; the line's pitch follows the clef's sign and line.
    let base = match clef {
        Clef::Percussion => 34,
        other => match other.to_musicxml_sign() {
            "F" => 24 - 2 * (i16::from(other.musicxml_line()) - 3),
            "C" => 28 - 2 * (i16::from(other.musicxml_line()) - 3),
            _ => 34 - 2 * (i16::from(other.musicxml_line()) - 2),
        },
    };
    base + 7 * i16::from(clef.octave_change())
}

pub(super) fn pitch_at_step(step: i16) -> Pitch {
    let steps = [
        Step::C,
        Step::D,
        Step::E,
        Step::F,
        Step::G,
        Step::A,
        Step::B,
    ];
    Pitch::new(
        steps[step.rem_euclid(7) as usize].clone(),
        step.div_euclid(7) as i8,
    )
}

/// MuseScore stores a drum note as the key it plays; the part's drumset says where it is
/// drawn and with which head.
fn place_drum_notes(part: &mut Part) {
    let Part {
        staves,
        percussion_instruments: drums,
        ..
    } = part;
    if drums.is_empty() {
        return;
    }
    let notes = staves
        .iter_mut()
        .flat_map(|staff| &mut staff.measures)
        .flat_map(|measure| measure.voices.iter_mut().flatten());
    for note in notes.filter(|note| !note.is_rest) {
        // A position is in diatonic steps from the middle line, B4.
        let drawn: Option<Vec<_>> = note
            .pitches
            .iter()
            .map(|pitch| {
                let drum = drums
                    .iter()
                    .find(|drum| drum.midi_unpitched.map(i16::from) == Some(pitch.to_midi()))?;
                Some((drum, pitch_at_step(34 + i16::from(drum.staff_position?))))
            })
            .collect();
        let Some(drawn) = drawn else {
            continue;
        };
        if let [(drum, _)] = drawn.as_slice() {
            note.instrument_id = Some(drum.id.clone());
        }
        if note.note_head == NoteHead::default()
            && let Some(head) = drawn.first().and_then(|(drum, _)| drum.notehead.clone())
        {
            note.note_head = head;
        }
        note.pitches = drawn.into_iter().map(|(_, pitch)| pitch).collect();
        note.is_unpitched = true;
    }
}

/// What `<Score>` leaves to each staff: repeat barlines and endings drawn once for all of
/// them, C major where a staff states no key beside ones that do, the line MuseScore prints a
/// percussion or tab clef on, and rest positions relative to the clef in effect.
pub(super) fn complete_staff_marks(score: &mut Score) {
    let mut shared: Vec<(Barline, Barline, Option<VoltaBracket>)> = Vec::new();
    let mut keyed = false;
    for part in &score.parts {
        for staff in &part.staves {
            if shared.len() < staff.measures.len() {
                shared.resize(staff.measures.len(), Default::default());
            }
            for (slot, measure) in shared.iter_mut().zip(&staff.measures) {
                if measure.barline_left == Barline::RepeatStart {
                    slot.0 = Barline::RepeatStart;
                }
                if measure.barline_right == Barline::RepeatEnd {
                    slot.1 = Barline::RepeatEnd;
                }
                if slot.2.is_none() {
                    slot.2 = measure.volta.clone();
                }
            }
            keyed |= staff.measures.first().is_some_and(|m| m.key_sig.is_some());
        }
    }
    for part in &mut score.parts {
        place_drum_notes(part);
        for staff in &mut part.staves {
            if keyed
                && let Some(first) = staff.measures.first_mut()
                && first.key_sig.is_none()
            {
                first.key_sig = Some(KeySignature::default());
            }
            let mut clef = staff.clef.clone();
            for (measure, (left, right, volta)) in staff.measures.iter_mut().zip(&shared) {
                if *left == Barline::RepeatStart {
                    measure.barline_left = Barline::RepeatStart;
                }
                if *right == Barline::RepeatEnd {
                    measure.barline_right = Barline::RepeatEnd;
                }
                if measure.volta.is_none() {
                    measure.volta = volta.clone();
                }
                if let Some(change) = &measure.clef {
                    clef = change.clone();
                    if *change == Clef::Percussion && measure.clef_display.is_none() {
                        measure.clef_display =
                            Some(acorde_core::ClefDisplay::new("percussion", Some(2)));
                    }
                }
                let shift = clef_middle_step(&clef) - clef_middle_step(&Clef::Treble);
                for note in measure.voices.iter_mut().flatten() {
                    if let Some(display) = &note.rest_display {
                        note.rest_display = Some(pitch_at_step(diatonic_step(display) + shift));
                    }
                }
            }
        }
    }
}

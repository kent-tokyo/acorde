use super::super::{Error, MAX_INPUT_BYTES};
use super::assemble::{clef_middle_step, diatonic_step};
use acorde_core::{
    AccidentalDisplay, Articulation, BeamState, Clef, Duration, Note, NoteHead, Pitch, Score,
    Staff, Step,
};
use std::fmt::Write;
use std::io::{Cursor, Write as IoWrite};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const MSCZ_SCORE_ENTRY: &str = "score.mscx";
const MSCZ_CONTAINER_ENTRY: &str = "META-INF/container.xml";
const MSCZ_CONTAINER_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="score.mscx" media-type="application/x-musescore"/>
  </rootfiles>
</container>
"#;

type SlurVoiceKey = (usize, usize, usize, usize);
type SlurNoteKey = (usize, usize, usize, usize, usize);

/// Cache note onsets and shared legacy endpoints once, so many cross-voice slurs do not
/// repeatedly scan the whole score or each voice.
#[derive(Default)]
struct SlurEmissionIndex {
    onsets: std::collections::HashMap<SlurVoiceKey, Vec<f64>>,
    ends: std::collections::HashMap<(SlurVoiceKey, u64), usize>,
    local_starts: std::collections::HashSet<SlurNoteKey>,
    local_ends: std::collections::HashSet<SlurNoteKey>,
}

impl SlurEmissionIndex {
    fn new(score: &Score) -> Self {
        let mut index = Self::default();
        if !score.spanners.iter().any(|s| {
            s.kind == acorde_core::NotationSpannerKind::Slur
                && (s.start.part != s.end.part
                    || s.start.staff != s.end.staff
                    || s.start.voice != s.end.voice)
        }) {
            return index;
        }
        for (part, p) in score.parts.iter().enumerate() {
            for (staff, st) in p.staves.iter().enumerate() {
                for (measure, m) in st.measures.iter().enumerate() {
                    for (voice, notes) in m.voices.iter().enumerate() {
                        if notes.is_empty() {
                            continue;
                        }
                        let key = (part, staff, measure, voice);
                        let mut time = 0.0_f64;
                        let mut onsets = Vec::with_capacity(notes.len());
                        for note in notes {
                            onsets.push(time);
                            if note.slur_end {
                                *index.ends.entry((key, time.to_bits())).or_default() += 1;
                            }
                            time += note.beats();
                        }
                        index.onsets.insert(key, onsets);
                    }
                }
            }
        }
        for span in &score.spanners {
            if span.kind == acorde_core::NotationSpannerKind::Slur
                && span.start.part == span.end.part
                && span.start.staff == span.end.staff
                && span.start.voice == span.end.voice
            {
                index.local_starts.insert(Self::note_key(&span.start));
                index.local_ends.insert(Self::note_key(&span.end));
            }
        }
        index
    }

    fn note_key(a: &acorde_core::NoteAddr) -> SlurNoteKey {
        (a.part, a.staff, a.measure, a.voice, a.note)
    }

    fn onset(&self, a: &acorde_core::NoteAddr) -> Option<f64> {
        self.onsets
            .get(&(a.part, a.staff, a.measure, a.voice))?
            .get(a.note)
            .copied()
    }
}

/// Explicit MuseScore tie endpoint locations, indexed by (measure, voice, note, pitch).
type TieNoteKey = (usize, usize, usize, usize);
#[derive(Default)]
struct TieLocations {
    previous: Option<(usize, f64)>,
    next: Option<(usize, f64)>,
}

fn staff_tie_locations(
    staff: &Staff,
    score: &Score,
) -> std::collections::HashMap<TieNoteKey, TieLocations> {
    use std::collections::HashMap;
    let mut result: HashMap<TieNoteKey, TieLocations> = HashMap::new();
    for voice in 0..4 {
        let mut measure_start = 0.0f64;
        let mut pending: HashMap<i32, (TieNoteKey, (usize, f64), f64)> = HashMap::new();
        for (measure_index, measure) in staff.measures.iter().enumerate() {
            let mut offset = 0.0f64;
            for (note_index, note) in measure.voices[voice].iter().enumerate() {
                if note.is_grace {
                    continue;
                }
                let onset = measure_start + offset;
                if !note.is_rest && !note.is_cue {
                    for (pitch_index, pitch) in note.pitches.iter().enumerate() {
                        let key = (measure_index, voice, note_index, pitch_index);
                        let point = (measure_index, offset);
                        let pitch_key = pitch.to_midi_cents();
                        if note.pitch_tie_end(pitch_index)
                            && let Some((prior_key, prior_point, prior_end)) =
                                pending.get(&pitch_key).copied()
                            && (prior_end - onset).abs() < 1e-7
                            && mscx_offset_is_exact((offset - prior_point.1).abs())
                            && note
                                .pitch_tie_sources
                                .get(pitch_index)
                                .and_then(Option::as_ref)
                                .is_none_or(|location| {
                                    let target = acorde_core::NoteAddr {
                                        part: 0,
                                        staff: 0,
                                        measure: measure_index,
                                        voice,
                                        note: note_index,
                                    };
                                    let previous = acorde_core::NoteAddr {
                                        part: 0,
                                        staff: 0,
                                        measure: prior_key.0,
                                        voice: prior_key.1,
                                        note: prior_key.2,
                                    };
                                    location.matches(&target, &previous, prior_point.1 - offset)
                                })
                        {
                            result.entry(prior_key).or_default().next = Some(point);
                            result.entry(key).or_default().previous = Some(prior_point);
                        }
                        if note.pitch_tie_start(pitch_index) {
                            pending.insert(pitch_key, (key, point, onset + note.beats()));
                        } else {
                            pending.remove(&pitch_key);
                        }
                    }
                }
                offset += note.beats();
            }
            measure_start += score.playback_measure_beats(measure_index);
        }
    }
    result
}

/// Cross-staff/voice MSCX links are unambiguous only for pitched, non-grace
/// endpoints and a single slur end at the target onset.
fn can_emit_cross_staff_or_voice_slur(
    score: &Score,
    span: &acorde_core::NotationSpanner,
    index: &SlurEmissionIndex,
) -> bool {
    let a = &span.start;
    let b = &span.end;
    if a.part != b.part
        || (a.staff == b.staff && a.voice == b.voice)
        || span
            .placement
            .as_deref()
            .is_some_and(|value| !matches!(value, "above" | "below"))
        || span.line_type.is_some()
        || span.text.is_some()
        || index.local_starts.contains(&SlurEmissionIndex::note_key(a))
        || index.local_ends.contains(&SlurEmissionIndex::note_key(b))
    {
        return false;
    }
    let note = |addr: &acorde_core::NoteAddr| {
        score
            .parts
            .get(addr.part)?
            .staves
            .get(addr.staff)?
            .measures
            .get(addr.measure)?
            .voices
            .get(addr.voice)?
            .get(addr.note)
    };
    let (Some(start), Some(end), Some(start_time), Some(end_time)) =
        (note(a), note(b), index.onset(a), index.onset(b))
    else {
        return false;
    };
    if start.is_rest
        || start.is_grace
        || start.is_cue
        || end.is_rest
        || end.is_grace
        || end.is_cue
        || !start_time.is_finite()
        || !end_time.is_finite()
        || b.measure < a.measure
        || (b.measure == a.measure && end_time < start_time)
    {
        return false;
    }
    // mscx_location uses a bounded rational grid. Do not silently emit an
    // approximation that will resolve to a different onset on reimport.
    let delta = (end_time - start_time).abs();
    if delta > 1e-7
        && !acorde_core::MeasureLength::from_beats(delta)
            .and_then(|length| length.beats())
            .is_some_and(|beats| (beats - delta).abs() < 1e-7)
    {
        return false;
    }
    let end_voice = (b.part, b.staff, b.measure, b.voice);
    index.ends.get(&(end_voice, end_time.to_bits())) == Some(&1)
}

/// Report canonical score fields that the deliberately bounded MSCX serializer cannot emit.
pub fn export_loss_diagnostics(score: &Score) -> Vec<crate::Diagnostic> {
    const MAX_DIAGNOSTICS: usize = 1_024;
    let mut diagnostics = crate::report::lyric_placement_export_losses(score, "mscx");
    let mut push = |path: String, value: String, reason: &str| {
        if diagnostics.len() >= MAX_DIAGNOSTICS {
            return;
        }
        let mut diagnostic = crate::Diagnostic::warning("mscx.export-unsupported-field", reason);
        diagnostic.source_location = Some(path);
        diagnostic.preserved_value = Some(value);
        diagnostics.push(diagnostic);
    };

    if !score.chord_definitions.is_empty() {
        push(
            "/score/chord-definitions".to_string(),
            score.chord_definitions.len().to_string(),
            "MSCX subset export does not emit reusable chord definitions",
        );
    }
    for spanner in score
        .spanners
        .iter()
        .filter(|spanner| spanner.kind == acorde_core::NotationSpannerKind::Dashes)
    {
        push(
            format!("/score/spanners/{}", spanner.id),
            "dashes".to_string(),
            "MSCX subset export does not emit dashed text-continuation lines",
        );
    }
    let slur_index = SlurEmissionIndex::new(score);
    for spanner in score.spanners.iter().filter(|spanner| {
        spanner.kind == acorde_core::NotationSpannerKind::Slur
            && (spanner.start.part != spanner.end.part
                || ((spanner.start.staff != spanner.end.staff
                    || spanner.start.voice != spanner.end.voice)
                    && !can_emit_cross_staff_or_voice_slur(score, spanner, &slur_index)))
    }) {
        push(
            format!("/score/spanners/{}", spanner.id),
            format!("start={:?}, end={:?}", spanner.start, spanner.end),
            "MSCX subset export cannot preserve a slur across voices, staves, or parts",
        );
    }
    if !score.part_groups.is_empty() {
        push(
            "/score/part-groups".to_string(),
            score.part_groups.len().to_string(),
            "MSCX subset export does not emit score-level part groups",
        );
    }

    for (part_index, part) in score.parts.iter().enumerate() {
        let part_path = format!("/score/part/{}", part_index + 1);
        let figured_group_measures = part
            .staves
            .iter()
            .flat_map(|staff| &staff.measures)
            .filter(|measure| {
                measure.figured_bass_groups.len() > 1
                    || measure.figured_bass_groups.iter().any(|group| {
                        group.voice != 0
                            || group.position_beats != 0.0
                            || group.duration_beats.is_some()
                            || group.extend_types.iter().any(|kind| {
                                kind.as_deref()
                                    .is_some_and(|kind| !matches!(kind, "" | "start"))
                            })
                    })
            })
            .count();
        if figured_group_measures > 0 {
            push(
                format!("{part_path}/figured-bass-groups"),
                figured_group_measures.to_string(),
                "MSCX export does not preserve positioned figured-bass groups",
            );
        }

        let timed_pedal_count: usize = part
            .staves
            .iter()
            .flat_map(|staff| &staff.measures)
            .map(|measure| measure.timed_pedals.len())
            .sum();
        if timed_pedal_count > 0 {
            push(
                format!("{part_path}/timed-pedals"),
                timed_pedal_count.to_string(),
                "MSCX subset export does not represent timed pedal directions",
            );
        }
        for (field, present, value, reason) in [
            (
                "midi-pitch-bends",
                !part.midi_pitch_bends.is_empty(),
                part.midi_pitch_bends.len().to_string(),
                "MSCX subset export does not emit MIDI pitch-bend events",
            ),
            (
                "midi-control-changes",
                !part.midi_control_changes.is_empty(),
                part.midi_control_changes.len().to_string(),
                "MSCX subset export does not emit MIDI control-change events",
            ),
            (
                "midi-program-changes",
                !part.midi_program_changes.is_empty(),
                part.midi_program_changes.len().to_string(),
                "MSCX subset export does not emit MIDI program-change events",
            ),
            (
                "midi-aftertouch",
                !part.midi_aftertouch.is_empty(),
                part.midi_aftertouch.len().to_string(),
                "MSCX subset export does not emit MIDI aftertouch events",
            ),
            (
                "percussion-instruments",
                !part.percussion_instruments.is_empty(),
                part.percussion_instruments.len().to_string(),
                "MSCX drum declarations do not preserve instrument IDs or named techniques",
            ),
            (
                "staff-groups",
                !part.staff_groups.is_empty(),
                part.staff_groups.len().to_string(),
                "MSCX subset export does not emit staff-group metadata",
            ),
        ] {
            if present {
                push(format!("{part_path}/{field}"), value, reason);
            }
        }
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let staff_path = format!("{part_path}/staff/{}", staff_index + 1);
            let ties = staff_tie_locations(staff, score);
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        for (pitch_index, _) in note.pitches.iter().enumerate() {
                            let location =
                                ties.get(&(measure_index, voice_index, note_index, pitch_index));
                            if (note.pitch_tie_start(pitch_index)
                                && location.and_then(|tie| tie.next).is_none())
                                || (note.pitch_tie_end(pitch_index)
                                    && location.and_then(|tie| tie.previous).is_none())
                            {
                                push(
                                    format!(
                                        "{staff_path}/measure/{}/voice/{}/note/{}/pitch/{}/tie",
                                        measure_index + 1,
                                        voice_index + 1,
                                        note_index + 1,
                                        pitch_index + 1
                                    ),
                                    "unresolved endpoint".into(),
                                    "MSCX cannot emit an exact tie location for this unpaired, cross-voice, or unsupported-rhythm endpoint; MuseScore may rearticulate it",
                                );
                            }
                        }
                    }
                }
            }
            // MuseScore transposes a whole instrument: the part's first staff sets it.
            if staff.transpose_semitones != part.staves[0].transpose_semitones {
                push(
                    format!("{staff_path}/transpose-semitones"),
                    staff.transpose_semitones.to_string(),
                    "MSCX transposes the whole part by its first staff's interval",
                );
            }
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                let measure_path = format!("{staff_path}/measure/{}", measure_index + 1);
                for switch in &measure.channel_switches {
                    let writable = measure.voices.get(switch.voice).is_some_and(|voice| {
                        let mut beat = 0.0;
                        if switch.position_beats.abs() < 1e-9 {
                            return true;
                        }
                        for note in voice {
                            beat += note.beats();
                            if beat + 1e-9 >= switch.position_beats {
                                return switch.position_beats >= 0.0
                                    && mscx_offset_is_exact(beat - switch.position_beats);
                            }
                        }
                        false
                    });
                    if !writable {
                        push(
                            format!("{measure_path}/channel-switch"),
                            format!(
                                "voice={},beat={},name={}",
                                switch.voice, switch.position_beats, switch.channel_name
                            ),
                            "MSCX export cannot retain this switch position",
                        );
                    }
                }
                for (field, present, value, reason) in [
                    (
                        "tempo-text",
                        measure.tempo_text.is_some(),
                        measure.tempo_text.clone().unwrap_or_default(),
                        "MSCX subset export does not emit tempo text",
                    ),
                    (
                        "navigation",
                        measure
                            .navigation
                            .as_deref()
                            .is_some_and(|mark| mscx_navigation(mark).is_empty()),
                        measure.navigation.clone().unwrap_or_default(),
                        "MSCX export has no MuseScore marker or jump for this navigation mark",
                    ),
                    (
                        "figured-bass",
                        !measure.figured_bass.is_empty(),
                        measure.figured_bass.len().to_string(),
                        "MSCX subset export does not emit figured bass",
                    ),
                    (
                        "tablature-change",
                        measure.tablature_change.is_some(),
                        measure
                            .tablature_change
                            .as_ref()
                            .map(|change| {
                                format!(
                                    "lines={},tuning_midi={:?},capo={}",
                                    change.lines, change.tuning_midi, change.capo
                                )
                            })
                            .unwrap_or_default(),
                        "MSCX subset export does not emit measure-local tablature tuning or capo changes",
                    ),
                    (
                        "tempo-ramp-to",
                        measure.tempo_ramp_to.is_some(),
                        measure
                            .tempo_ramp_to
                            .map(|target_bpm| target_bpm.to_string())
                            .unwrap_or_default(),
                        "MSCX subset export does not emit measure-local tempo ramps",
                    ),
                ] {
                    if present {
                        push(format!("{measure_path}/{field}"), value, reason);
                    }
                }

                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        let note_path = format!(
                            "{measure_path}/voice/{}/note/{}",
                            voice_index + 1,
                            note_index + 1
                        );
                        for pitch_index in 0..note.pitches.len() {
                            if note.accidental_display(pitch_index) == AccidentalDisplay::Explicit {
                                push(
                                    format!("{note_path}/accidental-display/{}", pitch_index + 1),
                                    "Explicit".to_string(),
                                    "MuseScore user-placed accidental imports as cautionary; the explicit role is not retained",
                                );
                            }
                        }
                        if note_has_unsupported_fields(note) {
                            push(
                                note_path,
                                "present".to_string(),
                                "MSCX subset export does not emit every note notation field",
                            );
                        }
                    }
                }
            }
        }
    }
    diagnostics
}

fn note_has_unsupported_fields(note: &Note) -> bool {
    note.pitches
        .iter()
        .any(|pitch| pitch.microtone_cents != 0 && !matches!(pitch.microtone_cents, -50 | 50))
        || note.articulations.iter().any(|articulation| {
            !matches!(
                articulation,
                Articulation::Tremolo(_)
                    | Articulation::Fermata
                    | Articulation::BreathMark
                    | Articulation::Caesura
                    | Articulation::Scoop
                    | Articulation::Plop
                    | Articulation::Doit
                    | Articulation::Falloff
            ) && articulation_subtype(articulation).is_none()
        })
        || note
            .cross_staff
            .as_ref()
            .is_some_and(|cross| cross.target_voice.is_some() || note.is_rest)
        || note.is_cue
        || note.guitar_bend_alter_cents.is_some()
        || !note.guitar_bend_curve.is_empty()
        || !matches!(
            note.beam,
            BeamState::None | BeamState::Begin | BeamState::Continue | BeamState::End
        )
}

/// Serialize the bounded canonical score subset as MSCX.
///
/// MuseScore 4 partial ties require the version 4 reader. Chord symbols use
/// MuseScore 4.6 harmonyInfo so their roots and basses display correctly.
/// Scores without either retain the MuseScore 3-compatible version.
///
/// This is intentionally a canonical subset serializer: it emits score structure, voices,
/// durations, pitches, tablature positions, common note techniques, lyrics, and basic measure
/// metadata. Unsupported model fields remain outside this function's lossless claim and should
/// be surfaced by the caller's export diagnostics.
pub fn serialize_mscx(score: &Score) -> Result<String, Error> {
    // Export reads span endpoints from note flags; include spans held only as typed spanners.
    let mut materialized = score.with_legacy_spanner_flags();
    if materialized
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .flat_map(|s| &s.measures)
        .flat_map(|m| &m.voices)
        .flatten()
        .any(|note| note.ottava_start.is_some())
    {
        super::convert_ottava_pitches(materialized.to_mut(), false)?;
    }
    let score: &Score = &materialized;
    if score.parts.is_empty() {
        return Err(Error::Empty);
    }
    let has_partial_ties = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .flat_map(|staff| &staff.measures)
        .flat_map(|measure| &measure.voices)
        .flatten()
        .any(|note| note.pitch_incoming_partial_ties.contains(&true));
    let has_harmony = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .flat_map(|staff| &staff.measures)
        .flat_map(|measure| &measure.voices)
        .flatten()
        .any(|note| note.chord_symbol.is_some());
    let version = if has_harmony {
        "4.60"
    } else if has_partial_ties {
        "4.50"
    } else {
        "3.02"
    };
    let mut xml = String::with_capacity(4096);
    write!(
        xml,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<museScore version=\"{version}\"><Score>"
    )
    .expect("writing to a String cannot fail");
    // MuseScore draws multi-measure rests from a style setting rather than per bar.
    if score
        .parts
        .iter()
        .flat_map(|part| part.staves.iter())
        .flat_map(|staff| staff.measures.iter())
        .any(|measure| measure.multi_rest_count.is_some())
    {
        xml.push_str("<Style><createMultiMeasureRests>1</createMultiMeasureRests></Style>");
    }
    for (name, value) in [
        ("workTitle", score.metadata.title.as_str()),
        ("composer", score.metadata.composer.as_str()),
        ("lyricist", score.metadata.lyricist.as_str()),
        ("copyright", score.metadata.copyright.as_str()),
        ("workNumber", score.metadata.work_number.as_str()),
        ("movementTitle", score.metadata.movement_title.as_str()),
    ] {
        if !value.is_empty() {
            write!(xml, "<metaTag name=\"{name}\">{}</metaTag>", escape(value))
                .map_err(fmt_error)?;
        }
    }
    // Staff ids run across the whole score, matching the `<Staff id>` elements written below.
    let mut declared_staff_id = 1usize;
    for part in &score.parts {
        xml.push_str("<Part>");
        for staff in &part.staves {
            write!(
                xml,
                "<Staff id=\"{declared_staff_id}\"><defaultClef>{}</defaultClef></Staff>",
                clef_name(&staff.clef)
            )
            .map_err(fmt_error)?;
            declared_staff_id = declared_staff_id.saturating_add(1);
        }
        write!(xml, "<trackName>{}</trackName>", escape(&part.name)).map_err(fmt_error)?;
        if !part.short_name.is_empty() {
            write!(xml, "<shortName>{}</shortName>", escape(&part.short_name))
                .map_err(fmt_error)?;
        }
        write!(xml, "<Instrument>").map_err(fmt_error)?;
        let transpose = part
            .staves
            .first()
            .map_or(0, |staff| staff.transpose_semitones);
        if transpose != 0 {
            write!(
                xml,
                "<transposeDiatonic>{}</transposeDiatonic><transposeChromatic>{transpose}</transposeChromatic>",
                transpose_steps(transpose)
            )
            .map_err(fmt_error)?;
        }
        write!(
            xml,
            "<Channel><program value=\"{}\"/><midiChannel>{}</midiChannel></Channel>",
            part.midi_program.min(127),
            part.midi_channel.min(15)
        )
        .map_err(fmt_error)?;
        for channel in &part.named_channels {
            write!(xml, "<Channel name=\"{}\"><program value=\"{}\"/><midiChannel>{}</midiChannel></Channel>", escape(&channel.name), channel.program.min(127), channel.midi_channel.min(15)).map_err(fmt_error)?;
        }
        if !part.percussion_instruments.is_empty() {
            xml.push_str("<useDrumset>1</useDrumset>");
            let mut keys = std::collections::BTreeSet::new();
            for drum in &part.percussion_instruments {
                let Some(key) = drum.midi_unpitched.filter(|p| *p <= 127) else {
                    continue;
                };
                if !keys.insert(key) {
                    return Err(Error::Xml("duplicate drum MIDI key".into()));
                }
                write!(xml,"<Drum pitch=\"{key}\"><head>{}</head><line>{}</line><voice>{}</voice><name>{}</name><stem>0</stem></Drum>",
                    note_head_name(drum.notehead.as_ref().unwrap_or(&NoteHead::Normal)),
                    4-i16::from(drum.staff_position.unwrap_or(0)),
                    drum.preferred_voice.filter(|v|(1..=4).contains(v)).unwrap_or(1)-1,
                    escape(drum.name.as_deref().unwrap_or("Percussion"))).map_err(fmt_error)?;
            }
        }
        xml.push_str("</Instrument>");
        xml.push_str("</Part>");
    }
    let slur_index = SlurEmissionIndex::new(score);
    let mut staff_id = 1usize;
    let mut score_texts_pending = Some(score.texts.as_slice());
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_in_part, staff) in part.staves.iter().enumerate() {
            let score_texts = score_texts_pending.take().unwrap_or_default();
            write_staff(
                &mut xml,
                (staff_id, staff_in_part),
                staff,
                score_texts,
                &score.settings.time_signature,
                (score, &slur_index, part_index),
            )?;
            staff_id = staff_id.saturating_add(1);
        }
    }
    xml.push_str("</Score></museScore>");
    if xml.len() > MAX_INPUT_BYTES {
        return Err(Error::TooLarge(xml.len()));
    }
    Ok(xml)
}

/// Serialize the same bounded subset into an in-memory MuseScore `.mscz` archive.
pub fn serialize_mscz(score: &Score) -> Result<Vec<u8>, Error> {
    let xml = serialize_mscx(score)?;
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    archive
        .start_file(MSCZ_SCORE_ENTRY, SimpleFileOptions::default())
        .map_err(|error| Error::Zip(error.to_string()))?;
    archive
        .write_all(xml.as_bytes())
        .map_err(|error| Error::Zip(error.to_string()))?;
    archive
        .start_file(MSCZ_CONTAINER_ENTRY, SimpleFileOptions::default())
        .map_err(|error| Error::Zip(error.to_string()))?;
    archive
        .write_all(MSCZ_CONTAINER_XML.as_bytes())
        .map_err(|error| Error::Zip(error.to_string()))?;
    archive
        .finish()
        .map(|cursor| cursor.into_inner())
        .map_err(|error| Error::Zip(error.to_string()))
}

fn mscx_offset_is_exact(delta: f64) -> bool {
    delta.abs() < 1e-9
        || acorde_core::MeasureLength::from_beats(delta)
            .and_then(|length| length.beats())
            .is_some_and(|beats| (beats - delta).abs() < 1e-7)
}

fn is_later(position_beats: Option<f64>) -> bool {
    position_beats.is_some_and(|at| at.is_finite() && at > 1e-9)
}

fn metronome_qpm(mark: &acorde_core::MetronomeMark) -> f64 {
    f64::from(mark.per_minute) * mark.beat_unit.beats(mark.beat_unit_dots)
}

fn write_tempo(
    xml: &mut String,
    qpm: f64,
    mark: Option<&acorde_core::MetronomeMark>,
) -> Result<(), Error> {
    write!(xml, "<Tempo><tempo>{:.6}</tempo>", qpm / 60.0).map_err(fmt_error)?;
    let symbol = mark
        .filter(|mark| mark.per_minute > 0)
        .and_then(|mark| match mark.beat_unit {
            acorde_core::Duration::Whole => Some("metNoteWhole"),
            acorde_core::Duration::Half => Some("metNoteHalfUp"),
            acorde_core::Duration::Quarter => Some("metNoteQuarterUp"),
            acorde_core::Duration::Eighth => Some("metNote8thUp"),
            acorde_core::Duration::Sixteenth => Some("metNote16thUp"),
            _ => None,
        });
    if let (Some(mark), Some(symbol)) = (mark, symbol) {
        write!(xml, "<text><sym>{symbol}</sym>").map_err(fmt_error)?;
        for _ in 0..mark.beat_unit_dots {
            xml.push_str("<sym>metAugmentationDot</sym>");
        }
        write!(xml, " = {}</text>", mark.per_minute).map_err(fmt_error)?;
    }
    xml.push_str("</Tempo>");
    Ok(())
}

/// The marks of a bar that stand at a position of their own, in order: later tempos, texts and
/// dynamics.
fn placed_marks(measure: &acorde_core::Measure) -> Result<Vec<(f64, String)>, Error> {
    let mut placed: Vec<(f64, String)> = Vec::new();
    let later_marks: Vec<_> = measure
        .metronome_mark
        .iter()
        .chain(
            measure
                .texts
                .iter()
                .filter_map(|text| text.metronome.as_ref()),
        )
        .filter(|mark| is_later(mark.position_beats))
        .collect();
    for change in &measure.tempo_changes {
        if !is_later(Some(change.position_beats)) {
            continue;
        }
        let mark = later_marks.iter().copied().find(|mark| {
            mark.position_beats
                .is_some_and(|at| (at - change.position_beats).abs() < 1e-6)
        });
        let mut xml = String::new();
        write_tempo(&mut xml, change.bpm, mark)?;
        placed.push((change.position_beats, xml));
    }
    for mark in later_marks {
        let at = mark.position_beats.unwrap_or(0.0);
        if !measure
            .tempo_changes
            .iter()
            .any(|change| (change.position_beats - at).abs() < 1e-6)
        {
            let mut xml = String::new();
            write_tempo(&mut xml, metronome_qpm(mark), Some(mark))?;
            placed.push((at, xml));
        }
    }
    for styled in &measure.texts {
        if styled.metronome.is_none() && is_later(styled.position_beats) {
            let mut xml = String::new();
            write_styled_text(&mut xml, styled)?;
            placed.push((styled.position_beats.unwrap_or(0.0), xml));
        }
    }
    if let Some(mark) = measure.navigation.as_deref()
        && is_later(measure.navigation_position_beats)
    {
        placed.push((
            measure.navigation_position_beats.unwrap_or(0.0),
            mscx_navigation(mark),
        ));
    }
    for direction in &measure.timed_dynamics {
        if direction.position_beats.is_finite() && direction.position_beats >= 0.0 {
            placed.push((
                direction.position_beats,
                format!(
                    "<Dynamic><subtype>{}</subtype><velocity>{}</velocity></Dynamic>",
                    direction.dynamic.to_musicxml_str(),
                    direction.dynamic.to_velocity()
                ),
            ));
        }
    }
    placed.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(placed)
}

/// Write `markup` at `position` beats, moving the voice cursor there and back.
fn write_at(xml: &mut String, markup: &str, position: f64, cursor: f64) {
    let elsewhere =
        (cursor - position).abs() > 1e-9 && mscx_offset_is_exact((cursor - position).abs());
    if elsewhere {
        xml.push_str(&mscx_location((0, cursor), (0, position)));
    }
    xml.push_str(markup);
    if elsewhere {
        xml.push_str(&mscx_location((0, position), (0, cursor)));
    }
}

fn write_channel_switch(
    xml: &mut String,
    switch: &acorde_core::VoiceChannelSwitch,
    cursor: f64,
) -> Result<(), Error> {
    let delta = cursor - switch.position_beats;
    if switch.position_beats < 0.0 || !mscx_offset_is_exact(delta) {
        return Ok(());
    }
    if delta > 1e-9 {
        xml.push_str(&mscx_location((0, cursor), (0, switch.position_beats)));
    }
    write!(
        xml,
        "<StaffText><channelSwitch voice=\"{}\" name=\"{}\"/></StaffText>",
        switch.voice,
        escape(&switch.channel_name)
    )
    .map_err(fmt_error)?;
    if delta > 1e-9 {
        xml.push_str(&mscx_location((0, switch.position_beats), (0, cursor)));
    }
    Ok(())
}

/// `ids` is the staff's score-wide `<Staff id>` and its index within its part.
fn write_staff(
    xml: &mut String,
    (id, staff_in_part): (usize, usize),
    staff: &Staff,
    score_texts: &[acorde_core::StyledText],
    default_time: &acorde_core::TimeSignature,
    (score, slur_index, part_index): (&Score, &SlurEmissionIndex, usize),
) -> Result<(), Error> {
    let mut running_time = default_time.clone();
    let span_marks = staff_span_marks(staff, score, slur_index, part_index, staff_in_part);
    let tie_locations = staff_tie_locations(staff, score);
    // Voltas as (first bar, last bar, number). An end marker without a matching
    // start has no opening spanner, but still needs a closing marker.
    let volta_spans = staff_volta_spans(staff);
    let mut volta_close_before: std::collections::HashMap<usize, usize> = volta_spans
        .iter()
        .filter(|(_, end, _)| end + 1 < staff.measures.len())
        .map(|&(start, end, _)| (end + 1, end + 1 - start))
        .collect();
    for (index, measure) in staff.measures.iter().enumerate() {
        if measure
            .volta
            .as_ref()
            .is_some_and(|volta| volta.kind == "end")
            && index + 1 < staff.measures.len()
        {
            volta_close_before.entry(index + 1).or_insert(1);
        }
    }
    write!(xml, "<Staff id=\"{id}\">").map_err(fmt_error)?;
    if !score_texts.is_empty() {
        xml.push_str("<VBox>");
        for styled in score_texts {
            write_styled_text(xml, styled)?;
        }
        xml.push_str("</VBox>");
    }
    if let Some(tab) = &staff.tablature {
        write!(
            xml,
            "<StaffType group=\"tab\"><lines>{}</lines><StringData>",
            tab.lines
        )
        .map_err(fmt_error)?;
        for tuning in tab.tuning_midi.iter().take(tab.lines as usize) {
            write!(xml, "<string>{tuning}</string>").map_err(fmt_error)?;
        }
        xml.push_str("</StringData></StaffType>");
    } else if staff.presentation.lines != 5 {
        write!(
            xml,
            "<StaffType group=\"pitched\"><lines>{}</lines></StaffType>",
            staff.presentation.lines
        )
        .map_err(fmt_error)?;
    }
    let mut clef_in_effect = staff.clef.clone();
    for (measure_index, measure) in staff.measures.iter().enumerate() {
        // A short opening measure numbered 0 is an authored pickup. Other zeroes
        // can come from unnumbered Measure::empty values and remain sequential.
        let number =
            if measure.number == 0 && (measure_index != 0 || measure.actual_length.is_none()) {
                measure_index as u32 + 1
            } else {
                measure.number
            };
        match measure
            .actual_length
            .filter(|length| length.beats().is_some())
        {
            // MuseScore stores a pickup or irregular bar length as `len="n/d"`.
            Some(length) => write!(
                xml,
                "<Measure number=\"{number}\" len=\"{}/{}\">",
                length.numerator, length.denominator
            )
            .map_err(fmt_error)?,
            None => write!(xml, "<Measure number=\"{number}\">").map_err(fmt_error)?,
        }
        for (present, subtype) in [
            (measure.system_break, "line"),
            (measure.page_break, "page"),
            (measure.section_break, "section"),
        ] {
            if present {
                write!(
                    xml,
                    "<LayoutBreak><subtype>{subtype}</subtype></LayoutBreak>"
                )
                .map_err(fmt_error)?;
            }
        }
        if let Some(time) = &measure.time_sig {
            running_time = time.clone();
        }
        // Repeat barlines are measure properties in MuseScore.
        if matches!(
            measure.barline_left,
            acorde_core::Barline::RepeatStart | acorde_core::Barline::RepeatBoth
        ) {
            xml.push_str("<startRepeat/>");
        }
        if matches!(
            measure.barline_right,
            acorde_core::Barline::RepeatEnd | acorde_core::Barline::RepeatBoth
        ) {
            xml.push_str("<endRepeat>2</endRepeat>");
        }
        if let Some(count) = measure.measure_repeat {
            write!(xml, "<measureRepeatCount>{count}</measureRepeatCount>").map_err(fmt_error)?;
        }
        // MuseScore 3/4 reads a bar's content only inside `<voice>` elements, one per track:
        // the first holds the bar's signatures, texts, spanners and barline as well.
        xml.push_str("<voice>");
        // A volta opens where it begins and is closed by a `<prev>` marker at the start of the
        // bar after its last one.
        if let Some(span) = volta_close_before.remove(&measure_index) {
            write!(
                xml,
                "<Spanner type=\"Volta\"><prev><location><measures>-{span}</measures></location></prev></Spanner>"
            )
            .map_err(fmt_error)?;
        }
        if let Some(&(start, end, number)) = volta_spans
            .iter()
            .find(|(start, _, _)| *start == measure_index)
        {
            // A one-bar completed ending in the last bar has no following bar to close it.
            // An open `begin` in that bar still needs `<next>` so it does not reparse as
            // `begin_end` (the target bar need not exist in this staff).
            let completed_last_bar = start == end
                && end + 1 == staff.measures.len()
                && staff.measures[start]
                    .volta
                    .as_ref()
                    .is_some_and(|volta| volta.kind == "begin_end");
            let next = if completed_last_bar {
                String::new()
            } else {
                format!(
                    "<next><location><measures>{}</measures></location></next>",
                    end + 1 - start
                )
            };
            // An ending for several passes: `1.–3.` over `<endings>1,2,3</endings>`.
            let passes = staff.measures[start]
                .volta
                .as_ref()
                .map_or_else(|| vec![number], acorde_core::VoltaBracket::passes);
            let endings = passes
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let text = passes
                .iter()
                .map(|pass| format!("{pass}."))
                .collect::<Vec<_>>()
                .join(" ");
            let hook = if staff.measures.get(end).is_some_and(|m| m.volta_discontinue) {
                ""
            } else {
                "<endHookType>1</endHookType>"
            };
            write!(
                xml,
                "<Spanner type=\"Volta\"><Volta>{hook}<beginText>{text}</beginText><endings>{endings}</endings></Volta>{next}</Spanner>"
            )
            .map_err(fmt_error)?;
        }
        // A measure rest is written as MuseScore's `measure` duration of the bar's length.
        let (bar_numerator, bar_denominator) = measure
            .actual_length
            .filter(|length| length.beats().is_some())
            .map_or(
                (
                    u32::from(running_time.numerator),
                    u32::from(running_time.denominator),
                ),
                |length| (length.numerator, length.denominator),
            );
        if let Some(key) = &measure.key_sig {
            write!(
                xml,
                "<KeySig><accidental>{}</accidental><mode>{}</mode></KeySig>",
                key.fifths,
                escape(&key.mode)
            )
            .map_err(fmt_error)?;
        }
        if let Some(time) = measure.time_sig.as_ref().or_else(|| {
            (measure_index == 0 && (default_time.numerator != 4 || default_time.denominator != 4))
                .then_some(default_time)
        }) {
            write!(
                xml,
                "<TimeSig>{}{}<sigN>{}</sigN><sigD>{}</sigD></TimeSig>",
                if measure.time_sig_hidden {
                    "<visible>0</visible>"
                } else {
                    ""
                },
                match (measure.time_symbol, time.numerator, time.denominator) {
                    (Some(acorde_core::TimeSymbol::Common), 4, 4) => "<subtype>1</subtype>",
                    (Some(acorde_core::TimeSymbol::Cut), 2, 2) => "<subtype>2</subtype>",
                    _ => "",
                },
                time.numerator,
                time.denominator
            )
            .map_err(fmt_error)?;
        }
        if let Some(clef) = &measure.clef {
            clef_in_effect = clef.clone();
            write!(
                xml,
                "<Clef><concertClefType>{}</concertClefType></Clef>",
                clef_name(clef)
            )
            .map_err(fmt_error)?;
        }
        let opening_mark = measure
            .metronome_mark
            .as_ref()
            .filter(|mark| mark.position_beats.is_none_or(|at| at <= 1e-9));
        // Words with only a playback tempo print as words (the StaffText below), not as a
        // metronome mark: the tempo stays hidden, as MusicXML's words with `<sound tempo>`.
        let words_only = opening_mark.is_none() && measure.tempo_text.is_some();
        if let Some(bpm) = measure
            .tempo
            .map(f64::from)
            .or_else(|| opening_mark.map(metronome_qpm))
        {
            if words_only {
                write!(
                    xml,
                    "<Tempo><tempo>{:.6}</tempo><visible>0</visible></Tempo>",
                    bpm / 60.0
                )
                .map_err(fmt_error)?;
            } else {
                write_tempo(xml, bpm, opening_mark)?;
            }
        }
        // Without a first-bar tempo, the score tempo opens the first staff hidden, as
        // MusicXML's bare `<sound tempo>`; the parser restores it to the settings only.
        if id == 1 && measure_index == 0 && measure.tempo.is_none() {
            write!(
                xml,
                "<Tempo><tempo>{:.6}</tempo><visible>0</visible></Tempo>",
                score.settings.tempo_bpm as f64 / 60.0
            )
            .map_err(fmt_error)?;
        }
        if let Some(label) = &measure.rehearsal {
            write!(
                xml,
                "<RehearsalMark><text>{}</text></RehearsalMark>",
                escape(label)
            )
            .map_err(fmt_error)?;
        }
        if let Some(mark) = measure.navigation.as_deref()
            && !is_later(measure.navigation_position_beats)
        {
            xml.push_str(&mscx_navigation(mark));
        }
        for styled in &measure.texts {
            if styled.metronome.is_none() && !is_later(styled.position_beats) {
                write_styled_text(xml, styled)?;
            }
        }
        // MusicXML import keeps the first words both as the bar's expression text and as a
        // styled text; write them once.
        if let Some(text) = measure
            .expression_text
            .as_ref()
            .filter(|text| !measure.texts.iter().any(|styled| &styled.text == *text))
        {
            write_styled_text(
                xml,
                &acorde_core::StyledText::new(acorde_core::TextStyle::Expression, text.clone()),
            )?;
        }
        if let Some(count) = measure.measure_repeat {
            // MuseScore stores the repeat sign instead of the repeated notes.
            write!(
                xml,
                "<MeasureRepeat><subtype>{count}</subtype><durationType>measure</durationType><duration>{bar_numerator}/{bar_denominator}</duration></MeasureRepeat>"
            )
            .map_err(fmt_error)?;
        }
        // Tracks after the last non-empty voice are left out; empty ones before it keep their
        // place as empty `<voice>` elements.
        let last_voice = if measure.measure_repeat.is_some() {
            0
        } else {
            measure
                .voices
                .iter()
                .rposition(|voice| !voice.is_empty())
                .unwrap_or(0)
                .max(
                    measure
                        .channel_switches
                        .iter()
                        .map(|switch| switch.voice.min(3))
                        .max()
                        .unwrap_or(0),
                )
        };
        let first_voice_end = format!("{}</voice>", mscx_barline_markup(measure));
        let mut first_voice_closed = false;
        for (voice_index, voice) in measure.voices.iter().enumerate().take(last_voice + 1) {
            if voice_index > 0 {
                if !std::mem::replace(&mut first_voice_closed, true) {
                    xml.push_str(&first_voice_end);
                }
                xml.push_str("<voice>");
            }
            if (voice.is_empty()
                && !measure
                    .channel_switches
                    .iter()
                    .any(|switch| switch.voice == voice_index))
                || measure.measure_repeat.is_some()
            {
                if voice_index > 0 {
                    xml.push_str("</voice>");
                }
                continue;
            }
            if let [only] = voice.as_slice()
                && only.is_plain_whole_rest()
                && (voice_index != 0 || placed_marks(measure)?.is_empty())
                && !measure
                    .channel_switches
                    .iter()
                    .any(|switch| switch.voice == voice_index)
            {
                write!(
                    xml,
                    "<Rest>{}<durationType>measure</durationType><duration>{bar_numerator}/{bar_denominator}</duration></Rest>",
                    if only.hidden { "<visible>0</visible>" } else { "" }
                )
                .map_err(fmt_error)?;
            } else {
                // Mid-bar clef changes go in the first voice before the note they precede.
                let mut clefs = if voice_index == 0 {
                    measure.mid_clefs.iter().peekable()
                } else {
                    [].iter().peekable()
                };
                let mut beats = 0.0;
                let mut switches: Vec<_> = measure
                    .channel_switches
                    .iter()
                    .filter(|switch| {
                        switch.voice == voice_index && switch.position_beats.is_finite()
                    })
                    .collect();
                switches.sort_by(|a, b| a.position_beats.total_cmp(&b.position_beats));
                let mut next_switch = 0;
                // MuseScore brackets a tuplet's chords and rests between `<Tuplet>` and
                // `<endTuplet/>`.
                let tuplets = crate::tuplet_groups(voice);
                let placed = if voice_index == 0 {
                    placed_marks(measure)?
                } else {
                    Vec::new()
                };
                let mut placed = placed.iter().peekable();
                for (note_index, note) in voice.iter().enumerate() {
                    while let Some((at, markup)) = placed
                        .next_if(|(at, _)| *at < beats + note.beats() - 1e-9 && !note.is_grace)
                    {
                        write_at(xml, markup, *at, beats);
                    }
                    while let Some(switch) = switches
                        .get(next_switch)
                        .filter(|switch| switch.position_beats <= beats + 1e-9)
                    {
                        write_channel_switch(xml, switch, beats)?;
                        next_switch += 1;
                    }
                    if let Some(tuplet) = note
                        .tuplet
                        .as_ref()
                        .filter(|_| tuplets.iter().any(|&(start, _)| start == note_index))
                    {
                        write!(
                            xml,
                            "<Tuplet><normalNotes>{}</normalNotes><actualNotes>{}</actualNotes><baseNote>{}</baseNote></Tuplet>",
                            tuplet.normal_notes,
                            tuplet.actual_notes,
                            duration_name(&note.duration)
                        )
                        .map_err(fmt_error)?;
                    }
                    while let Some(change) =
                        clefs.next_if(|change| change.offset.beats().unwrap_or(0.0) <= beats + 1e-9)
                    {
                        write!(
                            xml,
                            "<Clef><concertClefType>{}</concertClefType></Clef>",
                            clef_name(&change.clef)
                        )
                        .map_err(fmt_error)?;
                    }
                    // MuseScore draws a verse-1 extender over the lyric's `ticks_f`: this
                    // note and the following ones of the melisma within the bar.
                    let melisma = note
                        .lyric
                        .as_ref()
                        .filter(|lyric| lyric.extend)
                        .and_then(|_| {
                            let following: f64 = voice[note_index + 1..]
                                .iter()
                                .take_while(|next| !next.is_rest && next.lyric.is_none())
                                .map(Note::beats)
                                .sum();
                            acorde_core::MeasureLength::from_beats(note.beats() + following)
                        });
                    let marks = span_marks.get(&(measure_index, voice_index, note_index));
                    if let Some(marks) = marks {
                        xml.push_str(&marks.before);
                    }
                    write_note(
                        xml,
                        note,
                        melisma,
                        marks,
                        (staff_in_part, clef_middle_step(&clef_in_effect)),
                        (
                            staff.transpose_semitones,
                            if note.is_unpitched {
                                note.instrument_id
                                    .as_ref()
                                    .and_then(|id| {
                                        score.parts[part_index]
                                            .percussion_instruments
                                            .iter()
                                            .find(|d| d.id == *id)
                                    })
                                    .and_then(|d| d.midi_unpitched)
                            } else {
                                None
                            },
                        ),
                        (
                            (measure_index, voice_index, note_index, beats),
                            &tie_locations,
                        ),
                    )?;
                    if tuplets.iter().any(|&(_, end)| end == note_index) {
                        xml.push_str("<endTuplet/>");
                    }
                    if let Some(marks) = marks {
                        xml.push_str(&marks.after);
                    }
                    if !note.is_grace {
                        beats += note.beats();
                    }
                }
                for (at, markup) in placed {
                    write_at(xml, markup, *at, beats);
                }
                for switch in switches
                    .iter()
                    .skip(next_switch)
                    .filter(|switch| switch.position_beats <= beats + 1e-9)
                {
                    write_channel_switch(xml, switch, beats)?;
                }
            }
            if voice_index > 0 {
                xml.push_str("</voice>");
            }
        }
        if !first_voice_closed {
            xml.push_str(&first_voice_end);
        }
        xml.push_str("</Measure>");
    }
    xml.push_str("</Staff>");
    Ok(())
}

/// The right barline MuseScore writes at the end of a bar's first voice.
fn mscx_barline_markup(measure: &acorde_core::Measure) -> String {
    let barline = match measure.barline_right {
        acorde_core::Barline::Double => Some("double"),
        acorde_core::Barline::Final => Some("end"),
        acorde_core::Barline::Dashed => Some("dashed"),
        acorde_core::Barline::Dotted => Some("dotted"),
        _ => None,
    };
    if let Some(subtype) = barline {
        format!("<BarLine><subtype>{subtype}</subtype></BarLine>")
    } else if matches!(measure.barline_right, acorde_core::Barline::Invisible) {
        "<BarLine><subtype>normal</subtype><visible>0</visible></BarLine>".to_string()
    } else {
        String::new()
    }
}

/// Voltas of a staff as (first bar, last bar, number), from each bar's `volta` marking.
fn staff_volta_spans(staff: &Staff) -> Vec<(usize, usize, u8)> {
    let mut spans = Vec::new();
    let mut open: Option<(usize, u8)> = None;
    for (index, measure) in staff.measures.iter().enumerate() {
        let Some(volta) = &measure.volta else {
            continue;
        };
        match volta.kind.as_str() {
            "begin" => open = Some((index, volta.number)),
            "begin_end" => spans.push((index, index, volta.number)),
            "end" => {
                if let Some((start, number)) = open.take() {
                    spans.push((start, index, number));
                }
            }
            _ => {}
        }
    }
    if let Some((start, number)) = open {
        spans.push((start, staff.measures.len().saturating_sub(1), number));
    }
    spans
}

/// MuseScore spanner markup to write around one note: voice-level line starts before it,
/// chord-level slur ends and starts inside its `<Chord>`, voice-level line ends after it.
#[derive(Default)]
struct SpanMarks {
    before: String,
    inside: String,
    after: String,
    /// Note-level spanners (glissandos), written in the chord's first `<Note>`.
    note: String,
    /// A trill line starts here: its spanner draws the "tr", so the ornament is not repeated.
    trill_line: bool,
}

/// A note of a staff by (measure, voice, note index), and a point by (measure, beats in it).
type NoteKey = (usize, usize, usize);
type StaffPoint = (usize, f64);
/// A line waiting for its end: where it starts and its opening markup.
type OpenLine = (NoteKey, StaffPoint, String);

/// A MuseScore `<location>` from one point of a staff to another: the change in measure
/// index and in position within the measure (whole-note fractions, possibly negative).
fn mscx_location(from: (usize, f64), to: (usize, f64)) -> String {
    let mut location = String::from("<location>");
    let measures = to.0 as i64 - from.0 as i64;
    if measures != 0 {
        let _ = write!(location, "<measures>{measures}</measures>");
    }
    let beats = to.1 - from.1;
    if let Some(length) = acorde_core::MeasureLength::from_beats(beats.abs()) {
        let sign = if beats < 0.0 { "-" } else { "" };
        let _ = write!(
            location,
            "<fractions>{sign}{}/{}</fractions>",
            length.numerator, length.denominator
        );
    }
    location.push_str("</location>");
    location
}

/// Pair each voice's slur, hairpin, pedal and ottava flags (as layout does) and place their
/// MuseScore spanner markup. Slurs are chord-level from the first to the last chord; lines
/// run from their first note's start to their last note's end, at voice level.
fn staff_span_marks(
    staff: &Staff,
    score: &Score,
    slur_index: &SlurEmissionIndex,
    part: usize,
    staff_index: usize,
) -> std::collections::HashMap<NoteKey, SpanMarks> {
    use std::collections::{HashMap, HashSet};
    let mut marks: HashMap<NoteKey, SpanMarks> = HashMap::new();
    let mut typed_starts = HashSet::new();
    let mut typed_ends = HashSet::new();
    for span in score.spanners.iter().filter(|s| {
        s.kind == acorde_core::NotationSpannerKind::Slur
            && s.start.part == part
            && s.end.part == part
            && (s.start.staff == staff_index || s.end.staff == staff_index)
            && (s.start.staff != s.end.staff || s.start.voice != s.end.voice)
            && can_emit_cross_staff_or_voice_slur(score, s, slur_index)
    }) {
        let (Some(start_time), Some(end_time)) =
            (slur_index.onset(&span.start), slur_index.onset(&span.end))
        else {
            continue;
        };
        let start = (span.start.measure, start_time);
        let end = (span.end.measure, end_time);
        let start_key = (span.start.measure, span.start.voice, span.start.note);
        let end_key = (span.end.measure, span.end.voice, span.end.note);
        let voice_delta = span.end.voice as i64 - span.start.voice as i64;
        let staff_delta = span.end.staff as i64 - span.start.staff as i64;
        // MuseScore Location::toRelative computes staff and voice deltas independently.
        let location = |from, to, voices, staves| {
            let mut delta = String::new();
            if staves != 0 {
                let _ = write!(delta, "<staves>{staves}</staves>");
            }
            if voices != 0 {
                let _ = write!(delta, "<voices>{voices}</voices>");
            }
            mscx_location(from, to).replace("</location>", &format!("{delta}</location>"))
        };
        if span.start.staff == staff_index {
            let _ = write!(
                marks.entry(start_key).or_default().inside,
                "<Spanner type=\"Slur\"><Slur>{}</Slur><next>{}</next></Spanner>",
                match span.placement.as_deref() {
                    Some("above") => "<up>up</up>",
                    Some("below") => "<up>down</up>",
                    _ => "",
                },
                location(start, end, voice_delta, staff_delta)
            );
            typed_starts.insert(start_key);
        }
        if span.end.staff == staff_index {
            let _ = write!(
                marks.entry(end_key).or_default().inside,
                "<Spanner type=\"Slur\"><prev>{}</prev></Spanner>",
                location(end, start, -voice_delta, -staff_delta)
            );
            typed_ends.insert(end_key);
        }
    }
    // The length of each bar: its longest voice.
    let bar_beats: Vec<f64> = staff
        .measures
        .iter()
        .map(|measure| {
            measure
                .voices
                .iter()
                .map(|voice| voice.iter().map(Note::beats).sum::<f64>())
                .fold(0.0, f64::max)
        })
        .collect();
    // A point at a bar's end is the next bar's start.
    let normalize = |(measure, beats): (usize, f64)| {
        if bar_beats
            .get(measure)
            .is_some_and(|&length| beats >= length - 1e-9)
            && measure + 1 < bar_beats.len()
        {
            (measure + 1, 0.0)
        } else {
            (measure, beats)
        }
    };
    for voice_index in 0..4 {
        // (note key, start point) of the open span of each kind.
        let mut open_slur: Option<(NoteKey, StaffPoint)> = None;
        let mut open_glissando: Option<(NoteKey, StaffPoint)> = None;
        let mut open_lines: [Option<OpenLine>; 4] = [None, None, None, None];
        for (measure_index, measure) in staff.measures.iter().enumerate() {
            let mut beats = 0.0;
            for (note_index, note) in measure.voices[voice_index].iter().enumerate() {
                let key = (measure_index, voice_index, note_index);
                let onset = (measure_index, beats);
                let end = normalize((measure_index, beats + note.beats()));
                if note.slur_end
                    && !typed_ends.contains(&key)
                    && let Some((start_key, start)) = open_slur.take()
                {
                    let location = mscx_location(start, onset);
                    let back = mscx_location(onset, start);
                    let _ = write!(
                        marks.entry(start_key).or_default().inside,
                        "<Spanner type=\"Slur\"><Slur></Slur><next>{location}</next></Spanner>"
                    );
                    let _ = write!(
                        marks.entry(key).or_default().inside,
                        "<Spanner type=\"Slur\"><prev>{back}</prev></Spanner>"
                    );
                }
                if note.slur_start && !note.is_rest && !typed_starts.contains(&key) {
                    open_slur = Some((key, onset));
                }
                // Glissandos run from one note to another, held in their `<Note>`s.
                if note.glissando_end
                    && !note.is_rest
                    && let Some((start_key, start)) = open_glissando.take()
                {
                    let location = mscx_location(start, onset);
                    let back = mscx_location(onset, start);
                    let _ = write!(
                        marks.entry(start_key).or_default().note,
                        "<Spanner type=\"Glissando\"><Glissando><subtype>0</subtype></Glissando><next>{location}</next></Spanner>"
                    );
                    let _ = write!(
                        marks.entry(key).or_default().note,
                        "<Spanner type=\"Glissando\"><prev>{back}</prev></Spanner>"
                    );
                }
                if note.glissando_start && !note.is_rest {
                    open_glissando = Some((key, onset));
                }
                let lines: [(bool, Option<String>, bool); 4] = [
                    (
                        true,
                        note.hairpin_start.map(|kind| {
                            let subtype = match kind {
                                acorde_core::HairpinKind::Crescendo => 0,
                                acorde_core::HairpinKind::Decrescendo => 1,
                            };
                            let placement = match note.hairpin_above {
                                Some(true) => "<placement>above</placement>",
                                Some(false) => "<placement>below</placement>",
                                None => "",
                            };
                            format!("<HairPin><subtype>{subtype}</subtype>{placement}</HairPin>")
                        }),
                        note.hairpin_end,
                    ),
                    (
                        true,
                        note.pedal_start.then(|| "<Pedal></Pedal>".to_string()),
                        note.pedal_end,
                    ),
                    (
                        true,
                        note.ottava_start.map(|kind| {
                            let subtype = match kind {
                                acorde_core::OttavaKind::Va8 => "8va",
                                acorde_core::OttavaKind::Vb8 => "8vb",
                                acorde_core::OttavaKind::Ma15 => "15ma",
                                acorde_core::OttavaKind::Mb15 => "15mb",
                                _ => "8va",
                            };
                            format!("<Ottava><subtype>{subtype}</subtype></Ottava>")
                        }),
                        note.ottava_end,
                    ),
                    (
                        true,
                        note.trill_line_start
                            .then(|| "<Trill><subtype>trill</subtype></Trill>".to_string()),
                        note.trill_line_end,
                    ),
                ];
                for (slot, (_, start_body, ends)) in lines.into_iter().enumerate() {
                    let kind = ["HairPin", "Pedal", "Ottava", "Trill"][slot];
                    // A note can end one line and start the next: close the earlier first.
                    let closes_earlier = ends && open_lines[slot].is_some();
                    let close =
                        |open: Option<OpenLine>, marks: &mut HashMap<NoteKey, SpanMarks>| {
                            if let Some((start_key, start, body)) = open {
                                let location = mscx_location(start, end);
                                let back = mscx_location(end, start);
                                let start_marks = marks.entry(start_key).or_default();
                                let _ = write!(
                                    start_marks.before,
                                    "<Spanner type=\"{kind}\">{body}<next>{location}</next></Spanner>"
                                );
                                start_marks.trill_line |= kind == "Trill";
                                let _ = write!(
                                    marks.entry(key).or_default().after,
                                    "<Spanner type=\"{kind}\"><prev>{back}</prev></Spanner>"
                                );
                            }
                        };
                    if closes_earlier {
                        close(open_lines[slot].take(), &mut marks);
                    }
                    if let Some(body) = start_body {
                        open_lines[slot] = Some((key, onset, body));
                    }
                    if ends && !closes_earlier {
                        close(open_lines[slot].take(), &mut marks);
                    }
                }
                beats += note.beats();
            }
        }
    }
    marks
}

fn write_styled_text(xml: &mut String, styled: &acorde_core::StyledText) -> Result<(), Error> {
    if !styled.runs.is_empty() && styled.runs.join(" ") == styled.text {
        for run in &styled.runs {
            let mut one = styled.clone();
            one.text = run.clone();
            one.runs.clear();
            write_styled_text(xml, &one)?;
        }
        return Ok(());
    }
    let has_offset = styled.offset_x.is_some() || styled.offset_y.is_some();
    // MuseScore reads text in a bar's voice as `<StaffText>`; `<Text>` belongs to frames.
    let element = "StaffText";
    write!(xml, "<{element}>").map_err(fmt_error)?;
    if has_offset {
        xml.push_str("<offset");
        if let Some(x) = styled.offset_x {
            write!(xml, " x=\"{x:.6}\"").map_err(fmt_error)?;
        }
        if let Some(y) = styled.offset_y {
            write!(xml, " y=\"{y:.6}\"").map_err(fmt_error)?;
        }
        xml.push_str("/>");
    }
    write!(xml, "<style>{}</style>", text_style_name(&styled.style)).map_err(fmt_error)?;
    write!(xml, "<text>{}</text></{element}>", escape(&styled.text)).map_err(fmt_error)
}

fn write_note(
    xml: &mut String,
    note: &Note,
    melisma: Option<acorde_core::MeasureLength>,
    marks: Option<&SpanMarks>,
    (staff_in_part, middle_step): (usize, i16),
    (transpose, percussion_key): (i8, Option<u8>),
    tie_context: (
        (usize, usize, usize, f64),
        &std::collections::HashMap<TieNoteKey, TieLocations>,
    ),
) -> Result<(), Error> {
    let (note_position, tie_locations) = tie_context;
    // A fermata is its own element before the chord or rest it sits over.
    if note
        .articulations
        .iter()
        .any(|articulation| matches!(articulation, Articulation::Fermata))
    {
        xml.push_str(if note.fermata_inverted {
            "<Fermata><subtype>fermataBelow</subtype></Fermata>"
        } else {
            "<Fermata><subtype>fermataAbove</subtype></Fermata>"
        });
    }
    let visible = if note.hidden {
        "<visible>0</visible>"
    } else {
        ""
    };
    if note.is_rest {
        write!(
            xml,
            "<Rest>{visible}{}<durationType>{}</durationType>{}</Rest>",
            rest_offset(note, middle_step),
            duration_name(&note.duration),
            dots(note.dot_count)
        )
        .map_err(fmt_error)?;
        return Ok(());
    }
    if note.pitches.is_empty() {
        return Ok(());
    }
    if let Some(chord) = &note.chord_symbol {
        // MuseScore stores the root (and bass) as a tonal pitch class and the rest as a name.
        let text = chord.display_text();
        let name = text
            .strip_prefix(chord.root.as_str())
            .unwrap_or(&text)
            .split('/')
            .next()
            .unwrap_or_default();
        match spelled_tpc(&chord.root) {
            Some(root) => {
                write!(
                    xml,
                    "<Harmony><harmonyInfo><name>{}</name><root>{root}</root>",
                    escape(name)
                )
                .map_err(fmt_error)?;
                if let Some(bass) = chord.bass.as_deref().and_then(spelled_tpc) {
                    write!(xml, "<bass>{bass}</bass>").map_err(fmt_error)?;
                }
                xml.push_str("</harmonyInfo></Harmony>");
            }
            None => write!(
                xml,
                "<Harmony><harmonyInfo><name>{}</name></harmonyInfo></Harmony>",
                escape(&text)
            )
            .map_err(fmt_error)?,
        }
    }
    if let Some(dynamic) = &note.dynamic {
        write!(
            xml,
            "<Dynamic><subtype>{}</subtype><velocity>{}</velocity></Dynamic>",
            dynamic.to_musicxml_str(),
            dynamic.to_velocity()
        )
        .map_err(fmt_error)?;
    }
    write!(
        xml,
        "<Chord><durationType>{}</durationType>{}",
        duration_name(&note.duration),
        dots(note.dot_count)
    )
    .map_err(fmt_error)?;
    // A cross-staff chord moves by a signed staff count within its part.
    if let Some(cross) = &note.cross_staff
        && cross.target_voice.is_none()
        && cross.target_staff != staff_in_part
    {
        let target = i64::try_from(cross.target_staff).unwrap_or(i64::MAX);
        let current = i64::try_from(staff_in_part).unwrap_or(0);
        write!(xml, "<staffMove>{}</staffMove>", target - current).map_err(fmt_error)?;
    }
    if note.is_grace {
        // A slashed grace note is an acciaccatura, an unslashed one an appoggiatura.
        xml.push_str(if note.grace_slash {
            "<acciaccatura/>"
        } else {
            "<appoggiatura/>"
        });
    }
    if let Some(stem_up) = note.stem_up {
        write!(
            xml,
            "<stemDirection>{}</stemDirection>",
            if stem_up { "up" } else { "down" }
        )
        .map_err(fmt_error)?;
    }
    if note.explicit_unbeamed && note.beam == BeamState::None {
        xml.push_str("<BeamMode>no</BeamMode>");
    } else if let Some(mode) = beam_mode(note.beam) {
        write!(xml, "<BeamMode>{mode}</BeamMode>").map_err(fmt_error)?;
    }
    xml.push_str(marks.map_or("", |marks| marks.inside.as_str()));
    if let Some(arpeggiate) = note.arpeggiate {
        write!(
            xml,
            "<Arpeggio><subtype>{}</subtype></Arpeggio>",
            if arpeggiate { "Up" } else { "Down" }
        )
        .map_err(fmt_error)?;
    }
    for (pitch_index, pitch) in note.pitches.iter().enumerate() {
        if let Some(key) = percussion_key {
            write!(
                xml,
                "<Note><pitch>{key}</pitch><tpc>{}</tpc>",
                pitch_tpc(&Pitch::from_midi(key, false))
            )
            .map_err(fmt_error)?;
        } else if transpose == 0 {
            write!(
                xml,
                "<Note><pitch>{}</pitch><tpc>{}</tpc>",
                pitch.to_midi().clamp(0, 127),
                pitch_tpc(pitch)
            )
            .map_err(fmt_error)?;
        } else {
            // MuseScore stores concert pitch, with the written spelling in `tpc2`.
            let concert = transpose_pitch(pitch, transpose);
            write!(
                xml,
                "<Note><pitch>{}</pitch><tpc>{}</tpc><tpc2>{}</tpc2>",
                concert.to_midi().clamp(0, 127),
                pitch_tpc(&concert),
                pitch_tpc(pitch)
            )
            .map_err(fmt_error)?;
        }
        if note.note_head != NoteHead::Normal {
            write!(xml, "<head>{}</head>", note_head_name(&note.note_head)).map_err(fmt_error)?;
        }
        if note.is_parenthesized(pitch_index) {
            xml.push_str("<ghost>1</ghost>");
        }
        let display = note.accidental_display(pitch_index);
        if let Some(subtype) = microtone_subtype(pitch.microtone_cents) {
            write!(xml, "<Accidental>").map_err(fmt_error)?;
            write_accidental_role(xml, display)?;
            write!(xml, "<subtype>{subtype}</subtype></Accidental>").map_err(fmt_error)?;
        } else if display != AccidentalDisplay::Auto {
            // A requested accidental: placed by the user, in brackets when parenthesized.
            write!(xml, "<Accidental>").map_err(fmt_error)?;
            write_accidental_role(xml, display)?;
            write!(
                xml,
                "<subtype>{}</subtype></Accidental>",
                match pitch.alter {
                    ..=-2 => "accidentalDoubleFlat",
                    -1 => "accidentalFlat",
                    0 => "accidentalNatural",
                    1 => "accidentalSharp",
                    _ => "accidentalDoubleSharp",
                }
            )
            .map_err(fmt_error)?;
        }
        if let Some(position) = note
            .tab_positions
            .get(pitch_index)
            .or(note.tab_position.as_ref())
        {
            write!(
                xml,
                "<string>{}</string><fret>{}</fret>",
                position.string, position.fret
            )
            .map_err(fmt_error)?;
        }
        // Each note's own fingering; a single note (or a chord without per-note fingerings)
        // carries the note's list on its first note.
        let own: Vec<u8> = if note.pitches.len() > 1 && !note.pitch_fingerings.is_empty() {
            note.pitch_fingering(pitch_index).into_iter().collect()
        } else if pitch_index == 0 {
            if note.fingerings.is_empty() {
                note.fingering.into_iter().collect()
            } else {
                note.fingerings.clone()
            }
        } else {
            Vec::new()
        };
        for fingering in own {
            write!(xml, "<Fingering><text>{fingering}</text></Fingering>").map_err(fmt_error)?;
        }
        match note.guitar_technique {
            Some(acorde_core::GuitarTechnique::Bend) => xml.push_str("<Bend/>"),
            Some(acorde_core::GuitarTechnique::Slide) => xml.push_str("<Slide/>"),
            Some(acorde_core::GuitarTechnique::HammerOn) => xml.push_str("<HammerOn/>"),
            Some(acorde_core::GuitarTechnique::PullOff) => xml.push_str("<PullOff/>"),
            None => {}
            Some(_) => {}
        }
        let (tie_start, tie_end) = (
            note.pitch_tie_start(pitch_index),
            note.pitch_tie_end(pitch_index),
        );
        if pitch_index == 0 {
            xml.push_str(marks.map_or("", |marks| marks.note.as_str()));
        }
        if note.pitch_incoming_partial_ties.get(pitch_index) == Some(&true) {
            xml.push_str("<PartialTie><partialSpannerDirection>incoming</partialSpannerDirection></PartialTie>");
        }
        let (measure, voice, index, beats) = note_position;
        let locations = tie_locations.get(&(measure, voice, index, pitch_index));
        if tie_end {
            xml.push_str("<Spanner type=\"Tie\">");
            if let Some(location) = note
                .pitch_tie_sources
                .get(pitch_index)
                .and_then(Option::as_ref)
            {
                xml.push_str("<prev><location>");
                for (name, value) in [
                    ("staves", &location.invalid_staves),
                    ("voices", &location.invalid_voices),
                    ("measures", &location.invalid_measures),
                ] {
                    if let Some(value) = value {
                        write!(xml, "<{name}>{}</{name}>", escape(value)).map_err(fmt_error)?;
                    }
                }
                if location.staves != 0 {
                    write!(xml, "<staves>{}</staves>", location.staves).map_err(fmt_error)?;
                }
                if location.voices != 0 {
                    write!(xml, "<voices>{}</voices>", location.voices).map_err(fmt_error)?;
                }
                if location.measures != 0 {
                    write!(xml, "<measures>{}</measures>", location.measures).map_err(fmt_error)?;
                }
                if let Some(fractions) = &location.fractions {
                    write!(xml, "<fractions>{}</fractions>", escape(fractions))
                        .map_err(fmt_error)?;
                }
                xml.push_str("</location></prev>");
            } else if let Some(previous) = locations.and_then(|tie| tie.previous) {
                write!(
                    xml,
                    "<prev>{}</prev>",
                    mscx_location((measure, beats), previous)
                )
                .map_err(fmt_error)?;
            } else {
                xml.push_str("<prev/>");
            }
            xml.push_str("</Spanner>");
        }
        if tie_start {
            xml.push_str("<Spanner type=\"Tie\">");
            if let Some(next) = locations.and_then(|tie| tie.next) {
                write!(
                    xml,
                    "<Tie/><next>{}</next>",
                    mscx_location((measure, beats), next)
                )
                .map_err(fmt_error)?;
            } else {
                xml.push_str("<next/>");
            }
            xml.push_str("</Spanner>");
        }
        xml.push_str(visible);
        xml.push_str("</Note>");
    }
    // MuseScore hides a chord by hiding each of its notes and its stem.
    if note.hidden {
        xml.push_str("<Stem><visible>0</visible></Stem>");
    }
    let detached_legato = note.detached_legato
        && note.articulations.contains(&Articulation::Staccato)
        && note.articulations.contains(&Articulation::Tenuto);
    if detached_legato {
        xml.push_str("<Articulation><subtype>articTenutoStaccatoAbove</subtype></Articulation>");
    }
    for articulation in &note.articulations {
        match articulation {
            Articulation::Staccato | Articulation::Tenuto if detached_legato => {}
            Articulation::Marcato if note.marcato_down => {
                xml.push_str("<Articulation><subtype>articMarcatoBelow</subtype></Articulation>");
            }
            Articulation::Tremolo(level) => {
                write!(
                    xml,
                    "<Tremolo><subtype>{}{}</subtype></Tremolo>",
                    if note.tremolo_pair.is_some() {
                        "c"
                    } else {
                        "r"
                    },
                    1u32 << (level.min(&8) + 2)
                )
                .map_err(fmt_error)?;
            }
            // A trill line draws its own "tr".
            Articulation::Trill if marks.is_some_and(|marks| marks.trill_line) => {}
            articulation => {
                if let Some(subtype) = articulation_subtype(articulation) {
                    write!(
                        xml,
                        "<Articulation><subtype>{subtype}</subtype></Articulation>"
                    )
                    .map_err(fmt_error)?;
                }
            }
        }
    }
    if let Some(lyric) = &note.lyric {
        let ticks = melisma.map_or_else(String::new, |length| {
            format!(
                "<ticks_f>{}/{}</ticks_f>",
                length.numerator, length.denominator
            )
        });
        write!(
            xml,
            "<Lyrics><syllabic>{}</syllabic>{ticks}<text>{}</text></Lyrics>",
            escape(&lyric.syllabic),
            escape(&lyric.text)
        )
        .map_err(fmt_error)?;
    }
    for entry in &note.additional_lyrics {
        // MuseScore numbers verses from zero in `<no>`.
        write!(
            xml,
            "<Lyrics><no>{}</no><syllabic>{}</syllabic><text>{}</text></Lyrics>",
            entry.verse - 1,
            escape(&entry.lyric.syllabic),
            escape(&entry.lyric.text)
        )
        .map_err(fmt_error)?;
    }
    for articulation in &note.articulations {
        let subtype = match articulation {
            Articulation::Falloff => 1,
            Articulation::Doit => 2,
            Articulation::Plop => 3,
            Articulation::Scoop => 4,
            _ => continue,
        };
        write!(xml, "<ChordLine><subtype>{subtype}</subtype></ChordLine>").map_err(fmt_error)?;
    }
    xml.push_str("</Chord>");
    // Breath marks and caesuras follow the chord they come after.
    for articulation in &note.articulations {
        let symbol = match articulation {
            Articulation::BreathMark => "breathMarkComma",
            Articulation::Caesura => "caesura",
            _ => continue,
        };
        write!(xml, "<Breath><symbol>{symbol}</symbol></Breath>").map_err(fmt_error)?;
    }
    Ok(())
}

fn duration_name(duration: &Duration) -> &'static str {
    match duration {
        Duration::Longa => "longa",
        Duration::Breve => "breve",
        Duration::Whole => "whole",
        Duration::Half => "half",
        Duration::Quarter => "quarter",
        Duration::Eighth => "eighth",
        Duration::Sixteenth => "16th",
        Duration::ThirtySecond => "32nd",
        Duration::SixtyFourth => "64th",
        Duration::HundredTwentyEighth => "128th",
        _ => "quarter",
    }
}

fn dots(count: u8) -> String {
    if count == 0 {
        String::new()
    } else {
        format!("<dots>{count}</dots>")
    }
}

fn clef_name(clef: &Clef) -> &'static str {
    match clef {
        Clef::Treble => "G",
        Clef::Bass => "F",
        // MuseScore names C clefs by line: C3 alto, C4 tenor.
        Clef::Alto => "C3",
        Clef::Tenor => "C4",
        Clef::Percussion => "PERC",
        Clef::Treble8vb => "G8vb",
        Clef::Treble8va => "G8va",
        Clef::Bass8vb => "F8vb",
        Clef::Bass8va => "F8va",
        Clef::Soprano => "C1",
        Clef::MezzoSoprano => "C2",
        Clef::Baritone => "C5",
        Clef::AbcMiddle { base, .. } => clef_name(base),
        _ => "G",
    }
}

fn text_style_name(style: &acorde_core::TextStyle) -> &'static str {
    match style {
        acorde_core::TextStyle::ChordSymbol => "ChordSymbol",
        acorde_core::TextStyle::RehearsalMark => "RehearsalMark",
        acorde_core::TextStyle::Technique => "Technique",
        acorde_core::TextStyle::Expression => "Expression",
        acorde_core::TextStyle::Lyrics => "Lyrics",
        acorde_core::TextStyle::FiguredBass => "FiguredBass",
        acorde_core::TextStyle::Generic => "Expression",
        _ => "Expression",
    }
}

/// Tonal pitch class of a spelled note name ("C", "F#", "Bb").
fn spelled_tpc(name: &str) -> Option<i32> {
    let mut chars = name.trim().chars();
    let step = Step::from_char(chars.next()?.to_ascii_uppercase())?;
    let alter: i32 = chars
        .map(|accidental| match accidental {
            '#' | '♯' => Some(1),
            'b' | '♭' => Some(-1),
            _ => None,
        })
        .sum::<Option<i32>>()?;
    Some(pitch_tpc(&Pitch::with_alter(step, 4, alter as i8)))
}

fn pitch_tpc(pitch: &Pitch) -> i32 {
    let natural = match pitch.step {
        Step::F => 13,
        Step::C => 14,
        Step::G => 15,
        Step::D => 16,
        Step::A => 17,
        Step::E => 18,
        Step::B => 19,
    };
    natural + i32::from(pitch.alter) * 7
}

/// Letter steps of a transposition of `semitones` (a major second is one step, a perfect fifth
/// four), the usual spelling of each interval class.
fn transpose_steps(semitones: i8) -> i32 {
    const STEPS: [i32; 12] = [0, 1, 1, 2, 2, 3, 3, 4, 5, 5, 6, 6];
    let semitones = i32::from(semitones);
    let octaves = semitones / 12;
    let rest = semitones % 12;
    octaves * 7 + rest.signum() * STEPS[rest.unsigned_abs() as usize]
}

/// `pitch` moved by `semitones`, spelled a letter distance of [`transpose_steps`] away.
fn transpose_pitch(pitch: &Pitch, semitones: i8) -> Pitch {
    const STEPS: [Step; 7] = [
        Step::C,
        Step::D,
        Step::E,
        Step::F,
        Step::G,
        Step::A,
        Step::B,
    ];
    let index = STEPS
        .iter()
        .position(|step| *step == pitch.step)
        .unwrap_or(0) as i32;
    let target = i32::from(pitch.octave) * 7 + index + transpose_steps(semitones);
    let step = STEPS[target.rem_euclid(7) as usize].clone();
    let octave = target.div_euclid(7) as i8;
    let natural = Pitch::new(step.clone(), octave).to_midi();
    let wanted = pitch.to_midi() + i16::from(semitones);
    let alter = (wanted - natural).clamp(-2, 2) as i8;
    Pitch::with_microtone(step, octave, alter, pitch.microtone_cents)
}

fn microtone_subtype(cents: i16) -> Option<&'static str> {
    match cents {
        50 => Some("quarter-sharp"),
        -50 => Some("quarter-flat"),
        _ => None,
    }
}

fn articulation_subtype(articulation: &Articulation) -> Option<&'static str> {
    match articulation {
        Articulation::Staccato => Some("articStaccatoAbove"),
        Articulation::Staccatissimo => Some("articStaccatissimoAbove"),
        Articulation::Accent => Some("articAccentAbove"),
        Articulation::Tenuto => Some("articTenutoAbove"),
        Articulation::Marcato => Some("articMarcatoAbove"),
        Articulation::Trill => Some("ornamentTrill"),
        Articulation::Mordent => Some("ornamentMordent"),
        Articulation::InvertedMordent => Some("ornamentShortTrill"),
        Articulation::Turn => Some("ornamentTurn"),
        Articulation::InvertedTurn => Some("ornamentTurnInverted"),
        // MuseScore 3 has no tapping or single-note vibrato articulation.
        // Written as `<ChordLine>` instead.
        Articulation::Tap
        | Articulation::LeftHandTap
        | Articulation::Vibrato
        | Articulation::Scoop
        | Articulation::Plop
        | Articulation::Doit
        | Articulation::Falloff => None,
        Articulation::Tremolo(_)
        | Articulation::Fermata
        | Articulation::Shake
        | Articulation::BreathMark
        | Articulation::Caesura => None,
        Articulation::UpBow => Some("stringsUpBow"),
        Articulation::DownBow => Some("stringsDownBow"),
        Articulation::Harmonic => Some("stringsHarmonic"),
        Articulation::OpenString => Some("brassMuteOpen"),
        Articulation::Stopped => Some("brassMuteClosed"),
        Articulation::SnapPizzicato => Some("pluckedSnapPizzicatoAbove"),
        _ => None,
    }
}

fn note_head_name(note_head: &NoteHead) -> &'static str {
    match note_head {
        NoteHead::Normal => "normal",
        NoteHead::Diamond => "diamond",
        NoteHead::X => "cross",
        NoteHead::Slash => "slash",
        NoteHead::Cross => "plus",
        NoteHead::Triangle => "triangle",
        _ => "normal",
    }
}

fn beam_mode(beam: BeamState) -> Option<&'static str> {
    match beam {
        BeamState::None => None,
        BeamState::Begin => Some("begin"),
        BeamState::Continue => Some("continue"),
        BeamState::End => Some("end"),
        BeamState::BeginEnd | BeamState::BackwardHook | BeamState::ForwardHook => None,
        _ => None,
    }
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// MuseScore's accidental role: `<role>1` (placed by the user) for every requested accidental,
/// with `<bracket>1` (parentheses) when it is parenthesized.
fn write_accidental_role(xml: &mut String, display: AccidentalDisplay) -> Result<(), Error> {
    match display {
        AccidentalDisplay::Auto => Ok(()),
        AccidentalDisplay::Parenthesized => {
            write!(xml, "<bracket>1</bracket><role>1</role>").map_err(fmt_error)
        }
        AccidentalDisplay::Explicit
        | AccidentalDisplay::Cautionary
        | AccidentalDisplay::Editorial => write!(xml, "<role>1</role>").map_err(fmt_error),
        _ => write!(xml, "<role>1</role>").map_err(fmt_error),
    }
}

/// A navigation mark as MuseScore's `<Marker>` (segno, coda, fine, to coda) or `<Jump>`
/// (D.C./D.S. with where it plays until and continues). Unknown marks write nothing.
fn mscx_navigation(mark: &str) -> String {
    let marker = |label: &str, text: &str| {
        format!(
            "<Marker><style>Repeat Text Left</style><text>{text}</text><label>{label}</label></Marker>"
        )
    };
    let jump = |text: &str, to: &str, until: &str, continue_at: &str| {
        format!(
            "<Jump><style>Repeat Text Right</style><text>{text}</text><jumpTo>{to}</jumpTo><playUntil>{until}</playUntil><continueAt>{continue_at}</continueAt></Jump>"
        )
    };
    match mark {
        "Segno" => marker("segno", "<sym>segno</sym>"),
        "Coda" => marker("codab", "<sym>coda</sym>"),
        "Fine" => marker("fine", "Fine"),
        "ToCoda" => marker("coda", "To Coda"),
        "DaCapo" => jump("D.C.", "start", "end", ""),
        "DaCapoAlFine" => jump("D.C. al Fine", "start", "fine", ""),
        "DaCapoAlCoda" => jump("D.C. al Coda", "start", "coda", "codab"),
        "DalSegno" => jump("D.S.", "segno", "end", ""),
        "DalSegnoAlFine" => jump("D.S. al Fine", "segno", "fine", ""),
        "DalSegnoAlCoda" => jump("D.S. al Coda", "segno", "coda", "codab"),
        _ => String::new(),
    }
}

fn fmt_error(_: std::fmt::Error) -> Error {
    Error::Xml("MSCX serialization formatting failed".to_string())
}

/// MuseScore moves a rest from the middle line by an offset in staff spaces, downward
/// positive; a staff step is half a space.
fn rest_offset(note: &Note, middle_step: i16) -> String {
    let Some(display) = &note.rest_display else {
        return String::new();
    };
    let steps = diatonic_step(display) - middle_step;
    if steps == 0 {
        return String::new();
    }
    format!("<offset x=\"0\" y=\"{}\"/>", -f64::from(steps) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{Barline, Part, Score};
    use std::io::Read;

    #[test]
    fn mscx_and_mscz_round_trip_the_canonical_subset() {
        let mut score = Score::default();
        score.parts.clear();
        score.metadata.title = "Title".to_string();
        score.metadata.composer = "Composer".to_string();
        score.metadata.lyricist = "Lyricist".to_string();
        score.metadata.copyright = "Copyright".to_string();
        score.metadata.work_number = "Op. 1".to_string();
        score.metadata.movement_title = "Movement".to_string();
        let mut part = Part::new("Export & Test", "ET");
        part.midi_channel = 7;
        let mut staff = Staff::new(Clef::Treble);
        staff.measures.push(acorde_core::Measure::empty(4, 4));
        staff.measures[0].barline_right = Barline::RepeatEnd;
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        note.stem_up = Some(false);
        note.note_head = NoteHead::Diamond;
        note.beam = BeamState::Begin;
        note.tie_start = true;
        note.tie_end = true;
        staff.measures[0].voices[0][0] = note;
        part.staves.push(staff);
        score.parts.push(part);

        let mscx = serialize_mscx(&score).expect("MSCX serializes");
        let restored = super::super::parse_mscx(&mscx).expect("MSCX reparses");
        assert_eq!(restored.parts[0].name, "Export & Test");
        assert_eq!(restored.parts[0].short_name, "ET");
        assert_eq!(restored.parts[0].midi_channel, 7);
        assert_eq!(restored.metadata.title, score.metadata.title);
        assert_eq!(restored.metadata.composer, score.metadata.composer);
        assert_eq!(restored.metadata.lyricist, score.metadata.lyricist);
        assert_eq!(restored.metadata.copyright, score.metadata.copyright);
        assert_eq!(restored.metadata.work_number, score.metadata.work_number);
        assert_eq!(
            restored.metadata.movement_title,
            score.metadata.movement_title
        );
        assert_eq!(
            restored.parts[0].staves[0].measures[0].voices[0][0].stem_up,
            Some(false)
        );
        assert_eq!(
            restored.parts[0].staves[0].measures[0].voices[0][0].note_head,
            NoteHead::Diamond
        );
        assert_eq!(
            restored.parts[0].staves[0].measures[0].voices[0][0].beam,
            BeamState::Begin
        );
        assert!(restored.parts[0].staves[0].measures[0].voices[0][0].tie_start);
        assert!(restored.parts[0].staves[0].measures[0].voices[0][0].tie_end);
        assert_eq!(restored.parts[0].staves[0].measures[0].voices[0].len(), 1);
        let mscz = serialize_mscz(&score).expect("MSCZ serializes");
        let mut archive = zip::ZipArchive::new(Cursor::new(&mscz)).expect("valid MSCZ archive");
        assert!(archive.by_name(MSCZ_SCORE_ENTRY).is_ok());
        let mut container = String::new();
        archive
            .by_name(MSCZ_CONTAINER_ENTRY)
            .expect("Open Container index")
            .read_to_string(&mut container)
            .expect("read Open Container index");
        assert!(container.contains(r#"<rootfile full-path="score.mscx""#));
        let restored_archive = super::super::parse_mscz(&mscz).expect("MSCZ reparses");
        assert_eq!(restored_archive.parts[0].name, "Export & Test");
    }

    #[test]
    fn pickup_measure_zero_round_trips_through_mscz() {
        let mut score = Score::new("pickup", 120, 4, 4, 0, 2);
        let staff = &mut score.parts[0].staves[0];
        staff.measures[0].number = 0;
        staff.measures[0].actual_length = acorde_core::MeasureLength::from_beats(1.0);
        staff.measures[0].voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
        staff.measures[1].number = 1;
        staff.measures[1].voices[0] = vec![Note::new(Pitch::new(Step::D, 4), Duration::Whole)];

        let mscz = serialize_mscz(&score).expect("pickup serializes");
        let restored = super::super::parse_mscz(&mscz).expect("pickup reparses");
        let measures = &restored.parts[0].staves[0].measures;
        assert_eq!(
            measures
                .iter()
                .map(|measure| measure.number)
                .collect::<Vec<_>>(),
            [0, 1]
        );
        assert_eq!(
            measures[0].actual_length,
            score.parts[0].staves[0].measures[0].actual_length
        );
    }

    #[test]
    fn partial_chord_ties_round_trip_per_note() {
        let mut score = Score::new("ties", 120, 4, 4, 0, 1);
        let mut chord = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
        chord.pitches.push(Pitch::new(Step::E, 4));
        chord.set_pitch_ties(&[false, true], &[false, false]);
        score.parts[0].staves[0].measures[0].voices[0] = vec![chord];
        let mscx = serialize_mscx(&score).expect("MSCX serializes");
        assert_eq!(mscx.matches("<Spanner type=\"Tie\">").count(), 1);
        let restored = super::super::parse_mscx(&mscx).expect("MSCX reparses");
        let chord = &restored.parts[0].staves[0].measures[0].voices[0][0];
        assert_eq!(chord.pitch_tie_starts, vec![false, true]);
    }

    #[test]
    fn supported_quarter_tone_accidentals_round_trip_without_export_loss() {
        let mut score = Score::default();
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        note.pitches[0].microtone_cents = 50;
        score.parts[0].staves[0].measures[0].voices[0].clear();
        score.parts[0].staves[0].measures[0].voices[0].push(note);
        let report = crate::serialize_mscx_with_report(&score).expect("report serializes");
        assert!(!report.diagnostics.iter().any(|diagnostic| {
            diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/note/1"))
        }));
        let restored = super::super::parse_mscx(&report.output).expect("MSCX reparses");
        assert_eq!(
            restored.parts[0].staves[0].measures[0].voices[0][0].pitches[0].microtone_cents,
            50
        );
    }

    #[test]
    fn offset_staff_text_round_trips_through_mscx() {
        let mut score = Score::default();
        let styled = {
            let mut value = acorde_core::StyledText::new(
                acorde_core::TextStyle::Expression,
                "Chorus".to_string(),
            );
            value.offset_x = Some(-1.5);
            value.offset_y = Some(2.25);
            value
        };
        score.parts[0].staves[0].measures[0]
            .texts
            .push(styled.clone());

        let output = serialize_mscx(&score).expect("MSCX serializes");
        let restored = super::super::parse_mscx(&output).expect("MSCX reparses");
        assert_eq!(restored.parts[0].staves[0].measures[0].texts, vec![styled]);
    }

    #[test]
    fn measure_text_styles_round_trip_through_mscx() {
        let mut score = Score::default();
        let texts = vec![
            acorde_core::StyledText::new(acorde_core::TextStyle::Lyrics, "la".to_string()),
            acorde_core::StyledText::new(acorde_core::TextStyle::FiguredBass, "6".to_string()),
        ];
        score.parts[0].staves[0].measures[0].texts = texts.clone();

        let output = serialize_mscx(&score).expect("MSCX serializes");
        let restored = super::super::parse_mscx(&output).expect("MSCX reparses");
        assert_eq!(restored.parts[0].staves[0].measures[0].texts, texts);
    }

    #[test]
    fn score_level_text_round_trips_through_mscx_vbox() {
        let score = {
            let mut value = Score::default();
            value.texts = vec![acorde_core::StyledText::new(
                acorde_core::TextStyle::Expression,
                "Title".to_string(),
            )];
            value
        };

        let output = serialize_mscx(&score).expect("MSCX serializes");
        let restored = super::super::parse_mscx(&output).expect("MSCX reparses");
        assert_eq!(restored.texts, score.texts);
    }

    #[test]
    fn dynamics_round_trip_as_musescore_measure_events() {
        let mut score = Score::default();
        score.parts[0].staves[0].measures[0].voices[0].clear();
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        note.dynamic = Some(acorde_core::Dynamic::Mf);
        score.parts[0].staves[0].measures[0].voices[0].push(note);
        let report = crate::serialize_mscx_with_report(&score).expect("report serializes");
        assert!(!report.diagnostics.iter().any(|diagnostic| {
            diagnostic
                .loss_reason
                .as_deref()
                .is_some_and(|reason| reason.contains("dynamic"))
        }));
        let restored = super::super::parse_mscx(&report.output).expect("MSCX reparses");
        assert_eq!(
            restored.parts[0].staves[0].measures[0].voices[0][0].dynamic,
            Some(acorde_core::Dynamic::Mf)
        );
    }

    #[test]
    fn common_articulations_round_trip_as_musescore_chord_elements() {
        let mut score = Score::default();
        score.parts[0].staves[0].measures[0].voices[0].clear();
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        note.articulations = vec![Articulation::Staccato, Articulation::Accent];
        score.parts[0].staves[0].measures[0].voices[0].push(note);
        let report = crate::serialize_mscx_with_report(&score).expect("report serializes");
        assert!(!report.diagnostics.iter().any(|diagnostic| {
            diagnostic
                .loss_reason
                .as_deref()
                .is_some_and(|reason| reason.contains("articulation"))
        }));
        let restored = super::super::parse_mscx(&report.output).expect("MSCX reparses");
        assert_eq!(
            restored.parts[0].staves[0].measures[0].voices[0][0].articulations,
            vec![Articulation::Staccato, Articulation::Accent]
        );
    }

    #[test]
    fn export_loss_diagnostics_locate_fields_outside_the_canonical_subset() {
        let mut score = Score::default();
        score.metadata.composer = "Composer".to_string();
        score.parts[0].short_name = "Pno.".to_string();
        score.parts[0].staves[0].transpose_semitones = 12;
        score.parts[0].staves[0].measures[0].rehearsal = Some("A".to_string());
        score.parts[0].staves[0].measures[0].expression_text = Some("dolce".to_string());
        score.parts[0].staves[0].measures[0].tempo_text = Some("Allegro".to_string());
        let report = crate::serialize_mscx_with_report(&score).expect("report serializes");
        let located = |path: &str| {
            report
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.source_location.as_deref() == Some(path))
        };
        assert!(!located("/score/metadata/composer"));
        // Transposition and rehearsal marks are written now.
        assert!(!located("/score/part/1/staff/1/transpose-semitones"));
        assert!(!located("/score/part/1/staff/1/measure/1/rehearsal"));
        assert!(!located("/score/part/1/staff/1/measure/1/expression-text"));
        assert!(located("/score/part/1/staff/1/measure/1/tempo-text"));
    }
}

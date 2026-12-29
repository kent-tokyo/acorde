mod staff;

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
mod names;
use names::*;
mod note;
use note::*;
mod spans;
use spans::*;
mod loss;
pub use loss::export_loss_diagnostics;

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
    let multi_rests = score
        .parts
        .iter()
        .flat_map(|part| part.staves.iter())
        .flat_map(|staff| staff.measures.iter())
        .any(|measure| measure.multi_rest_count.is_some());
    // MuseScore hides a lone instrument's name unless the style says otherwise.
    let names_lone_part = matches!(score.parts.as_slice(), [part] if !part.name_hidden);
    if multi_rests || names_lone_part {
        xml.push_str("<Style>");
        if multi_rests {
            xml.push_str("<createMultiMeasureRests>1</createMultiMeasureRests>");
        }
        if names_lone_part {
            xml.push_str(
                "<hideInstrumentNameIfOneInstrument>0</hideInstrumentNameIfOneInstrument>",
            );
        }
        xml.push_str("</Style>");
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
    let title_frame = if id == 1 {
        title_frame_texts(&score.metadata)
    } else {
        Vec::new()
    };
    if !score_texts.is_empty() || !title_frame.is_empty() {
        xml.push_str("<VBox>");
        for (style, text) in title_frame {
            write!(
                xml,
                "<Text><style>{style}</style><text>{}</text></Text>",
                escape(text)
            )
            .map_err(fmt_error)?;
        }
        for styled in score_texts {
            write_styled_text(xml, styled)?;
        }
        xml.push_str("</VBox>");
    }
    staff::write_staff_type(xml, staff)?;
    let mut clef_in_effect = staff.clef.clone();
    for (measure_index, measure) in staff.measures.iter().enumerate() {
        staff::open_measure(xml, measure, measure_index)?;
        if let Some(time) = &measure.time_sig {
            running_time = time.clone();
        }
        staff::write_repeats(xml, measure)?;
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
        staff::write_volta_start(xml, staff, &volta_spans, measure_index)?;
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
        staff::write_signatures(
            xml,
            measure,
            measure_index,
            id,
            default_time,
            score,
            &mut clef_in_effect,
            (bar_numerator, bar_denominator),
        )?;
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
        let is_last = measure_index + 1 == staff.measures.len();
        let first_voice_end = format!("{}</voice>", mscx_barline_markup(measure, is_last));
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
                staff::write_voice(
                    xml,
                    staff,
                    measure,
                    (measure_index, voice_index),
                    voice,
                    staff_in_part,
                    &clef_in_effect,
                    &span_marks,
                    &tie_locations,
                    (score, part_index),
                )?;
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
fn mscx_barline_markup(measure: &acorde_core::Measure, is_last: bool) -> String {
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
    } else if is_last {
        // Without it the reader, like MuseScore, ends the score with a final barline.
        "<BarLine><subtype>normal</subtype></BarLine>".to_string()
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

/// The title frame's texts, written only for a score that authored a printed title.
fn title_frame_texts(metadata: &acorde_core::ScoreMetadata) -> Vec<(&'static str, &str)> {
    if metadata.print_title.is_empty() && metadata.print_subtitle.is_empty() {
        return Vec::new();
    }
    [
        ("title", &metadata.print_title),
        ("subtitle", &metadata.print_subtitle),
        ("composer", &metadata.composer),
        ("poet", &metadata.lyricist),
    ]
    .into_iter()
    .filter(|(_, text)| !text.is_empty())
    .map(|(style, text)| (style, text.as_str()))
    .collect()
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

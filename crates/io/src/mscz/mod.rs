use crate::{Diagnostic, Error};
mod reader;
use acorde_core::HairpinKind;
use acorde_core::{
    AccidentalDisplay, Articulation, Barline, BeamState, ChordDegree, ChordSymbol, Clef, Duration,
    Dynamic, FiguredBassFigure, GuitarTechnique, KeySignature, Lyric, Measure, Note, NoteHead,
    Part, PartGroupSymbol, Pitch, Score, Staff, StaffGroup, StaffKind, Step, StyledText,
    TabPosition, TablatureConfig, TextStyle, TimeSignature, TimeSymbol, TupletInfo, VoltaBracket,
};
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use reader::*;
use std::collections::HashMap;
use std::collections::HashSet;

#[derive(Debug, Clone, Default)]
struct SlurLocation {
    voice_delta: i32,
    measure_delta: i32,
    beat_delta: f64,
    staff_delta: i32,
    placement: Option<String>,
    invalid: bool,
}

#[derive(Debug)]
struct CrossVoiceSlur {
    staff_id: usize,
    measure: usize,
    voice: usize,
    note: usize,
    location: SlurLocation,
}

/// Voice-level MuseScore line spanners mapped onto note-level start/end flags.
#[derive(Clone, Copy, PartialEq)]
enum MscxLineKind {
    HairPin,
    Pedal,
    Slur,
    Ottava,
    Trill,
    TextLine,
}

/// A MuseScore text line as read: where it starts and ends, and how it is drawn.
struct MscxTextLine {
    staff_id: usize,
    voice: usize,
    start: (usize, usize),
    end: Option<(usize, usize)>,
    dashed: bool,
    hooked: bool,
}

/// Map a MuseScore `<BarLine><subtype>` to a canonical right barline. `normal` and unknown
/// subtypes return `None` (unknown ones are reported by `loss_diagnostics`).
fn mscx_barline(subtype: &str) -> Option<Barline> {
    match subtype.trim() {
        "double" => Some(Barline::Double),
        "end" | "final" => Some(Barline::Final),
        "dashed" => Some(Barline::Dashed),
        "dotted" => Some(Barline::Dotted),
        _ => None,
    }
}

/// Parse MuseScore's measure `len` fraction (`"1/4"` = one quarter note).
fn parse_mscx_measure_len(value: &str) -> Option<acorde_core::MeasureLength> {
    let (numerator, denominator) = value.trim().split_once('/')?;
    let length = acorde_core::MeasureLength {
        numerator: numerator.trim().parse().ok()?,
        denominator: denominator.trim().parse().ok()?,
    };
    length.beats().map(|_| length)
}

/// Resolve MuseScore beam groups whose final `BeamMode` is implicit.
///
/// MuseScore commonly writes `begin`/`mid` on the leading chords of a beam and omits the
/// terminal mode on the last beamable chord. It also sometimes leaves the last chord as
/// `continue` when a longer value or a barline ends the group. Acorde stores explicit beam
/// states, so normalize those two encodings as the measure is finalized.
fn close_implicit_mscx_beam_groups(voices: &mut [Vec<Note>; 4]) {
    for voice in voices {
        let mut start = None;

        for index in 0..voice.len() {
            match voice[index].beam {
                BeamState::Begin => {
                    if let Some(previous_start) = start.take() {
                        close_open_mscx_beam_group(voice, previous_start, index.saturating_sub(1));
                    }
                    start = Some(index);
                }
                BeamState::Continue => {}
                BeamState::End => start = None,
                BeamState::None
                | BeamState::BeginEnd
                | BeamState::ForwardHook
                | BeamState::BackwardHook => {
                    if let Some(group_start) = start.take() {
                        if mscx_note_is_beamable(&voice[index]) && !voice[index].explicit_unbeamed {
                            // An omitted terminal BeamMode belongs to the open group.
                            voice[index].beam = BeamState::End;
                        } else {
                            // A trailing `continue` ends immediately before this longer note,
                            // rest, or other non-beamable event.
                            close_open_mscx_beam_group(voice, group_start, index.saturating_sub(1));
                        }
                    }
                }
                _ => {}
            }
        }

        if let Some(group_start) = start {
            let last = voice.len().saturating_sub(1);
            close_open_mscx_beam_group(voice, group_start, last);
        }
    }
}

fn mscx_note_is_beamable(note: &Note) -> bool {
    !note.is_rest
        && matches!(
            note.duration,
            Duration::Eighth
                | Duration::Sixteenth
                | Duration::ThirtySecond
                | Duration::SixtyFourth
                | Duration::HundredTwentyEighth
        )
}

fn close_open_mscx_beam_group(voice: &mut [Note], start: usize, last: usize) {
    if last > start {
        voice[last].beam = BeamState::End;
    }
}

mod serialize;
pub use serialize::{export_loss_diagnostics, serialize_mscx, serialize_mscz};

mod diagnostics;
pub use diagnostics::*;
mod assemble;
use assemble::*;

const MAX_ELEMENTS: usize = 500_000;
const MAX_MSCZ_COMPRESSED: usize = 64 * 1024 * 1024;
const MAX_MSCZ_ENTRIES: usize = 1024;
/// MuseScore elements outside the imported subset.
const MIN_HARMONY_TPC: i32 = 6;
const MAX_HARMONY_TPC: i32 = 26;

struct PartMeta {
    name: String,
    short_name: String,
    midi_program: u8,
    midi_channel: u8,
    named_channels: Vec<acorde_core::NamedInstrumentChannel>,
    percussion_instruments: Vec<acorde_core::PercussionInstrument>,
    staff_ids: Vec<Option<usize>>,
    staff_count: usize,
    default_clefs: Vec<Option<Clef>>,
    transpose: i8,
    staff_group_specs: Vec<StaffGroupSpec>,
}

struct StaffGroupSpec {
    symbol: PartGroupSymbol,
    span: usize,
    barlines_connect: bool,
}

struct StaffAssemblyData {
    tablature: HashMap<usize, TablatureConfig>,
    presentation_lines: HashMap<usize, u8>,
    transpose: HashMap<usize, i8>,
    order: Vec<usize>,
}

// ── Public API ────────────────────────────────────────────────────────────────

/// Parse a MuseScore .mscz ZIP file into a Score.
///
/// Supports MuseScore 3.x and 4.x formats. Notes, rests, key/time/clef signatures,
/// part names, MIDI program, tempo, repeat barlines, volta brackets, dynamics,
/// lyrics, slur starts, tablature staff metadata, string/fret positions, fingering, and basic
/// guitar techniques are extracted.
/// A signed fraction of a whole note, kept exact for MuseScore voice cursors.
type WholeFraction = (i128, i128);

/// Offsets at or below this size (1/960 of a whole note) are rounding left by
/// MuseScore's tuplet ticks, not rhythm.
fn whole_fraction_is_negligible((numerator, denominator): WholeFraction) -> bool {
    numerator.abs() * 960 <= denominator
}

fn whole_fraction_add(a: WholeFraction, b: WholeFraction) -> Result<WholeFraction, Error> {
    let overflow = || Error::Xml("MSCX voice location overflow".into());
    let numerator =
        a.0.checked_mul(b.1)
            .and_then(|left| {
                b.0.checked_mul(a.1)
                    .and_then(|right| left.checked_add(right))
            })
            .ok_or_else(overflow)?;
    let denominator = a.1.checked_mul(b.1).ok_or_else(overflow)?;
    let mut gcd = (numerator.abs(), denominator.abs());
    while gcd.1 != 0 {
        gcd = (gcd.1, gcd.0 % gcd.1);
    }
    let gcd = gcd.0.max(1);
    Ok((numerator / gcd, denominator / gcd))
}

/// The written length of a voice event, as MuseScore advances its cursor.
fn mscx_event_whole_fraction(note: &Note) -> Result<WholeFraction, Error> {
    if note.is_grace || note.is_cue {
        return Ok((0, 1));
    }
    let (numerator, denominator) = note.duration.as_fraction();
    let dots = u32::from(note.dot_count).min(8);
    let mut length = (
        i128::from(numerator) * ((1i128 << (dots + 1)) - 1),
        i128::from(denominator) * (1i128 << dots),
    );
    if let Some(tuplet) = &note.tuplet {
        length.0 *= i128::from(tuplet.normal_notes);
        length.1 *= i128::from(tuplet.actual_notes.max(1));
    }
    whole_fraction_add(length, (0, 1))
}

fn mscx_voice_whole_fraction(voice: &[Note]) -> Result<WholeFraction, Error> {
    voice.iter().try_fold((0, 1), |total, note| {
        whole_fraction_add(total, mscx_event_whole_fraction(note)?)
    })
}

/// Fill `voice` with hidden rests for a forward gap of `gap` whole notes.
fn append_mscx_gap(voice: &mut Vec<Note>, gap: WholeFraction) -> Result<(), Error> {
    if gap.0 <= 0 || whole_fraction_is_negligible(gap) {
        return Ok(());
    }
    let ticks =
        u32::try_from(gap.0 * 4).map_err(|_| Error::Xml("MSCX voice location overflow".into()))?;
    let divisions =
        u32::try_from(gap.1).map_err(|_| Error::Xml("MSCX voice location overflow".into()))?;
    crate::gap::append_gap_rests(voice, ticks, divisions)
}

/// MuseScore may move a voice's cursor back before a chord or rest, so that it
/// overlaps what the voice already holds (Liszt's cadenzas in the DCML corpus).
/// A voice here is one sequence, so once every voice of the bar is read, each
/// such event goes to a voice that has not reached its onset, padded with
/// hidden rests up to it. An event no voice can take is left out.
fn place_mscx_backward_events(
    voices: &mut [Vec<Note>; 4],
    mut events: Vec<(WholeFraction, Note)>,
) -> Result<(), Error> {
    if events.is_empty() {
        return Ok(());
    }
    events.sort_by(|a, b| {
        a.0.0
            .saturating_mul(b.0.1)
            .cmp(&b.0.0.saturating_mul(a.0.1))
    });
    let mut lengths = [(0, 1); 4];
    for (length, voice) in lengths.iter_mut().zip(voices.iter()) {
        *length = mscx_voice_whole_fraction(voice)?;
    }
    for (onset, note) in events {
        let mut gaps = [(0, 1); 4];
        for (gap, length) in gaps.iter_mut().zip(lengths) {
            *gap = whole_fraction_add(onset, (-length.0, length.1))?;
        }
        let exact = (0..4)
            .rev()
            .find(|&voice| whole_fraction_is_negligible(gaps[voice]));
        let Some(voice) = exact.or_else(|| (0..4).rev().find(|&voice| gaps[voice].0 > 0)) else {
            continue;
        };
        append_mscx_gap(&mut voices[voice], gaps[voice])?;
        let length = mscx_event_whole_fraction(&note)?;
        // A negligible gap gets no rest, so the voice simply grows by the event.
        let start = if whole_fraction_is_negligible(gaps[voice]) {
            lengths[voice]
        } else {
            onset
        };
        lengths[voice] = whole_fraction_add(start, length)?;
        voices[voice].push(note);
    }
    Ok(())
}

/// Move a backward cursor on by an event placed in another voice. Once it
/// reaches the voice's own end it is back in step; past the end, the voice
/// gets a hidden gap up to it.
fn advance_mscx_backward_cursor(
    main_voice: &mut Vec<Note>,
    offset: &mut WholeFraction,
    length: WholeFraction,
) -> Result<(), Error> {
    *offset = whole_fraction_add(*offset, length)?;
    if offset.0 >= 0 || whole_fraction_is_negligible(*offset) {
        append_mscx_gap(main_voice, *offset)?;
        *offset = (0, 1);
    }
    Ok(())
}

pub fn parse_mscz(data: &[u8]) -> Result<Score, Error> {
    let mscx = extract_mscx_bytes(data)?;
    parse_mscx(&mscx)
}

pub(crate) fn extract_mscx_bytes(data: &[u8]) -> Result<String, Error> {
    if data.len() < 4 {
        return Err(Error::Zip("data too short to be a ZIP file".into()));
    }
    if data.len() > MAX_MSCZ_COMPRESSED {
        return Err(Error::TooLarge(data.len()));
    }
    let cursor = std::io::Cursor::new(data);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| Error::Zip(e.to_string()))?;
    if archive.len() > MAX_MSCZ_ENTRIES {
        return Err(Error::Zip("too many MSCZ archive entries".into()));
    }
    let mut entry_names = HashSet::new();
    let total_uncompressed = (0..archive.len()).try_fold(0_u64, |total, index| {
        let entry = archive
            .by_index(index)
            .map_err(|e| Error::Zip(format!("failed to inspect MSCZ entry: {e}")))?;
        let name = entry
            .name()
            .map_err(|e| Error::Zip(format!("invalid MSCZ entry name: {e}")))?
            .into_owned();
        validate_archive_entry_path(&name)?;
        if !entry_names.insert(name.clone()) {
            return Err(Error::Zip(format!("duplicate MSCZ entry: '{name}'")));
        }
        total
            .checked_add(entry.size())
            .ok_or(Error::TooLarge(usize::MAX))
    })?;
    if total_uncompressed > MAX_MSCX_SIZE {
        return Err(Error::TooLarge(total_uncompressed as usize));
    }
    extract_mscx(&mut archive)
}

/// Elements the reader handles as empty elements, so `<a></a>` reads like `<a/>`.
const EMPTY_FORM_ELEMENTS: &[&str] = &[
    "Arpeggio",
    "Bend",
    "HammerOn",
    "PullOff",
    "Slide",
    "Staff",
    "Tremolo",
    "acciaccatura",
    "appoggiatura",
    "bracket",
    "channelSwitch",
    "endTuplet",
    "grace16",
    "grace32",
    "grace4",
    "grace64",
    "grace8",
    "next",
    "offset",
    "prev",
    "program",
    "startRepeat",
    "voice",
];

/// Parse a MuseScore 3.x/.4.x .mscx XML string into a Score.
pub fn parse_mscx(xml: &str) -> Result<Score, Error> {
    if xml.len() > MAX_MSCX_SIZE as usize {
        return Err(Error::TooLarge(xml.len()));
    }
    let mut reader = Reader::from_str(xml);
    // Preserve spaces split around entity references (for example `&amp;`) so text labels
    // survive canonical MSCX round-trips. Individual field consumers trim where appropriate.
    reader.config_mut().trim_text(false);
    let mut state = MscxReader::new();

    loop {
        match crate::xml_events::read_event(&mut reader, xml.as_bytes(), |name| {
            EMPTY_FORM_ELEMENTS.contains(&name)
        }) {
            Ok(Event::Eof) => break,
            Err(e) => return Err(Error::Xml(e.to_string())),
            Ok(Event::DocType(_)) => {
                return Err(Error::Xml("DOCTYPE declarations are not allowed".into()));
            }

            // ── Start events ──────────────────────────────────────────────────
            Ok(Event::Start(ref e)) => state.on_start(e)?,
            Ok(Event::End(ref e)) => state.on_end(e)?,
            Ok(Event::Empty(ref e)) => state.on_empty(e)?,
            Ok(Event::Text(ref e)) => state.on_text(e)?,
            Ok(Event::GeneralRef(ref e)) => state.on_reference(e)?,
            _ => {}
        }
    }
    state.finish()
}

const MAX_MSCX_SIZE: u64 = 64 * 1024 * 1024; // 64 MiB

fn validate_archive_entry_path(path: &str) -> Result<(), Error> {
    let normalized = path.replace('\\', "/");
    if normalized.starts_with('/') || normalized.split('/').any(|part| part == "..") {
        return Err(Error::Zip(format!("invalid archive entry path: '{path}'")));
    }
    Ok(())
}

fn extract_mscx<R: std::io::Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
) -> Result<String, Error> {
    use std::io::Read;
    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(|e| Error::Zip(e.to_string()))?;
        let name = file
            .name()
            .map_err(|e| Error::Zip(format!("invalid MSCZ entry name: {e}")))?
            .into_owned();
        validate_archive_entry_path(&name)?;
        if name.ends_with(".mscx") {
            if file.size() > MAX_MSCX_SIZE {
                return Err(Error::Zip(format!(
                    "mscx entry too large ({} bytes)",
                    file.size()
                )));
            }
            let mut content = String::new();
            file.take(MAX_MSCX_SIZE + 1)
                .read_to_string(&mut content)
                .map_err(|e| Error::Zip(e.to_string()))?;
            if content.len() as u64 > MAX_MSCX_SIZE {
                return Err(Error::TooLarge(content.len()));
            }
            return Ok(content);
        }
    }
    Err(Error::Zip("no .mscx file found in archive".into()))
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests;

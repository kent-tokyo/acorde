use crate::{Diagnostic, Error};
use acorde_core::HairpinKind;
use acorde_core::{
    AccidentalDisplay, Articulation, Barline, BeamState, ChordDegree, ChordSymbol, Clef, Duration,
    Dynamic, FiguredBassFigure, GuitarTechnique, KeySignature, Lyric, Measure, Note, NoteHead,
    Part, PartGroupSymbol, Pitch, Score, Staff, StaffGroup, StaffKind, Step, StyledText,
    TabPosition, TablatureConfig, TextStyle, TimeSignature, TimeSymbol, TupletInfo, VoltaBracket,
};
use quick_xml::events::Event;
use quick_xml::reader::Reader;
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
#[derive(Clone, Copy)]
enum MscxLineKind {
    HairPin,
    Pedal,
    Slur,
    Ottava,
    Trill,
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
const EMPTY_FORM_ELEMENTS: &[&[u8]] = &[
    b"Arpeggio",
    b"Bend",
    b"HammerOn",
    b"PullOff",
    b"Slide",
    b"Staff",
    b"Tremolo",
    b"acciaccatura",
    b"appoggiatura",
    b"bracket",
    b"channelSwitch",
    b"endTuplet",
    b"grace16",
    b"grace32",
    b"grace4",
    b"grace64",
    b"grace8",
    b"next",
    b"offset",
    b"prev",
    b"program",
    b"startRepeat",
    b"voice",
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

    let mut element_count = 0usize;
    let base_score = Score::default();
    let mut metadata = base_score.metadata.clone();

    // Part metadata
    let mut parts_meta: Vec<PartMeta> = Vec::new();
    let mut in_part = false;
    let mut cur_part_name = String::new();
    let mut cur_part_short_name = String::new();
    let mut cur_part_program: u8 = 0;
    // The part's written-to-sounding interval (`Instrument/transposeChromatic`) and, per staff
    // id, the interval its notes were converted by: MuseScore stores concert pitches.
    let mut cur_part_transpose: i8 = 0;
    let mut staff_transpose: HashMap<usize, i8> = HashMap::new();
    let mut cur_part_channel: u8 = 0;
    let mut cur_part_staff_ids: Vec<Option<usize>> = Vec::new();
    let mut cur_part_staff_count = 0usize;
    let mut cur_part_default_clefs: Vec<Option<Clef>> = Vec::new();
    let mut cur_part_staff_group_specs: Vec<StaffGroupSpec> = Vec::new();
    let mut in_bar_line_span = false;
    let mut in_instrument = false;
    let mut in_channel = false;
    let mut selected_channel_priority: u8 = 0;
    let mut candidate_channel_priority: u8 = 0;
    let mut candidate_channel_program: u8 = 0;
    let mut candidate_midi_channel: u8 = 0;
    let mut candidate_channel_name = String::new();
    let mut cur_named_channels = Vec::new();
    let mut cur_drums: Vec<acorde_core::PercussionInstrument> = Vec::new();
    let mut cur_drum: Option<acorde_core::PercussionInstrument> = None;

    // Staff data: 1-based staff ID → measures
    let mut staff_measures: HashMap<usize, Vec<Measure>> = HashMap::new();
    let mut staff_clefs: HashMap<usize, Clef> = HashMap::new();
    // Preserve score Staff order for Part declarations that omit an id.
    let mut score_staff_order: Vec<usize> = Vec::new();
    let mut instrument_clef_staff = 1usize;
    let mut instrument_clefs: Vec<(usize, Clef)> = Vec::new();
    let mut staff_tablature: HashMap<usize, TablatureConfig> = HashMap::new();
    let mut staff_presentation_lines: HashMap<usize, u8> = HashMap::new();

    // Score metadata
    let mut in_meta_tag = false;
    let mut meta_tag_name = String::new();

    // Parsing context flags (using depth markers for clear nesting)
    let mut current_staff_id: Option<usize> = None;
    let mut in_measure = false;
    let mut cur_measure_num = 0u32;
    // MuseScore `<Measure len="n/d">`: authored length of a pickup or irregular bar.
    let mut cur_measure_len: Option<acorde_core::MeasureLength> = None;

    // Per-measure state
    let mut cur_key: Option<KeySignature> = None;
    let mut cur_time: Option<TimeSignature> = None;
    let mut cur_time_symbol: Option<TimeSymbol> = None;
    // Clefs read in this measure: (voice slot, beats into that voice, clef).
    let mut cur_clef_events: Vec<(usize, f64, Clef)> = Vec::new();
    // A clef written after the last note of a bar (where MuseScore keeps a change that
    // begins the next bar, so its courtesy clef precedes the barline), per staff id.
    let mut pending_next_clefs: HashMap<usize, Clef> = HashMap::new();
    let mut cur_tempo: Option<u16> = None;
    let mut cur_tempo_hidden = false;
    // A hidden first-bar tempo is the score's playback tempo, not a written change.
    let mut hidden_opening_tempos: HashMap<usize, u16> = HashMap::new();
    let mut cur_voices: [Vec<Note>; 4] = [vec![], vec![], vec![], vec![]];
    let mut cur_channel_switches: Vec<acorde_core::VoiceChannelSwitch> = Vec::new();

    // Feature J: repeat barlines and volta
    let mut cur_barline_left = Barline::Normal;
    let mut cur_barline_right = Barline::Normal;
    let mut cur_volta: Option<VoltaBracket> = None;
    let mut cur_texts: Vec<StyledText> = Vec::new();
    // Rehearsal marks, markers and jumps of the bar being read, and a breath mark's symbol.
    let mut cur_rehearsal: Option<String> = None;
    let mut cur_navigation: Option<String> = None;
    let mut in_rehearsal = false;
    let mut in_marker = false;
    let mut in_jump = false;
    let mut in_breath = false;
    let mut mark_text = String::new();
    let mut marker_label = String::new();
    let mut jump_fields: [String; 3] = Default::default();
    let mut breath_symbol = String::new();
    let mut score_texts: Vec<StyledText> = Vec::new();
    let mut cur_figured_bass: Vec<FiguredBassFigure> = Vec::new();

    // Feature M: MuseScore 4.x voice wrapper container
    let mut in_measure_voice_wrapper = false;
    let mut measure_voice_index: usize = 0;
    let mut voice_wrapper_depth = 0usize;
    let mut voice_location_depth: Option<usize> = None;
    let mut voice_has_backward_location = false;
    let mut voice_backward_beats = 0.0f64;
    let mut voice_backward: WholeFraction = (0, 1);
    // The voice's own length while its cursor is behind it.
    let mut backward_base: Option<WholeFraction> = None;
    // The onset of a chord or rest read behind its voice's end, and the bar's
    // such events, placed in free voices when the bar closes.
    let mut backward_event_onset: Option<WholeFraction> = None;
    let mut backward_events: Vec<(WholeFraction, Note)> = Vec::new();

    // MuseScore tab staff metadata (3.x/4.x use StaffType/StringData).
    let mut in_staff_type = false;
    let mut staff_type_is_tab = false;
    let mut staff_type_lines: u8 = 5;
    let mut staff_tuning: Vec<i16> = Vec::new();
    let mut in_string_data = false;

    // KeySig parsing
    let mut in_keysig = false;
    let mut keysig_accidental: i8 = 0;
    // MuseScore 4 writes `<concertKey>` and, on a transposing staff, `<actualKey>`.
    let mut keysig_actual: Option<i8> = None;
    let mut keysig_mode = String::new();

    // TimeSig parsing
    let mut in_timesig = false;
    let mut timesig_n: u8 = 4;
    let mut timesig_d: u8 = 4;
    let mut timesig_hidden = false;
    let mut timesig_subtype = 0u8;

    // Clef parsing
    let mut in_clef_elem = false;
    let mut clef_type_str = String::new();

    // Tempo parsing
    let mut in_tempo_elem = false;

    // Chord / Rest state
    let mut in_chord = false;
    let mut in_rest_elem = false;
    let mut chord_duration: Option<Duration> = None;
    let mut chord_dots: u8 = 0;
    let mut chord_voice: usize = 0;
    let mut chord_stem_up: Option<bool> = None;
    let mut chord_beam = BeamState::None;
    let mut chord_explicit_unbeamed = false;
    let mut last_voice_index = 0usize;
    let mut beam_group_starts = [0usize; 4];
    let mut chord_pitches: Vec<Pitch> = Vec::new();
    let mut chord_tab_positions: Vec<TabPosition> = Vec::new();
    let mut chord_tie_start = false;
    // A glissando starting (`<next>`) or ending (`<prev>`) at a note of the chord.
    let mut chord_glissando = (false, false);
    let mut spanner_is_glissando = false;
    let mut chord_tie_end = false;
    // MuseScore ties each note of a chord separately.
    let mut chord_tie_starts: Vec<bool> = Vec::new();
    let mut chord_accidentals: Vec<AccidentalDisplay> = Vec::new();
    // `<Style><createMultiMeasureRests>`: empty bars draw as multi-measure rests.
    let mut create_multi_measure_rests = false;
    let mut chord_ghosts: Vec<bool> = Vec::new();
    // Each chord note's own fingering (MuseScore puts `<Fingering>` in the `<Note>`).
    let mut chord_pitch_fingerings: Vec<Option<u8>> = Vec::new();
    let mut chord_fingerings: Vec<u8> = Vec::new();
    let mut in_fingering = false;
    let mut fingering_text = String::new();
    let mut note_ghost = false;
    let mut note_accidental_display = AccidentalDisplay::Auto;
    let mut chord_tie_ends: Vec<bool> = Vec::new();
    let mut chord_partial_incoming: Vec<bool> = Vec::new();
    let mut chord_tie_sources: Vec<Option<acorde_core::TieSourceLocation>> = Vec::new();
    let mut note_tie_source: Option<acorde_core::TieSourceLocation> = None;
    let mut in_tie_prev = false;
    let mut in_tie_prev_location = false;
    let mut note_partial_incoming = false;
    let mut in_partial_tie = false;
    let mut note_tie_start = false;
    let mut note_tie_end = false;
    let mut chord_slur_start = false; // Feature L
    let mut chord_is_grace = false;
    let mut chord_grace_slash = false;
    let mut chord_arpeggiate: Option<bool> = None;
    // A chord's `<staffMove>`: a signed staff count within its part.
    let mut chord_staff_move: i64 = 0;
    // Element depth, to tell a Rest's or Note's own `<visible>` from a child element's.
    let mut element_depth = 0usize;
    // MSCX can contain one main Score followed by nested excerpt Scores. Their
    // Part and Staff ids reuse the main score's ids and must not enter its model.
    let mut main_score_seen = false;
    let mut ignored_score_depth = None;
    let mut rest_depth = 0usize;
    let mut note_depth = 0usize;
    let mut rest_hidden = false;
    let mut note_hidden = false;
    let mut chord_notes_hidden = 0usize;
    let mut in_arpeggio = false;
    let mut chord_tremolo: Option<u8> = None;
    let mut chord_tremolo_pair = false;
    let mut in_tremolo = false;
    let mut chord_articulations: Vec<Articulation> = Vec::new();
    let mut in_articulation = false;
    // `<ChordLine>`: a fall (1), doit (2), plop (3) or scoop (4) on the chord.
    let mut in_chord_line = false;
    let mut chord_line_subtype = String::new();
    let mut articulation_subtype = String::new();
    let mut in_beam = false;
    let mut beam_stem_up: Option<bool> = None;
    let mut in_tuplet = false;
    let mut tuplet_actual_notes: Option<u8> = None;
    let mut tuplet_normal_notes: Option<u8> = None;
    let mut current_tuplet: Option<TupletInfo> = None;
    let mut in_harmony = false;
    let mut harmony_name = String::new();
    let mut harmony_root: Option<i32> = None;
    let mut harmony_bass: Option<i32> = None;
    let mut harmony_placement: Option<String> = None;
    let mut harmony_function: Option<String> = None;
    let mut pending_chord_symbol: Option<ChordSymbol> = None;
    let mut in_text_element = false;
    let mut in_vbox = false;
    let mut mscx_text_is_score_level = false;
    let mut mscx_text_style = TextStyle::Generic;
    let mut mscx_text_value = String::new();
    let mut mscx_text_offset_x: Option<f64> = None;
    let mut mscx_text_offset_y: Option<f64> = None;
    let mut in_figured_bass = false;
    let mut in_figured_bass_item = false;
    let mut figured_bass_number = String::new();
    let mut figured_bass_prefix: Option<String> = None;
    let mut figured_bass_suffix: Option<String> = None;
    let mut figured_bass_extender = false;

    // Note state (inside Chord)
    let mut in_note_elem = false;
    let mut note_midi: i32 = 60;
    let mut note_tpc: i32 = 14;
    let mut note_tpc2: Option<i32> = None;
    let mut note_head = NoteHead::Normal;
    let mut note_microtone_cents: i16 = 0;
    let mut in_accidental = false;
    let mut note_tab_string: Option<u8> = None;
    let mut note_tab_fret: Option<u8> = None;
    let mut note_fingerings: Vec<u8> = Vec::new();
    let mut note_technique: Option<GuitarTechnique> = None;

    // Spanner/Tie state (Note level)
    let mut in_spanner = false;
    let mut spanner_is_tie = false;
    let mut spanner_has_next = false;
    let mut spanner_has_prev = false;

    // Feature L: Slur Spanner state (Chord level)
    let mut in_chord_slur_spanner = false;
    let mut chord_slur_has_next = false;
    let mut chord_slur_has_prev = false;
    let mut chord_slur_end = false;
    let mut chord_slur_in_next = false;
    let mut chord_slur_location = SlurLocation::default();
    let mut chord_cross_slurs: Vec<SlurLocation> = Vec::new();
    let mut cross_voice_slurs: Vec<CrossVoiceSlur> = Vec::new();

    // Voice-level line spanners (HairPin, Pedal, and MuseScore 3.x Slur). A `<next>` marker
    // starts the line at the following chord of that voice; a `<prev>` marker ends it at the
    // voice's preceding chord or rest.
    let mut line_spanner: Option<MscxLineKind> = None;
    let mut in_line_body = false;
    let mut in_line_segment = false;
    let mut line_subtype: Option<String> = None;
    let mut line_hairpin_above: Option<bool> = None;
    let mut line_has_next = false;
    let mut line_has_prev = false;
    let mut pending_hairpin: [Option<(HairpinKind, Option<bool>)>; 4] = [None; 4];
    let mut pending_pedal: [bool; 4] = [false; 4];
    // A MuseScore trill line: the "tr" sign and its wavy line.
    let mut pending_trill: [bool; 4] = [false; 4];
    let mut pending_ottava: [Option<acorde_core::OttavaKind>; 4] = [None; 4];
    let mut pending_slur: [bool; 4] = [false; 4];

    // MuseScore measure repeats: 3.x `<RepeatMeasure>`, 4.x `<measureRepeatCount>` plus
    // `<MeasureRepeat><subtype>n</subtype>`. MuseScore stores no notes for them.
    let mut cur_measure_repeat: Option<u8> = None;
    let mut in_measure_repeat_elem = false;

    // MuseScore `<LayoutBreak>` and `<BarLine>` measure presentation.
    let mut in_layout_break = false;
    let mut cur_system_break = false;
    let mut cur_page_break = false;
    let mut cur_section_break = false;
    let mut in_barline_elem = false;

    // Feature J: Volta Spanner state (Measure level)
    let mut in_volta_spanner = false;
    let mut volta_text = String::new();
    let mut volta_has_next = false;
    // A volta Spanner with only a `<prev>` marks where the ending stops: the bar before it.
    let mut volta_has_prev = false;
    let mut volta_in_prev = false;
    let mut volta_prev_is_prior_measure = false;
    let mut volta_has_body = false;
    let mut volta_endings = String::new();
    let mut open_volta_numbers: Vec<u8> = Vec::new();
    let mut open_volta_number: Option<u8> = None;
    // A `<Fermata>` written before the chord or rest it sits over.
    let mut pending_fermata = false;

    // Feature K: Dynamic state
    let mut in_dynamic_elem = false;
    let mut pending_dynamic: Option<Dynamic> = None;

    // Feature K: Lyric state
    let mut in_lyrics_elem = false;
    let mut lyrics_text = String::new();
    let mut lyrics_syllabic = String::new();
    // MuseScore `<Lyrics><no>` is the zero-based verse; completed lyrics of the current chord.
    let mut lyrics_no: Option<u8> = None;
    let mut lyrics_extend = false;
    let mut chord_lyrics: Vec<(Option<u8>, Lyric)> = Vec::new();

    // Accumulated text for the current element
    let mut text = String::new();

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
            Ok(Event::Start(ref e)) => {
                element_count += 1;
                if element_count > MAX_ELEMENTS {
                    return Err(Error::Xml("document too large".into()));
                }
                let name = local_name_str(e.local_name().as_ref());
                text.clear();
                element_depth += 1;
                if name == "Score" && ignored_score_depth.is_none() {
                    if main_score_seen {
                        ignored_score_depth = Some(element_depth);
                    } else {
                        main_score_seen = true;
                    }
                }
                if ignored_score_depth.is_some() {
                    continue;
                }

                match name.as_str() {
                    "metaTag" if !in_part && current_staff_id.is_none() => {
                        in_meta_tag = true;
                        meta_tag_name = attr_str(e, b"name").unwrap_or_default();
                    }
                    "Part" if !in_part && current_staff_id.is_none() => {
                        in_part = true;
                        cur_part_name.clear();
                        cur_part_short_name.clear();
                        cur_part_program = 0;
                        cur_part_channel = 0;
                        selected_channel_priority = 0;
                        cur_named_channels.clear();
                        cur_drums.clear();
                        cur_drum = None;
                        cur_part_transpose = 0;
                        cur_part_staff_ids.clear();
                        cur_part_staff_count = 0;
                        cur_part_default_clefs.clear();
                        cur_part_staff_group_specs.clear();
                        instrument_clefs.clear();
                    }
                    "Drum" if in_instrument => {
                        let key = attr_usize(e, b"pitch")
                            .filter(|p| *p <= 127)
                            .ok_or_else(|| Error::Xml("invalid drum MIDI key".into()))?
                            as u8;
                        if cur_drums.len() >= 128
                            || cur_drum.is_some()
                            || cur_drums.iter().any(|d| d.midi_unpitched == Some(key))
                        {
                            return Err(Error::Xml(
                                "duplicate or excessive drum definitions".into(),
                            ));
                        }
                        cur_drum = Some({
                            let mut value = acorde_core::PercussionInstrument::default();
                            value.id = format!("mscx-drum-{key}");
                            value.midi_unpitched = Some(key);
                            value
                        });
                    }
                    "clef" if in_instrument => {
                        instrument_clef_staff = attr_usize(e, b"staff").unwrap_or(1).max(1);
                    }
                    "Instrument" if in_part => {
                        in_instrument = true;
                    }
                    "Channel" if in_instrument => {
                        in_channel = true;
                        candidate_channel_name = attr_str(e, b"name").unwrap_or_default();
                        candidate_channel_priority = match Some(candidate_channel_name.as_str()) {
                            None | Some("") | Some("normal") | Some("arco") => 2,
                            _ => 1,
                        };
                        candidate_channel_program = 0;
                        candidate_midi_channel = 0;
                    }
                    "barLineSpan" if in_part => {
                        in_bar_line_span = true;
                    }
                    "Staff" if !in_part && current_staff_id.is_none() => {
                        let id = attr_usize(e, b"id").unwrap_or(1);
                        let declared_part = parts_meta
                            .iter()
                            .find(|meta| meta.staff_ids.contains(&Some(id)));
                        let part = declared_part.or_else(|| {
                            let ordinal = score_staff_order.len();
                            let mut first_staff = 0usize;
                            parts_meta.iter().find(|meta| {
                                let belongs = ordinal < first_staff + meta.staff_count.max(1);
                                first_staff += meta.staff_count.max(1);
                                belongs
                            })
                        });
                        if let Some(meta) = part
                            && meta.transpose != 0
                        {
                            staff_transpose.insert(id, meta.transpose);
                        }
                        score_staff_order.push(id);
                        current_staff_id = Some(id);
                        staff_measures.entry(id).or_default();
                        cur_measure_num = 0;
                        in_staff_type = false;
                        staff_type_is_tab = false;
                        staff_type_lines = 5;
                        staff_tuning.clear();
                    }
                    "VBox" if current_staff_id.is_some() && !in_measure => {
                        in_vbox = true;
                    }
                    "Staff" if in_part => {
                        cur_part_staff_count += 1;
                        cur_part_staff_ids.push(attr_usize(e, b"id"));
                        cur_part_default_clefs.push(None);
                    }
                    "StaffType" if current_staff_id.is_some() => {
                        in_staff_type = true;
                        staff_type_is_tab = attr_str(e, b"group").as_deref() == Some("tab");
                        staff_type_lines = if staff_type_is_tab { 6 } else { 5 };
                        staff_tuning.clear();
                    }
                    "StringData" if in_staff_type => {
                        in_string_data = true;
                    }
                    "Measure" if current_staff_id.is_some() && !in_measure => {
                        in_measure = true;
                        beam_group_starts = [0; 4];
                        last_voice_index = 0;
                        pending_chord_symbol = None;
                        let sequential_number = cur_measure_num.saturating_add(1);
                        cur_measure_num = attr_str(e, b"number")
                            .and_then(|value| value.parse::<u32>().ok())
                            .unwrap_or(sequential_number);
                        cur_measure_len =
                            attr_str(e, b"len").and_then(|value| parse_mscx_measure_len(&value));
                        cur_key = None;
                        cur_time = None;
                        cur_time_symbol = None;
                        timesig_hidden = false;
                        cur_clef_events.clear();
                        cur_tempo = None;
                        cur_tempo_hidden = false;
                        cur_voices = [vec![], vec![], vec![], vec![]];
                        cur_channel_switches.clear();
                        cur_barline_left = Barline::Normal;
                        cur_barline_right = Barline::Normal;
                        cur_system_break = false;
                        cur_page_break = false;
                        cur_section_break = false;
                        cur_measure_repeat = None;
                        cur_rehearsal = None;
                        cur_navigation = None;
                        cur_volta = None;
                        cur_texts.clear();
                        cur_figured_bass.clear();
                        measure_voice_index = 0;
                        in_measure_voice_wrapper = false;
                    }
                    "KeySig" if in_measure => {
                        in_keysig = true;
                        keysig_accidental = 0;
                        keysig_actual = None;
                        keysig_mode.clear();
                    }
                    "TimeSig" if in_measure => {
                        in_timesig = true;
                        timesig_n = 4;
                        timesig_d = 4;
                        timesig_hidden = false;
                        timesig_subtype = 0;
                    }
                    "Clef" if in_measure => {
                        in_clef_elem = true;
                        clef_type_str.clear();
                    }
                    "Tempo" if in_measure => {
                        in_tempo_elem = true;
                    }
                    "RehearsalMark" if in_measure => {
                        in_rehearsal = true;
                        mark_text.clear();
                    }
                    "Marker" if in_measure => {
                        in_marker = true;
                        marker_label.clear();
                    }
                    "Jump" if in_measure => {
                        in_jump = true;
                        jump_fields = Default::default();
                    }
                    "Breath" if in_measure => {
                        in_breath = true;
                        breath_symbol.clear();
                    }
                    "Harmony" if in_measure && !in_chord && !in_rest_elem => {
                        in_harmony = true;
                        harmony_name.clear();
                        harmony_root = None;
                        harmony_bass = None;
                        harmony_placement = None;
                        harmony_function = None;
                    }
                    "Text" if in_measure && !in_chord && !in_rest_elem => {
                        in_text_element = true;
                        mscx_text_is_score_level = false;
                        mscx_text_style = TextStyle::Generic;
                        mscx_text_value.clear();
                        mscx_text_offset_x = None;
                        mscx_text_offset_y = None;
                    }
                    // MuseScore 4 writes expression text (dolce, espressivo) as `<Expression>`
                    // and system-wide text as `<SystemText>`.
                    "StaffText" | "Expression" | "SystemText"
                        if in_measure && !in_chord && !in_rest_elem =>
                    {
                        in_text_element = true;
                        mscx_text_is_score_level = false;
                        mscx_text_style = if name == "Expression" {
                            TextStyle::Expression
                        } else {
                            TextStyle::Generic
                        };
                        mscx_text_value.clear();
                        mscx_text_offset_x = None;
                        mscx_text_offset_y = None;
                    }
                    "channelSwitch" if in_measure && in_text_element => {
                        if let Some(channel_name) = attr_str(e, b"name") {
                            let voice = attr_usize(e, b"voice").unwrap_or(0);
                            let position_beats = cur_voices[measure_voice_index.min(3)]
                                .iter()
                                .map(Note::beats)
                                .sum::<f64>()
                                + voice_backward_beats;
                            cur_channel_switches.push(acorde_core::VoiceChannelSwitch {
                                voice,
                                position_beats,
                                channel_name,
                            });
                        }
                    }
                    "Text" | "StaffText" if in_vbox && !in_measure => {
                        in_text_element = true;
                        mscx_text_is_score_level = true;
                        mscx_text_style = TextStyle::Generic;
                        mscx_text_value.clear();
                        mscx_text_offset_x = None;
                        mscx_text_offset_y = None;
                    }
                    "offset" if in_text_element => {
                        mscx_text_offset_x = attr_str(e, b"x").and_then(|value| value.parse().ok());
                        mscx_text_offset_y = attr_str(e, b"y").and_then(|value| value.parse().ok());
                    }
                    "FiguredBass" if in_measure && !in_chord && !in_rest_elem => {
                        in_figured_bass = true;
                        cur_figured_bass.clear();
                    }
                    "FiguredBassItem" if in_figured_bass => {
                        in_figured_bass_item = true;
                        figured_bass_number.clear();
                        figured_bass_prefix = None;
                        figured_bass_suffix = None;
                        figured_bass_extender = false;
                    }
                    "Chord" if in_measure && !in_chord && !in_rest_elem => {
                        in_chord = true;
                        chord_duration = None;
                        chord_dots = 0;
                        chord_voice = if in_measure_voice_wrapper {
                            measure_voice_index
                        } else {
                            0
                        };
                        backward_event_onset = None;
                        if voice_has_backward_location {
                            if whole_fraction_is_negligible(voice_backward) {
                                voice_has_backward_location = false;
                                voice_backward = (0, 1);
                                backward_base = None;
                                voice_backward_beats = 0.0;
                            } else {
                                let base = match backward_base {
                                    Some(base) => base,
                                    None => mscx_voice_whole_fraction(
                                        &cur_voices[measure_voice_index.min(3)],
                                    )?,
                                };
                                backward_base = Some(base);
                                let onset = whole_fraction_add(base, voice_backward)?;
                                if onset.0 < 0 {
                                    return Err(Error::Xml(
                                        "MSCX backward voice location before the bar start is unsupported"
                                            .into(),
                                    ));
                                }
                                backward_event_onset = Some(onset);
                            }
                        }
                        last_voice_index = chord_voice.min(3);
                        chord_stem_up = None;
                        chord_beam = BeamState::None;
                        chord_explicit_unbeamed = false;
                        chord_pitches.clear();
                        chord_tab_positions.clear();
                        chord_tie_start = false;
                        chord_glissando = (false, false);
                        chord_tie_end = false;
                        chord_tie_starts.clear();
                        chord_accidentals.clear();
                        chord_ghosts.clear();
                        chord_pitch_fingerings.clear();
                        chord_fingerings.clear();
                        chord_tie_ends.clear();
                        chord_partial_incoming.clear();
                        chord_tie_sources.clear();
                        chord_slur_start = false;
                        chord_slur_end = false;
                        chord_cross_slurs.clear();
                        chord_is_grace = false;
                        chord_grace_slash = false;
                        chord_arpeggiate = None;
                        chord_tremolo = None;
                        chord_tremolo_pair = false;
                        chord_articulations.clear();
                        chord_staff_move = 0;
                        chord_notes_hidden = 0;
                    }
                    "Fermata" if in_measure && !in_chord && !in_rest_elem => {
                        pending_fermata = true;
                    }
                    "Tuplet" if in_measure && !in_chord && !in_rest_elem => {
                        in_tuplet = true;
                        tuplet_actual_notes = None;
                        tuplet_normal_notes = None;
                    }
                    "Rest" if in_measure && !in_chord && !in_rest_elem => {
                        in_rest_elem = true;
                        rest_depth = element_depth;
                        rest_hidden = false;
                        chord_duration = None;
                        chord_dots = 0;
                        chord_voice = if in_measure_voice_wrapper {
                            measure_voice_index
                        } else {
                            0
                        };
                        backward_event_onset = None;
                        if voice_has_backward_location {
                            if whole_fraction_is_negligible(voice_backward) {
                                voice_has_backward_location = false;
                                voice_backward = (0, 1);
                                backward_base = None;
                                voice_backward_beats = 0.0;
                            } else {
                                let base = match backward_base {
                                    Some(base) => base,
                                    None => mscx_voice_whole_fraction(
                                        &cur_voices[measure_voice_index.min(3)],
                                    )?,
                                };
                                backward_base = Some(base);
                                let onset = whole_fraction_add(base, voice_backward)?;
                                if onset.0 < 0 {
                                    return Err(Error::Xml(
                                        "MSCX backward voice location before the bar start is unsupported"
                                            .into(),
                                    ));
                                }
                                backward_event_onset = Some(onset);
                            }
                        }
                    }
                    "Note" if in_chord && !in_note_elem => {
                        in_note_elem = true;
                        note_depth = element_depth;
                        note_hidden = false;
                        note_tie_start = false;
                        note_tie_end = false;
                        note_partial_incoming = false;
                        note_tie_source = None;
                        note_midi = 60;
                        note_tpc = 14;
                        note_tpc2 = None;
                        note_head = NoteHead::Normal;
                        note_microtone_cents = 0;
                        note_accidental_display = AccidentalDisplay::Auto;
                        note_ghost = false;
                        note_tab_string = None;
                        note_tab_fret = None;
                        note_fingerings.clear();
                        note_technique = None;
                    }
                    "acciaccatura" | "grace8" | "grace16" | "grace32" | "grace64"
                        if in_chord && !in_note_elem =>
                    {
                        chord_is_grace = true;
                        chord_grace_slash = true;
                    }
                    "appoggiatura" | "grace4" if in_chord && !in_note_elem => {
                        chord_is_grace = true;
                    }
                    "Arpeggio" if in_chord && !in_note_elem => {
                        in_arpeggio = true;
                        chord_arpeggiate = Some(true);
                    }
                    "Tremolo" if in_chord && !in_note_elem => {
                        in_tremolo = true;
                        chord_tremolo = Some(1);
                    }
                    "ChordLine" if in_chord && !in_note_elem => {
                        in_chord_line = true;
                        chord_line_subtype.clear();
                    }
                    "Articulation" | "Ornament" if in_chord && !in_note_elem => {
                        in_articulation = true;
                        articulation_subtype.clear();
                    }
                    "Fingering" if in_note_elem => {
                        in_fingering = true;
                        fingering_text.clear();
                    }
                    "Accidental" if in_note_elem => {
                        in_accidental = true;
                    }
                    "head" if in_note_elem => {}
                    "stemDirection" if in_chord && !in_note_elem => {}
                    "BeamMode" if in_chord && !in_note_elem => {}
                    "Beam" if in_measure && !in_chord && !in_rest_elem => {
                        in_beam = true;
                        beam_stem_up = None;
                    }
                    "Bend" if in_note_elem => note_technique = Some(GuitarTechnique::Bend),
                    "Slide" if in_note_elem => note_technique = Some(GuitarTechnique::Slide),
                    "HammerOn" if in_note_elem => note_technique = Some(GuitarTechnique::HammerOn),
                    "PullOff" if in_note_elem => note_technique = Some(GuitarTechnique::PullOff),
                    "PartialTie" if in_note_elem => in_partial_tie = true,
                    // Note-level Tie Spanner
                    "Spanner" if in_note_elem => {
                        in_spanner = true;
                        spanner_is_tie = attr_str(e, b"type").as_deref() == Some("Tie");
                        spanner_is_glissando = attr_str(e, b"type").as_deref() == Some("Glissando");
                        spanner_has_next = false;
                        spanner_has_prev = false;
                    }
                    "next" if in_spanner => {
                        spanner_has_next = true;
                    }
                    "prev" if in_spanner => {
                        spanner_has_prev = true;
                        in_tie_prev = spanner_is_tie;
                    }
                    "location" if in_tie_prev => {
                        in_tie_prev_location = true;
                        note_tie_source = Some(acorde_core::TieSourceLocation::default());
                    }
                    // Feature M: MuseScore 4.x voice wrapper container at Measure level
                    "voice" if in_measure && !in_chord && !in_rest_elem => {
                        in_measure_voice_wrapper = true;
                        voice_wrapper_depth = element_depth;
                    }
                    "location"
                        if in_measure_voice_wrapper && element_depth == voice_wrapper_depth + 1 =>
                    {
                        voice_location_depth = Some(element_depth);
                    }
                    // Feature J: Volta Spanner at Measure level
                    "Spanner" if in_measure && !in_chord && !in_rest_elem => {
                        match attr_str(e, b"type").as_deref() {
                            Some("Volta") => {
                                in_volta_spanner = true;
                                volta_text.clear();
                                volta_has_next = false;
                                volta_has_prev = false;
                                volta_in_prev = false;
                                volta_prev_is_prior_measure = false;
                                volta_has_body = false;
                                volta_endings.clear();
                            }
                            Some(kind @ ("HairPin" | "Pedal" | "Slur" | "Ottava" | "Trill")) => {
                                line_spanner = Some(match kind {
                                    "HairPin" => MscxLineKind::HairPin,
                                    "Pedal" => MscxLineKind::Pedal,
                                    "Ottava" => MscxLineKind::Ottava,
                                    "Trill" => MscxLineKind::Trill,
                                    _ => MscxLineKind::Slur,
                                });
                                in_line_body = false;
                                in_line_segment = false;
                                line_subtype = None;
                                line_hairpin_above = None;
                                line_has_next = false;
                                line_has_prev = false;
                            }
                            _ => {}
                        }
                    }
                    "HairPin" | "Pedal" | "Slur" | "Ottava" | "Trill" if line_spanner.is_some() => {
                        in_line_body = true;
                    }
                    "Segment" if in_line_body => {
                        in_line_segment = true;
                    }
                    "next" if line_spanner.is_some() && !in_line_body => {
                        line_has_next = true;
                    }
                    "prev" if line_spanner.is_some() && !in_line_body => {
                        line_has_prev = true;
                    }
                    "LayoutBreak" if in_measure => {
                        in_layout_break = true;
                    }
                    "RepeatMeasure" | "MeasureRepeat" if in_measure => {
                        in_measure_repeat_elem = true;
                        cur_measure_repeat.get_or_insert(1);
                    }
                    "BarLine" if in_measure && !in_chord && !in_rest_elem => {
                        in_barline_elem = true;
                    }
                    "next" if in_volta_spanner => {
                        volta_has_next = true;
                    }
                    "prev" if in_volta_spanner => {
                        volta_has_prev = true;
                        volta_in_prev = true;
                    }
                    "Volta" if in_volta_spanner => {
                        volta_has_body = true;
                    }
                    // Feature L: Slur Spanner at Chord level
                    "Spanner" if in_chord && !in_note_elem => {
                        if attr_str(e, b"type").as_deref() == Some("Slur") {
                            in_chord_slur_spanner = true;
                            chord_slur_has_next = false;
                            chord_slur_has_prev = false;
                            chord_slur_in_next = false;
                            chord_slur_location = SlurLocation::default();
                        }
                    }
                    "next" if in_chord_slur_spanner => {
                        chord_slur_has_next = true;
                        chord_slur_in_next = true;
                    }
                    // The `<prev>` marker sits in the chord where the slur ends.
                    "prev" if in_chord_slur_spanner => {
                        chord_slur_has_prev = true;
                    }
                    // Feature K: Dynamic at Measure level
                    "Dynamic" if in_measure && !in_chord => {
                        in_dynamic_elem = true;
                    }
                    // Feature K: Lyrics inside Chord
                    "Lyrics" if in_chord => {
                        in_lyrics_elem = true;
                        lyrics_text.clear();
                        lyrics_syllabic.clear();
                        lyrics_no = None;
                        lyrics_extend = false;
                    }
                    _ => {}
                }
            }

            // ── End events ────────────────────────────────────────────────────
            Ok(Event::End(ref e)) => {
                let name = local_name_str(e.local_name().as_ref());
                let t = std::mem::take(&mut text);
                let t = t.trim();
                let closing_depth = element_depth;
                element_depth = element_depth.saturating_sub(1);
                if let Some(ignored_depth) = ignored_score_depth {
                    if closing_depth == ignored_depth {
                        ignored_score_depth = None;
                    }
                    continue;
                }
                if name == "visible" && t == "0" {
                    if in_note_elem && closing_depth == note_depth + 1 {
                        note_hidden = true;
                    } else if in_rest_elem && !in_chord && closing_depth == rest_depth + 1 {
                        rest_hidden = true;
                    }
                }

                match name.as_str() {
                    "up" if in_chord_slur_spanner && !chord_slur_in_next => {
                        chord_slur_location.placement = match t {
                            "up" => Some("above".into()),
                            "down" => Some("below".into()),
                            _ => None,
                        };
                    }
                    "voices" if in_chord_slur_spanner && chord_slur_in_next => {
                        if let Ok(value) = t.parse() {
                            chord_slur_location.voice_delta = value;
                        } else {
                            chord_slur_location.invalid = true;
                        }
                    }
                    "staves" if in_chord_slur_spanner && chord_slur_in_next => {
                        if let Ok(value) = t.parse() {
                            chord_slur_location.staff_delta = value;
                        } else {
                            chord_slur_location.invalid = true;
                        }
                    }
                    "measures" if in_chord_slur_spanner && chord_slur_in_next => {
                        if let Ok(value) = t.parse() {
                            chord_slur_location.measure_delta = value;
                        } else {
                            chord_slur_location.invalid = true;
                        }
                    }
                    "fractions" if in_chord_slur_spanner && chord_slur_in_next => {
                        if let Some((n, d)) = t.split_once('/')
                            && let (Ok(n), Ok(d)) = (n.parse::<i32>(), d.parse::<u32>())
                            && d != 0
                        {
                            chord_slur_location.beat_delta = f64::from(n) * 4.0 / f64::from(d);
                        } else {
                            chord_slur_location.invalid = true;
                        }
                    }
                    "next" if in_chord_slur_spanner => {
                        chord_slur_in_next = false;
                    }
                    "fractions"
                        if voice_location_depth.is_some_and(|depth| closing_depth == depth + 1) =>
                    {
                        let (numerator, denominator) = t.split_once('/').ok_or_else(|| {
                            Error::Xml("invalid MSCX voice location fraction".into())
                        })?;
                        let numerator: i64 = numerator.trim().parse().map_err(|_| {
                            Error::Xml("unsupported MSCX voice location offset".into())
                        })?;
                        let denominator: u32 = denominator.trim().parse().map_err(|_| {
                            Error::Xml("invalid MSCX voice location denominator".into())
                        })?;
                        if denominator == 0 {
                            return Err(Error::Xml(
                                "invalid MSCX voice location denominator".into(),
                            ));
                        }
                        if numerator < 0 || voice_has_backward_location {
                            voice_backward = whole_fraction_add(
                                voice_backward,
                                (i128::from(numerator), i128::from(denominator)),
                            )?;
                            voice_backward_beats =
                                voice_backward.0 as f64 * 4.0 / voice_backward.1 as f64;
                            voice_has_backward_location = voice_backward.0 != 0;
                            if !voice_has_backward_location {
                                backward_base = None;
                            }
                            // MuseScore may visit several earlier directions before
                            // returning to the note cursor; a partial forward step
                            // is not a new rhythmic gap. A cursor still behind the
                            // voice places the next chord or rest in another voice,
                            // and one past it leaves a gap in this voice.
                            if voice_backward.0 > 0 {
                                append_mscx_gap(
                                    &mut cur_voices[measure_voice_index.min(3)],
                                    voice_backward,
                                )?;
                                voice_backward = (0, 1);
                                backward_base = None;
                                voice_backward_beats = 0.0;
                                voice_has_backward_location = false;
                            }
                        } else {
                            let ticks = u32::try_from(numerator)
                                .ok()
                                .and_then(|n| n.checked_mul(4))
                                .ok_or_else(|| Error::Xml("MSCX voice location overflow".into()))?;
                            crate::gap::append_gap_rests(
                                &mut cur_voices[measure_voice_index.min(3)],
                                ticks,
                                denominator,
                            )?;
                        }
                    }
                    "location" if voice_location_depth == Some(closing_depth) => {
                        voice_location_depth = None;
                    }
                    // Voice-level line spanners (HairPin, Pedal, MuseScore 3.x Slur)
                    "subtype" if in_line_body && !in_line_segment => {
                        line_subtype = Some(t.to_string());
                    }
                    "placement"
                        if in_line_body
                            && !in_line_segment
                            && matches!(line_spanner, Some(MscxLineKind::HairPin)) =>
                    {
                        line_hairpin_above = match t {
                            "above" => Some(true),
                            "below" => Some(false),
                            _ => None,
                        };
                    }
                    "Segment" if in_line_segment => {
                        in_line_segment = false;
                    }
                    "HairPin" | "Pedal" | "Slur" | "Ottava" | "Trill" if in_line_body => {
                        in_line_body = false;
                    }
                    "Spanner" if line_spanner.is_some() && !in_line_body => {
                        let voice = if in_measure_voice_wrapper {
                            measure_voice_index.min(3)
                        } else {
                            0
                        };
                        let kind = line_spanner.take().unwrap_or(MscxLineKind::Slur);
                        if line_has_next {
                            match kind {
                                MscxLineKind::HairPin => {
                                    // MuseScore subtypes 1 and 3 are decrescendo hairpins/lines.
                                    pending_hairpin[voice] = Some((
                                        match line_subtype.as_deref().map(str::trim) {
                                            Some("1" | "3") => HairpinKind::Decrescendo,
                                            _ => HairpinKind::Crescendo,
                                        },
                                        line_hairpin_above,
                                    ));
                                }
                                MscxLineKind::Pedal => pending_pedal[voice] = true,
                                MscxLineKind::Trill => pending_trill[voice] = true,
                                MscxLineKind::Slur => pending_slur[voice] = true,
                                // MuseScore names ottavas (8va, 8vb, 15ma, 15mb; older files
                                // number them 0–3).
                                MscxLineKind::Ottava => {
                                    pending_ottava[voice] =
                                        Some(match line_subtype.as_deref().map(str::trim) {
                                            Some("8vb" | "1") => acorde_core::OttavaKind::Vb8,
                                            Some("15ma" | "2") => acorde_core::OttavaKind::Ma15,
                                            Some("15mb" | "3") => acorde_core::OttavaKind::Mb15,
                                            _ => acorde_core::OttavaKind::Va8,
                                        });
                                }
                            }
                        }
                        if line_has_prev {
                            let previous = cur_voices[voice].last_mut().or_else(|| {
                                staff_measures
                                    .get_mut(&current_staff_id.unwrap_or(1))
                                    .and_then(|measures| measures.last_mut())
                                    .and_then(|measure| measure.voices[voice].last_mut())
                            });
                            if let Some(note) = previous {
                                match kind {
                                    MscxLineKind::HairPin => note.hairpin_end = true,
                                    MscxLineKind::Pedal => note.pedal_end = true,
                                    MscxLineKind::Slur => note.slur_end = true,
                                    MscxLineKind::Ottava => note.ottava_end = true,
                                    MscxLineKind::Trill => note.trill_line_end = true,
                                }
                            }
                        }
                    }
                    "subtype" if in_measure_repeat_elem => {
                        if let Ok(count) = t.parse::<u8>() {
                            cur_measure_repeat = Some(count);
                        }
                    }
                    "RepeatMeasure" | "MeasureRepeat" if in_measure_repeat_elem => {
                        in_measure_repeat_elem = false;
                    }
                    "measureRepeatCount" if in_measure => {
                        if let Ok(count) = t.parse::<u8>() {
                            cur_measure_repeat = Some(count);
                        }
                    }
                    "subtype" if in_layout_break => match t {
                        "line" => cur_system_break = true,
                        "page" => cur_page_break = true,
                        "section" => cur_section_break = true,
                        _ => {}
                    },
                    "LayoutBreak" if in_layout_break => {
                        in_layout_break = false;
                    }
                    "subtype" if in_barline_elem => {
                        if let Some(barline) = mscx_barline(t) {
                            cur_barline_right = barline;
                        }
                    }
                    "staffMove" | "move" if in_chord && !in_note_elem => {
                        chord_staff_move = t.trim().parse::<i64>().unwrap_or(0).clamp(-8, 8);
                    }
                    "visible" if in_barline_elem && t.trim() == "0" => {
                        cur_barline_right = Barline::Invisible;
                    }
                    "BarLine" if in_barline_elem => {
                        in_barline_elem = false;
                    }
                    // Metadata
                    "metaTag" if in_meta_tag => {
                        match meta_tag_name.as_str() {
                            // An empty title keeps the default, as `<metaTag name="workTitle"/>` does.
                            "workTitle" | "title" if !t.is_empty() => {
                                metadata.title = t.to_string()
                            }
                            "composer" => metadata.composer = t.to_string(),
                            "lyricist" => metadata.lyricist = t.to_string(),
                            "copyright" => metadata.copyright = t.to_string(),
                            "workNumber" => metadata.work_number = t.to_string(),
                            "movementTitle" => metadata.movement_title = t.to_string(),
                            _ => {}
                        }
                        in_meta_tag = false;
                    }

                    // Part
                    "trackName" if in_part => {
                        cur_part_name = t.to_string();
                    }
                    "defaultClef" if in_part => {
                        if let Some(slot) = cur_part_default_clefs.last_mut() {
                            *slot = Some(mscz_clef_type(t.trim()));
                        }
                    }
                    "name" if cur_drum.is_some() => {
                        if let Some(d) = cur_drum.as_mut() {
                            d.name = Some(t.to_string());
                        }
                    }
                    "line" if cur_drum.is_some() => {
                        let line = t
                            .parse::<i16>()
                            .map_err(|_| Error::Xml("invalid drum staff line".into()))?;
                        let position =
                            4_i16
                                .checked_sub(line)
                                .and_then(|p| i8::try_from(p).ok())
                                .ok_or_else(|| Error::Xml("drum staff line out of range".into()))?;
                        if let Some(d) = cur_drum.as_mut() {
                            d.staff_position = Some(position);
                        }
                    }
                    "voice" if cur_drum.is_some() => {
                        let voice = t
                            .parse::<u8>()
                            .ok()
                            .filter(|v| *v < 4)
                            .ok_or_else(|| Error::Xml("invalid drum voice".into()))?;
                        if let Some(d) = cur_drum.as_mut() {
                            d.preferred_voice = Some(voice + 1);
                        }
                    }
                    "head" if cur_drum.is_some() => {
                        if let Some(d) = cur_drum.as_mut() {
                            d.notehead = Some(mscx_note_head(t));
                        }
                    }
                    "Drum" if in_instrument => {
                        if let Some(d) = cur_drum.take() {
                            cur_drums.push(d);
                        }
                    }
                    "clef" if in_instrument => {
                        instrument_clefs.push((instrument_clef_staff, mscz_clef_type(t.trim())));
                        instrument_clef_staff = 1;
                    }
                    "shortName" if in_part => {
                        cur_part_short_name = t.to_string();
                    }
                    "transposeChromatic" if in_instrument => {
                        cur_part_transpose = t.trim().parse().unwrap_or(0);
                    }
                    "Instrument" if in_part => {
                        in_instrument = false;
                    }
                    "Channel" if in_instrument => {
                        if candidate_channel_priority > selected_channel_priority {
                            selected_channel_priority = candidate_channel_priority;
                            cur_part_program = candidate_channel_program;
                            cur_part_channel = candidate_midi_channel;
                        }
                        if !candidate_channel_name.is_empty() {
                            cur_named_channels.push(acorde_core::NamedInstrumentChannel {
                                name: candidate_channel_name.clone(),
                                program: candidate_channel_program,
                                midi_channel: candidate_midi_channel,
                            });
                        }
                        in_channel = false;
                    }
                    "midiChannel" if in_channel => {
                        candidate_midi_channel = t.parse::<u8>().unwrap_or(0).min(15);
                    }
                    "barLineSpan" if in_bar_line_span => {
                        if let Some(spec) = cur_part_staff_group_specs.last_mut() {
                            spec.barlines_connect = matches!(t, "1" | "true" | "yes");
                        }
                        in_bar_line_span = false;
                    }
                    "Part" if in_part => {
                        if cur_part_transpose != 0 {
                            for &id in cur_part_staff_ids.iter().flatten() {
                                staff_transpose.insert(id, cur_part_transpose);
                            }
                        }
                        for (index, clef) in instrument_clefs.drain(..) {
                            if let Some(slot) = cur_part_default_clefs.get_mut(index - 1)
                                && slot.is_none()
                            {
                                *slot = Some(clef);
                            }
                        }
                        parts_meta.push(PartMeta {
                            name: cur_part_name.clone(),
                            short_name: cur_part_short_name.clone(),
                            midi_program: cur_part_program,
                            midi_channel: cur_part_channel,
                            named_channels: std::mem::take(&mut cur_named_channels),
                            percussion_instruments: std::mem::take(&mut cur_drums),
                            staff_ids: cur_part_staff_ids.clone(),
                            staff_count: cur_part_staff_count,
                            default_clefs: cur_part_default_clefs.clone(),
                            transpose: cur_part_transpose,
                            staff_group_specs: std::mem::take(&mut cur_part_staff_group_specs),
                        });
                        in_part = false;
                    }

                    // Staff close
                    // A tab StaffType's tablature is recorded when the StaffType closes.
                    "Staff" if current_staff_id.is_some() && !in_measure => {
                        current_staff_id = None;
                    }

                    // Measure close
                    "Measure" if in_measure => {
                        let sid = current_staff_id.unwrap_or(1);
                        place_mscx_backward_events(
                            &mut cur_voices,
                            std::mem::take(&mut backward_events),
                        )?;
                        close_implicit_mscx_beam_groups(&mut cur_voices);
                        // Sort the bar's clefs: at its start, inside it (before a later note
                        // of the same voice), or after its last note (the next bar's clef).
                        let mut mid_clefs: Vec<acorde_core::MidMeasureClef> = Vec::new();
                        let mut next_clef = None;
                        let mut cur_clef_in_measure = pending_next_clefs.remove(&sid);
                        for (voice, offset, clef) in cur_clef_events.drain(..) {
                            let voice_beats = cur_voices[voice]
                                .iter()
                                .filter(|note| !note.is_grace)
                                .map(Note::beats)
                                .sum::<f64>();
                            if offset <= 1e-9 {
                                cur_clef_in_measure = Some(clef);
                            } else if offset >= voice_beats - 1e-9 {
                                next_clef = Some(clef);
                            } else if let Some(offset) =
                                acorde_core::MeasureLength::from_beats(offset)
                            {
                                mid_clefs.retain(|change| change.offset != offset);
                                mid_clefs.push(acorde_core::MidMeasureClef { offset, clef });
                            }
                        }
                        mid_clefs.sort_by(|a, b| {
                            let beats = |change: &acorde_core::MidMeasureClef| {
                                change.offset.beats().unwrap_or(0.0)
                            };
                            beats(a).total_cmp(&beats(b))
                        });
                        if let Some(clef) = next_clef {
                            pending_next_clefs.insert(sid, clef);
                        }
                        // Only a first-measure <Clef> is the staff's initial clef; a later one is a
                        // clef change and must not replace the Part default.
                        let is_first_measure = staff_measures
                            .get(&sid)
                            .is_none_or(|measures| measures.is_empty());
                        if let Some(clef) = &cur_clef_in_measure
                            && is_first_measure
                        {
                            staff_clefs.entry(sid).or_insert_with(|| clef.clone());
                        }
                        if cur_tempo_hidden
                            && is_first_measure
                            && let Some(bpm) = cur_tempo.take()
                        {
                            hidden_opening_tempos.insert(sid, bpm);
                        }
                        let meas = {
                            let mut value = Measure::default();
                            value.number = cur_measure_num;
                            value.time_sig = cur_time.clone();
                            value.time_sig_hidden = timesig_hidden;
                            value.time_symbol = cur_time_symbol;
                            value.key_sig = cur_key.clone();
                            value.clef = cur_clef_in_measure.clone();
                            value.mid_clefs = mid_clefs;
                            value.tempo = cur_tempo;
                            value.barline_left = cur_barline_left.clone();
                            value.barline_right = cur_barline_right.clone();
                            value.volta = cur_volta.clone();
                            value.rehearsal = cur_rehearsal.take();
                            value.navigation = cur_navigation.take();
                            value.texts = std::mem::take(&mut cur_texts);
                            value.figured_bass = std::mem::take(&mut cur_figured_bass);
                            value.channel_switches = std::mem::take(&mut cur_channel_switches);
                            value.system_break = cur_system_break;
                            value.page_break = cur_page_break;
                            value.section_break = cur_section_break;
                            value.actual_length = cur_measure_len;
                            value.voices = [
                                std::mem::take(&mut cur_voices[0]),
                                std::mem::take(&mut cur_voices[1]),
                                std::mem::take(&mut cur_voices[2]),
                                std::mem::take(&mut cur_voices[3]),
                            ];
                            value
                        };
                        let mut meas = meas;
                        let staff_list = staff_measures.entry(sid).or_default();
                        if let Some(count) = cur_measure_repeat.filter(|count| *count > 0)
                            && let Some(source) = staff_list.len().checked_sub(usize::from(count))
                        {
                            // MuseScore stores no notes: copy the repeated content so playback
                            // and validation see it. Only one-measure repeats keep the sign.
                            let source = staff_list[source].clone();
                            meas.repeat_content_from(&source);
                            if count == 1 {
                                meas.measure_repeat = Some(1);
                            }
                        }
                        staff_list.push(meas);
                        in_measure = false;
                    }

                    // KeySig
                    "accidental" | "concertKey" if in_keysig => {
                        keysig_accidental = t.parse().unwrap_or(0);
                    }
                    "actualKey" if in_keysig => {
                        keysig_actual = t.parse().ok();
                    }
                    "mode" if in_keysig => {
                        keysig_mode = t.to_string();
                    }
                    "KeySig" if in_keysig => {
                        let mode = if keysig_mode.is_empty() {
                            "major"
                        } else {
                            keysig_mode.as_str()
                        };
                        cur_key = Some(KeySignature {
                            fifths: keysig_actual.unwrap_or(keysig_accidental),
                            mode: mode.to_string(),
                        });
                        in_keysig = false;
                    }

                    // TimeSig
                    "subtype" if in_timesig => {
                        timesig_subtype = t.parse().unwrap_or(0);
                    }
                    "visible" if in_timesig => {
                        timesig_hidden = t == "0";
                    }
                    "sigN" if in_timesig => {
                        timesig_n = t.parse().unwrap_or(4);
                    }
                    "sigD" if in_timesig => {
                        timesig_d = t.parse().unwrap_or(4);
                    }
                    "TimeSig" if in_timesig => {
                        cur_time_symbol = match (timesig_subtype, timesig_n, timesig_d) {
                            (1, 4, 4) => Some(TimeSymbol::Common),
                            (2, 2, 2) => Some(TimeSymbol::Cut),
                            _ => None,
                        };
                        cur_time = Some(TimeSignature {
                            numerator: timesig_n,
                            denominator: timesig_d,
                        });
                        in_timesig = false;
                    }

                    // Clef
                    "concertClefType" | "clefType" if in_clef_elem => {
                        clef_type_str = t.to_string();
                    }
                    "Clef" if in_clef_elem => {
                        let voice = if in_measure_voice_wrapper {
                            measure_voice_index.min(3)
                        } else {
                            0
                        };
                        let offset = cur_voices[voice]
                            .iter()
                            .filter(|note| !note.is_grace)
                            .map(Note::beats)
                            .sum::<f64>();
                        cur_clef_events.push((voice, offset, mscz_clef_type(&clef_type_str)));
                        in_clef_elem = false;
                    }

                    // Tempo: MuseScore stores quarter-notes-per-second
                    "tempo" if in_tempo_elem => {
                        let qps: f64 = t.parse().unwrap_or(2.0);
                        cur_tempo = Some((qps * 60.0).round() as u16);
                    }
                    "visible" if in_tempo_elem => {
                        cur_tempo_hidden = t.trim() == "0";
                    }
                    "Tempo" if in_tempo_elem => {
                        in_tempo_elem = false;
                    }
                    "text" if in_rehearsal => {
                        mark_text = t.trim().to_string();
                    }
                    "RehearsalMark" if in_rehearsal => {
                        if !mark_text.is_empty() {
                            cur_rehearsal = Some(std::mem::take(&mut mark_text));
                        }
                        in_rehearsal = false;
                    }
                    "label" if in_marker => {
                        marker_label = t.trim().to_ascii_lowercase();
                    }
                    "Marker" if in_marker => {
                        let mark = match marker_label.as_str() {
                            "segno" | "varsegno" => Some("Segno"),
                            "codab" | "varcoda" | "codetta" => Some("Coda"),
                            "fine" => Some("Fine"),
                            "coda" | "tocoda" | "tocodasym" => Some("ToCoda"),
                            _ => None,
                        };
                        if let Some(mark) = mark {
                            cur_navigation.get_or_insert_with(|| mark.to_string());
                        }
                        in_marker = false;
                    }
                    "jumpTo" if in_jump => jump_fields[0] = t.trim().to_ascii_lowercase(),
                    "playUntil" if in_jump => jump_fields[1] = t.trim().to_ascii_lowercase(),
                    "continueAt" if in_jump => jump_fields[2] = t.trim().to_ascii_lowercase(),
                    "Jump" if in_jump => {
                        // A jump back to the start or a segno, playing until the end, the fine or
                        // a coda (then continuing at the coda).
                        let from_segno = jump_fields[0].contains("segno");
                        let mark = match (from_segno, jump_fields[1].as_str()) {
                            (false, "fine") => "DaCapoAlFine",
                            (false, until) if until.contains("coda") => "DaCapoAlCoda",
                            (false, _) => "DaCapo",
                            (true, "fine") => "DalSegnoAlFine",
                            (true, until) if until.contains("coda") => "DalSegnoAlCoda",
                            (true, _) => "DalSegno",
                        };
                        cur_navigation.get_or_insert_with(|| mark.to_string());
                        in_jump = false;
                    }
                    "symbol" if in_breath => {
                        breath_symbol = t.trim().to_string();
                    }
                    "Breath" if in_breath => {
                        let articulation = if breath_symbol.to_ascii_lowercase().contains("caesura")
                        {
                            Articulation::Caesura
                        } else {
                            Articulation::BreathMark
                        };
                        if let Some(note) = cur_voices[measure_voice_index.min(3)].last_mut()
                            && !note.articulations.contains(&articulation)
                        {
                            note.articulations.push(articulation);
                        }
                        in_breath = false;
                    }

                    // MuseScore harmony labels remain available as display text while the
                    // bounded harmonyInfo fields are projected into canonical ChordSymbol data.
                    "name" if in_harmony => {
                        harmony_name = t.to_string();
                    }
                    "root" if in_harmony => {
                        harmony_root =
                            t.trim().parse::<i32>().ok().filter(|value| {
                                (MIN_HARMONY_TPC..=MAX_HARMONY_TPC).contains(value)
                            });
                    }
                    "base" | "bass" if in_harmony => {
                        harmony_bass =
                            t.trim().parse::<i32>().ok().filter(|value| {
                                (MIN_HARMONY_TPC..=MAX_HARMONY_TPC).contains(value)
                            });
                    }
                    "placement" if in_harmony => {
                        harmony_placement = Some(t.trim().to_string());
                    }
                    "function" if in_harmony => {
                        let value = t.trim();
                        harmony_function = (!value.is_empty()).then(|| value.to_string());
                    }
                    "Harmony" if in_harmony => {
                        if let Some(root) = harmony_root {
                            pending_chord_symbol = Some(mscx_chord_symbol(
                                root,
                                &harmony_name,
                                harmony_bass,
                                harmony_placement.take(),
                                harmony_function.take(),
                            ));
                        }
                        // Without a root the chord cannot be a symbol; keep its text.
                        if harmony_root.is_none() && !harmony_name.trim().is_empty() {
                            cur_texts.push({
                                let mut value = StyledText::new(
                                    TextStyle::ChordSymbol,
                                    harmony_name.trim().to_string(),
                                );
                                value.placement = harmony_placement.clone();
                                value
                            });
                        }
                        in_harmony = false;
                    }
                    "style" if in_text_element => {
                        let style = t.to_ascii_lowercase();
                        mscx_text_style = if style.contains("chord") {
                            TextStyle::ChordSymbol
                        } else if style.contains("rehearsal") {
                            TextStyle::RehearsalMark
                        } else if style.contains("technique") {
                            TextStyle::Technique
                        } else if style.contains("lyric") {
                            TextStyle::Lyrics
                        } else if style.contains("figured") {
                            TextStyle::FiguredBass
                        } else if style.contains("expression") || style.contains("tempo") {
                            TextStyle::Expression
                        } else {
                            TextStyle::Generic
                        };
                    }
                    "text" if in_text_element => {
                        mscx_text_value = t.to_string();
                    }
                    "Text" if in_text_element => {
                        if !mscx_text_value.trim().is_empty() {
                            let styled = StyledText::new(
                                mscx_text_style,
                                mscx_text_value.trim().to_string(),
                            );
                            if mscx_text_is_score_level {
                                score_texts.push(styled);
                            } else {
                                cur_texts.push(styled);
                            }
                        }
                        in_text_element = false;
                        mscx_text_is_score_level = false;
                    }
                    "StaffText" | "Expression" | "SystemText" if in_text_element => {
                        if !mscx_text_value.trim().is_empty() {
                            let styled = {
                                let mut value = StyledText::new(
                                    mscx_text_style,
                                    mscx_text_value.trim().to_string(),
                                );
                                value.offset_x = mscx_text_offset_x;
                                value.offset_y = mscx_text_offset_y;
                                value
                            };
                            if mscx_text_is_score_level {
                                score_texts.push(styled);
                            } else {
                                cur_texts.push(styled);
                            }
                        }
                        in_text_element = false;
                        mscx_text_is_score_level = false;
                    }
                    "VBox" => {
                        in_vbox = false;
                    }
                    "digit" if in_figured_bass_item => {
                        figured_bass_number = t.to_string();
                    }
                    "prefix" if in_figured_bass_item => {
                        figured_bass_prefix = mscx_figured_bass_modifier(t);
                    }
                    "suffix" if in_figured_bass_item => {
                        figured_bass_suffix = mscx_figured_bass_modifier(t);
                    }
                    "continuationLine" if in_figured_bass_item => {
                        figured_bass_extender = matches!(t.trim(), "1" | "true");
                    }
                    "FiguredBassItem" if in_figured_bass_item => {
                        if !figured_bass_number.is_empty() {
                            cur_figured_bass.push({
                                let mut value = FiguredBassFigure::default();
                                value.number = figured_bass_number.clone();
                                value.prefix = figured_bass_prefix.clone();
                                value.suffix = figured_bass_suffix.clone();
                                value.extender = figured_bass_extender;
                                value
                            });
                        }
                        in_figured_bass_item = false;
                    }
                    "FiguredBass" if in_figured_bass => {
                        if !cur_figured_bass.is_empty() {
                            let display = cur_figured_bass
                                .iter()
                                .map(|figure| {
                                    format!(
                                        "{}{}{}",
                                        mscx_figured_bass_display_modifier(
                                            figure.prefix.as_deref()
                                        ),
                                        figure.number,
                                        mscx_figured_bass_display_modifier(
                                            figure.suffix.as_deref()
                                        )
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(" ");
                            cur_texts.push(StyledText::new(TextStyle::FiguredBass, display));
                        }
                        in_figured_bass = false;
                    }

                    // Chord content
                    "durationType" if in_chord || in_rest_elem => {
                        chord_duration = Some(mscz_duration_type(t));
                    }
                    "dots" if in_chord || in_rest_elem => {
                        chord_dots = t.parse().unwrap_or(0);
                    }
                    // MuseScore 3.x: <voice> is a text element inside Chord/Rest
                    "voice" if (in_chord || in_rest_elem) && !in_note_elem => {
                        let v: usize = t.parse().unwrap_or(1);
                        chord_voice = v.saturating_sub(1).min(3);
                    }
                    // Feature M: MuseScore 4.x voice wrapper end
                    "voice" if in_measure_voice_wrapper && !in_chord && !in_rest_elem => {
                        in_measure_voice_wrapper = false;
                        voice_has_backward_location = false;
                        voice_backward_beats = 0.0;
                        voice_backward = (0, 1);
                        backward_base = None;
                        backward_event_onset = None;
                        measure_voice_index += 1;
                    }

                    // Note fields
                    "pitch" if in_note_elem => {
                        note_midi = t.parse().unwrap_or(60);
                    }
                    "tpc" if in_note_elem => {
                        note_tpc = t.parse().unwrap_or(14);
                    }
                    "createMultiMeasureRests" => {
                        create_multi_measure_rests = t.trim() == "1";
                    }
                    "tpc2" if in_note_elem => {
                        note_tpc2 = t.parse().ok();
                    }
                    "ghost" if in_note_elem => {
                        note_ghost = t.trim() == "1";
                    }
                    "subtype" if in_accidental => {
                        note_microtone_cents = match t {
                            "quarter-sharp" | "quartersharp" | "qs" => 50,
                            "quarter-flat" | "quarterflat" | "qf" => -50,
                            _ => 0,
                        };
                    }
                    // `<bracket>` 1–3: parentheses, brackets or braces; `<role>1`: placed by the
                    // user (a cautionary accidental).
                    "bracket" if in_accidental => {
                        if t != "0" {
                            note_accidental_display = AccidentalDisplay::Parenthesized;
                        }
                    }
                    "role" if in_accidental => {
                        if t == "1" && note_accidental_display == AccidentalDisplay::Auto {
                            note_accidental_display = AccidentalDisplay::Cautionary;
                        }
                    }
                    "string" if in_note_elem => {
                        note_tab_string = t.parse::<u8>().ok();
                    }
                    "fret" if in_note_elem => {
                        note_tab_fret = t.parse::<u8>().ok();
                    }
                    // MuseScore writes `<Fingering><text>2</text></Fingering>`; older acorde
                    // files hold the digit directly.
                    "text" if in_fingering => {
                        fingering_text = t.to_string();
                    }
                    "Fingering" if in_note_elem => {
                        let value = if fingering_text.is_empty() {
                            t
                        } else {
                            fingering_text.trim()
                        };
                        if let Ok(fingering) = value.parse::<u8>() {
                            note_fingerings.push(fingering);
                        }
                        in_fingering = false;
                        fingering_text.clear();
                    }
                    "lines" if in_staff_type => {
                        if let Ok(lines) = t.parse::<u8>() {
                            staff_type_lines = lines;
                        }
                    }
                    "string" if in_string_data && in_staff_type && staff_type_is_tab => {
                        if let Ok(tuning) = t.parse::<i16>() {
                            staff_tuning.push(tuning);
                        }
                    }
                    "StringData" if in_string_data => {
                        in_string_data = false;
                    }
                    "StaffType" if in_staff_type => {
                        let sid = current_staff_id.unwrap_or(1);
                        let lines = staff_type_lines.max(1);
                        staff_presentation_lines.insert(sid, lines);
                        if staff_type_is_tab {
                            let mut tuning = std::mem::take(&mut staff_tuning);
                            tuning.truncate(lines as usize);
                            if tuning.len() < lines as usize {
                                tuning.resize(lines as usize, 0);
                            }
                            staff_tablature.insert(
                                sid,
                                TablatureConfig {
                                    lines,
                                    tuning_midi: tuning,
                                    capo: 0,
                                },
                            );
                        }
                        in_staff_type = false;
                        staff_type_is_tab = false;
                    }
                    "Accidental" if in_accidental => {
                        in_accidental = false;
                    }

                    "measures" | "staves" | "voices" if in_tie_prev_location => {
                        if let Some(location) = note_tie_source.as_mut() {
                            let (number, invalid) = match name.as_str() {
                                "measures" => {
                                    (&mut location.measures, &mut location.invalid_measures)
                                }
                                "staves" => (&mut location.staves, &mut location.invalid_staves),
                                "voices" => (&mut location.voices, &mut location.invalid_voices),
                                _ => unreachable!(),
                            };
                            match t.trim().parse::<i32>() {
                                Ok(value) => {
                                    *number = value;
                                    *invalid = None;
                                }
                                Err(_) => {
                                    *number = 0;
                                    *invalid = Some(t.trim().to_string());
                                }
                            }
                        }
                    }
                    "fractions" if in_tie_prev_location => {
                        if let Some(location) = note_tie_source.as_mut() {
                            location.fractions = Some(t.trim().to_string());
                        }
                    }
                    "location" if in_tie_prev_location => in_tie_prev_location = false,
                    "prev" if in_tie_prev => in_tie_prev = false,
                    "partialSpannerDirection" if in_partial_tie => {
                        note_partial_incoming = t.trim() == "incoming";
                    }
                    "PartialTie" if in_partial_tie => in_partial_tie = false,
                    // Note-level Spanner/Tie
                    "next" if in_spanner => {}
                    "Spanner" if in_spanner => {
                        if spanner_is_tie {
                            chord_tie_start |= spanner_has_next;
                            chord_tie_end |= spanner_has_prev;
                            note_tie_start |= spanner_has_next;
                            note_tie_end |= spanner_has_prev;
                        }
                        if spanner_is_glissando {
                            chord_glissando.0 |= spanner_has_next;
                            chord_glissando.1 |= spanner_has_prev;
                        }
                        spanner_is_glissando = false;
                        in_spanner = false;
                        in_tie_prev = false;
                        in_tie_prev_location = false;
                        spanner_is_tie = false;
                        spanner_has_next = false;
                        spanner_has_prev = false;
                    }

                    // Feature L: Chord-level Slur Spanner
                    "Spanner" if in_chord_slur_spanner => {
                        if chord_slur_has_next {
                            chord_slur_start = true;
                            if !chord_slur_location.invalid
                                && (chord_slur_location.voice_delta != 0
                                    || chord_slur_location.staff_delta != 0)
                            {
                                chord_cross_slurs.push(chord_slur_location.clone());
                            }
                        }
                        if chord_slur_has_prev {
                            chord_slur_end = true;
                        }
                        in_chord_slur_spanner = false;
                    }

                    // Feature J: Volta Spanner
                    "beginText" | "text" if in_volta_spanner => {
                        volta_text = t.to_string();
                    }
                    "endings" if in_volta_spanner => {
                        volta_endings = t.to_string();
                    }
                    "measures" if in_volta_spanner && volta_in_prev => {
                        volta_prev_is_prior_measure = t.trim().parse::<i32>().is_ok_and(|n| n < 0);
                    }
                    "prev" if in_volta_spanner => {
                        volta_in_prev = false;
                    }
                    "Spanner" if in_volta_spanner => {
                        if volta_has_prev && !volta_has_body && !volta_has_next {
                            // A within-bar end marker closes a volta already begun in this
                            // measure. Otherwise it closes the previous bar's volta.
                            if !volta_prev_is_prior_measure
                                && let Some(current) = cur_volta.as_mut()
                            {
                                current.kind = if current.kind == "begin" {
                                    "begin_end".to_string()
                                } else {
                                    "end".to_string()
                                };
                            } else if let Some(previous) = staff_measures
                                .get_mut(&current_staff_id.unwrap_or(1))
                                .and_then(|measures| measures.last_mut())
                                .and_then(|measure| measure.volta.as_mut())
                            {
                                previous.kind = if previous.kind == "begin" {
                                    "begin_end".to_string()
                                } else {
                                    "end".to_string()
                                };
                            } else if let Some(previous) = staff_measures
                                .get_mut(&current_staff_id.unwrap_or(1))
                                .and_then(|measures| measures.last_mut())
                            {
                                previous.volta = Some(VoltaBracket {
                                    number: open_volta_number.unwrap_or(1),
                                    kind: "end".to_string(),
                                    numbers: std::mem::take(&mut open_volta_numbers),
                                });
                            }
                            open_volta_number = None;
                        } else {
                            let label = if volta_text.trim().is_empty() {
                                volta_endings.as_str()
                            } else {
                                volta_text.as_str()
                            };
                            let number = parse_volta_number(label);
                            // `<endings>1,2</endings>`: the passes the ending is played on.
                            let passes = VoltaBracket::parse_passes(&volta_endings);
                            let numbers = if passes.len() > 1 { passes } else { Vec::new() };
                            let number = numbers.first().copied().unwrap_or(number);
                            let kind = if volta_has_next { "begin" } else { "begin_end" };
                            open_volta_number = volta_has_next.then_some(number);
                            open_volta_numbers = numbers.clone();
                            cur_volta = Some(VoltaBracket {
                                number,
                                kind: kind.to_string(),
                                numbers,
                            });
                        }
                        in_volta_spanner = false;
                    }

                    // Feature J: endRepeat barline
                    "endRepeat" if in_measure => {
                        cur_barline_right = Barline::RepeatEnd;
                    }

                    // Feature K: Dynamic
                    "subtype" if in_dynamic_elem => {
                        pending_dynamic = parse_dynamic_str(t);
                    }
                    "Dynamic" if in_dynamic_elem => {
                        in_dynamic_elem = false;
                    }

                    // Feature K: Lyrics
                    "text" if in_lyrics_elem => {
                        lyrics_text = t.to_string();
                    }
                    "syllabic" if in_lyrics_elem => {
                        lyrics_syllabic = t.to_string();
                    }
                    // A lyric spanning more than its own chord carries an extender line.
                    "ticks" | "ticks_f" if in_lyrics_elem => {
                        lyrics_extend = t
                            .trim()
                            .split('/')
                            .next()
                            .and_then(|value| value.parse::<i64>().ok())
                            .is_some_and(|value| value != 0);
                    }
                    "no" if in_lyrics_elem => {
                        lyrics_no = t
                            .trim()
                            .parse::<u8>()
                            .ok()
                            .and_then(|index| index.checked_add(1))
                            .filter(|verse| *verse <= acorde_core::VerseLyric::MAX_VERSE);
                    }
                    "Lyrics" if in_lyrics_elem => {
                        in_lyrics_elem = false;
                        if !lyrics_text.is_empty() {
                            chord_lyrics.push((
                                Some(lyrics_no.unwrap_or(1)),
                                Lyric {
                                    placement_above: None,
                                    text: std::mem::take(&mut lyrics_text),
                                    syllabic: if lyrics_syllabic.is_empty() {
                                        "single".to_string()
                                    } else {
                                        lyrics_syllabic.clone()
                                    },
                                    extend: lyrics_extend,
                                },
                            ));
                        }
                    }
                    "subtype" if in_arpeggio => {
                        chord_arpeggiate = Some(!matches!(
                            t.trim().to_ascii_lowercase().as_str(),
                            "down" | "downward"
                        ));
                    }
                    "Arpeggio" if in_arpeggio => {
                        in_arpeggio = false;
                    }
                    "subtype" if in_tremolo => {
                        chord_tremolo = Some(mscx_tremolo_level(t));
                        chord_tremolo_pair = t.trim().to_ascii_lowercase().starts_with('c');
                    }
                    "Tremolo" if in_tremolo => {
                        in_tremolo = false;
                    }
                    "subtype" if in_chord_line => {
                        chord_line_subtype = t.trim().to_string();
                    }
                    "ChordLine" if in_chord_line => {
                        let articulation = match chord_line_subtype.as_str() {
                            "1" | "fall" => Some(Articulation::Falloff),
                            "2" | "doit" => Some(Articulation::Doit),
                            "3" | "plop" => Some(Articulation::Plop),
                            "4" | "scoop" => Some(Articulation::Scoop),
                            _ => None,
                        };
                        if let Some(articulation) = articulation {
                            chord_articulations.push(articulation);
                        }
                        in_chord_line = false;
                    }
                    "subtype" if in_articulation => {
                        articulation_subtype = t.to_string();
                    }
                    "head" if in_note_elem => {
                        note_head = mscx_note_head(t);
                    }
                    "stemDirection" if in_chord && !in_note_elem => {
                        chord_stem_up = match t.trim().to_ascii_lowercase().as_str() {
                            "up" => Some(true),
                            "down" => Some(false),
                            "auto" => None,
                            _ => None,
                        };
                    }
                    "StemDirection" if in_beam => {
                        beam_stem_up = match t.trim().to_ascii_lowercase().as_str() {
                            "up" => Some(true),
                            "down" => Some(false),
                            "auto" => None,
                            _ => None,
                        };
                    }
                    "BeamMode" if in_chord && !in_note_elem => {
                        chord_explicit_unbeamed = t.trim().eq_ignore_ascii_case("no");
                        chord_beam = match t.trim().to_ascii_lowercase().as_str() {
                            "begin" => BeamState::Begin,
                            "continue" | "mid" => BeamState::Continue,
                            "end" => BeamState::End,
                            _ => BeamState::None,
                        };
                    }
                    "Beam" if in_beam => {
                        if let Some(stem_up) = beam_stem_up {
                            let voice = last_voice_index.min(3);
                            let start = beam_group_starts[voice].min(cur_voices[voice].len());
                            for note in &mut cur_voices[voice][start..] {
                                note.stem_up = Some(stem_up);
                            }
                        }
                        beam_group_starts[last_voice_index.min(3)] =
                            cur_voices[last_voice_index.min(3)].len();
                        in_beam = false;
                    }
                    "Articulation" | "Ornament" if in_articulation => {
                        if let Some(articulation) = mscx_articulation(&articulation_subtype) {
                            chord_articulations.push(articulation);
                        }
                        in_articulation = false;
                    }
                    "actualNotes" if in_tuplet => {
                        tuplet_actual_notes = t.parse::<u8>().ok();
                    }
                    "normalNotes" if in_tuplet => {
                        tuplet_normal_notes = t.parse::<u8>().ok();
                    }
                    "Tuplet" if in_tuplet => {
                        if let (Some(actual_notes), Some(normal_notes)) = (
                            tuplet_actual_notes.filter(|value| *value > 0),
                            tuplet_normal_notes.filter(|value| *value > 0),
                        ) {
                            current_tuplet = Some(TupletInfo {
                                actual_notes,
                                normal_notes,
                            });
                        }
                        in_tuplet = false;
                    }

                    // Note close
                    "Note" if in_note_elem => {
                        // A transposing staff keeps written pitches: the concert pitch moved by
                        // the instrument's interval, spelled by `tpc2` when present.
                        let transpose = current_staff_id
                            .and_then(|id| staff_transpose.get(&id))
                            .copied()
                            .unwrap_or(0);
                        let pitch = if transpose == 0 {
                            tpc_midi_to_pitch(note_tpc, note_midi)
                        } else {
                            let written = note_midi - i32::from(transpose);
                            match note_tpc2 {
                                Some(tpc2) => tpc_midi_to_pitch(tpc2, written),
                                None => Pitch::from_midi(written.clamp(0, 127) as u8, false),
                            }
                        };
                        chord_pitches.push(Pitch::with_microtone(
                            pitch.step,
                            pitch.octave,
                            pitch.alter,
                            note_microtone_cents,
                        ));
                        if let (Some(string), Some(fret)) = (note_tab_string, note_tab_fret) {
                            chord_tab_positions.push(TabPosition { string, fret });
                        }
                        chord_tie_starts.push(note_tie_start);
                        chord_accidentals.push(note_accidental_display);
                        chord_ghosts.push(note_ghost);
                        chord_pitch_fingerings.push(note_fingerings.first().copied());
                        chord_fingerings.extend(note_fingerings.iter().copied());
                        chord_tie_ends.push(note_tie_end);
                        chord_partial_incoming.push(note_partial_incoming);
                        chord_tie_sources.push(note_tie_source.take());
                        chord_notes_hidden += usize::from(note_hidden);
                        in_note_elem = false;
                    }

                    // Chord close
                    "Chord" if in_chord => {
                        let dur = chord_duration.clone().unwrap_or(Duration::Quarter);
                        if !chord_pitches.is_empty() {
                            let mut note = Note::new(chord_pitches[0].clone(), dur);
                            note.dot_count = chord_dots;
                            if std::mem::take(&mut pending_fermata) {
                                note.articulations.push(Articulation::Fermata);
                            }
                            note.tie_start = chord_tie_start;
                            (note.glissando_start, note.glissando_end) = chord_glissando;
                            note.tie_end = chord_tie_end;
                            note.slur_start = chord_slur_start;
                            note.slur_end = chord_slur_end;
                            note.pitches = chord_pitches.clone();
                            note.set_pitch_ties(&chord_tie_starts, &chord_tie_ends);
                            if chord_partial_incoming.contains(&true) {
                                note.pitch_incoming_partial_ties = chord_partial_incoming.clone();
                            }
                            if chord_tie_sources.iter().any(Option::is_some) {
                                note.pitch_tie_sources = chord_tie_sources.clone();
                            }
                            if chord_accidentals
                                .iter()
                                .any(|display| *display != AccidentalDisplay::Auto)
                            {
                                note.pitch_accidentals = chord_accidentals.clone();
                            }
                            if chord_ghosts.contains(&true) {
                                note.pitch_parentheses = chord_ghosts.clone();
                            }
                            note.tab_positions = chord_tab_positions.clone();
                            note.tab_position = note.tab_positions.first().cloned();
                            note.fingerings = chord_fingerings.clone();
                            note.fingering = note.fingerings.first().copied();
                            if chord_pitches.len() > 1
                                && chord_pitch_fingerings.iter().any(Option::is_some)
                            {
                                note.pitch_fingerings = chord_pitch_fingerings.clone();
                            }
                            note.guitar_technique = note_technique.clone();
                            note.tuplet = current_tuplet.clone();
                            note.is_grace = chord_is_grace;
                            note.grace_slash = chord_grace_slash;
                            note.arpeggiate = chord_arpeggiate;
                            note.hidden = chord_notes_hidden == chord_pitches.len();
                            // Held as the target's score-wide staff id until the part's staves
                            // are known (`assemble_score` maps it to an index in the part).
                            note.cross_staff = current_staff_id
                                .and_then(|id| i64::try_from(id).ok())
                                .map(|id| id + chord_staff_move)
                                .filter(|_| chord_staff_move != 0)
                                .and_then(|target| usize::try_from(target).ok())
                                .map(|target_staff| acorde_core::CrossStaff {
                                    target_staff,
                                    target_voice: None,
                                });
                            note.stem_up = chord_stem_up;
                            note.beam = chord_beam;
                            note.explicit_unbeamed = chord_explicit_unbeamed;
                            note.note_head = note_head.clone();
                            note.chord_symbol = pending_chord_symbol.take();
                            if let Some(level) = chord_tremolo {
                                if chord_tremolo_pair {
                                    note.tremolo_pair = Some("start".into());
                                }
                                note.articulations.push(Articulation::Tremolo(level));
                            }
                            note.articulations
                                .extend(chord_articulations.iter().cloned());
                            if let Some(dyn_val) = pending_dynamic.take() {
                                note.dynamic = Some(dyn_val);
                            }
                            crate::assign_note_verses(&mut note, std::mem::take(&mut chord_lyrics));
                            let v = chord_voice.min(3);
                            if !note.is_grace {
                                if let Some((kind, above)) = pending_hairpin[v].take() {
                                    note.hairpin_start = Some(kind);
                                    note.hairpin_above = above;
                                }
                                note.pedal_start |= std::mem::take(&mut pending_pedal[v]);
                                if let Some(kind) = pending_ottava[v].take() {
                                    note.ottava_start = Some(kind);
                                }
                                note.slur_start |= std::mem::take(&mut pending_slur[v]);
                                if std::mem::take(&mut pending_trill[v]) {
                                    note.trill_line_start = true;
                                    if !note.articulations.contains(&Articulation::Trill) {
                                        note.articulations.push(Articulation::Trill);
                                    }
                                }
                            }
                            let staff_id = current_staff_id.unwrap_or(1);
                            let measure = staff_measures.get(&staff_id).map_or(0, Vec::len);
                            if backward_event_onset.is_some() {
                                // Moved to another voice once the bar closes, so a
                                // cross-voice slur from it cannot be located here.
                                chord_cross_slurs.clear();
                            }
                            for location in chord_cross_slurs.drain(..) {
                                cross_voice_slurs.push(CrossVoiceSlur {
                                    staff_id,
                                    measure,
                                    voice: v,
                                    note: cur_voices[v].len(),
                                    location,
                                });
                            }
                            if let Some(onset) = backward_event_onset.take() {
                                let length = mscx_event_whole_fraction(&note)?;
                                backward_events.push((onset, note));
                                advance_mscx_backward_cursor(
                                    &mut cur_voices[measure_voice_index.min(3)],
                                    &mut voice_backward,
                                    length,
                                )?;
                                voice_has_backward_location = voice_backward.0 != 0;
                                if !voice_has_backward_location {
                                    backward_base = None;
                                }
                                voice_backward_beats =
                                    voice_backward.0 as f64 * 4.0 / voice_backward.1 as f64;
                            } else {
                                cur_voices[v].push(note);
                            }
                        }
                        backward_event_onset = None;
                        in_chord = false;
                    }

                    // Rest close
                    "Rest" if in_rest_elem => {
                        let dur = chord_duration.clone().unwrap_or(Duration::Quarter);
                        let mut rest = Note::rest(dur);
                        rest.dot_count = chord_dots;
                        rest.tuplet = current_tuplet.clone();
                        if std::mem::take(&mut pending_fermata) {
                            rest.articulations.push(Articulation::Fermata);
                        }
                        rest.hidden = rest_hidden;
                        let v = chord_voice.min(3);
                        // Lines may start on a rest (a hairpin under a rest before the entry).
                        if let Some((kind, above)) = pending_hairpin[v].take() {
                            rest.hairpin_start = Some(kind);
                            rest.hairpin_above = above;
                        }
                        rest.pedal_start = std::mem::take(&mut pending_pedal[v]);
                        rest.ottava_start = pending_ottava[v].take();
                        if let Some(onset) = backward_event_onset.take() {
                            let length = mscx_event_whole_fraction(&rest)?;
                            backward_events.push((onset, rest));
                            advance_mscx_backward_cursor(
                                &mut cur_voices[measure_voice_index.min(3)],
                                &mut voice_backward,
                                length,
                            )?;
                            voice_has_backward_location = voice_backward.0 != 0;
                            if !voice_has_backward_location {
                                backward_base = None;
                            }
                            voice_backward_beats =
                                voice_backward.0 as f64 * 4.0 / voice_backward.1 as f64;
                        } else {
                            cur_voices[v].push(rest);
                        }
                        pending_chord_symbol = None;
                        in_rest_elem = false;
                    }

                    _ => {}
                }
            }

            // ── Empty events ──────────────────────────────────────────────────
            Ok(Event::Empty(ref e)) => {
                element_count += 1;
                if ignored_score_depth.is_some() {
                    continue;
                }
                let name = local_name_str(e.local_name().as_ref());
                match name.as_str() {
                    "channelSwitch" if in_measure && in_text_element => {
                        if let Some(channel_name) = attr_str(e, b"name") {
                            let voice = attr_usize(e, b"voice").unwrap_or(0);
                            let position_beats = cur_voices[measure_voice_index.min(3)]
                                .iter()
                                .map(Note::beats)
                                .sum::<f64>()
                                + voice_backward_beats;
                            cur_channel_switches.push(acorde_core::VoiceChannelSwitch {
                                voice,
                                position_beats,
                                channel_name,
                            });
                        }
                    }
                    // An empty MuseScore 4 voice wrapper occupies a slot just as
                    // <voice></voice> does; otherwise later voices shift left.
                    "voice" if in_measure && !in_chord && !in_rest_elem => {
                        measure_voice_index += 1;
                    }
                    "Staff" if in_part => {
                        cur_part_staff_count += 1;
                        cur_part_staff_ids.push(attr_usize(e, b"id"));
                        cur_part_default_clefs.push(None);
                    }
                    "bracket" if in_part => {
                        let symbol = match attr_str(e, b"type").as_deref() {
                            Some("2") | Some("brace") => PartGroupSymbol::Brace,
                            Some("3") | Some("line") => PartGroupSymbol::Line,
                            _ => PartGroupSymbol::Bracket,
                        };
                        if let Some(span) = attr_usize(e, b"span") {
                            cur_part_staff_group_specs.push(StaffGroupSpec {
                                symbol,
                                span,
                                barlines_connect: false,
                            });
                        }
                    }
                    "program" if in_channel => {
                        if let Some(v) = attr_str(e, b"value") {
                            candidate_channel_program = v.parse().unwrap_or(0);
                        }
                    }
                    "Bend" if in_note_elem => {
                        note_technique = Some(GuitarTechnique::Bend);
                    }
                    "offset" if in_text_element => {
                        mscx_text_offset_x = attr_str(e, b"x").and_then(|value| value.parse().ok());
                        mscx_text_offset_y = attr_str(e, b"y").and_then(|value| value.parse().ok());
                    }
                    "Slide" if in_note_elem => {
                        note_technique = Some(GuitarTechnique::Slide);
                    }
                    "HammerOn" if in_note_elem => {
                        note_technique = Some(GuitarTechnique::HammerOn);
                    }
                    "PullOff" if in_note_elem => {
                        note_technique = Some(GuitarTechnique::PullOff);
                    }
                    "next" if in_spanner => {
                        spanner_has_next = true;
                    }
                    "prev" if in_spanner => {
                        spanner_has_prev = true;
                    }
                    "acciaccatura" | "grace8" | "grace16" | "grace32" | "grace64"
                        if in_chord && !in_note_elem =>
                    {
                        chord_is_grace = true;
                        chord_grace_slash = true;
                    }
                    "appoggiatura" | "grace4" if in_chord && !in_note_elem => {
                        chord_is_grace = true;
                    }
                    "Arpeggio" if in_chord && !in_note_elem => {
                        chord_arpeggiate = Some(true);
                    }
                    "Tremolo" if in_chord && !in_note_elem => {
                        chord_tremolo = Some(1);
                    }
                    // Feature J: Repeat Start barline (empty element)
                    "startRepeat" if in_measure => {
                        cur_barline_left = Barline::RepeatStart;
                    }
                    "endTuplet" if in_measure => {
                        current_tuplet = None;
                    }
                    _ => {}
                }
            }

            // ── Text events ───────────────────────────────────────────────────
            Ok(Event::Text(ref e)) => {
                if ignored_score_depth.is_some() {
                    continue;
                }
                if let Ok(t) = e.decode()
                    && let Ok(t) = quick_xml::escape::unescape(&t)
                {
                    text.push_str(&t);
                }
            }
            Ok(Event::GeneralRef(ref e)) => {
                if ignored_score_depth.is_some() {
                    continue;
                }
                let reference = format!("&{};", String::from_utf8_lossy(e.as_ref()));
                if let Ok(decoded) = quick_xml::escape::unescape(&reference) {
                    text.push_str(&decoded);
                }
            }

            _ => {}
        }
    }

    if element_count == 0 {
        return Err(Error::Xml("empty document".into()));
    }
    for measures in staff_measures.values_mut() {
        close_final_volta(measures);
    }

    let (mut score, staff_ids) = assemble_score(
        base_score,
        metadata,
        score_texts,
        parts_meta,
        staff_measures,
        staff_clefs,
        StaffAssemblyData {
            tablature: staff_tablature,
            presentation_lines: staff_presentation_lines,
            transpose: staff_transpose,
            order: score_staff_order,
        },
    )?;
    if let Some(bpm) = staff_ids
        .first()
        .and_then(|ids| ids.first())
        .and_then(|id| hidden_opening_tempos.get(id))
    {
        score.settings.tempo_bpm = *bpm;
    }
    resolve_cross_voice_slurs(&mut score, &staff_ids, cross_voice_slurs);
    if create_multi_measure_rests {
        mark_multi_measure_rests(&mut score);
    }
    Ok(score)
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

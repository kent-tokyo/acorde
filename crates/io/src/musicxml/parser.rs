use crate::Error;
use crate::gap::append_gap_rests;
use acorde_core::{
    AccidentalDisplay, AccordionRegistration, Articulation, Barline, BellowsDirection, BellowsMark,
    ChordDegree, ChordSymbol, Clef, Duration, Dynamic, FiguredBassFigure, FiguredBassGroup,
    GuitarTechnique, HairpinKind, HarpPedalDiagram, HarpPedalPosition, KeySignature, Lyric,
    Measure, MeasureLength, MetronomeMark, MidiControlChange, MidiProgramChange, NotationSpanner,
    NotationSpannerKind, Note, NoteAddr, NoteHead, OttavaKind, Part, PartGroup, PartGroupSymbol,
    PercussionInstrument, Pitch, Score, Staff, StaffGroup, StaffKind, Step, StyledText, TextStyle,
    TimeSignature, TimeSymbol, TupletBoundary, TupletInfo, VerseLyric, VoltaBracket,
};
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;
use std::collections::HashMap;

use super::attributes::{attr_is_yes, attr_present, attr_str, invisible_color};
use super::{pan_to_cc, volume_to_cc};

mod empty;
mod end;
mod end_direction;
mod end_harmony;
mod end_measure;
mod end_note;
mod end_part;
mod finish;
mod start;
mod state;
use state::*;

// MusicXML puts a new-page/new-system directive at the start of the next
// measure, whereas the score model stores a break after the previous one.
fn apply_print_breaks(
    score: &mut Score,
    part_index: Option<usize>,
    print: &BytesStart<'_>,
    diagnostics: &mut Vec<crate::Diagnostic>,
) {
    for (attribute, value) in [
        (
            "new-system",
            attr_str(print, "new-system").filter(|s| s == "no"),
        ),
        (
            "new-page",
            attr_str(print, "new-page").filter(|s| s == "no"),
        ),
        ("blank-page", attr_str(print, "blank-page")),
        ("page-number", attr_str(print, "page-number")),
    ] {
        if let Some(value) = value {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.unsupported-print-pagination-attribute",
                "this print pagination constraint is not represented by the score model",
            );
            diagnostic.source_location =
                Some(format!("/score-partwise/part/measure/print/@{attribute}"));
            diagnostic.preserved_value = Some(value);
            diagnostics.push(diagnostic);
        }
    }
    let Some(staff) = part_index
        .and_then(|index| score.parts.get_mut(index))
        .and_then(|part| part.staves.first_mut())
    else {
        return;
    };
    let Some(previous) = staff.measures.len().checked_sub(2) else {
        return;
    };
    staff.measures[previous].system_break |= attr_is_yes(print, "new-system");
    staff.measures[previous].page_break |= attr_is_yes(print, "new-page");
}

fn attach_pending_figured_bass(
    measure: &mut Measure,
    groups: &mut Vec<FiguredBassGroup>,
    texts: &mut Vec<StyledText>,
    note_position_beats: f64,
    voice: usize,
) {
    for group in groups.iter_mut() {
        group.position_beats += note_position_beats;
        group.voice = voice;
    }
    for text in texts.iter_mut() {
        let position = text.position_beats.unwrap_or(0.0) + note_position_beats;
        text.position_beats = (position != 0.0).then_some(position);
    }
    measure.figured_bass_groups.append(groups);
    measure.texts.append(texts);
}

fn figured_bass_modifier_display(value: &str) -> &str {
    acorde_core::FiguredBassFigure::modifier_display(value)
}

pub(super) const MAX_ELEMENTS: usize = 500_000;
pub(super) const MAX_MUSICXML_BYTES: usize = 64 * 1024 * 1024;
const MAX_PARTS: usize = 64;
const MAX_MEASURES: usize = 10_000;
const MAX_STAVES: usize = 32;
const MAX_NOTES_PER_VOICE: usize = 50_000;
const MAX_SOURCE_VOICE_NUMBER: u32 = 1_000_000;
/// Sum the beats/beat-type pairs of a composite or multiple time signature into one meter
/// of the same length, such as 3/8 + 2/8 + 3/4 = 11/8. `None` when a beat type is not a
/// power of two or the result does not fit the model.
fn combine_time_signatures(parts: &[(u32, u32)]) -> Option<TimeSignature> {
    if parts.is_empty()
        || parts
            .iter()
            .any(|&(beats, beat_type)| beats == 0 || !beat_type.is_power_of_two())
    {
        return None;
    }
    let denominator = parts.iter().map(|&(_, beat_type)| beat_type).max()?;
    let numerator = parts.iter().try_fold(0u32, |total, &(beats, beat_type)| {
        total.checked_add(beats.checked_mul(denominator / beat_type)?)
    })?;
    Some(TimeSignature {
        numerator: u8::try_from(numerator).ok()?,
        denominator: u8::try_from(denominator).ok()?,
    })
}

/// The tuplet ratio that makes a note of `nominal_beats` last `duration_ticks`, when the
/// written `(actual, normal)` ratio misses the duration by a whole division or more (a
/// nested tuplet that writes one level only) and a ratio that fits the model exists.
/// Otherwise the written ratio.
fn tuplet_ratio_from_duration(
    nominal_beats: f64,
    written: (u8, u8),
    duration_ticks: u32,
    divisions: u32,
) -> (u8, u8) {
    if duration_ticks == 0 || divisions == 0 || nominal_beats.is_nan() || nominal_beats <= 0.0 {
        return written;
    }
    // Exporters round a tuplet's duration to whole divisions; only a difference of a
    // whole division or more means the written ratio is not the sounding one.
    let written_ticks =
        nominal_beats * f64::from(divisions) * f64::from(written.1) / f64::from(written.0);
    if (written_ticks - f64::from(duration_ticks)).abs() < 1.0 {
        return written;
    }
    // nominal / sounding = actual / normal. Nominal beats are dyadic, so scale to integers.
    let mut scale = 1u64;
    while (nominal_beats * scale as f64).fract() != 0.0 {
        if scale >= 1 << 12 {
            return written;
        }
        scale *= 2;
    }
    let actual = (nominal_beats * scale as f64) as u64 * u64::from(divisions);
    let normal = u64::from(duration_ticks) * scale;
    let gcd = {
        let (mut a, mut b) = (actual, normal);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a.max(1)
    };
    match (u8::try_from(actual / gcd), u8::try_from(normal / gcd)) {
        (Ok(actual), Ok(normal)) if actual > 0 && normal > 0 => (actual, normal),
        _ => written,
    }
}

/// First synthetic number given to a `<voice>` that is a name, not a number.
const NAMED_VOICE_BASE: u32 = 900_000;
const MAX_NAMED_VOICES: usize = 64;
pub(super) const MAX_DEPTH: usize = 64;
type ParsedPartSymbol = (PartGroupSymbol, Option<usize>, Option<usize>);

/// A first-page credit without `<credit-type>`, centered above the music.
struct UntypedCredit {
    font_size: f32,
    default_y: Option<f32>,
    text: String,
}

/// Credits written without `<credit-type>` (older exports) still print the score's title:
/// on the first page, the largest centered credit above the music is the title and the next
/// largest is the subtitle. Typed title credits win. A remaining credit set above the title
/// (a dedication) prints above it; one set below joins the subtitle.
fn apply_untyped_title_credits(
    metadata: &mut acorde_core::ScoreMetadata,
    credits: Vec<UntypedCredit>,
) {
    if !metadata.print_title.trim().is_empty() {
        return;
    }
    let mut credits = credits
        .into_iter()
        .filter(|credit| {
            !credit.text.is_empty()
                && credit.text != metadata.composer.trim()
                && credit.text != metadata.lyricist.trim()
                && credit.text != metadata.copyright.trim()
        })
        .collect::<Vec<_>>();
    let largest = |credits: &[UntypedCredit]| {
        credits
            .iter()
            .enumerate()
            .max_by(|(a_index, a), (b_index, b)| {
                a.font_size
                    .total_cmp(&b.font_size)
                    .then(b_index.cmp(a_index))
            })
            .map(|(index, _)| index)
    };
    let Some(title_index) = largest(&credits) else {
        return;
    };
    let title = credits.remove(title_index);
    metadata.print_title = title.text;
    let mut subtitle = Vec::new();
    if metadata.print_subtitle.trim().is_empty()
        && let Some(subtitle_index) = largest(&credits)
    {
        subtitle.push(credits.remove(subtitle_index).text);
    }
    // Remaining credits keep their place relative to the title, top to bottom.
    credits.sort_by(|a, b| {
        b.default_y
            .unwrap_or(f32::MIN)
            .total_cmp(&a.default_y.unwrap_or(f32::MIN))
    });
    let mut dedication = Vec::new();
    for credit in credits {
        match (credit.default_y, title.default_y) {
            (Some(y), Some(title_y)) if y > title_y => dedication.push(credit.text),
            _ => subtitle.push(credit.text),
        }
    }
    if !subtitle.is_empty() {
        if !metadata.print_subtitle.trim().is_empty() {
            subtitle.insert(0, std::mem::take(&mut metadata.print_subtitle));
        }
        metadata.print_subtitle = subtitle.join("\n");
    }
    if metadata.print_dedication.trim().is_empty() && !dedication.is_empty() {
        metadata.print_dedication = dedication.join("\n");
    }
}

/// Accept only the conventional external MusicXML DTD declaration.
///
/// `quick-xml` does not resolve the declaration, but accepting an internal subset would
/// unnecessarily widen the parser's input surface. MuseScore writes this public declaration
/// by default, so retain the compatibility path without admitting entity declarations.
/// Accept a MusicXML DOCTYPE with any external identifier, but never an internal subset.
///
/// The reader never dereferences external DTDs, so the public/system identifier is inert: old
/// Finale exports point at local paths (`"//D:/Program Files/MusicXML/partwise.dtd"`), some tools
/// use `SYSTEM`, and all of them must still open. Internal subsets (`[...]`), entity and
/// parameter-entity declarations remain rejected, as does a non-MusicXML root.
fn is_safe_musicxml_doctype(declaration: &str) -> bool {
    let Some(declaration) = Some(AsRef::<str>::as_ref(&declaration)) else {
        return false;
    };
    let normalized = declaration.trim().to_ascii_lowercase();
    if normalized.contains(['[', ']', '%', '<', '>']) || normalized.contains("entity") {
        return false;
    }
    let Some(rest) = normalized
        .strip_prefix("score-partwise")
        .or_else(|| normalized.strip_prefix("score-timewise"))
    else {
        return false;
    };
    let rest = rest.trim_start();
    rest.is_empty() || rest.starts_with("public") || rest.starts_with("system")
}

/// Acorde stores tablature tuning from low to high, while MusicXML technical string numbers
/// count from the highest string. Translate at the I/O boundary when tuning metadata is known.
fn musicxml_string_to_internal(string: u8, tab_lines: Option<u8>) -> u8 {
    match tab_lines {
        Some(lines) if string != 0 && string <= lines => lines + 1 - string,
        _ => string,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpannerAction {
    Start,
    Stop,
}

#[derive(Debug, Clone)]
struct ParsedSpannerEvent {
    kind: NotationSpannerKind,
    action: SpannerAction,
    number: u16,
    line_type: Option<String>,
    text: Option<String>,
    placement: Option<String>,
    ottava_size: Option<u8>,
}

#[derive(Debug, Clone)]
struct OpenSpanner {
    start: NoteAddr,
    line_type: Option<String>,
    text: Option<String>,
    placement: Option<String>,
    ottava_size: Option<u8>,
}

/// A hairpin start whose stop is resolved by time at the end of its part.
struct HairpinRecord {
    start: NoteAddr,
    end: Option<NoteAddr>,
    kind: HairpinKind,
    number: u16,
    above: Option<bool>,
    /// (measure index, quarter-note offset) of the stop, when it is placed by time.
    stop: Option<(usize, f64)>,
    /// Where the start was written, as (measure index, quarter-note offset).
    written: Option<(usize, f64)>,
}

fn position_after(a: (usize, f64), b: (usize, f64)) -> bool {
    a.0 > b.0 || (a.0 == b.0 && a.1 > b.1 + 1e-9)
}

fn note_at_mut<'a>(part: &'a mut acorde_core::Part, address: &NoteAddr) -> Option<&'a mut Note> {
    part.staves
        .get_mut(address.staff)
        .and_then(|staff| staff.measures.get_mut(address.measure))
        .and_then(|measure| measure.voices.get_mut(address.voice))
        .and_then(|voice| voice.get_mut(address.note))
}

/// End a hairpin at a stop given by time, on the staff note (any voice) that starts latest
/// before the stop; among notes starting together, the one whose end is nearest the stop.
/// A hairpin lasts to the end of its end note, as in playback; layout pairs hairpin starts and
/// ends per staff in time order.
fn end_hairpin_by_time(
    part: &mut acorde_core::Part,
    start: &NoteAddr,
    stop: (usize, f64),
) -> Option<NoteAddr> {
    let staff = part.staves.get(start.staff)?;
    let mut best: Option<((usize, f64), f64, NoteAddr)> = None;
    let mut start_position = None;
    for (mi, measure) in staff.measures.iter().enumerate().skip(start.measure) {
        if mi > stop.0 {
            break;
        }
        for (vi, voice) in measure.voices.iter().enumerate() {
            let mut onset = 0.0;
            for (ni, note) in voice.iter().enumerate() {
                let position = (mi, onset);
                onset += note.beats();
                let address = NoteAddr {
                    measure: mi,
                    voice: vi,
                    note: ni,
                    ..start.clone()
                };
                if address == *start {
                    start_position = Some(position);
                }
                if note.is_grace || note.is_rest || !position_after(stop, position) {
                    continue;
                }
                let miss = if mi == stop.0 {
                    (onset - stop.1).abs()
                } else {
                    f64::MAX
                };
                let better = best.as_ref().is_none_or(|(best_position, best_miss, _)| {
                    position_after(position, *best_position)
                        || (position == *best_position && miss < *best_miss)
                });
                if better {
                    best = Some((position, miss, address));
                }
            }
        }
    }
    let end = match (best, start_position) {
        (Some((position, _, address)), Some(start_position))
            if !position_after(start_position, position) =>
        {
            address
        }
        _ => start.clone(),
    };
    if let Some(note) = note_at_mut(part, &end) {
        note.hairpin_end = true;
        Some(end)
    } else {
        None
    }
}

/// Quarter notes into its voice where the note at `address` starts (`through`: ends). A
/// lone whole rest is a full-measure rest, which lasts as long as its measure.
fn voice_beats(
    part: &acorde_core::Part,
    address: &NoteAddr,
    through: bool,
    score_time: &acorde_core::TimeSignature,
) -> Option<f64> {
    let measures = &part.staves.get(address.staff)?.measures;
    let measure = measures.get(address.measure)?;
    let voice = measure.voices.get(address.voice)?;
    let count = address.note + usize::from(through);
    if let [rest] = voice.as_slice()
        && rest.is_rest
        && matches!(rest.duration, Duration::Whole)
        && rest.dot_count == 0
        && rest.tuplet.is_none()
    {
        let time = measures[..=address.measure]
            .iter()
            .rev()
            .find_map(|m| m.time_sig.as_ref())
            .unwrap_or(score_time);
        return Some(if count == 0 {
            0.0
        } else {
            measure.duration_beats(time)
        });
    }
    Some(voice.get(..count)?.iter().map(Note::beats).sum())
}

/// Distance from `from` to a written position in the same measure, in the serializer's
/// 1/480 quarter notes. `None` when they coincide or the measures differ.
fn hairpin_offset(
    part: &acorde_core::Part,
    address: &NoteAddr,
    through: bool,
    written: (usize, f64),
    score_time: &acorde_core::TimeSignature,
) -> Option<i32> {
    if address.measure != written.0 {
        return None;
    }
    let beat = voice_beats(part, address, through, score_time)?;
    let ticks = ((written.1 - beat) * 480.0).round() as i32;
    (ticks != 0).then_some(ticks)
}

fn parse_spanner_number(value: Option<String>) -> Result<u16, Error> {
    match value {
        None => Ok(1),
        Some(value) => value
            .parse::<u16>()
            .map_err(|_| Error::Xml(format!("invalid MusicXML spanner number: {value}"))),
    }
}

/// A pedal line whose `sign="no"` hides its "Ped." keeps that as empty text
/// on its spanner: the line is drawn as a bare bracket.
fn unsigned_pedal_text(e: &BytesStart<'_>) -> Option<String> {
    (attr_str(e, "sign").as_deref() == Some("no")).then(String::new)
}

/// A slur's explicit side wins. Some exporters omit `placement` while writing
/// the starting endpoint's Bezier control in MusicXML tenths. Its sign gives a
/// bounded bow-side hint; `default-y` alone is staff-relative and insufficient.
/// The exact curve remains renderer-owned.
fn slur_start_placement(e: &quick_xml::events::BytesStart<'_>) -> Option<String> {
    attr_str(e, "placement").or_else(|| {
        attr_str(e, "bezier-y")
            .and_then(|value| value.parse::<f32>().ok())
            .filter(|y| y.is_finite() && *y != 0.0)
            .map(|y| if y > 0.0 { "above" } else { "below" }.to_string())
    })
}

/// How far a measure's content may run past its time signature (cadenzas, un-barred passages)
/// before the input is treated as corrupt.
const MAX_OVERFULL_FACTOR: u32 = 16;

fn apply_spanner_event(
    score: &mut Score,
    open_spanners: &mut HashMap<(NotationSpannerKind, u16), Vec<OpenSpanner>>,
    event: ParsedSpannerEvent,
    address: NoteAddr,
    tolerated: &mut Vec<crate::Diagnostic>,
) -> Result<(), Error> {
    let key = (event.kind.clone(), event.number);
    match event.action {
        SpannerAction::Start => {
            open_spanners.entry(key).or_default().push(OpenSpanner {
                start: address,
                line_type: event.line_type,
                text: event.text,
                placement: event.placement,
                ottava_size: event.ottava_size,
            });
        }
        SpannerAction::Stop => {
            // A stop with no open start (common in real files) is dropped and reported rather
            // than failing the whole import, as MuseScore does.
            let Some(open) = open_spanners.get_mut(&key).and_then(|opens| {
                if event.kind != NotationSpannerKind::Slur {
                    return opens.pop();
                }
                // Simultaneous voices may reuse the same MusicXML slur number.
                // Prefer a matching staff and voice; only fall back across staves
                // when no same-staff start is available.
                let exact = opens.iter().rposition(|open| {
                    open.start.staff == address.staff && open.start.voice == address.voice
                });
                let same_staff = opens
                    .iter()
                    .rposition(|open| open.start.staff == address.staff);
                let index = exact
                    .or(same_staff)
                    .or_else(|| opens.len().checked_sub(1))?;
                Some(opens.remove(index))
            }) else {
                let mut diagnostic = crate::Diagnostic::warning(
                    "musicxml.orphan-spanner-stop",
                    format!(
                        "{:?} stop number {} has no matching start and is ignored",
                        event.kind, event.number
                    ),
                );
                diagnostic.source_location = Some(format!(
                    "/score/part/{}/staff/{}/measure/{}/voice/{}/note/{}",
                    address.part + 1,
                    address.staff + 1,
                    address.measure + 1,
                    address.voice + 1,
                    address.note + 1
                ));
                tolerated.push(diagnostic);
                return Ok(());
            };
            if open_spanners.get(&key).is_some_and(Vec::is_empty) {
                open_spanners.remove(&key);
            }
            let id = format!(
                "musicxml:{:?}:{}:{}:{}:{}:{}:{}-{}:{}:{}:{}:{}",
                event.kind,
                event.number,
                open.start.part,
                open.start.staff,
                open.start.measure,
                open.start.voice,
                open.start.note,
                address.part,
                address.staff,
                address.measure,
                address.voice,
                address.note,
            )
            .to_lowercase();
            score.spanners.push({
                let mut value = NotationSpanner::new(id, event.kind, open.start, address);
                value.number = Some(event.number);
                value.line_type = event.line_type.or(open.line_type);
                value.text = event.text.or(open.text);
                value.placement = event.placement.or(open.placement);
                value.ottava_size = event.ottava_size.or(open.ottava_size);
                value
            });
        }
    }
    Ok(())
}

/// Elements the reader handles as empty elements, so `<a></a>` reads like `<a/>`.
const EMPTY_FORM_ELEMENTS: &[&str] = &[
    "accent",
    "arpeggiate",
    "backward",
    "beat-unit-dot",
    "breath-mark",
    "caesura",
    "chord",
    "coda",
    "cue",
    "dashes",
    "doit",
    "dot",
    "down",
    "down-bow",
    "elision",
    "ending",
    "extend",
    "falloff",
    "fermata",
    "forward",
    "glissando",
    "grace",
    "hammer-on",
    "harmonic",
    "instrument",
    "inverted-mordent",
    "inverted-turn",
    "measure-repeat",
    "mordent",
    "octave-shift",
    "open-string",
    "part-abbreviation",
    "part-group",
    "part-name",
    "part-symbol",
    "pedal",
    "per-minute",
    "plop",
    "print",
    "pull-off",
    "repeat",
    "rest",
    "scoop",
    "segno",
    "shake",
    "slide",
    "slur",
    "snap-pizzicato",
    "sound",
    "staccatissimo",
    "staccato",
    "stop",
    "stopped",
    "non-arpeggiate",
    "detached-legato",
    "strong-accent",
    "tap",
    "tenuto",
    "tie",
    "tied",
    "tremolo",
    "trill-mark",
    "tuplet",
    "turn",
    "type",
    "unpitched",
    "up",
    "up-bow",
    "voice",
    "wavy-line",
    "wedge",
];

/// Whether `<name></name>` reads like `<name/>`: the elements above and the dynamics marks.
fn is_empty_form(name: &str) -> bool {
    EMPTY_FORM_ELEMENTS.contains(&name) || musicxml_dynamic(name).is_some()
}

pub fn parse_musicxml(xml: &str) -> Result<Score, Error> {
    parse_musicxml_collecting(xml, &mut Vec::new())
}

fn add_tuplet_boundary(boundary: &mut Option<TupletBoundary>, kind: Option<&str>) {
    *boundary = match (kind, *boundary) {
        (Some("start"), Some(TupletBoundary::Stop | TupletBoundary::StartStop))
        | (Some("stop"), Some(TupletBoundary::Start | TupletBoundary::StartStop)) => {
            Some(TupletBoundary::StartStop)
        }
        (Some("start"), _) => Some(TupletBoundary::Start),
        (Some("stop"), _) => Some(TupletBoundary::Stop),
        _ => *boundary,
    };
}

fn tuplet_display(
    e: &quick_xml::events::BytesStart<'_>,
    hidden: bool,
) -> Option<acorde_core::TupletDisplay> {
    (attr_str(e, "type").as_deref() == Some("start")).then(|| acorde_core::TupletDisplay {
        bracket: if hidden {
            Some(false)
        } else {
            attr_str(e, "bracket").and_then(|v| match v.as_str() {
                "yes" => Some(true),
                "no" => Some(false),
                _ => None,
            })
        },
        number: match (hidden, attr_str(e, "show-number").as_deref()) {
            (true, _) => acorde_core::TupletNumberDisplay::None,
            (_, Some("none")) => acorde_core::TupletNumberDisplay::None,
            (_, Some("both")) => acorde_core::TupletNumberDisplay::Both,
            _ => acorde_core::TupletNumberDisplay::Actual,
        },
        above: attr_str(e, "placement").and_then(|v| match v.as_str() {
            "above" => Some(true),
            "below" => Some(false),
            _ => None,
        }),
    })
}

// Resolve after all voices are known: MusicXML directions may precede their target in
// document order, or use a negative offset after a backup. Dynamics remain staff scoped.
struct PlacedDynamic {
    value: Dynamic,
    above: Option<bool>,
    components: Vec<acorde_core::DynamicDirectionComponent>,
}

type DynamicAddress = (usize, usize, usize, usize, usize);
type AssignedDynamic = (f64, usize, Option<usize>, PlacedDynamic);

fn resolve_direction_dynamics(
    score: &mut Score,
    events: Vec<(usize, usize, usize, f64, PlacedDynamic)>,
    tolerated: &mut Vec<crate::Diagnostic>,
) {
    // Bar starts are counted per staff: parts of a source may disagree about a
    // bar's length, and one part's long bar must not move another's dynamics.
    let default_time = score.settings.time_signature.clone();
    let starts: HashMap<(usize, usize), Vec<f64>> = score
        .parts
        .iter()
        .enumerate()
        .flat_map(|(pi, part)| {
            let default_time = &default_time;
            part.staves.iter().enumerate().map(move |(si, staff)| {
                let mut list = Vec::with_capacity(staff.measures.len() + 1);
                list.push(0.0);
                for i in 0..staff.measures.len() {
                    list.push(list[i] + staff.measure_beats(i, default_time));
                }
                ((pi, si), list)
            })
        })
        .collect();
    let start_of = |pi: usize, si: usize, mi: usize| {
        starts
            .get(&(pi, si))
            .and_then(|list| list.get(mi).or_else(|| list.last()))
            .copied()
            .unwrap_or(0.0)
    };
    let mut candidates: HashMap<(usize, usize), Vec<(f64, NoteAddr)>> = HashMap::new();
    for (pi, part) in score.parts.iter().enumerate() {
        for (si, staff) in part.staves.iter().enumerate() {
            for (mi, measure) in staff.measures.iter().enumerate() {
                for (vi, voice) in measure.voices.iter().enumerate() {
                    let mut beat = start_of(pi, si, mi);
                    for (ni, note) in voice.iter().enumerate() {
                        if !note.is_rest && !note.is_grace && !note.is_cue {
                            let physical_staff =
                                note.cross_staff.as_ref().map_or(si, |c| c.target_staff);
                            candidates.entry((pi, physical_staff)).or_default().push((
                                beat,
                                NoteAddr {
                                    part: pi,
                                    staff: si,
                                    measure: mi,
                                    voice: vi,
                                    note: ni,
                                },
                            ));
                        }
                        beat += note.beats();
                    }
                }
            }
        }
    }
    for list in candidates.values_mut() {
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let mut ordered: Vec<_> = events
        .into_iter()
        .enumerate()
        .map(|(i, (p, s, m, offset, dynamic))| (start_of(p, s, m) + offset, i, p, s, m, dynamic))
        .collect();
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut assigned: HashMap<DynamicAddress, AssignedDynamic> = HashMap::new();
    let mut timed = Vec::new();
    for (beat, _, pi, si, source, dynamic) in ordered {
        // A marking written in a bar, at its closing bar line or a little past it
        // (an `<offset>`), stays there rather than moving on to the next bar.
        let written = starts.get(&(pi, si)).is_some_and(|list| {
            list.get(source).is_some_and(|start| beat >= start - 1e-9)
                && list.get(source + 1).is_some_and(|end| beat <= end + 2.0)
        });
        let target = candidates.get(&(pi, si)).and_then(|list| {
            let index = list.partition_point(|(onset, _)| *onset < beat - 1e-9);
            list.get(index)
        });
        if let Some((_, addr)) = target.filter(|(onset, addr)| {
            (*onset - beat).abs() < 1e-9
                && dynamic.components.is_empty()
                && (!written || addr.measure == source)
        }) {
            let home = written.then_some(source);
            if let Some(previous) = assigned.insert(
                (addr.part, addr.staff, addr.measure, addr.voice, addr.note),
                (beat, si, home, dynamic),
            ) {
                timed.push((previous.0, pi, previous.1, previous.2, previous.3));
            }
        } else {
            timed.push((beat, pi, si, written.then_some(source), dynamic));
        }
    }
    for ((pi, si, mi, vi, ni), (beat, physical_staff, home, dynamic)) in assigned {
        let note = &mut score.parts[pi].staves[si].measures[mi].voices[vi][ni];
        if note.dynamic.is_none() {
            note.dynamic = Some(dynamic.value);
            note.dynamic_above = dynamic.above;
        } else {
            timed.push((beat, pi, physical_staff, home, dynamic));
        }
    }
    for (beat, pi, si, home, dynamic) in timed {
        let Some(list) = starts.get(&(pi, si)) else {
            continue;
        };
        let index = list.partition_point(|start| *start <= beat + 1e-9);
        let measure_index = home
            .unwrap_or_else(|| index.saturating_sub(1))
            .min(list.len().saturating_sub(2));
        let measure = score
            .parts
            .get_mut(pi)
            .and_then(|part| part.staves.get_mut(si))
            .and_then(|staff| staff.measures.get_mut(measure_index));
        if let Some(measure) = measure.filter(|_| beat >= -1e-9) {
            measure
                .timed_dynamics
                .push(acorde_core::TimedDynamicDirection {
                    position_beats: (beat - list[measure_index]).max(0.0),
                    dynamic: dynamic.value,
                    above: dynamic.above,
                    components: dynamic.components,
                });
        } else {
            tolerated.push(crate::Diagnostic::warning(
                "musicxml.unattached-dynamic",
                "MusicXML dynamic falls outside its staff's score time",
            ));
        }
    }
}

/// Parse MusicXML, recording recoverable source problems (orphan spanner stops, overfull
/// measures, backups past the measure start, chord members on another staff) in `tolerated`
/// instead of failing.
pub(crate) fn parse_musicxml_collecting(
    xml: &str,
    tolerated: &mut Vec<crate::Diagnostic>,
) -> Result<Score, Error> {
    if xml.len() > MAX_MUSICXML_BYTES {
        return Err(Error::TooLarge(xml.len()));
    }
    let mut state = MusicXmlReader::new(xml, tolerated);
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    // Diagnostics raised while handling an event get that event's source position.
    let lines = super::strict::LineIndex::new(xml);
    let mut unstamped_from = state.tolerated.len();
    let mut event_offset = 0u64;
    loop {
        lines.stamp(&mut state.tolerated[unstamped_from..], event_offset);
        unstamped_from = state.tolerated.len();
        event_offset = reader.buffer_position();
        match crate::xml_events::read_event(&mut reader, xml.as_bytes(), is_empty_form) {
            Ok(Event::Start(ref e)) => state.on_start(&mut reader, e)?,
            Ok(Event::Empty(ref e)) => state.on_empty(e)?,
            Ok(Event::Text(ref e)) => {
                if let Ok(unescaped) = quick_xml::escape::unescape(e.as_ref()) {
                    state.current_text.push_str(&unescaped);
                }
            }
            Ok(Event::GeneralRef(ref e)) => {
                let reference = format!("&{};", e.as_ref());
                let decoded = quick_xml::escape::unescape(&reference)
                    .map_err(|err| Error::Xml(format!("invalid XML entity: {err}")))?;
                state.current_text.push_str(&decoded);
            }
            Ok(Event::End(ref e)) => state.on_end(&mut reader, e)?,
            Ok(Event::Eof) => break,
            Err(e) => {
                let (line, column) = lines.locate(reader.error_position());
                return Err(Error::Xml(format!("{e} (line {line}, column {column})")));
            }
            Ok(Event::DocType(declaration)) if !is_safe_musicxml_doctype(declaration.as_ref()) => {
                return Err(Error::Xml("unsafe DOCTYPE declaration".into()));
            }
            _ => {}
        }
    }
    state.finish()
}

/// The clef a staff is in `beats` into bar `measure_index` (before any change read there): its
/// opening clef, then every bar clef and mid-bar change up to that point.
fn clef_in_effect(staff: &acorde_core::Staff, measure_index: usize, beats: f64) -> Clef {
    let mut clef = staff.clef.clone();
    for (index, measure) in staff.measures.iter().enumerate().take(measure_index + 1) {
        let at = if index == measure_index {
            beats
        } else {
            f64::INFINITY
        };
        if let Some(bar_clef) = &measure.clef
            && (index < measure_index || beats > 0.0)
        {
            clef = bar_clef.clone();
        }
        if let Some(change) = measure.mid_clefs.iter().rev().find(|change| {
            change
                .offset
                .beats()
                .is_some_and(|offset| offset < at - 1e-9)
        }) {
            clef = change.clef.clone();
        }
    }
    clef
}

/// The bars that can give [`overfull_staff_voice_homes`] anything to report, as
/// `(part, measure, text)`, so the rest of the document is not read a second time: a voice
/// moves only out of a staff holding more than four voices in one bar, or with a tuplet that
/// opens off the voice's own staff. This looks at the text only and may name a bar in which
/// the full read then finds nothing.
fn overfull_candidate_bars(xml: &str) -> Vec<(usize, usize, &str)> {
    /// The text of the first `tag` in `text`, up to the next tag, as a number.
    fn number(text: &str, tag: &str, missing: u32) -> u32 {
        text.find(tag).map_or(missing, |at| {
            let text = &text[at + tag.len()..];
            let text = &text[..text.find('<').unwrap_or(text.len())];
            text.trim().parse().unwrap_or(missing)
        })
    }
    fn starts_element(text: &str, name: &str) -> bool {
        text.strip_prefix(name)
            .is_some_and(|rest| rest.starts_with(['>', '/', ' ', '\t', '\r', '\n']))
    }
    /// Whether `text` writes more than four different voices.
    fn more_than_four_voices(text: &str) -> bool {
        let mut voices = [""; 4];
        let mut count = 0;
        text.match_indices("<voice>").any(|(at, tag)| {
            let rest = &text[at + tag.len()..];
            let voice = rest[..rest.find('<').unwrap_or(rest.len())].trim();
            if voices[..count].contains(&voice) {
                return false;
            }
            if count == voices.len() {
                return true;
            }
            voices[count] = voice;
            count += 1;
            false
        })
    }
    let mut bars = Vec::new();
    // Without a staff every note is on staff 1. A bar cannot hold more voices than the
    // whole text writes, so most documents are settled without looking at their tags.
    let crossing = xml.contains("<staff>") && xml.contains("<tuplet");
    if !crossing && !more_than_four_voices(xml) {
        return bars;
    }
    let (mut part, mut measure) = (0, 0);
    let (mut bar_start, mut note_start) = (None, None);
    let mut voices = [""; 4];
    let mut voice_count = 0;
    let (mut candidate, mut tuplet) = (false, false);
    // One pass over the tags of the text.
    for (at, _) in xml.match_indices('<') {
        let tag = &xml[at + 1..];
        match tag.as_bytes().first() {
            Some(b'v') if !candidate && tag.starts_with("voice>") => {
                let text = &tag["voice>".len()..];
                let voice = text[..text.find('<').unwrap_or(text.len())].trim();
                if !voices[..voice_count].contains(&voice) {
                    if voice_count == voices.len() {
                        candidate = true;
                    } else {
                        voices[voice_count] = voice;
                        voice_count += 1;
                    }
                }
            }
            Some(b'n') if crossing && starts_element(tag, "note") => {
                note_start = Some(at);
                tuplet = false;
            }
            Some(b't') if crossing && tag.starts_with("tuplet") => tuplet = true,
            Some(b'm') if starts_element(tag, "measure") => {
                bar_start = Some(at);
                (voice_count, candidate, tuplet) = (0, false, false);
                note_start = None;
            }
            Some(b'/') if crossing && tag.starts_with("/note>") => {
                if std::mem::take(&mut tuplet) && !candidate {
                    candidate = note_start.is_none_or(|start| {
                        let note = &xml[start..at];
                        let staff = number(note, "<staff>", 1).max(1);
                        let voice = number(note, "<voice>", 1);
                        voice > 0 && staff - 1 != (voice - 1) / 4
                    });
                }
                note_start = None;
            }
            Some(b'/') if tag.starts_with("/measure>") => {
                if let Some(start) = bar_start.take() {
                    if candidate {
                        bars.push((part, measure, &xml[start..at]));
                    }
                    measure += 1;
                }
            }
            Some(b'/') if tag.starts_with("/part>") => {
                part += 1;
                measure = 0;
            }
            _ => {}
        }
    }
    bars
}

fn overfull_staff_voice_homes(xml: &str) -> std::collections::HashSet<(usize, usize, u32)> {
    let mut homes = std::collections::HashSet::new();
    for (part, measure, bar) in overfull_candidate_bars(xml) {
        collect_overfull_homes(bar, part, measure, &mut homes);
    }
    homes
}

/// Add the voices one bar sends home; `bar` is the bar's text without its end tag.
fn collect_overfull_homes(
    bar: &str,
    part: usize,
    measure: usize,
    homes: &mut std::collections::HashSet<(usize, usize, u32)>,
) {
    use std::collections::{BTreeMap, BTreeSet};
    let bar = format!("{bar}</measure>");
    let mut reader = Reader::from_str(&bar);
    reader.config_mut().trim_text(true);
    let (mut in_note, mut field) = (false, None::<&'static str>);
    let (mut staff, mut voice) = (1usize, 1u32);
    let mut voices: BTreeMap<usize, BTreeSet<u32>> = BTreeMap::new();
    // A tuplet one voice opens on another staff and closes on its own staff is one
    // group crossing between the hands (Obradors's "Del cabello más sutil" starts each
    // eleven-note run in the left hand and ends it in the right, v94 print holdout).
    // A run of one note there is a bass note the group starts from, and the voice
    // keeps its written staves (Debussy's "pour les arpèges composés"), and so does a
    // run whose authored beam carries on across the change, which the import already
    // keeps on the staff it began on (Brahms's "Gestillte Sehnsucht").
    let (mut tuplet_start, mut tuplet_stop) = (false, false);
    let mut beam = String::new();
    let mut previous_beam: BTreeMap<u32, String> = BTreeMap::new();
    // Per voice: opening staff, notes in the run there, whether the run has
    // left that staff, and whether it left inside one beam.
    let mut open_tuplets: BTreeMap<u32, (usize, u32, bool, bool)> = BTreeMap::new();
    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e) | Event::Start(ref e))
                if in_note && e.name().as_ref() == "tuplet" =>
            {
                match attr_str(e, "type").as_deref() {
                    Some("start") => tuplet_start = true,
                    Some("stop") => tuplet_stop = true,
                    _ => {}
                }
            }
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                "note" => {
                    (in_note, staff, voice) = (true, 1, 1);
                    (tuplet_start, tuplet_stop) = (false, false);
                    beam.clear();
                }
                "beam" if in_note && attr_str(e, "number").as_deref().unwrap_or("1") == "1" => {
                    field = Some("beam");
                }
                "staff" if in_note => field = Some("staff"),
                "voice" if in_note => field = Some("voice"),
                _ => {}
            },
            Ok(Event::Text(ref e)) => {
                let text: &str = e.as_ref();
                match field {
                    Some("staff") => staff = text.trim().parse().unwrap_or(1),
                    Some("voice") => voice = text.trim().parse().unwrap_or(0),
                    Some("beam") => beam = text.trim().to_owned(),
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => match e.name().as_ref() {
                "staff" | "voice" | "beam" => field = None,
                "note" if in_note => {
                    in_note = false;
                    if voice > 0 && staff > 0 {
                        voices.entry(staff - 1).or_default().insert(voice);
                        let home = ((voice - 1) / 4) as usize;
                        if tuplet_start {
                            open_tuplets.insert(voice, (staff - 1, 0, false, false));
                        }
                        // Count the notes of the run on the opening staff.
                        if let Some((opened, run, left, beamed)) = open_tuplets.get_mut(&voice) {
                            if !*left && *opened != staff - 1 {
                                *left = true;
                                *beamed = matches!(
                                    previous_beam.get(&voice).map(String::as_str),
                                    Some("begin" | "continue")
                                ) && matches!(beam.as_str(), "continue" | "end");
                            }
                            *run += u32::from(!*left);
                        }
                        previous_beam.insert(voice, beam.clone());
                        if tuplet_stop
                            && let Some((opened, run, _, beamed)) = open_tuplets.remove(&voice)
                            && opened != home
                            && staff - 1 == home
                            && run >= 2
                            && !beamed
                        {
                            homes.insert((part, measure, voice));
                        }
                    }
                }
                "measure" => {
                    let staves: Vec<usize> = voices.keys().copied().collect();
                    for written in staves {
                        let candidates: Vec<u32> = voices[&written].iter().rev().copied().collect();
                        for candidate in candidates {
                            if voices[&written].len() <= 4 {
                                break;
                            }
                            let home = ((candidate - 1) / 4) as usize;
                            if home == written
                                || voices.get(&home).is_some_and(|set| set.len() >= 4)
                            {
                                continue;
                            }
                            homes.insert((part, measure, candidate));
                            voices.get_mut(&written).map(|set| set.remove(&candidate));
                            voices.entry(home).or_default().insert(candidate);
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
}

/// Staves conventionally own four source voice numbers each (1–4 on staff 1, 5–8 on staff 2, …),
/// the numbering MuseScore and acorde's serializer emit. A note written on another declared staff
/// is a cross-staff placement owned by its voice's conventional staff when it continues that
/// voice's timeline: it must not start before the voice's existing content on the owning staff,
/// and its own staff must not already carry an independent layer with the same voice number in
/// this measure (the per-staff voice reuse some exporters write after `<backup>`).
fn declared_cross_staff_home(
    requested_staff: usize,
    staff_count: usize,
    source_voice: u32,
    note_start: u32,
    source_slots: &HashMap<(usize, u32), usize>,
    voice_cursors: &HashMap<(usize, usize), u32>,
    sent_home: bool,
) -> Option<usize> {
    let home = usize::try_from(source_voice.checked_sub(1)? / 4).ok()?;
    if home == requested_staff || home >= staff_count || requested_staff >= staff_count {
        return None;
    }
    if sent_home {
        return Some(home);
    }
    let own_layer_active = source_slots
        .get(&(requested_staff, source_voice))
        .is_some_and(|slot| voice_cursors.contains_key(&(requested_staff, *slot)));
    if own_layer_active {
        return None;
    }
    // Only a voice already sounding on its home staff in this measure crosses to another staff;
    // a voice written wholly on the other staff (Finale and others number the left hand 3 or
    // 2) belongs to that staff.
    let home_cursor = source_slots
        .get(&(home, source_voice))
        .and_then(|slot| voice_cursors.get(&(home, *slot)));
    let Some(&home_cursor) = home_cursor else {
        // A voice that opens the measure on the other staff and later returns home
        // (a lower voice written on the treble staff in Bach's keyboard textures)
        // would be a fifth layer there. When that staff already has four layers,
        // the voice belongs to its conventional staff and crosses instead.
        let full = source_slots
            .keys()
            .filter(|&&(staff, voice)| staff == requested_staff && voice != source_voice)
            .count()
            >= 4;
        return (full && !source_slots.contains_key(&(requested_staff, source_voice)))
            .then_some(home);
    };
    (home_cursor <= note_start).then_some(home)
}

fn pad_declared_staff_measures(part: &mut Part) {
    let Some((first, extra_staves)) = part.staves.split_first_mut() else {
        return;
    };
    let mut time = TimeSignature::default();
    let bars: Vec<(u32, TimeSignature, Option<MeasureLength>)> = first
        .measures
        .iter()
        .map(|measure| {
            if let Some(changed) = &measure.time_sig {
                time = changed.clone();
            }
            (measure.number, time.clone(), measure.actual_length)
        })
        .collect();
    for staff in extra_staves {
        while staff.measures.len() < bars.len() {
            let (number, time, actual_length) = &bars[staff.measures.len()];
            let mut measure = Measure::empty(time.numerator, time.denominator);
            measure.number = *number;
            measure.actual_length = *actual_length;
            measure.voices[0].clear();
            staff.measures.push(measure);
        }
        // Time signatures, key signatures and bar lengths belong to the whole part: a staff
        // whose bar was created before the part's <time> or <key> change must not keep the old
        // meter or key, and a lower staff must not fall back to the score's last key.
        for (index, measure) in staff.measures.iter_mut().enumerate() {
            let Some(source) = first.measures.get(index) else {
                break;
            };
            if measure.key_sig.is_none() && source.key_sig.is_some() {
                measure.key_sig = source.key_sig.clone();
            }
            if measure.time_sig.is_none() && source.time_sig.is_some() {
                measure.time_sig = source.time_sig.clone();
                measure.time_sig_hidden = source.time_sig_hidden;
            }
            if measure.time_symbol.is_none() {
                measure.time_symbol = source.time_symbol;
            }
            if measure.actual_length.is_none() {
                measure.actual_length = source.actual_length;
            }
        }
    }
}

fn musicxml_measure_ticks(time: &TimeSignature, divisions: u32) -> Result<u32, Error> {
    if time.denominator == 0 || divisions == 0 {
        return Err(Error::Xml(
            "MusicXML time signature or divisions is invalid".into(),
        ));
    }
    let numerator = u64::from(time.numerator)
        .checked_mul(4)
        .and_then(|value| value.checked_mul(u64::from(divisions)))
        .ok_or_else(|| Error::Xml("MusicXML measure duration overflow".into()))?;
    let denominator = u64::from(time.denominator);
    if numerator % denominator != 0 {
        return Err(Error::Xml(
            "MusicXML time signature is not representable by divisions".into(),
        ));
    }
    u32::try_from(numerator / denominator)
        .map_err(|_| Error::Xml("MusicXML measure duration overflow".into()))
}

/// Map an arbitrary positive MusicXML voice identifier onto one of four editing slots in the
/// current measure. Prefer the source voice's previous slot when it is free, while allowing a
/// different source number to reuse it in a later measure. More than four distinct voices in
/// one measure/staff cannot be represented and are rejected rather than merged.
/// The highest voice slot of `staff` that can hold a note at `start` beside `voice_index`:
/// unused in this measure, or already holding notes moved out of an overlapping voice and
/// free by then.
fn spare_voice_slot(
    measure: &Measure,
    source_slots: &HashMap<(usize, u32), usize>,
    voice_cursors: &HashMap<(usize, usize), u32>,
    staff: usize,
    voice_index: usize,
    start: u32,
) -> Option<usize> {
    let mapped = |slot: usize| {
        source_slots
            .iter()
            .find_map(|(&(s, number), &mapped)| (s == staff && mapped == slot).then_some(number))
    };
    // Take the highest free slot so later numbered voices keep their usual ones.
    (0..measure.voices.len()).rev().find(|&slot| {
        slot != voice_index
            && *voice_cursors.get(&(staff, slot)).unwrap_or(&0) <= start
            && match mapped(slot) {
                None => measure.voices[slot].is_empty(),
                Some(number) => (OVERLAP_VOICE_BASE..OVERLAP_VOICE_BASE + 64).contains(&number),
            }
    })
}

/// Synthetic source voice numbers for notes moved out of an overlapping voice.
const OVERLAP_VOICE_BASE: u32 = 990_000;

fn musicxml_voice_slot(
    measure: &mut Measure,
    source_slots: &mut HashMap<(usize, u32), usize>,
    preferred_slots: &mut HashMap<(usize, u32), usize>,
    staff_index: usize,
    source_voice: u32,
) -> Result<usize, Error> {
    if let Some(&slot) = source_slots.get(&(staff_index, source_voice)) {
        measure.source_voice_numbers[slot] = Some(source_voice);
        return Ok(slot);
    }

    let occupied = |slot: usize| {
        source_slots
            .iter()
            .any(|(&(mapped_staff, _), &mapped_slot)| {
                mapped_staff == staff_index && mapped_slot == slot
            })
    };
    let zero_based = source_voice.saturating_sub(1);
    // Per-staff numbering (5–8 on staff 2, …) keeps its slot within the owning staff.
    let preferred = if staff_index > 0 && usize::try_from(zero_based / 4).ok() == Some(staff_index)
    {
        usize::try_from(zero_based % 4).ok()
    } else {
        usize::try_from(zero_based).ok()
    };
    let slot = preferred_slots
        .get(&(staff_index, source_voice))
        .copied()
        .filter(|slot| *slot < measure.voices.len() && !occupied(*slot))
        .or_else(|| preferred.filter(|slot| *slot < measure.voices.len() && !occupied(*slot)))
        .or_else(|| (0..measure.voices.len()).find(|slot| !occupied(*slot)))
        .ok_or_else(|| {
            Error::Xml(
                "MusicXML measure/staff contains more than four distinct source voice numbers"
                    .into(),
            )
        })?;
    source_slots.insert((staff_index, source_voice), slot);
    preferred_slots.insert((staff_index, source_voice), slot);
    measure.source_voice_numbers[slot] = Some(source_voice);
    Ok(slot)
}

/// Merge the second `<note>` of a MusicXML chord into the note that owns the event.
///
/// MusicXML stores chord pitches as separate note elements. Keeping this mutation in one
/// helper makes the parser's streaming state machine responsible only for collecting fields,
/// while this function owns the canonical multi-pitch and tablature merge policy.
struct MusicXmlChordNoteDetails {
    is_unpitched: bool,
    instrument_id: Option<String>,
    offset_x: Option<f64>,
    offset_y: Option<f64>,
    relative_x: Option<f64>,
    relative_y: Option<f64>,
    fingerings: Vec<u8>,
    string_number: Option<u8>,
    fret: Option<u8>,
    technique_text: Option<String>,
    note_head: Option<NoteHead>,
    guitar_technique: Option<GuitarTechnique>,
    guitar_bend_alter_cents: Option<i16>,
    stem_up: Option<bool>,
}

/// Record a chord member's arpeggio mark (or its lack of one). Called before the member's
/// pitch is added to `last`.
/// The words written for a bellows change, which SMuFL has no glyph for.
pub(super) const BELLOWS_CHANGE_TEXT: &str = "bellows change";

fn musicxml_bellows_glyph(e: &quick_xml::events::BytesStart<'_>) -> Option<BellowsDirection> {
    match attr_str(e, "smufl").as_deref() {
        Some("accdnPull") => Some(BellowsDirection::Open),
        Some("accdnPush") => Some(BellowsDirection::Close),
        _ => None,
    }
}

fn merge_musicxml_chord_arpeggio(
    last: &mut Note,
    direction: Option<bool>,
    undirected: bool,
    number: Option<u16>,
) {
    let mut members: Vec<bool> = (0..last.pitches.len())
        .map(|index| last.pitch_arpeggiated(index))
        .collect();
    members.push(direction.is_some());
    if let Some(up) = direction {
        // A direction written on any member stands for the whole chord.
        if last.arpeggiate.is_none() || !undirected {
            last.arpeggiate = Some(up);
            last.arpeggio_undirected = undirected;
        }
        if number.is_some() {
            last.arpeggio_number = number;
        }
    }
    last.pitch_arpeggios = if last.arpeggiate.is_none() || members.iter().all(|m| *m) {
        Vec::new()
    } else {
        members
    };
}

fn merge_musicxml_chord_note(last: &mut Note, note: &Note, details: MusicXmlChordNoteDetails) {
    let mut starts = last.pitch_tie_starts_or_uniform();
    let mut ends = last.pitch_tie_ends_or_uniform();
    let mut accidentals: Vec<AccidentalDisplay> = (0..last.pitches.len())
        .map(|index| last.accidental_display(index))
        .collect();
    if let Some(pitch) = note.pitches.first() {
        last.pitches.push(pitch.clone());
        starts.push(note.tie_start);
        ends.push(note.tie_end);
        accidentals.push(note.accidental_display(0));
        let member = last.pitches.len() - 1;
        if note.is_parenthesized(0) {
            last.set_parenthesized(member, true);
        }
    }
    last.pitch_accidentals = if accidentals
        .iter()
        .any(|display| *display != AccidentalDisplay::Auto)
    {
        accidentals
    } else {
        Vec::new()
    };
    // Each chord member keeps its own tie; a uniformly tied chord stays chord-level.
    last.set_pitch_ties(&starts, &ends);
    last.is_unpitched |= details.is_unpitched;
    if details.instrument_id.is_some() {
        last.instrument_id = details.instrument_id;
    }
    last.offset_x = details.offset_x;
    last.offset_y = details.offset_y;
    last.relative_x = details.relative_x;
    last.relative_y = details.relative_y;
    if !details.fingerings.is_empty() {
        // The member's own fingering, kept per pitch so export puts it back on its note.
        let member = last.pitches.len() - 1;
        if last.pitch_fingerings.is_empty() {
            last.pitch_fingerings
                .push(last.fingerings.first().copied().or(last.fingering));
        }
        last.pitch_fingerings.resize(member, None);
        last.pitch_fingerings
            .push(details.fingerings.first().copied());
        if last.fingering.is_none() {
            last.fingering = details.fingerings.first().copied();
        }
        last.fingerings.extend(details.fingerings);
    }
    if let Some(string) = details.string_number {
        last.string_number = Some(string);
        if let Some(fret) = details.fret {
            let position = acorde_core::TabPosition { string, fret };
            last.tab_positions.push(position.clone());
            if last.tab_position.is_none() {
                last.tab_position = Some(position);
            }
        }
    }
    if let Some(text) = details.technique_text {
        last.technique_text = Some(text);
    }
    if let Some(note_head) = details.note_head {
        last.note_head = note_head;
    }
    if let Some(technique) = details.guitar_technique {
        last.guitar_technique = Some(technique);
    }
    if let Some(cents) = details.guitar_bend_alter_cents {
        last.guitar_bend_alter_cents = Some(cents);
    }
    if let Some(stem_up) = details.stem_up {
        last.stem_up = Some(stem_up);
    }
}

/// The note value and dot count whose length is `ticks` at `divisions` per quarter, scaled by a
/// tuplet's `(actual, normal)` ratio: the exact one, or else the longest that does not exceed
/// it (playback-only notes of odd lengths), so the voice never overfills its bar.
fn musicxml_value_from_ticks(
    ticks: u32,
    divisions: u32,
    tuplet: Option<(u8, u8)>,
) -> Option<(Duration, u8)> {
    if ticks == 0 || divisions == 0 {
        return None;
    }
    let (actual, normal) = tuplet.map_or((1u64, 1u64), |(a, n)| (u64::from(a), u64::from(n)));
    [
        Duration::Longa,
        Duration::Breve,
        Duration::Whole,
        Duration::Half,
        Duration::Quarter,
        Duration::Eighth,
        Duration::Sixteenth,
        Duration::ThirtySecond,
        Duration::SixtyFourth,
        Duration::HundredTwentyEighth,
    ]
    .into_iter()
    .flat_map(|value| (0u8..=3).map(move |dots| (value.clone(), dots)))
    .map(|(value, dots)| {
        // ticks = divisions * 4 * num/den * (2 - 1/2^dots) * normal/actual, compared as
        // cross-multiplied integers.
        let (num, den) = value.as_fraction();
        let lhs = u64::from(ticks) * u64::from(den) * (1u64 << dots) * actual;
        let rhs = u64::from(divisions) * 4 * u64::from(num) * ((2u64 << dots) - 1) * normal;
        // Length in a common unit, for picking the longest that fits.
        let length = rhs * 64 / (u64::from(den) * (1u64 << dots) * actual).max(1);
        (value, dots, lhs.cmp(&rhs), length)
    })
    .filter(|(_, _, order, _)| order.is_ge())
    .max_by_key(|(_, _, order, length)| (order.is_eq(), *length))
    .map(|(value, dots, _, _)| (value, dots))
}

fn parse_duration_type(t: &str) -> Duration {
    match t {
        "whole" => Duration::Whole,
        "half" => Duration::Half,
        "quarter" => Duration::Quarter,
        "eighth" => Duration::Eighth,
        "16th" => Duration::Sixteenth,
        "32nd" => Duration::ThirtySecond,
        "64th" => Duration::SixtyFourth,
        "128th" | "256th" | "512th" | "1024th" => Duration::HundredTwentyEighth,
        "long" | "maxima" => Duration::Longa,
        "breve" => Duration::Breve,
        _ => Duration::Quarter,
    }
}

fn build_note_name(step: &str, alter: i8) -> String {
    let acc = match alter {
        2 => "##",
        1 => "#",
        -1 => "b",
        -2 => "bb",
        _ => "",
    };
    format!("{}{}", step, acc)
}

/// Printed text for a navigation mark that arrived without words: the inverse of
/// [`words_to_navigation`], with the segno and coda signs as their SMuFL code points.
fn navigation_words_for(navigation: &str) -> String {
    match navigation {
        "DaCapo" => "D.C.",
        "DaCapoAlFine" => "D.C. al Fine",
        "DaCapoAlCoda" => "D.C. al Coda",
        "DalSegno" => "D.S.",
        "DalSegnoAlFine" => "D.S. al Fine",
        "DalSegnoAlCoda" => "D.S. al Coda",
        "ToCoda" => "To Coda",
        "Segno" => "\u{E047}",
        "Coda" => "\u{E048}",
        other => other,
    }
    .to_owned()
}

/// The mark the words name. Line breaks and a closing full stop ("D.S. al Fine.")
/// do not change what they ask for.
fn words_to_navigation(text: &str) -> Option<String> {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let named = |text: &str| match text {
        "D.C." | "Da Capo" => Some("DaCapo".into()),
        "D.C. al Fine" | "Da Capo al Fine" => Some("DaCapoAlFine".into()),
        "D.C. al Coda" | "Da Capo al Coda" => Some("DaCapoAlCoda".into()),
        "D.S." | "Dal Segno" => Some("DalSegno".into()),
        "D.S. al Fine" | "Dal Segno al Fine" => Some("DalSegnoAlFine".into()),
        "D.S. al Coda" | "Dal Segno al Coda" => Some("DalSegnoAlCoda".into()),
        "Fine" => Some("Fine".into()),
        "To Coda" | "To \u{2295}" => Some("ToCoda".into()),
        _ => None,
    };
    named(&flat).or_else(|| flat.strip_suffix('.').and_then(named))
}

/// Record a MusicXML `<ending>` on the part's current bar: a start at the left barline
/// begins a volta, a stop or discontinue ends one, and both in one bar make a one-bar volta.
/// The `<notehead>` text of a head the model has a variant for.
fn musicxml_notehead_name(head: &NoteHead) -> &'static str {
    match head {
        NoteHead::Diamond => "diamond",
        NoteHead::X => "x",
        NoteHead::Slash => "slash",
        NoteHead::Cross => "cross",
        NoteHead::Triangle => "triangle",
        _ => "normal",
    }
}

/// Notation marks with no model variant, kept by name in [`Note::extra_notations`].
pub(crate) const EXTRA_NOTATIONS: [&str; 18] = [
    "articulations/spiccato",
    "articulations/stress",
    "articulations/unstress",
    "articulations/soft-accent",
    "ornaments/delayed-turn",
    "ornaments/delayed-inverted-turn",
    "ornaments/vertical-turn",
    "ornaments/inverted-vertical-turn",
    "ornaments/schleifer",
    "technical/thumb-position",
    "technical/double-tongue",
    "technical/triple-tongue",
    "ornaments/haydn",
    "technical/harmonic>natural",
    "technical/harmonic>artificial",
    "technical/harmonic>base-pitch",
    "technical/harmonic>touching-pitch",
    "technical/harmonic>sounding-pitch",
];

/// Marks whose text is kept too, as `name=text` in [`Note::extra_notations`].
pub(crate) const VALUED_NOTATIONS: [&str; 3] = [
    "notations/accidental-mark",
    "ornaments/accidental-mark",
    "technical/pluck",
];

fn apply_musicxml_ending(
    score: &mut Score,
    part_index: Option<usize>,
    barline_location: &str,
    number: Option<String>,
    ending_type: Option<String>,
    hidden: bool,
) {
    // `1, 2` (or `1-3`): an ending played on several passes.
    let passes = number
        .as_deref()
        .map(VoltaBracket::parse_passes)
        .unwrap_or_default();
    let unnumbered = number.as_deref().is_some_and(|text| text.trim().is_empty());
    let ending_num: u8 = passes.first().copied().unwrap_or(1);
    let numbers = if passes.len() > 1 { passes } else { Vec::new() };
    let kind = match ending_type.as_deref().unwrap_or_default() {
        "start" if barline_location == "left" => "begin",
        "stop" | "discontinue" => "end",
        _ => "mid",
    };
    if let Some(pi) = part_index
        && let Some(m) = score.parts[pi].staves[0].measures.last_mut()
    {
        let kind = match (m.volta.as_ref(), kind) {
            (Some(open), "end") if open.kind == "begin" && open.number == ending_num => "begin_end",
            _ => kind,
        };
        if matches!(kind, "end" | "begin_end") {
            m.volta_discontinue = ending_type.as_deref() == Some("discontinue");
        }
        if matches!(kind, "begin" | "begin_end") {
            m.volta_hidden = hidden;
        }
        m.volta_unnumbered = unnumbered;
        m.volta = Some(VoltaBracket {
            number: ending_num,
            kind: kind.to_string(),
            numbers,
        });
    }
}

/// Connector written between syllables elided onto one note.
const LYRIC_ELISION: &str = "\u{203F}";

/// The 0-based General MIDI key for a MusicXML `<midi-unpitched>` value (1–128).
fn musicxml_midi_unpitched(text: &str) -> Option<u8> {
    text.trim()
        .parse::<u8>()
        .ok()
        .filter(|key| (1..=128).contains(key))
        .map(|key| key - 1)
}

/// MusicXML dynamic element names acorde's `Dynamic` holds (louder and softer extremes clamp).
fn musicxml_dynamic(tag: &str) -> Option<Dynamic> {
    Dynamic::from_musicxml_str(tag)
}

/// Records a direction's `<sound tempo>` on its bar. One at the bar's start sets the bar tempo
/// (rounded) and keeps a decimal as an exact [`TempoChange`]; one later in the bar (an
/// accelerando written as a mark on each eighth) takes effect from its own position instead
/// of replacing the tempo the bar starts with.
fn set_sound_tempo(m: &mut acorde_core::Measure, bpm: f64, position_beats: Option<f64>) {
    let position = position_beats.filter(|beats| beats.is_finite() && *beats > 1e-9);
    let change = acorde_core::TempoChange::new(position.unwrap_or(0.0), bpm);
    m.tempo_changes
        .retain(|existing| (existing.position_beats - change.position_beats).abs() > 1e-9);
    if position.is_none() {
        m.tempo = Some(bpm.round().clamp(1.0, 65535.0) as u16);
        if (bpm - bpm.round()).abs() <= 1e-9 {
            return;
        }
    }
    let at = m
        .tempo_changes
        .partition_point(|existing| existing.position_beats < change.position_beats);
    m.tempo_changes.insert(at, change);
}

#[cfg(test)]
mod tests;

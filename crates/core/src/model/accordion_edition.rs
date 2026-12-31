//! A standard-bass accordion edition of a melody in one call: accompaniment on a built-in
//! Stradella layout, then button notation, left-hand fingering, register and bellows marks.
use std::{borrow::Cow, cell::OnceCell};

use serde::{Deserialize, Serialize};

use super::{
    accordion_bellows::{
        BellowsProposal, BellowsProposalOptions, apply_bellows_proposal, propose_bellows_marks,
    },
    accordion_reduction::{
        add_moving_voice, bass_attacks, fill_rests, fit_range, hand_over, melody_staff,
        sounding_chords, thicken,
    },
    accordion_register::{AccordionRegisterName, accordion_register},
    accordion_right_hand::{fill_right_hand_chords, write_right_hand_fingering},
    accordion_stradella::{
        StradellaFingeringSystem, annotate_stradella_notation, apply_stradella_fingering,
        propose_stradella_fingering, stradella_profile,
    },
    arrange::{
        AccordionBassMode, GuidedArrangeDiagnostic, PositionedAccordionChord,
        accordion_pitch_class, preset_chord_pitch_classes,
    },
    arrange_presets::AccordionPresetSelection,
    chord_plan::{ChordPlanExtractionMode, ChordPlanExtractionOptions, extract_chord_plan},
    chord_proposals::{ChordProposalRequest, suggest_chord_plans},
    notation::{ChordSymbol, KeySignature},
    score::{Score, transpose_checked, transpose_chord_symbol_at},
    standard_bass::{
        StandardBassProfile, standard_bass_candidates, standard_bass_request_for_chord,
    },
    standard_bass_button_layout::LocatedStandardBassProfile,
    standard_bass_patterns::{
        BASS_ONLY_KINDS, ProfiledAccompanimentAction, ProfiledAccompanimentAttack,
        ProfiledAccompanimentOptions, arrange_profiled_from, certainly_lacks_buttons,
    },
    standard_bass_preset::candidate_fits_generated_range,
    standard_bass_templates::BassLine,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccordionEditionOptions {
    /// A pattern id from `profiled_accompaniment_capabilities`, such as `alternating-bass`.
    pub pattern: String,
    /// Positioned chords; `bass_mode` must be `standard-bass`. With no chords, the melody's
    /// written chord symbols are used, and without those a proposed progression.
    pub selection: AccordionPresetSelection,
    /// Bass button count of the instrument (see `STRADELLA_SIZES`).
    pub bass_buttons: u16,
    /// Allow buttons to leave out chord tones other than the fifth, such as the ninth.
    /// Leaving out the fifth is always allowed: the seventh and diminished buttons do.
    #[serde(default)]
    pub allow_chord_omissions: bool,
    #[serde(default)]
    pub allow_chord_additions: bool,
    #[serde(default)]
    pub fingering: StradellaFingeringSystem,
    /// Register for the right hand, written at the start.
    #[serde(default)]
    pub register: Option<AccordionRegisterName>,
    #[serde(default)]
    pub bellows: BellowsProposalOptions,
    /// Add chord tones under right-hand notes of a half note or longer.
    #[serde(default)]
    pub right_hand_chords: bool,
    /// Write a fingering on the right hand, for `right_hand_keyboard`.
    #[serde(default)]
    pub right_hand_fingering: bool,
    /// The right-hand keyboard that `right_hand_fingering` is written for.
    #[serde(default)]
    pub right_hand_keyboard: AccordionRightHandKeyboard,
    /// The staff that holds the melody of a score with several; the first staff of the
    /// first part when absent.
    #[serde(default)]
    pub melody: Option<AccordionMelodySource>,
    /// The lowest and highest notes of the right-hand keyboard. Melody notes outside are
    /// moved by octaves and listed in `octave_moves`. When absent, a score reduced to its
    /// melody is kept within MIDI 48 to 96.
    #[serde(default)]
    pub right_hand_range: Option<AccordionKeyRange>,
    /// The most notes to add under a melody note from what the other parts strike with it.
    /// When absent, 2 for a score of several parts or staves and 0 otherwise.
    #[serde(default)]
    pub right_hand_harmony: Option<u8>,
}

/// A chord played as another one because the instrument lacks its buttons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccordionChordSubstitution {
    pub measure_index: usize,
    /// The chord the score calls for.
    pub written: String,
    /// The chord the left hand plays instead.
    pub played: String,
}

/// A bar whose melody was taken from another staff because the melody staff rests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccordionMelodyHandoff {
    pub measure_index: usize,
    pub part: usize,
    pub staff: usize,
}

/// A span of keys as MIDI note numbers, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccordionKeyRange {
    pub lowest: u8,
    pub highest: u8,
}

/// A bar whose melody was moved to fit the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccordionOctaveMove {
    pub measure_index: usize,
    pub semitones: i8,
}

/// One staff of the source score.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccordionMelodySource {
    pub part: usize,
    #[serde(default)]
    pub staff: usize,
}

/// The keyboard of the accordion's right hand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccordionRightHandKeyboard {
    #[default]
    Piano,
    /// Chromatic buttons with C on the outside row (C-griff).
    ButtonC,
    /// Chromatic buttons with B on the outside row (B-griff, bayan).
    ButtonB,
}

/// Where the edition's chords came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccordionChordSource {
    /// `selection.chords`.
    Given,
    /// Chord symbols written in the melody.
    Written,
    /// Proposed from the melody; a performer should check them.
    Proposed,
    /// Read from all the notes of a score with more than one line; a performer should
    /// check them.
    Sounding,
}

/// A chord that is not simply its own root's buttons, so a host can tell the player.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccordionVoicingNote {
    pub measure_index: usize,
    pub chord: String,
    pub bass_button_id: String,
    pub chord_button_id: String,
    /// Chord tones (0 = C) that neither button sounds.
    pub omitted_pitch_classes: Vec<u8>,
    /// Root of the chord (0 = C).
    pub root_pitch_class: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccordionEditionResult {
    /// None on failure: no partial edition is returned.
    pub score: Option<Score>,
    pub actions: Vec<ProfiledAccompanimentAction>,
    pub attacks: Vec<ProfiledAccompanimentAttack>,
    /// The finger (2 to 5) for each entry of `actions`.
    pub fingering: Vec<u8>,
    pub bellows: Option<BellowsProposal>,
    /// Where the chords came from; `None` on failure.
    pub chord_source: Option<AccordionChordSource>,
    /// Chords played from another root's button or with tones left out.
    pub voicings: Vec<AccordionVoicingNote>,
    pub diagnostics: Vec<GuidedArrangeDiagnostic>,
    /// When the instrument lacks a button the piece needs: semitone shifts, nearest
    /// first, at which the accompaniment can be played. Transpose the melody and the
    /// chords by one of them and arrange again.
    #[serde(default)]
    pub transpositions: Vec<i8>,
    /// Bars whose melody was moved by octaves to fit the keyboard.
    #[serde(default)]
    pub octave_moves: Vec<AccordionOctaveMove>,
    /// Bars in which another staff plays the melody.
    #[serde(default)]
    pub melody_handoffs: Vec<AccordionMelodyHandoff>,
    /// Chords the instrument has no buttons for, played as a near chord it has. Only
    /// `arrange_accordion_solo` substitutes chords.
    #[serde(default)]
    pub substitutions: Vec<AccordionChordSubstitution>,
    pub requires_performer_review: bool,
}

fn failed(diagnostics: Vec<GuidedArrangeDiagnostic>) -> AccordionEditionResult {
    AccordionEditionResult {
        score: None,
        actions: vec![],
        attacks: vec![],
        fingering: vec![],
        bellows: None,
        chord_source: None,
        voicings: vec![],
        diagnostics,
        transpositions: vec![],
        octave_moves: vec![],
        melody_handoffs: vec![],
        substitutions: vec![],
        requires_performer_review: true,
    }
}

fn issue(code: &str, message: String) -> AccordionEditionResult {
    failed(vec![GuidedArrangeDiagnostic {
        code: code.into(),
        message,
        measure_index: None,
    }])
}

fn loses_more_than_the_fifth(voicing: &AccordionVoicingNote) -> bool {
    voicing
        .omitted_pitch_classes
        .iter()
        .any(|pc| !matches!((pc + 12 - voicing.root_pitch_class) % 12, 6..=8))
}

/// One entry for each chord change that needs another root's button or leaves tones out.
fn voicing_notes(
    score: &Score,
    actions: &[ProfiledAccompanimentAction],
    instrument: &LocatedStandardBassProfile,
) -> Result<Vec<AccordionVoicingNote>, String> {
    let mut notes: Vec<AccordionVoicingNote> = Vec::new();
    let mut chord = None;
    for action in actions {
        let a = &action.target;
        // The chord in force is written on the latest accompaniment note or rest.
        let voice = score
            .parts
            .get(a.part)
            .and_then(|p| p.staves.get(a.staff))
            .and_then(|s| s.measures.get(a.measure))
            .and_then(|m| m.voices.get(a.voice))
            .ok_or("an action does not address a voice")?;
        if let Some(symbol) = voice
            .iter()
            .take(a.note + 1)
            .rev()
            .find_map(|n| n.chord_symbol.as_ref())
        {
            chord = Some(symbol);
        }
        let symbol = chord.ok_or("an action has no chord")?;
        let root = accordion_pitch_class(&symbol.root).ok_or("unsupported chord root")?;
        // An empty chord button id means the chord has no Stradella button.
        let own_button = !action.candidate.chord_button_id.is_empty() && {
            let column = instrument
                .locations
                .iter()
                .find(|l| l.id == action.candidate.chord_button_id)
                .ok_or("an action uses an unknown button")?
                .column;
            (i32::from(column) * 7).rem_euclid(12) == i32::from(root)
        };
        if own_button && action.candidate.omitted_pitch_classes.is_empty() {
            continue;
        }
        let note = AccordionVoicingNote {
            measure_index: a.measure,
            chord: symbol.display_text(),
            bass_button_id: action.candidate.bass_button_id.clone(),
            chord_button_id: action.candidate.chord_button_id.clone(),
            omitted_pitch_classes: action.candidate.omitted_pitch_classes.clone(),
            root_pitch_class: root,
        };
        if notes.last().is_none_or(|last| {
            (&last.chord, &last.chord_button_id) != (&note.chord, &note.chord_button_id)
        }) {
            notes.push(note);
        }
    }
    Ok(notes)
}

/// The chords to arrange with when the caller gave none. Written chord symbols are never
/// replaced by a proposal: if they cannot be used, that is reported.
fn find_chords(
    score: &Score,
    melody: &Score,
    reduced: bool,
) -> Result<(Vec<PositionedAccordionChord>, AccordionChordSource), GuidedArrangeDiagnostic> {
    // The melody's own symbols first, then those on any other staff.
    let extract = |part, staff| {
        extract_chord_plan(
            score,
            &ChordPlanExtractionOptions {
                mode: ChordPlanExtractionMode::WrittenSymbols,
                part,
                staff,
                bass_mode: AccordionBassMode::StandardBass,
                ..Default::default()
            },
        )
    };
    let mut written = extract(0, 0);
    for (part, staff) in score
        .parts
        .iter()
        .enumerate()
        .flat_map(|(p, part)| (0..part.staves.len()).map(move |s| (p, s)))
    {
        if !written.observations.is_empty() {
            break;
        }
        written = extract(part, staff);
    }
    // ABC reads quoted words such as "D.C." or "G MINOR" as chords; no chord kind has a
    // full stop or starts with a space.
    let symbols: Vec<_> = written
        .observations
        .into_iter()
        .filter(|entry| !entry.chord.kind.starts_with(['.', ' ']))
        .collect();
    if !symbols.is_empty() {
        // A complete plan is enough: unsupported positions or kinds are reported when the
        // accompaniment is built. A late first chord just leaves the left hand resting.
        if written.plan.is_none()
            && let Some(problem) = written
                .diagnostics
                .iter()
                .find(|d| d.code != "initial-harmony-gap")
        {
            return Err(GuidedArrangeDiagnostic {
                code: "written-chords-unusable".into(),
                message: format!(
                    "the written chord symbols cannot be used ({}); set selection.chords",
                    problem.code
                ),
                measure_index: problem.measure_index,
            });
        }
        let chords = symbols.into_iter().map(|entry| PositionedAccordionChord {
            measure_index: entry.position.measure_index,
            offset_beats: entry.offset_beats,
            chord: entry.chord,
        });
        return Ok((chords.collect(), AccordionChordSource::Written));
    }
    if reduced {
        let chords = sounding_chords(score);
        if !chords.is_empty() {
            return Ok((chords, AccordionChordSource::Sounding));
        }
    }
    let proposed = suggest_chord_plans(
        &melody_for_proposal(melody),
        &ChordProposalRequest {
            bass_mode: AccordionBassMode::StandardBass,
            ..Default::default()
        },
    );
    if let Some(first) = proposed.candidates.into_iter().next() {
        return Ok((
            first.preset_selection.chords,
            AccordionChordSource::Proposed,
        ));
    }
    let reason = proposed
        .diagnostics
        .iter()
        .find(|d| d.code != "jazz-requires-free-bass");
    Err(GuidedArrangeDiagnostic {
        code: "chords-unavailable".into(),
        message: format!(
            "no chords were given or written, and none could be proposed ({}); \
             set selection.chords",
            reason.map_or("no-candidate", |d| d.code.as_str())
        ),
        measure_index: reason.and_then(|d| d.measure_index),
    })
}

/// The melody as the chord proposer reads it: one line, the top note of each chord, in a
/// major or minor key. A modal key becomes the major or minor key on the same tonic.
fn melody_for_proposal(score: &Score) -> Score {
    let mut melody = score.clone();
    plain_mode(&mut melody.settings.key_signature);
    for measure in melody
        .parts
        .iter_mut()
        .flat_map(|part| &mut part.staves)
        .flat_map(|staff| &mut staff.measures)
    {
        if let Some(key) = &mut measure.key_sig {
            plain_mode(key);
        }
        for note in measure.voices.iter_mut().flatten() {
            if note.pitches.len() > 1
                && let Some(top) = note
                    .pitches
                    .iter()
                    .max_by_key(|pitch| pitch.to_midi())
                    .cloned()
            {
                note.pitches = vec![top];
            }
        }
    }
    melody
}

fn plain_mode(key: &mut KeySignature) {
    // Fifths from the signature of the mode to the major or minor key on its tonic.
    let (mode, shift) = match key.mode.as_str() {
        "ionian" => ("major", 0),
        "lydian" => ("major", -1),
        "mixolydian" => ("major", 1),
        "aeolian" => ("minor", 0),
        "dorian" => ("minor", -1),
        "phrygian" => ("minor", 1),
        "locrian" => ("minor", 2),
        _ => return,
    };
    key.mode = mode.into();
    key.fifths = (key.fifths + shift).clamp(-7, 7);
}

/// Whether the instrument has buttons that sound the chord, leaving out tones if need be.
fn playable(chord: &ChordSymbol, profile: &StandardBassProfile) -> bool {
    standard_bass_request_for_chord(chord, true, false)
        .and_then(|request| standard_bass_candidates(profile, &request))
        .is_ok_and(|found| found.iter().any(candidate_fits_generated_range))
}

/// Replace each chord the instrument cannot play by the one it can that shares the most
/// notes with it, then keeps the root, adds the fewest notes and lies nearest in fifths.
/// Augmented and suspended chords are left to their bass-only rule.
fn substitute_chords(
    chords: &mut [PositionedAccordionChord],
    profile: &StandardBassProfile,
    flats: bool,
) -> Vec<AccordionChordSubstitution> {
    const SHARPS: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    const FLATS: [&str; 12] = [
        "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
    ];
    let names = if flats { FLATS } else { SHARPS };
    let available: Vec<(u8, ChordSymbol, Vec<u8>)> = (0..12u8)
        .flat_map(|root| ["major", "minor", "dominant", "diminished"].map(|kind| (root, kind)))
        .filter_map(|(root, kind)| {
            let chord = ChordSymbol {
                root: names[usize::from(root)].into(),
                kind: kind.into(),
                ..Default::default()
            };
            let tones = preset_chord_pitch_classes(&chord)?;
            playable(&chord, profile).then_some((root, chord, tones))
        })
        .collect();
    let mut substitutions = Vec::new();
    for placed in chords {
        if BASS_ONLY_KINDS.contains(&placed.chord.kind.as_str()) || playable(&placed.chord, profile)
        {
            continue;
        }
        let (Some(root), Some(wanted)) = (
            accordion_pitch_class(&placed.chord.root),
            preset_chord_pitch_classes(&placed.chord),
        ) else {
            continue;
        };
        let best = available.iter().max_by_key(|(other, _, tones)| {
            let shared = tones.iter().filter(|t| wanted.contains(t)).count() as i32;
            let steps = (i32::from(*other) - i32::from(root)) * 7;
            let fifths = steps.rem_euclid(12).min((-steps).rem_euclid(12));
            (shared, *other == root, shared - tones.len() as i32, -fifths)
        });
        let Some((_, chord, _)) = best else {
            continue;
        };
        substitutions.push(AccordionChordSubstitution {
            measure_index: placed.measure_index,
            written: placed.chord.display_text(),
            played: chord.display_text(),
        });
        placed.chord = chord.clone();
    }
    substitutions
}

/// Up to three semitone shifts at which the instrument has every button needed.
fn playable_transpositions(
    score: &Score,
    options: &AccordionEditionOptions,
    selection: &AccordionPresetSelection,
) -> Vec<i8> {
    let Some(staff) = score.parts.first().and_then(|part| part.staves.first()) else {
        return vec![];
    };
    let mut found = Vec::new();
    for semitones in [1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6] {
        let Ok(shifted) = transpose_checked(score, semitones) else {
            continue;
        };
        let mut chords = Vec::with_capacity(selection.chords.len());
        for placed in &selection.chords {
            let Some(chord) = transpose_chord_symbol_at(
                score,
                staff,
                placed.measure_index,
                &placed.chord,
                semitones,
            ) else {
                return vec![];
            };
            chords.push(PositionedAccordionChord {
                chord,
                ..placed.clone()
            });
        }
        let trial = AccordionEditionOptions {
            selection: AccordionPresetSelection {
                chords,
                alternative_chords: None,
                ..selection.clone()
            },
            melody: None,
            ..options.clone()
        };
        if prepare(&shifted, &trial, false).is_ok_and(|prepared| {
            arrange_prepared(&prepared, &trial, false, Tweaks::default(), true)
                .score
                .is_some()
        }) {
            found.push(semitones);
            if found.len() == 3 {
                break;
            }
        }
    }
    found
}

/// Arrange a monophonic melody with explicit chords into a marked standard-bass edition.
/// The source score is not changed.
pub fn arrange_accordion_edition(
    score: &Score,
    options: &AccordionEditionOptions,
) -> AccordionEditionResult {
    arrange(score, options, true, Tweaks::default())
}

/// What `arrange_accordion_solo` changes about an edition.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Tweaks {
    /// Write no second right-hand voice.
    pub(super) no_moving_voice: bool,
    /// Play every chord over its root, without inversions.
    pub(super) no_inversions: bool,
    /// Play a chord the instrument lacks as the nearest chord it has.
    pub(super) substitute: bool,
}

/// The right hand and the chords of an edition: everything that does not depend on the
/// pattern, the instrument or the chord changes of [`Tweaks`]. Trying another pattern on the
/// same score starts from here.
pub(super) struct Prepared<'a> {
    score: &'a Score,
    line: Cow<'a, Score>,
    /// The score was reduced to its melody.
    reduced: bool,
    selection: AccordionPresetSelection,
    chord_source: AccordionChordSource,
    octave_moves: Vec<AccordionOctaveMove>,
    melody_handoffs: Vec<AccordionMelodyHandoff>,
    bass_line: OnceCell<BassLine>,
}

pub(super) fn arrange(
    score: &Score,
    options: &AccordionEditionOptions,
    suggest_transpositions: bool,
    tweaks: Tweaks,
) -> AccordionEditionResult {
    // Reported before anything about the score.
    if let Err(error) = stradella_profile(options.bass_buttons) {
        return issue("unknown-instrument-size", error);
    }
    match prepare(score, options, tweaks.no_moving_voice) {
        Ok(prepared) => arrange_prepared(&prepared, options, suggest_transpositions, tweaks, false),
        Err(failure) => *failure,
    }
}

/// `options.pattern` and `options.bass_buttons` are not read here.
pub(super) fn prepare<'a>(
    score: &'a Score,
    options: &AccordionEditionOptions,
    no_moving_voice: bool,
) -> Result<Prepared<'a>, Box<AccordionEditionResult>> {
    // Anything but one line on one staff is first reduced to its melody.
    let several_lines = score.parts.len() != 1
        || score.parts[0].staves.len() != 1
        || score.parts[0].staves[0]
            .measures
            .iter()
            .any(|m| m.voices.iter().skip(1).any(|voice| !voice.is_empty()));
    let reduced = several_lines || options.melody.is_some();
    let several_staves = score.parts.iter().map(|p| p.staves.len()).sum::<usize>() > 1;
    let mut melody_handoffs = Vec::new();
    let mut line = if reduced {
        let from = options.melody.unwrap_or_default();
        let mut melody = match melody_staff(score, from.part, from.staff) {
            Ok(melody) => melody,
            Err(error) => return Err(Box::new(issue("unknown-melody-staff", error))),
        };
        melody_handoffs = hand_over(&mut melody, score, from.part, from.staff)
            .into_iter()
            .map(|(measure_index, part, staff)| AccordionMelodyHandoff {
                measure_index,
                part,
                staff,
            })
            .collect();
        if several_staves {
            fill_rests(&mut melody, score, from.part, from.staff);
        }
        Cow::Owned(melody)
    } else {
        Cow::Borrowed(score)
    };
    let range = options
        .right_hand_range
        .or(reduced.then_some(AccordionKeyRange {
            lowest: 48,
            highest: 96,
        }));
    let mut octave_moves = Vec::new();
    if let Some(range) = range {
        if range.highest.saturating_sub(range.lowest) < 11 {
            return Err(Box::new(issue(
                "invalid-right-hand-range",
                "the range must hold at least an octave".into(),
            )));
        }
        octave_moves = fit_range(line.to_mut(), range.lowest, range.highest)
            .into_iter()
            .map(|(measure_index, semitones)| AccordionOctaveMove {
                measure_index,
                semitones,
            })
            .collect();
    }
    let harmony = options
        .right_hand_harmony
        .unwrap_or(if several_staves { 2 } else { 0 });
    if reduced && harmony > 0 {
        let melody = line.to_mut();
        let (lowest, highest) = range.map_or((48, 96), |r| (r.lowest, r.highest));
        if several_staves && !no_moving_voice {
            let from = options.melody.unwrap_or_default();
            add_moving_voice(melody, score, from.part, from.staff, (lowest, highest));
        }
        thicken(melody, score, harmony.min(4), lowest);
    }
    let mut selection = options.selection.clone();
    let mut chord_source = AccordionChordSource::Given;
    if selection.chords.is_empty() {
        let (chords, source) = match find_chords(score, &line, reduced) {
            Ok(found) => found,
            Err(diagnostic) => return Err(Box::new(failed(vec![diagnostic]))),
        };
        selection.chords = chords;
        chord_source = source;
        // Sounding chords are timed on the whole score; the melody staff may be shorter.
        if chord_source == AccordionChordSource::Sounding {
            let bars = line.parts[0].staves[0].measures.len();
            selection.chords.retain(|c| {
                c.measure_index < bars
                    && c.offset_beats < line.playback_measure_beats(c.measure_index) - 1e-9
            });
        }
    }
    Ok(Prepared {
        score,
        line,
        reduced,
        selection,
        chord_source,
        octave_moves,
        melody_handoffs,
        bass_line: OnceCell::new(),
    })
}

/// Write the accompaniment and the marks over `prepared`. With `only_success`, the caller
/// wants an arrangement or nothing: a chord without buttons is looked for first, and the
/// reasons in a failed result are incomplete.
pub(super) fn arrange_prepared(
    prepared: &Prepared<'_>,
    options: &AccordionEditionOptions,
    suggest_transpositions: bool,
    tweaks: Tweaks,
    only_success: bool,
) -> AccordionEditionResult {
    let instrument = match stradella_profile(options.bass_buttons) {
        Ok(instrument) => instrument,
        Err(error) => return issue("unknown-instrument-size", error),
    };
    let Prepared {
        score,
        line,
        reduced,
        chord_source,
        ..
    } = prepared;
    let mut selection = prepared.selection.clone();
    if tweaks.no_inversions {
        for placed in &mut selection.chords {
            placed.chord.bass = None;
        }
    }
    let substitutions = if tweaks.substitute {
        substitute_chords(
            &mut selection.chords,
            &instrument.profile,
            score.settings.key_signature.fifths < 0,
        )
    } else {
        vec![]
    };
    let accompaniment_options = ProfiledAccompanimentOptions {
        pattern: options.pattern.clone(),
        selection: selection.clone(),
        profile: instrument.profile.clone(),
        allow_chord_omissions: true,
        allow_chord_additions: options.allow_chord_additions,
        transition_policy: None,
    };
    if only_success && certainly_lacks_buttons(line, &accompaniment_options) {
        return failed(vec![]);
    }
    let bass_line = (*reduced && !tweaks.no_inversions && options.pattern == "bass-line")
        .then(|| prepared.bass_line.get_or_init(|| bass_attacks(score)));
    let accompaniment = arrange_profiled_from(
        line,
        &accompaniment_options,
        // Chords written or sounding in the score may start after its first beat.
        matches!(
            chord_source,
            AccordionChordSource::Written | AccordionChordSource::Sounding
        ),
        bass_line,
    );
    let Some(mut output) = accompaniment.score else {
        let missing_button = accompaniment.diagnostics.iter().any(|d| {
            matches!(
                d.code.as_str(),
                "no-standard-bass-candidate" | "missing-alternate-bass-button"
            )
        });
        let mut result = failed(accompaniment.diagnostics);
        if missing_button && suggest_transpositions {
            result.transpositions = playable_transpositions(line, options, &selection);
        }
        return result;
    };
    if options.right_hand_chords {
        fill_right_hand_chords(&mut output, &selection.chords);
    }
    if options.right_hand_fingering {
        write_right_hand_fingering(&mut output, options.right_hand_keyboard);
    }
    let actions = accompaniment.actions;
    let voicings = match voicing_notes(&output, &actions, &instrument) {
        Ok(voicings) => voicings,
        Err(error) => return issue("voicing-failed", error),
    };
    if !options.allow_chord_omissions
        && let Some(lost) = voicings.iter().find(|v| loses_more_than_the_fifth(v))
    {
        return failed(vec![GuidedArrangeDiagnostic {
            code: "chord-tones-omitted".into(),
            message: format!(
                "{} cannot be played without leaving out more than the fifth; \
                 set allow_chord_omissions",
                lost.chord
            ),
            measure_index: Some(lost.measure_index),
        }]);
    }
    let fingering = match propose_stradella_fingering(&actions, &instrument, options.fingering) {
        Ok(fingering) => fingering,
        Err(error) => return issue("fingering-failed", error),
    };
    if let Err(error) = annotate_stradella_notation(&mut output, &actions, &instrument)
        .and_then(|()| apply_stradella_fingering(&mut output, &actions, &fingering))
    {
        return issue("notation-failed", error);
    }
    if let Some(name) = options.register {
        let Some(measure) = output
            .parts
            .first_mut()
            .and_then(|p| p.staves.first_mut())
            .and_then(|s| s.measures.first_mut())
        else {
            return issue("register-failed", "the output has no first measure".into());
        };
        // An authored register at the start wins over the requested one.
        if !measure
            .accordion_registrations
            .iter()
            .any(|m| m.position_beats < 1e-9)
        {
            measure
                .accordion_registrations
                .push(accordion_register(name, 0.0));
        }
    }
    let bellows = match propose_bellows_marks(&output, 0, &options.bellows)
        .and_then(|p| apply_bellows_proposal(&mut output, 0, &p).map(|()| p))
    {
        Ok(proposal) => proposal,
        Err(error) => return issue("bellows-failed", error),
    };
    AccordionEditionResult {
        score: Some(output),
        actions,
        attacks: accompaniment.attacks,
        fingering,
        bellows: Some(bellows),
        chord_source: Some(*chord_source),
        voicings,
        diagnostics: vec![],
        transpositions: vec![],
        octave_moves: prepared.octave_moves.clone(),
        melody_handoffs: prepared.melody_handoffs.clone(),
        substitutions,
        requires_performer_review: true,
    }
}

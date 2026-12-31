//! Explicit-instrument standard-bass accompaniment patterns with per-attack button reports.
//!
//! The default free-bass preset supplies timing only. Every generated attack is
//! replaced by a supplied button; nothing falls back to the default model.
use std::collections::{BTreeMap, BTreeSet, HashMap, btree_map::Entry};

use serde::{Deserialize, Serialize};

use super::{
    arrange::{
        AccordionBassMode, GuidedArrangeDiagnostic, PositionedAccordionChord, accordion_pitch_class,
    },
    arrange_presets::{AccordionPresetSelection, arrange_accordion_preset},
    notation::ChordSymbol,
    pitch::{Pitch, Step},
    playback::to_playback_events_bounded,
    score::{NoteAddr, Score},
    standard_bass::{
        StandardBassCandidate, StandardBassProfile, StandardBassRequest, standard_bass_candidates,
        standard_bass_request_for_chord,
    },
    standard_bass_preset::{ProfiledBassPulseActionKind, candidate_fits_generated_range},
    standard_bass_templates::BassLine,
    standard_bass_templates::{Template, TemplateError, meter_template},
    standard_bass_transition::StandardBassTransitionPolicy,
};

/// (preset id, supported meters). Other presets are reported as unsupported.
const PATTERNS: &[(&str, &[(u8, u8)])] = &[
    ("bass-pulse", PULSE_METERS),
    ("alternating-bass", PULSE_METERS),
    ("offbeat-chords", PULSE_METERS),
    ("waltz-bass", &[(3, 4)]),
    ("waltz-alternating-bass", &[(3, 4)]),
    ("march", &[(2, 4), (4, 4), (2, 2), (6, 8)]),
    ("tango", &[(2, 4), (4, 4)]),
    ("habanera", &[(2, 4), (4, 4)]),
    ("bass-line", PULSE_METERS),
];
const PULSE_METERS: &[(u8, u8)] = &[
    (1, 4),
    (2, 4),
    (3, 4),
    (4, 4),
    (5, 4),
    (6, 4),
    (7, 4),
    (2, 2),
    (3, 2),
    (1, 8),
    (2, 8),
    (3, 8),
    (4, 8),
    (5, 8),
    (6, 8),
    (7, 8),
    (8, 8),
    (9, 8),
    (12, 8),
    (2, 16),
    (3, 16),
    (4, 16),
    (5, 16),
    (6, 16),
    (7, 16),
    (9, 16),
    (12, 16),
];
/// Patterns and meters whose timing comes from the built-in presets.
const PRESET_PATTERNS: &[&str] = &[
    "bass-pulse",
    "alternating-bass",
    "offbeat-chords",
    "waltz-bass",
    "waltz-alternating-bass",
];
const PRESET_METERS: &[(u8, u8)] = &[(2, 4), (3, 4), (4, 4), (9, 8)];
/// Chords the Stradella system has no chord button for: only their bass is played.
pub(super) const BASS_ONLY_KINDS: &[&str] = &["augmented", "suspended-fourth", "suspended-second"];
const MAX_ATTACKS: usize = 131_072;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfiledAccompanimentOptions {
    /// One of [`profiled_accompaniment_capabilities`]' supported pattern ids.
    pub pattern: String,
    pub selection: AccordionPresetSelection,
    pub profile: StandardBassProfile,
    pub allow_chord_omissions: bool,
    pub allow_chord_additions: bool,
    /// Optional caller-supplied screening of the expanded playback attacks.
    #[serde(default)]
    pub transition_policy: Option<StandardBassTransitionPolicy>,
}

/// One written attack: exactly one pressed button, never an implied simultaneous pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfiledAccompanimentAction {
    pub target: NoteAddr,
    pub kind: ProfiledBassPulseActionKind,
    pub button_id: String,
    pub button_position: i16,
    /// Actual MIDI pitches sounded at this attack.
    pub sounding_midi: Vec<u8>,
    /// True for a bass button other than the harmony's bass (e.g. an alternating fifth).
    pub alternate_bass: bool,
    /// Requested chord pitch classes absent from this attack alone.
    pub omitted_pitch_classes: Vec<u8>,
    /// Pitch classes this attack sounds outside the requested chord.
    pub added_pitch_classes: Vec<u8>,
    /// Bass and chord button pair chosen for the harmony in effect. Its omissions
    /// describe the pair sounding together, which this pattern does not do.
    pub candidate: StandardBassCandidate,
}

/// One playback attack in performance order, including repeats and endings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfiledAccompanimentAttack {
    pub action_index: usize,
    pub time_secs: f64,
    pub duration_secs: f64,
    /// Time since the previous attack of either kind; None for the first.
    pub elapsed_ms: Option<f64>,
    /// Movement from the previous button of the same kind; None for the first of its kind.
    pub position_delta: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfiledAccompanimentResult {
    /// None on failure: no partial score, actions, or attacks are returned.
    pub score: Option<Score>,
    pub actions: Vec<ProfiledAccompanimentAction>,
    pub attacks: Vec<ProfiledAccompanimentAttack>,
    /// Selected melody notes, copied unchanged to the same addresses in the output.
    pub source_notes: Vec<NoteAddr>,
    /// Accompaniment notes; they have no source note and are realized by `actions`.
    pub generated_notes: Vec<NoteAddr>,
    pub diagnostics: Vec<GuidedArrangeDiagnostic>,
    pub resolved_options: ProfiledAccompanimentOptions,
    pub requires_performer_review: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfiledAccompanimentPattern {
    pub id: String,
    /// Supported meters as `[numerator, denominator]`.
    pub meters: Vec<[u8; 2]>,
    /// Melody layers combinable with this pattern; currently only the unchanged melody.
    pub melody_layers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnsupportedProfiledPattern {
    pub id: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfiledAccompanimentCapabilities {
    pub patterns: Vec<ProfiledAccompanimentPattern>,
    pub unsupported: Vec<UnsupportedProfiledPattern>,
}

/// Machine-readable support table. Every other default preset is listed with a reason.
pub fn profiled_accompaniment_capabilities() -> ProfiledAccompanimentCapabilities {
    let defaults = super::arrange_presets::accordion_preset_capabilities();
    ProfiledAccompanimentCapabilities {
        patterns: PATTERNS
            .iter()
            .map(|(id, meters)| ProfiledAccompanimentPattern {
                id: (*id).into(),
                meters: meters.iter().map(|(n, d)| [*n, *d]).collect(),
                melody_layers: vec!["unchanged".into()],
            })
            .collect(),
        unsupported: defaults
            .presets
            .into_iter()
            .filter(|preset| !PATTERNS.iter().any(|(id, _)| *id == preset.id))
            .map(|preset| UnsupportedProfiledPattern {
                reason: if preset.requires_free_bass {
                    "requires free bass".into()
                } else if preset.accompaniment.is_none() {
                    "melody layer without a bass/chord pattern".into()
                } else {
                    "not yet mapped to explicit buttons".into()
                },
                id: preset.id,
            })
            .collect(),
    }
}

fn fail(
    options: &ProfiledAccompanimentOptions,
    code: &str,
    message: impl Into<String>,
    measure_index: Option<usize>,
) -> ProfiledAccompanimentResult {
    ProfiledAccompanimentResult {
        score: None,
        actions: vec![],
        attacks: vec![],
        source_notes: vec![],
        generated_notes: vec![],
        diagnostics: vec![GuidedArrangeDiagnostic {
            code: code.into(),
            message: message.into(),
            measure_index,
        }],
        resolved_options: options.clone(),
        requires_performer_review: true,
    }
}

/// The buttons and harmony in effect at a point of the accompaniment.
struct CurrentHarmony {
    candidate: StandardBassCandidate,
    requested: BTreeSet<u8>,
    bass_class: u8,
    chord: ChordSymbol,
    /// Whether this harmony's bass has been played yet.
    bass_sounded: bool,
}

/// What a chord asks of the instrument, and whether only its bass can be played.
fn chord_request(
    chord: &ChordSymbol,
    allow_omissions: bool,
    allow_additions: bool,
) -> Result<(StandardBassRequest, bool), String> {
    let bass_only = allow_omissions && BASS_ONLY_KINDS.contains(&chord.kind.as_str());
    let allow_additions = allow_additions || bass_only;
    let request = if bass_only {
        // A chordless chord borrows the major triad on its root to find the bass.
        let mut playable = chord.clone();
        playable.kind = "major".into();
        standard_bass_request_for_chord(&playable, allow_omissions, allow_additions)
    } else {
        standard_bass_request_for_chord(chord, allow_omissions, allow_additions)
    }?;
    Ok((request, bass_only))
}

/// Whether [`arrange_profiled_from`] is certain to fail because a chord has no buttons,
/// found from the chords alone. A search over keys uses it to pass over most of them without
/// writing an accompaniment. `false` only means that it has to be tried.
pub(super) fn certainly_lacks_buttons(
    score: &Score,
    options: &ProfiledAccompanimentOptions,
) -> bool {
    // The offbeat preset may start a chord on a rest, where a later chord can replace it.
    if options.pattern == "offbeat-chords" {
        return false;
    }
    let chords = &options.selection.chords;
    // Ticks on which every template can start a chord.
    let tick = |c: &PositionedAccordionChord| (c.offset_beats * 64.0).round();
    if !chords.windows(2).all(|pair| {
        (pair[0].measure_index, tick(&pair[0])) < (pair[1].measure_index, tick(&pair[1]))
    }) {
        return false;
    }
    // Only a chord the accompaniment is sure to announce counts: on the grid, clear of the
    // end of its bar, and not taken for a repetition of the chord before it.
    let announced = |index: usize, c: &PositionedAccordionChord| {
        let ticks = c.offset_beats * 64.0;
        ticks >= 0.0
            && ticks % 4.0 == 0.0
            && ticks + 4.0 <= score.playback_measure_beats(c.measure_index) * 64.0
            && (ticks == 0.0
                || index
                    .checked_sub(1)
                    .is_none_or(|before| chords[before].chord.root != c.chord.root))
    };
    let mut known: Vec<(&ChordSymbol, bool)> = Vec::new();
    chords.iter().enumerate().any(|(index, placed)| {
        let chord = &placed.chord;
        let same = |other: &ChordSymbol| {
            (&other.root, &other.kind, &other.bass, &other.degrees)
                == (&chord.root, &chord.kind, &chord.bass, &chord.degrees)
        };
        let playable = match known.iter().find(|(other, _)| same(other)) {
            Some(&(_, playable)) => playable,
            None => {
                let playable = chord_request(
                    chord,
                    options.allow_chord_omissions,
                    options.allow_chord_additions,
                )
                .and_then(|(request, _)| standard_bass_candidates(&options.profile, &request))
                .is_ok_and(|found| found.iter().any(candidate_fits_generated_range));
                known.push((chord, playable));
                playable
            }
        };
        !playable && announced(index, placed)
    })
}

type AddrKey = (usize, usize, usize, usize, usize);

fn key(addr: &NoteAddr) -> AddrKey {
    (addr.part, addr.staff, addr.measure, addr.voice, addr.note)
}

fn pitch_classes(midi: &[u8]) -> BTreeSet<u8> {
    midi.iter().map(|pitch| pitch % 12).collect()
}

/// How far a button pair is from the way players voice the chord. Lower is better:
/// no added notes, then keeping the tones that name the chord (leaving out the fifth costs
/// nothing), then a chord button that holds the root, such as the seventh button for a
/// dominant seventh.
fn idiom_rank(root: u8, candidate: &StandardBassCandidate) -> (usize, u32, bool) {
    let lost = candidate
        .omitted_pitch_classes
        .iter()
        .map(|pc| match (pc + 12 - root) % 12 {
            6..=8 => 0,
            2 => 1,
            9..=11 => 2,
            3 | 4 => 3,
            _ => 4,
        })
        .sum();
    let rootless = !candidate.chord_midi.iter().any(|pitch| pitch % 12 == root);
    (candidate.added_pitch_classes.len(), lost, rootless)
}

/// The pitch class an alternating bass moves to: the chord's own fifth, or its root when
/// the fifth is already the bass.
fn alternate_bass_class(chord: &ChordSymbol, bass_class: u8) -> Option<u8> {
    let root = accordion_pitch_class(&chord.root)?;
    let fifth = match chord.kind.as_str() {
        "diminished" | "diminished-seventh" | "half-diminished" => 6,
        "augmented" => 8,
        _ => 7,
    };
    let other = (root + fifth) % 12;
    Some(if other == bass_class { root } else { other })
}

/// Spell a sounding pitch as a tone of the chord, so a G minor button reads B flat.
pub(super) fn spell(midi: u8, chord: &ChordSymbol) -> Pitch {
    let fallback = Pitch::from_midi(midi, chord.root.ends_with('b'));
    let (Some(root), Some(letter)) = (
        accordion_pitch_class(&chord.root),
        chord.root.chars().next().and_then(Step::from_char),
    ) else {
        return fallback;
    };
    let written_bass = chord
        .bass
        .as_deref()
        .filter(|name| accordion_pitch_class(name) == Some(midi % 12))
        .and_then(|name| name.chars().next())
        .and_then(Step::from_char);
    let step = written_bass.or_else(|| {
        let degree = match (midi % 12 + 12 - root) % 12 {
            0 => 0,
            1 | 2 => 1,
            3 | 4 => 2,
            5 => 3,
            6..=8 => 4,
            9 if chord.kind == "diminished-seventh" => 6,
            9 => 5,
            _ => 6,
        };
        const LETTERS: &[u8; 7] = b"CDEFGAB";
        let start = LETTERS.iter().position(|&c| c == letter.to_char() as u8)?;
        Step::from_char(char::from(LETTERS[(start + degree) % 7]))
    });
    let Some(step) = step else {
        return fallback;
    };
    let alter = (i16::from(midi % 12) - i16::from(step.to_semitone()) + 18) % 12 - 6;
    if alter.abs() > 2 {
        return fallback;
    }
    let octave = (i16::from(midi) - i16::from(step.to_semitone()) - alter) / 12 - 1;
    Pitch::with_alter(step, octave as i8, alter as i8)
}

/// Give every chord symbol of the accompaniment the written chord in force at its time.
fn restore_chord_symbols(score: &mut Score, chords: &[PositionedAccordionChord]) {
    let Some(staff) = score.parts.first_mut().and_then(|p| p.staves.get_mut(1)) else {
        return;
    };
    for (index, measure) in staff.measures.iter_mut().enumerate() {
        let mut beats = 0.0;
        for note in measure.voices.first_mut().into_iter().flatten() {
            if let Some(symbol) = &mut note.chord_symbol
                && let Some(written) = chords
                    .iter()
                    .filter(|c| (c.measure_index, c.offset_beats) <= (index, beats + 1e-9))
                    .max_by(|a, b| {
                        (a.measure_index, a.offset_beats)
                            .partial_cmp(&(b.measure_index, b.offset_beats))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
            {
                *symbol = written.chord.clone();
            }
            beats += note.beats();
        }
    }
}

/// The melody and a left-hand staff with the pattern's timing, before buttons are chosen.
fn template_score(
    score: &Score,
    options: &ProfiledAccompanimentOptions,
    meters: &[(u8, u8)],
    lead_rest: bool,
    bass_line: Option<&BassLine>,
) -> Result<Template, TemplateError> {
    let mut meter = (
        score.settings.time_signature.numerator,
        score.settings.time_signature.denominator,
    );
    let mut preset_meters = true;
    for (index, measure) in score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map_or(&[][..], |staff| &staff.measures)
        .iter()
        .enumerate()
    {
        if let Some(time) = &measure.time_sig {
            meter = (time.numerator, time.denominator);
        }
        if !meters.contains(&meter) {
            return Err((
                "unsupported-meter".into(),
                format!("{} does not support this meter", options.pattern),
                Some(index),
            ));
        }
        preset_meters &= PRESET_METERS.contains(&meter);
    }
    let starts_late = lead_rest
        && !options
            .selection
            .chords
            .iter()
            .any(|c| c.measure_index == 0 && c.offset_beats < 1e-9);
    if starts_late || !preset_meters || !PRESET_PATTERNS.contains(&options.pattern.as_str()) {
        return meter_template(
            score,
            &options.selection.chords,
            &options.pattern,
            lead_rest,
            bass_line,
        );
    }
    // The presets want a single melody line; the written chords are put back afterwards.
    let mut melody = score.clone();
    for measure in melody
        .parts
        .iter_mut()
        .take(1)
        .flat_map(|part| part.staves.iter_mut().take(1))
        .flat_map(|staff| &mut staff.measures)
    {
        for (index, voice) in measure.voices.iter_mut().enumerate() {
            if index > 0 {
                voice.clear();
            }
            for note in voice {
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
    }
    let mut selection = options.selection.clone();
    selection.bass_mode = AccordionBassMode::FreeBass;
    // The template only supplies timing, so chords it cannot realize stand in as triads;
    // the written symbols are put back before the buttons are chosen.
    for placed in &mut selection.chords {
        if standard_bass_request_for_chord(&placed.chord, true, false).is_ok() {
            placed.chord.kind = "major".into();
        }
    }
    let template = arrange_accordion_preset(&melody, selection, &options.pattern);
    let Some(mut output) = template.score else {
        if let Some(d) = template.diagnostics.first()
            && d.code != "unsupported-rhythm"
        {
            return Err((d.code.clone().into(), d.message.clone(), d.measure_index));
        }
        // Chord changes the presets cannot split, such as one off the beat.
        return meter_template(
            score,
            &options.selection.chords,
            &options.pattern,
            lead_rest,
            bass_line,
        );
    };
    if let (Some(written), Some(staff)) = (
        score.parts.first().and_then(|part| part.staves.first()),
        output
            .parts
            .first_mut()
            .and_then(|part| part.staves.first_mut()),
    ) {
        *staff = written.clone();
    }
    Ok(Template {
        score: output,
        source_notes: template.source_notes,
        generated_notes: template.generated_notes,
    })
}

/// Generate a supported pattern from explicit button pitches. The melody is unchanged;
/// a missing button is diagnosed instead of being supplied by the default model.
pub fn arrange_profiled_accompaniment(
    score: &Score,
    options: &ProfiledAccompanimentOptions,
) -> ProfiledAccompanimentResult {
    arrange_profiled_from(score, options, false, None)
}

/// As [`arrange_profiled_accompaniment`]; with `lead_rest`, the left hand rests until the
/// first chord instead of requiring one at the start.
pub(super) fn arrange_profiled_from(
    score: &Score,
    options: &ProfiledAccompanimentOptions,
    lead_rest: bool,
    bass_line: Option<&BassLine>,
) -> ProfiledAccompanimentResult {
    let Some((_, meters)) = PATTERNS.iter().find(|(id, _)| *id == options.pattern) else {
        return fail(
            options,
            "unsupported-profiled-pattern",
            "pattern is not available with an explicit button profile",
            None,
        );
    };
    if options.selection.bass_mode != AccordionBassMode::StandardBass {
        return fail(
            options,
            "invalid-bass-mode",
            "select standard bass for an instrument-profiled pattern",
            None,
        );
    }
    let Template {
        score: mut output,
        source_notes,
        mut generated_notes,
    } = match template_score(score, options, meters, lead_rest, bass_line) {
        Ok(template) => template,
        Err((code, message, measure)) => return fail(options, &code, message, measure),
    };
    restore_chord_symbols(&mut output, &options.selection.chords);
    let mut silenced = BTreeSet::new();
    let mut current: Option<CurrentHarmony> = None;
    let mut chosen = BTreeMap::new();
    let mut actions = Vec::new();
    let Some(left) = output
        .parts
        .first_mut()
        .and_then(|part| part.staves.get_mut(1))
    else {
        return fail(
            options,
            "invalid-output",
            "pattern has no accompaniment staff",
            None,
        );
    };
    for (measure_index, bar) in left.measures.iter_mut().enumerate() {
        let Some(voice) = bar.voices.first_mut() else {
            continue;
        };
        for (note_index, note) in voice.iter_mut().enumerate() {
            if let Some(chord) = &note.chord_symbol {
                let (request, bass_only) = match chord_request(
                    chord,
                    options.allow_chord_omissions,
                    options.allow_chord_additions,
                ) {
                    Ok(request) => request,
                    Err(error) => {
                        return fail(options, "unsupported-chord", error, Some(measure_index));
                    }
                };
                // A song repeats its chords, so each search is made once.
                let root = accordion_pitch_class(&chord.root);
                let key = (
                    request.pitch_classes.clone(),
                    request.bass_pitch_class,
                    request.allow_omissions,
                    request.allow_additions,
                    root,
                );
                let found = match chosen.entry(key) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        let mut candidates =
                            match standard_bass_candidates(&options.profile, &request) {
                                Ok(candidates) => candidates,
                                Err(error) => {
                                    return fail(
                                        options,
                                        "invalid-profile",
                                        error,
                                        Some(measure_index),
                                    );
                                }
                            };
                        if let Some(root) = root {
                            candidates.sort_by_key(|candidate| idiom_rank(root, candidate));
                        }
                        entry.insert(candidates.into_iter().find(candidate_fits_generated_range))
                    }
                };
                let Some(candidate) = found.clone() else {
                    return fail(
                        options,
                        "no-standard-bass-candidate",
                        format!(
                            "no permitted buttons for {} in the supplied profile",
                            chord.display_text()
                        ),
                        Some(measure_index),
                    );
                };
                let mut candidate = candidate;
                let mut requested: BTreeSet<u8> = request.pitch_classes.iter().copied().collect();
                if bass_only {
                    let Some(tones) = super::arrange::preset_chord_pitch_classes(chord) else {
                        return fail(
                            options,
                            "unsupported-chord",
                            "unsupported chord root or bass",
                            Some(measure_index),
                        );
                    };
                    requested = tones.into_iter().collect();
                    candidate.chord_button_id.clear();
                    candidate.chord_midi.clear();
                    candidate.added_pitch_classes.clear();
                    candidate.omitted_pitch_classes = requested
                        .iter()
                        .copied()
                        .filter(|pc| *pc != candidate.bass_midi % 12)
                        .collect();
                }
                current = Some(CurrentHarmony {
                    candidate,
                    requested,
                    bass_class: request.bass_pitch_class,
                    chord: chord.clone(),
                    bass_sounded: false,
                });
            }
            if note.is_rest {
                continue;
            }
            // No supported pattern ties attacks; a tie would keep template pitches.
            if note.tie_start || note.tie_end {
                return fail(
                    options,
                    "unsupported-template-tie",
                    "tied accompaniment notes are not mapped to buttons",
                    Some(measure_index),
                );
            }
            let Some(CurrentHarmony {
                candidate,
                requested,
                bass_class,
                chord,
                bass_sounded,
            }) = current.as_mut()
            else {
                return fail(
                    options,
                    "missing-harmony",
                    "no chord covers the accompaniment",
                    Some(measure_index),
                );
            };
            // A chord without a chord button still has to be heard once, on its bass.
            let chordless = candidate.chord_button_id.is_empty() && note.pitches.len() > 1;
            let stand_in = chordless && !*bass_sounded;
            if stand_in {
                note.pitches = vec![Pitch::from_midi(36 + *bass_class, false)];
                note.articulations.clear();
            }
            let (kind, button_id, midi, alternate_bass) = if note.pitches.len() == 1 {
                let wanted = note.pitches[0].to_midi().rem_euclid(12) as u8;
                if wanted == *bass_class {
                    (
                        ProfiledBassPulseActionKind::Bass,
                        candidate.bass_button_id.clone(),
                        vec![candidate.bass_midi],
                        false,
                    )
                } else {
                    // A bass line names its own note; other patterns alternate by chord.
                    let wanted = if options.pattern == "bass-line" {
                        wanted
                    } else {
                        alternate_bass_class(chord, *bass_class).unwrap_or(wanted)
                    };
                    let from = options
                        .profile
                        .bass_buttons
                        .iter()
                        .find(|button| button.id == candidate.bass_button_id)
                        .map_or(0, |button| button.position);
                    let Some(button) = options
                        .profile
                        .bass_buttons
                        .iter()
                        .filter(|button| {
                            button.midi % 12 == wanted && (36..=84).contains(&button.midi)
                        })
                        .min_by_key(|button| {
                            (
                                (i32::from(button.position) - i32::from(from)).unsigned_abs(),
                                button.midi.abs_diff(candidate.bass_midi),
                            )
                        })
                    else {
                        return fail(
                            options,
                            "missing-alternate-bass-button",
                            format!("the profile has no bass button for pitch class {wanted}"),
                            Some(measure_index),
                        );
                    };
                    (
                        ProfiledBassPulseActionKind::Bass,
                        button.id.clone(),
                        vec![button.midi],
                        true,
                    )
                }
            } else if chordless {
                silenced.insert((measure_index, note_index));
                note.is_rest = true;
                note.pitches.clear();
                note.articulations.clear();
                continue;
            } else {
                (
                    ProfiledBassPulseActionKind::Chord,
                    candidate.chord_button_id.clone(),
                    candidate.chord_midi.clone(),
                    false,
                )
            };
            *bass_sounded |= kind == ProfiledBassPulseActionKind::Bass;
            let position = match kind {
                ProfiledBassPulseActionKind::Bass => options
                    .profile
                    .bass_buttons
                    .iter()
                    .find(|button| button.id == button_id)
                    .map(|button| button.position),
                ProfiledBassPulseActionKind::Chord => options
                    .profile
                    .chord_buttons
                    .iter()
                    .find(|button| button.id == button_id)
                    .map(|button| button.position),
            };
            let Some(button_position) = position else {
                return fail(
                    options,
                    "invalid-profile",
                    "selected button is absent from the profile",
                    Some(measure_index),
                );
            };
            let sounding = pitch_classes(&midi);
            note.pitches = midi.iter().map(|pitch| spell(*pitch, chord)).collect();
            actions.push(ProfiledAccompanimentAction {
                target: NoteAddr {
                    part: 0,
                    staff: 1,
                    measure: measure_index,
                    voice: 0,
                    note: note_index,
                },
                kind,
                button_id,
                button_position,
                sounding_midi: midi,
                alternate_bass,
                omitted_pitch_classes: requested.difference(&sounding).copied().collect(),
                added_pitch_classes: sounding.difference(requested).copied().collect(),
                candidate: candidate.clone(),
            });
        }
    }
    if !super::validate::validate(&output).is_valid() {
        return fail(
            options,
            "invalid-output",
            "profiled pattern produced an invalid score",
            None,
        );
    }
    if super::standard_bass_preset::melody_signature(score)
        .ok()
        .is_none_or(|before| {
            super::standard_bass_preset::melody_signature(&output).ok() != Some(before)
        })
    {
        return fail(
            options,
            "melody-playback-changed",
            "selected melody playback could not be preserved exactly",
            None,
        );
    }
    let attacks = match expanded_attacks(&output, &actions, options.transition_policy.as_ref()) {
        Ok(attacks) => attacks,
        Err((code, message, measure)) => return fail(options, code, message, measure),
    };
    generated_notes.retain(|a| !silenced.contains(&(a.measure, a.note)));
    ProfiledAccompanimentResult {
        score: Some(output),
        actions,
        attacks,
        source_notes,
        generated_notes,
        diagnostics: vec![],
        resolved_options: options.clone(),
        requires_performer_review: true,
    }
}

type AttackError = (&'static str, String, Option<usize>);

/// Check every playback attack against its action and screen movement in performance order.
fn expanded_attacks(
    output: &Score,
    actions: &[ProfiledAccompanimentAction],
    policy: Option<&StandardBassTransitionPolicy>,
) -> Result<Vec<ProfiledAccompanimentAttack>, AttackError> {
    let too_large = || {
        (
            "transition-playback-too-large",
            "could not construct a bounded playback timeline".to_string(),
            None,
        )
    };
    let events =
        to_playback_events_bounded(output, &Default::default()).map_err(|_| too_large())?;
    let by_target: HashMap<_, _> = actions
        .iter()
        .enumerate()
        .map(|(index, action)| (key(&action.target), index))
        .collect();
    // One entry per (time, address): an attack with its duration and sounding pitches.
    let mut grouped: Vec<(f64, NoteAddr, f64, BTreeSet<u8>)> = Vec::new();
    let mut slots: HashMap<(u64, AddrKey), usize> = HashMap::new();
    for event in &events {
        let Some(addr) = event
            .source
            .as_ref()
            .filter(|addr| addr.part == 0 && addr.staff == 1 && addr.voice == 0)
        else {
            continue;
        };
        if !event.time_secs.is_finite() || event.time_secs < 0.0 {
            return Err((
                "transition-invalid-time",
                "accompaniment playback has an invalid timestamp".into(),
                Some(addr.measure),
            ));
        }
        match slots.get(&(event.time_secs.to_bits(), key(addr))) {
            Some(&slot) => {
                let (_, _, duration, pitches) = &mut grouped[slot];
                *duration = duration.max(event.duration_secs);
                pitches.insert(event.pitch_midi);
            }
            None => {
                slots.insert((event.time_secs.to_bits(), key(addr)), grouped.len());
                grouped.push((
                    event.time_secs,
                    addr.clone(),
                    event.duration_secs,
                    BTreeSet::from([event.pitch_midi]),
                ));
            }
        }
        if grouped.len() > MAX_ATTACKS {
            return Err(too_large());
        }
    }
    grouped.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut attacks = Vec::with_capacity(grouped.len());
    let mut previous_time: Option<f64> = None;
    let mut previous_position: [Option<i16>; 2] = [None, None];
    for (time, addr, duration, pitches) in grouped {
        let Some(&action_index) = by_target.get(&key(&addr)) else {
            return Err((
                "transition-unmapped-action",
                "playback attack has no button action".into(),
                Some(addr.measure),
            ));
        };
        let action = &actions[action_index];
        if pitches != action.sounding_midi.iter().copied().collect() {
            return Err((
                "transition-playback-mismatch",
                "button action and sounding pitches disagree".into(),
                Some(addr.measure),
            ));
        }
        let side = usize::from(action.kind == ProfiledBassPulseActionKind::Chord);
        let elapsed_ms = previous_time.map(|previous| (time - previous) * 1000.0);
        let position_delta = previous_position[side].map(|previous| {
            (i32::from(action.button_position) - i32::from(previous))
                .unsigned_abs()
                .min(u32::from(u16::MAX)) as u16
        });
        if let Some(policy) = policy {
            if let Some(elapsed) = elapsed_ms
                && elapsed + 1e-7 < f64::from(policy.min_attack_interval_ms)
            {
                return Err((
                    "transition-too-fast",
                    format!(
                        "button attacks are {elapsed:.3} ms apart; policy requires {} ms",
                        policy.min_attack_interval_ms
                    ),
                    Some(addr.measure),
                ));
            }
            if let Some(distance) = position_delta
                && distance > policy.max_position_delta
            {
                return Err((
                    "transition-too-far",
                    format!(
                        "button movement is {distance} units; policy allows {}",
                        policy.max_position_delta
                    ),
                    Some(addr.measure),
                ));
            }
        }
        previous_time = Some(time);
        previous_position[side] = Some(action.button_position);
        attacks.push(ProfiledAccompanimentAttack {
            action_index,
            time_secs: time,
            duration_secs: duration,
            elapsed_ms,
            position_delta,
        });
    }
    if attacks.is_empty() {
        return Err((
            "transition-no-attacks",
            "no audible standard-bass attacks were generated".into(),
            None,
        ));
    }
    Ok(attacks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        accordion_stradella::stradella_profile,
        duration::Duration,
        score::{Note, Score},
    };

    /// The early check may only pass over what the full arrangement refuses, wherever the
    /// chord without buttons stands, on or off the grid, alone or after the same root.
    #[test]
    fn an_early_refusal_is_always_a_real_one() {
        let (mut refused, mut arranged) = (0, 0);
        for &(pattern, meters) in PATTERNS {
            for &(numerator, denominator) in meters {
                if !matches!(
                    (numerator, denominator),
                    (1, 4) | (2, 4) | (3, 4) | (4, 4) | (6, 8)
                ) {
                    continue;
                }
                let mut score = Score::new("t", 120, numerator, denominator, 0, 2);
                for bar in &mut score.parts[0].staves[0].measures {
                    bar.voices[0] = (0..u32::from(numerator) * 16 / u32::from(denominator))
                        .map(|_| Note::new(Pitch::from_midi(84, false), Duration::Sixteenth))
                        .collect();
                }
                let beats = f64::from(numerator) * 4.0 / f64::from(denominator);
                for (root, kind) in [
                    ("C", "major"),
                    ("C", "minor"),
                    ("C", "diminished"),
                    ("F#", "major"),
                    ("Db", "dominant"),
                    ("B", "half-diminished"),
                ] {
                    for (measure, offset) in [
                        (0, 0.0),
                        (0, 0.25),
                        (0, 0.03),
                        (0, beats / 2.0),
                        (0, beats - 0.25),
                        (0, beats - 0.03),
                        (1, 0.0),
                    ] {
                        let chord =
                            |measure, offset, root: &str, kind: &str| PositionedAccordionChord {
                                measure_index: measure,
                                offset_beats: offset,
                                chord: serde_json::from_value(
                                    serde_json::json!({"root": root, "kind": kind}),
                                )
                                .expect("a chord"),
                            };
                        let mut chords = vec![chord(measure, offset, root, kind)];
                        if (measure, offset) != (0, 0.0) {
                            chords.insert(0, chord(0, 0.0, "C", "major"));
                        }
                        for buttons in [12, 48] {
                            let options = ProfiledAccompanimentOptions {
                                pattern: pattern.into(),
                                selection: AccordionPresetSelection {
                                    chords: chords.clone(),
                                    alternative_chords: None,
                                    inversion: None,
                                    bass_mode: AccordionBassMode::StandardBass,
                                },
                                profile: stradella_profile(buttons).expect("a size").profile,
                                allow_chord_omissions: true,
                                allow_chord_additions: false,
                                transition_policy: None,
                            };
                            let result = arrange_profiled_from(&score, &options, true, None);
                            if certainly_lacks_buttons(&score, &options) {
                                refused += 1;
                                assert!(
                                    result.score.is_none(),
                                    "{pattern} {numerator}/{denominator} {root} {kind} at \
                                     {measure}:{offset} with {buttons} buttons"
                                );
                            } else {
                                arranged += usize::from(result.score.is_some());
                            }
                        }
                    }
                }
            }
        }
        assert!(refused > 100 && arranged > 100, "{refused} {arranged}");
    }
}

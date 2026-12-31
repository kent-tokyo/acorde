//! Any score as an accordion solo in one call: the melody, the pattern and, for a small
//! instrument, the key are chosen from the score itself.
use serde::{Deserialize, Serialize};

use super::{
    accordion_edition::{
        AccordionEditionOptions, AccordionEditionResult, AccordionKeyRange, AccordionMelodySource,
        AccordionRightHandKeyboard, Prepared, Tweaks, arrange, arrange_prepared, prepare,
    },
    accordion_register::AccordionRegisterName,
    accordion_stradella::stradella_profile,
    arrange::AccordionBassMode,
    arrange_presets::AccordionPresetSelection,
    notation::{BeamState, Clef},
    score::{Score, transpose_checked},
};

/// How much the player is asked to do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccordionSoloLevel {
    /// The melody alone over a plain bass and chord.
    Easy,
    /// One note under the melody and an alternating bass.
    #[default]
    Standard,
    /// Up to two notes under the melody, moving lines as a second voice, and the source's
    /// own bass.
    Full,
}

/// Every field may be left out.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AccordionSoloOptions {
    pub level: AccordionSoloLevel,
    /// Bass button count of the instrument (see `STRADELLA_SIZES`).
    pub bass_buttons: u16,
    /// The staff that holds the melody; chosen from the score when absent.
    pub melody: Option<AccordionMelodySource>,
    /// A profiled accompaniment pattern; chosen from the level and meter when absent.
    pub pattern: Option<String>,
    pub register: Option<AccordionRegisterName>,
    pub right_hand_range: Option<AccordionKeyRange>,
    pub right_hand_keyboard: AccordionRightHandKeyboard,
    /// Move the piece to the nearest key the instrument has the buttons for.
    pub transpose_to_fit: bool,
    /// Write finger numbers on both hands.
    pub fingering: bool,
}

impl Default for AccordionSoloOptions {
    fn default() -> Self {
        Self {
            level: AccordionSoloLevel::default(),
            bass_buttons: 120,
            melody: None,
            pattern: None,
            register: None,
            right_hand_range: None,
            right_hand_keyboard: AccordionRightHandKeyboard::default(),
            transpose_to_fit: true,
            fingering: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccordionSoloResult {
    /// The arrangement, with its score or the reasons there is none.
    pub edition: AccordionEditionResult,
    pub level: AccordionSoloLevel,
    /// The staff used as the melody.
    pub melody: AccordionMelodySource,
    /// The accompaniment pattern used.
    pub pattern: String,
    /// How far the whole piece was moved to fit the instrument; 0 when it was not.
    pub transposed_semitones: i8,
    /// Whether chords were played over their roots because a bass button was missing.
    pub inversions_dropped: bool,
}

/// The first staff with lyrics, which a song's melody has; otherwise the first staff that
/// plays in at least half as many bars as the busiest one. Percussion is passed over.
fn melody_of(score: &Score) -> AccordionMelodySource {
    let staves: Vec<_> = score
        .parts
        .iter()
        .enumerate()
        .flat_map(|(p, part)| {
            part.staves
                .iter()
                .enumerate()
                .filter(move |(_, s)| part.midi_channel != 9 && s.clef != Clef::Percussion)
                .map(move |(s, staff)| {
                    let notes = || staff.measures.iter().flat_map(|m| &m.voices[0]);
                    let bars = staff
                        .measures
                        .iter()
                        .filter(|m| m.voices[0].iter().any(|n| !n.is_rest))
                        .count();
                    let sung = notes().any(|n| n.lyric.is_some());
                    (AccordionMelodySource { part: p, staff: s }, bars, sung)
                })
        })
        .collect();
    let busiest = staves.iter().map(|&(_, bars, _)| bars).max().unwrap_or(0);
    staves
        .iter()
        .find(|&&(_, _, sung)| sung)
        .or_else(|| staves.iter().find(|&&(_, bars, _)| bars * 2 >= busiest))
        .map(|&(source, ..)| source)
        .unwrap_or_default()
}

/// Arrange any score as an accordion solo. The source score is not changed.
///
/// When the instrument lacks a button, the chords lose their inversions, then the
/// accompaniment becomes a plain bass pulse, and then, unless `transpose_to_fit` is off,
/// the piece moves to the nearest key that can be played.
pub fn arrange_accordion_solo(
    score: &Score,
    options: &AccordionSoloOptions,
) -> AccordionSoloResult {
    let melody = options.melody.unwrap_or_else(|| melody_of(score));
    let single_line = score.parts.len() == 1
        && score.parts[0].staves.len() == 1
        && score.parts[0].staves[0]
            .measures
            .iter()
            .all(|m| m.voices.iter().skip(1).all(Vec::is_empty));
    // The waltz patterns play only 3/4, so a piece that changes meter keeps the plain ones.
    let waltz = std::iter::once(&score.settings.time_signature)
        .chain(
            score.parts[..1.min(score.parts.len())]
                .iter()
                .flat_map(|p| p.staves.first())
                .flat_map(|s| s.measures.iter().filter_map(|m| m.time_sig.as_ref())),
        )
        .all(|t| (t.numerator, t.denominator) == (3, 4));
    let level = options.level;
    let pattern = options.pattern.clone().unwrap_or_else(|| {
        match level {
            AccordionSoloLevel::Full if !single_line => "bass-line",
            _ if waltz => "waltz-bass",
            AccordionSoloLevel::Easy => "bass-pulse",
            _ => "alternating-bass",
        }
        .into()
    });
    let edition_options = |pattern: &str| AccordionEditionOptions {
        pattern: pattern.into(),
        selection: AccordionPresetSelection {
            chords: vec![],
            alternative_chords: None,
            inversion: None,
            bass_mode: AccordionBassMode::StandardBass,
        },
        bass_buttons: options.bass_buttons,
        allow_chord_omissions: true,
        allow_chord_additions: false,
        fingering: Default::default(),
        register: options.register,
        bellows: Default::default(),
        right_hand_chords: false,
        right_hand_fingering: options.fingering,
        right_hand_keyboard: options.right_hand_keyboard,
        // A single line needs no reduction.
        melody: (!single_line || options.melody.is_some()).then_some(melody),
        right_hand_range: options.right_hand_range,
        right_hand_harmony: Some(match level {
            AccordionSoloLevel::Easy => 0,
            AccordionSoloLevel::Standard => 1,
            AccordionSoloLevel::Full => 2,
        }),
    };
    let no_moving_voice = level != AccordionSoloLevel::Full;
    let tweaks = |no_inversions, substitute| Tweaks {
        no_moving_voice,
        no_inversions,
        substitute,
    };
    // Another pattern or key, of which only a success is of use.
    let attempt = |prepared: &Prepared, pattern: &str, no_inversions, substitute| {
        arrange_prepared(
            prepared,
            &edition_options(pattern),
            false,
            tweaks(no_inversions, substitute),
            true,
        )
    };
    let done = |mut edition: AccordionEditionResult,
                pattern: &str,
                transposed_semitones,
                inversions_dropped| {
        if let Some(score) = &mut edition.score {
            tidy(score, options.fingering);
        }
        AccordionSoloResult {
            edition,
            level,
            melody,
            pattern: pattern.into(),
            transposed_semitones,
            inversions_dropped,
        }
    };

    let first_options = edition_options(&pattern);
    // The right hand and the chords stay the same whatever the pattern.
    let written = match stradella_profile(options.bass_buttons) {
        Ok(_) => prepare(score, &first_options, no_moving_voice),
        // `arrange` reports the unknown size.
        Err(_) => Err(Box::new(arrange(
            score,
            &first_options,
            false,
            tweaks(false, false),
        ))),
    };
    let written = match written {
        Ok(written) => written,
        Err(failure) => return done(*failure, &pattern, 0, false),
    };
    let first = arrange_prepared(&written, &first_options, false, tweaks(false, false), false);
    if first.score.is_some() || !lacks_a_button(&first) {
        return done(first, &pattern, 0, false);
    }
    let plain = if waltz { "waltz-bass" } else { "bass-pulse" };
    let mut fallbacks = vec![(pattern.as_str(), true)];
    if pattern != plain {
        fallbacks.push((plain, true));
    }
    let shifts: &[i8] = if options.transpose_to_fit {
        &[0, 1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6]
    } else {
        &[0]
    };
    for &shift in shifts {
        let shifted;
        let moved;
        let source = if shift == 0 {
            &written
        } else {
            let Ok(transposed) = transpose_checked(score, shift) else {
                continue;
            };
            shifted = transposed;
            let Ok(prepared) = prepare(&shifted, &first_options, no_moving_voice) else {
                continue;
            };
            moved = prepared;
            &moved
        };
        // In the written key the accompaniment as asked has already failed.
        let as_asked = (shift != 0).then_some((pattern.as_str(), false));
        for (pattern, no_inversions) in as_asked.into_iter().chain(fallbacks.iter().copied()) {
            let edition = attempt(source, pattern, no_inversions, false);
            if edition.score.is_some() {
                return done(edition, pattern, shift, no_inversions);
            }
        }
    }
    // No key has every button: keep the written one and play near chords instead.
    for &(pattern, _) in &fallbacks {
        let edition = attempt(&written, pattern, true, true);
        if edition.score.is_some() {
            return done(edition, pattern, 0, true);
        }
    }
    done(first, &pattern, 0, false)
}

/// What makes a solo easy to read: notes beamed by beat, no words to collide with the chord
/// names, and finger numbers only when asked for.
fn tidy(score: &mut Score, fingering: bool) {
    for note in score
        .parts
        .iter_mut()
        .flat_map(|part| &mut part.staves)
        .flat_map(|staff| &mut staff.measures)
        .flat_map(|measure| measure.voices.iter_mut().flatten())
    {
        // Groups cut apart by the reduction are beamed afresh.
        note.beam = BeamState::None;
        note.secondary_beams.clear();
        note.lyric = None;
        note.additional_lyrics.clear();
        if !fingering {
            note.fingering = None;
            note.fingerings.clear();
            note.pitch_fingerings.clear();
        }
    }
    score.apply_auto_beams();
}

fn lacks_a_button(result: &AccordionEditionResult) -> bool {
    result.diagnostics.iter().any(|d| {
        matches!(
            d.code.as_str(),
            "no-standard-bass-candidate" | "missing-alternate-bass-button"
        )
    })
}

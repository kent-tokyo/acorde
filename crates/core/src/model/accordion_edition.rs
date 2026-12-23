//! A standard-bass accordion edition of a melody in one call: accompaniment on a built-in
//! Stradella layout, then button notation, left-hand fingering, register and bellows marks.
use serde::{Deserialize, Serialize};

use super::{
    accordion_bellows::{
        BellowsProposal, BellowsProposalOptions, apply_bellows_proposal, propose_bellows_marks,
    },
    accordion_register::{AccordionRegisterName, accordion_register},
    accordion_stradella::{
        StradellaFingeringSystem, annotate_stradella_notation, apply_stradella_fingering,
        propose_stradella_fingering, stradella_profile,
    },
    arrange::GuidedArrangeDiagnostic,
    arrange_presets::AccordionPresetSelection,
    score::Score,
    standard_bass_patterns::{
        ProfiledAccompanimentAction, ProfiledAccompanimentAttack, ProfiledAccompanimentOptions,
        arrange_profiled_accompaniment,
    },
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccordionEditionOptions {
    /// A pattern id from `profiled_accompaniment_capabilities`, such as `alternating-bass`.
    pub pattern: String,
    /// Positioned chords; `bass_mode` must be `standard-bass`.
    pub selection: AccordionPresetSelection,
    /// Bass button count of the instrument (see `STRADELLA_SIZES`).
    pub bass_buttons: u16,
    /// Allow chord buttons to leave out chord tones, such as the fifth of a seventh chord.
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
    pub diagnostics: Vec<GuidedArrangeDiagnostic>,
    pub requires_performer_review: bool,
}

fn failed(diagnostics: Vec<GuidedArrangeDiagnostic>) -> AccordionEditionResult {
    AccordionEditionResult {
        score: None,
        actions: vec![],
        attacks: vec![],
        fingering: vec![],
        bellows: None,
        diagnostics,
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

/// Arrange a monophonic melody with explicit chords into a marked standard-bass edition.
/// The source score is not changed.
pub fn arrange_accordion_edition(
    score: &Score,
    options: &AccordionEditionOptions,
) -> AccordionEditionResult {
    let instrument = match stradella_profile(options.bass_buttons) {
        Ok(instrument) => instrument,
        Err(error) => return issue("unknown-instrument-size", error),
    };
    let accompaniment = arrange_profiled_accompaniment(
        score,
        &ProfiledAccompanimentOptions {
            pattern: options.pattern.clone(),
            selection: options.selection.clone(),
            profile: instrument.profile.clone(),
            allow_chord_omissions: options.allow_chord_omissions,
            allow_chord_additions: options.allow_chord_additions,
            transition_policy: None,
        },
    );
    let Some(mut output) = accompaniment.score else {
        return failed(accompaniment.diagnostics);
    };
    let actions = accompaniment.actions;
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
        diagnostics: vec![],
        requires_performer_review: true,
    }
}

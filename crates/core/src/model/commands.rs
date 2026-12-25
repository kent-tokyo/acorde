use super::change_hint::{ChangeHint, ChangeScope};
use super::duration::Duration;
use super::fragment::{
    MIN_SUPPORTED_SCORE_FRAGMENT_CONTRACT_VERSION, SCORE_FRAGMENT_CONTRACT_VERSION, ScoreFragment,
    ScoreFragmentSelection, extract_score_fragment,
};
use super::notation::{
    Articulation, Barline, ChordSymbol, Clef, CrossStaff, Dynamic, FiguredBassFigure,
    GuitarTechnique, HairpinKind, KeySignature, Lyric, NoteHead, OttavaKind, StyledText,
    TablatureConfig, TimeSignature, TupletInfo, VerseLyric,
};
use super::pitch::Pitch;
use super::score::{
    AccordionRegistration, BellowsMark, HarpPedalDiagram, InstrumentDefinition, InstrumentRange,
    Measure, MidMeasureClef, NotationSpanner, NotationSpannerKind, Note, NoteAddr,
    ObjectStyleOverride, Part, PartGroup, PercussionInstrument, RegionalTranspositionTarget,
    RespellPolicy, Score, ScoreTemplate, ScoreView, Staff, StaffKind, StaffPresentation,
    TimedDynamicDirection, ViewStyleOverride, respell_score, respell_score_to_key,
    respell_staff_region, transpose_staff_region_checked,
};
use super::validate::validate;
use crate::Error;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

mod range_commands;
mod realize;
#[cfg(all(test, feature = "unstable-arrangement"))]
pub(in crate::model) use realize::split_beats;
mod spanner_remap;
mod structural_commands;
mod unroll;

use self::range_commands::{apply_paste_range, apply_paste_voice};
use self::spanner_remap::{
    clear_legacy_spanner_endpoints, note_at, prune_orphaned_spanners, remap_spanners,
};
use self::structural_commands::{apply_join_measures, apply_split_measure};

mod types;
pub use types::*;
mod stack;
pub use stack::*;
mod apply;
pub use apply::*;
mod edit_measure;
use edit_measure::*;
mod settings;
use settings::*;
mod voices;
use voices::*;
mod paste;
use paste::*;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod command_catalog_tests;

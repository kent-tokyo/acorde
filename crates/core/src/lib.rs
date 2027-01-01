//! Platform-agnostic music score data model and command engine (undo/redo), with zero I/O
//! and zero rendering. Pairs with [`acorde-io`](https://docs.rs/acorde-io) for MusicXML/MIDI/ABC
//! parsing and [`acorde-layout`](https://docs.rs/acorde-layout) for logical score layout.

#[doc(hidden)]
pub mod canonical_json;
pub mod model;

#[cfg(feature = "unstable-arrangement")]
pub use model::accordion_bellows::{
    BellowsPlacement, BellowsProposal, BellowsProposalOptions, apply_bellows_proposal,
    propose_bellows_marks,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::accordion_dynamics::{
    AccordionDynamicSchedule, AccordionDynamicSection, DynamicSectionedAccordionResult,
    arrange_sections_with_dynamics,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::accordion_edition::{
    AccordionChordSource, AccordionChordSubstitution, AccordionEditionOptions,
    AccordionEditionResult, AccordionKeyRange, AccordionMelodyHandoff, AccordionMelodySource,
    AccordionOctaveMove, AccordionRightHandKeyboard, AccordionVoicingNote,
    arrange_accordion_edition,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::accordion_register::{
    AccordionRegisterName, accordion_register, accordion_register_name, apply_accordion_registers,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::accordion_response::{
    AccordionResponseFill, AccordionResponseOptions, ResponseFilledAccordionResult,
    arrange_with_response_fills, arrange_with_response_fills_readable_standard_bass,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::accordion_sections::{
    AccordionAccompanimentSection, AccordionMelodicSchedule, AccordionMelodicSection,
    MelodicSectionedAccordionResult, SectionedAccordionOptions, SectionedAccordionResult,
    arrange_sections_with_melodic_voices, arrange_with_sections,
    arrange_with_sections_readable_standard_bass,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::accordion_solo::{
    AccordionSoloLevel, AccordionSoloOptions, AccordionSoloResult, arrange_accordion_solo,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::accordion_stradella::{
    STRADELLA_SIZES, StradellaFingeringSystem, annotate_stradella_notation,
    apply_stradella_fingering, build_stradella_profile, propose_stradella_fingering,
    stradella_column_name, stradella_profile,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::accordion_voicing::{
    AccordionVoicing, AccordionVoicingOptions, VoiceLedAccordionResult,
    VoiceLedSectionedAccordionResult, arrange_sections_with_voice_leading,
    arrange_with_voice_leading,
};

#[cfg(feature = "unstable-arrangement")]
pub use model::arrange::{
    AccordionAnalysis, AccordionBassMode, AccordionDroneOptions, AccordionDroneResult,
    AccordionInversion, AccordionLossPolicy, AccordionMelodicVoice, AccordionPattern,
    AccordionReductionDiagnostic, AccordionReductionOptions, AccordionReductionResult,
    AccordionSourceMapping, AccordionSwingPolicy, ArrangeResult, GuidedAccordionOptions,
    GuidedAccordionResult, GuidedArrangeDiagnostic, LayeredAccordionOptions,
    LayeredAccordionResult, PartCandidate, PositionedAccordionChord, analyze_for_accordion,
    arrange_for_accordion, arrange_for_accordion_with_options, arrange_with_drone,
    arrange_with_explicit_chords, arrange_with_layers,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::arrange_presets::{
    AccordionLayerConfig, AccordionLayerResult, AccordionLayerShuffleOptions,
    AccordionPresetCapabilities, AccordionPresetConfig, AccordionPresetDescription,
    AccordionPresetResult, AccordionPresetSelection, AccordionPreviousConfig,
    AccordionShuffleOptions, accordion_preset_capabilities, arrange_accordion_layers,
    arrange_accordion_preset, arrange_from_resolved_layers, arrange_from_resolved_preset,
    shuffle_accordion_layers, shuffle_accordion_preset,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::arrangement_assessment::{
    ARRANGEMENT_ASSESSMENT_CONTRACT_VERSION, ARRANGEMENT_ASSESSMENT_MAX_EVENTS,
    ARRANGEMENT_ASSESSMENT_MAX_FINDINGS, ARRANGEMENT_ASSESSMENT_MAX_LEAP_LIMIT,
    ARRANGEMENT_ASSESSMENT_TICKS_PER_BEAT, ArrangementAssessment, ArrangementAssessmentError,
    ArrangementAssessmentRequest, ArrangementFinding, ArrangementFindingKind, ArrangementPartRange,
    assess_arrangement,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::arrangement_plan::{
    ACCORDION_PLAN_CONTRACT_VERSION, ACCORDION_PLAN_ENGINE_VERSION, ACCORDION_PLAN_MAX_CHORDS,
    ACCORDION_PLAN_MAX_MEASURES, ACCORDION_PLAN_MAX_SECTIONS, ACCORDION_PLAN_MAX_SOURCE_NOTES,
    AccordionPlanConfig, AccordionPlanDiagnostic, AccordionPlanGeneratedNote, AccordionPlanOptions,
    AccordionPlanOrigin, AccordionPlanResult, AccordionPlanSection, arrange_accordion_plan,
    arrange_from_resolved_plan,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::arrangement_plan_shuffle::{
    ACCORDION_PLAN_SHUFFLE_CONTRACT_VERSION, ACCORDION_PLAN_SHUFFLE_MAX_ATTEMPTS,
    ACCORDION_PLAN_SHUFFLE_MAX_CHOICES, ACCORDION_PLAN_SHUFFLE_MAX_POOL,
    ACCORDION_PLAN_SHUFFLE_MAX_SECTIONS, AccordionPlanSectionChoices, AccordionPlanShuffleRequest,
    AccordionPlanShuffleResult, shuffle_accordion_plan,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::arrangement_proposals::{
    ARRANGEMENT_PROPOSAL_CONTRACT_VERSION, ArrangementProposalCandidate,
    ArrangementProposalDiagnostic, ArrangementProposalFeatures, ArrangementProposalReplayResult,
    ArrangementProposalRequest, ArrangementProposalResult, ArrangementRegionRequest,
    ArrangementRegionResult, ResolvedArrangementProposal, regenerate_arrangement_region,
    replay_arrangement_proposal, suggest_arrangement_proposals,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::arrangement_suggestions::{
    ARRANGEMENT_SUGGESTIONS_CONTRACT_VERSION, ArrangementAssessmentLimits,
    ArrangementAssessmentOptions, ArrangementCandidate, ArrangementEngineRequest,
    ArrangementRequest, ArrangementSuggestionError, ArrangementSuggestions, ResolvedArrangement,
    SetAsideArrangement, replay_arrangement, suggest_arrangements,
};
pub use model::authored_chords::{
    AuthoredChordAnnotation, AuthoredChordDiagnostic, AuthoredChordOptions, AuthoredChordResult,
    annotate_from_authored_chords,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::bass_line::{
    BassLineDiagnostic, BassLineMotionReport, BassLineOptions, BassLinePattern, BassLineResult,
    BassRhythmSection, BassRhythmSlot, BassRhythmTone, arrange_bass_line,
};
pub use model::change_hint::{ChangeHint, ChangeScope};
#[cfg(feature = "unstable-arrangement")]
pub use model::chord_plan::{
    BeatFraction, CHORD_PLAN_CONTRACT_VERSION, ChordPlan, ChordPlanCoverage, ChordPlanDiagnostic,
    ChordPlanEntry, ChordPlanExtractionMode, ChordPlanExtractionOptions, ChordPlanExtractionResult,
    ChordPlanOrigin, ChordPlanPosition, ChordPlanPresetResult, ChordPlanSource,
    chord_plan_to_preset_selection, extract_chord_plan,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::chord_proposals::{
    CHORD_PROPOSAL_CONTRACT_VERSION, CHORD_PROPOSAL_MAX_MEASURES, ChordCadenceKind,
    ChordCadenceTarget, ChordChangedSpan, ChordColorKind, ChordColorTarget, ChordKeyRegion,
    ChordPresetAssessment, ChordPresetAssessmentResult, ChordProposalArrangementResult,
    ChordProposalCandidate, ChordProposalDiagnostic, ChordProposalRequest, ChordProposalResult,
    ResolvedChordProposal, SourceRangeViolation, arrange_from_chord_proposal, assess_chord_presets,
    suggest_chord_plans, suggest_chord_plans_at_positions, suggest_chord_plans_with_locks,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::chordal_pad::{
    ChordalPadDiagnostic, ChordalPadMeterGroupSection, ChordalPadMotionReport, ChordalPadOptions,
    ChordalPadPattern, ChordalPadPatternSection, ChordalPadResolvedVoicing, ChordalPadResult,
    ChordalPadVoicing, arrange_chordal_pad,
};
pub use model::commands::{
    AddHairpinCmd, AddMeasureCmd, AddNoteCmd, AddPartCmd, AddPedalCmd, AddPitchCmd, AddSpannerCmd,
    AddStaffCmd, BatchCmd, Command, CommandStack, CycleEnharmonicSpellingCmd, DeleteMeasureCmd,
    DeleteNoteCmd, DeletePartCmd, DeleteStaffCmd, DurationScale, ExchangeVoicesCmd,
    ExplodeChordPitchesCmd, ExplodeVoicesCmd, ImplodeStavesCmd, JoinMeasuresCmd,
    MoveOrCopyVoiceRangeCmd, NewScoreCmd, PasteRangeCmd, PasteScoreFragmentCmd, PasteVoiceCmd,
    RealizeChordSymbolsCmd, RemoveScoreViewCmd, RemoveSpannerCmd, RemoveTrailingEmptyMeasuresCmd,
    ReorderPartsCmd, ResequenceRehearsalMarksCmd, RespellScoreCmd, RespellScoreToKeyCmd,
    RespellStaffRegionCmd, ScaleVoiceRangeCmd, ScoreFragmentPastePolicy,
    SetAccordionRegistrationsCmd, SetArpeggioCmd, SetArpeggioNumberCmd, SetBarlineCmd,
    SetBellowsMarksCmd, SetChordSymbolCmd, SetClefCmd, SetCrossStaffCmd, SetCueCmd, SetDurationCmd,
    SetDynamicCmd, SetDynamicPlacementCmd, SetExpressionTextCmd, SetFiguredBassCmd,
    SetFingeringCmd, SetFingeringsCmd, SetGlissandoCmd, SetGraceCmd, SetGuitarBendAlterCmd,
    SetGuitarBendCurveCmd, SetGuitarTechniqueCmd, SetHarmonyRangeCmd, SetHarpPedalDiagramsCmd,
    SetHiddenArticulationsCmd, SetHiddenCmd, SetInstrumentDefinitionCmd, SetInstrumentIdCmd,
    SetKeySignatureCmd, SetLyricCmd, SetMeasureInstrumentChangeCmd, SetMeasureTablatureChangeCmd,
    SetMeasureTextCmd, SetMetadataCmd, SetMidMeasureClefsCmd, SetMidiInstrumentCmd,
    SetMultiRestCmd, SetNavigationMarkCmd, SetNoteHeadCmd, SetNotePlacementCmd,
    SetObjectStyleOverridesCmd, SetOttavaCmd, SetPageBreakCmd, SetPartGroupCmd, SetPartNameCmd,
    SetPercussionKitCmd, SetRehearsalMarkCmd, SetScoreStyleOverridesCmd, SetScoreTextCmd,
    SetSectionBreakCmd, SetStaffPresentationCmd, SetStemCmd, SetStringNumberCmd, SetSystemBreakCmd,
    SetSystemBreakIntervalCmd, SetTabPositionCmd, SetTablatureConfigCmd, SetTechniqueTextCmd,
    SetTempoAtMeasureCmd, SetTempoCmd, SetTimeSignatureCmd, SetTimedDynamicsCmd, SetTransposeCmd,
    SetTupletCmd, SetTupletDisplayCmd, SetUnpitchedCmd, SetVoltaCmd, SplitMeasureCmd,
    ToggleArticulationCmd, ToggleSlurCmd, ToggleTieCmd, ToggleTrillLineCmd,
    TransposeStaffRegionCmd, TupletScalePolicy, UnrollRepeatsCmd, UpdateSpannerCmd,
    UpsertScoreViewCmd, command_key, command_label,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::countermelody::{
    CountermelodyDiagnostic, CountermelodyOptions, CountermelodyResult, arrange_countermelody,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::countermelody_development::{
    COUNTERMELODY_DEVELOPMENT_CONTRACT_VERSION, CountermelodyDevelopmentError,
    CountermelodyDevelopmentKind, CountermelodyDevelopmentRequest, CountermelodyDevelopmentResult,
    GeneratedMotifOrigin, MotifRhythmCell, ResolvedCountermelodyDevelopment,
    arrange_countermelody_development, replay_countermelody_development,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::cross_plan_form_proposals::{
    CROSS_PLAN_FORM_CONTRACT_VERSION, CrossPlanFormCandidate, CrossPlanFormError,
    CrossPlanFormRequest, CrossPlanFormResult, CrossPlanRejection, ResolvedCrossPlanForm,
    replay_cross_plan_form, suggest_cross_plan_forms,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::developed_form_proposals::{
    DEVELOPED_FORM_PROPOSAL_CONTRACT_VERSION, DevelopedFormAxisDistance,
    DevelopedFormProposalCandidate, DevelopedFormProposalError, DevelopedFormProposalResult,
    DevelopedFormRejection, ResolvedDevelopedFormProposal, replay_developed_form_proposal,
    suggest_developed_form_proposals,
};
pub use model::duration::Duration;
pub use model::engine::{EngineHistory, HistoryConflict, HistoryRelation, ScoreEngine};
#[cfg(feature = "unstable-arrangement")]
pub use model::ensemble_form::{
    ENSEMBLE_FORM_CONTRACT_VERSION, ENSEMBLE_FORM_ENGINE_VERSION, EnsembleFormDiagnostic,
    EnsembleFormMeasure, EnsembleFormRequest, EnsembleFormResult, EnsembleFormSection, FormBass,
    FormHarmony, ResolvedEnsembleForm, arrange_ensemble_form, replay_ensemble_form,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::ensemble_form_development::{
    ENSEMBLE_FORM_DEVELOPMENT_CONTRACT_VERSION, EnsembleFormDevelopmentError,
    EnsembleFormDevelopmentRequest, EnsembleFormDevelopmentResult, ResolvedEnsembleFormDevelopment,
    arrange_ensemble_form_development, arrange_ensemble_form_development_with_phrase_joins,
    replay_ensemble_form_development,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::ensemble_form_inner_voices::{
    FORM_INNER_VOICES_CONTRACT_VERSION, FORM_INNER_VOICES_ENGINE_VERSION,
    FORM_INNER_VOICES_PERFORMANCE_CONTRACT_VERSION, FORM_INNER_VOICES_PERFORMANCE_ENGINE_VERSION,
    FormInnerVoicesError, FormInnerVoicesPerformanceError, FormInnerVoicesPerformanceResult,
    FormInnerVoicesRequest, FormInnerVoicesResult, ResolvedFormInnerVoices,
    ResolvedFormInnerVoicesPerformance, arrange_form_inner_voices,
    arrange_form_inner_voices_performance, replay_form_inner_voices,
    replay_form_inner_voices_performance,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::ensemble_form_proposals::{
    EnsembleFormProposalCandidate, EnsembleFormProposalRequest, EnsembleFormProposalResult,
    FORM_PROPOSAL_CONTRACT_VERSION, FormProposalBoundary, FormProposalError, ResolvedFormProposal,
    replay_ensemble_form_proposal, suggest_ensemble_form_proposals,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::ensemble_form_visits::{
    EnsembleFormPerformanceScoreResult, EnsembleFormVisitsRequest, EnsembleFormVisitsResult,
    FORM_VISITS_CONTRACT_VERSION, FORM_VISITS_ENGINE_VERSION, FormVisitVariation,
    ResolvedFormVisits, arrange_ensemble_form_visits, arrange_ensemble_form_visits_score,
    replay_ensemble_form_visits, replay_ensemble_form_visits_score,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::ensemble_melody::{
    EnsembleMelodyDiagnostic, EnsembleMelodyRequest, EnsembleMelodyResult, MelodyRoleSection,
    arrange_ensemble_with_melody,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::ensemble_roles::{
    EnsembleMeasureActivity, EnsembleRole, EnsembleRoleDiagnostic, EnsembleRoleOptions,
    EnsembleRolePart, EnsembleRoleResult, EnsembleRoleSection, arrange_ensemble_roles,
};
pub use model::expression::{
    MAX_EXPRESSION_CENTS, PITCH_EXPRESSION_CONTRACT_VERSION, PitchExpression, PitchExpressionPoint,
    SLIDE_MAX_SECS, VIBRATO_DEPTH_CENTS, VIBRATO_RATE_HZ, VibratoExpression,
    realize_pitch_expressions,
};
pub use model::fragment::{
    MIN_SUPPORTED_SCORE_FRAGMENT_CONTRACT_VERSION, SCORE_FRAGMENT_CONTRACT_VERSION, ScoreFragment,
    ScoreFragmentCrossStaffTarget, ScoreFragmentDiagnostic, ScoreFragmentMeasure,
    ScoreFragmentMeasureAttributes, ScoreFragmentSelection, ScoreFragmentVoice,
    extract_score_fragment,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::free_bass::{
    AccordionHandLimits, FreeBassDiagnostic, FreeBassOptions, FreeBassPitchMapping, FreeBassResult,
    split_for_free_bass,
};
pub use model::gm::{drum_name, program_name};
pub use model::harmony::{detect_chord, roman_numeral, roman_numeral_figured};
#[cfg(feature = "unstable-arrangement")]
pub use model::harmony_arrangement::{
    HARMONY_ARRANGEMENT_CONTRACT_VERSION, HarmonyArrangementError, HarmonyArrangementNote,
    HarmonyArrangementRequest, HarmonyArrangementResult, HarmonyArrangementSpan,
    HarmonyContextFeature, HarmonyStaffRef, ResolvedHarmonyArrangement, arrange_harmony_voicings,
    replay_harmony_arrangement,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::harmony_comping::{
    HarmonyAnticipation, HarmonyAnticipationJoin, HarmonyAnticipationLead, HarmonyCompingAccent,
    HarmonyCompingFailure, HarmonyCompingOptions, HarmonyCompingPattern,
};
pub use model::harmony_expansion::{
    ExpandedHarmony, ExpandedHarmonyTone, HARMONY_EXPANSION_CONTRACT_VERSION,
    HARMONY_EXPANSION_MAX_DEGREES, HarmonyExpansionError, HarmonyPitchClass, HarmonyToneOrigin,
    HarmonyToneRole, expand_harmony,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::harmony_groove_proposals::{
    HARMONY_GROOVE_CONTRACT_VERSION, HarmonyGrooveAnticipation, HarmonyGrooveCandidate,
    HarmonyGrooveDifference, HarmonyGrooveError, HarmonyGrooveProfile, HarmonyGrooveQuality,
    HarmonyGrooveRejection, HarmonyGrooveRejectionReason, HarmonyGrooveRequest,
    HarmonyGrooveResult, HarmonyTension, HarmonyTensionAddition, HarmonyTensionAllowance,
    ResolvedHarmonyGrooveArrangement, replay_harmony_groove_arrangement,
    suggest_harmony_groove_arrangements,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::harmony_groove_standard_bass::{
    HarmonyGrooveButtonDiagnostic, HarmonyGrooveButtonFailure, HarmonyGrooveButtonState,
    HarmonyGrooveStandardBassError, HarmonyGrooveStandardBassReport,
    screen_harmony_groove_standard_bass, screen_standard_bass_staves,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::harmony_voicing::{
    HARMONY_VOICING_CONTRACT_VERSION, HarmonyRootPolicy, HarmonyVoiceMotion, HarmonyVoicingEdge,
    HarmonyVoicingError, HarmonyVoicingNode, HarmonyVoicingRequest, HarmonyVoicingResult,
    HarmonyVoicingTransition, ResolvedHarmonyVoicing, RootVoicingDecision, VoicedHarmonyTone,
    plan_harmony_voicings,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::inner_voices::{
    INNER_VOICES_CONTRACT_VERSION, InnerVoiceLine, InnerVoicePattern, InnerVoicesError,
    InnerVoicesRequest, InnerVoicesResult, ResolvedInnerVoices, arrange_inner_voices,
    replay_inner_voices,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::inner_voices_performance::{
    INNER_VOICES_PERFORMANCE_CONTRACT_VERSION, INNER_VOICES_PERFORMANCE_ENGINE_VERSION,
    InnerVoiceRepeatJoin, InnerVoicesPerformanceError, InnerVoicesPerformanceResult,
    ResolvedInnerVoicesPerformance, arrange_inner_voices_performance,
    replay_inner_voices_performance,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::instrument_plan::{
    INSTRUMENT_PLAN_CONTRACT_VERSION, INSTRUMENT_PLAN_ENGINE_VERSION, InstrumentPartAssignment,
    InstrumentPartReport, InstrumentPlanError, InstrumentPlanRequest, InstrumentPlanResult,
    PartTechnique, ResolvedInstrumentPlan, plan_instruments, replay_instrument_plan,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::integrated_arrangement_proposals::{
    INTEGRATED_ARRANGEMENT_CONTRACT_VERSION, IntegratedArrangementAxisDistance,
    IntegratedArrangementCandidate, IntegratedArrangementError, IntegratedArrangementRejection,
    IntegratedArrangementRequest, IntegratedArrangementResult, ResolvedIntegratedArrangement,
    replay_integrated_arrangement, suggest_integrated_arrangements,
};
pub use model::interval::{Interval, IntervalQuality};
#[cfg(feature = "unstable-arrangement")]
pub use model::melodic_insert::{
    MelodicInsertion, MelodicInsertionCandidate, MelodicInsertionContext,
    MelodicInsertionContextResult, MelodicInsertionDiagnostic, MelodicInsertionKind,
    MelodicInsertionOptions, MelodicInsertionOutcome, MelodicInsertionResult,
    MelodicInsertionSelection, MelodicInsertionSource, MelodicLocalKey, MelodicSourceMapping,
    insert_melodic_notes, insert_melodic_notes_with_context,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::melody_composition::{
    MELODY_COMPOSITION_CONTRACT_VERSION, MELODY_COMPOSITION_MAX_CHORDS,
    MELODY_COMPOSITION_MAX_MEASURES, MelodyChord, MelodyCompositionError, MelodyCompositionReport,
    MelodyCompositionRequest, MelodyCompositionResult, MelodyForm, MelodyMotif, MelodySection,
    PhraseEnding, PhraseEndingTarget, compose_melody,
};
pub use model::musical_diff::{
    MusicalChange, MusicalChangeKind, MusicalComparisonDiagnostic, MusicalComparisonOptions,
    MusicalComparisonResult, NoteCorrespondence, StructurePolicy, VoiceAddr, VoiceCorrespondence,
    compare_musical_positions,
};
pub use model::notation::{
    AccidentalDisplay, Articulation, Barline, BeamState, ChordBarre, ChordDefinition,
    ChordDefinitionMember, ChordDegree, ChordSymbol, Clef, CrossStaff, Dynamic, FiguredBassFigure,
    FiguredBassGroup, FingeringSelectionPolicy, GuitarTechnique, HairpinKind, HarmonyNumeral,
    KeySignature, Lyric, NoteHead, OttavaKind, StyledText, TabPosition, TablatureConfig, TextStyle,
    TimeDisplay, TimeSignature, TimeSymbol, TupletBoundary, TupletDisplay, TupletInfo,
    TupletNumberDisplay, VerseLyric, WrittenHarmony,
};
pub use model::omr::{
    MAX_OMR_ANNOTATIONS, MAX_OMR_EVENTS_PER_MEASURE, MAX_OMR_MEASURES, MAX_OMR_PAGES,
    OMR_PROPOSAL_CONTRACT_VERSION, OmrCommandPlan, OmrDiagnostic, OmrDiagnosticKind,
    OmrMeasureProposal, OmrMeasureTarget, OmrNoteAnnotation, OmrNoteAnnotationProposal,
    OmrNoteTarget, OmrPage, OmrProposal, OmrRegion, OmrRhythmicEvent, OmrUnresolvedItem,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::phrase_harmony::{
    ModulationApproach, PHRASE_HARMONY_TARGET_CONTRACT_VERSION, PhraseHarmonicPace,
    PhraseHarmonyRequest, PhraseHarmonyResult, PhraseHarmonySection, PhraseHarmonyTargetCandidate,
    PhraseHarmonyTargetError, PhraseHarmonyTargetRejection, PhraseHarmonyTargetRequest,
    PhraseHarmonyTargetResult, PhraseModulationTarget, ResolvedModulationChoice,
    ResolvedPhraseHarmonyTarget, SecondaryDominantTarget, TargetResolutionEvidence,
    replay_phrase_harmony_target, suggest_phrase_harmony, suggest_phrase_harmony_targets,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::phrase_melody::{
    MelodyAnticipationEdit, PHRASE_MELODY_CONTRACT_VERSION, PhraseMelodyError, PhraseMelodyRequest,
    PhraseMelodyResult, ResolvedPhraseMelody, arrange_phrase_melody, replay_phrase_melody,
};
pub use model::pitch::{Pitch, Step};
pub use model::playback::{
    DynamicTimeline, FreeReedKind, FreeReedVoice, MAX_PLAYBACK_COMPARISON_EVENTS,
    MAX_TAB_PERFORMANCE_EVENTS, MetronomeConfig, NoteSwell, OFFLINE_RENDER_CONTRACT_VERSION,
    ORNAMENT_NOTES_PER_SEC, OfflineRenderDiagnostic, OfflineRenderDiagnosticKind,
    OfflineRenderFormat, OfflineRenderFrameEvent, OfflineRenderManifest,
    OfflineRenderMeasureAddress, OfflineRenderNavigationPolicy, OfflineRenderPitchExpression,
    OfflineRenderRequest, OfflineRenderResult, OfflineRenderScope, OfflineRenderSemanticEventKind,
    OfflineRenderSemanticFrameEvent, PLAYBACK_COMPARISON_CONTRACT_VERSION,
    PLAYBACK_ROUTING_CONTRACT_VERSION, PLAYBACK_TIMING_CORPUS_CONTRACT_VERSION, PlaybackAuxSend,
    PlaybackBusRoute, PlaybackEffectRoute, PlaybackEvent, PlaybackOptions, PlaybackPosition,
    PlaybackRealizationProfile, PlaybackRoutingConfig, PlaybackRoutingManifest, PlaybackTimingCase,
    PlaybackTimingCaseReport, PlaybackTimingCorpusReport, PlaybackTimingMismatch,
    PlaybackTimingReport, PlaybackTimingTolerance, SharedUnisonPlaybackEvent,
    TAB_PERFORMANCE_CONTRACT_VERSION, TAB_ROUND_TRIP_CONTRACT_VERSION,
    TablaturePerformanceDiagnostic, TablaturePerformanceEvent, TablaturePerformanceReport,
    TablatureRoundTripDiagnostic, TablatureRoundTripReport, build_offline_render_manifest,
    build_playback_routing_manifest, coalesce_shared_unisons, compare_playback_timing,
    compute_playback_position, evaluate_playback_timing_corpus, free_reed_voices, note_swells,
    playback_fermata_pauses, project_tablature_performance, tablature_round_trip_report,
    to_playback_events, to_playback_events_bounded, to_tone_midi_json,
};
pub use model::playback_similarity::{
    PlaybackSimilarity, PlaybackSimilarityOptions, playback_similarity,
};
pub use model::quality::{
    CategoryRetention, NotationCategory, QUALITY_REPORT_CONTRACT_VERSION, QualityError,
    QualityReport, assess_quality,
};
#[cfg(feature = "unstable-arrangement")]
pub use model::reharmonization::{
    REHARMONIZATION_CONTRACT_VERSION, REHARMONIZATION_MAX_CANDIDATES, REHARMONIZATION_MAX_ENTRIES,
    ReharmonizationAvoidNote, ReharmonizationCandidate, ReharmonizationChord, ReharmonizationError,
    ReharmonizationMelodyFit, ReharmonizationRequest, ReharmonizationResult,
    ReharmonizationTechnique, apply_reharmonizations, suggest_reharmonizations,
};
pub use model::repeat::measure_sequence;
pub use model::scale::{Scale, ScaleKind};
pub use model::score::{
    AccordionRegistration, BellowsDirection, BellowsMark, ClefDisplay, DynamicDirectionComponent,
    GuitarBendPoint, HarpPedalDiagram, HarpPedalPosition, InstrumentDefinition, InstrumentRange,
    KeyStep, Measure, MeasureLength, MetronomeEquation, MetronomeMark, MetronomeText,
    MidMeasureClef, MidMeasureKey, MidiAftertouch, MidiControlChange, MidiPitchBend,
    MidiProgramChange, NamedInstrumentChannel, NotationSpanner, NotationSpannerKind, Note,
    NoteAddr, ObjectStyleOverride, ObjectStyleTarget, Part, PartGroup, PartGroupSymbol,
    PercussionInstrument, RegionalTranspositionTarget, RepeatedClef, RespellPolicy, Score,
    ScoreChange, ScoreMetadata, ScorePatch, ScoreSettings, ScoreStats, ScoreTemplate, ScoreView,
    ScoreViewLayoutOverrides, Staff, StaffGroup, StaffKind, StaffNoteheadScheme, StaffPresentation,
    StyleImportProvenance, TablatureFretMarkStyle, TablatureRhythmDisplay, TempoChange,
    TieSourceLocation, TimedDynamicDirection, TimedPedalDirection, ViewStaffKindOverride,
    ViewStaffRef, ViewStyle, ViewStyleOverride, ViewStyleProperty, ViewTranspositionPolicy,
    VoiceChannelSwitch, VoltaBracket, apply_patch, assign_tablature_positions, auto_beam_groups,
    compute_beams, diff, measure_beats_remaining, optimize_tablature_positions, respell_score,
    respell_score_to_key, respell_staff_region, score_duration_secs, score_duration_secs_region,
    score_patch, staff_ottava_octave_shifts, suggested_stem_up, transpose, transpose_checked,
    transpose_fifths, transpose_staff_region_checked, tuplet_group_ranges, voice_duration_beats,
};
pub use model::score_distance::{
    MeasureAlignment, MeasureChange, SCORE_DISTANCE_CONTRACT_VERSION, SCORE_DISTANCE_MAX_CELLS,
    ScoreDistance, ScoreDistanceError, score_distance,
};
pub use model::structural_plan::{
    STRUCTURAL_CHANGE_PLAN_CONTRACT_VERSION, StructuralChangeDiagnostic,
    StructuralChangeDiagnosticKind, StructuralChangePlan, StructuralMeasureStructure,
    plan_structural_change,
};
pub use model::validate::{
    GuitarBendCurveValidationReason, InstrumentDefinitionValidationReason, InstrumentRangeKind,
    ObjectStyleValidationReason, PercussionInstrumentValidationReason, ScoreViewValidationReason,
    SpannerEndpoint, StaffPresentationValidationReason, TablatureValidationReason, ValidationError,
    ValidationReport, ValidationWarning, validate,
};

/// Current Score JSON schema version produced by this crate.
pub const SCORE_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("part index {0} out of range")]
    PartNotFound(usize),
    #[error("staff index {0} out of range")]
    StaffNotFound(usize),
    #[error("measure index {0} out of range")]
    MeasureNotFound(usize),
    #[error("note index {0} out of range")]
    NoteNotFound(usize),
    #[error("voice index {0} out of range")]
    VoiceOutOfRange(usize),
    #[error("{0}")]
    InvalidCommand(String),
    #[error("nothing to undo")]
    NothingToUndo,
    #[error("nothing to redo")]
    NothingToRedo,
    #[error("clipboard is empty")]
    ClipboardEmpty,
    #[error("cannot delete the last staff of a part")]
    CannotDeleteLastStaff,
    #[error("invalid patch: {0}")]
    InvalidPatch(String),
    #[error("score failed structural validation")]
    InvalidScore,
    #[error("engine history base score does not match the supplied score")]
    HistoryBaseMismatch,
    #[error("engine history is not a safe append-only extension")]
    HistoryNotAppendable,
    #[error("invalid playback comparison tolerance")]
    InvalidPlaybackComparison,
    #[error("invalid offline render request")]
    InvalidOfflineRenderRequest,
    #[error("invalid playback routing configuration")]
    InvalidPlaybackRouting,
    #[error("invalid playback timing corpus")]
    InvalidPlaybackTimingCorpus,
    #[error("playback comparison contains too many events ({0})")]
    PlaybackComparisonTooLarge(usize),
    #[error("tablature performance projection contains too many events ({0})")]
    TabPerformanceTooLarge(usize),
    #[error("tablature round-trip serialization failed: {0}")]
    TabRoundTripSerialization(String),
}

#[cfg(feature = "unstable-arrangement")]
pub use model::rhythm_section::{
    BassApproachDirection, BassGhostSound, RHYTHM_SECTION_CONTRACT_VERSION, ResolvedBassApproach,
    ResolvedRhythmBass, ResolvedRhythmSection, RhythmAttackRef, RhythmBassAttack, RhythmBassTone,
    RhythmKickAttack, RhythmSectionAttack, RhythmSectionBar, RhythmSectionDiagnostic,
    RhythmSectionError, RhythmSectionRequest, RhythmSectionResult, RhythmSectionSlot,
    arrange_rhythm_section, replay_rhythm_section,
};

#[cfg(feature = "unstable-arrangement")]
pub use model::legacy_accompaniment::{
    LEGACY_ACCOMPANIMENT_CONTRACT_VERSION, LegacyAccompanimentError, LegacyAccompanimentPattern,
    LegacyAccompanimentRegion, LegacyAccompanimentRequest, LegacyAccompanimentResult,
    ResolvedLegacyAccompaniment, arrange_legacy_accompaniment, replay_legacy_accompaniment,
};

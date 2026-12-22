use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Command {
    AddNote(AddNoteCmd),
    AddPitch(AddPitchCmd),
    SetDuration(SetDurationCmd),
    DeleteNote(DeleteNoteCmd),
    AddMeasure(AddMeasureCmd),
    DeleteMeasure(DeleteMeasureCmd),
    SetTempo(SetTempoCmd),
    NewScore(NewScoreCmd),
    AddHairpin(AddHairpinCmd),
    ToggleTie(ToggleTieCmd),
    SetDynamic(SetDynamicCmd),
    SetDynamicPlacement(SetDynamicPlacementCmd),
    SetHiddenArticulations(SetHiddenArticulationsCmd),
    ToggleArticulation(ToggleArticulationCmd),
    SetKeySignature(SetKeySignatureCmd),
    SetTimeSignature(SetTimeSignatureCmd),
    SetBarline(SetBarlineCmd),
    AddPart(AddPartCmd),
    DeletePart(DeletePartCmd),
    ReorderParts(ReorderPartsCmd),
    SetMetadata(SetMetadataCmd),
    SetRehearsalMark(SetRehearsalMarkCmd),
    SetNavigationMark(SetNavigationMarkCmd),
    SetChordSymbol(SetChordSymbolCmd),
    SetHarmonyRange(SetHarmonyRangeCmd),
    SetFiguredBass(SetFiguredBassCmd),
    SetHarpPedalDiagrams(SetHarpPedalDiagramsCmd),
    SetAccordionRegistrations(SetAccordionRegistrationsCmd),
    SetBellowsMarks(SetBellowsMarksCmd),
    SetTimedDynamics(SetTimedDynamicsCmd),
    SetGrace(SetGraceCmd),
    SetOttava(SetOttavaCmd),
    SetLyric(SetLyricCmd),
    SetMultiRest(SetMultiRestCmd),
    AddPedal(AddPedalCmd),
    SetVolta(SetVoltaCmd),
    SetClef(SetClefCmd),
    SetPartName(SetPartNameCmd),
    SetMidiInstrument(SetMidiInstrumentCmd),
    SetPercussionKit(SetPercussionKitCmd),
    SetInstrumentDefinition(SetInstrumentDefinitionCmd),
    SetMeasureInstrumentChange(SetMeasureInstrumentChangeCmd),
    SetMeasureTablatureChange(SetMeasureTablatureChangeCmd),
    SetMidMeasureClefs(SetMidMeasureClefsCmd),
    UpsertScoreView(UpsertScoreViewCmd),
    RemoveScoreView(RemoveScoreViewCmd),
    SetTranspose(SetTransposeCmd),
    TransposeStaffRegion(TransposeStaffRegionCmd),
    SetTempoAtMeasure(SetTempoAtMeasureCmd),
    SetTempoRampAtMeasure(SetTempoRampAtMeasureCmd),
    PasteVoice(PasteVoiceCmd),
    PasteRange(PasteRangeCmd),
    PasteScoreFragment(PasteScoreFragmentCmd),
    ExchangeVoices(ExchangeVoicesCmd),
    MoveOrCopyVoiceRange(MoveOrCopyVoiceRangeCmd),
    SplitMeasure(SplitMeasureCmd),
    JoinMeasures(JoinMeasuresCmd),
    ImplodeStaves(ImplodeStavesCmd),
    ExplodeVoices(ExplodeVoicesCmd),
    ExplodeChordPitches(ExplodeChordPitchesCmd),
    ScaleVoiceRange(ScaleVoiceRangeCmd),
    SetSystemBreak(SetSystemBreakCmd),
    SetPageBreak(SetPageBreakCmd),
    SetSectionBreak(SetSectionBreakCmd),
    ToggleSlur(ToggleSlurCmd),
    AddStaff(AddStaffCmd),
    DeleteStaff(DeleteStaffCmd),
    SetTuplet(SetTupletCmd),
    RespellScore(RespellScoreCmd),
    RespellScoreToKey(RespellScoreToKeyCmd),
    RespellStaffRegion(RespellStaffRegionCmd),
    CycleEnharmonicSpelling(CycleEnharmonicSpellingCmd),
    ResequenceRehearsalMarks(ResequenceRehearsalMarksCmd),
    SetSystemBreakInterval(SetSystemBreakIntervalCmd),
    RemoveTrailingEmptyMeasures(RemoveTrailingEmptyMeasuresCmd),
    UnrollRepeats(UnrollRepeatsCmd),
    RealizeChordSymbols(RealizeChordSymbolsCmd),
    SetStem(SetStemCmd),
    SetArpeggio(SetArpeggioCmd),
    SetArpeggioNumber(SetArpeggioNumberCmd),
    SetTupletDisplay(SetTupletDisplayCmd),
    SetTechniqueText(SetTechniqueTextCmd),
    SetFingering(SetFingeringCmd),
    SetFingerings(SetFingeringsCmd),
    SetStringNumber(SetStringNumberCmd),
    SetTabPosition(SetTabPositionCmd),
    SetTablatureConfig(SetTablatureConfigCmd),
    SetStaffPresentation(SetStaffPresentationCmd),
    SetNoteHead(SetNoteHeadCmd),
    SetCue(SetCueCmd),
    SetHidden(SetHiddenCmd),
    SetUnpitched(SetUnpitchedCmd),
    SetInstrumentId(SetInstrumentIdCmd),
    SetNotePlacement(SetNotePlacementCmd),
    SetGuitarTechnique(SetGuitarTechniqueCmd),
    SetGuitarBendAlter(SetGuitarBendAlterCmd),
    SetGuitarBendCurve(SetGuitarBendCurveCmd),
    SetExpressionText(SetExpressionTextCmd),
    SetMeasureText(SetMeasureTextCmd),
    SetScoreText(SetScoreTextCmd),
    SetScoreStyleOverrides(SetScoreStyleOverridesCmd),
    SetObjectStyleOverrides(SetObjectStyleOverridesCmd),
    ToggleTrillLine(ToggleTrillLineCmd),
    SetGlissando(SetGlissandoCmd),
    SetCrossStaff(SetCrossStaffCmd),
    SetPartGroup(SetPartGroupCmd),
    AddSpanner(AddSpannerCmd),
    UpdateSpanner(UpdateSpannerCmd),
    RemoveSpanner(RemoveSpannerCmd),
    Batch(BatchCmd),
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct AddNoteCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub position: usize,
    pub pitch: Option<Pitch>,
    pub duration: Duration,
    pub dot_count: u8,
    pub is_rest: bool,
    #[serde(default)]
    pub tuplet: Option<TupletInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AddPitchCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub pitch: Pitch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetDurationCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub duration: Duration,
    #[serde(default)]
    pub dot_count: u8,
}

/// Add a typed notation span to the score.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddSpannerCmd {
    pub spanner: NotationSpanner,
}

/// Replace every mutable property of an existing typed notation span.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateSpannerCmd {
    pub spanner: NotationSpanner,
}

/// Remove a typed notation span by its stable identity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoveSpannerCmd {
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DeleteNoteCmd {
    pub note_id: String,
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddMeasureCmd {
    pub after_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteMeasureCmd {
    pub measure_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetTempoCmd {
    pub bpm: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct NewScoreCmd {
    pub title: String,
    pub composer: String,
    pub tempo_bpm: u16,
    pub time_numerator: u8,
    pub time_denominator: u8,
    pub key_fifths: i8,
    pub measure_count: u32,
    /// When set, creates the score from an ensemble template instead of a blank single-part score.
    #[serde(default)]
    pub template: Option<ScoreTemplate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AddHairpinCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub start_note_idx: usize,
    pub end_note_idx: usize,
    pub kind: HairpinKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ToggleTieCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetDynamicCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub dynamic: Option<Dynamic>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetDynamicPlacementCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub above: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetHiddenArticulationsCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub hidden: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ToggleArticulationCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub articulation: Articulation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetKeySignatureCmd {
    pub fifths: i8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetTimeSignatureCmd {
    pub numerator: u8,
    pub denominator: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetBarlineCmd {
    pub measure_index: usize,
    /// "left" or "right"
    pub side: String,
    pub barline: Barline,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct AddPartCmd {
    pub name: String,
    pub short_name: String,
    /// Clef variant names for each staff, e.g. ["Treble"] or ["Treble", "Bass"]
    pub clefs: Vec<String>,
    /// MIDI channel (0–15). Default 0.
    #[serde(default)]
    pub midi_channel: u8,
    /// General MIDI program (0–127). Default 0 = Acoustic Grand Piano.
    #[serde(default)]
    pub midi_program: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeletePartCmd {
    pub part_index: usize,
}

/// Reorder every part by its current zero-based index.
///
/// `order` must be a permutation of every current part. Linked views, typed spanners, and
/// contiguous part groups are remapped so they continue to identify the same musical parts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReorderPartsCmd {
    pub order: Vec<usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetMetadataCmd {
    pub title: Option<String>,
    pub composer: Option<String>,
    pub lyricist: Option<String>,
    pub copyright: Option<String>,
    pub work_number: Option<String>,
    pub movement_title: Option<String>,
    #[serde(default)]
    pub print_title: Option<String>,
    #[serde(default)]
    pub print_subtitle: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetRehearsalMarkCmd {
    pub measure_index: usize,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetNavigationMarkCmd {
    pub measure_index: usize,
    /// Known values: "Segno", "Coda", "Fine", "DaCapo", "DaCapoAlFine",
    /// "DaCapoAlCoda", "DalSegno", "DalSegnoAlFine", "DalSegnoAlCoda", "ToCoda".
    pub mark: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct SetChordSymbolCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub chord: Option<ChordSymbol>,
}

/// Set or clear the end note of a chord-symbol continuation range.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct SetHarmonyRangeCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub end: Option<NoteAddr>,
}

/// Replace the structured figured-bass figures attached to a measure.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetFiguredBassCmd {
    pub measure_index: usize,
    pub figures: Vec<FiguredBassFigure>,
}

/// Replace the accordion register symbols on one staff-local measure.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetAccordionRegistrationsCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub registrations: Vec<AccordionRegistration>,
}

/// Replace the accordion bellows marks on one staff-local measure.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetBellowsMarksCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub marks: Vec<BellowsMark>,
}

/// Replace the MusicXML-compatible harp pedal diagrams on one staff-local measure.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetHarpPedalDiagramsCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub diagrams: Vec<HarpPedalDiagram>,
}

/// Replace score-time dynamic directions on one staff-local measure.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetTimedDynamicsCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub dynamics: Vec<TimedDynamicDirection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct SetGraceCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub is_grace: bool,
    /// true = acciaccatura (slash), false = appoggiatura (no slash).
    pub slash: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetOttavaCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub ottava_start: Option<OttavaKind>,
    pub ottava_end: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetLyricCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub lyric: Option<Lyric>,
    /// Verse to set or clear; `None` or 1 addresses verse 1 (`Note.lyric`).
    #[serde(default)]
    pub verse: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetMultiRestCmd {
    pub measure_index: usize,
    pub count: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetVoltaCmd {
    pub measure_index: usize,
    pub volta: Option<super::super::score::VoltaBracket>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetClefCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub clef: Clef,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetPartNameCmd {
    pub part_index: usize,
    pub name: String,
    pub short_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetMidiInstrumentCmd {
    pub part_index: usize,
    /// MIDI channel (0–15).
    pub midi_channel: u8,
    /// General MIDI program number (0–127).
    pub midi_program: u8,
}

/// Replace a part's editable percussion-kit map.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetPercussionKitCmd {
    pub part_index: usize,
    pub instruments: Vec<PercussionInstrument>,
}

/// Set or clear a part's stable instrument semantics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetInstrumentDefinitionCmd {
    pub part_index: usize,
    pub definition: Option<InstrumentDefinition>,
}

/// Set or clear an instrument change beginning at a staff-local measure boundary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetMeasureInstrumentChangeCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub definition: Option<InstrumentDefinition>,
}

/// Set or clear a tuning/capo change beginning at a staff-local measure boundary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetMeasureTablatureChangeCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub config: Option<TablatureConfig>,
}

/// Replace a staff measure's clef changes inside the bar (see [`Measure::mid_clefs`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetMidMeasureClefsCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub clefs: Vec<MidMeasureClef>,
}

/// Create or replace a named linked-part view by stable ID.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertScoreViewCmd {
    pub view: ScoreView,
}

/// Remove a named linked-part view by stable ID.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoveScoreViewCmd {
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetTransposeCmd {
    pub part_index: usize,
    pub staff_index: usize,
    /// Semitones to transpose (negative = down). E.g. -2 for Bb clarinet.
    pub semitones: i8,
}

/// Transpose one contiguous staff range through the validated written/concert boundary.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TransposeStaffRegionCmd {
    pub part_index: usize,
    pub staff_index: usize,
    /// Inclusive physical measure index.
    pub start_measure: usize,
    /// Exclusive physical measure index.
    pub end_measure: usize,
    pub semitones: i8,
    pub target: RegionalTranspositionTarget,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetTempoAtMeasureCmd {
    pub measure_index: usize,
    /// New BPM at this measure. `None` clears any measure-level override.
    pub bpm: Option<u16>,
}

/// Set or clear the target BPM reached at the end of one physical measure.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetTempoRampAtMeasureCmd {
    pub measure_index: usize,
    pub target_bpm: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PasteVoiceCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice_index: usize,
    /// Snapshot of the clipboard at paste time — embedded in the command for undo/redo.
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetSystemBreakCmd {
    pub measure_index: usize,
    pub value: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetPageBreakCmd {
    pub measure_index: usize,
    pub value: bool,
}

/// Set or clear a semantic section boundary at a physical measure.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetSectionBreakCmd {
    pub measure_index: usize,
    pub value: bool,
}

/// A group of commands applied and undone as a single unit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchCmd {
    pub commands: Vec<Command>,
    /// Optional i18n key / display label override shown in the undo menu.
    /// E.g. `"ApplyAI"`, `"PasteSelection"`. `None` falls back to `"Batch"`.
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AddPedalCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub start_note_idx: usize,
    pub end_note_idx: usize,
}

/// Replace a contiguous range of voice measures with stored notes (undo-able).
///
/// `measures` contains one `Vec<Note>` per measure to paste, starting at `target_measure`.
/// The target voice of each measure is replaced entirely.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PasteRangeCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub voice_index: usize,
    pub target_measure: usize,
    /// One note list per measure, in order.
    pub measures: Vec<Vec<Note>>,
}

/// Paste a versioned, multi-lane score fragment at a canonical destination.
///
/// The destination is the origin for every relative fragment address. The
/// policy determines whether mapped voice measures are replaced, or only
/// pasted into empty/rest-only lanes. CommandStack retains a full undo snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasteScoreFragmentCmd {
    pub fragment: ScoreFragment,
    pub target: NoteAddr,
    #[serde(default)]
    pub policy: ScoreFragmentPastePolicy,
}

/// Collision policy for a score-fragment paste.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ScoreFragmentPastePolicy {
    /// Replace every mapped destination lane, matching the v1/v2 behavior.
    #[default]
    Replace,
    /// Preserve any sounding destination lane; paste only into empty or
    /// rest-only lanes, otherwise reject the complete command atomically.
    Merge,
}

/// Exchange two editable voices across an inclusive measure range.
///
/// Both note vectors and their imported MusicXML source voice numbers move
/// together, preserving sparse-voice cursor semantics for later serialization.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ExchangeVoicesCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub start_measure: usize,
    pub end_measure: usize,
    pub first_voice: usize,
    pub second_voice: usize,
}

/// Copy or move an inclusive, whole-measure single-voice range.
///
/// The operation reuses the versioned ScoreFragment mapping contract. `move_source`
/// clears the source lane only after the destination has been validated and populated.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoveOrCopyVoiceRangeCmd {
    pub source_start: NoteAddr,
    pub source_end: NoteAddr,
    pub target: NoteAddr,
    #[serde(default)]
    pub move_source: bool,
}

/// Split one physical measure across every part and staff at an exact beat boundary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SplitMeasureCmd {
    pub measure_index: usize,
    pub split_at_beats: f64,
}

/// Join one physical measure with its following measure across every part and staff.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JoinMeasuresCmd {
    pub measure_index: usize,
}

/// Move the primary voice from compatible staves into voices of one staff.
///
/// `source_staves` is ordered: its position becomes the destination voice index.
/// It must contain `target_staff` exactly once and contain two to four staves.
/// Every source secondary voice must be empty; this makes the operation lossless
/// and gives a deterministic conflict policy.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct ImplodeStavesCmd {
    pub part_index: usize,
    pub source_staves: Vec<usize>,
    pub target_staff: usize,
    pub start_measure: usize,
    pub end_measure: usize,
}

/// Move voices from one staff into the primary voices of compatible staves.
///
/// `target_staves[voice]` receives the corresponding source voice. The first
/// target must equal `source_staff`, so the command does not discard voice zero.
/// Non-source targets must contain only rests in their primary voice and no
/// secondary voices; otherwise the command fails before changing the score.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ExplodeVoicesCmd {
    pub part_index: usize,
    pub source_staff: usize,
    pub target_staves: Vec<usize>,
    pub start_measure: usize,
    pub end_measure: usize,
}

/// Distribute pitches from primary-voice chords to the primary voices of
/// compatible staves.
///
/// `target_staves[0]` must be `source_staff`. The original note identity and
/// all note-attached notation remain with that first pitch; derived pitches get
/// fresh note identities and only pitch-local tablature placement. This avoids
/// duplicating directions, lyrics, or typed span endpoints during export.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ExplodeChordPitchesCmd {
    pub part_index: usize,
    pub source_staff: usize,
    pub target_staves: Vec<usize>,
    pub start_measure: usize,
    pub end_measure: usize,
}

/// Exact power-of-two duration scaling supported by the portable score model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum DurationScale {
    Half,
    Double,
}

/// How duration scaling treats the notation ratio of existing tuplets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TupletScalePolicy {
    /// Keep each `actual-notes:normal-notes` ratio while scaling written duration.
    #[default]
    PreserveRatio,
}

/// Scale every note in one voice across an inclusive measure range.
///
/// Tuplets preserve their `actual-notes:normal-notes` ratio, so their written
/// and performed durations change by the same factor. Underfilled scaled
/// measures receive explicit trailing rests; overflow rejects the complete
/// command before any score or history mutation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ScaleVoiceRangeCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub voice: usize,
    pub start_measure: usize,
    pub end_measure: usize,
    pub scale: DurationScale,
    #[serde(default)]
    pub tuplet_policy: TupletScalePolicy,
}

impl ScaleVoiceRangeCmd {
    /// Scales one voice over `start_measure..=end_measure`, preserving tuplet ratios.
    pub fn new(
        part_index: usize,
        staff_index: usize,
        voice: usize,
        start_measure: usize,
        end_measure: usize,
        scale: DurationScale,
    ) -> Self {
        Self {
            part_index,
            staff_index,
            voice,
            start_measure,
            end_measure,
            scale,
            tuplet_policy: TupletScalePolicy::default(),
        }
    }
}

/// Toggle slur_start on `start` note and slur_end on `end` note (cross-measure aware).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToggleSlurCmd {
    pub start: NoteAddr,
    pub end: NoteAddr,
}

/// Add or replace a part group. `None` removes all groups that overlap the range.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetPartGroupCmd {
    /// `Some(group)` to add/replace; `None` removes any group whose `[first_part, last_part]` matches.
    pub group: Option<PartGroup>,
}

/// Toggle a trill line span between two notes (start note gets `trill_line_start`, end gets `trill_line_end`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToggleTrillLineCmd {
    pub start: NoteAddr,
    pub end: NoteAddr,
}

/// Add a new staff to an existing part with the given clef.
///
/// The new staff is appended with empty measures matching the current measure count.
/// Clef values: `"Treble"` | `"Bass"` | `"Alto"` | `"Tenor"` | `"Percussion"`, or any other
/// [`Clef`] variant name (`"Treble8vb"`, `"Soprano"`, …).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddStaffCmd {
    pub part_index: usize,
    pub clef: Clef,
}

/// Remove a staff from a part. Fails if it is the last remaining staff.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteStaffCmd {
    pub part_index: usize,
    pub staff_index: usize,
}

/// Set (or clear) the tuplet info on an existing note.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetTupletCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice_index: usize,
    pub note_index: usize,
    /// `None` removes the tuplet; `Some(TupletInfo)` sets it.
    pub tuplet: Option<TupletInfo>,
}

/// Set or clear the stem direction on a note (override). `None` means auto.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetStemCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice_index: usize,
    pub note_index: usize,
    /// `None` = auto, `Some(true)` = stem up, `Some(false)` = stem down.
    pub stem_up: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetArpeggioCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice_index: usize,
    pub note_index: usize,
    /// `Some(true)` = up, `Some(false)` = down, `None` = clear.
    pub direction: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetArpeggioNumberCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice_index: usize,
    pub note_index: usize,
    pub number: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetTupletDisplayCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice_index: usize,
    pub note_index: usize,
    pub display: Option<super::super::notation::TupletDisplay>,
}

/// Set (or clear) the technique-text annotation on a note ("pizz.", "arco", "con sord.", etc.).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetTechniqueTextCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    /// `None` clears the annotation.
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetGlissandoCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub start: bool,
    pub end: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct SetCrossStaffCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub placement: Option<CrossStaff>,
}

/// Set (or clear) the fingering number on a note (0 = open/thumb, 1–5 = fingers).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetFingeringCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    /// `None` clears the fingering.
    pub fingering: Option<u8>,
}

/// Set all ordered fingering candidates on a note. The first value mirrors
/// the legacy singular `fingering` field; an empty list clears both fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetFingeringsCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub fingerings: Vec<u8>,
}

/// Set (or clear) the string number on a note (1 = highest string).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetStringNumberCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    /// `None` clears the string number.
    pub string_number: Option<u8>,
}

/// Set (or clear) the tablature string/fret position on a note.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct SetTabPositionCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    /// `None` clears the explicit tablature position.
    pub position: Option<super::super::notation::TabPosition>,
}

/// Set (or clear) the tablature tuning and capo configuration on a staff.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetTablatureConfigCmd {
    pub part_index: usize,
    pub staff_index: usize,
    /// `None` clears tablature mode for the staff.
    pub config: Option<TablatureConfig>,
}

/// Replace the renderer-independent presentation settings for one staff.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetStaffPresentationCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub presentation: StaffPresentation,
}

/// Set (or clear) the guitar playing technique on a note (bend, slide, hammer-on, pull-off).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetGuitarTechniqueCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    /// `None` clears the technique.
    pub technique: Option<GuitarTechnique>,
}

/// Set (or clear) the MusicXML guitar bend amount in cents on a note.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetGuitarBendAlterCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    /// `None` clears the bend amount.
    pub alter_cents: Option<i16>,
}

/// Replace the authored bend/hold/release curve on a note.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetGuitarBendCurveCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    #[serde(default)]
    pub points: Vec<crate::GuitarBendPoint>,
}

/// Set (or clear) the expression/performance text on a measure ("dolce", "espressivo", etc.).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetExpressionTextCmd {
    pub measure_index: usize,
    /// `None` clears the expression text.
    pub text: Option<String>,
}

/// Insert, replace, or remove one measure-level styled text entry.
///
/// `text_index == texts.len()` with `Some(text)` appends an entry. An existing
/// index with `Some(text)` replaces it; an existing index with `None` removes it.
/// `None` at the end, or an index beyond the end, is rejected.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct SetMeasureTextCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub text_index: usize,
    pub text: Option<StyledText>,
}

/// Insert, replace, or remove one score-level styled text entry.
///
/// `text_index == texts.len()` with `Some(text)` appends an entry. An existing
/// index with `Some(text)` replaces it; an existing index with `None` removes it.
/// `None` at the end, or an index beyond the end, is rejected.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetScoreTextCmd {
    pub text_index: usize,
    pub text: Option<StyledText>,
}

/// Replace the ordered score-wide typed presentation defaults.
///
/// Later entries for the same property take precedence when a view is resolved.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetScoreStyleOverridesCmd {
    pub overrides: Vec<ViewStyleOverride>,
}

/// Replace every typed object-attached presentation override.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetObjectStyleOverridesCmd {
    pub overrides: Vec<ObjectStyleOverride>,
}

/// Mark or unmark a note as a cue note (cue notes have zero beats).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetCueCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub is_cue: bool,
}

/// Hide or show a note or rest; a hidden one keeps its time and sound but is not drawn.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetHiddenCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub hidden: bool,
}

/// Mark or unmark a note as unpitched while retaining its display placement pitch.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetUnpitchedCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub is_unpitched: bool,
}

/// Set or clear a source instrument identifier attached to a note.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetInstrumentIdCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub instrument_id: Option<String>,
}

/// Set or clear MusicXML-compatible note placement offsets in tenths.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct SetNotePlacementCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    #[serde(default)]
    pub offset_x: Option<f64>,
    #[serde(default)]
    pub offset_y: Option<f64>,
    #[serde(default)]
    pub relative_x: Option<f64>,
    #[serde(default)]
    pub relative_y: Option<f64>,
}

/// Set the note head shape on a note.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SetNoteHeadCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    pub note_head: NoteHead,
}

/// Respell all pitches in the score to prefer flats or sharps.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RespellScoreCmd {
    pub prefer_flat: bool,
}

/// Respell all pitches to match the score's key signature (auto-selects flat vs sharp).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RespellScoreToKeyCmd {}

/// Respell the pitched notes of one staff range, like MuseScore's "Respell pitches" applied to a
/// selection. Tie chains crossing the range boundary keep one spelling; see
/// [`respell_staff_region`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RespellStaffRegionCmd {
    pub part_index: usize,
    pub staff_index: usize,
    /// Inclusive physical measure index.
    pub start_measure: usize,
    /// Exclusive physical measure index.
    pub end_measure: usize,
    pub policy: RespellPolicy,
}

/// Move a note to its next enharmonic spelling (MuseScore's "Change enharmonic spelling", J);
/// see [`Pitch::next_enharmonic`]. Sounding pitch, microtones, and tablature positions are kept.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CycleEnharmonicSpellingCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub measure_index: usize,
    pub voice: usize,
    pub note_index: usize,
    /// Chord member to respell; `None` respells every member of the chord.
    #[serde(default)]
    pub pitch_index: Option<usize>,
}

/// Renumber rehearsal marks in score order, continuing the sequence started by the first mark
/// (MuseScore's "Resequence rehearsal marks"). Supported sequences are upper- or lower-case
/// letters (`A`…`Z`, `AA`, `AB`, …), numbers, and measure numbers (when the first mark equals its
/// measure number). Without a range the whole score is resequenced.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResequenceRehearsalMarksCmd {
    /// Inclusive physical measure index; defaults to the first measure.
    #[serde(default)]
    pub start_measure: Option<usize>,
    /// Exclusive physical measure index; defaults to the measure count.
    #[serde(default)]
    pub end_measure: Option<usize>,
}

/// Replace system (line) breaks with one after every `interval` measures, or remove them when
/// `interval` is 0 (MuseScore's "Add/remove line breaks"). Page and section breaks are kept, and
/// no break is added after the final measure of the score.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetSystemBreakIntervalCmd {
    pub interval: u32,
    /// Inclusive physical measure index; defaults to the first measure.
    #[serde(default)]
    pub start_measure: Option<usize>,
    /// Exclusive physical measure index; defaults to the measure count.
    #[serde(default)]
    pub end_measure: Option<usize>,
}

/// Delete trailing measures that contain nothing but plain rests in every part and staff
/// (MuseScore's "Remove empty trailing measures"). At least one measure is always kept. A final
/// barline on a removed measure moves to the new last measure.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RemoveTrailingEmptyMeasuresCmd {}

/// Write repeats, voltas and D.C./D.S./coda jumps out as bars in playing order (MuseScore's
/// "Unroll repeats"). Repeat barlines, voltas and navigation marks go; a jump that changes
/// key, meter or clef restates it; spanners, chord ranges, style overrides and MIDI
/// automation follow their bars to every place they are played.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UnrollRepeatsCmd {}

/// Write the chord symbols of one staff out as chords in a voice of a target staff (MuseScore's
/// "Realize chord symbols"): close position with the root in octave 4 (octave 3 on a bass,
/// tenor or alto clef staff), a slash bass below; each chord lasts until the next symbol and is
/// tied across barlines it holds over. The target voice's content is replaced.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RealizeChordSymbolsCmd {
    pub part_index: usize,
    pub staff_index: usize,
    pub target_part: usize,
    pub target_staff: usize,
    pub target_voice: usize,
}

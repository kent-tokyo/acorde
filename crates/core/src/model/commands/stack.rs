use super::*;

pub(super) struct UndoEntry {
    pub(super) command: Command,
    pub(super) snapshot: Score,
}

pub struct CommandStack {
    pub(super) history: Vec<UndoEntry>,
    pub(super) future: Vec<(Command, Score)>,
    pub(super) max_depth: usize,
}

impl CommandStack {
    pub fn new(max_depth: usize) -> Self {
        Self {
            history: Vec::new(),
            future: Vec::new(),
            max_depth,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn execute(&mut self, cmd: Command, score: &mut Score) -> Result<(), Error> {
        let snapshot = score.clone();
        let mut candidate = snapshot.clone();
        apply_command(&cmd, &mut candidate)?;
        if !validate(&candidate).is_valid() {
            return Err(Error::InvalidScore);
        }
        *score = candidate;
        self.history.push(UndoEntry {
            command: cmd,
            snapshot,
        });
        self.future.clear();
        if self.history.len() > self.max_depth {
            self.history.remove(0);
        }
        Ok(())
    }

    pub fn undo(&mut self, score: &mut Score) -> Result<ChangeHint, Error> {
        let entry = self.history.last().ok_or(Error::NothingToUndo)?;
        if !validate(&entry.snapshot).is_valid() {
            return Err(Error::InvalidScore);
        }
        let entry = self.history.pop().ok_or(Error::NothingToUndo)?;
        let hint = command_hint(&entry.command);
        let post_snapshot = score.clone();
        *score = entry.snapshot;
        self.future.push((entry.command, post_snapshot));
        if self.future.len() > self.max_depth {
            self.future.remove(0);
        }
        Ok(hint)
    }

    pub fn redo(&mut self, score: &mut Score) -> Result<ChangeHint, Error> {
        let (_, post) = self.future.last().ok_or(Error::NothingToRedo)?;
        if !validate(post).is_valid() {
            return Err(Error::InvalidScore);
        }
        let (cmd, post) = self.future.pop().ok_or(Error::NothingToRedo)?;
        let hint = command_hint(&cmd);
        let snapshot = score.clone();
        *score = post;
        self.history.push(UndoEntry {
            command: cmd,
            snapshot,
        });
        Ok(hint)
    }

    /// Return the commands applied so far, in execution order.
    /// Suitable for use with [`ScoreEngine::export_history`].
    pub fn history_commands(&self) -> Vec<Command> {
        self.history.iter().map(|e| e.command.clone()).collect()
    }

    /// Label of the command that would be undone next, for UI display (e.g. "Undo: Add Note").
    pub fn undo_label(&self) -> Option<String> {
        self.history.last().map(|e| command_label(&e.command))
    }

    /// Label of the command that would be redone next, for UI display (e.g. "Redo: Add Note").
    pub fn redo_label(&self) -> Option<String> {
        self.future.last().map(|(cmd, _)| command_label(cmd))
    }

    /// i18n key of the command that would be undone next.
    pub fn undo_key(&self) -> Option<String> {
        self.history.last().map(|e| command_key(&e.command))
    }

    /// i18n key of the command that would be redone next.
    pub fn redo_key(&self) -> Option<String> {
        self.future.last().map(|(cmd, _)| command_key(cmd))
    }

    /// Apply a batch of commands as a single undo entry (rollback-safe).
    pub fn batch_execute(&mut self, cmds: Vec<Command>, score: &mut Score) -> Result<(), Error> {
        if cmds.is_empty() {
            return Ok(());
        }
        let snapshot = score.clone();
        let mut candidate = snapshot.clone();
        for cmd in &cmds {
            apply_command(cmd, &mut candidate)?;
        }
        if !validate(&candidate).is_valid() {
            return Err(Error::InvalidScore);
        }
        *score = candidate;
        self.history.push(UndoEntry {
            command: Command::Batch(BatchCmd {
                commands: cmds,
                label: None,
            }),
            snapshot,
        });
        self.future.clear();
        if self.history.len() > self.max_depth {
            self.history.remove(0);
        }
        Ok(())
    }

    /// Apply a batch with an explicit undo-label, as a single rollback-safe entry.
    ///
    /// The `label` appears as the [`command_key`] for undo/redo UI (e.g. `"ApplyAI"`).
    pub fn batch_execute_labeled(
        &mut self,
        cmds: Vec<Command>,
        label: String,
        score: &mut Score,
    ) -> Result<(), Error> {
        if cmds.is_empty() {
            return Ok(());
        }
        let snapshot = score.clone();
        let mut candidate = snapshot.clone();
        for cmd in &cmds {
            apply_command(cmd, &mut candidate)?;
        }
        if !validate(&candidate).is_valid() {
            return Err(Error::InvalidScore);
        }
        *score = candidate;
        self.history.push(UndoEntry {
            command: Command::Batch(BatchCmd {
                commands: cmds,
                label: Some(label),
            }),
            snapshot,
        });
        self.future.clear();
        if self.history.len() > self.max_depth {
            self.history.remove(0);
        }
        Ok(())
    }
}

/// Return a [`ChangeHint`] describing the scope and dirty flags for a command,
/// without executing it.
pub fn command_hint(cmd: &Command) -> ChangeHint {
    use ChangeScope::*;
    macro_rules! hint {
        ($scope:expr, $layout:expr, $playback:expr) => {
            ChangeHint {
                scope: $scope,
                layout_dirty: $layout,
                playback_dirty: $playback,
            }
        };
    }
    macro_rules! meas {
        ($c:expr) => {
            Measures {
                part: $c.part_index,
                staff: $c.staff_index,
                start: $c.measure_index,
                end: $c.measure_index.saturating_add(1),
            }
        };
    }
    match cmd {
        // Global — full score affected
        Command::NewScore(_)
        | Command::AddPart(_)
        | Command::DeletePart(_)
        | Command::ReorderParts(_)
        | Command::AddMeasure(_)
        | Command::DeleteMeasure(_) => hint!(Global, true, true),

        Command::SetTempo(_) => hint!(Global, false, true),

        Command::SetMetadata(_) => hint!(Global, false, false),

        Command::SetKeySignature(_) => hint!(Global, true, false),

        Command::SetTimeSignature(_) => hint!(Global, true, true),

        Command::SetBarline(_)
        | Command::SetVolta(_)
        | Command::SetRehearsalMark(_)
        | Command::SetNavigationMark(_)
        | Command::SetExpressionText(_) => hint!(Global, false, false),
        Command::SetMeasureText(c) => hint!(
            Measures {
                part: c.part_index,
                staff: c.staff_index,
                start: c.measure_index,
                end: c.measure_index.saturating_add(1)
            },
            false,
            false
        ),
        Command::SetScoreText(_)
        | Command::SetScoreStyleOverrides(_)
        | Command::SetObjectStyleOverrides(_) => hint!(Global, true, false),

        Command::SetMultiRest(_) => hint!(Global, true, false),

        Command::SetTempoAtMeasure(_) => hint!(Global, false, true),
        Command::SetTempoRampAtMeasure(_) => hint!(Global, false, true),

        // Part scope
        Command::SetPartName(c) => hint!(Part(c.part_index), false, false),

        Command::SetMidiInstrument(c) => hint!(Part(c.part_index), false, true),
        Command::SetPercussionKit(c) => hint!(Part(c.part_index), true, true),

        Command::SetInstrumentDefinition(c) => hint!(Part(c.part_index), true, false),
        Command::SetMeasureInstrumentChange(c) => hint!(meas!(c), true, true),
        Command::SetMeasureTablatureChange(c) => hint!(meas!(c), true, true),
        Command::SetMidMeasureClefs(c) => hint!(meas!(c), true, false),

        Command::UpsertScoreView(_) | Command::RemoveScoreView(_) => hint!(Global, true, false),

        Command::SetTranspose(c) => hint!(Part(c.part_index), false, true),
        Command::TransposeStaffRegion(c) => hint!(
            Measures {
                part: c.part_index,
                staff: c.staff_index,
                start: c.start_measure,
                end: c.end_measure
            },
            true,
            true
        ),

        Command::SetClef(c) => hint!(Part(c.part_index), true, false),

        // Measure scope
        Command::AddNote(c) => hint!(meas!(c), false, true),
        Command::AddPitch(c) => hint!(meas!(c), false, true),
        Command::SetDuration(c) => hint!(meas!(c), false, true),
        Command::DeleteNote(c) => hint!(meas!(c), false, true),
        Command::PasteVoice(c) => hint!(meas!(c), false, true),
        Command::PasteRange(c) => hint!(
            Measures {
                part: c.part_index,
                staff: c.staff_index,
                start: c.target_measure,
                end: c.target_measure + c.measures.len()
            },
            false,
            true
        ),
        Command::PasteScoreFragment(_) => hint!(Global, true, true),
        Command::ExchangeVoices(c) => hint!(
            Measures {
                part: c.part_index,
                staff: c.staff_index,
                start: c.start_measure.min(c.end_measure),
                end: c.start_measure.max(c.end_measure).saturating_add(1),
            },
            true,
            true
        ),
        Command::MoveOrCopyVoiceRange(_) => hint!(Global, true, true),
        Command::SplitMeasure(_) => hint!(Global, true, true),
        Command::JoinMeasures(_) => hint!(Global, true, true),
        Command::ImplodeStaves(_) | Command::ExplodeVoices(_) => hint!(Global, true, true),
        Command::ExplodeChordPitches(_) => hint!(Global, true, true),
        Command::ScaleVoiceRange(c) => hint!(
            Measures {
                part: c.part_index,
                staff: c.staff_index,
                start: c.start_measure.min(c.end_measure),
                end: c.start_measure.max(c.end_measure).saturating_add(1),
            },
            true,
            true
        ),
        Command::AddHairpin(c) => hint!(meas!(c), false, true),
        Command::ToggleTie(c) => hint!(meas!(c), false, true),
        Command::SetDynamic(c) => hint!(meas!(c), false, true),
        Command::SetDynamicPlacement(c) => hint!(meas!(c), false, false),
        Command::SetHiddenArticulations(c) => hint!(meas!(c), false, false),
        Command::ToggleArticulation(c) => hint!(meas!(c), false, true),
        Command::SetGrace(c) => hint!(meas!(c), false, true),
        Command::SetOttava(c) => hint!(meas!(c), false, true),
        Command::SetLyric(c) => hint!(meas!(c), false, true),
        Command::AddPedal(c) => hint!(meas!(c), false, true),
        Command::SetChordSymbol(c) => hint!(meas!(c), false, true),
        Command::SetHarmonyRange(c) => hint!(meas!(c), false, true),
        Command::SetFiguredBass(_) => hint!(Global, false, true),
        Command::SetHarpPedalDiagrams(c) => hint!(meas!(c), false, false),
        Command::SetAccordionRegistrations(c) => hint!(meas!(c), false, false),
        Command::SetBellowsMarks(c) => hint!(meas!(c), false, false),
        Command::SetTimedDynamics(c) => hint!(meas!(c), false, true),

        Command::SetSystemBreak(_) | Command::SetPageBreak(_) | Command::SetSectionBreak(_) => {
            hint!(Global, true, false)
        }

        Command::ToggleSlur(_) | Command::ToggleTrillLine(_) => hint!(Global, true, false),
        Command::SetGlissando(c) => hint!(meas!(c), true, true),
        Command::SetCrossStaff(c) => hint!(meas!(c), true, true),
        Command::AddSpanner(_) | Command::UpdateSpanner(_) | Command::RemoveSpanner(_) => {
            hint!(Global, true, true)
        }

        Command::SetPartGroup(_) => hint!(Global, false, false),

        Command::AddStaff(_) | Command::DeleteStaff(_) => hint!(Global, true, true),

        Command::SetTuplet(c) => hint!(meas!(c), false, true),

        Command::RespellScore(_) | Command::RespellScoreToKey(_) => hint!(Global, true, true),
        // A tie crossing the range boundary may respell neighbouring measures of the same staff.
        Command::RespellStaffRegion(c) => hint!(Part(c.part_index), true, true),
        Command::CycleEnharmonicSpelling(c) => hint!(meas!(c), true, true),
        Command::ResequenceRehearsalMarks(_) | Command::SetSystemBreakInterval(_) => {
            hint!(Global, true, false)
        }
        Command::RemoveTrailingEmptyMeasures(_) => hint!(Global, true, true),
        Command::UnrollRepeats(_) => hint!(Global, true, true),
        Command::RealizeChordSymbols(_) => hint!(Global, true, true),

        Command::SetStem(c) => hint!(meas!(c), false, false),

        Command::SetArpeggio(c) => hint!(meas!(c), false, false),
        Command::SetArpeggioNumber(c) => hint!(meas!(c), false, false),
        Command::SetTupletDisplay(c) => hint!(meas!(c), false, false),

        Command::SetTechniqueText(c) => hint!(meas!(c), false, false),
        Command::SetFingering(c) => hint!(meas!(c), false, false),
        Command::SetFingerings(c) => hint!(meas!(c), false, false),
        Command::SetStringNumber(c) => hint!(meas!(c), false, false),
        Command::SetTabPosition(c) => hint!(meas!(c), false, false),
        Command::SetTablatureConfig(c) => hint!(Part(c.part_index), true, true),
        Command::SetStaffPresentation(c) => hint!(Part(c.part_index), true, false),
        Command::SetGuitarTechnique(c) => hint!(meas!(c), false, false),
        Command::SetGuitarBendAlter(c) => hint!(meas!(c), false, false),
        Command::SetGuitarBendCurve(c) => hint!(meas!(c), false, false),
        Command::SetNoteHead(c) => hint!(meas!(c), false, false),
        Command::SetCue(c) => hint!(meas!(c), false, true),
        Command::SetHidden(c) => hint!(meas!(c), false, true),
        Command::SetUnpitched(c) => hint!(meas!(c), false, true),
        Command::SetInstrumentId(c) => hint!(meas!(c), false, true),
        Command::SetNotePlacement(c) => hint!(meas!(c), true, false),

        Command::Batch(c) => {
            let Some(first) = c.commands.first() else {
                return hint!(Global, false, false);
            };
            let mut merged = command_hint(first);
            for cmd in c.commands.iter().skip(1) {
                merged = merged.merge(command_hint(cmd));
            }
            merged
        }
    }
}

/// Human-readable label for an undoable command (for menu display).
pub fn command_label(cmd: &Command) -> String {
    match cmd {
        Command::AddNote(_) => "Add Note".to_string(),
        Command::AddPitch(_) => "Add Pitch".to_string(),
        Command::SetDuration(_) => "Set Duration".to_string(),
        Command::DeleteNote(_) => "Delete Note".to_string(),
        Command::AddMeasure(_) => "Add Measure".to_string(),
        Command::DeleteMeasure(_) => "Delete Measure".to_string(),
        Command::SetTempo(_) => "Set Tempo".to_string(),
        Command::NewScore(_) => "New Score".to_string(),
        Command::AddHairpin(_) => "Add Hairpin".to_string(),
        Command::ToggleTie(_) => "Toggle Tie".to_string(),
        Command::SetDynamic(_) => "Set Dynamic".to_string(),
        Command::SetDynamicPlacement(_) => "Set Dynamic Placement".to_string(),
        Command::SetHiddenArticulations(_) => "Set Hidden Articulations".to_string(),
        Command::ToggleArticulation(_) => "Toggle Articulation".to_string(),
        Command::SetKeySignature(_) => "Set Key Signature".to_string(),
        Command::SetTimeSignature(_) => "Set Time Signature".to_string(),
        Command::SetBarline(_) => "Set Barline".to_string(),
        Command::AddPart(_) => "Add Part".to_string(),
        Command::DeletePart(_) => "Delete Part".to_string(),
        Command::ReorderParts(_) => "Reorder Parts".to_string(),
        Command::SetMetadata(_) => "Set Metadata".to_string(),
        Command::SetRehearsalMark(_) => "Set Rehearsal Mark".to_string(),
        Command::SetNavigationMark(_) => "Set Navigation Mark".to_string(),
        Command::SetChordSymbol(_) => "Set Chord Symbol".to_string(),
        Command::SetHarmonyRange(_) => "Set Harmony Range".to_string(),
        Command::SetHarpPedalDiagrams(_) => "Set Harp Pedal Diagrams".to_string(),
        Command::SetAccordionRegistrations(_) => "Set Accordion Registrations".to_string(),
        Command::SetBellowsMarks(_) => "Set Bellows Marks".to_string(),
        Command::SetTimedDynamics(_) => "Set Timed Dynamics".to_string(),
        Command::SetFiguredBass(_) => "Set Figured Bass".to_string(),
        Command::SetGrace(_) => "Set Grace Note".to_string(),
        Command::SetOttava(_) => "Set Ottava".to_string(),
        Command::SetLyric(_) => "Set Lyric".to_string(),
        Command::SetMultiRest(_) => "Set Multi-Rest".to_string(),
        Command::AddPedal(_) => "Add Pedal".to_string(),
        Command::SetVolta(_) => "Set Volta".to_string(),
        Command::SetClef(_) => "Set Clef".to_string(),
        Command::SetPartName(_) => "Set Part Name".to_string(),
        Command::SetMidiInstrument(_) => "Set MIDI Instrument".to_string(),
        Command::SetPercussionKit(_) => "Set Percussion Kit".to_string(),
        Command::SetInstrumentDefinition(_) => "Set Instrument Definition".to_string(),
        Command::SetMeasureInstrumentChange(_) => "Set Measure Instrument Change".to_string(),
        Command::SetMeasureTablatureChange(_) => "Set Measure Tablature Change".to_string(),
        Command::SetMidMeasureClefs(_) => "Set Mid-Measure Clefs".to_string(),
        Command::UpsertScoreView(_) => "Update Score View".to_string(),
        Command::RemoveScoreView(_) => "Remove Score View".to_string(),
        Command::SetTranspose(_) => "Set Transpose".to_string(),
        Command::TransposeStaffRegion(_) => "Transpose Staff Region".to_string(),
        Command::SetTempoAtMeasure(_) => "Set Tempo".to_string(),
        Command::SetTempoRampAtMeasure(_) => "Set Tempo Ramp".to_string(),
        Command::PasteVoice(_) => "Paste Voice".to_string(),
        Command::PasteRange(_) => "Paste Range".to_string(),
        Command::PasteScoreFragment(_) => "Paste Score Fragment".to_string(),
        Command::ExchangeVoices(_) => "Exchange Voices".to_string(),
        Command::MoveOrCopyVoiceRange(c) => if c.move_source {
            "Move Voice Range"
        } else {
            "Copy Voice Range"
        }
        .to_string(),
        Command::SplitMeasure(_) => "Split Measure".to_string(),
        Command::JoinMeasures(_) => "Join Measures".to_string(),
        Command::ImplodeStaves(_) => "Implode Staves".to_string(),
        Command::ExplodeVoices(_) => "Explode Voices".to_string(),
        Command::ExplodeChordPitches(_) => "Explode Chord Pitches".to_string(),
        Command::ScaleVoiceRange(c) => match c.scale {
            DurationScale::Half => "Halve Voice Durations",
            DurationScale::Double => "Double Voice Durations",
        }
        .to_string(),
        Command::SetSystemBreak(_) => "Set System Break".to_string(),
        Command::SetPageBreak(_) => "Set Page Break".to_string(),
        Command::SetSectionBreak(_) => "Set Section Break".to_string(),
        Command::ToggleSlur(_) => "Toggle Slur".to_string(),
        Command::AddStaff(_) => "Add Staff".to_string(),
        Command::DeleteStaff(_) => "Delete Staff".to_string(),
        Command::SetTuplet(c) => if c.tuplet.is_some() {
            "Set Tuplet"
        } else {
            "Clear Tuplet"
        }
        .to_string(),
        Command::SetInstrumentId(_) => "Set Note Instrument".to_string(),
        Command::SetNotePlacement(_) => "Set Note Placement".to_string(),
        Command::SetUnpitched(c) => if c.is_unpitched {
            "Set Unpitched Note"
        } else {
            "Clear Unpitched Note"
        }
        .to_string(),
        Command::RespellScore(c) => if c.prefer_flat {
            "Respell Score (flat)"
        } else {
            "Respell Score (sharp)"
        }
        .to_string(),
        Command::RespellScoreToKey(_) => "Respell Score to Key".to_string(),
        Command::RespellStaffRegion(c) => match c.policy {
            RespellPolicy::Flat => "Respell Pitches (flat)",
            RespellPolicy::Sharp => "Respell Pitches (sharp)",
            RespellPolicy::Key => "Respell Pitches to Key",
        }
        .to_string(),
        Command::CycleEnharmonicSpelling(_) => "Change Enharmonic Spelling".to_string(),
        Command::ResequenceRehearsalMarks(_) => "Resequence Rehearsal Marks".to_string(),
        Command::SetSystemBreakInterval(c) => {
            if c.interval == 0 {
                "Remove System Breaks".to_string()
            } else {
                format!("System Break Every {} Measures", c.interval)
            }
        }
        Command::RemoveTrailingEmptyMeasures(_) => "Remove Empty Trailing Measures".to_string(),
        Command::UnrollRepeats(_) => "Unroll Repeats".to_string(),
        Command::RealizeChordSymbols(_) => "Realize Chord Symbols".to_string(),
        Command::SetStem(_) => "Set Stem".to_string(),
        Command::SetArpeggio(_) => "Set Arpeggio".to_string(),
        Command::SetArpeggioNumber(_) => "Set Arpeggio Number".to_string(),
        Command::SetTupletDisplay(_) => "Set Tuplet Display".to_string(),
        Command::SetTechniqueText(_) => "Set Technique Text".to_string(),
        Command::SetFingering(_) => "Set Fingering".to_string(),
        Command::SetFingerings(_) => "Set Fingering Candidates".to_string(),
        Command::SetStringNumber(_) => "Set String Number".to_string(),
        Command::SetTabPosition(_) => "Set Tablature Position".to_string(),
        Command::SetTablatureConfig(_) => "Set Tablature Configuration".to_string(),
        Command::SetStaffPresentation(_) => "Set Staff Presentation".to_string(),
        Command::SetGuitarTechnique(_) => "Set Guitar Technique".to_string(),
        Command::SetGuitarBendAlter(_) => "Set Guitar Bend Alter".to_string(),
        Command::SetGuitarBendCurve(_) => "Set Guitar Bend Curve".to_string(),
        Command::SetNoteHead(_) => "Set Note Head".to_string(),
        Command::SetCue(c) => if c.is_cue {
            "Set Cue Note"
        } else {
            "Clear Cue Note"
        }
        .to_string(),
        Command::SetHidden(c) => if c.hidden { "Hide Note" } else { "Show Note" }.to_string(),
        Command::SetExpressionText(_) => "Set Expression Text".to_string(),
        Command::SetMeasureText(c) => match c.text {
            Some(_) => "Set Measure Text",
            None => "Remove Measure Text",
        }
        .to_string(),
        Command::SetScoreText(c) => match c.text {
            Some(_) => "Set Score Text",
            None => "Remove Score Text",
        }
        .to_string(),
        Command::SetScoreStyleOverrides(_) => "Set Score Style Defaults".to_string(),
        Command::SetObjectStyleOverrides(_) => "Set Object Style Overrides".to_string(),
        Command::ToggleTrillLine(_) => "Toggle Trill Line".to_string(),
        Command::SetGlissando(_) => "Set Glissando".to_string(),
        Command::SetCrossStaff(_) => "Set Cross-Staff Placement".to_string(),
        Command::SetPartGroup(_) => "Set Part Group".to_string(),
        Command::AddSpanner(_) => "Add Notation Spanner".to_string(),
        Command::UpdateSpanner(_) => "Update Notation Spanner".to_string(),
        Command::RemoveSpanner(_) => "Remove Notation Spanner".to_string(),
        Command::Batch(c) => c.label.clone().unwrap_or_else(|| {
            c.commands
                .first()
                .map(command_label)
                .unwrap_or_else(|| "Batch".to_string())
        }),
    }
}

/// Stable i18n key for an undoable command — camelCase variant name.
///
/// Use this instead of [`command_label`] when the UI translates labels itself.
pub fn command_key(cmd: &Command) -> String {
    match cmd {
        Command::AddNote(_) => "AddNote".to_string(),
        Command::AddPitch(_) => "AddPitch".to_string(),
        Command::SetDuration(_) => "SetDuration".to_string(),
        Command::DeleteNote(_) => "DeleteNote".to_string(),
        Command::AddMeasure(_) => "AddMeasure".to_string(),
        Command::DeleteMeasure(_) => "DeleteMeasure".to_string(),
        Command::SetTempo(_) => "SetTempo".to_string(),
        Command::NewScore(_) => "NewScore".to_string(),
        Command::AddHairpin(_) => "AddHairpin".to_string(),
        Command::ToggleTie(_) => "ToggleTie".to_string(),
        Command::SetDynamic(_) => "SetDynamic".to_string(),
        Command::SetDynamicPlacement(_) => "SetDynamicPlacement".to_string(),
        Command::SetHiddenArticulations(_) => "SetHiddenArticulations".to_string(),
        Command::ToggleArticulation(_) => "ToggleArticulation".to_string(),
        Command::SetKeySignature(_) => "SetKeySignature".to_string(),
        Command::SetTimeSignature(_) => "SetTimeSignature".to_string(),
        Command::SetBarline(_) => "SetBarline".to_string(),
        Command::AddPart(_) => "AddPart".to_string(),
        Command::DeletePart(_) => "DeletePart".to_string(),
        Command::ReorderParts(_) => "ReorderParts".to_string(),
        Command::SetMetadata(_) => "SetMetadata".to_string(),
        Command::SetRehearsalMark(_) => "SetRehearsalMark".to_string(),
        Command::SetNavigationMark(_) => "SetNavigationMark".to_string(),
        Command::SetChordSymbol(_) => "SetChordSymbol".to_string(),
        Command::SetHarmonyRange(_) => "SetHarmonyRange".to_string(),
        Command::SetFiguredBass(_) => "SetFiguredBass".to_string(),
        Command::SetHarpPedalDiagrams(_) => "SetHarpPedalDiagrams".to_string(),
        Command::SetAccordionRegistrations(_) => "SetAccordionRegistrations".to_string(),
        Command::SetBellowsMarks(_) => "SetBellowsMarks".to_string(),
        Command::SetTimedDynamics(_) => "SetTimedDynamics".to_string(),
        Command::SetGrace(_) => "SetGrace".to_string(),
        Command::SetOttava(_) => "SetOttava".to_string(),
        Command::SetLyric(_) => "SetLyric".to_string(),
        Command::SetMultiRest(_) => "SetMultiRest".to_string(),
        Command::AddPedal(_) => "AddPedal".to_string(),
        Command::SetVolta(_) => "SetVolta".to_string(),
        Command::SetClef(_) => "SetClef".to_string(),
        Command::SetPartName(_) => "SetPartName".to_string(),
        Command::SetMidiInstrument(_) => "SetMidiInstrument".to_string(),
        Command::SetPercussionKit(_) => "SetPercussionKit".to_string(),
        Command::SetInstrumentDefinition(_) => "SetInstrumentDefinition".to_string(),
        Command::SetMeasureInstrumentChange(_) => "SetMeasureInstrumentChange".to_string(),
        Command::SetMeasureTablatureChange(_) => "SetMeasureTablatureChange".to_string(),
        Command::SetMidMeasureClefs(_) => "SetMidMeasureClefs".to_string(),
        Command::UpsertScoreView(_) => "UpsertScoreView".to_string(),
        Command::RemoveScoreView(_) => "RemoveScoreView".to_string(),
        Command::SetTranspose(_) => "SetTranspose".to_string(),
        Command::TransposeStaffRegion(_) => "TransposeStaffRegion".to_string(),
        Command::SetTempoAtMeasure(_) => "SetTempoAtMeasure".to_string(),
        Command::SetTempoRampAtMeasure(_) => "SetTempoRampAtMeasure".to_string(),
        Command::PasteVoice(_) => "PasteVoice".to_string(),
        Command::PasteRange(_) => "PasteRange".to_string(),
        Command::PasteScoreFragment(_) => "PasteScoreFragment".to_string(),
        Command::ExchangeVoices(_) => "ExchangeVoices".to_string(),
        Command::MoveOrCopyVoiceRange(_) => "MoveOrCopyVoiceRange".to_string(),
        Command::SplitMeasure(_) => "SplitMeasure".to_string(),
        Command::JoinMeasures(_) => "JoinMeasures".to_string(),
        Command::ImplodeStaves(_) => "ImplodeStaves".to_string(),
        Command::ExplodeVoices(_) => "ExplodeVoices".to_string(),
        Command::ExplodeChordPitches(_) => "ExplodeChordPitches".to_string(),
        Command::ScaleVoiceRange(_) => "ScaleVoiceRange".to_string(),
        Command::SetSystemBreak(_) => "SetSystemBreak".to_string(),
        Command::SetPageBreak(_) => "SetPageBreak".to_string(),
        Command::SetSectionBreak(_) => "SetSectionBreak".to_string(),
        Command::ToggleSlur(_) => "ToggleSlur".to_string(),
        Command::AddStaff(_) => "AddStaff".to_string(),
        Command::DeleteStaff(_) => "DeleteStaff".to_string(),
        Command::SetTuplet(_) => "SetTuplet".to_string(),
        Command::RespellScore(_) => "RespellScore".to_string(),
        Command::RespellScoreToKey(_) => "RespellScoreToKey".to_string(),
        Command::RespellStaffRegion(_) => "RespellStaffRegion".to_string(),
        Command::CycleEnharmonicSpelling(_) => "CycleEnharmonicSpelling".to_string(),
        Command::ResequenceRehearsalMarks(_) => "ResequenceRehearsalMarks".to_string(),
        Command::SetSystemBreakInterval(_) => "SetSystemBreakInterval".to_string(),
        Command::RemoveTrailingEmptyMeasures(_) => "RemoveTrailingEmptyMeasures".to_string(),
        Command::UnrollRepeats(_) => "UnrollRepeats".to_string(),
        Command::RealizeChordSymbols(_) => "RealizeChordSymbols".to_string(),
        Command::SetStem(_) => "SetStem".to_string(),
        Command::SetArpeggio(_) => "SetArpeggio".to_string(),
        Command::SetArpeggioNumber(_) => "SetArpeggioNumber".to_string(),
        Command::SetTupletDisplay(_) => "SetTupletDisplay".to_string(),
        Command::SetTechniqueText(_) => "SetTechniqueText".to_string(),
        Command::SetFingering(_) => "SetFingering".to_string(),
        Command::SetFingerings(_) => "SetFingerings".to_string(),
        Command::SetStringNumber(_) => "SetStringNumber".to_string(),
        Command::SetTabPosition(_) => "SetTabPosition".to_string(),
        Command::SetTablatureConfig(_) => "SetTablatureConfig".to_string(),
        Command::SetStaffPresentation(_) => "SetStaffPresentation".to_string(),
        Command::SetGuitarTechnique(_) => "SetGuitarTechnique".to_string(),
        Command::SetGuitarBendAlter(_) => "SetGuitarBendAlter".to_string(),
        Command::SetGuitarBendCurve(_) => "SetGuitarBendCurve".to_string(),
        Command::SetNoteHead(_) => "SetNoteHead".to_string(),
        Command::SetCue(_) => "SetCue".to_string(),
        Command::SetHidden(_) => "SetHidden".to_string(),
        Command::SetUnpitched(_) => "SetUnpitched".to_string(),
        Command::SetInstrumentId(_) => "SetInstrumentId".to_string(),
        Command::SetNotePlacement(_) => "SetNotePlacement".to_string(),
        Command::SetExpressionText(_) => "SetExpressionText".to_string(),
        Command::SetMeasureText(_) => "SetMeasureText".to_string(),
        Command::SetScoreText(_) => "SetScoreText".to_string(),
        Command::SetScoreStyleOverrides(_) => "SetScoreStyleOverrides".to_string(),
        Command::SetObjectStyleOverrides(_) => "SetObjectStyleOverrides".to_string(),
        Command::ToggleTrillLine(_) => "ToggleTrillLine".to_string(),
        Command::SetGlissando(_) => "SetGlissando".to_string(),
        Command::SetCrossStaff(_) => "SetCrossStaff".to_string(),
        Command::SetPartGroup(_) => "SetPartGroup".to_string(),
        Command::AddSpanner(_) => "AddSpanner".to_string(),
        Command::UpdateSpanner(_) => "UpdateSpanner".to_string(),
        Command::RemoveSpanner(_) => "RemoveSpanner".to_string(),
        Command::Batch(c) => c.label.clone().unwrap_or_else(|| "Batch".to_string()),
    }
}

use super::*;

// ── ScoreEngine ───────────────────────────────────────────────────────────────

/// JavaScript-visible wrapper around `acorde_core::ScoreEngine`.
///
/// All Score and Command values are passed as JSON strings.
#[wasm_bindgen]
pub struct ScoreEngine {
    pub(super) inner: acorde_core::ScoreEngine,
}

impl Default for ScoreEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl ScoreEngine {
    /// Create a new engine with a default score.
    #[wasm_bindgen(constructor)]
    pub fn new() -> ScoreEngine {
        ScoreEngine {
            inner: acorde_core::ScoreEngine::new(),
        }
    }

    /// Return the current score as a JSON string.
    pub fn get_score(&self) -> Result<String, JsValue> {
        score_to_json(&self.inner.score)
    }

    /// Return the current undo/redo version counter.
    pub fn get_version(&self) -> u64 {
        self.inner.version
    }

    /// Apply a command (JSON string). Returns a [`ChangeHint`] JSON string on success.
    pub fn apply(&mut self, cmd_json: &str) -> Result<String, JsValue> {
        let cmd: Command = serde_json::from_str(cmd_json)
            .map_err(|e| js_err(format!("invalid command JSON: {e}")))?;
        let hint = self.inner.apply(cmd).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear a chord-symbol harmony range from typed `NoteAddr` JSON values.
    ///
    /// `start_json` identifies the note carrying the chord symbol. `end_json` is either a
    /// `NoteAddr` object or JSON `null` to clear the range. The operation is undoable and is
    /// equivalent to applying the `SetHarmonyRange` command directly.
    pub fn set_harmony_range(
        &mut self,
        start_json: &str,
        end_json: &str,
    ) -> Result<String, JsValue> {
        let start: acorde_core::NoteAddr =
            parse_json(start_json, "harmony range start", MAX_SMALL_JSON_BYTES)?;
        let end: Option<acorde_core::NoteAddr> =
            parse_json(end_json, "harmony range end", MAX_SMALL_JSON_BYTES)?;
        let command = acorde_core::Command::SetHarmonyRange({
            let mut value = acorde_core::SetHarmonyRangeCmd::default();
            value.part_index = start.part;
            value.staff_index = start.staff;
            value.measure_index = start.measure;
            value.voice = start.voice;
            value.note_index = start.note;
            value.end = end;
            value
        });
        let hint = self.inner.apply(command).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear a staff's tablature configuration from typed JSON.
    ///
    /// `config_json` is either a [`TablatureConfig`] object or JSON `null`. The operation is
    /// undoable and is equivalent to applying the `SetTablatureConfig` command directly.
    pub fn set_tablature_config(
        &mut self,
        part_index: usize,
        staff_index: usize,
        config_json: &str,
    ) -> Result<String, JsValue> {
        let config: Option<acorde_core::TablatureConfig> =
            parse_json(config_json, "tablature config", MAX_SMALL_JSON_BYTES)?;
        let command =
            acorde_core::Command::SetTablatureConfig(acorde_core::SetTablatureConfigCmd {
                part_index,
                staff_index,
                config,
            });
        let hint = self.inner.apply(command).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear MusicXML-compatible note placement offsets in tenths.
    pub fn set_note_placement(
        &mut self,
        note_json: &str,
        offset_x: Option<f64>,
        offset_y: Option<f64>,
        relative_x: Option<f64>,
        relative_y: Option<f64>,
    ) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr =
            parse_json(note_json, "note placement address", MAX_SMALL_JSON_BYTES)?;
        let command = acorde_core::Command::SetNotePlacement({
            let mut value = acorde_core::SetNotePlacementCmd::default();
            value.part_index = addr.part;
            value.staff_index = addr.staff;
            value.measure_index = addr.measure;
            value.voice = addr.voice;
            value.note_index = addr.note;
            value.offset_x = offset_x;
            value.offset_y = offset_y;
            value.relative_x = relative_x;
            value.relative_y = relative_y;
            value
        });
        let hint = self.inner.apply(command).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Undo the last command. Returns a [`ChangeHint`] JSON string on success.
    pub fn undo(&mut self) -> Result<String, JsValue> {
        let hint = self.inner.undo().map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Redo the last undone command. Returns a [`ChangeHint`] JSON string on success.
    pub fn redo(&mut self) -> Result<String, JsValue> {
        let hint = self.inner.redo().map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Apply multiple commands as a single undoable batch. Returns a [`ChangeHint`] JSON string.
    pub fn apply_batch(&mut self, cmds_json: &str) -> Result<String, JsValue> {
        let cmds: Vec<Command> = serde_json::from_str(cmds_json)
            .map_err(|e| js_err(format!("invalid commands JSON: {e}")))?;
        let hint = self.inner.batch_apply(cmds).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Apply multiple commands as a single undoable batch with an explicit label.
    ///
    /// The `label` is used as the undo/redo key (e.g. `"ApplyAI"`, `"PasteSelection"`).
    pub fn apply_batch_labeled(&mut self, cmds_json: &str, label: &str) -> Result<String, JsValue> {
        let cmds: Vec<Command> = serde_json::from_str(cmds_json)
            .map_err(|e| js_err(format!("invalid commands JSON: {e}")))?;
        let hint = self
            .inner
            .batch_apply_labeled(cmds, label)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Replace the entire score (JSON string).
    pub fn replace_score(&mut self, score_json: &str) -> Result<(), JsValue> {
        let score = score_from_json(score_json)?;
        self.inner
            .try_replace_score(score)
            .map_err(|err| JsValue::from_str(&err.to_string()))
    }

    /// Copy a voice into the engine's clipboard.
    pub fn copy_voice(
        &mut self,
        part_index: usize,
        staff_index: usize,
        measure_index: usize,
        voice_index: usize,
    ) -> Result<(), JsValue> {
        self.inner
            .copy_voice(part_index, staff_index, measure_index, voice_index)
            .map_err(js_err)
    }

    /// Paste the clipboard into a voice (undo-able). Returns a [`ChangeHint`] JSON string.
    pub fn paste_voice(
        &mut self,
        part_index: usize,
        staff_index: usize,
        measure_index: usize,
        voice_index: usize,
    ) -> Result<String, JsValue> {
        let hint = self
            .inner
            .paste_voice(part_index, staff_index, measure_index, voice_index)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Label of the next undoable command, or `undefined` if nothing to undo.
    pub fn get_undo_label(&self) -> Option<String> {
        self.inner.undo_label()
    }

    /// Label of the next redoable command, or `undefined` if nothing to redo.
    pub fn get_redo_label(&self) -> Option<String> {
        self.inner.redo_label()
    }

    /// i18n key of the next undoable command (e.g. `"SetTempo"`), or `undefined`.
    pub fn get_undo_key(&self) -> Option<String> {
        self.inner.undo_key()
    }

    /// i18n key of the next redoable command, or `undefined`.
    pub fn get_redo_key(&self) -> Option<String> {
        self.inner.redo_key()
    }

    /// Copy a range of voice measures into the range clipboard.
    ///
    /// `start_json` / `end_json` are JSON-encoded `NoteAddr` objects.
    /// `start` and `end` must share the same `part`, `staff`, and `voice`.
    pub fn copy_range(&mut self, start_json: &str, end_json: &str) -> Result<(), JsValue> {
        let start: acorde_core::NoteAddr = serde_json::from_str(start_json)
            .map_err(|e| js_err(format!("invalid start NoteAddr: {e}")))?;
        let end: acorde_core::NoteAddr = serde_json::from_str(end_json)
            .map_err(|e| js_err(format!("invalid end NoteAddr: {e}")))?;
        self.inner.copy_range(start, end).map_err(js_err)
    }

    /// Paste the range clipboard at `target` (undo-able). Returns a [`ChangeHint`] JSON string.
    pub fn paste_range(&mut self, target_json: &str) -> Result<String, JsValue> {
        let target: acorde_core::NoteAddr = serde_json::from_str(target_json)
            .map_err(|e| js_err(format!("invalid target NoteAddr: {e}")))?;
        let hint = self.inner.paste_range(target).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Paste a versioned ScoreFragment at `target_json` as one undoable command.
    ///
    /// The fragment and target use the same JSON schema as the native core
    /// API. System clipboard access remains a host responsibility.
    pub fn paste_score_fragment(
        &mut self,
        fragment_json: &str,
        target_json: &str,
    ) -> Result<String, JsValue> {
        let fragment: acorde_core::ScoreFragment =
            parse_json(fragment_json, "score fragment", MAX_SCORE_JSON_BYTES)?;
        let target: acorde_core::NoteAddr =
            parse_json(target_json, "score fragment target", MAX_SMALL_JSON_BYTES)?;
        let hint = self
            .inner
            .paste_score_fragment(fragment, target)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Export the command history as a JSON string for crash recovery or replay.
    ///
    /// The result can be stored and later restored with [`restore_history`].
    pub fn export_history(&self) -> Result<String, JsValue> {
        let h = self.inner.export_history();
        serde_json::to_string(&h).map_err(|e| js_err(format!("history serialization failed: {e}")))
    }

    /// Compare two exported histories without replaying them.
    pub fn compare_histories(left_json: &str, right_json: &str) -> Result<String, JsValue> {
        let left: acorde_core::EngineHistory =
            parse_json(left_json, "left history", MAX_SCORE_JSON_BYTES)?;
        let right: acorde_core::EngineHistory =
            parse_json(right_json, "right history", MAX_SCORE_JSON_BYTES)?;
        serde_json::to_string(&left.compare(&right))
            .map_err(|e| js_err(format!("history comparison serialization failed: {e}")))
    }

    /// Return explainable details when two exported histories diverge.
    pub fn history_conflict(left_json: &str, right_json: &str) -> Result<String, JsValue> {
        let left: acorde_core::EngineHistory =
            parse_json(left_json, "left history", MAX_SCORE_JSON_BYTES)?;
        let right: acorde_core::EngineHistory =
            parse_json(right_json, "right history", MAX_SCORE_JSON_BYTES)?;
        serde_json::to_string(&left.conflict(&right))
            .map_err(|e| js_err(format!("history conflict serialization failed: {e}")))
    }

    /// Append a remote history when it is a safe extension of the current command log.
    pub fn append_history_extension(&mut self, json: &str) -> Result<usize, JsValue> {
        let history: acorde_core::EngineHistory =
            parse_json(json, "incoming history", MAX_SCORE_JSON_BYTES)?;
        self.inner
            .append_history_extension(&history)
            .map_err(js_err)
    }

    /// Restore an engine from a previously exported history JSON string.
    ///
    /// Replays all commands against the initial score. Returns an error if replay fails.
    pub fn restore_history(&mut self, json: &str) -> Result<(), JsValue> {
        let history: acorde_core::EngineHistory =
            serde_json::from_str(json).map_err(|e| js_err(format!("invalid history JSON: {e}")))?;
        let restored = acorde_core::ScoreEngine::from_history(history).map_err(js_err)?;
        self.inner = restored;
        Ok(())
    }

    /// Toggle slur between two notes. Returns a [`ChangeHint`] JSON string.
    ///
    /// `start_json` and `end_json` are JSON-encoded `NoteAddr` objects.
    pub fn toggle_slur(&mut self, start_json: &str, end_json: &str) -> Result<String, JsValue> {
        let start: acorde_core::NoteAddr = serde_json::from_str(start_json)
            .map_err(|e| js_err(format!("invalid start NoteAddr: {e}")))?;
        let end: acorde_core::NoteAddr = serde_json::from_str(end_json)
            .map_err(|e| js_err(format!("invalid end NoteAddr: {e}")))?;
        let hint = self.inner.toggle_slur(start, end).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Add a new staff to an existing part. Returns a [`ChangeHint`] JSON string.
    ///
    /// `clef`: `"Treble"` / `"Bass"` / `"Alto"` / `"Tenor"` / `"Percussion"`, or an octave or C
    /// clef (`"Treble8vb"`, `"Treble8va"`, `"Bass8vb"`, `"Bass8va"`, `"Soprano"`,
    /// `"MezzoSoprano"`, `"Baritone"`).
    pub fn add_staff(&mut self, part_index: usize, clef: &str) -> Result<String, JsValue> {
        let clef = acorde_core::Clef::from_name(clef).unwrap_or(acorde_core::Clef::Treble);
        let hint = self.inner.add_staff(part_index, clef).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Delete a staff from a part. Fails if it is the last remaining staff.
    /// Returns a [`ChangeHint`] JSON string.
    pub fn delete_staff(
        &mut self,
        part_index: usize,
        staff_index: usize,
    ) -> Result<String, JsValue> {
        let hint = self
            .inner
            .delete_staff(part_index, staff_index)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear the tuplet on a note (undo-able). Returns a [`ChangeHint`] JSON string.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    /// `tuplet_json`: JSON-encoded `TupletInfo`, or `"null"` to clear.
    pub fn set_tuplet(&mut self, addr_json: &str, tuplet_json: &str) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let tuplet: Option<acorde_core::TupletInfo> = serde_json::from_str(tuplet_json)
            .map_err(|e| js_err(format!("invalid tuplet JSON: {e}")))?;
        let hint = self.inner.set_tuplet(addr, tuplet).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Respell all pitches in the score (undo-able). Returns a [`ChangeHint`] JSON string.
    ///
    /// `prefer_flat`: when `true` uses flat spellings (e.g. Db instead of C#).
    pub fn respell_score(&mut self, prefer_flat: bool) -> Result<String, JsValue> {
        let hint = self.inner.respell_score(prefer_flat).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Respell all pitches to match the key signature (undo-able). Returns a [`ChangeHint`] JSON string.
    pub fn respell_score_to_key(&mut self) -> Result<String, JsValue> {
        let hint = self.inner.respell_score_to_key().map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Respell one staff's measure range `start_measure..end_measure` (end exclusive, undo-able).
    /// Returns a [`ChangeHint`] JSON string.
    ///
    /// `policy`: `"flat"`, `"sharp"`, or `"key"` (the key signature in effect at each measure).
    /// Tie chains crossing the range boundary keep one spelling.
    pub fn respell_staff_region(
        &mut self,
        part_index: usize,
        staff_index: usize,
        start_measure: usize,
        end_measure: usize,
        policy: &str,
    ) -> Result<String, JsValue> {
        let policy: acorde_core::RespellPolicy =
            serde_json::from_value(serde_json::Value::String(policy.to_string()))
                .map_err(|e| js_err(format!("invalid respell policy: {e}")))?;
        let hint = self
            .inner
            .respell_staff_region(part_index, staff_index, start_measure, end_measure, policy)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear the stem direction on a note (undo-able). Returns a [`ChangeHint`] JSON string.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    /// `stem_up_json`: `"true"` (up) | `"false"` (down) | `"null"` (auto).
    pub fn set_stem(&mut self, addr_json: &str, stem_up_json: &str) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let stem_up: Option<bool> = serde_json::from_str(stem_up_json)
            .map_err(|e| js_err(format!("invalid stem_up value: {e}")))?;
        let hint = self.inner.set_stem(addr, stem_up).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set the duration and dot count on a note (undo-able). Returns a [`ChangeHint`] JSON string.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    /// `duration_json`: JSON-encoded `Duration` such as `"Quarter"`.
    pub fn set_duration(
        &mut self,
        addr_json: &str,
        duration_json: &str,
        dot_count: u8,
    ) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let duration: acorde_core::Duration = serde_json::from_str(duration_json)
            .map_err(|e| js_err(format!("invalid duration: {e}")))?;
        let hint = self
            .inner
            .set_duration(addr, duration, dot_count)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear the arpeggio direction on a note (undo-able). Returns a [`ChangeHint`] JSON string.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    /// `direction_json`: `"true"` (up) | `"false"` (down) | `"null"` (clear).
    pub fn set_arpeggio(
        &mut self,
        addr_json: &str,
        direction_json: &str,
    ) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let direction: Option<bool> = serde_json::from_str(direction_json)
            .map_err(|e| js_err(format!("invalid direction value: {e}")))?;
        let hint = self.inner.set_arpeggio(addr, direction).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Toggle a trill line span between two notes.
    ///
    /// `start_json` / `end_json`: JSON-encoded `NoteAddr`.
    pub fn toggle_trill_line(
        &mut self,
        start_json: &str,
        end_json: &str,
    ) -> Result<String, JsValue> {
        let start: acorde_core::NoteAddr = serde_json::from_str(start_json)
            .map_err(|e| js_err(format!("invalid start NoteAddr: {e}")))?;
        let end: acorde_core::NoteAddr = serde_json::from_str(end_json)
            .map_err(|e| js_err(format!("invalid end NoteAddr: {e}")))?;
        let hint = self.inner.toggle_trill_line(start, end).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear the cue flag on a note. Cue notes have zero beats.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    /// `is_cue`: `true` to mark as cue, `false` to clear.
    pub fn set_cue(&mut self, addr_json: &str, is_cue: bool) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let hint = self.inner.set_cue(addr, is_cue).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Hide or show a note or rest; a hidden one keeps its time and sound but is not drawn.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    pub fn set_hidden(&mut self, addr_json: &str, hidden: bool) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let hint = self.inner.set_hidden(addr, hidden).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear the unpitched flag while retaining display placement.
    pub fn set_unpitched(
        &mut self,
        addr_json: &str,
        is_unpitched: bool,
    ) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let hint = self
            .inner
            .set_unpitched(addr, is_unpitched)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set the note head shape on a note.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    /// `note_head_json`: JSON-encoded `NoteHead` (e.g. `"\"Diamond\""`, `"\"Normal\""`).
    pub fn set_note_head(
        &mut self,
        addr_json: &str,
        note_head_json: &str,
    ) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let note_head: acorde_core::NoteHead = serde_json::from_str(note_head_json)
            .map_err(|e| js_err(format!("invalid NoteHead: {e}")))?;
        let hint = self.inner.set_note_head(addr, note_head).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Begin a slur at `start`. Must be followed by `end_slur` to complete it.
    ///
    /// `start_json`: JSON-encoded `NoteAddr`.
    pub fn begin_slur(&mut self, start_json: &str) -> Result<(), JsValue> {
        let start: acorde_core::NoteAddr = serde_json::from_str(start_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        self.inner.begin_slur(start).map_err(js_err)
    }

    /// Complete a slur that was started with `begin_slur`. Returns a [`ChangeHint`] JSON string.
    ///
    /// `end_json`: JSON-encoded `NoteAddr`. Returns an error if `begin_slur` was not called first.
    pub fn end_slur(&mut self, end_json: &str) -> Result<String, JsValue> {
        let end: acorde_core::NoteAddr =
            serde_json::from_str(end_json).map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let hint = self.inner.end_slur(end).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }
}

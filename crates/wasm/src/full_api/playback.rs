use super::*;

// ── Playback ──────────────────────────────────────────────────────────────────

/// Compute playback events for a score (JSON string).
///
/// Returns a JSON array of `PlaybackEvent` objects, sorted by `time_beats`.
/// Each event includes: `time_beats`, `time_secs`, `pitch_midi`, `velocity`,
/// `duration_beats`, `duration_secs`, `pedal`, `part_index`.
///
/// `bpm`: override tempo in BPM. Pass `0` to use the score's own tempo.
/// `muted_parts_json`: JSON array of part indices to silence, e.g. `"[0,2]"` or `"[]"`.
#[deprecated(
    since = "0.2.0",
    note = "Use `to_playback_events_ex(score_json, options_json)` instead."
)]
#[allow(deprecated)]
#[wasm_bindgen]
pub fn to_playback_events(
    score_json: &str,
    bpm: u16,
    muted_parts_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let muted_parts: Vec<usize> =
        parse_json(muted_parts_json, "muted_parts", MAX_SMALL_JSON_BYTES)?;
    let options = {
        let mut value = acorde_core::PlaybackOptions::default();
        value.bpm_override = if bpm == 0 { None } else { Some(bpm) };
        value.muted_parts = muted_parts;
        value
    };
    let events = acorde_core::to_playback_events_bounded(&score, &options).map_err(js_err)?;
    serde_json::to_string(&events)
        .map_err(|e| js_err(format!("playback serialization failed: {e}")))
}

/// Extended playback event generator accepting partial or full `PlaybackOptions` JSON.
///
/// Use this instead of [`to_playback_events`] when you need `loop_region` or other
/// options that cannot be expressed via positional parameters.
///
/// Omitted fields use [`acorde_core::PlaybackOptions::default`]. For example,
/// `{"loop_region":[2,5]}` restricts playback while retaining the default tempo,
/// swing, and metronome behavior. `shared_dynamics` and `shared_hairpins` accept
/// arrays of physical note addresses to share individual marks across a part's staves.
#[wasm_bindgen]
pub fn to_playback_events_ex(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::PlaybackOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let events = acorde_core::to_playback_events_bounded(&score, &options).map_err(js_err)?;
    serde_json::to_string(&events)
        .map_err(|e| js_err(format!("playback serialization failed: {e}")))
}

/// Playback as the JSON `@tonejs/midi` reads with `Midi.fromJSON`, one track per part,
/// channel and program. `options_json` is partial `PlaybackOptions` JSON.
#[wasm_bindgen]
pub fn to_tone_midi_json(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::PlaybackOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let events = acorde_core::to_playback_events_bounded(&score, &options).map_err(js_err)?;
    serde_json::to_string(&acorde_core::to_tone_midi_json(&events))
        .map_err(|e| js_err(format!("playback serialization failed: {e}")))
}

/// Opt-in shared-unison playback. Each result contains one event and its source note addresses.
#[wasm_bindgen]
pub fn to_playback_events_shared_unisons(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::PlaybackOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let events = acorde_core::to_playback_events_bounded(&score, &options).map_err(js_err)?;
    serde_json::to_string(&acorde_core::coalesce_shared_unisons(events))
        .map_err(|e| js_err(format!("playback serialization failed: {e}")))
}

/// Build the provider-neutral offline-render timing manifest as JSON.
///
/// This produces semantic scheduling data only; audio synthesis, sample assets and
/// encoding remain responsibilities of the calling host.
#[wasm_bindgen]
pub fn build_offline_render_manifest(
    score_json: &str,
    options_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::PlaybackOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let request: acorde_core::OfflineRenderRequest = parse_json(
        request_json,
        "offline render request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let manifest =
        acorde_core::build_offline_render_manifest(&score, &options, &request).map_err(js_err)?;
    serde_json::to_string(&manifest)
        .map_err(|e| js_err(format!("offline render manifest serialization failed: {e}")))
}

/// Validate a persisted provider-neutral offline-render manifest.
///
/// Hosts can call this after transport or storage, before handing the schedule
/// to a synthesizer. It does not decode audio assets or invoke a provider.
#[wasm_bindgen]
pub fn validate_offline_render_manifest(manifest_json: &str) -> Result<(), JsValue> {
    let manifest: acorde_core::OfflineRenderManifest = parse_json(
        manifest_json,
        "offline render manifest",
        MAX_LAYOUT_JSON_BYTES,
    )?;
    manifest.validate().map_err(js_err)
}

/// Extract a versioned, host-neutral score fragment as JSON.
///
/// Selections are JSON-encoded `ScoreFragmentSelection` values. Clipboard
/// transport and pasteboard access remain responsibilities of the calling host.
#[wasm_bindgen]
pub fn extract_score_fragment(score_json: &str, selections_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let selections: Vec<acorde_core::ScoreFragmentSelection> = parse_json(
        selections_json,
        "score fragment selections",
        MAX_SMALL_JSON_BYTES,
    )?;
    let fragment = acorde_core::extract_score_fragment(&score, &selections).map_err(js_err)?;
    serde_json::to_string(&fragment)
        .map_err(|e| js_err(format!("score fragment serialization failed: {e}")))
}

/// Compare a host/backend playback event trace with an expected trace.
///
/// `expected_json` is normally produced by `to_playback_events_ex`; `actual_json` is supplied
/// by the browser host after scheduling. The result compares event identity and timing only;
/// Web Audio/device latency and rendered audio remain outside the WASM contract.
#[wasm_bindgen]
pub fn compare_playback_timing(
    expected_json: &str,
    actual_json: &str,
    tolerance_json: &str,
) -> Result<String, JsValue> {
    let expected: Vec<acorde_core::PlaybackEvent> =
        parse_json(expected_json, "expected playback", MAX_SCORE_JSON_BYTES)?;
    let actual: Vec<acorde_core::PlaybackEvent> =
        parse_json(actual_json, "actual playback", MAX_SCORE_JSON_BYTES)?;
    let tolerance: acorde_core::PlaybackTimingTolerance =
        parse_json(tolerance_json, "playback tolerance", MAX_SMALL_JSON_BYTES)?;
    let report =
        acorde_core::compare_playback_timing(&expected, &actual, &tolerance).map_err(js_err)?;
    serde_json::to_string(&report)
        .map_err(|e| js_err(format!("playback comparison serialization failed: {e}")))
}

/// Give the synthesizer the recorded accordion reeds (the npm package's `reeds.bin`, CC BY 4.0).
/// They are not part of the WebAssembly binary; without them accordion, bandoneon and
/// concertina parts are synthesized. `AcordePlayer` loads them by itself. Call it before
/// creating a `ScoreSynth`; loading twice is harmless.
#[cfg(feature = "soundfont")]
#[wasm_bindgen]
pub fn load_reed_recordings(bytes: Vec<u8>) -> Result<(), JsValue> {
    acorde_soundfont::load_reed_recordings(bytes)
        .map_err(|_| js_err("not acorde's reeds.bin for this version"))
}

/// Whether playing the score would use the reed recordings: it has an accordion, bandoneon or
/// concertina part.
#[cfg(feature = "soundfont")]
#[wasm_bindgen]
pub fn score_uses_free_reeds(score_json: &str) -> Result<bool, JsValue> {
    let score = score_from_json(score_json)?;
    let events =
        acorde_core::to_playback_events_bounded(&score, &Default::default()).map_err(js_err)?;
    Ok(!acorde_core::free_reed_voices(&score, &events).is_empty())
}

/// A built-in SF2 synthesizer that plays a score in the browser.
///
/// It renders the same schedule as `acorde audio-render --full-sf2`: dynamics, articulations,
/// pedal, tempo changes, played-out ornaments, and bends, slides, glissandi and vibrato as pitch
/// motion. Call [`ScoreSynth::render`] from an audio callback (the npm package's
/// `acorde-wasm/player` does this with Web Audio) and [`ScoreSynth::seek_secs`] to jump.
#[cfg(feature = "soundfont")]
#[wasm_bindgen]
pub struct ScoreSynth {
    player: acorde_soundfont::ScheduledSynth,
    /// (start seconds, end seconds, note address) of every sounding event.
    notes: Vec<(f64, f64, acorde_core::NoteAddr)>,
    /// Beats per measure and seconds per beat at the start, for a count-in.
    count_in: (u8, f64),
}

#[cfg(feature = "soundfont")]
impl ScoreSynth {
    fn frame_at(&self, seconds: f64) -> usize {
        (seconds.max(0.0) * f64::from(self.player.sample_rate())).round() as usize
    }
}

#[cfg(feature = "soundfont")]
#[wasm_bindgen]
impl ScoreSynth {
    /// Prepare a score for playback with an SF2 SoundFont (`Uint8Array`).
    ///
    /// `options_json` is partial `PlaybackOptions` JSON (`""` for defaults; ornaments are played
    /// out in the key unless `realization_profile` says otherwise). `sample_rate` must be the
    /// audio context's rate, 16,000–192,000 Hz.
    #[wasm_bindgen(constructor)]
    pub fn new(
        score_json: &str,
        options_json: &str,
        soundfont: &[u8],
        sample_rate: u32,
    ) -> Result<ScoreSynth, JsValue> {
        if soundfont.len() > MAX_SOUNDFONT_BYTES {
            return Err(js_err(format!(
                "SoundFont exceeds limit: {} bytes",
                soundfont.len()
            )));
        }
        let score = score_from_json(score_json)?;
        let mut value: serde_json::Value = if options_json.trim().is_empty() {
            serde_json::json!({})
        } else {
            parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?
        };
        // `sound` and `reverb` choose the synthesizer's sound; the rest are playback options.
        let mut dry = false;
        let mut reverb = None;
        if let Some(object) = value.as_object_mut() {
            if let Some(sound) = object.remove("sound") {
                dry = match sound.as_str() {
                    Some("rich") => false,
                    Some("dry") => true,
                    _ => return Err(js_err("invalid options: sound is \"rich\" or \"dry\"")),
                };
            }
            if let Some(level) = object.remove("reverb") {
                reverb = Some(
                    level
                        .as_f64()
                        .filter(|level| (0.0..=1.0).contains(level))
                        .ok_or_else(|| js_err("invalid options: reverb is between 0 and 1"))?
                        as f32,
                );
            }
            object
                .entry("realization_profile")
                .or_insert_with(|| serde_json::json!("ornament-arpeggio-v2"));
        }
        let options: acorde_core::PlaybackOptions =
            serde_json::from_value(value).map_err(|e| js_err(format!("invalid options: {e}")))?;
        let mut request = acorde_core::OfflineRenderRequest::default();
        request.sample_rate_hz = sample_rate;
        request.channels = 2;
        request.release_tail_millis = 1_000;
        let manifest = acorde_core::build_offline_render_manifest(&score, &options, &request)
            .map_err(js_err)?;
        let mut sound = if dry {
            acorde_soundfont::SynthOptions::dry()
        } else {
            let mut sound = acorde_soundfont::SynthOptions::default();
            sound.swells = acorde_core::note_swells(&score, &manifest.events);
            sound.free_reeds = acorde_core::free_reed_voices(&score, &manifest.events);
            sound
        };
        if let Some(level) = reverb {
            sound.reverb_level = level;
        }
        let player = acorde_soundfont::ScheduledSynth::with_options(&manifest, soundfont, &sound)
            .map_err(|error| js_err(format!("cannot prepare synthesis: {error}")))?;
        let notes = manifest
            .events
            .iter()
            .filter_map(|event| {
                event.source.clone().map(|source| {
                    (
                        event.time_secs,
                        event.time_secs + event.duration_secs,
                        source,
                    )
                })
            })
            .collect();
        let beat = f64::from(score.settings.time_signature.denominator.max(1));
        let bpm = f64::from(
            options
                .bpm_override
                .unwrap_or(score.settings.tempo_bpm)
                .max(1),
        ) * options.tempo_multiplier.max(0.01);
        let count_in = (
            score.settings.time_signature.numerator,
            60.0 / bpm * 4.0 / beat,
        );
        Ok(ScoreSynth {
            player,
            notes,
            count_in,
        })
    }

    /// Render the next frames into two `Float32Array` channel buffers of equal length and
    /// return how many frames were written; `0` once playback has ended.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) -> usize {
        self.player.render(left, right)
    }

    /// Jump to `seconds` from the start.
    pub fn seek_secs(&mut self, seconds: f64) {
        let frame = self.frame_at(seconds);
        self.player.seek(frame);
    }

    /// Set the playback speed, 0.25–4 (1.0 is the written tempo). Pitch does not change.
    pub fn set_rate(&mut self, rate: f64) {
        self.player.set_rate(rate);
    }

    /// Play only `start_secs..end_secs`; `end_secs <= start_secs` restores the whole score.
    pub fn set_range_secs(&mut self, start_secs: f64, end_secs: f64) {
        let range =
            (end_secs > start_secs).then(|| (self.frame_at(start_secs), self.frame_at(end_secs)));
        self.player.set_range(range);
    }

    /// Start the range (or the whole score) again when it ends.
    pub fn set_looping(&mut self, looping: bool) {
        self.player.set_looping(looping);
    }

    /// Set the velocity gain of one part, by part index; 0 mutes it.
    pub fn set_part_gain(&mut self, part: usize, gain: f32) {
        self.player.set_part_gain(part, gain);
    }

    /// Set the gain of metronome clicks (enabled with the `metronome` option).
    pub fn set_metronome_gain(&mut self, gain: f32) {
        self.player.set_metronome_gain(gain);
    }

    /// Seconds from the start of the next frame `render` produces.
    pub fn position_secs(&self) -> f64 {
        self.player.position() as f64 / f64::from(self.player.sample_rate())
    }

    /// Beats in the first measure, for a count-in.
    pub fn count_in_beats(&self) -> u8 {
        self.count_in.0
    }

    /// Seconds per beat of the first measure at playback rate 1.
    pub fn count_in_beat_secs(&self) -> f64 {
        self.count_in.1
    }

    /// Total length in seconds, including a one-second release tail.
    pub fn duration_secs(&self) -> f64 {
        self.player.frames() as f64 / f64::from(self.player.sample_rate())
    }

    /// Master volume; 1.0 is the default.
    pub fn set_master_volume(&mut self, volume: f32) {
        self.player.set_master_volume(volume);
    }

    /// Note addresses (`part:staff:measure:voice:note`) sounding at `seconds`, as a JSON array,
    /// for highlighting the score while it plays.
    pub fn sounding_notes_json(&self, seconds: f64) -> String {
        let mut addresses: Vec<String> = self
            .notes
            .iter()
            .filter(|(start, end, _)| *start <= seconds && seconds < *end)
            .map(|(_, _, source)| {
                format!(
                    "{}:{}:{}:{}:{}",
                    source.part, source.staff, source.measure, source.voice, source.note
                )
            })
            .collect();
        addresses.dedup();
        serde_json::to_string(&addresses).unwrap_or_else(|_| "[]".to_owned())
    }
}

/// Load a bounded SF2/SF3 asset and return one deterministic preset-zone snapshot as JSON.
///
/// Zone metadata is provider-neutral; decoding, synthesis, and licensed sample ownership stay
/// with the host. `bank` and `program` select the preset whose materialized zones are returned.
#[cfg(feature = "soundfont")]
#[wasm_bindgen]
pub fn soundfont_preset_snapshot(
    data: &[u8],
    provider_version: &str,
    bank: u16,
    program: u16,
) -> Result<String, JsValue> {
    if data.len() > MAX_SOUNDFONT_BYTES {
        return Err(js_err(format!(
            "SoundFont exceeds limit: {} bytes",
            data.len()
        )));
    }
    let materialized = acorde_soundfont::load_materialized(data, provider_version)
        .map_err(|error| js_err(format!("SoundFont load failed: {error}")))?;
    let snapshot = materialized
        .snapshot_for_preset(bank, program)
        .map_err(|error| js_err(format!("SoundFont preset snapshot failed: {error}")))?;
    serde_json::to_string(&snapshot)
        .map_err(|error| js_err(format!("SoundFont snapshot serialization failed: {error}")))
}

/// Project scheduled playback events onto authored tablature positions.
///
/// The result contains string/fret assignments and explicit diagnostics for missing positions,
/// invalid strings, unavailable tuning, or pitch mismatches. No position is invented here.
#[wasm_bindgen]
pub fn project_tablature_performance(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::PlaybackOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let report = acorde_core::project_tablature_performance(&score, &options).map_err(js_err)?;
    serde_json::to_string(&report)
        .map_err(|e| js_err(format!("tablature projection serialization failed: {e}")))
}

/// Verify authored tablature through the canonical score JSON round-trip.
#[wasm_bindgen]
pub fn tablature_round_trip_report(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_core::tablature_round_trip_report(&score).map_err(js_err)?;
    serde_json::to_string(&report)
        .map_err(|e| js_err(format!("tablature round-trip serialization failed: {e}")))
}

/// Map `elapsed_secs` to a `PlaybackPosition` JSON object (`{measure_index, beat}`).
///
/// Returns JSON `null` when `elapsed_secs` is negative or past the end of the score.
/// Pass the same `options_json` used for `to_playback_events_ex` for consistency.
#[wasm_bindgen]
pub fn compute_playback_position(
    score_json: &str,
    options_json: &str,
    elapsed_secs: f64,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::PlaybackOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let pos = acorde_core::compute_playback_position(&score, &options, elapsed_secs);
    serde_json::to_string(&pos).map_err(|e| js_err(format!("position serialization failed: {e}")))
}

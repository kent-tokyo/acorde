//! Local MCP server over stdio (`acorde mcp --root <dir> [--allow-write]`).
//!
//! Inspection tools reuse the same parsing, validation, compatibility and SVG paths as the other
//! CLI subcommands. Every request path must resolve, after symlinks, inside a configured root.
//!
//! Editing is reviewed: a score is opened into an in-memory `ScoreEngine` session,
//! `preview_edit` returns the proposed diff and validation without changing it, and
//! `apply_edit` commits only that previewed, still-current, valid proposal. Undo/redo use the
//! engine's history. `write_score` is the only tool that touches disk: it needs
//! `--allow-write`, an explicit destination, never writes over the source, and refuses to
//! replace an existing file unless asked.

mod notes;

use acorde_core::{Command, Score, ScoreEngine};
use rmcp::{
    ErrorData, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Largest input file a tool will read.
pub(crate) const MAX_INPUT_BYTES: u64 = 64 * 1024 * 1024;
/// Largest serialized tool result returned to the client.
pub(crate) const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
/// Largest number of editing sessions held in memory at once.
pub(crate) const MAX_SESSIONS: usize = 8;
/// `Command` variants (serde `type` tags) exposed to MCP clients.
pub(crate) const EDIT_COMMANDS: &[&str] = &[
    "set_metadata",
    "set_tempo",
    "set_tempo_at_measure",
    "set_key_signature",
    "set_time_signature",
    "set_part_name",
    "set_dynamic",
    "transpose_staff_region",
    "add_measure",
    "delete_measure",
    "set_voice_notes",
    "add_note",
    "add_pitch",
    "set_duration",
    "delete_note",
    "toggle_tie",
    "toggle_slur",
    "toggle_articulation",
    "set_chord_symbol",
    "set_lyric",
    "set_clef",
    "set_barline",
    "set_rehearsal_mark",
    "batch",
];
/// Workflow hint sent to clients at initialization.
pub(crate) const INSTRUCTIONS: &str = "Acorde reads, checks and edits music scores (MusicXML, MIDI, ABC, MEI, MuseScore, …) inside the configured roots. To edit: open_session on a file, read_measures with the session_id to see notes as tokens (C4/4, [C4 E4 G4]/2~, r/8; indices are 0-based), preview_edit a command (set_voice_notes rewrites a voice of one measure from tokens; batch groups several commands), check the returned diff and validation, then apply_edit with the proposal_id. analyze_score, explain_passage and render_svg_preview also accept the session_id. compare_scores compares two files; explain_passage returns claims with their evidence notes, which render_svg_preview can highlight. write_score saves to a new file only when the server runs with --allow-write.";
/// Largest number of commands in one `batch`.
pub(crate) const MAX_BATCH_COMMANDS: usize = 256;
/// Largest number of notes `render_svg_preview` highlights.
pub(crate) const MAX_HIGHLIGHTS: usize = 2000;
/// Largest number of measures one `explain_passage` call covers.
pub(crate) const MAX_EXPLAIN_MEASURES: usize = 32;

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ScorePath {
    /// Score file path, relative to the first configured root or absolute inside any root.
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ComparePaths {
    /// Source score file path inside a configured root.
    pub source: String,
    /// Candidate score file path inside a configured root.
    pub candidate: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ExplainRequest {
    /// Score file path inside a configured root (or give session_id).
    pub path: Option<String>,
    /// Explain an editing session's current score instead of a file.
    pub session_id: Option<String>,
    /// First 0-based physical measure.
    pub start_measure: usize,
    /// Last 0-based physical measure, inclusive (default: start_measure; at most 32 measures).
    pub end_measure: Option<usize>,
    /// "all" (default), "harmony", "cadence", "key" (local key and modulation),
    /// "difficulty" or "similar" (repeated passages).
    pub focus: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct NoteRef {
    pub part: usize,
    pub staff: usize,
    pub measure: usize,
    pub voice: usize,
    pub note: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct RenderPreview {
    /// Score file path inside a configured root (or give session_id).
    pub path: Option<String>,
    /// Render an editing session's current score instead of a file.
    pub session_id: Option<String>,
    /// SVG width in pixels (clamped to 200–4000; default 900).
    pub width: Option<f32>,
    /// Staff-line spacing in pixels (clamped to 4–48; default 24).
    pub staff_size: Option<f32>,
    /// Measures per system (clamped to 1–16; default 4).
    pub measures_per_system: Option<usize>,
    /// Notes to box, for example the evidence of an explain_passage claim (at most 2000).
    pub highlights: Option<Vec<NoteRef>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ReadMeasures {
    /// Score file path inside a configured root (or give session_id).
    pub path: Option<String>,
    /// Read an editing session's current score instead of a file.
    pub session_id: Option<String>,
    /// First measure, 0-based (default 0).
    pub start_measure: Option<usize>,
    /// End measure, exclusive (default start + 8; at most 32 measures per call).
    pub end_measure: Option<usize>,
    /// Only this part (default all parts).
    pub part_index: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct AnalyzeRequest {
    /// Score file path inside a configured root (or give session_id).
    pub path: Option<String>,
    /// Analyze an editing session's current score instead of a file.
    pub session_id: Option<String>,
    /// "summary" (key estimates, chords, intervals; the default), "roman_numerals",
    /// "harmony" (chords, Roman numerals and local keys), "cadences" (phrase rule),
    /// "learned_cadences", "local_keys", "set_classes", "melody" or "voice_leading".
    pub kind: Option<String>,
    /// For roman_numerals: a fixed key such as "G major" or "f# minor" (default: estimated).
    pub key: Option<String>,
    /// For roman_numerals: prefer secondary-dominant readings (default false).
    pub secondary_dominants: Option<bool>,
    /// Analyze only these 0-based parts (default: all).
    pub parts: Option<Vec<usize>>,
    /// Analyze only these voice slots 0-3 (default: all).
    pub voices: Option<Vec<usize>>,
    /// First 0-based physical measure to analyze (default 0).
    pub start_measure: Option<usize>,
    /// Last 0-based physical measure to analyze, inclusive (default: the last).
    pub end_measure: Option<usize>,
    /// Analyze the chordified selection (music21 `chordify`) instead (default false).
    pub chordify: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct SessionRef {
    /// Session id returned by `open_session`.
    pub session_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct EditRequest {
    /// Session id returned by `open_session`.
    pub session_id: String,
    /// An Acorde `Command` as JSON, tagged by `type`. Allowed types and fields (indices are
    /// 0-based): set_metadata {title?, composer?, lyricist?, copyright?, work_number?,
    /// movement_title?}; set_tempo {bpm} (default tempo; a measure tempo mark takes precedence);
    /// set_tempo_at_measure {measure_index, bpm or null}; set_key_signature {fifths}; set_time_signature
    /// {numerator, denominator}; set_part_name {part_index, name, short_name}; set_dynamic
    /// {part_index, staff_index, measure_index, voice, note_index, dynamic: "P"|"F"|… or null};
    /// transpose_staff_region {part_index, staff_index, start_measure (inclusive), end_measure
    /// (exclusive), semitones, target: "written"|"concert" (concert needs the whole staff)};
    /// add_measure {after_index}; delete_measure {measure_index}.
    /// Note editing (use read_measures for indices, ids and current tokens): set_voice_notes
    /// {part_index, staff_index, measure_index, voice (0-3), notes: ["C4/4", "[E4 G4]/8.",
    /// "r/16", "D4/2~"]} replaces the whole voice of that measure (tokens are pitch/duration,
    /// dots and an optional ~ tie; durations 1 2 4 8 16 32 64 128; their sum must fill the
    /// bar; articulations, lyrics and dynamics of replaced notes are dropped); add_note
    /// {part_index, staff_index, measure_index, voice, position, pitch: "C#4" (omit for a
    /// rest), duration: "4"|"quarter", dot_count, is_rest}; add_pitch {…note address,
    /// note_index, pitch} adds a chord tone; set_duration {…note address, note_index, duration,
    /// dot_count}; delete_note {…note address, note_index (or note_id)}; toggle_tie and
    /// toggle_articulation {…note address, note_index, articulation: "Staccato"|"Accent"|
    /// "Tenuto"|"Fermata"|…}; toggle_slur {start, end: {part, staff, measure, voice, note}};
    /// set_chord_symbol {…note address, note_index, chord: {root: "F#", kind: "minor-seventh",
    /// bass: null} or null}; set_lyric {…note address, note_index, lyric: {text, syllabic:
    /// "single"|"begin"|"middle"|"end"} or null, verse?}; set_clef {part_index, staff_index,
    /// clef: "Treble"|"Bass"|"Alto"|…}; set_barline {measure_index, side: "left"|"right",
    /// barline: "Double"|"Final"|"RepeatStart"|"RepeatEnd"|…}; set_rehearsal_mark
    /// {measure_index, text or null}. A "note address" is part_index, staff_index,
    /// measure_index, voice. batch {commands: [...], label?} applies several of these as one
    /// reviewed, undoable step; later commands see the effect of earlier ones.
    pub command: Value,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ApplyRequest {
    /// Session id returned by `open_session`.
    pub session_id: String,
    /// Proposal id returned by the latest `preview_edit` for this session.
    pub proposal_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct WriteRequest {
    /// Session id returned by `open_session`.
    pub session_id: String,
    /// Destination path inside a configured root; its extension selects the format (.musicxml,
    /// .mid, .abc, .mei, .mscx, .mscz). It must not be the session's source file.
    pub output: String,
    /// Replace an existing destination file (never the source). Default false.
    pub overwrite: Option<bool>,
}

struct Proposal {
    id: String,
    version: u64,
    valid: bool,
    command: Command,
}

struct Session {
    source: PathBuf,
    original: Score,
    engine: ScoreEngine,
    proposal: Option<Proposal>,
}

#[derive(Default)]
struct Sessions {
    next_id: u64,
    open: HashMap<String, Session>,
}

#[derive(Clone)]
pub(crate) struct AcordeMcp {
    roots: Vec<PathBuf>,
    allow_write: bool,
    sessions: Arc<Mutex<Sessions>>,
    tool_router: ToolRouter<Self>,
}

impl AcordeMcp {
    pub(crate) fn new(roots: &[PathBuf], allow_write: bool) -> Result<Self, String> {
        if roots.is_empty() {
            return Err("acorde mcp requires at least one --root directory".into());
        }
        let roots = roots
            .iter()
            .map(|root| {
                let canonical = root
                    .canonicalize()
                    .map_err(|e| format!("cannot resolve root '{}': {e}", root.display()))?;
                if canonical.is_dir() {
                    Ok(canonical)
                } else {
                    Err(format!("root '{}' is not a directory", root.display()))
                }
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self {
            roots,
            allow_write,
            sessions: Arc::default(),
            tool_router: Self::tool_router() + Self::edit_router(),
        })
    }

    /// Resolves a request path to a canonical regular file inside a configured root.
    // ponytail: check-then-read, so a symlink swapped between the check and the read can escape
    // the root; acceptable for a local single-user server, open files via cap-std if that changes.
    pub(crate) fn resolve(&self, requested: &str) -> Result<PathBuf, String> {
        let requested = Path::new(requested);
        let joined = if requested.is_absolute() {
            requested.to_path_buf()
        } else {
            self.roots[0].join(requested)
        };
        let canonical = joined.canonicalize().map_err(|_| {
            format!(
                "'{}' does not exist or is not readable",
                requested.display()
            )
        })?;
        if !self.roots.iter().any(|root| canonical.starts_with(root)) {
            return Err(format!(
                "'{}' is outside the configured roots",
                requested.display()
            ));
        }
        let metadata = std::fs::metadata(&canonical)
            .map_err(|e| format!("cannot inspect '{}': {e}", requested.display()))?;
        if !metadata.is_file() {
            return Err(format!("'{}' is not a regular file", requested.display()));
        }
        if metadata.len() > MAX_INPUT_BYTES {
            return Err(format!(
                "'{}' is {} bytes; the limit is {MAX_INPUT_BYTES}",
                requested.display(),
                metadata.len()
            ));
        }
        Ok(canonical)
    }

    pub(crate) fn score_info(&self, path: &str) -> Result<Value, String> {
        let score = super::parse_score(&self.resolve(path)?)?;
        let ts = &score.settings.time_signature;
        Ok(json!({
            "title": score.metadata.title,
            "composer": score.metadata.composer,
            "tempo_bpm": score.settings.tempo_bpm,
            "time_signature": { "numerator": ts.numerator, "denominator": ts.denominator },
            "statistics": score.statistics(),
        }))
    }

    pub(crate) fn validate(&self, path: &str) -> Result<Value, String> {
        let score = super::parse_score(&self.resolve(path)?)?;
        to_value(&acorde_core::validate(&score))
    }

    pub(crate) fn import_report(&self, path: &str) -> Result<Value, String> {
        let report = super::parse_report(&self.resolve(path)?)?;
        Ok(json!({
            "schema_version": report.schema_version,
            "format": report.format,
            "warning_count": report.warning_count(),
            "error_count": report.error_count(),
            "loss_count": report.loss_count(),
            "diagnostics": report.diagnostics,
            "renderer_issues": acorde_render_svg::render_preflight(&report.score),
        }))
    }

    pub(crate) fn compatibility(&self, source: &str, candidate: &str) -> Result<Value, String> {
        let report =
            super::build_compatibility_report(&self.resolve(source)?, &self.resolve(candidate)?)?;
        to_value(&report)
    }

    pub(crate) fn explain_passage(&self, request: &ExplainRequest) -> Result<Value, String> {
        use acorde_analysis::EvidenceFocus;
        let score = self.load_score(request.path.as_deref(), request.session_id.as_deref())?;
        let focus: EvidenceFocus = match &request.focus {
            Some(name) => serde_json::from_value(Value::String(name.clone()))
                .map_err(|_| format!("unknown focus '{name}'"))?,
            None => EvidenceFocus::All,
        };
        let end = request.end_measure.unwrap_or(request.start_measure);
        if end.saturating_sub(request.start_measure) >= MAX_EXPLAIN_MEASURES {
            return Err(format!("at most {MAX_EXPLAIN_MEASURES} measures per call"));
        }
        let claims = acorde_analysis::explain_passage(&score, request.start_measure, end, focus)
            .map_err(|error| error.to_string())?;
        Ok(json!({ "claims": claims }))
    }

    pub(crate) fn compare_scores(&self, source: &str, candidate: &str) -> Result<Value, String> {
        let (source, candidate) = (self.resolve(source)?, self.resolve(candidate)?);
        let distance = acorde_core::score_distance(
            &super::parse_score(&source)?,
            &super::parse_score(&candidate)?,
        )
        .map_err(|error| error.to_string())?;
        let report = crate::build_quality_report(&source, Some(&candidate), None)?;
        Ok(json!({ "distance": distance, "quality": report.quality }))
    }

    /// Loads the score named by exactly one of a file path or an editing session.
    fn load_score(&self, path: Option<&str>, session_id: Option<&str>) -> Result<Score, String> {
        match (path, session_id) {
            (Some(path), None) => super::parse_score(&self.resolve(path)?),
            (None, Some(id)) => {
                self.with_session(id, |session, _| Ok(session.engine.score.clone()))
            }
            _ => Err("give exactly one of path or session_id".into()),
        }
    }

    pub(crate) fn read_measures(&self, request: &ReadMeasures) -> Result<Value, String> {
        let score = self.load_score(request.path.as_deref(), request.session_id.as_deref())?;
        notes::read_measures(
            &score,
            request.start_measure.unwrap_or(0),
            request.end_measure,
            request.part_index,
        )
    }

    pub(crate) fn analyze(&self, request: &AnalyzeRequest) -> Result<Value, String> {
        use acorde_analysis::{RomanKeySource, SpelledKey};
        let score = self.load_score(request.path.as_deref(), request.session_id.as_deref())?;
        let mut selection = acorde_analysis::ScoreSelection::new();
        if let Some(parts) = &request.parts {
            selection = selection.with_parts(parts.iter().copied());
        }
        if let Some(voices) = &request.voices {
            selection = selection.with_voices(voices.iter().copied());
        }
        if request.start_measure.is_some() || request.end_measure.is_some() {
            let last = score
                .parts
                .iter()
                .flat_map(|part| &part.staves)
                .map(|staff| staff.measures.len())
                .max()
                .unwrap_or(0)
                .saturating_sub(1);
            selection = selection.with_measures(
                request.start_measure.unwrap_or(0),
                request.end_measure.unwrap_or(last),
            );
        }
        let selected =
            acorde_analysis::select_score(&score, &selection).map_err(|error| error.to_string())?;
        let score = if request.chordify.unwrap_or(false) {
            acorde_analysis::chordify_score(&selected)
        } else {
            selected
        };
        match request.kind.as_deref().unwrap_or("summary") {
            "summary" => to_value(&crate::analyze_commands::analyze_summary(&score)),
            "roman_numerals" => {
                let source = match &request.key {
                    Some(name) => RomanKeySource::Fixed(
                        SpelledKey::parse(name)
                            .ok_or_else(|| format!("unrecognized key name: {name}"))?,
                    ),
                    None => RomanKeySource::Global,
                };
                Ok(json!({
                    "roman_numerals": acorde_analysis::analyze_roman_numerals(
                        &score,
                        &source,
                        request.secondary_dominants.unwrap_or(false),
                    ),
                }))
            }
            "harmony" => Ok(crate::harmony_report(&score)),
            "cadences" => Ok(json!({
                "phrase_cadences": acorde_analysis::analyze_phrase_cadences(&score),
            })),
            #[cfg(feature = "learned-models")]
            "learned_cadences" => Ok(json!({
                "learned_cadences": acorde_analysis::analyze_learned_cadences(&score),
            })),
            #[cfg(not(feature = "learned-models"))]
            "learned_cadences" => Err(crate::NO_LEARNED_MODELS.to_string()),
            "local_keys" => Ok(json!({
                "local_keys": acorde_analysis::estimate_local_key_regions(&score),
            })),
            "set_classes" => Ok(json!({
                "set_classes": acorde_analysis::analyze_set_classes(&score),
            })),
            "melody" => Ok(json!({ "melody": acorde_analysis::analyze_melody(&score) })),
            "voice_leading" => Ok(json!({
                "voice_leading": acorde_analysis::analyze_voice_leading_quartets(&score),
            })),
            other => Err(format!(
                "unknown analysis kind '{other}'; use summary, roman_numerals, cadences, \
                 learned_cadences, local_keys, set_classes, melody, voice_leading or harmony"
            )),
        }
    }

    pub(crate) fn svg_preview(&self, request: &RenderPreview) -> Result<Value, String> {
        let score = self.load_score(request.path.as_deref(), request.session_id.as_deref())?;
        let options = acorde_render_svg::SvgRenderOptions {
            width: request.width.unwrap_or(900.0).clamp(200.0, 4000.0),
            staff_size: request.staff_size.unwrap_or(24.0).clamp(4.0, 48.0),
            measures_per_system: request.measures_per_system.unwrap_or(4).clamp(1, 16),
            interactive: false,
        };
        let highlights = request.highlights.as_deref().unwrap_or_default();
        if highlights.len() > MAX_HIGHLIGHTS {
            return Err(format!("at most {MAX_HIGHLIGHTS} highlights"));
        }
        let highlights: Vec<_> = highlights
            .iter()
            .map(|h| {
                acorde_render_svg::Highlight::new(
                    acorde_core::NoteAddr {
                        part: h.part,
                        staff: h.staff,
                        measure: h.measure,
                        voice: h.voice,
                        note: h.note,
                    },
                    Default::default(),
                )
            })
            .collect();
        let svg = acorde_render_svg::render_svg_with_highlights(&score, &options, &highlights)
            .map_err(|e| format!("SVG rendering failed: {e}"))?;
        Ok(json!({
            "width": options.width,
            "staff_size": options.staff_size,
            "measures_per_system": options.measures_per_system,
            "svg_byte_count": svg.len(),
            "svg": svg,
        }))
    }
}

impl AcordeMcp {
    fn with_session<T>(
        &self,
        session_id: &str,
        f: impl FnOnce(&mut Session, &mut u64) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| "session state is unavailable".to_string())?;
        let Sessions { next_id, open } = &mut *sessions;
        let session = open
            .get_mut(session_id)
            .ok_or_else(|| format!("unknown session '{session_id}'"))?;
        f(session, next_id)
    }

    pub(crate) fn open_session(&self, path: &str) -> Result<Value, String> {
        let source = self.resolve(path)?;
        let import = super::parse_report(&source)?;
        let mut engine = ScoreEngine::new();
        engine
            .try_replace_score(import.score.clone())
            .map_err(|e| {
                format!("'{path}' cannot be edited: {e}; see validate_score for the errors")
            })?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| "session state is unavailable".to_string())?;
        if sessions.open.len() >= MAX_SESSIONS {
            return Err(format!(
                "{MAX_SESSIONS} sessions are open; close one with close_session first"
            ));
        }
        sessions.next_id += 1;
        let session_id = format!("s{}", sessions.next_id);
        let statistics = import.score.statistics();
        sessions.open.insert(
            session_id.clone(),
            Session {
                source,
                original: import.score,
                engine,
                proposal: None,
            },
        );
        Ok(json!({
            "session_id": session_id,
            "format": import.format,
            "import_loss_count": import.diagnostics.iter().filter(|d| d.is_loss()).count(),
            "statistics": statistics,
            "edit_commands": EDIT_COMMANDS,
        }))
    }

    pub(crate) fn close_session(&self, session_id: &str) -> Result<Value, String> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| "session state is unavailable".to_string())?;
        sessions
            .open
            .remove(session_id)
            .ok_or_else(|| format!("unknown session '{session_id}'"))?;
        Ok(json!({ "session_id": session_id, "closed": true }))
    }

    pub(crate) fn preview_edit(&self, session_id: &str, command: Value) -> Result<Value, String> {
        self.with_session(session_id, |session, next_id| {
            let command = build_command(command, &session.engine.score)?;
            let mut trial = ScoreEngine::new();
            trial.replace_score(session.engine.score.clone());
            trial
                .apply(command.clone())
                .map_err(|e| format!("command rejected: {e}"))?;
            let validation = acorde_core::validate(&trial.score);
            *next_id += 1;
            let proposal_id = format!("p{next_id}");
            let result = json!({
                "session_id": session_id,
                "proposal_id": proposal_id,
                "applied": false,
                "valid": validation.is_valid(),
                "changes": acorde_core::diff(&session.engine.score, &trial.score),
                "validation": validation,
            });
            session.proposal = Some(Proposal {
                id: proposal_id,
                version: session.engine.version,
                valid: validation.is_valid(),
                command,
            });
            Ok(result)
        })
    }

    pub(crate) fn apply_edit(&self, session_id: &str, proposal_id: &str) -> Result<Value, String> {
        self.with_session(session_id, |session, _| {
            match &session.proposal {
                Some(p) if p.id == proposal_id => {}
                _ => {
                    return Err(format!(
                        "'{proposal_id}' is not the current proposal; call preview_edit again"
                    ));
                }
            }
            let Some(proposal) = session.proposal.take() else {
                return Err("no current proposal".into());
            };
            if proposal.version != session.engine.version {
                return Err("the score changed after the preview; call preview_edit again".into());
            }
            if !proposal.valid {
                return Err("the proposal fails validation and was not applied".into());
            }
            let before = session.engine.score.clone();
            session
                .engine
                .apply(proposal.command)
                .map_err(|e| format!("command rejected: {e}"))?;
            let mut outcome = edit_outcome(session_id, &before, session);
            outcome["applied"] = json!(true);
            Ok(outcome)
        })
    }

    pub(crate) fn undo(&self, session_id: &str, redo: bool) -> Result<Value, String> {
        self.with_session(session_id, |session, _| {
            let before = session.engine.score.clone();
            let step = if redo {
                session.engine.redo()
            } else {
                session.engine.undo()
            };
            step.map_err(|e| format!("nothing to {}: {e}", if redo { "redo" } else { "undo" }))?;
            session.proposal = None;
            Ok(edit_outcome(session_id, &before, session))
        })
    }

    pub(crate) fn session_diff(&self, session_id: &str) -> Result<Value, String> {
        self.with_session(session_id, |session, _| {
            Ok(edit_outcome(session_id, &session.original.clone(), session))
        })
    }

    pub(crate) fn write_score(&self, request: &WriteRequest) -> Result<Value, String> {
        if !self.allow_write {
            return Err("writing is disabled; start the server with --allow-write".into());
        }
        let target = self.resolve_output(&request.output, request.overwrite.unwrap_or(false))?;
        self.with_session(&request.session_id, |session, _| {
            if target == session.source {
                return Err("refusing to overwrite the session's source file".into());
            }
            let validation = acorde_core::validate(&session.engine.score);
            if !validation.is_valid() {
                return Err(format!(
                    "the edited score has {} validation error(s); nothing was written",
                    validation.errors.len()
                ));
            }
            to_value(&super::export_report(&session.engine.score, &target)?)
        })
    }

    /// Resolves a destination inside a configured root. An existing destination is accepted only
    /// as a regular file and only with `overwrite`; the returned path is canonical when it exists.
    fn resolve_output(&self, requested: &str, overwrite: bool) -> Result<PathBuf, String> {
        let requested = Path::new(requested);
        let joined = if requested.is_absolute() {
            requested.to_path_buf()
        } else {
            self.roots[0].join(requested)
        };
        let (Some(parent), Some(name)) = (joined.parent(), joined.file_name()) else {
            return Err(format!("'{}' is not a file path", requested.display()));
        };
        let parent = parent
            .canonicalize()
            .map_err(|_| format!("the directory of '{}' does not exist", requested.display()))?;
        if !self.roots.iter().any(|root| parent.starts_with(root)) {
            return Err(format!(
                "'{}' is outside the configured roots",
                requested.display()
            ));
        }
        let target = parent.join(name);
        match std::fs::symlink_metadata(&target) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(target),
            Err(e) => Err(format!("cannot inspect '{}': {e}", requested.display())),
            Ok(meta) if !meta.is_file() => Err(format!(
                "'{}' exists and is not a regular file",
                requested.display()
            )),
            Ok(_) if !overwrite => Err(format!(
                "'{}' already exists; pass overwrite: true to replace it",
                requested.display()
            )),
            Ok(_) => target
                .canonicalize()
                .map_err(|e| format!("cannot resolve '{}': {e}", requested.display())),
        }
    }
}

/// Turns an exposed MCP command into an engine `Command`, resolved against `score`: pitch and
/// duration shorthands are expanded, `delete_note` may name a note by index,
/// `set_voice_notes` becomes a voice paste, and `batch` resolves each step against the score
/// left by the steps before it.
fn build_command(mut command: Value, score: &Score) -> Result<Command, String> {
    let kind = command
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if !EDIT_COMMANDS.contains(&kind.as_str()) {
        return Err(format!(
            "command type '{kind}' is not exposed; allowed: {}",
            EDIT_COMMANDS.join(", ")
        ));
    }
    let invalid = |e: &dyn std::fmt::Display| format!("invalid {kind} command: {e}");
    match kind.as_str() {
        "batch" => {
            let steps = command
                .get("commands")
                .and_then(Value::as_array)
                .ok_or_else(|| invalid(&"missing commands array"))?;
            if steps.is_empty() || steps.len() > MAX_BATCH_COMMANDS {
                return Err(invalid(&format!(
                    "a batch holds 1 to {MAX_BATCH_COMMANDS} commands"
                )));
            }
            let mut trial = ScoreEngine::new();
            trial.replace_score(score.clone());
            let mut built = Vec::with_capacity(steps.len());
            for (i, step) in steps.iter().enumerate() {
                if step.get("type").and_then(Value::as_str) == Some("batch") {
                    return Err(invalid(&format!("commands[{i}]: batches cannot be nested")));
                }
                let step = build_command(step.clone(), &trial.score)
                    .map_err(|e| format!("commands[{i}]: {e}"))?;
                trial
                    .apply(step.clone())
                    .map_err(|e| format!("commands[{i}] rejected: {e}"))?;
                built.push(to_value(&step)?);
            }
            let label = command.get("label").cloned().unwrap_or(Value::Null);
            serde_json::from_value(json!({ "type": "batch", "commands": built, "label": label }))
                .map_err(|e| invalid(&e))
        }
        "set_voice_notes" => {
            let index = |field: &str| {
                command
                    .get(field)
                    .and_then(Value::as_u64)
                    .map(|v| v as usize)
                    .ok_or_else(|| invalid(&format!("missing {field}")))
            };
            let (part, staff, measure, voice) = (
                index("part_index")?,
                index("staff_index")?,
                index("measure_index")?,
                index("voice")?,
            );
            if voice >= 4 {
                return Err(invalid(&"voice must be 0-3"));
            }
            let tokens = command
                .get("notes")
                .and_then(Value::as_array)
                .ok_or_else(|| invalid(&"missing notes array of tokens such as \"C4/4\""))?;
            let mut notes = tokens
                .iter()
                .map(|t| {
                    t.as_str()
                        .ok_or_else(|| "each note must be a token string".to_string())
                        .and_then(notes::parse_note_token)
                })
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| invalid(&e))?;
            notes::link_ties(&mut notes);
            let previous = measure.checked_sub(1).and_then(|m| {
                score
                    .parts
                    .get(part)?
                    .staves
                    .get(staff)?
                    .measures
                    .get(m)?
                    .voices[voice]
                    .last()
            });
            if let (Some(prev), Some(first)) = (previous, notes.first_mut())
                && prev.tie_start
                && !first.is_rest
                && prev.pitches == first.pitches
            {
                first.tie_end = true;
            }
            serde_json::from_value(json!({
                "type": "paste_voice",
                "part_index": part,
                "staff_index": staff,
                "measure_index": measure,
                "voice_index": voice,
                "notes": to_value(&notes)?,
            }))
            .map_err(|e| invalid(&e))
        }
        _ => {
            let Some(fields) = command.as_object_mut() else {
                return Err(invalid(&"expected an object"));
            };
            if let Some(Value::String(text)) = fields.get("pitch") {
                let pitch = notes::parse_pitch(text).map_err(|e| invalid(&e))?;
                fields.insert("pitch".into(), to_value(&pitch)?);
            }
            if let Some(Value::String(text)) = fields.get("duration")
                && let Ok(duration) = notes::parse_duration(text)
            {
                fields.insert("duration".into(), to_value(&duration)?);
            }
            if kind == "add_note" {
                fields.entry("dot_count").or_insert(json!(0));
                let rest = fields.get("pitch").is_none_or(Value::is_null);
                fields.entry("is_rest").or_insert(json!(rest));
            }
            if kind == "set_duration" {
                fields.entry("dot_count").or_insert(json!(0));
            }
            if kind == "delete_note" && !fields.contains_key("note_id") {
                let at = |field: &str| {
                    fields
                        .get(field)
                        .and_then(Value::as_u64)
                        .map(|v| v as usize)
                };
                let id = (|| {
                    let voice = &score
                        .parts
                        .get(at("part_index")?)?
                        .staves
                        .get(at("staff_index")?)?
                        .measures
                        .get(at("measure_index")?)?
                        .voices;
                    Some(voice.get(at("voice")?)?.get(at("note_index")?)?.id.clone())
                })()
                .ok_or_else(|| invalid(&"no note at that address; give note_index or note_id"))?;
                fields.insert("note_id".into(), json!(id));
            }
            serde_json::from_value(command).map_err(|e| invalid(&e))
        }
    }
}

fn edit_outcome(session_id: &str, before: &Score, session: &Session) -> Value {
    let engine = &session.engine;
    json!({
        "session_id": session_id,
        "version": engine.version,
        "changes": acorde_core::diff(before, &engine.score),
        "validation": acorde_core::validate(&engine.score),
        "undo_label": engine.undo_label(),
        "redo_label": engine.redo_label(),
    })
}

fn to_value(value: &impl serde::Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| format!("result serialization failed: {e}"))
}

/// Converts a tool outcome into an MCP result: domain failures become `isError` results the
/// client can show, and oversized results are refused rather than truncated.
fn respond(result: Result<Value, String>) -> CallToolResult {
    match result {
        Ok(value) => {
            let result = CallToolResult::structured(value);
            // Measured on the whole result: structured content is also mirrored as text.
            let size = serde_json::to_string(&result).map_or(usize::MAX, |json| json.len());
            if size > MAX_RESPONSE_BYTES {
                CallToolResult::error(vec![ContentBlock::text(format!(
                    "result is {size} bytes; the limit is {MAX_RESPONSE_BYTES}"
                ))])
            } else {
                result
            }
        }
        Err(message) => CallToolResult::error(vec![ContentBlock::text(message)]),
    }
}

// ponytail: tools run inline on a current-thread runtime, so one slow parse delays the next
// request; move parsing to spawn_blocking if clients need concurrent calls.
#[tool_router(router = tool_router)]
impl AcordeMcp {
    #[tool(
        name = "score_info",
        description = "Read a score file and return its title, composer, tempo, time signature and note/measure statistics.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tool_score_info(
        &self,
        Parameters(p): Parameters<ScorePath>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.score_info(&p.path)))
    }

    #[tool(
        name = "validate_score",
        description = "Run Acorde's structural validation on a score file and return its errors and warnings with part/staff/measure indices.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tool_validate(
        &self,
        Parameters(p): Parameters<ScorePath>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.validate(&p.path)))
    }

    #[tool(
        name = "import_report",
        description = "Import a score file and return format, warning/error/loss counts, located import diagnostics and SVG renderer preflight issues. The score itself is not returned.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tool_import_report(
        &self,
        Parameters(p): Parameters<ScorePath>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.import_report(&p.path)))
    }

    #[tool(
        name = "compatibility_report",
        description = "Compare two score files (for example a source and its re-export) and return semantic differences, analysis changes and import loss counts, as `acorde compatibility-report` does.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tool_compatibility(
        &self,
        Parameters(p): Parameters<ComparePaths>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.compatibility(&p.source, &p.candidate)))
    }

    #[tool(
        name = "render_svg_preview",
        description = "Render a score file, or an editing session's current score (session_id), to SVG and return the SVG text inline. Nothing is written to disk.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tool_svg_preview(
        &self,
        Parameters(p): Parameters<RenderPreview>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.svg_preview(&p)))
    }

    #[tool(
        name = "read_measures",
        description = "Read the notes of a measure range (default 8, at most 32 measures) from a score file or an editing session, measure by measure and voice by voice, as compact tokens such as C4/4, [C4 E4 G4]/2~ or r/8 (the same tokens set_voice_notes accepts), with note indices, ids, dynamics, articulations, lyrics and chord symbols.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tool_read_measures(
        &self,
        Parameters(p): Parameters<ReadMeasures>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.read_measures(&p)))
    }

    #[tool(
        name = "analyze_score",
        description = "Analyze a score file or an editing session's current score, or a selection of it (parts, voices, start_measure..end_measure, optionally chordified): kind summary (key estimates, chords, intervals), roman_numerals (optionally in a fixed key), harmony (chords, inversions, local keys and Roman numerals from a learned model; prefer this for reading harmony), cadences, learned_cadences, local_keys, set_classes, melody or voice_leading.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tool_analyze(
        &self,
        Parameters(p): Parameters<AnalyzeRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.analyze(&p)))
    }

    #[tool(
        name = "explain_passage",
        description = "Claims about measures start_measure..end_measure (0-based, inclusive, at most 32): harmony, cadences, local key and modulation, difficulty measurements and repeated passages. Each claim has its method, how certain it is (a probability, a correlation, a fixed rule or a measurement; do not present the others as probabilities) and the evidence notes. State only what the claims support, cite their bar numbers, and pass evidence to render_svg_preview highlights to show it.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tool_explain_passage(
        &self,
        Parameters(p): Parameters<ExplainRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.explain_passage(&p)))
    }

    #[tool(
        name = "compare_scores",
        description = "Compare two score files such as an original and an arrangement or conversion: aligned bars, changed notes, time and edit distance, a 0-100 similarity, and separately how much notation and symbolic playback were kept. It reports what changed, not why.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tool_compare_scores(
        &self,
        Parameters(p): Parameters<ComparePaths>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.compare_scores(&p.source, &p.candidate)))
    }
}

#[tool_router(router = edit_router, vis = "pub(crate)")]
impl AcordeMcp {
    #[tool(
        name = "open_session",
        description = "Import a score file into an in-memory editing session. The file is not changed. Returns a session_id, statistics and the exposed edit command types.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tool_open_session(
        &self,
        Parameters(p): Parameters<ScorePath>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.open_session(&p.path)))
    }

    #[tool(
        name = "preview_edit",
        description = "Propose one edit command for a session. Returns the semantic diff and validation of the result and a proposal_id; the session score is not changed until apply_edit.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tool_preview_edit(
        &self,
        Parameters(p): Parameters<EditRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.preview_edit(&p.session_id, p.command)))
    }

    #[tool(
        name = "apply_edit",
        description = "Apply the latest previewed proposal to the session's in-memory score. Refused if the proposal is stale, superseded or fails validation. Undoable with undo_edit.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn tool_apply_edit(
        &self,
        Parameters(p): Parameters<ApplyRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.apply_edit(&p.session_id, &p.proposal_id)))
    }

    #[tool(
        name = "undo_edit",
        description = "Undo the last applied edit in a session and return the resulting diff.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn tool_undo(
        &self,
        Parameters(p): Parameters<SessionRef>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.undo(&p.session_id, false)))
    }

    #[tool(
        name = "redo_edit",
        description = "Redo the last undone edit in a session and return the resulting diff.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn tool_redo(
        &self,
        Parameters(p): Parameters<SessionRef>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.undo(&p.session_id, true)))
    }

    #[tool(
        name = "session_diff",
        description = "Return the cumulative semantic diff between the opened file and the session's current score, with validation and undo/redo labels.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tool_session_diff(
        &self,
        Parameters(p): Parameters<SessionRef>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.session_diff(&p.session_id)))
    }

    #[tool(
        name = "write_score",
        description = "Export the session's validated score to an explicit destination inside a root and return the export loss report. Requires --allow-write; never writes over the source file; replaces an existing destination only with overwrite: true.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn tool_write_score(
        &self,
        Parameters(p): Parameters<WriteRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.write_score(&p)))
    }

    #[tool(
        name = "close_session",
        description = "Discard an editing session and its unsaved edits.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn tool_close_session(
        &self,
        Parameters(p): Parameters<SessionRef>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(respond(self.close_session(&p.session_id)))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for AcordeMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("acorde", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}

pub(crate) fn serve(roots: &[PathBuf], allow_write: bool) -> Result<(), String> {
    let server = AcordeMcp::new(roots, allow_write)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("cannot start MCP runtime: {e}"))?;
    runtime.block_on(async move {
        let service = server
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|e| format!("MCP initialization failed: {e}"))?;
        service
            .waiting()
            .await
            .map_err(|e| format!("MCP server stopped: {e}"))?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(allow_write: bool) -> (AcordeMcp, PathBuf) {
        // Tests run in parallel: each needs its own root, or one copies the fixture over a
        // file another is reading, which Windows refuses.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "acorde-mcp-unit-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).expect("root");
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
        std::fs::copy(
            fixtures.join("simple.musicxml"),
            root.join("simple.musicxml"),
        )
        .expect("fixture");
        (
            AcordeMcp::new(std::slice::from_ref(&root), allow_write).expect("server"),
            root,
        )
    }

    fn request<T: serde::de::DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).expect("request")
    }

    #[test]
    fn roots_and_requested_paths_are_checked() {
        assert!(AcordeMcp::new(&[], false).is_err());
        let (server, root) = server(false);
        let file = root.join("simple.musicxml");
        let error = AcordeMcp::new(std::slice::from_ref(&file), false)
            .err()
            .expect("a file is not a root");
        assert!(error.contains("is not a directory"), "{error}");
        assert!(server.resolve("missing.xml").is_err());
        assert!(
            server
                .resolve(".")
                .unwrap_err()
                .contains("not a regular file")
        );
        assert!(
            server
                .resolve("/etc/hostname")
                .is_err_and(|e| e.contains("outside") || e.contains("does not exist"))
        );
    }

    #[test]
    fn every_analysis_kind_answers_and_bad_ones_are_named() {
        let (server, _) = server(false);
        for kind in [
            "summary",
            "roman_numerals",
            "harmony",
            "cadences",
            "local_keys",
            "set_classes",
            "melody",
            "voice_leading",
        ] {
            let result = server.analyze(&request(json!({
                "path": "simple.musicxml", "kind": kind, "start_measure": 0, "chordify": true,
                "parts": [0], "voices": [0]
            })));
            assert!(result.is_ok(), "{kind}: {result:?}");
        }
        let error = server
            .analyze(&request(
                json!({ "path": "simple.musicxml", "kind": "tea_leaves" }),
            ))
            .unwrap_err();
        assert!(error.contains("unknown analysis kind"), "{error}");
        let error = server
            .analyze(&request(json!({
                "path": "simple.musicxml", "kind": "roman_numerals", "key": "H major"
            })))
            .unwrap_err();
        assert!(error.contains("unrecognized key"), "{error}");
        let preview = server
            .svg_preview(&request(json!({ "path": "simple.musicxml", "width": 1e9 })))
            .expect("svg");
        assert_eq!(preview["width"], 4000.0);
    }

    #[test]
    fn sessions_refuse_stale_unknown_and_malformed_edits() {
        let (server, _) = server(true);
        let opened = server.open_session("simple.musicxml").expect("session");
        let id = opened["session_id"].as_str().expect("id").to_string();
        assert!(server.close_session("nope").is_err());
        assert!(
            server
                .undo(&id, false)
                .unwrap_err()
                .contains("nothing to undo")
        );
        assert!(
            server
                .undo(&id, true)
                .unwrap_err()
                .contains("nothing to redo")
        );
        assert!(
            server
                .apply_edit(&id, "p99")
                .unwrap_err()
                .contains("not the current proposal")
        );
        let at = json!({
            "part_index": 0, "staff_index": 0, "measure_index": 0, "voice": 0
        });
        let edit = |extra: Value| {
            let mut command = at.clone();
            for (key, value) in extra.as_object().expect("object") {
                command[key] = value.clone();
            }
            server.preview_edit(&id, command)
        };
        for (extra, expected) in [
            (json!({ "type": "explode" }), "not exposed"),
            (json!({ "type": "batch" }), "missing commands"),
            (json!({ "type": "batch", "commands": [] }), "a batch holds"),
            (
                json!({ "type": "batch", "commands": [{ "type": "batch" }] }),
                "cannot be nested",
            ),
            (
                json!({ "type": "set_voice_notes", "voice": 7 }),
                "voice must be 0-3",
            ),
            (json!({ "type": "set_voice_notes" }), "missing notes"),
            (
                json!({ "type": "set_voice_notes", "notes": [1] }),
                "token string",
            ),
            (
                json!({ "type": "delete_note", "note_index": 99 }),
                "no note",
            ),
        ] {
            let error = edit(extra).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
        let proposal = edit(json!({ "type": "set_voice_notes", "notes": ["C4/2~", "C4/2"] }))
            .expect("preview");
        let proposal_id = proposal["proposal_id"].as_str().expect("proposal");
        let applied = server.apply_edit(&id, proposal_id).expect("apply");
        assert_eq!(applied["applied"], true);
        assert!(server.session_diff(&id).is_ok());
        assert!(server.undo(&id, false).is_ok());
        assert!(server.undo(&id, true).is_ok());

        let write = |output: &str, overwrite: bool| {
            server.write_score(&request(json!({
                "session_id": id, "output": output, "overwrite": overwrite
            })))
        };
        assert!(
            write("simple.musicxml", true)
                .unwrap_err()
                .contains("source file")
        );
        assert!(write("out.musicxml", false).is_ok());
        assert!(
            write("out.musicxml", false)
                .unwrap_err()
                .contains("already exists")
        );
        assert!(write("out.musicxml", true).is_ok());
        assert!(write(".", true).is_err());
        assert!(
            write("no/such/dir.xml", false)
                .unwrap_err()
                .contains("does not exist")
        );
        let outside = std::env::temp_dir().join("x.musicxml");
        let outside = outside.to_str().expect("UTF-8 temp dir");
        assert!(write(outside, false).is_err_and(|e| e.contains("outside")));
        assert!(server.close_session(&id).is_ok());
        assert!(
            server
                .session_diff(&id)
                .unwrap_err()
                .contains("unknown session")
        );
    }

    #[test]
    fn writing_needs_permission_and_sessions_are_limited() {
        let (server, _) = server(false);
        let error = server
            .write_score(&request(json!({ "session_id": "s1", "output": "x.xml" })))
            .unwrap_err();
        assert!(error.contains("--allow-write"), "{error}");
        for _ in 0..MAX_SESSIONS {
            server.open_session("simple.musicxml").expect("session");
        }
        let error = server.open_session("simple.musicxml").unwrap_err();
        assert!(error.contains("sessions are open"), "{error}");
    }
}

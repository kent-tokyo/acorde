//! Python bindings for acorde, built with PyO3 and distributed on PyPI as `acorde-py`.
//!
//! The extension module is `acorde._acorde`; the pure-Python package `acorde` re-exports it.

use acorde_core::Score as CoreScore;
use pyo3::exceptions::{PyIOError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};
use serde::Serialize;

const MAX_OPTIONS_JSON_BYTES: usize = 64 * 1024;

pyo3::create_exception!(_acorde, AcordeError, pyo3::exceptions::PyValueError);

fn err(message: impl std::fmt::Display) -> PyErr {
    AcordeError::new_err(message.to_string())
}

/// Convert a serializable Rust value into plain Python objects (dict / list / str / int ...).
fn to_py<'py>(py: Python<'py>, value: &impl Serialize) -> PyResult<Bound<'py, PyAny>> {
    let text =
        serde_json::to_string(value).map_err(|e| err(format!("serialization failed: {e}")))?;
    py.import("json")?.call_method1("loads", (text,))
}

/// Turn an optional Python dict of options into a JSON object string.
fn options_json(py: Python<'_>, options: Option<&Bound<'_, PyDict>>) -> PyResult<String> {
    let Some(options) = options else {
        return Ok("{}".to_owned());
    };
    let text: String = py
        .import("json")?
        .call_method1("dumps", (options,))?
        .extract()?;
    if text.len() > MAX_OPTIONS_JSON_BYTES {
        return Err(PyValueError::new_err("options exceed 64 KiB"));
    }
    Ok(text)
}

fn render_svg_with(score: &CoreScore, options_json: &str) -> PyResult<String> {
    let value: serde_json::Value =
        serde_json::from_str(options_json).map_err(|e| err(format!("invalid options: {e}")))?;
    let staff_gap = value
        .get("staff_gap")
        .map(|v| serde_json::from_value::<f32>(v.clone()))
        .transpose()
        .map_err(|e| err(format!("invalid staff_gap: {e}")))?;
    let auto_beam = value
        .get("auto_beam_unmarked")
        .map(|v| serde_json::from_value::<bool>(v.clone()))
        .transpose()
        .map_err(|e| err(format!("invalid auto_beam_unmarked: {e}")))?
        .unwrap_or(false);
    let smufl_font = value
        .get("smufl_font")
        .map(|v| serde_json::from_value::<String>(v.clone()))
        .transpose()
        .map_err(|e| err(format!("invalid smufl_font: {e}")))?;
    let options: acorde_render_svg::SvgRenderOptions =
        serde_json::from_value(value).map_err(|e| err(format!("invalid options: {e}")))?;
    if staff_gap.is_none() && !auto_beam && smufl_font.is_none() {
        return acorde_render_svg::render_svg(score, &options).map_err(err);
    }
    let mut config = acorde_render_svg::SvgRenderConfig::new(options);
    if let Some(gap) = staff_gap {
        config = config.with_staff_gap(gap);
    }
    if auto_beam {
        config = config.with_auto_beams();
    }
    if let Some(family) = smufl_font {
        config = config.with_smufl_font(family);
    }
    acorde_render_svg::render_svg_with_config(score, &config).map_err(err)
}

/// A parsed music score.
///
/// Create one with a ``Score.from_*`` constructor or :func:`acorde.load`, then render,
/// convert, transpose or analyze it. Scores are immutable: editing methods return a new score.
#[pyclass(module = "acorde", frozen)]
#[derive(Clone)]
pub struct Score {
    inner: CoreScore,
}

impl Score {
    fn wrap(inner: CoreScore) -> Self {
        Self { inner }
    }

    fn validated(&self) -> PyResult<&CoreScore> {
        if acorde_core::validate(&self.inner).is_valid() {
            Ok(&self.inner)
        } else {
            Err(err(
                "score failed structural validation; see Score.validate()",
            ))
        }
    }
}

#[pymethods]
impl Score {
    // ── Import ────────────────────────────────────────────────────────────────

    /// Parse ABC notation text.
    #[staticmethod]
    fn from_abc(py: Python<'_>, text: &str) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_abc(text))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse an uncompressed MusicXML document.
    #[staticmethod]
    fn from_musicxml(py: Python<'_>, xml: &str) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_musicxml(xml))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse a compressed MusicXML (.mxl) archive.
    #[staticmethod]
    fn from_mxl(py: Python<'_>, data: &[u8]) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_mxl(data))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse a Capella `.capx` file.
    #[staticmethod]
    fn from_capx(py: Python<'_>, data: &[u8]) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_capx(data))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse a NoteWorthy Composer text file (`.nwctxt`).
    #[staticmethod]
    fn from_nwctxt(py: Python<'_>, data: &[u8]) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_nwctxt(data))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse a MuseData (CCARH) file.
    #[staticmethod]
    fn from_musedata(py: Python<'_>, data: &[u8]) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_musedata(data))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse a bagpipe tune (`.bww`).
    #[staticmethod]
    fn from_bww(py: Python<'_>, data: &[u8]) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_bww(data))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse a Standard MIDI File.
    #[staticmethod]
    fn from_midi(py: Python<'_>, data: &[u8]) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_midi(data))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse a MuseScore .mscz archive.
    #[staticmethod]
    fn from_mscz(py: Python<'_>, data: &[u8]) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_mscz(data))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse an uncompressed MuseScore .mscx document.
    #[staticmethod]
    fn from_mscx(py: Python<'_>, xml: &str) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_mscx(xml))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse the documented MEI subset.
    #[staticmethod]
    fn from_mei(py: Python<'_>, xml: &str) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_mei(xml))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse a Guitar Pro 3–8 file (.gp3/.gp4/.gp5/.gpx/.gp).
    #[staticmethod]
    fn from_gp(py: Python<'_>, data: &[u8]) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_gp(data))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse Humdrum ``**kern`` text (subset).
    #[staticmethod]
    fn from_kern(py: Python<'_>, text: &str) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_kern(text))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse Plaine & Easie code.
    #[staticmethod]
    fn from_pae(py: Python<'_>, text: &str) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_pae(text))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Parse an MNX document (experimental).
    #[staticmethod]
    fn from_mnx(py: Python<'_>, text: &str) -> PyResult<Self> {
        py.detach(|| acorde_io::parse_mnx(text))
            .map(Self::wrap)
            .map_err(err)
    }

    /// Load a score from acorde's JSON score model (as produced by :meth:`to_json`).
    #[staticmethod]
    fn from_json(json: &str) -> PyResult<Self> {
        serde_json::from_str(json)
            .map(Self::wrap)
            .map_err(|e| err(format!("invalid score JSON: {e}")))
    }

    // ── Export ────────────────────────────────────────────────────────────────

    /// Serialize to ABC notation.
    fn to_abc(&self) -> PyResult<String> {
        acorde_io::serialize_abc(&self.inner).map_err(err)
    }

    /// Serialize to uncompressed MusicXML.
    fn to_musicxml(&self) -> PyResult<String> {
        acorde_io::serialize_musicxml(&self.inner).map_err(err)
    }

    /// Serialize to a Standard MIDI File.
    fn to_midi<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let bytes = acorde_io::serialize_midi(&self.inner).map_err(err)?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// Serialize to a MuseScore .mscz archive.
    fn to_mscz<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let bytes = acorde_io::serialize_mscz(&self.inner).map_err(err)?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// Serialize to an uncompressed MuseScore .mscx document.
    fn to_mscx(&self) -> PyResult<String> {
        acorde_io::serialize_mscx(&self.inner).map_err(err)
    }

    /// Serialize to MEI.
    fn to_mei(&self) -> PyResult<String> {
        acorde_io::serialize_mei(&self.inner).map_err(err)
    }

    /// Serialize to a compressed MusicXML (.mxl) archive.
    fn to_mxl<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let bytes = acorde_io::serialize_mxl(&self.inner).map_err(err)?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// Serialize to MNX (experimental).
    fn to_mnx(&self) -> PyResult<String> {
        acorde_io::serialize_mnx(&self.inner).map_err(err)
    }

    /// Serialize to LilyPond source (.ly).
    fn to_lilypond(&self) -> PyResult<String> {
        acorde_io::serialize_lilypond(&self.inner).map_err(err)
    }

    /// Serialize to Humdrum ``**kern``.
    fn to_kern(&self) -> PyResult<String> {
        acorde_io::serialize_kern(&self.inner).map_err(err)
    }

    /// Serialize to acorde's JSON score model.
    fn to_json(&self) -> PyResult<String> {
        serde_json::to_string(&self.inner).map_err(|e| err(format!("serialization failed: {e}")))
    }

    /// Return the score model as plain Python objects (dicts and lists).
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner)
    }

    // ── Rendering ─────────────────────────────────────────────────────────────

    /// Render the whole score to an SVG string.
    ///
    /// ``options`` keys: ``width``, ``staff_size``, ``measures_per_system``, ``interactive``,
    /// ``staff_gap``, ``auto_beam_unmarked``, ``smufl_font``. All are optional.
    #[pyo3(signature = (options=None))]
    fn render_svg(&self, py: Python<'_>, options: Option<&Bound<'_, PyDict>>) -> PyResult<String> {
        let json = options_json(py, options)?;
        py.detach(|| render_svg_with(&self.inner, &json))
    }

    /// Render the first measures as a small single-system SVG preview.
    ///
    /// ``options`` keys: ``measures`` (default 4), ``width`` (480), ``staff_size``,
    /// ``measures_per_system``, ``show_title``, ``interactive``.
    #[pyo3(signature = (options=None))]
    fn render_preview_svg(
        &self,
        py: Python<'_>,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<String> {
        let json = options_json(py, options)?;
        let options: acorde_render_svg::PreviewOptions =
            serde_json::from_str(&json).map_err(|e| err(format!("invalid options: {e}")))?;
        py.detach(|| acorde_render_svg::render_preview_svg(&self.inner, &options))
            .map_err(err)
    }

    // ── Editing and inspection ────────────────────────────────────────────────

    /// Return a copy transposed by ``semitones`` (positive = up).
    fn transpose(&self, semitones: i8) -> PyResult<Self> {
        acorde_core::transpose_checked(&self.inner, semitones)
            .map(Self::wrap)
            .map_err(err)
    }

    /// Structural validation report: ``{"errors": [...], "warnings": [...]}``.
    fn validate<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &acorde_core::validate(&self.inner))
    }

    /// Whether the score passes structural validation.
    fn is_valid(&self) -> bool {
        acorde_core::validate(&self.inner).is_valid()
    }

    /// Counts and estimated duration (``measure_count``, ``note_count``, ...).
    fn statistics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner.statistics())
    }

    /// Score title (empty when the source has none).
    #[getter]
    fn title(&self) -> String {
        self.inner.metadata.title.clone()
    }

    fn __repr__(&self) -> String {
        let stats = self.inner.statistics();
        format!(
            "<acorde.Score title={:?} parts={} measures={}>",
            self.inner.metadata.title, stats.part_count, stats.measure_count
        )
    }

    /// One row (dict) per sounding pitch, ready for ``pandas.DataFrame``.
    ///
    /// Keys: ``part``, ``part_name``, ``staff``, ``measure`` (printed number),
    /// ``measure_index``, ``voice``, ``onset`` (quarter notes from the start of the
    /// written score, repeats not expanded), ``beat`` (quarter notes from the bar
    /// line), ``duration`` (quarter notes; 0 for grace and cue notes), ``pitch``
    /// (written, e.g. ``"F#4"``), ``midi``, ``tie_start``, ``tie_end``, ``grace``.
    fn notes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &note_rows(self.validated()?))
    }

    /// SVG shown by Jupyter when a score is the last value of a cell.
    fn _repr_svg_(&self) -> Option<String> {
        render_svg_with(&self.inner, "{}").ok()
    }

    // ── Analysis ──────────────────────────────────────────────────────────────

    /// Chord labels, melodic intervals and key candidates, with note-address evidence.
    fn analyze<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let score = self.validated()?;
        let analysis = py.detach(|| acorde_analysis::analyze_score(score));
        to_py(py, &analysis)
    }

    /// Roman numeral analysis.
    ///
    /// ``key`` fixes the key (``"f# minor"``); otherwise ``local_radius`` estimates a key
    /// per measure, and without either the whole score's estimated key is used.
    #[pyo3(signature = (key=None, local_radius=None, prefer_secondary_dominants=false))]
    fn analyze_roman_numerals<'py>(
        &self,
        py: Python<'py>,
        key: Option<&str>,
        local_radius: Option<usize>,
        prefer_secondary_dominants: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        use acorde_analysis::{RomanKeySource, SpelledKey};
        let source = match (key, local_radius) {
            (Some(key), _) => RomanKeySource::Fixed(
                SpelledKey::parse(key)
                    .ok_or_else(|| err(format!("unrecognized key name: {key}")))?,
            ),
            (None, Some(radius)) => RomanKeySource::Local(radius),
            (None, None) => RomanKeySource::Global,
        };
        let score = self.validated()?;
        let numerals = py.detach(|| {
            acorde_analysis::analyze_roman_numerals(score, &source, prefer_secondary_dominants)
        });
        to_py(py, &numerals)
    }

    /// Melodic profile of every part and staff.
    fn analyze_melody<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let score = self.validated()?;
        to_py(py, &acorde_analysis::analyze_melody(score))
    }

    /// Chords, inversions, local keys and Roman numerals from the learned model.
    fn analyze_harmony<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let score = self.validated()?;
        to_py(py, &acorde_analysis::analyze_harmony(score).segments)
    }

    /// Authentic and half cadence arrivals from the learned DCML detector.
    fn analyze_cadences<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let score = self.validated()?;
        #[cfg(feature = "learned-models")]
        return to_py(py, &acorde_analysis::analyze_learned_cadences(score));
        #[cfg(not(feature = "learned-models"))]
        {
            let _ = (py, score);
            Err(pyo3::exceptions::PyRuntimeError::new_err(
                "this build has no learned models; rebuild with --features learned-models",
            ))
        }
    }

    /// All major/minor keys ranked by the Aarden-Essen profile.
    fn estimate_keys<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let score = self.validated()?;
        to_py(
            py,
            &acorde_analysis::estimate_keys_with_aarden_essen_profile(score),
        )
    }

    /// Collapse all parts into one chord stream (music21-style ``chordify``).
    fn chordify(&self) -> PyResult<Self> {
        let score = self.validated()?;
        Ok(Self::wrap(acorde_analysis::chordify_score(score)))
    }
}

#[derive(Serialize)]
struct NoteRow<'a> {
    part: usize,
    part_name: &'a str,
    staff: usize,
    measure: u32,
    measure_index: usize,
    voice: usize,
    onset: f64,
    beat: f64,
    duration: f64,
    pitch: String,
    midi: i16,
    tie_start: bool,
    tie_end: bool,
    grace: bool,
}

fn note_rows(score: &CoreScore) -> Vec<NoteRow<'_>> {
    let mut bar_starts = vec![0.0];
    for index in 0..score.measure_count() {
        bar_starts.push(bar_starts[index] + score.playback_measure_beats(index));
    }
    let mut rows = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                let start = bar_starts.get(measure_index).copied().unwrap_or(0.0);
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    let mut beat = 0.0;
                    for note in voice {
                        for (index, pitch) in note.pitches.iter().enumerate() {
                            if note.is_rest {
                                break;
                            }
                            rows.push(NoteRow {
                                part: part_index,
                                part_name: &part.name,
                                staff: staff_index,
                                measure: measure.number,
                                measure_index,
                                voice: voice_index,
                                onset: start + beat,
                                beat,
                                duration: note.beats(),
                                pitch: pitch_name(pitch),
                                midi: pitch.to_midi(),
                                tie_start: note.pitch_tie_start(index),
                                tie_end: note.tie_end,
                                grace: note.is_grace,
                            });
                        }
                        beat += note.beats();
                    }
                }
            }
        }
    }
    rows
}

fn pitch_name(p: &acorde_core::Pitch) -> String {
    format!("{}{}", acorde_analysis::pitch_name(p), p.octave)
}

/// Realize a Roman numeral figure (``"V65/V"``) in a key (``"C major"``).
#[pyfunction]
fn realize_roman_numeral<'py>(
    py: Python<'py>,
    figure: &str,
    key: &str,
) -> PyResult<Bound<'py, PyAny>> {
    let key = acorde_analysis::SpelledKey::parse(key)
        .ok_or_else(|| err(format!("unrecognized key name: {key}")))?;
    let chord = acorde_analysis::roman_numeral_chord(figure, &key)
        .map_err(|e| err(format!("cannot read {figure}: {e}")))?;
    let report = serde_json::json!({
        "figure": chord.figure,
        "key": chord.key.name(),
        "pitches": chord.pitches.iter().map(pitch_name).collect::<Vec<_>>(),
        "root": pitch_name(&chord.root),
        "scale_degree": chord.scale_degree,
        "roman_numeral": chord.roman_numeral,
        "secondary_key": chord.secondary_key.as_ref().map(acorde_analysis::SpelledKey::name),
    });
    to_py(py, &report)
}

/// Pitch names of a scale, e.g. ``scale_pitches("major", "D4")``.
///
/// ``direction`` is ``"asc"``, ``"desc"`` or ``"bi"``.
#[pyfunction]
#[pyo3(signature = (kind, tonic, min=None, max=None, direction=None))]
fn scale_pitches(
    kind: &str,
    tonic: &str,
    min: Option<&str>,
    max: Option<&str>,
    direction: Option<&str>,
) -> PyResult<Vec<String>> {
    use acorde_analysis::ScaleDirection;
    let pitch = |text: &str| {
        acorde_analysis::parse_pitch_name(text)
            .ok_or_else(|| err(format!("unrecognized pitch name: {text}")))
    };
    let kind_value = acorde_analysis::ScaleKind::parse(kind)
        .ok_or_else(|| err(format!("unknown scale kind: {kind}")))?;
    let direction = match direction {
        None => None,
        Some("asc") => Some(ScaleDirection::Ascending),
        Some("desc") => Some(ScaleDirection::Descending),
        Some("bi") => Some(ScaleDirection::Bidirectional),
        Some(other) => {
            return Err(err(format!(
                "direction must be asc, desc or bi, not {other}"
            )));
        }
    };
    let min = min.map(pitch).transpose()?;
    let max = max.map(pitch).transpose()?;
    let scale = acorde_analysis::ConcreteScale::new(kind_value, pitch(tonic)?);
    let pitches = scale
        .pitches(min.as_ref(), max.as_ref(), direction)
        .map_err(|e| err(format!("cannot realize the scale: {e}")))?;
    Ok(pitches.iter().map(pitch_name).collect())
}

/// Read a whole file as bytes, mapping I/O errors to ``OSError``.
#[pyfunction]
fn _read_bytes(path: std::path::PathBuf) -> PyResult<Vec<u8>> {
    std::fs::read(&path).map_err(|e| PyIOError::new_err(format!("{}: {e}", path.display())))
}

#[pymodule]
fn _acorde(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Score>()?;
    m.add("AcordeError", m.py().get_type::<AcordeError>())?;
    m.add_function(wrap_pyfunction!(realize_roman_numeral, m)?)?;
    m.add_function(wrap_pyfunction!(scale_pitches, m)?)?;
    m.add_function(wrap_pyfunction!(_read_bytes, m)?)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}

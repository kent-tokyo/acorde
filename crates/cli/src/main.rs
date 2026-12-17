use acorde_core::{
    Command, FingeringSelectionPolicy, PlaybackOptions, Score, ScoreEngine, SetTabPositionCmd,
    TabPosition,
};
use acorde_io::{Diagnostic, DiagnosticSeverity, ImportReport};
use clap::{Parser, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;

mod mcp;

const MAX_PLAYBACK_JSON_BYTES: usize = 64 * 1024 * 1024;
const MAX_OMR_REPORT_BYTES: usize = 64 * 1024 * 1024;
const RENDER_REPORT_SCHEMA_VERSION: u32 = 1;
const PRINT_REPORT_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, ValueEnum)]
enum PrintPresetArg {
    /// A4 full score.
    A4Score,
    /// US Letter full score.
    LetterScore,
    /// A4 extracted part; combine with --part.
    A4Part,
    /// US Letter extracted part; combine with --part.
    LetterPart,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum PrintFinalPagePolicyArg {
    /// Keep the configured page capacity.
    AllowSingleSystem,
    /// Redistribute automatic systems across pages.
    Balance,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum PrintSystemHeightPolicyArg {
    /// Reserve clearance for all visible staves.
    StaffAware,
    /// Use the preset system height exactly.
    Fixed,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum PrintNotationBreakPolicyArg {
    /// Preserve ordinary automatic breaks.
    Preserve,
    /// Keep volta endings together when they fit.
    KeepVoltaTogether,
    /// Keep repeat sections together on one page when they fit.
    KeepRepeatsTogether,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum PrintPickupPolicyArg {
    /// Use the default automatic pickup detection.
    Auto,
    /// Do not infer a pickup measure.
    Preserve,
    /// Detect and isolate a partial first measure.
    DetectFirstMeasure,
}

struct PrintReportOptions<'a> {
    preset: PrintPresetArg,
    part: Option<usize>,
    measures_per_system: usize,
    systems_per_page: Option<usize>,
    title_page: bool,
    running_title: Option<&'a str>,
    header_text: Option<&'a str>,
    footer_text: Option<&'a str>,
    page_number_in_footer: bool,
    show_part_names: bool,
    fail_on_issues: bool,
    scale: f32,
    first_system_measures: Option<usize>,
    system_height_policy: PrintSystemHeightPolicyArg,
    final_page_policy: PrintFinalPagePolicyArg,
    notation_break_policy: PrintNotationBreakPolicyArg,
    pickup_policy: PrintPickupPolicyArg,
}

#[derive(Debug, Serialize)]
struct PrintReportSummary {
    print_report_schema_version: u32,
    import_report_schema_version: u32,
    score_schema_version: u32,
    input_format: String,
    input_path: String,
    import_warning_count: usize,
    import_error_count: usize,
    import_loss_count: usize,
    import_diagnostics: Vec<acorde_io::Diagnostic>,
    renderer_issues: Vec<acorde_render_svg::RenderPreflightIssue>,
    layout: acorde_layout::PrintLayoutResult,
}

#[derive(Parser)]
#[command(
    name = "score",
    about = "Music score format conversion and inspection tool"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Convert a score file between formats
    Convert {
        /// Input file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .gp, .gpx, .gp3, .gp4, .gp5, .krn, .pae)
        input: PathBuf,
        /// Output file (.musicxml, .mid, .midi, .abc, .mei)
        output: PathBuf,
    },
    /// Write the realized performance as MIDI: ornaments, grace notes and tremolo played out,
    /// bends, slides, glissandi, vibrato and microtones as pitch bends
    PerformanceMidi {
        /// Input score file
        input: PathBuf,
        /// Output .mid file
        output: PathBuf,
        /// Keep ornaments and arpeggios as single notes instead of playing them out
        #[arg(long)]
        authored_ornaments: bool,
    },
    /// Recognize the supported printed-PNG subset and write a reviewed MuseScore .mscz draft
    Omr {
        /// Input high-contrast PNG score image
        input: PathBuf,
        /// Output MuseScore .mscz file; not written when review diagnostics are present
        output: PathBuf,
        /// Minimum proposal confidence required for automatic application
        #[arg(long, default_value_t = 0.9)]
        minimum_confidence: f32,
        /// Luminance at or below which an input pixel is treated as dark
        #[arg(long, default_value_t = 160)]
        darkness_threshold: u8,
        /// Required dark-pixel fraction for one detected staff line
        #[arg(long, default_value_t = 0.35)]
        minimum_staff_line_coverage: f32,
        /// Meter numerator supplied by the caller; not inferred from image pixels
        #[arg(long, default_value_t = 4)]
        beats_per_measure: u8,
        /// Meter denominator supplied by the caller; must be a power of two
        #[arg(long, default_value_t = 4)]
        beat_unit: u8,
        /// Optional JSON recognition and proposal-diagnostic report path
        #[arg(long)]
        report: Option<PathBuf>,
    },
    /// Evaluate a bounded OMR PNG recognition result against a reference score
    OmrEvaluate {
        /// Input high-contrast PNG score image
        input: PathBuf,
        /// Reference score in any supported input format, normally MSCZ
        expected: PathBuf,
        /// Minimum proposal confidence required before comparison
        #[arg(long, default_value_t = 0.9)]
        minimum_confidence: f32,
        /// Luminance at or below which an input pixel is treated as dark
        #[arg(long, default_value_t = 160)]
        darkness_threshold: u8,
        /// Required dark-pixel fraction for one detected staff line
        #[arg(long, default_value_t = 0.35)]
        minimum_staff_line_coverage: f32,
        /// Meter numerator supplied by the caller; not inferred from image pixels
        #[arg(long, default_value_t = 4)]
        beats_per_measure: u8,
        /// Meter denominator supplied by the caller; must be a power of two
        #[arg(long, default_value_t = 4)]
        beat_unit: u8,
        /// Optional JSON evaluation report path
        #[arg(long)]
        report: Option<PathBuf>,
    },
    /// Apply a reviewable OMR report JSON and write an MSCZ draft only when it is ready
    OmrApplyReport {
        /// JSON-serialized acorde-omr RecognitionReport from a host or provider
        input: PathBuf,
        /// Output MuseScore .mscz file; not written when review diagnostics are present
        output: PathBuf,
        /// Minimum proposal confidence required for automatic application
        #[arg(long, default_value_t = 0.9)]
        minimum_confidence: f32,
        /// Optional JSON application report path
        #[arg(long)]
        report: Option<PathBuf>,
    },
    /// Render a score file to deterministic SVG
    Render {
        /// Input file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .gp, .gpx, .gp3, .gp4, .gp5, .krn, .pae)
        input: PathBuf,
        /// Output SVG file
        output: PathBuf,
        /// SVG width in pixels
        #[arg(long, default_value_t = 900.0)]
        width: f32,
        /// Distance between adjacent staff lines in pixels
        #[arg(long, default_value_t = 24.0)]
        staff_size: f32,
        /// Measures per rendered system
        #[arg(long, default_value_t = 4)]
        measures_per_system: usize,
        /// Omit data-* note and score address hooks
        #[arg(long)]
        no_interactive: bool,
        /// Infer beat-aware display beams for unmarked short notes
        #[arg(long)]
        auto_beams: bool,
    },
    /// Render the first measures of a score file as a small, single-system SVG preview
    Preview {
        /// Input file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .gp, .gpx, .gp3, .gp4, .gp5, .krn, .pae)
        input: PathBuf,
        /// Output SVG file
        output: PathBuf,
        /// Number of measures from the start of the score (1-64; a pickup counts as one)
        #[arg(long, default_value_t = 4)]
        measures: usize,
        /// SVG width in pixels
        #[arg(long, default_value_t = 480.0)]
        width: f32,
        /// Distance between adjacent staff lines in pixels
        #[arg(long, default_value_t = 8.0)]
        staff_size: f32,
        /// Wrap after this many measures (default: all previewed measures on one system)
        #[arg(long)]
        measures_per_system: Option<usize>,
        /// Keep score-level text such as the title and composer
        #[arg(long)]
        title: bool,
        /// Emit data-* note and score address hooks
        #[arg(long)]
        interactive: bool,
    },
    /// Render a score file to SVG and print import/renderer diagnostics as JSON
    RenderReport {
        /// Input file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .gp, .gpx, .gp3, .gp4, .gp5, .krn, .pae)
        input: PathBuf,
        /// Output SVG file
        output: PathBuf,
        /// SVG width in pixels
        #[arg(long, default_value_t = 900.0)]
        width: f32,
        /// Distance between adjacent staff lines in pixels
        #[arg(long, default_value_t = 24.0)]
        staff_size: f32,
        /// Measures per rendered system
        #[arg(long, default_value_t = 4)]
        measures_per_system: usize,
        /// Omit data-* note and score address hooks
        #[arg(long)]
        no_interactive: bool,
        /// Exit with status 1 when import or renderer issues are present
        #[arg(long)]
        fail_on_issues: bool,
    },
    /// Print deterministic page/system layout and publication metadata as JSON
    PrintReport {
        /// Input score file
        input: PathBuf,
        /// Reproducible page preset
        #[arg(long, value_enum, default_value_t = PrintPresetArg::A4Score)]
        preset: PrintPresetArg,
        /// Zero-based part index for an extracted-part preset
        #[arg(long)]
        part: Option<usize>,
        /// Physical measures per printed system
        #[arg(long, default_value_t = 4)]
        measures_per_system: usize,
        /// Optional systems per page override
        #[arg(long)]
        systems_per_page: Option<usize>,
        /// Add a metadata-only title page
        #[arg(long)]
        title_page: bool,
        /// Running title for non-title pages
        #[arg(long)]
        running_title: Option<String>,
        /// Logical page header text
        #[arg(long)]
        header_text: Option<String>,
        /// Logical page footer text
        #[arg(long)]
        footer_text: Option<String>,
        /// Add the logical page number to the footer blocks
        #[arg(long)]
        page_number_in_footer: bool,
        /// Omit part-name publication blocks
        #[arg(long)]
        no_part_names: bool,
        /// Exit with status 1 when import diagnostics are present
        #[arg(long)]
        fail_on_issues: bool,
        /// Content scale applied to system geometry
        #[arg(long, default_value_t = 1.0)]
        scale: f32,
        /// Optional first-system physical measure capacity
        #[arg(long)]
        first_system_measures: Option<usize>,
        /// How system height is reserved for multiple staves
        #[arg(long, value_enum, default_value_t = PrintSystemHeightPolicyArg::StaffAware)]
        system_height_policy: PrintSystemHeightPolicyArg,
        /// Final-page distribution policy
        #[arg(long, value_enum, default_value_t = PrintFinalPagePolicyArg::Balance)]
        final_page_policy: PrintFinalPagePolicyArg,
        /// Notation-aware system/page break policy
        #[arg(long, value_enum, default_value_t = PrintNotationBreakPolicyArg::Preserve)]
        notation_break_policy: PrintNotationBreakPolicyArg,
        /// Pickup-measure detection policy
        #[arg(long, value_enum, default_value_t = PrintPickupPolicyArg::Auto)]
        pickup_policy: PrintPickupPolicyArg,
    },
    /// Print title, parts, measure count, and duration estimate
    Info {
        /// Input file (.musicxml, .mxl, .mid, .midi)
        input: PathBuf,
    },
    /// Validate structural integrity; exits 1 if errors are found
    Validate {
        /// Input file (.musicxml, .mxl, .mid, .midi)
        input: PathBuf,
        /// MusicXML/MXL only: also fail on elements acorde does not import, invalid values, and
        /// lossy constructs, printing each with its line and column
        #[arg(long)]
        strict: bool,
    },
    /// Print a structured import report as JSON
    Report {
        /// Input file (.musicxml, .mxl, .mid, .abc, .mscz, .mscx, .mei, .krn, .pae)
        input: PathBuf,
    },
    /// Print renderer capability preflight issues as JSON
    Preflight {
        /// Input score file
        input: PathBuf,
        /// Exit with status 1 when any renderer capability issue is found
        #[arg(long)]
        fail_on_issues: bool,
    },
    /// Analyze chords, melodic intervals, and key candidates as JSON
    Analyze {
        /// Input file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .gp, .gpx, .gp3, .gp4, .gp5, .krn, .pae)
        input: PathBuf,
        /// Rank tied key candidates by a duration-weighted tonal profile
        #[arg(long, conflicts_with = "aarden_essen_keys")]
        rank_tied_keys: bool,
        /// Rank all major/minor key candidates by the Aarden-Essen tonal profile
        #[arg(long)]
        aarden_essen_keys: bool,
    },
    /// Infer chords from notes sounding together across parts and voices as JSON
    AnalyzeVertical {
        /// Input score file
        input: PathBuf,
        /// Use the first Aarden-Essen global-key candidate instead of the written key
        #[arg(long)]
        infer_key: bool,
        /// Infer chords from exact arpeggio windows within a bar
        #[arg(long)]
        arpeggiated_bars: bool,
    },
    /// Locate conservative authentic-cadence candidates from vertical chords
    AnalyzeCadences {
        /// Input score file
        input: PathBuf,
        /// Use the first Aarden-Essen global-key candidate instead of the written key
        #[arg(long)]
        infer_key: bool,
        /// `vertical` keeps the conservative global-key authentic rule; `phrase`
        /// finds authentic and half cadences in the local key at phrase endings
        #[arg(long, value_enum, default_value_t = CadenceMethod::Vertical)]
        method: CadenceMethod,
    },
    /// Locate two-voice note quartets and classify written motion as JSON
    AnalyzeVoiceLeading {
        /// Input score file
        input: PathBuf,
    },
    /// Reduce the score to sounding slices and label each with its Forte set class as JSON
    AnalyzeSetClasses {
        /// Input score file
        input: PathBuf,
    },
    /// Select parts, staves, voices or bars, optionally chordify, and run several analyses on the result as JSON
    AnalyzeSelection {
        /// Input score file
        input: PathBuf,
        #[command(flatten)]
        selection: SelectionArgs,
        /// Analyze the chordified score (music21 `Score.chordify()`) instead of the selection
        #[arg(long)]
        chordify: bool,
        /// Analyses to run, comma-separated: summary, slices, set-classes, key, local-keys,
        /// roman, cadences, learned-cadences, melody, voice-leading, features
        #[arg(long, value_delimiter = ',', default_value = "summary")]
        analyses: Vec<SelectionAnalysis>,
    },
    /// Write the sounding slices of a score (or a selection of it) as chords on a grand staff (music21 `Score.chordify()`)
    Chordify {
        /// Input score file
        input: PathBuf,
        /// Output file (any format `convert` writes)
        output: PathBuf,
        #[command(flatten)]
        selection: SelectionArgs,
    },
    /// Read every sounding slice as a Roman numeral (music21 `romanNumeralFromChord` on `chordify`) as JSON
    AnalyzeRoman {
        /// Input score file
        input: PathBuf,
        /// Use this key for the whole score, e.g. `f# minor` or `B- major` (default: Aarden-Essen estimate)
        #[arg(long, conflicts_with = "local")]
        key: Option<String>,
        /// Estimate a key per measure from this many measures on each side
        #[arg(long)]
        local: Option<usize>,
        /// Read chords as secondary dominants where music21 would with `preferSecondaryDominants`
        #[arg(long)]
        secondary: bool,
    },
    /// Read a RomanText (`.rntxt`) Roman numeral analysis as music21 does and print its measures and chords as JSON
    ReadRomantext {
        /// RomanText file (When-in-Rome `analysis.txt`, music21 `.rntxt`)
        input: PathBuf,
        /// Print the analysis back as RomanText instead of JSON
        #[arg(long)]
        rntxt: bool,
    },
    /// Search one staff's notes and rests for a run of names and durations, as music21's `search.base` does
    SearchMelody {
        input: PathBuf,
        /// Space-separated items: `C#:1.5` (name and quarter length), `C#:*` (any length), `rest:1`, `*` (anything)
        #[arg(long, default_value = "")]
        pattern: String,
        /// Match durations only (music21 `rhythmicSearch`)
        #[arg(long, conflicts_with = "names")]
        rhythm: bool,
        /// Match names only (music21 `noteNameSearch`)
        #[arg(long)]
        names: bool,
        #[arg(long, default_value_t = 0)]
        part: usize,
        #[arg(long, default_value_t = 0)]
        staff: usize,
        /// Also print music21's string encodings of the staff (as code points)
        #[arg(long)]
        encodings: bool,
    },
    /// Count the score's pitches by an attribute, most common first (music21 `pitchAttributeCount`)
    CountPitches {
        input: PathBuf,
        /// name, name-with-octave, step, octave, pitch-class or midi
        #[arg(long, default_value = "name")]
        attribute: String,
    },
    /// Count one staff's notes and rests by quarter length, most common first (music21 `attributeCount`)
    CountLengths {
        input: PathBuf,
        #[arg(long, default_value_t = 0)]
        part: usize,
        #[arg(long, default_value_t = 0)]
        staff: usize,
    },
    /// Group the bars of one staff by rhythm, most common first (music21 `mostCommonMeasureRhythms`)
    MostCommonRhythms {
        input: PathBuf,
        #[arg(long, default_value_t = 0)]
        part: usize,
        #[arg(long, default_value_t = 0)]
        staff: usize,
    },
    /// Rank scores by melodic similarity to a query (music21 `approximateNoteSearch`), using one staff of each
    SimilarMelodies {
        query: PathBuf,
        candidates: Vec<PathBuf>,
        /// notes, no-rhythm, only-rhythm or weighted
        #[arg(long, default_value = "notes")]
        method: String,
        #[arg(long, default_value_t = 0)]
        part: usize,
        #[arg(long, default_value_t = 0)]
        staff: usize,
    },
    /// Read a DCML harmony table (`harmonies/*.tsv`, standard v2) as Roman numerals, as music21's `TsvHandler` does, and print its rows as JSON
    ReadDcmlHarmonies {
        /// DCML harmony table (tab-separated, with a header row)
        input: PathBuf,
    },
    /// Realize a Roman numeral figure (`V65/V`, `It6`, `viio7`) in a key as pitches, as music21's `RomanNumeral` does
    RealizeRoman {
        /// Figure such as `V65/V`, `bVI`, `Ger65`, `I[add6]`
        figure: String,
        /// Key such as `C major`, `f# minor`, `B-` (upper case major) or `g` (lower case minor)
        #[arg(long)]
        key: String,
    },
    /// Realize a chord symbol (`Cmaj7`, `F#m7b5/E`, `G7add9`) as pitches, as music21's `ChordSymbol` does
    RealizeChordSymbol {
        /// Chord-symbol figure; music21 writes flats as `-` (`B-7`)
        figure: String,
    },
    /// Realize a figured bass in four parts as music21's figuredBass realizer does, e.g. `realize-figured-bass "C3 F3:6,4 G2:7 C3" --key C`
    RealizeFiguredBass {
        /// Bass notes with optional figures after `:`, separated by spaces (`C3 A2:6 G2:7 C3`)
        line: String,
        /// Key tonic such as `C`, `E-` or `f#`
        #[arg(long, default_value = "C")]
        key: String,
        /// major, minor, dorian or phrygian
        #[arg(long, default_value = "major")]
        mode: String,
        /// Number of parts including the bass
        #[arg(long, default_value_t = 4)]
        parts: usize,
        /// Highest pitch an upper part may reach
        #[arg(long, default_value = "B5")]
        max_pitch: String,
        /// Number of realizations to list, in music21's order (0 lists all)
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// Rule setting with music21's name, repeatable: `forbidParallelFifths=false`,
        /// `upperPartsMaxSemitoneSeparation=none`, `partMovementLimits=1:4,2:5`
        #[arg(long = "rule")]
        rules: Vec<String>,
    },
    /// Pitches of a scale (music21 `getPitches`), e.g. `scale melodic_minor A4 --direction desc`
    Scale {
        /// major, minor, dorian, ..., hypodorian, ..., harmonic_minor, melodic_minor, octatonic,
        /// octatonic_half_whole, whole_tone or chromatic
        kind: String,
        /// Tonic such as `E-4`, `Eb4` or `f#` (octave 4 when omitted)
        tonic: String,
        /// Lowest pitch of the range
        #[arg(long)]
        min: Option<String>,
        /// Highest pitch of the range
        #[arg(long)]
        max: Option<String>,
        /// asc, desc or bi
        #[arg(long)]
        direction: Option<String>,
    },
    /// Scales of a kind that hold the given pitches (music21 `deriveAll` and `deriveRanked`)
    DeriveScale {
        /// Scale kind, as for `scale`
        kind: String,
        /// Pitches such as `C4 E-4 G4`
        #[arg(required = true)]
        pitches: Vec<String>,
    },
    /// Melodic profile of every part and staff (nPVI, interval variability, Thomassen accents, ambitus) as JSON
    AnalyzeMelody {
        /// Input score file
        input: PathBuf,
    },
    /// Extract jSymbolic and music21-native features (as music21 computes them) as JSON
    AnalyzeFeatures {
        /// Input score file
        input: PathBuf,
    },
    /// Correlate the score's pitch-class durations with a key profile (music21 discrete analysis) as JSON
    AnalyzeKeyProfile {
        /// Input score file
        input: PathBuf,
        /// Key profile
        #[arg(long, value_enum, default_value_t = KeyProfileArg::AardenEssen)]
        profile: KeyProfileArg,
        /// Also analyze every window of this many quarter notes
        #[arg(long)]
        window: Option<usize>,
        /// Use non-overlapping windows instead of every start position
        #[arg(long, requires = "window")]
        no_overlap: bool,
        /// Also give a per-measure key smoothed over this many measures on each side
        #[arg(long)]
        floating_radius: Option<usize>,
    },
    /// Estimate a local key for each physical measure from a centered window
    AnalyzeLocalKeys {
        /// Input score file
        input: PathBuf,
        /// Number of measures on each side of the estimated measure (window method only)
        #[arg(long, default_value_t = 4)]
        radius: usize,
        /// `window` scores each measure alone; `path` picks the best key path across measures; `regions` is a key path with Bellman-Budge profiles and costs chosen on DCML corpora
        #[arg(long, value_enum, default_value_t = LocalKeyMethod::Window)]
        method: LocalKeyMethod,
    },
    /// Run a local analysis benchmark manifest and print its JSON report
    Benchmark {
        /// Manifest JSON containing benchmark cases and expected category counts
        manifest: PathBuf,
        /// Exit with status 1 when any benchmark case has a category mismatch
        #[arg(long)]
        fail_on_mismatch: bool,
        /// Expected corpus fingerprint; exits 1 when manifest or fixture bytes drift
        #[arg(long)]
        expected_fingerprint: Option<String>,
        /// Run the fixed analysis corpus repeatedly and include timing metadata in the JSON output
        #[arg(long)]
        timing_repetitions: Option<usize>,
        /// Human-readable CPU model or host label recorded with a timed benchmark
        #[arg(long)]
        cpu_label: Option<String>,
    },
    /// Engrave beat groups and offbeat ties on a performance copy
    EngraveRhythm {
        input: PathBuf,
        output: PathBuf,
        /// Group 5/8 as 3+2 (default 2+3)
        #[arg(long)]
        three_two: bool,
    },
    /// Arrange a melody for standard-bass accordion solo or duet using a JSON request
    PerformerEdition {
        input: PathBuf,
        request: PathBuf,
        output: PathBuf,
    },
    /// Extract a single part from a score
    Extract {
        /// Input file (.musicxml, .mxl, .mid, .midi)
        input: PathBuf,
        /// Output file (.musicxml, .mid, .midi)
        output: PathBuf,
        /// Zero-based part index to extract
        #[arg(short, long)]
        part: usize,
    },
    /// Transpose every pitched note and key signature by semitones
    Transpose {
        /// Input file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .gp, .gpx, .gp3, .gp4, .gp5, .krn, .pae)
        input: PathBuf,
        /// Output file (.musicxml, .mid, .midi)
        output: PathBuf,
        /// Semitones to shift (negative values transpose down)
        #[arg(short, long)]
        semitones: i8,
    },
    /// Parse, structurally validate, and rewrite a score in canonical output form
    Normalize {
        /// Input score file
        input: PathBuf,
        /// Canonical output file (.musicxml, .mid, .midi)
        output: PathBuf,
    },
    /// Set or clear one note's tablature string/fret position
    TabPosition {
        /// Input score file
        input: PathBuf,
        /// Output score file
        output: PathBuf,
        /// Zero-based part index
        #[arg(long)]
        part: usize,
        /// Zero-based staff index
        #[arg(long, default_value_t = 0)]
        staff: usize,
        /// Zero-based measure index
        #[arg(long)]
        measure: usize,
        /// Zero-based voice index
        #[arg(long, default_value_t = 0)]
        voice: usize,
        /// Zero-based note index in the voice
        #[arg(long)]
        note: usize,
        /// One-based string number
        #[arg(long, conflicts_with = "clear")]
        string: Option<u8>,
        /// Fret number (0 = open string)
        #[arg(long, conflicts_with = "clear")]
        fret: Option<u8>,
        /// Clear the explicit tablature position
        #[arg(long, conflicts_with_all = ["string", "fret"])]
        clear: bool,
    },
    /// Assign and optimize tablature positions for a score
    AutoTab {
        /// Input score file
        input: PathBuf,
        /// Output score file
        output: PathBuf,
    },
    /// Assign tablature positions and print a deterministic JSON result report
    AutoTabReport {
        /// Input score file
        input: PathBuf,
        /// Output score file
        output: PathBuf,
    },
    /// Project authored tablature positions onto the deterministic playback schedule
    TabPerformanceReport {
        /// Input score file
        input: PathBuf,
        /// Override the score tempo for the projected event timestamps
        #[arg(long)]
        bpm: Option<u16>,
        /// Exit with status 1 when any tablature projection diagnostic is found
        #[arg(long)]
        fail_on_diagnostics: bool,
    },
    /// Print the deterministic playback event schedule as JSON
    PlaybackReport {
        /// Input score file
        input: PathBuf,
        /// Override the score tempo for event timestamps
        #[arg(long)]
        bpm: Option<u16>,
        /// Fermata duration factor; use 1.0 to compare written onset positions
        #[arg(long, value_name = "FACTOR")]
        fermata_multiplier: Option<f64>,
        /// Inclusive zero-based physical measure at which the report starts
        #[arg(long, requires = "loop_end")]
        loop_start: Option<usize>,
        /// Inclusive zero-based physical measure at which the report ends
        #[arg(long, requires = "loop_start")]
        loop_end: Option<usize>,
    },
    /// Render a supported score to PCM16 WAV with a caller-supplied SF2 SoundFont
    AudioRender {
        /// Input score file
        input: PathBuf,
        /// SF2 SoundFont file
        soundfont: PathBuf,
        /// Output .wav file
        output: PathBuf,
        /// Output sample rate in Hz
        #[arg(long, default_value_t = 48_000)]
        sample_rate: u32,
        /// Mono or stereo output
        #[arg(long, default_value_t = 2)]
        channels: u8,
        /// Extra space for SoundFont note-release decay, in milliseconds
        #[arg(long, default_value_t = 1_000)]
        release_tail_ms: u32,
        /// Use complete SF2 synthesis (filters, modulation and envelopes); requires 16–192 kHz
        #[arg(long)]
        full_sf2: bool,
        /// Realize written trills, turns and related ornaments as deterministic note attacks
        #[arg(long)]
        realize_ornaments: bool,
        /// Level the completed PCM16 WAV to a peak between -48 and -0.1 dBFS
        #[arg(long, value_name = "DBFS")]
        normalize_peak_dbfs: Option<f32>,
    },
    /// Compare expected and host-observed playback event JSON files
    PlaybackCompare {
        /// JSON file produced by `playback-report`
        expected: PathBuf,
        /// JSON file produced by a browser or Composer host
        actual: PathBuf,
        /// Maximum permitted absolute start-time error in seconds
        #[arg(long, default_value_t = 0.005)]
        start_tolerance: f64,
        /// Maximum permitted absolute duration error in seconds
        #[arg(long, default_value_t = 0.005)]
        duration_tolerance: f64,
        /// Exit with status 1 when any mismatch is found
        #[arg(long)]
        fail_on_mismatch: bool,
    },
    /// Report a deterministic selection from alternate fingering candidates
    FingeringReport {
        /// Input score file
        input: PathBuf,
        /// Selection policy: source-order, lowest, or highest
        #[arg(long, default_value = "source-order")]
        policy: String,
    },
    /// Export a score and print machine-readable conversion diagnostics
    ExportReport {
        /// Input score file
        input: PathBuf,
        /// Output file (.musicxml, .mid, .midi)
        output: PathBuf,
    },
    /// Compare two score files and print a deterministic semantic compatibility report
    CompatibilityReport {
        /// Source score file
        source: PathBuf,
        /// Candidate score file after conversion
        candidate: PathBuf,
        /// Exit with status 1 when the semantic diff is non-empty
        #[arg(long)]
        fail_on_differences: bool,
        /// Exit with status 1 when either file reports an information-loss diagnostic
        #[arg(long)]
        fail_on_loss: bool,
    },
    /// Serve score inspection and reviewed-editing tools to an MCP client over stdio
    Mcp {
        /// Directory the tools may read from (and write to with --allow-write); repeatable
        #[arg(long = "root", required = true)]
        roots: Vec<PathBuf>,
        /// Enable the write_score tool; without it the server never writes files
        #[arg(long)]
        allow_write: bool,
    },
}

/// Stack for the CLI thread. Windows gives the main thread 1 MiB, which unoptimized builds of
/// the subcommand parser and dispatch overflow; this matches the usual Linux main-thread stack.
const CLI_STACK_BYTES: usize = 8 * 1024 * 1024;

fn main() {
    let worker = std::thread::Builder::new()
        .name("acorde".into())
        .stack_size(CLI_STACK_BYTES)
        .spawn(|| {
            let cli = Cli::parse();
            run(&cli)
        });
    let outcome = match worker {
        Ok(handle) => handle
            .join()
            .unwrap_or_else(|_| Err("internal error: the CLI thread panicked".into())),
        Err(e) => Err(format!("cannot start the CLI thread: {e}")),
    };
    if let Err(e) = outcome {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(cli: &Cli) -> Result<(), String> {
    match &cli.command {
        Commands::Convert { input, output } => cmd_convert(input, output),
        Commands::PerformanceMidi {
            input,
            output,
            authored_ornaments,
        } => cmd_performance_midi(input, output, *authored_ornaments),
        Commands::Omr {
            input,
            output,
            minimum_confidence,
            darkness_threshold,
            minimum_staff_line_coverage,
            beats_per_measure,
            beat_unit,
            report,
        } => cmd_omr(
            input,
            output,
            *minimum_confidence,
            acorde_omr::RecognitionConfig {
                time_signature: acorde_core::TimeSignature {
                    numerator: *beats_per_measure,
                    denominator: *beat_unit,
                },
                darkness_threshold: *darkness_threshold,
                minimum_staff_line_coverage: *minimum_staff_line_coverage,
                ..acorde_omr::RecognitionConfig::default()
            },
            report.as_deref(),
        ),
        Commands::OmrEvaluate {
            input,
            expected,
            minimum_confidence,
            darkness_threshold,
            minimum_staff_line_coverage,
            beats_per_measure,
            beat_unit,
            report,
        } => cmd_omr_evaluate(
            input,
            expected,
            *minimum_confidence,
            acorde_omr::RecognitionConfig {
                time_signature: acorde_core::TimeSignature {
                    numerator: *beats_per_measure,
                    denominator: *beat_unit,
                },
                darkness_threshold: *darkness_threshold,
                minimum_staff_line_coverage: *minimum_staff_line_coverage,
                ..acorde_omr::RecognitionConfig::default()
            },
            report.as_deref(),
        ),
        Commands::OmrApplyReport {
            input,
            output,
            minimum_confidence,
            report,
        } => cmd_omr_apply_report(input, output, *minimum_confidence, report.as_deref()),
        Commands::Render {
            input,
            output,
            width,
            staff_size,
            measures_per_system,
            no_interactive,
            auto_beams,
        } => cmd_render(
            input,
            output,
            *width,
            *staff_size,
            *measures_per_system,
            !*no_interactive,
            *auto_beams,
        ),
        Commands::Preview {
            input,
            output,
            measures,
            width,
            staff_size,
            measures_per_system,
            title,
            interactive,
        } => cmd_preview(
            input,
            output,
            PreviewArgs {
                measures: *measures,
                width: *width,
                staff_size: *staff_size,
                measures_per_system: *measures_per_system,
                title: *title,
                interactive: *interactive,
            },
        ),
        Commands::RenderReport {
            input,
            output,
            width,
            staff_size,
            measures_per_system,
            no_interactive,
            fail_on_issues,
        } => cmd_render_report(
            input,
            output,
            *width,
            *staff_size,
            *measures_per_system,
            !*no_interactive,
            *fail_on_issues,
        ),
        Commands::PrintReport {
            input,
            preset,
            part,
            measures_per_system,
            systems_per_page,
            title_page,
            running_title,
            header_text,
            footer_text,
            page_number_in_footer,
            no_part_names,
            fail_on_issues,
            scale,
            first_system_measures,
            system_height_policy,
            final_page_policy,
            notation_break_policy,
            pickup_policy,
        } => cmd_print_report(
            input,
            PrintReportOptions {
                preset: *preset,
                part: *part,
                measures_per_system: *measures_per_system,
                systems_per_page: *systems_per_page,
                title_page: *title_page,
                running_title: running_title.as_deref(),
                header_text: header_text.as_deref(),
                footer_text: footer_text.as_deref(),
                page_number_in_footer: *page_number_in_footer,
                show_part_names: !*no_part_names,
                fail_on_issues: *fail_on_issues,
                scale: *scale,
                first_system_measures: *first_system_measures,
                system_height_policy: *system_height_policy,
                final_page_policy: *final_page_policy,
                notation_break_policy: *notation_break_policy,
                pickup_policy: *pickup_policy,
            },
        ),
        Commands::Info { input } => cmd_info(input),
        Commands::Validate { input, strict } => cmd_validate(input, *strict),
        Commands::Report { input } => cmd_report(input),
        Commands::Preflight {
            input,
            fail_on_issues,
        } => cmd_preflight(input, *fail_on_issues),
        Commands::Analyze {
            input,
            rank_tied_keys,
            aarden_essen_keys,
        } => cmd_analyze(input, *rank_tied_keys, *aarden_essen_keys),
        Commands::AnalyzeVertical {
            input,
            infer_key,
            arpeggiated_bars,
        } => cmd_analyze_vertical(input, *infer_key, *arpeggiated_bars),
        Commands::AnalyzeCadences {
            input,
            infer_key,
            method,
        } => match method {
            CadenceMethod::Vertical => cmd_analyze_cadences(input, *infer_key),
            CadenceMethod::Phrase => cmd_analyze_phrase_cadences(input, *infer_key),
            CadenceMethod::Learned => {
                if *infer_key {
                    return Err("--infer-key applies only to --method vertical".into());
                }
                let score = parse_score(input)?;
                let report = serde_json::json!({
                    "schema_version": 1,
                    "score_fingerprint": acorde_analysis::score_fingerprint(&score),
                    "method": "learned",
                    "key_source": "bellman-budge-local-key-regions",
                    "threshold": acorde_analysis::LEARNED_CADENCE_THRESHOLD,
                    "learned_cadences": acorde_analysis::analyze_learned_cadences(&score),
                });
                let json = serde_json::to_string_pretty(&report)
                    .map_err(|error| format!("cadence analysis serialization failed: {error}"))?;
                println!("{json}");
                Ok(())
            }
            CadenceMethod::Features => {
                let score = parse_score(input)?;
                for (measure, beat, offset, features) in
                    acorde_analysis::cadence_candidate_features(&score)
                {
                    let probabilities = acorde_analysis::learned_cadence_probabilities(&features);
                    println!(
                        "{}",
                        serde_json::json!({"measure": measure, "beat": beat, "offset": offset, "features": features, "probabilities": probabilities})
                    );
                }
                Ok(())
            }
        },
        Commands::AnalyzeVoiceLeading { input } => cmd_analyze_voice_leading(input),
        Commands::AnalyzeSetClasses { input } => cmd_analyze_set_classes(input),
        Commands::AnalyzeFeatures { input } => cmd_analyze_features(input),
        Commands::AnalyzeSelection {
            input,
            selection,
            chordify,
            analyses,
        } => cmd_analyze_selection(input, selection, *chordify, analyses),
        Commands::Chordify {
            input,
            output,
            selection,
        } => {
            let score = parse_score(input)?;
            let selected = selection.select(&score)?;
            write_score(&acorde_analysis::chordify_score(&selected), output)?;
            eprintln!("wrote '{}'", output.display());
            Ok(())
        }
        Commands::AnalyzeRoman {
            input,
            key,
            local,
            secondary,
        } => cmd_analyze_roman(input, key.as_deref(), *local, *secondary),
        Commands::AnalyzeMelody { input } => cmd_analyze_melody(input),
        Commands::ReadRomantext { input, rntxt } => cmd_read_romantext(input, *rntxt),
        Commands::ReadDcmlHarmonies { input } => cmd_read_dcml_harmonies(input),
        Commands::SearchMelody {
            input,
            pattern,
            rhythm,
            names,
            part,
            staff,
            encodings,
        } => cmd_search_melody(input, pattern, *rhythm, *names, *part, *staff, *encodings),
        Commands::CountPitches { input, attribute } => cmd_count_pitches(input, attribute),
        Commands::CountLengths { input, part, staff } => cmd_count_lengths(input, *part, *staff),
        Commands::MostCommonRhythms { input, part, staff } => {
            cmd_most_common_rhythms(input, *part, *staff)
        }
        Commands::SimilarMelodies {
            query,
            candidates,
            method,
            part,
            staff,
        } => cmd_similar_melodies(query, candidates, method, *part, *staff),
        Commands::RealizeRoman { figure, key } => cmd_realize_roman(figure, key),
        Commands::RealizeChordSymbol { figure } => cmd_realize_chord_symbol(figure),
        Commands::RealizeFiguredBass {
            line,
            key,
            mode,
            parts,
            max_pitch,
            limit,
            rules,
        } => cmd_realize_figured_bass(line, key, mode, *parts, max_pitch, *limit, rules),
        Commands::Scale {
            kind,
            tonic,
            min,
            max,
            direction,
        } => cmd_scale(
            kind,
            tonic,
            min.as_deref(),
            max.as_deref(),
            direction.as_deref(),
        ),
        Commands::DeriveScale { kind, pitches } => cmd_derive_scale(kind, pitches),
        Commands::AnalyzeKeyProfile {
            input,
            profile,
            window,
            no_overlap,
            floating_radius,
        } => cmd_analyze_key_profile(input, *profile, *window, *no_overlap, *floating_radius),
        Commands::AnalyzeLocalKeys {
            input,
            radius,
            method,
        } => cmd_analyze_local_keys(input, *radius, *method),
        Commands::Benchmark {
            manifest,
            fail_on_mismatch,
            expected_fingerprint,
            timing_repetitions,
            cpu_label,
        } => cmd_benchmark(
            manifest,
            *fail_on_mismatch,
            expected_fingerprint.as_deref(),
            *timing_repetitions,
            cpu_label.as_deref(),
        ),
        Commands::EngraveRhythm {
            input,
            output,
            three_two,
        } => {
            let score = parse_score(input)?;
            let grouping = if *three_two { [3, 2] } else { [2, 3] };
            let engraved = acorde_core::model::rhythm_engraving::engrave_rhythm(&score, grouping)
                .map_err(|e| e.to_string())?;
            write_score(&engraved, output)
        }
        Commands::PerformerEdition {
            input,
            request,
            output,
        } => cmd_performer_edition(input, request, output),
        Commands::Extract {
            input,
            output,
            part,
        } => cmd_extract(input, output, *part),
        Commands::Transpose {
            input,
            output,
            semitones,
        } => cmd_transpose(input, output, *semitones),
        Commands::Normalize { input, output } => cmd_normalize(input, output),
        Commands::TabPosition {
            input,
            output,
            part,
            staff,
            measure,
            voice,
            note,
            string,
            fret,
            clear,
        } => cmd_tab_position(
            input, output, *part, *staff, *measure, *voice, *note, *string, *fret, *clear,
        ),
        Commands::AutoTab { input, output } => cmd_auto_tab(input, output),
        Commands::AutoTabReport { input, output } => cmd_auto_tab_report(input, output),
        Commands::TabPerformanceReport {
            input,
            bpm,
            fail_on_diagnostics,
        } => cmd_tab_performance_report(input, *bpm, *fail_on_diagnostics),
        Commands::PlaybackReport {
            input,
            bpm,
            fermata_multiplier,
            loop_start,
            loop_end,
        } => cmd_playback_report(input, *bpm, *fermata_multiplier, *loop_start, *loop_end),
        Commands::AudioRender {
            input,
            soundfont,
            output,
            sample_rate,
            channels,
            release_tail_ms,
            full_sf2,
            realize_ornaments,
            normalize_peak_dbfs,
        } => cmd_audio_render(
            input,
            soundfont,
            output,
            AudioRenderOptions {
                sample_rate: *sample_rate,
                channels: *channels,
                release_tail_ms: *release_tail_ms,
                full_sf2: *full_sf2,
                realize_ornaments: *realize_ornaments,
                normalize_peak_dbfs: *normalize_peak_dbfs,
            },
        ),
        Commands::PlaybackCompare {
            expected,
            actual,
            start_tolerance,
            duration_tolerance,
            fail_on_mismatch,
        } => cmd_playback_compare(
            expected,
            actual,
            *start_tolerance,
            *duration_tolerance,
            *fail_on_mismatch,
        ),
        Commands::FingeringReport { input, policy } => cmd_fingering_report(input, policy),
        Commands::ExportReport { input, output } => cmd_export_report(input, output),
        Commands::CompatibilityReport {
            source,
            candidate,
            fail_on_differences,
            fail_on_loss,
        } => cmd_compatibility_report(source, candidate, *fail_on_differences, *fail_on_loss),
        Commands::Mcp { roots, allow_write } => mcp::serve(roots, *allow_write),
    }
}

// ── parse ─────────────────────────────────────────────────────────────────────

fn parse_score(path: &Path) -> Result<Score, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let data = std::fs::read(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))?;

    match ext.as_str() {
        "xml" | "musicxml" => {
            let xml = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_musicxml(&xml).map_err(|e| e.to_string())
        }
        "mxl" => acorde_io::parse_mxl(&data).map_err(|e| e.to_string()),
        "gp" | "gpx" | "gp3" | "gp4" | "gp5" => {
            acorde_io::parse_gp(&data).map_err(|e| e.to_string())
        }
        "mid" | "midi" => acorde_io::parse_midi(&data).map_err(|e| e.to_string()),
        "abc" => {
            let text = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_abc(&text).map_err(|e| e.to_string())
        }
        "mei" => {
            let text = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_mei(&text).map_err(|e| e.to_string())
        }
        "krn" => {
            let text = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_kern(&text).map_err(|e| e.to_string())
        }
        "pae" => {
            let text = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_pae(&text).map_err(|e| e.to_string())
        }
        "mscz" => acorde_io::parse_mscz(&data).map_err(|e| e.to_string()),
        "mscx" => {
            let xml = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            acorde_io::parse_mscx(&xml).map_err(|e| e.to_string())
        }
        other => Err(format!("unsupported input format: '.{other}'")),
    }
}

fn parse_report(path: &Path) -> Result<ImportReport, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let data = std::fs::read(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    match ext.as_str() {
        "xml" | "musicxml" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_musicxml_with_report(&text).map_err(|e| e.to_string())
        }
        "mxl" => acorde_io::parse_mxl_with_report(&data).map_err(|e| e.to_string()),
        "gp" | "gpx" | "gp3" | "gp4" | "gp5" => {
            acorde_io::parse_gp_with_report(&data).map_err(|e| e.to_string())
        }
        "mid" | "midi" => acorde_io::parse_midi_with_report(&data).map_err(|e| e.to_string()),
        "abc" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_abc_with_report(&text).map_err(|e| e.to_string())
        }
        "mei" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_mei_with_report(&text).map_err(|e| e.to_string())
        }
        "krn" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_kern_with_report(&text).map_err(|e| e.to_string())
        }
        "pae" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_pae_with_report(&text).map_err(|e| e.to_string())
        }
        "mscz" => acorde_io::parse_mscz_with_report(&data).map_err(|e| e.to_string()),
        "mscx" => {
            let text = acorde_io::decode_xml_text(&data).map_err(|e| e.to_string())?;
            acorde_io::parse_mscx_with_report(&text).map_err(|e| e.to_string())
        }
        other => Err(format!("unsupported input format: '.{other}'")),
    }
}

fn cmd_report(input: &Path) -> Result<(), String> {
    let report = parse_report(input)?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("report serialization failed: {e}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_preflight(input: &Path, fail_on_issues: bool) -> Result<(), String> {
    let score = parse_score(input)?;
    let issues = acorde_render_svg::render_preflight(&score);
    serde_json::to_writer_pretty(std::io::stdout(), &issues)
        .map_err(|e| format!("preflight serialization failed: {e}"))?;
    println!();
    if fail_on_issues && !issues.is_empty() {
        return Err(format!(
            "renderer preflight found {} issue(s)",
            issues.len()
        ));
    }
    Ok(())
}

fn cmd_render(
    input: &Path,
    output: &Path,
    width: f32,
    staff_size: f32,
    measures_per_system: usize,
    interactive: bool,
    auto_beams: bool,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let options = acorde_render_svg::SvgRenderOptions {
        width,
        staff_size,
        measures_per_system,
        interactive,
    };
    let svg = if auto_beams {
        acorde_render_svg::render_svg_with_config(
            &score,
            &acorde_render_svg::SvgRenderConfig::new(options).with_auto_beams(),
        )
    } else {
        acorde_render_svg::render_svg(&score, &options)
    }
    .map_err(|e| format!("SVG rendering failed: {e}"))?;
    std::fs::write(output, svg).map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
    println!("rendered '{}' to '{}'", input.display(), output.display());
    Ok(())
}

struct PreviewArgs {
    measures: usize,
    width: f32,
    staff_size: f32,
    measures_per_system: Option<usize>,
    title: bool,
    interactive: bool,
}

fn cmd_preview(input: &Path, output: &Path, args: PreviewArgs) -> Result<(), String> {
    let score = parse_score(input)?;
    let mut options = acorde_render_svg::PreviewOptions::new(args.measures)
        .with_width(args.width)
        .with_staff_size(args.staff_size)
        .with_title(args.title)
        .with_interactive(args.interactive);
    if let Some(measures_per_system) = args.measures_per_system {
        options = options.with_measures_per_system(measures_per_system);
    }
    let svg = acorde_render_svg::render_preview_svg(&score, &options)
        .map_err(|e| format!("SVG preview rendering failed: {e}"))?;
    std::fs::write(output, svg).map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
    println!(
        "rendered preview of '{}' to '{}'",
        input.display(),
        output.display()
    );
    Ok(())
}

#[derive(Debug, Serialize)]
struct RenderReportSummary {
    render_report_schema_version: u32,
    schema_version: u32,
    input_format: String,
    input_path: String,
    output_path: String,
    rendered: bool,
    svg_byte_count: usize,
    svg_fingerprint: Option<String>,
    render_error: Option<String>,
    import_warning_count: usize,
    import_error_count: usize,
    import_loss_count: usize,
    import_diagnostics: Vec<acorde_io::Diagnostic>,
    renderer_issues: Vec<acorde_render_svg::RenderPreflightIssue>,
}

fn render_report_summary(
    input: &Path,
    output: &Path,
    width: f32,
    staff_size: f32,
    measures_per_system: usize,
    interactive: bool,
) -> Result<RenderReportSummary, String> {
    let import = parse_report(input)?;
    let renderer_issues = acorde_render_svg::render_preflight(&import.score);
    let options = acorde_render_svg::SvgRenderOptions {
        width,
        staff_size,
        measures_per_system,
        interactive,
    };
    let (rendered, svg_byte_count, svg_fingerprint, render_error) =
        match acorde_render_svg::render_svg(&import.score, &options) {
            Ok(svg) => {
                let byte_count = svg.len();
                let fingerprint = bytes_fingerprint(svg.as_bytes());
                std::fs::write(output, svg)
                    .map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
                (true, byte_count, Some(fingerprint), None)
            }
            Err(error) => (false, 0, None, Some(error.to_string())),
        };
    let import_warning_count = import.warning_count();
    let import_error_count = import.error_count();
    let import_loss_count = import.loss_count();
    Ok(RenderReportSummary {
        render_report_schema_version: RENDER_REPORT_SCHEMA_VERSION,
        schema_version: import.schema_version,
        input_format: import.format,
        input_path: input.display().to_string(),
        output_path: output.display().to_string(),
        rendered,
        svg_byte_count,
        svg_fingerprint,
        render_error,
        import_warning_count,
        import_error_count,
        import_loss_count,
        import_diagnostics: import.diagnostics,
        renderer_issues,
    })
}

fn cmd_render_report(
    input: &Path,
    output: &Path,
    width: f32,
    staff_size: f32,
    measures_per_system: usize,
    interactive: bool,
    fail_on_issues: bool,
) -> Result<(), String> {
    let report = render_report_summary(
        input,
        output,
        width,
        staff_size,
        measures_per_system,
        interactive,
    )?;
    let has_issues = !report.import_diagnostics.is_empty()
        || !report.renderer_issues.is_empty()
        || report.render_error.is_some();
    println!(
        "{}",
        serde_json::to_string_pretty(&report)
            .map_err(|e| format!("render report serialization failed: {e}"))?
    );
    if fail_on_issues && has_issues {
        return Err("render report found import or renderer issue(s)".to_string());
    }
    Ok(())
}

fn cmd_print_report(input: &Path, options: PrintReportOptions<'_>) -> Result<(), String> {
    let import = parse_report(input)?;
    let config = build_print_config(&options)?;
    let layout = acorde_layout::compute_print_layout(&import.score, &config)
        .map_err(|e| format!("print layout failed: {e}"))?;
    let renderer_issues = acorde_render_svg::render_preflight(&import.score);
    let has_issues = !import.diagnostics.is_empty() || !renderer_issues.is_empty();
    let import_warning_count = import.warning_count();
    let import_error_count = import.error_count();
    let import_loss_count = import.loss_count();
    let report = PrintReportSummary {
        print_report_schema_version: PRINT_REPORT_SCHEMA_VERSION,
        import_report_schema_version: import.schema_version,
        score_schema_version: import.score.schema_version,
        input_format: import.format,
        input_path: input.display().to_string(),
        import_warning_count,
        import_error_count,
        import_loss_count,
        import_diagnostics: import.diagnostics,
        renderer_issues,
        layout,
    };
    serde_json::to_writer_pretty(std::io::stdout(), &report)
        .map_err(|e| format!("print report serialization failed: {e}"))?;
    println!();
    if options.fail_on_issues && has_issues {
        return Err("print report found import or renderer issue(s)".to_string());
    }
    Ok(())
}

fn build_print_config(
    options: &PrintReportOptions<'_>,
) -> Result<acorde_layout::PrintConfig, String> {
    let preset = match options.preset {
        PrintPresetArg::A4Score if options.part.is_some() => {
            return Err("--part requires an extracted-part preset".to_string());
        }
        PrintPresetArg::LetterScore if options.part.is_some() => {
            return Err("--part requires an extracted-part preset".to_string());
        }
        PrintPresetArg::A4Score => acorde_layout::PrintPreset::A4Score,
        PrintPresetArg::LetterScore => acorde_layout::PrintPreset::LetterScore,
        PrintPresetArg::A4Part => acorde_layout::PrintPreset::A4Part {
            part_index: options
                .part
                .ok_or("--part is required for --preset a4-part")?,
        },
        PrintPresetArg::LetterPart => acorde_layout::PrintPreset::LetterPart {
            part_index: options
                .part
                .ok_or("--part is required for --preset letter-part")?,
        },
    };
    let mut config = preset.config_with_title_page(options.title_page);
    config.measures_per_system = options.measures_per_system;
    config.systems_per_page = options.systems_per_page;
    config.scale = options.scale;
    config.first_system_measures = options.first_system_measures;
    config.system_height_policy = match options.system_height_policy {
        PrintSystemHeightPolicyArg::StaffAware => acorde_layout::SystemHeightPolicy::StaffAware,
        PrintSystemHeightPolicyArg::Fixed => acorde_layout::SystemHeightPolicy::Fixed,
    };
    config.final_page_policy = match options.final_page_policy {
        PrintFinalPagePolicyArg::AllowSingleSystem => {
            acorde_layout::FinalPagePolicy::AllowSingleSystem
        }
        PrintFinalPagePolicyArg::Balance => acorde_layout::FinalPagePolicy::Balance,
    };
    config.notation_break_policy = match options.notation_break_policy {
        PrintNotationBreakPolicyArg::Preserve => acorde_layout::NotationBreakPolicy::Preserve,
        PrintNotationBreakPolicyArg::KeepVoltaTogether => {
            acorde_layout::NotationBreakPolicy::KeepVoltaTogether
        }
        PrintNotationBreakPolicyArg::KeepRepeatsTogether => {
            acorde_layout::NotationBreakPolicy::KeepRepeatsTogether
        }
    };
    config.pickup_policy = match options.pickup_policy {
        PrintPickupPolicyArg::Auto => acorde_layout::PickupPolicy::Auto,
        PrintPickupPolicyArg::Preserve => acorde_layout::PickupPolicy::Preserve,
        PrintPickupPolicyArg::DetectFirstMeasure => acorde_layout::PickupPolicy::DetectFirstMeasure,
    };
    config.publication.running_title = options.running_title.map(str::to_owned);
    config.publication.header_text = options.header_text.map(str::to_owned);
    config.publication.footer_text = options.footer_text.map(str::to_owned);
    config.publication.page_number_in_footer = options.page_number_in_footer;
    config.publication.show_part_names = options.show_part_names;
    Ok(config)
}

fn cmd_analyze(input: &Path, rank_tied_keys: bool, aarden_essen_keys: bool) -> Result<(), String> {
    let score = parse_score(input)?;
    let mut analysis = acorde_analysis::analyze_score(&score);
    if aarden_essen_keys {
        analysis.key_estimates = acorde_analysis::estimate_keys_with_aarden_essen_profile(&score);
    } else if rank_tied_keys {
        analysis.key_estimates = acorde_analysis::estimate_keys_with_tonal_profile(&score);
    }
    let json = serde_json::to_string_pretty(&analysis)
        .map_err(|e| format!("analysis serialization failed: {e}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_analyze_vertical(
    input: &Path,
    infer_key: bool,
    arpeggiated_bars: bool,
) -> Result<(), String> {
    let report = vertical_report(input, infer_key, arpeggiated_bars)?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("vertical analysis serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn vertical_report(
    input: &Path,
    infer_key: bool,
    arpeggiated_bars: bool,
) -> Result<serde_json::Value, String> {
    let score = parse_score(input)?;
    let inferred_key = if infer_key {
        acorde_analysis::estimate_keys_with_aarden_essen_profile(&score)
            .first()
            .map(|candidate| candidate.key.clone())
    } else {
        None
    };
    let analysis = match (inferred_key.as_ref(), arpeggiated_bars) {
        (Some(key), true) => acorde_analysis::analyze_arpeggiated_bars_in_key_report(&score, key),
        (None, true) => acorde_analysis::analyze_arpeggiated_bars_report(&score),
        (Some(key), false) => {
            acorde_analysis::analyze_vertical_sonorities_in_key_report(&score, key)
        }
        (None, false) => acorde_analysis::analyze_vertical_sonorities_report(&score),
    };
    let report = serde_json::json!({
        "schema_version": 3,
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "key_source": if inferred_key.is_some() { "aarden-essen-first-candidate" } else { "written" },
        "global_key": inferred_key,
        "arpeggiated_bars": arpeggiated_bars,
        "sonorities": analysis.sonorities,
        "timeline_issues": analysis.timeline_issues,
    });
    Ok(report)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum CadenceMethod {
    Vertical,
    Phrase,
    /// Authentic and half cadences from the learned DCML detector
    Learned,
    /// Candidate features of the learned detector, one JSON line per slice (training).
    #[value(hide = true)]
    Features,
}

fn cmd_analyze_phrase_cadences(input: &Path, infer_key: bool) -> Result<(), String> {
    if infer_key {
        return Err("--infer-key applies only to --method vertical; the phrase method always uses local keys".into());
    }
    let score = parse_score(input)?;
    let report = serde_json::json!({
        "schema_version": 1,
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "method": "phrase",
        "key_source": "aarden-essen-local-window-radius-4",
        "phrase_cadences": acorde_analysis::analyze_phrase_cadences(&score),
    });
    let json = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("cadence analysis serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_analyze_cadences(input: &Path, infer_key: bool) -> Result<(), String> {
    let score = parse_score(input)?;
    let inferred_key = if infer_key {
        acorde_analysis::estimate_keys_with_aarden_essen_profile(&score)
            .first()
            .map(|candidate| candidate.key.clone())
    } else {
        None
    };
    let analysis = match inferred_key.as_ref() {
        Some(key) => acorde_analysis::analyze_vertical_cadences_in_key_report(&score, key),
        None => acorde_analysis::analyze_vertical_cadences_report(&score),
    };
    let report = serde_json::json!({
        "schema_version": 1,
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "key_source": if inferred_key.is_some() { "aarden-essen-first-candidate" } else { "written" },
        "global_key": inferred_key,
        "vertical_chord_mode": "arpeggiated-bars",
        "cadence_candidates": analysis.cadence_candidates,
        "timeline_issues": analysis.timeline_issues,
    });
    let json = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("cadence analysis serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_analyze_voice_leading(input: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let quartets = acorde_analysis::analyze_voice_leading_quartets(&score);
    let output = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "quartets": quartets,
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("voice-leading serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_analyze_features(input: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let output = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "features": acorde_analysis::extract_features(&score),
        "native_features": acorde_analysis::extract_native_features(&score),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("feature serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_analyze_set_classes(input: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let output = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "set_classes": acorde_analysis::analyze_set_classes(&score),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("set-class serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

/// Which parts, staves, voices and bars to analyze (all when omitted).
#[derive(clap::Args, Debug, Clone, Default)]
struct SelectionArgs {
    /// Zero-based part indices, e.g. `0,2`
    #[arg(long, value_delimiter = ',')]
    parts: Option<Vec<usize>>,
    /// Zero-based `part:staff` pairs, e.g. `0:1`
    #[arg(long, value_delimiter = ',')]
    staves: Option<Vec<String>>,
    /// Voice slots 0-3, e.g. `0`
    #[arg(long, value_delimiter = ',')]
    voices: Option<Vec<usize>>,
    /// Physical bars, zero-based and inclusive, e.g. `4-11` or `7`
    #[arg(long)]
    measures: Option<String>,
}

impl SelectionArgs {
    fn selection(&self) -> Result<acorde_analysis::ScoreSelection, String> {
        let mut selection = acorde_analysis::ScoreSelection::new();
        if let Some(parts) = &self.parts {
            selection = selection.with_parts(parts.iter().copied());
        }
        if let Some(staves) = &self.staves {
            let pairs = staves
                .iter()
                .map(|pair| {
                    let (part, staff) = pair
                        .split_once(':')
                        .ok_or_else(|| format!("--staves expects part:staff, got {pair}"))?;
                    Ok((
                        part.trim()
                            .parse()
                            .map_err(|_| format!("invalid part in {pair}"))?,
                        staff
                            .trim()
                            .parse()
                            .map_err(|_| format!("invalid staff in {pair}"))?,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?;
            selection = selection.with_staves(pairs);
        }
        if let Some(voices) = &self.voices {
            selection = selection.with_voices(voices.iter().copied());
        }
        if let Some(range) = &self.measures {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            let first = first
                .trim()
                .parse()
                .map_err(|_| format!("invalid --measures {range}"))?;
            let last = last
                .trim()
                .parse()
                .map_err(|_| format!("invalid --measures {range}"))?;
            selection = selection.with_measures(first, last);
        }
        Ok(selection)
    }

    fn select(&self, score: &Score) -> Result<Score, String> {
        acorde_analysis::select_score(score, &self.selection()?).map_err(|error| error.to_string())
    }
}

#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
enum SelectionAnalysis {
    Summary,
    Slices,
    SetClasses,
    Key,
    LocalKeys,
    Roman,
    Cadences,
    LearnedCadences,
    Melody,
    VoiceLeading,
    Features,
}

fn selection_report(
    score: &Score,
    selection: &SelectionArgs,
    chordify: bool,
    analyses: &[SelectionAnalysis],
) -> Result<serde_json::Value, String> {
    use acorde_analysis as a;
    let selected = selection.select(score)?;
    let target = if chordify {
        a::chordify_score(&selected)
    } else {
        selected
    };
    let json = |value: Result<serde_json::Value, serde_json::Error>| {
        value.map_err(|error| format!("analysis serialization failed: {error}"))
    };
    let mut results = serde_json::Map::new();
    for analysis in analyses {
        let (name, value) = match analysis {
            SelectionAnalysis::Summary => (
                "summary",
                json(serde_json::to_value(a::analyze_score(&target)))?,
            ),
            SelectionAnalysis::Slices => {
                ("slices", json(serde_json::to_value(a::chordify(&target)))?)
            }
            SelectionAnalysis::SetClasses => (
                "set_classes",
                json(serde_json::to_value(a::analyze_set_classes(&target)))?,
            ),
            SelectionAnalysis::Key => (
                "key",
                json(serde_json::to_value(
                    a::estimate_keys_with_aarden_essen_profile(&target)
                        .into_iter()
                        .take(3)
                        .collect::<Vec<_>>(),
                ))?,
            ),
            SelectionAnalysis::LocalKeys => (
                "local_keys",
                json(serde_json::to_value(a::estimate_local_key_regions(&target)))?,
            ),
            SelectionAnalysis::Roman => (
                "roman_numerals",
                json(serde_json::to_value(a::analyze_roman_numerals(
                    &target,
                    &a::RomanKeySource::Global,
                    false,
                )))?,
            ),
            SelectionAnalysis::Cadences => (
                "phrase_cadences",
                json(serde_json::to_value(a::analyze_phrase_cadences(&target)))?,
            ),
            SelectionAnalysis::LearnedCadences => (
                "learned_cadences",
                json(serde_json::to_value(a::analyze_learned_cadences(&target)))?,
            ),
            SelectionAnalysis::Melody => (
                "melody",
                json(serde_json::to_value(a::analyze_melody(&target)))?,
            ),
            SelectionAnalysis::VoiceLeading => (
                "voice_leading",
                json(serde_json::to_value(a::analyze_voice_leading_quartets(
                    &target,
                )))?,
            ),
            SelectionAnalysis::Features => (
                "features",
                json(serde_json::to_value(a::extract_features(&target)))?,
            ),
        };
        results.insert(name.to_string(), value);
    }
    Ok(serde_json::json!({
        "schema_version": 1,
        "score_fingerprint": a::score_fingerprint(score),
        "selection": selection.selection()?,
        "chordified": chordify,
        "results": results,
    }))
}

fn cmd_analyze_selection(
    input: &Path,
    selection: &SelectionArgs,
    chordify: bool,
    analyses: &[SelectionAnalysis],
) -> Result<(), String> {
    let score = parse_score(input)?;
    let report = selection_report(&score, selection, chordify, analyses)?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("analysis serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_analyze_roman(
    input: &Path,
    key: Option<&str>,
    local: Option<usize>,
    secondary: bool,
) -> Result<(), String> {
    use acorde_analysis::{RomanKeySource, SpelledKey};
    let source = match (key, local) {
        (Some(name), _) => RomanKeySource::Fixed(
            SpelledKey::parse(name).ok_or_else(|| format!("unrecognized key name: {name}"))?,
        ),
        (None, Some(radius)) => RomanKeySource::Local(radius),
        (None, None) => RomanKeySource::Global,
    };
    let score = parse_score(input)?;
    let output = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "roman_numerals": acorde_analysis::analyze_roman_numerals(&score, &source, secondary),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("roman numeral serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn romantext_chord_json(chord: &acorde_analysis::RomanTextChord) -> serde_json::Value {
    let mut value = serde_json::json!({
        "figure": chord.figure,
        "key": chord.key_name(),
        "pitches": chord.pitch_names(),
    });
    if let Some(pivot) = &chord.pivot {
        value["pivot"] = serde_json::json!({ "figure": pivot.figure, "key": pivot.key_name() });
    }
    value
}

fn cmd_read_romantext(input: &Path, rntxt: bool) -> Result<(), String> {
    let bytes = std::fs::read(input).map_err(|error| format!("{}: {error}", input.display()))?;
    // music21 tries UTF-8 first and falls back to Latin-1.
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => error.into_bytes().iter().map(|&b| char::from(b)).collect(),
    };
    let analysis = acorde_analysis::parse_romantext(&text).map_err(|error| error.to_string())?;
    if rntxt {
        print!("{}", acorde_analysis::write_romantext(&analysis));
        return Ok(());
    }
    let measures: Vec<serde_json::Value> = analysis
        .measures
        .iter()
        .map(|measure| {
            let events: Vec<serde_json::Value> = measure
                .events
                .iter()
                .map(|event| {
                    let mut value = match &event.chord {
                        Some(chord) => romantext_chord_json(chord),
                        None => serde_json::json!({ "rest": true }),
                    };
                    value["offset"] = event.offset.into();
                    value["length"] = event.length.into();
                    value
                })
                .collect();
            serde_json::json!({
                "number": measure.number,
                "suffix": measure.suffix,
                "time_signature": measure.time_signature.as_ref().map(|m| m.ratio()),
                "events": events,
            })
        })
        .collect();
    let output = serde_json::json!({
        "metadata": analysis.metadata,
        "measures": measures,
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("RomanText serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn parse_search_pattern(text: &str) -> Result<Vec<acorde_analysis::SearchItem>, String> {
    text.split_whitespace()
        .map(|token| {
            if token == "*" {
                return Ok(acorde_analysis::SearchItem::new(None, None));
            }
            let (name, length) = token.split_once(':').unwrap_or((token, "*"));
            let length = if length == "*" {
                None
            } else {
                Some(match length.split_once('/') {
                    Some((n, d)) => {
                        let n: f64 = n.parse().map_err(|_| format!("invalid length {length}"))?;
                        let d: f64 = d.parse().map_err(|_| format!("invalid length {length}"))?;
                        n / d
                    }
                    None => length
                        .parse()
                        .map_err(|_| format!("invalid length {length}"))?,
                })
            };
            let name = (name != "*").then_some(name);
            Ok(acorde_analysis::SearchItem::new(name, length))
        })
        .collect()
}

fn code_points(text: &str) -> Vec<u32> {
    text.chars().map(|c| c as u32).collect()
}

fn cmd_search_melody(
    input: &Path,
    pattern: &str,
    rhythm: bool,
    names: bool,
    part: usize,
    staff: usize,
    encodings: bool,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let events = acorde_analysis::staff_search_events(&score, part, staff);
    let items = parse_search_pattern(pattern)?;
    let found = if items.is_empty() {
        Vec::new()
    } else if rhythm {
        acorde_analysis::rhythmic_search(&events, &items)
    } else if names {
        acorde_analysis::note_name_search(&events, &items)
    } else {
        acorde_analysis::note_name_rhythmic_search(&events, &items)
    };
    let matches: Vec<serde_json::Value> = found
        .iter()
        .map(|&start| {
            serde_json::json!({
                "start": start,
                "measure": events[start].measure,
                "address": events[start].address,
            })
        })
        .collect();
    let mut output = serde_json::json!({ "events": events.len(), "matches": matches });
    if encodings {
        output["encodings"] = serde_json::json!({
            "notes": code_points(&acorde_analysis::translate_stream_to_string(&events)),
            "no_rhythm": code_points(&acorde_analysis::translate_stream_to_string_no_rhythm(&events)),
            "only_rhythm": code_points(&acorde_analysis::translate_stream_to_string_only_rhythm(&events)),
            "diatonic": acorde_analysis::translate_diatonic_stream_to_string(&events),
            "intervals_and_speed": code_points(&acorde_analysis::translate_intervals_and_speed(&events)),
        });
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_count_pitches(input: &Path, attribute: &str) -> Result<(), String> {
    use acorde_analysis::PitchAttribute;
    let attribute = match attribute {
        "name" => PitchAttribute::Name,
        "name-with-octave" => PitchAttribute::NameWithOctave,
        "step" => PitchAttribute::Step,
        "octave" => PitchAttribute::Octave,
        "pitch-class" => PitchAttribute::PitchClass,
        "midi" => PitchAttribute::Midi,
        other => return Err(format!("unknown pitch attribute {other}")),
    };
    let score = parse_score(input)?;
    let counts = acorde_analysis::pitch_attribute_count(&score, attribute);
    println!(
        "{}",
        serde_json::to_string_pretty(&counts).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_count_lengths(input: &Path, part: usize, staff: usize) -> Result<(), String> {
    let score = parse_score(input)?;
    let counts = acorde_analysis::quarter_length_count(&score, part, staff);
    println!(
        "{}",
        serde_json::to_string_pretty(&counts).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_most_common_rhythms(input: &Path, part: usize, staff: usize) -> Result<(), String> {
    let score = parse_score(input)?;
    let rhythms = acorde_analysis::most_common_measure_rhythms(&score, part, staff);
    let rows: Vec<serde_json::Value> = rhythms
        .iter()
        .map(|r| {
            serde_json::json!({
                "count": r.count,
                "rhythm": code_points(&r.rhythm_string),
                "measures": r.measures,
            })
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_similar_melodies(
    query: &Path,
    candidates: &[PathBuf],
    method: &str,
    part: usize,
    staff: usize,
) -> Result<(), String> {
    let method = match method {
        "notes" => acorde_analysis::ApproximateSearch::Notes,
        "no-rhythm" => acorde_analysis::ApproximateSearch::NoRhythm,
        "only-rhythm" => acorde_analysis::ApproximateSearch::OnlyRhythm,
        "weighted" => acorde_analysis::ApproximateSearch::Weighted,
        other => return Err(format!("unknown method {other}")),
    };
    let events = |path: &Path| -> Result<Vec<acorde_analysis::SearchEvent>, String> {
        Ok(acorde_analysis::staff_search_events(
            &parse_score(path)?,
            part,
            staff,
        ))
    };
    let query_events = events(query)?;
    let candidate_events = candidates
        .iter()
        .map(|path| events(path))
        .collect::<Result<Vec<_>, _>>()?;
    let ranked = acorde_analysis::approximate_note_search(&query_events, &candidate_events, method);
    let rows: Vec<serde_json::Value> = ranked
        .iter()
        .map(|&(index, ratio)| {
            serde_json::json!({ "file": candidates[index].display().to_string(), "match_probability": ratio })
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_read_dcml_harmonies(input: &Path) -> Result<(), String> {
    let text =
        std::fs::read_to_string(input).map_err(|error| format!("{}: {error}", input.display()))?;
    let rows = acorde_analysis::read_dcml_harmonies(&text).map_err(|error| error.to_string())?;
    let rows: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let mut value = serde_json::json!({
                "mn": row.measure_number,
                "volta": row.volta,
                "beat": row.beat,
                "label": row.label,
            });
            match (&row.reading, row.music21_names()) {
                (_, Some((figure, key, pitches))) => {
                    value["figure"] = figure.into();
                    value["key"] = key.into();
                    value["pitches"] = pitches.into();
                }
                (acorde_analysis::DcmlReading::NoChord, None) => {
                    value["no_chord"] = true.into();
                }
                (acorde_analysis::DcmlReading::Unreadable { reason }, None) => {
                    value["error"] = reason.clone().into();
                }
                _ => {}
            }
            value
        })
        .collect();
    let json = serde_json::to_string_pretty(&rows)
        .map_err(|error| format!("DCML serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_realize_chord_symbol(figure: &str) -> Result<(), String> {
    let chord = acorde_analysis::realize_chord_symbol(figure).map_err(|error| error.to_string())?;
    let name = |p: &acorde_core::Pitch| format!("{}{}", acorde_analysis::pitch_name(p), p.octave);
    let output = serde_json::json!({
        "figure": figure,
        "kind": chord.kind,
        "root": name(&chord.root),
        "bass": name(&chord.bass),
        "pitches": chord.pitch_names(),
        "modifications": chord.modifications,
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("chord symbol serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn figured_bass_rules(settings: &[String]) -> Result<acorde_analysis::FiguredBassRules, String> {
    let mut rules = acorde_analysis::FiguredBassRules::default();
    for setting in settings {
        let (name, value) = setting
            .split_once('=')
            .ok_or_else(|| format!("rule must be name=value: {setting}"))?;
        let flag = || match value {
            "true" | "1" => Ok(true),
            "false" | "0" => Ok(false),
            _ => Err(format!("rule {name} needs true or false, not {value}")),
        };
        match name {
            "forbidIncompletePossibilities" => rules.forbid_incomplete_possibilities = flag()?,
            "forbidVoiceCrossing" => rules.forbid_voice_crossing = flag()?,
            "forbidParallelFifths" => rules.forbid_parallel_fifths = flag()?,
            "forbidParallelOctaves" => rules.forbid_parallel_octaves = flag()?,
            "forbidHiddenFifths" => rules.forbid_hidden_fifths = flag()?,
            "forbidHiddenOctaves" => rules.forbid_hidden_octaves = flag()?,
            "forbidVoiceOverlap" => rules.forbid_voice_overlap = flag()?,
            "upperPartsRemainSame" => rules.upper_parts_remain_same = flag()?,
            "resolveDominantSeventhProperly" => rules.resolve_dominant_seventh_properly = flag()?,
            "resolveDiminishedSeventhProperly" => {
                rules.resolve_diminished_seventh_properly = flag()?
            }
            "resolveAugmentedSixthProperly" => rules.resolve_augmented_sixth_properly = flag()?,
            "doubledRootInDim7" => rules.doubled_root_in_dim7 = flag()?,
            "applySinglePossibRulesToResolution" => {
                rules.apply_single_possib_rules_to_resolution = flag()?
            }
            "restrictDoublingsInItalianA6Resolution" => {
                rules.restrict_doublings_in_italian_a6_resolution = flag()?
            }
            "upperPartsMaxSemitoneSeparation" => {
                rules.upper_parts_max_semitone_separation = match value {
                    "none" => None,
                    number => Some(
                        number
                            .parse()
                            .map_err(|_| format!("{name} needs a number or none"))?,
                    ),
                }
            }
            "partMovementLimits" => {
                rules.part_movement_limits = value
                    .split(',')
                    .map(|pair| {
                        let (part, limit) = pair.split_once(':')?;
                        Some((part.trim().parse().ok()?, limit.trim().parse().ok()?))
                    })
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| format!("{name} needs part:semitones pairs, not {value}"))?
            }
            other => return Err(format!("unknown figured-bass rule: {other}")),
        }
    }
    Ok(rules)
}

fn cmd_realize_figured_bass(
    line: &str,
    key: &str,
    mode: &str,
    parts: usize,
    max_pitch: &str,
    limit: usize,
    rules: &[String],
) -> Result<(), String> {
    let tonic = scale_pitch(key)?;
    let mode = scale_kind(mode)?;
    let max = scale_pitch(max_pitch)?;
    let notes = line
        .split_whitespace()
        .map(|item| {
            let (bass, figures) = item.split_once(':').unwrap_or((item, ""));
            Ok(acorde_analysis::FiguredBassNote::new(
                scale_pitch(bass)?,
                figures,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let rules = figured_bass_rules(rules)?;
    let realization =
        acorde_analysis::realize_figured_bass(&tonic, mode, &notes, &rules, parts, &max)
            .map_err(|error| format!("cannot realize the figured bass: {error}"))?;
    let count = realization.solution_count();
    let progressions = realization.progressions((limit > 0).then_some(limit));
    let output = serde_json::json!({
        "key": acorde_analysis::pitch_name(&tonic),
        "mode": mode.name(),
        "pitch_names": realization.pitch_names(),
        "solutions": u64::try_from(count)
            .map(serde_json::Value::from)
            .unwrap_or_else(|_| serde_json::Value::from(count.to_string())),
        "realizations": progressions
            .iter()
            .map(|progression| {
                progression
                    .iter()
                    .map(|possib| possib.iter().map(spelled).collect::<Vec<_>>())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>(),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("figured bass serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_realize_roman(figure: &str, key: &str) -> Result<(), String> {
    let key = acorde_analysis::SpelledKey::parse(key)
        .ok_or_else(|| format!("unrecognized key name: {key}"))?;
    let chord = acorde_analysis::roman_numeral_chord(figure, &key)
        .map_err(|error| format!("cannot read {figure}: {error}"))?;
    let name = |p: &acorde_core::Pitch| format!("{}{}", acorde_analysis::pitch_name(p), p.octave);
    let output = serde_json::json!({
        "figure": chord.figure,
        "key": chord.key.name(),
        "pitches": chord.pitches.iter().map(name).collect::<Vec<_>>(),
        "root": name(&chord.root),
        "scale_degree": chord.scale_degree,
        "roman_numeral": chord.roman_numeral,
        "secondary_key": chord.secondary_key.as_ref().map(acorde_analysis::SpelledKey::name),
        "common_name": chord.chord().common_name(),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("roman numeral serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn scale_pitch(text: &str) -> Result<acorde_core::Pitch, String> {
    acorde_analysis::parse_pitch_name(text)
        .ok_or_else(|| format!("unrecognized pitch name: {text}"))
}

fn scale_kind(text: &str) -> Result<acorde_analysis::ScaleKind, String> {
    acorde_analysis::ScaleKind::parse(text).ok_or_else(|| format!("unknown scale kind: {text}"))
}

fn spelled(p: &acorde_core::Pitch) -> String {
    format!("{}{}", acorde_analysis::pitch_name(p), p.octave)
}

fn cmd_scale(
    kind: &str,
    tonic: &str,
    min: Option<&str>,
    max: Option<&str>,
    direction: Option<&str>,
) -> Result<(), String> {
    use acorde_analysis::ScaleDirection;
    let scale = acorde_analysis::ConcreteScale::new(scale_kind(kind)?, scale_pitch(tonic)?);
    let min = min.map(scale_pitch).transpose()?;
    let max = max.map(scale_pitch).transpose()?;
    let direction = match direction {
        None => None,
        Some("asc") => Some(ScaleDirection::Ascending),
        Some("desc") => Some(ScaleDirection::Descending),
        Some("bi") => Some(ScaleDirection::Bidirectional),
        Some(other) => return Err(format!("direction must be asc, desc or bi, not {other}")),
    };
    let pitches = scale
        .pitches(min.as_ref(), max.as_ref(), direction)
        .map_err(|error| format!("cannot realize the scale: {error}"))?;
    let output = serde_json::json!({
        "kind": scale.kind().name(),
        "tonic": spelled(scale.tonic()),
        "pitches": pitches.iter().map(spelled).collect::<Vec<_>>(),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("scale serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_derive_scale(kind: &str, pitches: &[String]) -> Result<(), String> {
    let kind = scale_kind(kind)?;
    let pitches = pitches
        .iter()
        .map(|p| scale_pitch(p))
        .collect::<Result<Vec<_>, _>>()?;
    let scale = acorde_analysis::ConcreteScale::new(kind, scale_pitch("C4")?);
    let failed = |error: acorde_analysis::ScaleError| format!("cannot derive scales: {error}");
    let matches = scale.derive_all(&pitches).map_err(failed)?;
    let ranked = scale.derive_ranked(&pitches, 4).map_err(failed)?;
    let output = serde_json::json!({
        "kind": kind.name(),
        "tonics_holding_all": matches.iter().map(acorde_analysis::pitch_name).collect::<Vec<_>>(),
        "ranked": ranked.iter().map(|(count, tonic)| serde_json::json!({
            "tonic": acorde_analysis::pitch_name(tonic),
            "matched": count,
        })).collect::<Vec<_>>(),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("scale serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_analyze_melody(input: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let output = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "melodies": acorde_analysis::analyze_melody(&score),
    });
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("melodic profile serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum KeyProfileArg {
    KrumhanslKessler,
    AardenEssen,
    SimpleWeights,
    BellmanBudge,
    TemperleyKostkaPayne,
}

impl From<KeyProfileArg> for acorde_analysis::KeyProfile {
    fn from(arg: KeyProfileArg) -> Self {
        use acorde_analysis::KeyProfile;
        match arg {
            KeyProfileArg::KrumhanslKessler => KeyProfile::KrumhanslKessler,
            KeyProfileArg::AardenEssen => KeyProfile::AardenEssen,
            KeyProfileArg::SimpleWeights => KeyProfile::SimpleWeights,
            KeyProfileArg::BellmanBudge => KeyProfile::BellmanBudge,
            KeyProfileArg::TemperleyKostkaPayne => KeyProfile::TemperleyKostkaPayne,
        }
    }
}

fn cmd_analyze_key_profile(
    input: &Path,
    profile: KeyProfileArg,
    window: Option<usize>,
    no_overlap: bool,
    floating_radius: Option<usize>,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let profile = acorde_analysis::KeyProfile::from(profile);
    let distribution = acorde_analysis::pitch_class_durations(&score);
    let mut output = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "profile": profile,
        "pitch_class_durations": distribution,
        "keys": acorde_analysis::correlate_key_profile(&distribution, profile),
    });
    if let Some(size) = window {
        let window_type = if no_overlap {
            acorde_analysis::WindowType::NoOverlap
        } else {
            acorde_analysis::WindowType::Overlap
        };
        output["windows"] = serde_json::json!(acorde_analysis::windowed_key_analysis(
            &score,
            profile,
            size,
            window_type
        ));
    }
    if let Some(radius) = floating_radius {
        output["floating_keys"] =
            serde_json::json!(acorde_analysis::floating_keys(&score, profile, radius));
    }
    let json = serde_json::to_string_pretty(&output)
        .map_err(|error| format!("key-profile serialization failed: {error}"))?;
    println!("{json}");
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum LocalKeyMethod {
    Window,
    Path,
    Regions,
}

fn cmd_analyze_local_keys(
    input: &Path,
    radius: usize,
    method: LocalKeyMethod,
) -> Result<(), String> {
    let report = local_keys_report(input, radius, method)?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("local key analysis serialization failed: {e}"))?;
    println!("{json}");
    Ok(())
}

fn local_keys_report(
    input: &Path,
    radius: usize,
    method: LocalKeyMethod,
) -> Result<serde_json::Value, String> {
    let score = parse_score(input)?;
    let (local_keys, radius, method_name) = match method {
        LocalKeyMethod::Window => (
            acorde_analysis::estimate_local_keys_with_aarden_essen_profile(&score, radius),
            radius,
            "window",
        ),
        LocalKeyMethod::Path => (
            acorde_analysis::estimate_local_key_path_with_aarden_essen_profile(&score),
            acorde_analysis::LOCAL_KEY_PATH_RADIUS_MEASURES,
            "path",
        ),
        LocalKeyMethod::Regions => (
            acorde_analysis::estimate_local_key_regions(&score),
            acorde_analysis::LOCAL_KEY_REGIONS_RADIUS_MEASURES,
            "regions",
        ),
    };
    let report = serde_json::json!({
        "schema_version": 1,
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "method": method_name,
        "radius_measures": radius,
        "unit": "physical-measure",
        "local_keys": local_keys,
    });
    Ok(report)
}

#[derive(Debug, Serialize, Deserialize)]
struct BenchmarkManifest {
    schema_version: u32,
    corpus_id: String,
    corpus_version: String,
    license: String,
    cases: Vec<BenchmarkManifestCase>,
}

#[derive(Debug, Serialize, Deserialize)]
struct BenchmarkManifestCase {
    name: String,
    input: PathBuf,
    coverage: Vec<String>,
    provenance: String,
    #[serde(default)]
    expected: acorde_analysis::BenchmarkExpectation,
}

#[derive(Debug, Serialize)]
struct BenchmarkCorpusMetadata {
    schema_version: u32,
    corpus_id: String,
    corpus_version: String,
    license: String,
    fingerprint: String,
    cases: Vec<BenchmarkCorpusCaseMetadata>,
}

#[derive(Debug, Serialize)]
struct BenchmarkCorpusCaseMetadata {
    name: String,
    coverage: Vec<String>,
    provenance: String,
}

#[derive(Debug, Serialize)]
struct BenchmarkOutput {
    corpus: BenchmarkCorpusMetadata,
    report: acorde_analysis::BenchmarkSuiteReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    timing: Option<BenchmarkTiming>,
}

#[derive(Debug, Serialize)]
struct BenchmarkTiming {
    repetitions: usize,
    host_os: &'static str,
    host_arch: &'static str,
    cpu_label: String,
    min_us: u128,
    median_us: u128,
    max_us: u128,
}

fn cmd_benchmark(
    manifest: &Path,
    fail_on_mismatch: bool,
    expected_fingerprint: Option<&str>,
    timing_repetitions: Option<usize>,
    cpu_label: Option<&str>,
) -> Result<(), String> {
    let text = std::fs::read_to_string(manifest)
        .map_err(|e| format!("cannot read '{}': {e}", manifest.display()))?;
    let manifest_data: BenchmarkManifest = serde_json::from_str(&text)
        .map_err(|e| format!("invalid benchmark manifest '{}': {e}", manifest.display()))?;
    let base_dir = manifest.parent().unwrap_or_else(|| Path::new("."));
    let fingerprint = benchmark_fingerprint(&manifest_data, base_dir)?;
    let mut scores = Vec::with_capacity(manifest_data.cases.len());
    for case in &manifest_data.cases {
        scores.push(parse_score(&base_dir.join(&case.input))?);
    }
    let cases: Vec<_> = manifest_data
        .cases
        .iter()
        .zip(scores.iter())
        .map(|(case, score)| acorde_analysis::BenchmarkCase {
            name: &case.name,
            score,
            expected: case.expected,
        })
        .collect();
    let report = acorde_analysis::run_benchmark_suite(&cases);
    let timing = match timing_repetitions {
        Some(repetitions) => Some(measure_benchmark(&cases, &report, repetitions, cpu_label)?),
        None => None,
    };
    drop(cases);
    let output = BenchmarkOutput {
        corpus: BenchmarkCorpusMetadata {
            schema_version: manifest_data.schema_version,
            corpus_id: manifest_data.corpus_id,
            corpus_version: manifest_data.corpus_version,
            license: manifest_data.license,
            fingerprint,
            cases: manifest_data
                .cases
                .into_iter()
                .map(|case| BenchmarkCorpusCaseMetadata {
                    name: case.name,
                    coverage: case.coverage,
                    provenance: case.provenance,
                })
                .collect(),
        },
        report,
        timing,
    };
    if let Some(expected) = expected_fingerprint
        && expected != output.corpus.fingerprint
    {
        return Err(format!(
            "benchmark fingerprint mismatch: expected '{expected}', found '{}'",
            output.corpus.fingerprint
        ));
    }
    let failed_case_count = output.report.failed_case_count;
    let json = serde_json::to_string_pretty(&output)
        .map_err(|e| format!("benchmark serialization failed: {e}"))?;
    println!("{json}");
    if fail_on_mismatch && failed_case_count > 0 {
        return Err(format!(
            "benchmark failed: {} of {} case(s) contain mismatches",
            failed_case_count, output.report.case_count
        ));
    }
    Ok(())
}

fn measure_benchmark(
    cases: &[acorde_analysis::BenchmarkCase<'_>],
    expected: &acorde_analysis::BenchmarkSuiteReport,
    repetitions: usize,
    cpu_label: Option<&str>,
) -> Result<BenchmarkTiming, String> {
    if repetitions == 0 {
        return Err("--timing-repetitions must be at least 1".to_string());
    }
    let cpu_label = cpu_label
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .ok_or_else(|| "--cpu-label is required with --timing-repetitions".to_string())?;

    // Warm caches without including the result in the reported sample set.
    let warmup = std::hint::black_box(acorde_analysis::run_benchmark_suite(cases));
    if warmup != *expected {
        return Err("analysis benchmark result changed during warm-up".to_string());
    }
    let mut samples_us = Vec::with_capacity(repetitions);
    for _ in 0..repetitions {
        let start = Instant::now();
        let report = std::hint::black_box(acorde_analysis::run_benchmark_suite(cases));
        if report != *expected {
            return Err("analysis benchmark result changed between repetitions".to_string());
        }
        samples_us.push(start.elapsed().as_micros());
    }
    samples_us.sort_unstable();
    let median_us = samples_us[(samples_us.len() - 1) / 2];
    Ok(BenchmarkTiming {
        repetitions,
        host_os: std::env::consts::OS,
        host_arch: std::env::consts::ARCH,
        cpu_label: cpu_label.to_string(),
        min_us: samples_us[0],
        median_us,
        max_us: samples_us[repetitions - 1],
    })
}

fn benchmark_fingerprint(manifest: &BenchmarkManifest, base_dir: &Path) -> Result<String, String> {
    let manifest_bytes = serde_json::to_vec(manifest)
        .map_err(|e| format!("benchmark manifest serialization failed: {e}"))?;
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in manifest_bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    for case in &manifest.cases {
        let input_path = base_dir.join(&case.input);
        let bytes = std::fs::read(&input_path)
            .map_err(|e| format!("cannot read '{}': {e}", input_path.display()))?;
        for byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    Ok(format!("fnv1a64-{hash:016x}"))
}

fn bytes_fingerprint(bytes: &[u8]) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("fnv1a64-{hash:016x}")
}

// ── convert ───────────────────────────────────────────────────────────────────

fn write_score(score: &Score, output: &Path) -> Result<(), String> {
    let diagnostics = write_score_with_report(score, output)?;
    print_conversion_diagnostics("export", &diagnostics);
    Ok(())
}

fn write_score_with_report(score: &Score, output: &Path) -> Result<Vec<Diagnostic>, String> {
    let ext = output
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "xml" | "musicxml" => {
            let report =
                acorde_io::serialize_musicxml_with_report(score).map_err(|e| e.to_string())?;
            std::fs::write(output, report.output)
                .map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
            Ok(report.diagnostics)
        }
        "mid" | "midi" => {
            let report = acorde_io::serialize_midi_with_report(score).map_err(|e| e.to_string())?;
            std::fs::write(output, report.output)
                .map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
            Ok(report.diagnostics)
        }
        "abc" => {
            let report = acorde_io::serialize_abc_with_report(score).map_err(|e| e.to_string())?;
            std::fs::write(output, report.output)
                .map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
            Ok(report.diagnostics)
        }
        "mei" => {
            let report = acorde_io::serialize_mei_with_report(score).map_err(|e| e.to_string())?;
            std::fs::write(output, report.output)
                .map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
            Ok(report.diagnostics)
        }
        "mscx" => {
            let report = acorde_io::serialize_mscx_with_report(score).map_err(|e| e.to_string())?;
            std::fs::write(output, report.output)
                .map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
            Ok(report.diagnostics)
        }
        "mscz" => {
            let report = acorde_io::serialize_mscz_with_report(score).map_err(|e| e.to_string())?;
            std::fs::write(output, report.output)
                .map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
            Ok(report.diagnostics)
        }
        other => Err(format!("unsupported output format: '.{other}'")),
    }
}

fn print_conversion_diagnostics(phase: &str, diagnostics: &[Diagnostic]) {
    for diagnostic in diagnostics {
        let severity = match diagnostic.severity {
            DiagnosticSeverity::Info => "info",
            DiagnosticSeverity::Warning => "warning",
            DiagnosticSeverity::Error => "error",
            _ => "info",
        };
        let location = diagnostic
            .source_location
            .as_deref()
            .map(|value| format!(" at {value}"))
            .unwrap_or_default();
        let reason = diagnostic
            .loss_reason
            .as_deref()
            .or(diagnostic.preserved_value.as_deref())
            .unwrap_or("no additional detail");
        eprintln!(
            "{phase} diagnostic [{severity}] {}{location}: {reason}",
            diagnostic.code
        );
    }
}

fn cmd_convert(input: &Path, output: &Path) -> Result<(), String> {
    let import = parse_report(input)?;
    print_conversion_diagnostics("import", &import.diagnostics);
    let export_diagnostics = write_score_with_report(&import.score, output)?;
    print_conversion_diagnostics("export", &export_diagnostics);
    println!("wrote '{}'", output.display());
    Ok(())
}

fn cmd_performance_midi(
    input: &Path,
    output: &Path,
    authored_ornaments: bool,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let mut options = acorde_io::PerformanceMidiOptions::default();
    if authored_ornaments {
        options.playback.realization_profile = acorde_core::PlaybackRealizationProfile::Authored;
    }
    let bytes = acorde_io::serialize_performance_midi_with_options(&score, &options)
        .map_err(|error| error.to_string())?;
    std::fs::write(output, bytes)
        .map_err(|error| format!("cannot write '{}': {error}", output.display()))?;
    println!("wrote '{}'", output.display());
    Ok(())
}

#[derive(Debug, Serialize)]
struct OmrCliReport {
    contract_version: u32,
    source_path: String,
    output_path: String,
    recognized_systems: Vec<acorde_omr::DetectedStaffSystem>,
    recognition_diagnostics: Vec<acorde_omr::RecognitionDiagnostic>,
    proposal_diagnostics: Vec<acorde_core::OmrDiagnostic>,
    command_count: usize,
    ready: bool,
}

/// A machine-readable OMR outcome when image decoding or staff detection cannot produce a
/// proposal. This deliberately contains no partial score data: callers must not mistake a failed
/// image boundary for an editable draft.
#[derive(Debug, Serialize)]
struct OmrCliFailureReport {
    contract_version: u32,
    source_path: String,
    output_path: String,
    recognition_error: String,
    ready: bool,
}

/// A reproducible, score-level observation for one OMR image/reference pair.
///
/// This is deliberately an observation rather than an accuracy percentage: a caller must keep
/// the source image set, reference scores, and inclusion rules outside the CLI contract.
#[derive(Debug, Serialize)]
struct OmrEvaluationReport {
    contract_version: u32,
    source_path: String,
    expected_path: String,
    recognized_systems: Vec<acorde_omr::DetectedStaffSystem>,
    recognition_diagnostics: Vec<acorde_omr::RecognitionDiagnostic>,
    proposal_diagnostics: Vec<acorde_core::OmrDiagnostic>,
    command_count: usize,
    ready: bool,
    compared: bool,
    recognition_error: Option<String>,
    expected_statistics: Option<acorde_core::ScoreStats>,
    recognized_statistics: Option<acorde_core::ScoreStats>,
    semantic_change_count: Option<usize>,
    semantic_equivalent: Option<bool>,
}

fn write_omr_failure_report(
    input: &Path,
    output: &Path,
    report_path: Option<&Path>,
    recognition_error: &str,
) -> Result<(), String> {
    let Some(path) = report_path else {
        return Ok(());
    };
    let report = OmrCliFailureReport {
        contract_version: acorde_core::OMR_PROPOSAL_CONTRACT_VERSION,
        source_path: input.display().to_string(),
        output_path: output.display().to_string(),
        recognition_error: recognition_error.to_string(),
        ready: false,
    };
    let report_json = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("cannot serialize OMR failure report: {error}"))?;
    std::fs::write(path, report_json)
        .map_err(|error| format!("cannot write '{}': {error}", path.display()))
}

fn cmd_omr(
    input: &Path,
    output: &Path,
    minimum_confidence: f32,
    recognition_config: acorde_omr::RecognitionConfig,
    report_path: Option<&Path>,
) -> Result<(), String> {
    let output_is_mscz = output
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mscz"));
    if !output_is_mscz {
        return Err("OMR output must use the .mscz extension".to_string());
    }
    let image_size = std::fs::metadata(input)
        .map_err(|error| format!("cannot inspect '{}': {error}", input.display()))?
        .len();
    if image_size > acorde_omr::MAX_PNG_BYTES as u64 {
        return Err(format!(
            "image exceeds the {}-byte OMR input limit",
            acorde_omr::MAX_PNG_BYTES
        ));
    }
    let image = std::fs::read(input)
        .map_err(|error| format!("cannot read '{}': {error}", input.display()))?;
    let recognition = match acorde_omr::recognize_png(&image, &recognition_config) {
        Ok(recognition) => recognition,
        Err(error) => {
            let message = error.to_string();
            write_omr_failure_report(input, output, report_path, &message)?;
            return Err(format!("cannot recognize '{}': {message}", input.display()));
        }
    };
    let plan = recognition.command_plan(minimum_confidence);
    let ready = plan.is_ready() && recognition.diagnostics.is_empty();
    let output_report = OmrCliReport {
        contract_version: acorde_core::OMR_PROPOSAL_CONTRACT_VERSION,
        source_path: input.display().to_string(),
        output_path: output.display().to_string(),
        recognized_systems: recognition.systems.clone(),
        recognition_diagnostics: recognition.diagnostics.clone(),
        proposal_diagnostics: plan.diagnostics.clone(),
        command_count: plan.commands.len(),
        ready,
    };
    let report_json = serde_json::to_string_pretty(&output_report)
        .map_err(|error| format!("cannot serialize OMR report: {error}"))?;
    if let Some(path) = report_path {
        std::fs::write(path, &report_json)
            .map_err(|error| format!("cannot write '{}': {error}", path.display()))?;
    }
    if !ready {
        println!("{report_json}");
        return Err("OMR result requires review; no .mscz file was written".to_string());
    }
    let mut engine = ScoreEngine::new();
    engine.replace_score(recognition.draft);
    engine
        .batch_apply_labeled(plan.commands, "ApplyOMR")
        .map_err(|error| format!("cannot apply OMR proposal: {error}"))?;
    write_score(&engine.score, output)?;
    println!("{report_json}");
    println!("wrote '{}'", output.display());
    Ok(())
}

fn cmd_omr_apply_report(
    input: &Path,
    output: &Path,
    minimum_confidence: f32,
    report_path: Option<&Path>,
) -> Result<(), String> {
    let output_is_mscz = output
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mscz"));
    if !output_is_mscz {
        return Err("OMR output must use the .mscz extension".to_string());
    }
    let report_size = std::fs::metadata(input)
        .map_err(|error| format!("cannot inspect '{}': {error}", input.display()))?
        .len();
    if report_size > MAX_OMR_REPORT_BYTES as u64 {
        return Err(format!(
            "OMR report exceeds the {}-byte input limit",
            MAX_OMR_REPORT_BYTES
        ));
    }
    let source = std::fs::read(input)
        .map_err(|error| format!("cannot read '{}': {error}", input.display()))?;
    let recognition: acorde_omr::RecognitionReport = match serde_json::from_slice(&source) {
        Ok(recognition) => recognition,
        Err(error) => {
            let message = format!("cannot parse OMR report: {error}");
            write_omr_failure_report(input, output, report_path, &message)?;
            return Err(format!("{message} in '{}'", input.display()));
        }
    };
    let plan = recognition.command_plan(minimum_confidence);
    let ready = plan.is_ready() && recognition.diagnostics.is_empty();
    let output_report = OmrCliReport {
        contract_version: acorde_core::OMR_PROPOSAL_CONTRACT_VERSION,
        source_path: input.display().to_string(),
        output_path: output.display().to_string(),
        recognized_systems: recognition.systems.clone(),
        recognition_diagnostics: recognition.diagnostics.clone(),
        proposal_diagnostics: plan.diagnostics.clone(),
        command_count: plan.commands.len(),
        ready,
    };
    let report_json = serde_json::to_string_pretty(&output_report)
        .map_err(|error| format!("cannot serialize OMR application report: {error}"))?;
    if let Some(path) = report_path {
        std::fs::write(path, &report_json)
            .map_err(|error| format!("cannot write '{}': {error}", path.display()))?;
    }
    if !ready {
        println!("{report_json}");
        return Err("OMR report requires review; no .mscz file was written".to_string());
    }
    let mut engine = ScoreEngine::new();
    engine.replace_score(recognition.draft);
    engine
        .batch_apply_labeled(plan.commands, "ApplyOMR")
        .map_err(|error| format!("cannot apply OMR proposal: {error}"))?;
    write_score(&engine.score, output)?;
    println!("{report_json}");
    println!("wrote '{}'", output.display());
    Ok(())
}

fn write_omr_evaluation_report(
    report_path: Option<&Path>,
    report: &OmrEvaluationReport,
) -> Result<String, String> {
    let report_json = serde_json::to_string_pretty(report)
        .map_err(|error| format!("cannot serialize OMR evaluation report: {error}"))?;
    if let Some(path) = report_path {
        std::fs::write(path, &report_json)
            .map_err(|error| format!("cannot write '{}': {error}", path.display()))?;
    }
    Ok(report_json)
}

fn cmd_omr_evaluate(
    input: &Path,
    expected: &Path,
    minimum_confidence: f32,
    recognition_config: acorde_omr::RecognitionConfig,
    report_path: Option<&Path>,
) -> Result<(), String> {
    let image_size = std::fs::metadata(input)
        .map_err(|error| format!("cannot inspect '{}': {error}", input.display()))?
        .len();
    if image_size > acorde_omr::MAX_PNG_BYTES as u64 {
        return Err(format!(
            "image exceeds the {}-byte OMR input limit",
            acorde_omr::MAX_PNG_BYTES
        ));
    }
    let image = std::fs::read(input)
        .map_err(|error| format!("cannot read '{}': {error}", input.display()))?;
    let recognition = match acorde_omr::recognize_png(&image, &recognition_config) {
        Ok(recognition) => recognition,
        Err(error) => {
            let report = OmrEvaluationReport {
                contract_version: acorde_core::OMR_PROPOSAL_CONTRACT_VERSION,
                source_path: input.display().to_string(),
                expected_path: expected.display().to_string(),
                recognized_systems: Vec::new(),
                recognition_diagnostics: Vec::new(),
                proposal_diagnostics: Vec::new(),
                command_count: 0,
                ready: false,
                compared: false,
                recognition_error: Some(error.to_string()),
                expected_statistics: None,
                recognized_statistics: None,
                semantic_change_count: None,
                semantic_equivalent: None,
            };
            let report_json = write_omr_evaluation_report(report_path, &report)?;
            println!("{report_json}");
            return Err(format!("cannot recognize '{}': {error}", input.display()));
        }
    };

    let plan = recognition.command_plan(minimum_confidence);
    let ready = plan.is_ready() && recognition.diagnostics.is_empty();
    if !ready {
        let report = OmrEvaluationReport {
            contract_version: acorde_core::OMR_PROPOSAL_CONTRACT_VERSION,
            source_path: input.display().to_string(),
            expected_path: expected.display().to_string(),
            recognized_systems: recognition.systems,
            recognition_diagnostics: recognition.diagnostics,
            proposal_diagnostics: plan.diagnostics,
            command_count: plan.commands.len(),
            ready: false,
            compared: false,
            recognition_error: None,
            expected_statistics: None,
            recognized_statistics: None,
            semantic_change_count: None,
            semantic_equivalent: None,
        };
        let report_json = write_omr_evaluation_report(report_path, &report)?;
        println!("{report_json}");
        return Err("OMR result requires review; no score comparison was made".to_string());
    }

    let command_count = plan.commands.len();
    let expected_score = parse_score(expected)?;
    let mut engine = ScoreEngine::new();
    engine.replace_score(recognition.draft);
    engine
        .batch_apply_labeled(plan.commands, "ApplyOMR")
        .map_err(|error| format!("cannot apply OMR proposal: {error}"))?;
    let changes = acorde_core::diff(&expected_score, &engine.score);
    let equivalent = changes.is_empty();
    let report = OmrEvaluationReport {
        contract_version: acorde_core::OMR_PROPOSAL_CONTRACT_VERSION,
        source_path: input.display().to_string(),
        expected_path: expected.display().to_string(),
        recognized_systems: recognition.systems,
        recognition_diagnostics: recognition.diagnostics,
        proposal_diagnostics: plan.diagnostics,
        command_count,
        ready: true,
        compared: true,
        recognition_error: None,
        expected_statistics: Some(expected_score.statistics()),
        recognized_statistics: Some(engine.score.statistics()),
        semantic_change_count: Some(changes.len()),
        semantic_equivalent: Some(equivalent),
    };
    let report_json = write_omr_evaluation_report(report_path, &report)?;
    println!("{report_json}");
    if equivalent {
        Ok(())
    } else {
        Err("OMR recognition differs from the reference score".to_string())
    }
}

// ── info ──────────────────────────────────────────────────────────────────────

fn cmd_info(input: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let stats = score.statistics();
    let ts = &score.settings.time_signature;

    println!("title:    {}", score.metadata.title);
    println!("parts:    {}", stats.part_count);
    println!("measures: {}", stats.measure_count);
    println!(
        "notes:    {} (rests: {})",
        stats.note_count, stats.rest_count
    );
    println!("tempo:    {} BPM", score.settings.tempo_bpm);
    println!("time:     {}/{}", ts.numerator, ts.denominator);
    println!("duration: {:.1}s (estimate)", stats.estimated_duration_secs);
    if !score.metadata.composer.is_empty() {
        println!("composer: {}", score.metadata.composer);
    }
    Ok(())
}

// ── validate ──────────────────────────────────────────────────────────────────

fn cmd_validate(input: &Path, strict: bool) -> Result<(), String> {
    let score = if strict {
        parse_score_strict(input)?
    } else {
        parse_score(input)?
    };
    let report = acorde_core::validate(&score);
    for w in &report.warnings {
        eprintln!("warning: {w}");
    }
    if report.errors.is_empty() {
        println!("OK: '{}'", input.display());
        Ok(())
    } else {
        for e in &report.errors {
            eprintln!("{e}");
        }
        std::process::exit(1);
    }
}

/// Parse a MusicXML or MXL file with strict import, printing every rejected construct as
/// `file:line:column: code: reason [path]` and exiting 1 when there are any.
fn parse_score_strict(path: &Path) -> Result<Score, String> {
    use acorde_io::musicxml::{MusicXmlParseOptions, parse_musicxml_with_options};
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let data = std::fs::read(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    let options = MusicXmlParseOptions::new().with_strict(true);
    let result = match ext.as_str() {
        "xml" | "musicxml" => {
            let xml = acorde_io::decode_xml_text(&data)
                .map_err(|e| format!("cannot decode '{}': {e}", path.display()))?;
            parse_musicxml_with_options(&xml, &options)
        }
        "mxl" => acorde_io::musicxml::parse_mxl_with_options(&data, &options),
        _ => return Err("--strict supports MusicXML (.musicxml, .xml, .mxl) input only".into()),
    };
    match result {
        Ok(score) => Ok(score),
        Err(acorde_io::Error::Strict(problems)) => {
            for problem in &problems {
                let position = match (problem.line, problem.column) {
                    (Some(line), Some(column)) => format!(":{line}:{column}"),
                    _ => String::new(),
                };
                eprintln!(
                    "{}{position}: {}: {} [{}]",
                    path.display(),
                    problem.code,
                    problem.loss_reason.as_deref().unwrap_or(""),
                    problem.source_location.as_deref().unwrap_or("")
                );
            }
            std::process::exit(1);
        }
        Err(error) => Err(error.to_string()),
    }
}

// ── extract ───────────────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn cmd_tab_position(
    input: &Path,
    output: &Path,
    part: usize,
    staff: usize,
    measure: usize,
    voice: usize,
    note: usize,
    string: Option<u8>,
    fret: Option<u8>,
    clear: bool,
) -> Result<(), String> {
    let mut score = parse_score(input)?;
    let position = if clear {
        None
    } else {
        let string = string.ok_or("--string is required unless --clear is used")?;
        let fret = fret.ok_or("--fret is required unless --clear is used")?;
        if string == 0 {
            return Err("--string is one-based and must be at least 1".to_string());
        }
        Some(TabPosition { string, fret })
    };
    let command = Command::SetTabPosition({
        let mut value = SetTabPositionCmd::default();
        value.part_index = part;
        value.staff_index = staff;
        value.measure_index = measure;
        value.voice = voice;
        value.note_index = note;
        value.position = position;
        value
    });
    let mut engine = ScoreEngine::new();
    engine
        .try_replace_score(score)
        .map_err(|e| format!("cannot load score: {e}"))?;
    engine
        .apply(command)
        .map_err(|e| format!("cannot edit score: {e}"))?;
    score = engine.score;
    write_score(&score, output)?;
    println!("updated tablature position in '{}'", output.display());
    Ok(())
}

fn cmd_auto_tab(input: &Path, output: &Path) -> Result<(), String> {
    let mut score = parse_score(input)?;
    let assigned = acorde_core::optimize_tablature_positions(&mut score);
    write_score(&score, output)?;
    println!(
        "assigned optimized tablature positions for {} note(s) to '{}'",
        assigned,
        output.display()
    );
    Ok(())
}

#[derive(Debug, Serialize)]
struct AutoTabReport {
    assigned_notes: usize,
    chord_count: usize,
    positioned_notes: usize,
    unpositioned_notes: usize,
    total_fret: u32,
    maximum_fret: u8,
    output: String,
}

fn cmd_auto_tab_report(input: &Path, output: &Path) -> Result<(), String> {
    let mut score = parse_score(input)?;
    let assigned_notes = acorde_core::optimize_tablature_positions(&mut score);
    let mut report = AutoTabReport {
        assigned_notes,
        chord_count: 0,
        positioned_notes: 0,
        unpositioned_notes: 0,
        total_fret: 0,
        maximum_fret: 0,
        output: output.display().to_string(),
    };
    for part in &score.parts {
        for staff in &part.staves {
            if staff.tablature.is_none() {
                continue;
            }
            for measure in &staff.measures {
                for voice in &measure.voices {
                    for note in voice {
                        if note.is_rest || note.pitches.is_empty() {
                            continue;
                        }
                        report.chord_count += if note.pitches.len() > 1 { 1 } else { 0 };
                        let positions = if !note.tab_positions.is_empty() {
                            note.tab_positions.as_slice()
                        } else {
                            note.tab_position.as_slice()
                        };
                        if positions.is_empty() {
                            report.unpositioned_notes += 1;
                        } else {
                            report.positioned_notes += 1;
                            for position in positions {
                                report.total_fret += u32::from(position.fret);
                                report.maximum_fret = report.maximum_fret.max(position.fret);
                            }
                        }
                    }
                }
            }
        }
    }
    write_score(&score, output)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report)
            .map_err(|e| format!("tablature report serialization failed: {e}"))?
    );
    Ok(())
}

fn cmd_tab_performance_report(
    input: &Path,
    bpm: Option<u16>,
    fail_on_diagnostics: bool,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let options = {
        let mut value = PlaybackOptions::default();
        value.bpm_override = bpm;
        value
    };
    let report = acorde_core::project_tablature_performance(&score, &options)
        .map_err(|e| format!("tablature performance projection failed: {e}"))?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report)
            .map_err(|e| format!("tablature performance report serialization failed: {e}"))?
    );
    if fail_on_diagnostics && !report.diagnostics.is_empty() {
        return Err(format!(
            "tablature performance report found {} diagnostic(s)",
            report.diagnostics.len()
        ));
    }
    Ok(())
}

struct AudioRenderOptions {
    sample_rate: u32,
    channels: u8,
    release_tail_ms: u32,
    full_sf2: bool,
    realize_ornaments: bool,
    normalize_peak_dbfs: Option<f32>,
}

fn cmd_audio_render(
    input: &Path,
    soundfont: &Path,
    output: &Path,
    options: AudioRenderOptions,
) -> Result<(), String> {
    if !output
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"))
    {
        return Err("audio output must use the .wav extension".to_string());
    }
    let target_peak = options
        .normalize_peak_dbfs
        .map(|dbfs| {
            if !dbfs.is_finite() || !(-48.0..=-0.1).contains(&dbfs) {
                return Err("normalize peak must be between -48 and -0.1 dBFS".to_string());
            }
            Ok(10_f32.powf(dbfs / 20.0))
        })
        .transpose()?;
    let score = parse_score(input)?;
    let request = {
        let mut value = acorde_core::OfflineRenderRequest::default();
        value.sample_rate_hz = options.sample_rate;
        value.channels = options.channels;
        value.release_tail_millis = options.release_tail_ms;
        value.provider_identity = Some(if options.full_sf2 {
            "acorde-rustysynth-sf2-v1".to_string()
        } else {
            "acorde-native-sf2-v1".to_string()
        });
        value
    };
    let playback_options = {
        let mut value = PlaybackOptions::default();
        value.realization_profile = if options.realize_ornaments {
            acorde_core::PlaybackRealizationProfile::OrnamentArpeggioV2
        } else {
            acorde_core::PlaybackRealizationProfile::Authored
        };
        value
    };
    let manifest = acorde_core::build_offline_render_manifest(&score, &playback_options, &request)
        .map_err(|error| format!("cannot schedule audio: {error}"))?;
    let size = std::fs::metadata(soundfont)
        .map_err(|error| format!("cannot inspect '{}': {error}", soundfont.display()))?
        .len();
    if size > acorde_soundfont::MAX_ASSET_BYTES as u64 {
        return Err(format!(
            "SoundFont exceeds {} bytes",
            acorde_soundfont::MAX_ASSET_BYTES
        ));
    }
    let asset = std::fs::read(soundfont)
        .map_err(|error| format!("cannot read '{}': {error}", soundfont.display()))?;
    let mut wav = if options.full_sf2 {
        acorde_soundfont::render_offline_wav_full_sf2(&manifest, &asset)
    } else {
        acorde_soundfont::render_offline_wav(&manifest, &asset)
    }
    .map_err(|error| format!("cannot render WAV: {error}"))?;
    if let Some(target_peak) = target_peak {
        let report = acorde_soundfont::normalize_pcm16_wav_peak(&mut wav, target_peak)
            .map_err(|error| format!("cannot normalize WAV peak: {error}"))?;
        eprintln!(
            "peak leveling: {:.6} -> {:.6}, gain {:+.2} dB, input rail samples {}",
            report.input_peak,
            report.output_peak,
            20.0 * report.gain.log10(),
            report.input_rail_samples,
        );
    }
    std::fs::write(output, wav)
        .map_err(|error| format!("cannot write '{}': {error}", output.display()))?;
    eprintln!(
        "rendered {} events / {} frames at {} Hz to '{}'",
        manifest.events.len(),
        manifest.duration_frames,
        manifest.sample_rate_hz,
        output.display()
    );
    Ok(())
}

fn cmd_playback_report(
    input: &Path,
    bpm: Option<u16>,
    fermata_multiplier: Option<f64>,
    loop_start: Option<usize>,
    loop_end: Option<usize>,
) -> Result<(), String> {
    let score = parse_score(input)?;
    let events = playback_report_events(&score, bpm, fermata_multiplier, loop_start, loop_end)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&events)
            .map_err(|e| format!("playback report serialization failed: {e}"))?
    );
    Ok(())
}

fn playback_report_events(
    score: &Score,
    bpm: Option<u16>,
    fermata_multiplier: Option<f64>,
    loop_start: Option<usize>,
    loop_end: Option<usize>,
) -> Result<Vec<acorde_core::PlaybackEvent>, String> {
    if let (Some(start), Some(end)) = (loop_start, loop_end)
        && start > end
    {
        return Err("--loop-start must not exceed --loop-end".to_string());
    }
    let mut options = {
        let mut value = PlaybackOptions::default();
        value.bpm_override = bpm;
        value.loop_region = loop_start.zip(loop_end);
        value
    };
    if let Some(multiplier) = fermata_multiplier {
        if !multiplier.is_finite() || !(0.0..=16.0).contains(&multiplier) {
            return Err("--fermata-multiplier must be finite and within 0..=16".to_string());
        }
        options.fermata_multiplier = multiplier;
    }
    acorde_core::to_playback_events_bounded(score, &options)
        .map_err(|e| format!("playback report generation failed: {e}"))
}

fn read_playback_events(path: &Path) -> Result<Vec<acorde_core::PlaybackEvent>, String> {
    let metadata =
        std::fs::metadata(path).map_err(|e| format!("cannot inspect '{}': {e}", path.display()))?;
    if metadata.len() > MAX_PLAYBACK_JSON_BYTES as u64 {
        return Err(format!(
            "playback event JSON '{}' exceeds {} bytes",
            path.display(),
            MAX_PLAYBACK_JSON_BYTES
        ));
    }
    let data = std::fs::read(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    if data.len() > MAX_PLAYBACK_JSON_BYTES {
        return Err(format!(
            "playback event JSON '{}' exceeds {} bytes",
            path.display(),
            MAX_PLAYBACK_JSON_BYTES
        ));
    }
    let text = String::from_utf8(data).map_err(|e| {
        format!(
            "invalid UTF-8 in playback event JSON '{}': {e}",
            path.display()
        )
    })?;
    serde_json::from_str(&text)
        .map_err(|e| format!("invalid playback event JSON '{}': {e}", path.display()))
}

fn cmd_playback_compare(
    expected_path: &Path,
    actual_path: &Path,
    start_tolerance: f64,
    duration_tolerance: f64,
    fail_on_mismatch: bool,
) -> Result<(), String> {
    let expected = read_playback_events(expected_path)?;
    let actual = read_playback_events(actual_path)?;
    let report =
        playback_comparison_report(&expected, &actual, start_tolerance, duration_tolerance)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report)
            .map_err(|e| format!("playback comparison serialization failed: {e}"))?
    );
    if fail_on_mismatch && !report.within_tolerance {
        return Err(format!(
            "playback comparison found {} mismatch(es)",
            report.mismatches.len()
        ));
    }
    Ok(())
}

fn playback_comparison_report(
    expected: &[acorde_core::PlaybackEvent],
    actual: &[acorde_core::PlaybackEvent],
    start_tolerance: f64,
    duration_tolerance: f64,
) -> Result<acorde_core::PlaybackTimingReport, String> {
    let tolerance = acorde_core::PlaybackTimingTolerance {
        start_secs: start_tolerance,
        duration_secs: duration_tolerance,
    };
    acorde_core::compare_playback_timing(expected, actual, &tolerance)
        .map_err(|e| format!("playback comparison failed: {e}"))
}

#[derive(Debug, Serialize)]
struct FingeringReportEntry {
    part: usize,
    staff: usize,
    measure: usize,
    voice: usize,
    note: usize,
    candidates: Vec<u8>,
    selected: Option<u8>,
}

fn parse_fingering_policy(value: &str) -> Result<FingeringSelectionPolicy, String> {
    match value {
        "source-order" | "source" => Ok(FingeringSelectionPolicy::SourceOrder),
        "lowest" | "lowest-number" => Ok(FingeringSelectionPolicy::LowestNumber),
        "highest" | "highest-number" => Ok(FingeringSelectionPolicy::HighestNumber),
        _ => Err(format!(
            "unknown fingering policy '{value}'; expected source-order, lowest, or highest"
        )),
    }
}

fn cmd_fingering_report(input: &Path, policy: &str) -> Result<(), String> {
    let score = parse_score(input)?;
    let policy = parse_fingering_policy(policy)?;
    let entries = fingering_report_entries(&score, policy);
    println!(
        "{}",
        serde_json::to_string_pretty(&entries)
            .map_err(|e| format!("fingering report serialization failed: {e}"))?
    );
    Ok(())
}

fn fingering_report_entries(
    score: &acorde_core::Score,
    policy: FingeringSelectionPolicy,
) -> Vec<FingeringReportEntry> {
    let mut entries = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        let candidates = if note.fingerings.is_empty() {
                            note.fingering.into_iter().collect()
                        } else {
                            note.fingerings.clone()
                        };
                        if candidates.is_empty() {
                            continue;
                        }
                        entries.push(FingeringReportEntry {
                            part: part_index,
                            staff: staff_index,
                            measure: measure_index,
                            voice: voice_index,
                            note: note_index,
                            candidates,
                            selected: note.select_fingering(policy),
                        });
                    }
                }
            }
        }
    }
    entries
}

fn cmd_performer_edition(input: &Path, request: &Path, output: &Path) -> Result<(), String> {
    use acorde_core::model::performer_edition::arrange_performer_edition;
    let score = parse_score(input)?;
    let config =
        std::fs::read(request).map_err(|e| format!("cannot read {}: {e}", request.display()))?;
    let options = serde_json::from_slice(&config)
        .map_err(|e| format!("invalid performer edition request: {e}"))?;
    let edition = arrange_performer_edition(&score, &options).map_err(|e| {
        let location = e
            .measure_index
            .map(|m| format!(" at measure {}", m.saturating_add(1)))
            .unwrap_or_default();
        format!("{}{location}: {}", e.code, e.message)
    })?;
    write_score(&edition.score, output)
}

fn cmd_extract(input: &Path, output: &Path, part_index: usize) -> Result<(), String> {
    let score = parse_score(input)?;
    let extracted = score.extract_part(part_index).ok_or_else(|| {
        format!(
            "part index {} out of range (score has {} part(s))",
            part_index,
            score.parts.len()
        )
    })?;
    write_score(&extracted, output)?;
    println!("extracted part {} to '{}'", part_index, output.display());
    Ok(())
}

fn cmd_transpose(input: &Path, output: &Path, semitones: i8) -> Result<(), String> {
    let score = parse_score(input)?;
    let transposed = acorde_core::transpose(&score, semitones);
    write_score(&transposed, output)?;
    println!(
        "transposed {} semitone(s) to '{}'",
        semitones,
        output.display()
    );
    Ok(())
}

fn cmd_normalize(input: &Path, output: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let validation = acorde_core::validate(&score);
    if !validation.errors.is_empty() {
        return Err(format!(
            "cannot normalize structurally invalid score: {} error(s)",
            validation.errors.len()
        ));
    }
    write_score(&score, output)?;
    println!("normalized '{}' to '{}'", input.display(), output.display());
    Ok(())
}

#[derive(Debug, Serialize)]
struct ExportReportSummary {
    schema_version: u32,
    format: String,
    output_path: String,
    byte_count: usize,
    warning_count: usize,
    error_count: usize,
    loss_count: usize,
    diagnostics: Vec<acorde_io::Diagnostic>,
}

fn cmd_export_report(input: &Path, output: &Path) -> Result<(), String> {
    let score = parse_score(input)?;
    let summary = export_report(&score, output)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&summary)
            .map_err(|e| format!("report serialization failed: {e}"))?
    );
    Ok(())
}

/// Serializes `score` in the format named by `output`'s extension, writes it, and reports the
/// conversion diagnostics.
fn export_report(score: &Score, output: &Path) -> Result<ExportReportSummary, String> {
    let ext = output
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (format, bytes, diagnostics, schema_version) = match ext.as_str() {
        "xml" | "musicxml" => {
            let report =
                acorde_io::serialize_musicxml_with_report(score).map_err(|e| e.to_string())?;
            (
                report.format,
                report.output.into_bytes(),
                report.diagnostics,
                report.schema_version,
            )
        }
        "mid" | "midi" => {
            let report = acorde_io::serialize_midi_with_report(score).map_err(|e| e.to_string())?;
            (
                report.format,
                report.output,
                report.diagnostics,
                report.schema_version,
            )
        }
        "abc" => {
            let report = acorde_io::serialize_abc_with_report(score).map_err(|e| e.to_string())?;
            (
                report.format,
                report.output.into_bytes(),
                report.diagnostics,
                report.schema_version,
            )
        }
        "mei" => {
            let report = acorde_io::serialize_mei_with_report(score).map_err(|e| e.to_string())?;
            (
                report.format,
                report.output.into_bytes(),
                report.diagnostics,
                report.schema_version,
            )
        }
        "mscx" => {
            let report = acorde_io::serialize_mscx_with_report(score).map_err(|e| e.to_string())?;
            (
                report.format,
                report.output.into_bytes(),
                report.diagnostics,
                report.schema_version,
            )
        }
        "mscz" => {
            let report = acorde_io::serialize_mscz_with_report(score).map_err(|e| e.to_string())?;
            (
                report.format,
                report.output,
                report.diagnostics,
                report.schema_version,
            )
        }
        other => return Err(format!("unsupported output format: '.{other}'")),
    };
    let byte_count = bytes.len();
    std::fs::write(output, bytes)
        .map_err(|e| format!("cannot write '{}': {e}", output.display()))?;
    let summary = ExportReportSummary {
        schema_version,
        format,
        output_path: output.display().to_string(),
        warning_count: diagnostics
            .iter()
            .filter(|d| d.severity == acorde_io::DiagnosticSeverity::Warning)
            .count(),
        error_count: diagnostics
            .iter()
            .filter(|d| d.severity == acorde_io::DiagnosticSeverity::Error)
            .count(),
        loss_count: diagnostics.iter().filter(|d| d.is_loss()).count(),
        diagnostics,
        byte_count,
    };
    Ok(summary)
}

/// Version of the machine-readable compatibility-report envelope.
const COMPATIBILITY_REPORT_CONTRACT_VERSION: u16 = 1;

#[derive(Debug, Serialize)]
struct CompatibilityReport {
    contract_version: u16,
    tool_version: String,
    schema_version: u32,
    source_format: String,
    candidate_format: String,
    source_path: String,
    candidate_path: String,
    /// Stable local evidence identifier for the exact source bytes. This is not a
    /// cryptographic publication hash.
    source_fingerprint: String,
    /// Stable local evidence identifier for the exact candidate bytes. This is not a
    /// cryptographic publication hash.
    candidate_fingerprint: String,
    change_count: usize,
    semantic_equivalent: bool,
    analysis_changed_categories: Vec<acorde_analysis::AnalysisCategory>,
    analysis_equivalent: bool,
    lossless: bool,
    changes: Vec<acorde_core::ScoreChange>,
    source_warning_count: usize,
    source_error_count: usize,
    source_loss_count: usize,
    source_diagnostics: Vec<acorde_io::Diagnostic>,
    candidate_warning_count: usize,
    candidate_error_count: usize,
    candidate_loss_count: usize,
    candidate_diagnostics: Vec<acorde_io::Diagnostic>,
}

fn cmd_compatibility_report(
    source: &Path,
    candidate: &Path,
    fail_on_differences: bool,
    fail_on_loss: bool,
) -> Result<(), String> {
    let report = build_compatibility_report(source, candidate)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report)
            .map_err(|e| format!("compatibility report serialization failed: {e}"))?
    );
    if fail_on_differences && (!report.semantic_equivalent || !report.analysis_equivalent) {
        return Err(format!(
            "compatibility report found {} semantic difference(s) and {} analysis category change(s)",
            report.change_count,
            report.analysis_changed_categories.len()
        ));
    }
    if fail_on_loss && report.source_loss_count + report.candidate_loss_count > 0 {
        return Err(format!(
            "compatibility report found {} information-loss diagnostic(s)",
            report.source_loss_count + report.candidate_loss_count
        ));
    }
    Ok(())
}

fn build_compatibility_report(
    source: &Path,
    candidate: &Path,
) -> Result<CompatibilityReport, String> {
    let source_fingerprint = file_fingerprint(source)?;
    let candidate_fingerprint = file_fingerprint(candidate)?;
    let source_report = parse_report(source)?;
    let candidate_report = parse_report(candidate)?;
    let changes = acorde_core::diff(&source_report.score, &candidate_report.score);
    let source_analysis = acorde_analysis::analyze_score(&source_report.score);
    let candidate_analysis = acorde_analysis::analyze_score(&candidate_report.score);
    let analysis_diff = acorde_analysis::diff_analysis(&source_analysis, &candidate_analysis);
    let analysis_equivalent = analysis_diff.is_empty();
    let analysis_changed_categories = analysis_diff.changed_categories;
    Ok(CompatibilityReport {
        contract_version: COMPATIBILITY_REPORT_CONTRACT_VERSION,
        tool_version: env!("CARGO_PKG_VERSION").to_string(),
        schema_version: source_report.schema_version,
        source_format: source_report.format.clone(),
        candidate_format: candidate_report.format.clone(),
        source_path: source.display().to_string(),
        candidate_path: candidate.display().to_string(),
        source_fingerprint,
        candidate_fingerprint,
        change_count: changes.len(),
        semantic_equivalent: changes.is_empty(),
        analysis_changed_categories,
        analysis_equivalent,
        lossless: changes.is_empty()
            && source_report.loss_count() + candidate_report.loss_count() == 0,
        changes,
        source_warning_count: source_report.warning_count(),
        source_error_count: source_report.error_count(),
        source_loss_count: source_report.loss_count(),
        source_diagnostics: source_report.diagnostics,
        candidate_warning_count: candidate_report.warning_count(),
        candidate_error_count: candidate_report.error_count(),
        candidate_loss_count: candidate_report.loss_count(),
        candidate_diagnostics: candidate_report.diagnostics,
    })
}

fn file_fingerprint(path: &Path) -> Result<String, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    Ok(bytes_fingerprint(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command as ProcessCommand;

    fn invoke(args: &[&str]) -> Result<(), String> {
        let cli = Cli::try_parse_from(std::iter::once("acorde").chain(args.iter().copied()))
            .expect("CLI arguments parse");
        run(&cli)
    }

    fn set_black(pixels: &mut [u8], width: u32, x: u32, y: u32) {
        pixels[y as usize * width as usize + x as usize] = 0;
    }

    fn write_synthetic_omr_png(path: &Path) {
        let (width, height) = (240, 100);
        let mut pixels = vec![255; width as usize * height as usize];
        for y in [30, 40, 50, 60, 70] {
            for x in 10..=230 {
                set_black(&mut pixels, width, x, y);
            }
        }
        for x in [10, 120, 230] {
            for y in 30..=70 {
                set_black(&mut pixels, width, x, y);
            }
        }
        for (center_x, center_y) in [(65, 55), (175, 55)] {
            for y in center_y - 3..=center_y + 3 {
                for x in center_x - 5..=center_x + 5 {
                    let dx = x as i32 - center_x as i32;
                    let dy = y as i32 - center_y as i32;
                    if dx * dx * 2 + dy * dy * 5 <= 45 {
                        set_black(&mut pixels, width, x, y);
                    }
                }
            }
        }
        let file = std::fs::File::create(path).expect("temporary PNG is writable");
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("PNG header is writable");
        writer
            .write_image_data(&pixels)
            .expect("PNG image data is writable");
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(name)
    }

    #[test]
    fn playback_report_is_deterministic_and_respects_measure_range() {
        let score = parse_score(&fixture("simple.musicxml")).expect("fixture parses");
        let all = playback_report_events(&score, Some(120), None, None, None)
            .expect("full report succeeds");
        let partial = playback_report_events(&score, Some(120), None, Some(0), Some(0))
            .expect("partial report succeeds");
        let repeated = playback_report_events(&score, Some(120), None, None, None)
            .expect("repeated report succeeds");
        assert_eq!(all, repeated);
        assert!(!all.is_empty());
        assert!(!partial.is_empty());
        assert!(partial.len() <= all.len());
        assert!(partial.iter().all(|event| event.time_beats >= 0.0));
    }

    #[test]
    fn playback_report_can_project_written_onsets_without_fermata_holds() {
        let score = parse_score(&fixture("openscore_lieder_just_for_today.mxl"))
            .expect("lieder fixture parses");
        let first_in_measure_six = |events: &[acorde_core::PlaybackEvent]| {
            events
                .iter()
                .filter(|event| {
                    event
                        .source
                        .as_ref()
                        .is_some_and(|source| source.measure == 5)
                })
                .map(|event| event.time_beats)
                .reduce(f64::min)
                .expect("measure six has sounding notes")
        };
        let default_events = playback_report_events(&score, None, None, None, None).unwrap();
        let written_events = playback_report_events(&score, None, Some(1.0), None, None).unwrap();
        assert_eq!(first_in_measure_six(&default_events), 16.0);
        assert_eq!(first_in_measure_six(&written_events), 15.0);
        assert_eq!(default_events.len(), written_events.len());
        assert!(playback_report_events(&score, None, Some(f64::NAN), None, None).is_err());
    }

    #[test]
    fn omr_command_writes_a_reparsable_mscz_only_when_the_plan_is_ready() {
        let stem = format!("acorde-cli-omr-{}", std::process::id());
        let input = std::env::temp_dir().join(format!("{stem}.png"));
        let output = std::env::temp_dir().join(format!("{stem}.mscz"));
        let report = std::env::temp_dir().join(format!("{stem}.json"));
        write_synthetic_omr_png(&input);
        cmd_omr(
            &input,
            &output,
            0.9,
            acorde_omr::RecognitionConfig::default(),
            Some(&report),
        )
        .expect("OMR conversion succeeds");
        let reparsed = acorde_io::parse_mscz(&std::fs::read(&output).expect("MSCZ exists"))
            .expect("OMR MSCZ reparses");
        assert_eq!(reparsed.parts[0].staves[0].measures.len(), 2);
        let report_json = std::fs::read_to_string(&report).expect("OMR report exists");
        assert!(report_json.contains("\"ready\": true"));
        std::fs::remove_file(input).expect("temporary PNG is removable");
        std::fs::remove_file(output).expect("temporary MSCZ is removable");
        std::fs::remove_file(report).expect("temporary report is removable");
    }

    #[test]
    fn omr_command_writes_a_failure_report_without_writing_mscz() {
        let stem = format!("acorde-cli-omr-failure-{}", std::process::id());
        let input = std::env::temp_dir().join(format!("{stem}.png"));
        let output = std::env::temp_dir().join(format!("{stem}.mscz"));
        let report = std::env::temp_dir().join(format!("{stem}.json"));
        let file = std::fs::File::create(&input).expect("temporary PNG is writable");
        let mut encoder = png::Encoder::new(file, 16, 16);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("PNG header is writable");
        writer
            .write_image_data(&vec![255; 16 * 16])
            .expect("PNG image data is writable");
        drop(writer);

        let error = cmd_omr(
            &input,
            &output,
            0.9,
            acorde_omr::RecognitionConfig::default(),
            Some(&report),
        )
        .expect_err("staff-free image must be rejected");
        assert!(error.contains("no five-line staff"), "{error}");
        assert!(!output.exists());
        let report_json = std::fs::read_to_string(&report).expect("failure report exists");
        assert!(report_json.contains("\"ready\": false"));
        assert!(report_json.contains("\"recognition_error\""));
        std::fs::remove_file(input).expect("temporary PNG is removable");
        std::fs::remove_file(report).expect("temporary report is removable");
    }

    #[test]
    fn omr_evaluate_compares_an_accepted_image_with_a_reference_mscz() {
        let stem = format!("acorde-cli-omr-evaluate-{}", std::process::id());
        let input = std::env::temp_dir().join(format!("{stem}.png"));
        let expected = std::env::temp_dir().join(format!("{stem}.mscz"));
        let conversion_report = std::env::temp_dir().join(format!("{stem}-conversion.json"));
        let evaluation_report = std::env::temp_dir().join(format!("{stem}-evaluation.json"));
        write_synthetic_omr_png(&input);
        cmd_omr(
            &input,
            &expected,
            0.9,
            acorde_omr::RecognitionConfig::default(),
            Some(&conversion_report),
        )
        .expect("synthetic OMR conversion succeeds");

        cmd_omr_evaluate(
            &input,
            &expected,
            0.9,
            acorde_omr::RecognitionConfig::default(),
            Some(&evaluation_report),
        )
        .expect("same image and reference are equivalent");
        let report_json =
            std::fs::read_to_string(&evaluation_report).expect("evaluation report exists");
        assert!(report_json.contains("\"compared\": true"));
        assert!(report_json.contains("\"semantic_equivalent\": true"));

        std::fs::remove_file(input).expect("temporary PNG is removable");
        std::fs::remove_file(expected).expect("temporary MSCZ is removable");
        std::fs::remove_file(conversion_report).expect("temporary conversion report is removable");
        std::fs::remove_file(evaluation_report).expect("temporary evaluation report is removable");
    }

    #[test]
    fn omr_apply_report_writes_a_reparsable_mscz_for_a_ready_provider_report() {
        let stem = format!("acorde-cli-omr-apply-report-{}", std::process::id());
        let input = std::env::temp_dir().join(format!("{stem}.png"));
        let provider_report = std::env::temp_dir().join(format!("{stem}-provider.json"));
        let output = std::env::temp_dir().join(format!("{stem}.mscz"));
        let application_report = std::env::temp_dir().join(format!("{stem}-application.json"));
        write_synthetic_omr_png(&input);
        let recognition = acorde_omr::recognize_png(
            &std::fs::read(&input).expect("synthetic PNG is readable"),
            &acorde_omr::RecognitionConfig::default(),
        )
        .expect("synthetic PNG is recognized");
        std::fs::write(
            &provider_report,
            serde_json::to_vec(&recognition).expect("recognition report serializes"),
        )
        .expect("provider report is writable");

        cmd_omr_apply_report(&provider_report, &output, 0.9, Some(&application_report))
            .expect("ready provider report applies");
        acorde_io::parse_mscz(&std::fs::read(&output).expect("MSCZ exists"))
            .expect("provider-applied MSCZ reparses");
        let report_json =
            std::fs::read_to_string(&application_report).expect("application report exists");
        assert!(report_json.contains("\"ready\": true"));

        std::fs::remove_file(input).expect("temporary PNG is removable");
        std::fs::remove_file(provider_report).expect("temporary provider report is removable");
        std::fs::remove_file(output).expect("temporary MSCZ is removable");
        std::fs::remove_file(application_report)
            .expect("temporary application report is removable");
    }

    #[test]
    fn omr_apply_report_records_malformed_json_without_writing_mscz() {
        let stem = format!("acorde-cli-omr-apply-report-invalid-{}", std::process::id());
        let input = std::env::temp_dir().join(format!("{stem}.json"));
        let output = std::env::temp_dir().join(format!("{stem}.mscz"));
        let report = std::env::temp_dir().join(format!("{stem}-application.json"));
        std::fs::write(&input, b"not a recognition report").expect("invalid report is writable");

        let error = cmd_omr_apply_report(&input, &output, 0.9, Some(&report))
            .expect_err("malformed provider report must be rejected");
        assert!(error.contains("cannot parse OMR report"), "{error}");
        assert!(!output.exists());
        let report_json = std::fs::read_to_string(&report).expect("failure report exists");
        assert!(report_json.contains("\"ready\": false"));
        assert!(report_json.contains("\"recognition_error\""));

        std::fs::remove_file(input).expect("temporary input is removable");
        std::fs::remove_file(report).expect("temporary application report is removable");
    }

    #[test]
    #[ignore = "requires MuseScore Studio; set ACORDE_MUSESCORE_BIN to its mscore executable"]
    fn omr_output_reopens_in_musescore_and_exports_parseable_musicxml() {
        let musescore = std::env::var_os("ACORDE_MUSESCORE_BIN")
            .map(PathBuf::from)
            .expect("set ACORDE_MUSESCORE_BIN to the MuseScore mscore executable");
        let stem = format!("acorde-cli-omr-musescore-{}", std::process::id());
        let input = std::env::temp_dir().join(format!("{stem}.png"));
        let mscz = std::env::temp_dir().join(format!("{stem}.mscz"));
        let omr_report = std::env::temp_dir().join(format!("{stem}-omr.json"));
        let musicxml = std::env::temp_dir().join(format!("{stem}.musicxml"));
        let muse_home = std::env::temp_dir().join(format!("{stem}-musescore-home"));
        std::fs::create_dir_all(&muse_home).expect("isolated MuseScore home is writable");
        write_synthetic_omr_png(&input);
        cmd_omr(
            &input,
            &mscz,
            0.9,
            acorde_omr::RecognitionConfig::default(),
            Some(&omr_report),
        )
        .expect("synthetic OMR conversion succeeds");

        let status = ProcessCommand::new(&musescore)
            .arg("-F")
            .arg("-o")
            .arg(&musicxml)
            .arg(&mscz)
            .env("HOME", &muse_home)
            .env("XDG_CONFIG_HOME", &muse_home)
            .env("XDG_DATA_HOME", &muse_home)
            .status()
            .expect("MuseScore process starts");
        let reparsed = status.success().then(|| parse_score(&musicxml));

        std::fs::remove_file(input).expect("temporary PNG is removable");
        std::fs::remove_file(mscz).expect("temporary MSCZ is removable");
        std::fs::remove_file(omr_report).expect("temporary OMR report is removable");
        if musicxml.exists() {
            std::fs::remove_file(&musicxml).expect("temporary MusicXML is removable");
        }
        std::fs::remove_dir_all(muse_home).expect("isolated MuseScore home is removable");
        assert!(status.success(), "MuseScore exited with {status}");
        let reparsed = reparsed
            .expect("MuseScore must produce a reparseable output on success")
            .expect("MuseScore MusicXML output reparses");
        assert_eq!(reparsed.parts[0].staves[0].measures.len(), 2);
    }

    #[test]
    fn omr_evaluate_records_a_withheld_image_without_comparing_the_reference() {
        let stem = format!("acorde-cli-omr-evaluate-withheld-{}", std::process::id());
        let input = std::env::temp_dir().join(format!("{stem}.png"));
        let absent_reference = std::env::temp_dir().join(format!("{stem}-missing.mscz"));
        let report = std::env::temp_dir().join(format!("{stem}.json"));
        let file = std::fs::File::create(&input).expect("temporary PNG is writable");
        let mut encoder = png::Encoder::new(file, 16, 16);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("PNG header is writable");
        writer
            .write_image_data(&vec![255; 16 * 16])
            .expect("PNG image data is writable");
        drop(writer);

        let error = cmd_omr_evaluate(
            &input,
            &absent_reference,
            0.9,
            acorde_omr::RecognitionConfig::default(),
            Some(&report),
        )
        .expect_err("staff-free image must be withheld before reference parsing");
        assert!(error.contains("no five-line staff"), "{error}");
        let report_json = std::fs::read_to_string(&report).expect("withheld report exists");
        assert!(report_json.contains("\"ready\": false"));
        assert!(report_json.contains("\"compared\": false"));
        assert!(report_json.contains("\"recognition_error\""));

        std::fs::remove_file(input).expect("temporary PNG is removable");
        std::fs::remove_file(report).expect("temporary report is removable");
    }

    #[test]
    fn omr_evaluate_withholds_a_recognized_image_below_the_confidence_threshold() {
        let stem = format!("acorde-cli-omr-evaluate-review-{}", std::process::id());
        let input = std::env::temp_dir().join(format!("{stem}.png"));
        let absent_reference = std::env::temp_dir().join(format!("{stem}-missing.mscz"));
        let report = std::env::temp_dir().join(format!("{stem}.json"));
        write_synthetic_omr_png(&input);

        // The staff is recognized, but no proposal can meet a perfect-confidence bar, so the
        // reference is never opened (it does not exist) and no comparison is reported.
        let error = cmd_omr_evaluate(
            &input,
            &absent_reference,
            1.0,
            acorde_omr::RecognitionConfig::default(),
            Some(&report),
        )
        .expect_err("a plan below the threshold must be withheld");
        assert!(error.contains("requires review"), "{error}");
        let report_json = std::fs::read_to_string(&report).expect("review report exists");
        assert!(report_json.contains("\"ready\": false"));
        assert!(report_json.contains("\"compared\": false"));
        assert!(report_json.contains("\"recognition_error\": null"));

        std::fs::remove_file(input).expect("temporary PNG is removable");
        std::fs::remove_file(report).expect("temporary report is removable");
    }

    #[test]
    fn playback_report_rejects_reversed_measure_range() {
        let score = parse_score(&fixture("simple.musicxml")).expect("fixture parses");
        let error = playback_report_events(&score, None, None, Some(1), Some(0))
            .expect_err("reversed range must fail");
        assert!(error.contains("--loop-start must not exceed --loop-end"));
    }

    #[test]
    fn render_command_writes_deterministic_interactive_svg() {
        let output =
            std::env::temp_dir().join(format!("acorde-cli-render-{}.svg", std::process::id()));
        cmd_render(
            &fixture("simple.musicxml"),
            &output,
            900.0,
            24.0,
            4,
            true,
            false,
        )
        .expect("render command succeeds");
        let svg = std::fs::read_to_string(&output).expect("render output exists");
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("data-note-addr"));
        std::fs::remove_file(output).expect("temporary render output is removable");
    }

    #[test]
    fn preview_command_writes_small_single_system_svg() {
        let output =
            std::env::temp_dir().join(format!("acorde-cli-preview-{}.svg", std::process::id()));
        let args = |measures, measures_per_system| PreviewArgs {
            measures,
            width: 320.0,
            staff_size: 6.0,
            measures_per_system,
            title: false,
            interactive: false,
        };
        cmd_preview(&fixture("simple.musicxml"), &output, args(2, None))
            .expect("preview command succeeds");
        let svg = std::fs::read_to_string(&output).expect("preview output exists");
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("width=\"320.00\""));
        assert!(svg.contains("1 systems"));
        assert!(!svg.contains("data-note-addr"));
        cmd_preview(&fixture("simple.musicxml"), &output, args(2, Some(1)))
            .expect("wrapped preview succeeds");
        let error = cmd_preview(&fixture("simple.musicxml"), &output, args(0, None))
            .expect_err("zero measures must fail");
        assert!(error.contains("preview measures"));
        std::fs::remove_file(output).expect("temporary preview output is removable");
    }

    #[test]
    fn convert_path_returns_export_loss_diagnostics() {
        let import = parse_report(&fixture("interchange_harm_analysis.mei"))
            .expect("MEI fixture report succeeds");
        let output = std::env::temp_dir().join(format!(
            "acorde-cli-convert-diagnostics-{}.musicxml",
            std::process::id()
        ));
        let diagnostics =
            write_score_with_report(&import.score, &output).expect("MusicXML conversion succeeds");
        assert!(diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "musicxml.export-unsupported-mei-harmony-type"));
        std::fs::remove_file(output).expect("temporary conversion output is removable");
    }

    #[test]
    fn render_report_preserves_import_and_renderer_boundaries() {
        let output = std::env::temp_dir().join(format!(
            "acorde-cli-render-report-{}.svg",
            std::process::id()
        ));
        let report =
            render_report_summary(&fixture("simple.musicxml"), &output, 900.0, 24.0, 4, true)
                .expect("render report succeeds");
        assert_eq!(report.render_report_schema_version, 1);
        assert_eq!(report.input_format, "musicxml");
        assert_eq!(report.import_warning_count, 0);
        assert_eq!(report.import_error_count, 0);
        assert_eq!(report.import_loss_count, 0);
        assert!(report.import_diagnostics.is_empty());
        assert!(report.renderer_issues.is_empty());
        assert!(report.svg_byte_count > 0);
        assert!(report.svg_fingerprint.is_some());
        std::fs::remove_file(output).expect("temporary render report output is removable");
    }

    #[test]
    fn render_report_fingerprint_is_stable_for_same_input_and_options() {
        let first_output = std::env::temp_dir().join(format!(
            "acorde-cli-render-report-fingerprint-first-{}.svg",
            std::process::id()
        ));
        let second_output = std::env::temp_dir().join(format!(
            "acorde-cli-render-report-fingerprint-second-{}.svg",
            std::process::id()
        ));
        let first = render_report_summary(
            &fixture("simple.musicxml"),
            &first_output,
            900.0,
            24.0,
            4,
            true,
        )
        .expect("first render report succeeds");
        let second = render_report_summary(
            &fixture("simple.musicxml"),
            &second_output,
            900.0,
            24.0,
            4,
            true,
        )
        .expect("second render report succeeds");
        assert_eq!(first.svg_byte_count, second.svg_byte_count);
        assert_eq!(first.svg_fingerprint, second.svg_fingerprint);
        std::fs::remove_file(first_output).expect("first temporary output is removable");
        std::fs::remove_file(second_output).expect("second temporary output is removable");
    }

    #[test]
    fn render_report_retains_rejected_renderer_diagnostics() {
        let output = std::env::temp_dir().join(format!(
            "acorde-cli-render-report-rejected-{}.svg",
            std::process::id()
        ));
        let report = render_report_summary(
            &fixture("render_preflight_unsupported.musicxml"),
            &output,
            900.0,
            24.0,
            4,
            true,
        )
        .expect("diagnostic report succeeds even when rendering is rejected");
        assert!(!report.rendered);
        assert_eq!(report.svg_byte_count, 0);
        assert!(report.render_error.is_some());
        assert!(!report.renderer_issues.is_empty());
        assert!(!output.exists());
    }

    #[test]
    fn render_report_covers_declared_local_input_formats() {
        let cases = [
            ("simple.musicxml", "musicxml"),
            ("sample.abc", "abc"),
            ("interchange_subset.mei", "mei"),
            ("interchange_subset.mscx", "mscx"),
            ("4_steps_in_31-et_on_c.mid", "midi"),
            ("chorale_excerpt.krn", "humdrum"),
            ("incipit_compact.pae", "pae"),
        ];
        for (index, (name, format)) in cases.iter().enumerate() {
            let output = std::env::temp_dir().join(format!(
                "acorde-cli-render-format-{}-{}.svg",
                std::process::id(),
                index
            ));
            let report = render_report_summary(&fixture(name), &output, 900.0, 24.0, 4, true)
                .unwrap_or_else(|error| panic!("{name} report failed: {error}"));
            assert_eq!(report.input_format, *format);
            assert!(report.rendered, "{name} should render: {report:?}");
            assert!(report.render_error.is_none());
            assert!(report.svg_byte_count > 0);
            std::fs::remove_file(output).expect("temporary format output is removable");
        }
    }

    #[test]
    fn playback_compare_reports_tolerance_and_rejects_invalid_tolerance() {
        let score = parse_score(&fixture("simple.musicxml")).expect("fixture parses");
        let expected = playback_report_events(&score, Some(120), None, None, None)
            .expect("expected schedule succeeds");
        let mut actual = expected.clone();
        actual[0].time_secs += 0.01;
        let report = playback_comparison_report(&expected, &actual, 0.005, 0.005)
            .expect("comparison succeeds");
        assert!(!report.within_tolerance);
        assert_eq!(report.matched_events, expected.len() - 1);
        assert!(playback_comparison_report(&expected, &actual, -0.001, 0.005).is_err());
    }

    #[test]
    fn compatibility_report_records_tool_and_input_evidence() {
        let input = fixture("simple.musicxml");
        let report = build_compatibility_report(&input, &input)
            .expect("identical fixture compatibility report succeeds");
        assert_eq!(
            report.contract_version,
            COMPATIBILITY_REPORT_CONTRACT_VERSION
        );
        assert_eq!(report.tool_version, env!("CARGO_PKG_VERSION"));
        assert!(report.source_fingerprint.starts_with("fnv1a64-"));
        assert_eq!(report.source_fingerprint, report.candidate_fingerprint);
        assert!(report.semantic_equivalent);
    }

    #[test]
    fn print_report_config_preserves_preset_and_publication_policies() {
        let config = build_print_config(&PrintReportOptions {
            preset: PrintPresetArg::LetterPart,
            part: Some(2),
            measures_per_system: 3,
            systems_per_page: Some(4),
            title_page: true,
            running_title: Some("Suite"),
            header_text: Some("Header"),
            footer_text: Some("Footer"),
            page_number_in_footer: true,
            show_part_names: false,
            fail_on_issues: false,
            scale: 1.1,
            first_system_measures: Some(2),
            system_height_policy: PrintSystemHeightPolicyArg::Fixed,
            final_page_policy: PrintFinalPagePolicyArg::Balance,
            notation_break_policy: PrintNotationBreakPolicyArg::KeepVoltaTogether,
            pickup_policy: PrintPickupPolicyArg::Preserve,
        })
        .expect("print config succeeds");
        assert_eq!(config.paper_size, acorde_layout::PaperSize::Letter);
        assert_eq!(
            config.part_layout,
            acorde_layout::PartLayoutPolicy::ExtractedPart { part_index: 2 }
        );
        assert_eq!(config.measures_per_system, 3);
        assert_eq!(config.systems_per_page, Some(4));
        assert_eq!(config.scale, 1.1);
        assert_eq!(config.first_system_measures, Some(2));
        assert_eq!(
            config.system_height_policy,
            acorde_layout::SystemHeightPolicy::Fixed
        );
        assert_eq!(
            config.final_page_policy,
            acorde_layout::FinalPagePolicy::Balance
        );
        assert_eq!(
            config.notation_break_policy,
            acorde_layout::NotationBreakPolicy::KeepVoltaTogether
        );
        assert_eq!(config.pickup_policy, acorde_layout::PickupPolicy::Preserve);
        assert!(config.publication.title_page);
        assert_eq!(config.publication.running_title.as_deref(), Some("Suite"));
        assert_eq!(config.publication.header_text.as_deref(), Some("Header"));
        assert_eq!(config.publication.footer_text.as_deref(), Some("Footer"));
        assert!(config.publication.page_number_in_footer);
        assert!(!config.publication.show_part_names);
    }

    #[test]
    fn print_report_config_rejects_part_on_full_score_preset() {
        let error = build_print_config(&PrintReportOptions {
            preset: PrintPresetArg::A4Score,
            part: Some(0),
            measures_per_system: 4,
            systems_per_page: None,
            title_page: false,
            running_title: None,
            header_text: None,
            footer_text: None,
            page_number_in_footer: false,
            show_part_names: true,
            fail_on_issues: false,
            scale: 1.0,
            first_system_measures: None,
            system_height_policy: PrintSystemHeightPolicyArg::StaffAware,
            final_page_policy: PrintFinalPagePolicyArg::AllowSingleSystem,
            notation_break_policy: PrintNotationBreakPolicyArg::Preserve,
            pickup_policy: PrintPickupPolicyArg::Auto,
        })
        .expect_err("full score must reject part selection");
        assert!(error.contains("requires an extracted-part preset"));
    }

    #[test]
    fn real_five_staff_score_paginates_without_truncating_measures() {
        let import = parse_report(&fixture("openscore_lieder_aloha_oe.mxl"))
            .expect("licensed MusicXML fixture imports");
        assert_eq!(import.error_count(), 0);
        let layout = acorde_layout::compute_print_layout(
            &import.score,
            &acorde_layout::PrintPreset::A4Score.config(),
        )
        .expect("five-staff A4 layout");
        assert_eq!(layout.pages.len(), 3);
        assert_eq!(
            layout
                .pages
                .iter()
                .map(|page| page.systems.len())
                .collect::<Vec<_>>(),
            vec![2, 2, 2]
        );
        assert!(
            layout
                .pages
                .iter()
                .flat_map(|page| &page.systems)
                .all(|system| {
                    system.height_mm >= 104.0
                        && system.top_mm >= 16.0
                        && system.top_mm + system.height_mm <= 281.0
                })
        );
        assert_eq!(layout.pages[0].systems[0].measure_indices, vec![0, 1, 2, 3]);
        assert_eq!(layout.pages[2].systems[1].measure_indices.last(), Some(&22));
    }

    #[test]
    fn analysis_benchmark_timing_requires_cpu_label_and_reports_host_metadata() {
        let cases: [acorde_analysis::BenchmarkCase<'_>; 0] = [];
        let report = acorde_analysis::run_benchmark_suite(&cases);
        assert!(measure_benchmark(&cases, &report, 1, None).is_err());
        assert!(measure_benchmark(&cases, &report, 0, Some("test CPU")).is_err());

        let timing =
            measure_benchmark(&cases, &report, 3, Some(" test CPU ")).expect("timing succeeds");
        assert_eq!(timing.repetitions, 3);
        assert_eq!(timing.cpu_label, "test CPU");
        assert_eq!(timing.host_os, std::env::consts::OS);
        assert_eq!(timing.host_arch, std::env::consts::ARCH);
        assert!(timing.min_us <= timing.median_us);
        assert!(timing.median_us <= timing.max_us);
    }

    #[test]
    fn vertical_report_records_key_source_and_window_mode() {
        let input = fixture("chorale_excerpt.krn");
        let written = vertical_report(&input, false, false).expect("vertical analysis succeeds");
        assert_eq!(written["key_source"], "written");
        assert_eq!(written["arpeggiated_bars"], false);
        assert!(written["global_key"].is_null());
        assert!(!written["sonorities"].as_array().unwrap().is_empty());

        let inferred = vertical_report(&input, true, true).expect("inferred analysis succeeds");
        assert_eq!(inferred["key_source"], "aarden-essen-first-candidate");
        assert_eq!(inferred["arpeggiated_bars"], true);
        assert!(!inferred["global_key"].is_null());
        assert_eq!(inferred["score_fingerprint"], written["score_fingerprint"]);
        assert!(vertical_report(&input, true, false).is_ok());
        assert!(vertical_report(&input, false, true).is_ok());
    }

    #[test]
    fn local_keys_report_covers_every_measure_for_both_methods() {
        let input = fixture("chorale_excerpt.krn");
        let score = parse_score(&input).unwrap();
        let measures = score.parts[0].staves[0].measures.len();
        let window = local_keys_report(&input, 1, LocalKeyMethod::Window).expect("window analysis");
        assert_eq!(window["method"], "window");
        assert_eq!(window["radius_measures"], 1);
        assert_eq!(window["local_keys"].as_array().unwrap().len(), measures);
        let path = local_keys_report(&input, 1, LocalKeyMethod::Path).expect("path analysis");
        assert_eq!(path["method"], "path");
        assert_eq!(
            path["radius_measures"],
            acorde_analysis::LOCAL_KEY_PATH_RADIUS_MEASURES
        );
        assert_eq!(path["local_keys"].as_array().unwrap().len(), measures);
        let regions =
            local_keys_report(&input, 1, LocalKeyMethod::Regions).expect("regions analysis");
        assert_eq!(regions["method"], "regions");
        assert_eq!(regions["radius_measures"], 0);
        assert_eq!(regions["local_keys"].as_array().unwrap().len(), measures);
    }

    #[test]
    fn cli_reads_kern_and_pae_and_runs_remaining_analyses() {
        let kern = fixture("chorale_excerpt.krn");
        let kern = kern.to_str().unwrap();
        let pae = fixture("incipit_fields.pae");
        let pae = pae.to_str().unwrap();
        for args in [
            vec!["info", kern],
            vec!["info", pae],
            vec!["report", pae],
            vec!["analyze", kern, "--rank-tied-keys"],
            vec!["analyze", kern, "--aarden-essen-keys"],
            vec!["analyze-vertical", kern, "--infer-key"],
            vec!["analyze-cadences", kern],
            vec!["analyze-cadences", kern, "--infer-key"],
            vec!["analyze-cadences", kern, "--method", "phrase"],
            vec!["analyze-cadences", kern, "--method", "learned"],
            vec!["analyze-cadences", kern, "--method", "features"],
            vec![
                "analyze-selection",
                kern,
                "--parts",
                "0",
                "--staves",
                "0:0",
                "--voices",
                "0,1",
                "--measures",
                "0-1",
                "--analyses",
                "summary,slices,set-classes,key,local-keys,roman,cadences,learned-cadences,melody,voice-leading,features",
            ],
            vec!["analyze-selection", kern, "--chordify", "--measures", "1"],
            vec!["analyze-local-keys", kern, "--method", "path"],
            vec!["realize-chord-symbol", "F#m7b5/E"],
            vec!["realize-figured-bass", "C3 A2:6 G2:7 C3", "--limit", "2"],
            vec![
                "realize-figured-bass",
                "A2 E2:7 A2",
                "--key",
                "a",
                "--mode",
                "minor",
                "--parts",
                "3",
                "--max-pitch",
                "G5",
                "--limit",
                "0",
                "--rule",
                "forbidParallelFifths=false",
                "--rule",
                "upperPartsMaxSemitoneSeparation=none",
                "--rule",
                "partMovementLimits=1:4,2:5",
            ],
            vec!["search-melody", kern, "--pattern", "* *:1", "--encodings"],
            vec![
                "search-melody",
                kern,
                "--pattern",
                "C:1 rest:1/2",
                "--rhythm",
            ],
            vec!["search-melody", kern, "--pattern", "*", "--names"],
            vec!["most-common-rhythms", kern],
            vec!["count-lengths", kern],
            vec!["count-pitches", kern, "--attribute", "name-with-octave"],
            vec!["count-pitches", kern, "--attribute", "step"],
            vec!["count-pitches", kern, "--attribute", "octave"],
            vec!["count-pitches", kern, "--attribute", "pitch-class"],
            vec!["count-pitches", kern, "--attribute", "midi"],
            vec!["similar-melodies", kern, kern, pae, "--method", "weighted"],
            vec!["similar-melodies", kern, pae, "--method", "no-rhythm"],
            vec!["similar-melodies", kern, pae, "--method", "only-rhythm"],
        ] {
            invoke(&args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
        }
        for args in [
            vec!["realize-chord-symbol", "Bb"],
            vec!["realize-figured-bass", "C3:x"],
            vec![
                "realize-figured-bass",
                "C3",
                "--rule",
                "forbidParallelFifths=maybe",
            ],
            vec![
                "realize-figured-bass",
                "C3",
                "--rule",
                "partMovementLimits=1",
            ],
            vec!["realize-figured-bass", "C3", "--rule", "colour=1"],
            vec!["realize-figured-bass", "C3", "--mode", "lydian"],
            vec!["count-pitches", kern, "--attribute", "colour"],
            vec!["similar-melodies", kern, pae, "--method", "fuzzy"],
            vec!["search-melody", kern, "--pattern", "C:x"],
        ] {
            assert!(invoke(&args).is_err(), "{args:?}");
        }
        assert!(
            invoke(&[
                "analyze-cadences",
                kern,
                "--method",
                "phrase",
                "--infer-key"
            ])
            .unwrap_err()
            .contains("--infer-key")
        );
        assert!(
            invoke(&[
                "analyze-cadences",
                kern,
                "--method",
                "learned",
                "--infer-key"
            ])
            .unwrap_err()
            .contains("--infer-key")
        );
        for (flag, value, message) in [
            ("--staves", "0", "part:staff"),
            ("--staves", "x:0", "invalid part"),
            ("--staves", "0:x", "invalid staff"),
            ("--measures", "a-2", "invalid --measures"),
            ("--measures", "0-b", "invalid --measures"),
            ("--measures", "0-999", "not a range"),
        ] {
            let error = invoke(&["analyze-selection", kern, flag, value]).unwrap_err();
            assert!(error.contains(message), "{flag} {value}: {error}");
        }
        let chordified = std::env::temp_dir().join(format!(
            "acorde-cli-chordify-{}.musicxml",
            std::process::id()
        ));
        invoke(&[
            "chordify",
            kern,
            chordified.to_str().unwrap(),
            "--voices",
            "0",
        ])
        .unwrap();
        let reduced = parse_score(&chordified).unwrap();
        assert_eq!(reduced.parts.len(), 1);
        assert_eq!(reduced.parts[0].staves.len(), 2);
        let _ = std::fs::remove_file(&chordified);
        let unknown = std::env::temp_dir().join(format!(
            "acorde-cli-unknown-input-{}.txt",
            std::process::id()
        ));
        std::fs::write(&unknown, "not a score").unwrap();
        assert!(
            invoke(&["info", unknown.to_str().unwrap()])
                .unwrap_err()
                .contains("unsupported input format")
        );
        let _ = std::fs::remove_file(&unknown);
    }

    /// Each argument the CLI cannot honor fails before any output is written, with a reason.
    #[test]
    fn cli_rejects_arguments_it_cannot_honor_with_a_reason() {
        let directory =
            std::env::temp_dir().join(format!("acorde-cli-rejects-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = |name: &str| directory.join(name).to_string_lossy().into_owned();
        let simple = fixture("simple.musicxml");
        let simple = simple.to_str().unwrap();
        let sf2 = fixture("UprightPianoKW-small-20190703.sf2");
        let sf2 = sf2.to_str().unwrap();
        std::fs::write(path("invalid.json"), [0xff, 0xfe]).unwrap();
        std::fs::write(path("image.png"), b"not a png").unwrap();
        let (wav, mscx, json, invalid, image) = (
            path("out.wav"),
            path("out.mscx"),
            path("out.json"),
            path("invalid.json"),
            path("image.png"),
        );
        for (args, reason) in [
            (vec!["convert", simple, &json], "unsupported output format"),
            (
                vec![
                    "print-report",
                    simple,
                    "--preset",
                    "letter-score",
                    "--part",
                    "0",
                ],
                "--part requires an extracted-part preset",
            ),
            (
                vec![
                    "print-report",
                    simple,
                    "--preset",
                    "a4-score",
                    "--part",
                    "0",
                ],
                "--part requires an extracted-part preset",
            ),
            (
                vec!["print-report", simple, "--preset", "letter-part"],
                "--part is required for --preset letter-part",
            ),
            (
                vec!["audio-render", simple, sf2, &mscx],
                "audio output must use the .wav extension",
            ),
            (
                vec![
                    "audio-render",
                    simple,
                    sf2,
                    &wav,
                    "--normalize-peak-dbfs=-60",
                ],
                "normalize peak must be between -48 and -0.1 dBFS",
            ),
            (
                vec!["audio-render", simple, sf2, &wav, "--normalize-peak-dbfs=0"],
                "normalize peak must be between -48 and -0.1 dBFS",
            ),
            (
                vec!["omr", &image, &mscx],
                "OMR output must use the .mscz extension",
            ),
            (
                vec!["omr-apply-report", &invalid, &mscx],
                "OMR output must use the .mscz extension",
            ),
            (
                vec!["playback-compare", &invalid, &invalid],
                "invalid UTF-8 in playback event JSON",
            ),
        ] {
            let error = invoke(&args).expect_err(&format!("{args:?} succeeds"));
            assert!(error.contains(reason), "{args:?}: {error}");
        }
        assert!(!directory.join("out.wav").exists() && !directory.join("out.mscx").exists());
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn cli_reports_voice_leading_and_print_presets() {
        let motion = fixture("voice_leading_motion.musicxml");
        let motion = motion.to_str().unwrap();
        for args in [
            vec!["analyze-voice-leading", motion],
            vec!["print-report", motion, "--preset", "letter-score"],
            vec![
                "print-report",
                motion,
                "--preset",
                "letter-part",
                "--part",
                "0",
            ],
        ] {
            invoke(&args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
        }
    }

    /// Each analysis subcommand accepts its options and reports on a real score, and each
    /// `--profile` name selects the profile of the same name.
    #[test]
    fn cli_runs_each_analysis_report_with_its_options() {
        use clap::ValueEnum;
        for arg in KeyProfileArg::value_variants() {
            let name = arg.to_possible_value().unwrap().get_name().to_string();
            let profile = acorde_analysis::KeyProfile::from(*arg);
            assert_eq!(
                serde_json::to_value(profile).unwrap(),
                serde_json::json!(name),
                "{name}"
            );
        }
        let motion = fixture("voice_leading_motion.musicxml");
        let motion = motion.to_str().unwrap();
        for args in [
            vec!["analyze-features", motion],
            vec!["analyze-set-classes", motion],
            vec!["analyze-key-profile", motion, "--profile", "bellman-budge"],
            vec!["analyze-key-profile", motion, "--window", "4"],
            vec![
                "analyze-key-profile",
                motion,
                "--window",
                "4",
                "--no-overlap",
            ],
            vec!["analyze-key-profile", motion, "--floating-radius", "1"],
        ] {
            invoke(&args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
        }
        // Non-overlapping windows need a window size.
        assert!(
            Cli::try_parse_from(["acorde", "analyze-key-profile", motion, "--no-overlap"]).is_err()
        );
    }

    #[test]
    fn cli_engraves_rhythm_and_arranges_performer_editions() {
        let directory =
            std::env::temp_dir().join(format!("acorde-cli-editions-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let editions = fixture("arrangement/editions");
        let source = editions.join("lantern-16.musicxml");
        let source_score = parse_score(&source).unwrap();
        for (request, parts) in [("solo.json", 1), ("duet.json", 2)] {
            let output = directory.join(request.replace(".json", ".musicxml"));
            invoke(&[
                "performer-edition",
                source.to_str().unwrap(),
                editions.join(request).to_str().unwrap(),
                output.to_str().unwrap(),
            ])
            .unwrap_or_else(|error| panic!("{request}: {error}"));
            assert_eq!(parse_score(&output).unwrap().parts.len(), parts);
        }
        let bad_request = directory.join("bad.json");
        std::fs::write(&bad_request, "{").unwrap();
        assert!(
            invoke(&[
                "performer-edition",
                source.to_str().unwrap(),
                bad_request.to_str().unwrap(),
                directory.join("bad.musicxml").to_str().unwrap(),
            ])
            .unwrap_err()
            .contains("invalid performer edition request")
        );

        for three_two in [false, true] {
            let output = directory.join(format!("engraved-{three_two}.musicxml"));
            let mut args = vec![
                "engrave-rhythm",
                source.to_str().unwrap(),
                output.to_str().unwrap(),
            ];
            if three_two {
                args.push("--three-two");
            }
            invoke(&args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
            let engraved = parse_score(&output).unwrap();
            assert_eq!(engraved.parts.len(), source_score.parts.len());
        }
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn cli_read_commands_report_real_scores_and_preflight_failures() {
        let input = fixture("simple.musicxml");
        let input = input.to_str().unwrap();
        for args in [
            vec!["info", input],
            vec!["validate", input],
            vec!["report", input],
            vec!["preflight", input],
            vec!["analyze", input],
            vec!["playback-report", input],
            vec!["fingering-report", input],
            vec!["tab-performance-report", input],
            vec!["print-report", input],
            vec!["compatibility-report", input, input],
        ] {
            invoke(&args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
        }
        let unsupported = fixture("render_preflight_unsupported.musicxml");
        assert!(
            invoke(&[
                "preflight",
                unsupported.to_str().unwrap(),
                "--fail-on-issues",
            ])
            .unwrap_err()
            .contains("issue")
        );
    }

    #[test]
    fn audio_render_can_opt_in_to_realized_turns() {
        use acorde_core::{Articulation, Duration, Note, Pitch, Step};

        let directory =
            std::env::temp_dir().join(format!("acorde-cli-turn-audio-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let input = directory.join("turn.musicxml");
        let output = directory.join("turn.wav");
        let soundfont = fixture("UprightPianoKW-small-20190703.sf2");
        let mut score = Score::new("Turn", 120, 4, 4, 0, 1);
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        note.articulations.push(Articulation::Turn);
        score.parts[0].staves[0].measures[0].voices[0] = vec![note];
        std::fs::write(&input, acorde_io::serialize_musicxml(&score).unwrap()).unwrap();
        let args = [
            "audio-render",
            input.to_str().unwrap(),
            soundfont.to_str().unwrap(),
            output.to_str().unwrap(),
            "--full-sf2",
            "--sample-rate",
            "16000",
            "--channels",
            "1",
        ];
        assert!(
            invoke(&args)
                .unwrap_err()
                .contains("unrealized note expression")
        );
        invoke(&[&args[..], &["--realize-ornaments"]].concat()).unwrap();
        assert!(std::fs::metadata(&output).unwrap().len() > 44);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn cli_write_commands_produce_reparsable_outputs_and_diagnostics() {
        let directory = std::env::temp_dir().join(format!(
            "acorde-cli-coverage-{}-{}",
            std::process::id(),
            "write"
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let input = fixture("simple.musicxml");
        let source = input.to_str().unwrap();
        for extension in ["musicxml", "mid", "abc", "mei", "mscx", "mscz"] {
            let output = directory.join(format!("converted.{extension}"));
            invoke(&["convert", source, output.to_str().unwrap()]).unwrap();
            assert!(parse_score(&output).is_ok(), "{extension} output reparses");
        }

        let svg = directory.join("render.svg");
        invoke(&["render", source, svg.to_str().unwrap()]).unwrap();
        assert!(std::fs::read_to_string(&svg).unwrap().contains("<svg"));
        let report_svg = directory.join("render-report.svg");
        invoke(&["render-report", source, report_svg.to_str().unwrap()]).unwrap();
        assert!(report_svg.exists());

        for (command, extension) in [
            ("extract", "musicxml"),
            ("transpose", "musicxml"),
            ("normalize", "mscx"),
            ("export-report", "mei"),
            ("auto-tab", "musicxml"),
            ("auto-tab-report", "musicxml"),
        ] {
            let output = directory.join(format!("{command}.{extension}"));
            let args: Vec<&str> = match command {
                "extract" => vec![command, source, output.to_str().unwrap(), "--part", "0"],
                "transpose" => vec![
                    command,
                    source,
                    output.to_str().unwrap(),
                    "--semitones",
                    "2",
                ],
                _ => vec![command, source, output.to_str().unwrap()],
            };
            invoke(&args).unwrap_or_else(|error| panic!("{command}: {error}"));
            assert!(parse_score(&output).is_ok(), "{command} output reparses");
        }

        let playback =
            playback_report_events(&parse_score(&input).unwrap(), None, None, None, None).unwrap();
        let events = directory.join("events.json");
        std::fs::write(&events, serde_json::to_vec(&playback).unwrap()).unwrap();
        invoke(&[
            "playback-compare",
            events.to_str().unwrap(),
            events.to_str().unwrap(),
            "--fail-on-mismatch",
        ])
        .unwrap();

        let tab_input = fixture("external_tab.musicxml");
        let tab_output = directory.join("tab-position.musicxml");
        invoke(&[
            "tab-position",
            tab_input.to_str().unwrap(),
            tab_output.to_str().unwrap(),
            "--part",
            "0",
            "--measure",
            "0",
            "--note",
            "0",
            "--string",
            "1",
            "--fret",
            "3",
        ])
        .unwrap();
        assert!(parse_score(&tab_output).is_ok());

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn export_reports_reopen_each_format_and_auto_tab_handles_real_tablature() {
        let directory =
            std::env::temp_dir().join(format!("acorde-cli-export-formats-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let input = fixture("simple.musicxml");
        for extension in ["musicxml", "mid", "abc", "mei", "mscx", "mscz"] {
            let output = directory.join(format!("report.{extension}"));
            invoke(&[
                "export-report",
                input.to_str().unwrap(),
                output.to_str().unwrap(),
            ])
            .unwrap_or_else(|error| panic!("{extension}: {error}"));
            assert!(parse_score(&output).is_ok(), "{extension} must reopen");
        }
        let unsupported = directory.join("report.invalid");
        assert!(
            invoke(&[
                "export-report",
                input.to_str().unwrap(),
                unsupported.to_str().unwrap()
            ])
            .is_err()
        );
        assert!(!unsupported.exists());

        let tab = fixture("external_tab.musicxml");
        let output = directory.join("auto-tab.musicxml");
        invoke(&[
            "auto-tab-report",
            tab.to_str().unwrap(),
            output.to_str().unwrap(),
        ])
        .unwrap();
        let score = parse_score(&output).unwrap();
        assert!(
            score
                .parts
                .iter()
                .flat_map(|part| &part.staves)
                .any(|staff| {
                    staff.tablature.is_some()
                        && staff
                            .measures
                            .iter()
                            .flat_map(|measure| &measure.voices)
                            .flatten()
                            .any(|note| {
                                note.tab_position.is_some() || !note.tab_positions.is_empty()
                            })
                })
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn tablature_cli_requires_a_valid_position_and_can_clear_one() {
        let directory =
            std::env::temp_dir().join(format!("acorde-cli-tab-clear-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let input = fixture("external_tab.musicxml");
        let output = directory.join("cleared.musicxml");
        let source = input.to_str().unwrap();
        let target = output.to_str().unwrap();
        assert!(
            invoke(&[
                "tab-position",
                source,
                target,
                "--part",
                "0",
                "--measure",
                "0",
                "--note",
                "0",
                "--string",
                "0",
                "--fret",
                "3"
            ])
            .unwrap_err()
            .contains("one-based")
        );
        assert!(
            invoke(&[
                "tab-position",
                source,
                target,
                "--part",
                "0",
                "--measure",
                "0",
                "--note",
                "0",
                "--string",
                "1"
            ])
            .unwrap_err()
            .contains("--fret")
        );
        assert!(!output.exists());
        invoke(&[
            "tab-position",
            source,
            target,
            "--part",
            "0",
            "--measure",
            "0",
            "--note",
            "0",
            "--clear",
        ])
        .unwrap();
        let score = parse_score(&output).unwrap();
        let note = &score.parts[0].staves[0].measures[0].voices[0][0];
        assert!(note.tab_position.is_none());
        assert!(note.tab_positions.is_empty());
        assert!(matches!(
            parse_fingering_policy("lowest"),
            Ok(FingeringSelectionPolicy::LowestNumber)
        ));
        assert!(matches!(
            parse_fingering_policy("highest"),
            Ok(FingeringSelectionPolicy::HighestNumber)
        ));
        assert!(parse_fingering_policy("unknown").is_err());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn cli_benchmark_checks_pinned_corpus_and_timing_metadata() {
        let directory = std::env::temp_dir().join(format!(
            "acorde-cli-coverage-{}-benchmark",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::copy(
            fixture("simple.musicxml"),
            directory.join("simple.musicxml"),
        )
        .unwrap();
        let manifest = BenchmarkManifest {
            schema_version: 1,
            corpus_id: "coverage-fixture".into(),
            corpus_version: "1".into(),
            license: "self-authored".into(),
            cases: vec![BenchmarkManifestCase {
                name: "simple".into(),
                input: PathBuf::from("simple.musicxml"),
                coverage: vec!["plain-notation".into()],
                provenance: "checked-in fixture".into(),
                expected: acorde_analysis::BenchmarkExpectation::default(),
            }],
        };
        let expected = benchmark_fingerprint(&manifest, &directory).unwrap();
        let path = directory.join("benchmark.json");
        std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        invoke(&[
            "benchmark",
            path.to_str().unwrap(),
            "--expected-fingerprint",
            &expected,
            "--timing-repetitions",
            "2",
            "--cpu-label",
            "CI CPU",
        ])
        .unwrap();
        assert!(
            invoke(&[
                "benchmark",
                path.to_str().unwrap(),
                "--expected-fingerprint",
                "fnv1a64-stale",
            ])
            .unwrap_err()
            .contains("fingerprint mismatch")
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn cli_omr_subcommands_share_a_reviewed_image_and_reference() {
        let directory =
            std::env::temp_dir().join(format!("acorde-cli-coverage-{}-omr", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let input = directory.join("score.png");
        let expected = directory.join("score.mscz");
        let report = directory.join("recognition.json");
        write_synthetic_omr_png(&input);
        invoke(&[
            "omr",
            input.to_str().unwrap(),
            expected.to_str().unwrap(),
            "--report",
            report.to_str().unwrap(),
        ])
        .unwrap();
        assert!(parse_score(&expected).is_ok());
        invoke(&[
            "omr-evaluate",
            input.to_str().unwrap(),
            expected.to_str().unwrap(),
        ])
        .unwrap();
        let provider = directory.join("provider.json");
        let recognized = acorde_omr::recognize_png(
            &std::fs::read(&input).unwrap(),
            &acorde_omr::RecognitionConfig::default(),
        )
        .unwrap();
        std::fs::write(&provider, serde_json::to_vec(&recognized).unwrap()).unwrap();
        let applied = directory.join("applied.mscz");
        invoke(&[
            "omr-apply-report",
            provider.to_str().unwrap(),
            applied.to_str().unwrap(),
        ])
        .unwrap();
        assert!(parse_score(&applied).is_ok());
        std::fs::remove_dir_all(directory).unwrap();
    }

    /// Conversion prints each import and export diagnostic, the fingering report runs under
    /// each policy, and a performer edition the source cannot voice names the code and bar.
    #[test]
    fn cli_reports_conversion_losses_fingerings_and_edition_refusals() {
        let dir = std::env::temp_dir().join(format!("acorde-cli-reports-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rich = fixture("fragment_rich.musicxml");
        let rich = rich.to_str().unwrap();
        let midi = dir.join("rich.mid");
        invoke(&["convert", rich, midi.to_str().unwrap()]).unwrap();
        assert!(!parse_score(&midi).unwrap().parts.is_empty());
        let import = parse_report(Path::new(rich)).unwrap();
        let export = acorde_io::serialize_midi_with_report(&import.score).unwrap();
        assert!(
            !export.diagnostics.is_empty(),
            "MIDI export reports what it drops, so convert prints it"
        );
        for policy in ["source-order", "lowest", "highest"] {
            invoke(&["fingering-report", rich, "--policy", policy]).unwrap();
        }
        // Alternative fingerings are reported with the one each policy selects; a single
        // fingering is its own only candidate, and notes without one are left out.
        let mut fingered = acorde_core::Score::new("fingerings", 120, 4, 4, 0, 1);
        let mut alternatives = acorde_core::Note::new(
            acorde_core::Pitch::from_midi(64, false),
            acorde_core::Duration::Quarter,
        );
        alternatives.fingerings = vec![3, 1, 4];
        let mut single = alternatives.clone();
        single.fingerings.clear();
        single.fingering = Some(2);
        let mut plain = single.clone();
        plain.fingering = None;
        fingered.parts[0].staves[0].measures[0].voices[0] = vec![plain, alternatives, single];
        for (policy, selected) in [
            (FingeringSelectionPolicy::SourceOrder, Some(3)),
            (FingeringSelectionPolicy::LowestNumber, Some(1)),
            (FingeringSelectionPolicy::HighestNumber, Some(4)),
        ] {
            let entries = fingering_report_entries(&fingered, policy);
            let summary: Vec<_> = entries
                .iter()
                .map(|e| (e.note, e.candidates.clone(), e.selected))
                .collect();
            assert_eq!(
                summary,
                [(1, vec![3, 1, 4], selected), (2, vec![2], Some(2))],
                "{policy:?}"
            );
        }
        assert!(
            invoke(&["fingering-report", rich, "--policy", "middle"])
                .unwrap_err()
                .contains("unknown fingering policy 'middle'")
        );

        let editions = fixture("arrangement/editions");
        let mut request: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(editions.join("duet.json")).unwrap())
                .unwrap();
        request["edition"]["partner_measures"] = serde_json::json!([9]);
        let request_path = dir.join("duet.json");
        std::fs::write(&request_path, request.to_string()).unwrap();
        let error = invoke(&[
            "performer-edition",
            editions.join("lantern-16.musicxml").to_str().unwrap(),
            request_path.to_str().unwrap(),
            dir.join("duet.musicxml").to_str().unwrap(),
        ])
        .unwrap_err();
        assert!(error.starts_with("tie-handoff at measure 10: "), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The `--fail-on-*` switches turn a report that found something into a command failure
    /// that says how much it found, and pass when there is nothing to report.
    #[test]
    fn cli_report_gates_fail_with_the_count_they_found() {
        let dir = std::env::temp_dir().join(format!("acorde-cli-gates-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let simple = fixture("simple.musicxml");
        let simple = simple.to_str().unwrap();
        let other = fixture("voice_leading_motion.musicxml");
        let other = other.to_str().unwrap();

        let error =
            invoke(&["tab-performance-report", simple, "--fail-on-diagnostics"]).unwrap_err();
        assert!(
            error.starts_with("tablature performance report found "),
            "{error}"
        );
        invoke(&["tab-performance-report", simple]).unwrap();

        let events = |name: &str, path: &str| {
            let score = parse_score(Path::new(path)).unwrap();
            let file = dir.join(name);
            std::fs::write(
                &file,
                serde_json::to_string(&acorde_core::to_playback_events(
                    &score,
                    &Default::default(),
                ))
                .unwrap(),
            )
            .unwrap();
            file
        };
        let expected = events("expected.json", simple);
        let actual = events("actual.json", other);
        let (expected, actual) = (expected.to_str().unwrap(), actual.to_str().unwrap());
        invoke(&["playback-compare", expected, expected, "--fail-on-mismatch"]).unwrap();
        let error =
            invoke(&["playback-compare", expected, actual, "--fail-on-mismatch"]).unwrap_err();
        assert!(error.ends_with("mismatch(es)"), "{error}");

        invoke(&[
            "compatibility-report",
            simple,
            simple,
            "--fail-on-differences",
        ])
        .unwrap();
        let error = invoke(&[
            "compatibility-report",
            simple,
            other,
            "--fail-on-differences",
        ])
        .unwrap_err();
        assert!(error.contains("semantic difference(s)"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

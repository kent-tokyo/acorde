use super::*;

#[derive(Parser)]
#[command(
    name = "score",
    about = "Music score format conversion and inspection tool"
)]
pub(super) struct Cli {
    #[command(subcommand)]
    pub(super) command: Commands,
}

#[derive(Subcommand)]
pub(super) enum Commands {
    /// Convert a score file between formats
    Convert {
        /// Input file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .gp, .gpx, .gp3, .gp4, .gp5, .krn, .pae, .mnx, .capx, .nwctxt, .md, .bww)
        input: PathBuf,
        /// Output file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .ly, .krn, .mnx)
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
        /// Input high-contrast PNG score image; with --draft, a PNG or JPEG page
        input: PathBuf,
        /// Output MuseScore .mscz file; not written when review diagnostics are present
        output: PathBuf,
        /// Read whole pages and always write the draft, listing the measures to check
        #[arg(long)]
        draft: bool,
        /// With --draft, a further page image in reading order; may be repeated
        #[arg(long, requires = "draft")]
        next_page: Vec<PathBuf>,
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
        /// Input file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .gp, .gpx, .gp3, .gp4, .gp5, .krn, .pae, .mnx, .capx, .nwctxt, .md, .bww)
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
        /// Input file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .gp, .gpx, .gp3, .gp4, .gp5, .krn, .pae, .mnx, .capx, .nwctxt, .md, .bww)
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
        /// Input file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .gp, .gpx, .gp3, .gp4, .gp5, .krn, .pae, .mnx, .capx, .nwctxt, .md, .bww)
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
        /// Input file (.musicxml, .mxl, .mid, .abc, .mscz, .mscx, .mei, .krn, .pae, .mnx, .capx, .nwctxt, .md, .bww)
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
        /// Input file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .gp, .gpx, .gp3, .gp4, .gp5, .krn, .pae, .mnx, .capx, .nwctxt, .md, .bww)
        input: PathBuf,
        /// Rank tied key candidates by a duration-weighted tonal profile
        #[arg(long, conflicts_with = "aarden_essen_keys")]
        rank_tied_keys: bool,
        /// List every major/minor key ranked by the Aarden-Essen tonal profile
        /// (the default lists the best three of that ranking)
        #[arg(long)]
        aarden_essen_keys: bool,
        /// List the keys whose scale covers the most sounding duration
        /// (the default before 3.5)
        #[arg(long, conflicts_with_all = ["rank_tied_keys", "aarden_essen_keys"])]
        coverage_keys: bool,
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
    /// Compare every staff's note segments across scores (music21 `search.segment`)
    SegmentSimilarity {
        /// Two or more score files
        #[arg(required = true, num_args = 2..)]
        inputs: Vec<PathBuf>,
        /// Encode step names and longer/shorter instead of MIDI numbers
        #[arg(long)]
        diatonic: bool,
        #[arg(long, default_value_t = 30)]
        length: usize,
        #[arg(long, default_value_t = 12)]
        overlap: usize,
        /// Skip segments shorter than this
        #[arg(long, default_value_t = 20)]
        minimum_length: usize,
        /// Print only pairs at least this similar (0 to 1)
        #[arg(long, default_value_t = 0.0)]
        threshold: f64,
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
    /// Estimate a local key for each physical measure
    AnalyzeLocalKeys {
        /// Input score file
        input: PathBuf,
        /// Number of measures on each side of the estimated measure; selects the window method, 4 if unset
        #[arg(long)]
        radius: Option<usize>,
        /// `regions` (default) is a key path with Bellman-Budge profiles; `path` is a key path with Aarden-Essen profiles; `window` scores each measure's window alone
        #[arg(long, value_enum)]
        method: Option<LocalKeyMethod>,
    },
    /// Read the harmony: chords with Roman numerals and local keys, from a learned model
    AnalyzeHarmony {
        /// Input score file
        input: PathBuf,
        /// Write the model inputs to this file instead (used to train the model)
        #[arg(long, hide = true)]
        features_out: Option<PathBuf>,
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
    /// Arrange a melody for standard-bass accordion with fingering, register and bellows
    /// marks, using a JSON request
    AccordionEdition {
        input: PathBuf,
        request: PathBuf,
        output: PathBuf,
    },
    /// Arrange any score as an accordion solo; the melody, accompaniment pattern and,
    /// for a small instrument, the key are chosen from the score
    AccordionSolo {
        input: PathBuf,
        output: PathBuf,
        /// easy, standard or full
        #[arg(long, default_value = "standard")]
        level: String,
        /// Bass button count of the instrument
        #[arg(long, default_value_t = 120)]
        bass: u16,
        /// Write finger numbers on both hands
        #[arg(long)]
        fingering: bool,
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
        /// Input file (.musicxml, .mxl, .mid, .midi, .abc, .mei, .mscz, .mscx, .gp, .gpx, .gp3, .gp4, .gp5, .krn, .pae, .mnx, .capx, .nwctxt, .md, .bww)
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
    /// Render a supported score to PCM16 WAV with a caller-supplied SF2 or SF3 SoundFont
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
        /// Synthesize without reverb, oversampling, limiting or instrument substitution (the
        /// output of earlier releases' --full-sf2)
        #[arg(long)]
        full_sf2: bool,
        /// Use the simple built-in sampler instead of the SF2 synthesizer
        #[arg(long, conflicts_with = "full_sf2")]
        basic: bool,
        /// Reverb level, 0 to 1
        #[arg(long, value_name = "LEVEL", conflicts_with_all = ["basic", "full_sf2"])]
        reverb: Option<f32>,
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
    /// Report how much notation and playback a conversion kept
    QualityReport {
        /// Source score file
        source: PathBuf,
        /// Converted or arranged file to compare with the source
        candidate: Option<PathBuf>,
        /// Round-trip the source through this format instead, such as mei or mid
        #[arg(long, conflicts_with = "candidate")]
        via: Option<String>,
        /// Exit with status 1 when a notation category is kept below this rate (0 to 1)
        #[arg(long)]
        min_notation: Option<f64>,
        /// Exit with status 1 when the playback match is below this rate (0 to 1)
        #[arg(long)]
        min_playback: Option<f64>,
    },
    /// Compare two scores with their bars aligned: changes, distances and similarity
    ScoreDiff {
        /// Earlier or original score file
        reference: PathBuf,
        /// Later or arranged score file
        current: PathBuf,
        /// Also write the current score as SVG with the changed notes boxed
        #[arg(long)]
        svg: Option<PathBuf>,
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
pub(super) const CLI_STACK_BYTES: usize = 8 * 1024 * 1024;

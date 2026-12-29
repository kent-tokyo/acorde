use super::*;

/// Reader state for part elements.
pub(super) struct PartState {
    /// Part metadata
    pub(super) parts_meta: Vec<PartMeta>,
    pub(super) in_part: bool,
    pub(super) cur_part_name: String,
    pub(super) cur_part_short_name: String,
    pub(super) cur_part_program: u8,
    /// The part's written-to-sounding interval (`Instrument/transposeChromatic`) and, per staff
    /// id, the interval its notes were converted by: MuseScore stores concert pitches.
    pub(super) cur_part_transpose: i8,
    pub(super) staff_transpose: HashMap<usize, i8>,
    pub(super) cur_part_channel: u8,
    pub(super) cur_part_staff_ids: Vec<Option<usize>>,
    pub(super) cur_part_staff_count: usize,
    pub(super) cur_part_default_clefs: Vec<Option<Clef>>,
    pub(super) cur_part_staff_group_specs: Vec<StaffGroupSpec>,
    pub(super) in_bar_line_span: bool,
    pub(super) in_instrument: bool,
    pub(super) in_channel: bool,
    pub(super) selected_channel_priority: u8,
    pub(super) candidate_channel_priority: u8,
    pub(super) candidate_channel_program: u8,
    pub(super) candidate_midi_channel: u8,
    pub(super) candidate_channel_name: String,
    pub(super) cur_named_channels: Vec<NamedInstrumentChannel>,
    pub(super) cur_drums: Vec<acorde_core::PercussionInstrument>,
    pub(super) cur_drum: Option<acorde_core::PercussionInstrument>,
    pub(super) instrument_clef_staff: usize,
    pub(super) instrument_clefs: Vec<(usize, Clef)>,
}

/// Reader state for spanner elements.
pub(super) struct SpannerState {
    /// A glissando starting (`<next>`) or ending (`<prev>`) at a note of the chord.
    pub(super) chord_glissando: (bool, bool),
    pub(super) spanner_is_glissando: bool,
    pub(super) chord_slur_start: bool,
    /// Spanner/Tie state (Note level)
    pub(super) in_spanner: bool,
    pub(super) spanner_is_tie: bool,
    pub(super) spanner_has_next: bool,
    pub(super) spanner_has_prev: bool,
    /// Feature L: Slur Spanner state (Chord level)
    pub(super) in_chord_slur_spanner: bool,
    pub(super) chord_slur_has_next: bool,
    pub(super) chord_slur_has_prev: bool,
    pub(super) chord_slur_end: bool,
    pub(super) chord_slur_in_next: bool,
    pub(super) chord_slur_location: SlurLocation,
    pub(super) chord_cross_slurs: Vec<SlurLocation>,
    pub(super) cross_voice_slurs: Vec<CrossVoiceSlur>,
    pub(super) text_lines: Vec<MscxTextLine>,
    pub(super) line_begin_text: String,
    pub(super) line_dashed: bool,
    pub(super) line_hooked: bool,
    /// Voice-level line spanners (HairPin, Pedal, and MuseScore 3.x Slur). A `<next>` marker
    /// starts the line at the following chord of that voice; a `<prev>` marker ends it at the
    /// voice's preceding chord or rest.
    pub(super) line_spanner: Option<MscxLineKind>,
    pub(super) in_line_body: bool,
    pub(super) in_line_segment: bool,
    pub(super) line_subtype: Option<String>,
    pub(super) line_hairpin_above: Option<bool>,
    pub(super) line_has_next: bool,
    pub(super) line_has_prev: bool,
    pub(super) pending_hairpin: [Option<(HairpinKind, Option<bool>)>; 4],
    pub(super) pending_pedal: [bool; 4],
    /// A MuseScore trill line: the "tr" sign and its wavy line.
    pub(super) pending_trill: [bool; 4],
    pub(super) pending_ottava: [Option<acorde_core::OttavaKind>; 4],
    pub(super) pending_slur: [bool; 4],
    /// Feature J: Volta Spanner state (Measure level)
    pub(super) in_volta_spanner: bool,
    pub(super) volta_text: String,
    pub(super) volta_has_next: bool,
    /// A volta Spanner with only a `<prev>` marks where the ending stops: the bar before it.
    pub(super) volta_has_prev: bool,
    pub(super) volta_in_prev: bool,
    pub(super) volta_prev_is_prior_measure: bool,
    pub(super) volta_has_body: bool,
    pub(super) volta_endings: String,
    pub(super) open_volta_numbers: Vec<u8>,
    pub(super) open_volta_number: Option<u8>,
    /// The open volta ends with a hook (MusicXML `stop`, not `discontinue`).
    pub(super) volta_hooked: bool,
}

/// Reader state for marks elements.
pub(super) struct MarksState {
    /// Score metadata
    pub(super) in_meta_tag: bool,
    pub(super) meta_tag_name: String,
    pub(super) in_rehearsal: bool,
    pub(super) in_marker: bool,
    pub(super) in_jump: bool,
    pub(super) in_breath: bool,
    pub(super) mark_text: String,
    pub(super) marker_label: String,
    pub(super) jump_fields: [String; 3],
    pub(super) breath_symbol: String,
    pub(super) score_texts: Vec<StyledText>,
    pub(super) in_harmony: bool,
    pub(super) harmony_name: String,
    pub(super) harmony_root: Option<i32>,
    pub(super) harmony_bass: Option<i32>,
    pub(super) harmony_placement: Option<String>,
    pub(super) harmony_function: Option<String>,
    pub(super) pending_chord_symbol: Option<ChordSymbol>,
    pub(super) in_text_element: bool,
    pub(super) in_vbox: bool,
    pub(super) mscx_text_is_score_level: bool,
    pub(super) mscx_text_style: TextStyle,
    /// The `<style>` of the text being read, as written.
    pub(super) mscx_text_style_name: String,
    /// The score's first frame, before its first measure, holds the titles.
    pub(super) in_title_frame: bool,
    pub(super) title_frame_seen: bool,
    pub(super) title_frame: TitleFrame,
    pub(super) hide_lone_instrument_name: bool,
    pub(super) mscx_text_value: String,
    pub(super) mscx_text_breaks: Vec<usize>,
    /// Character data already read inside an open `<text>` with formatting children.
    pub(super) rich_text: String,
    /// Where the formatting changes inside `rich_text`: MuseScore exports each stretch as
    /// its own words.
    pub(super) rich_breaks: Vec<usize>,
    /// Words of a tempo marking written before its note symbol.
    pub(super) tempo_words: String,
    /// Written by a MuseScore that named the two mordent symbols the other way round.
    pub(super) legacy_mordents: bool,
    pub(super) mscx_text_offset_x: Option<f64>,
    pub(super) mscx_text_offset_y: Option<f64>,
    pub(super) mscx_text_position: f64,
    pub(super) navigation_position: f64,
    pub(super) in_figured_bass: bool,
    pub(super) in_figured_bass_item: bool,
    pub(super) figured_bass_number: String,
    pub(super) figured_bass_prefix: Option<String>,
    pub(super) figured_bass_suffix: Option<String>,
    pub(super) figured_bass_extender: bool,
    /// Feature K: Dynamic state
    pub(super) in_dynamic_elem: bool,
    pub(super) pending_dynamic: Option<Dynamic>,
    pub(super) dynamic_offset: Option<(f64, f64)>,
    pub(super) pending_dynamic_offset: Option<(f64, f64)>,
    /// Feature K: Lyric state
    pub(super) in_lyrics_elem: bool,
    pub(super) lyrics_text: String,
    pub(super) lyrics_syllabic: String,
    /// MuseScore `<Lyrics><no>` is the zero-based verse; completed lyrics of the current chord.
    pub(super) lyrics_no: Option<u8>,
    pub(super) lyrics_extend: bool,
    pub(super) chord_lyrics: Vec<(Option<u8>, Lyric)>,
}

/// Reader state for signature elements.
pub(super) struct SignatureState {
    /// MuseScore tab staff metadata (3.x/4.x use StaffType/StringData).
    pub(super) in_staff_type: bool,
    pub(super) staff_type_is_tab: bool,
    pub(super) staff_type_lines: u8,
    pub(super) staff_tuning: Vec<i16>,
    pub(super) in_string_data: bool,
    /// KeySig parsing
    pub(super) in_keysig: bool,
    pub(super) keysig_accidental: i8,
    /// MuseScore 4 writes `<concertKey>` and, on a transposing staff, `<actualKey>`.
    pub(super) keysig_actual: Option<i8>,
    pub(super) keysig_mode: String,
    /// TimeSig parsing
    pub(super) in_timesig: bool,
    pub(super) timesig_n: u8,
    pub(super) timesig_d: u8,
    pub(super) timesig_hidden: bool,
    pub(super) timesig_subtype: u8,
    /// Clef parsing
    pub(super) in_clef_elem: bool,
    pub(super) clef_type_str: String,
    /// Tempo parsing
    pub(super) in_tempo_elem: bool,
}

/// Reader state for note elements.
pub(super) struct NoteState {
    pub(super) in_fingering: bool,
    pub(super) fingering_text: String,
    /// The fingering read is a string number, which MuseScore draws in a circle.
    pub(super) fingering_is_string: bool,
    pub(super) note_ghost: bool,
    pub(super) note_accidental_display: AccidentalDisplay,
    pub(super) note_tie_source: Option<acorde_core::TieSourceLocation>,
    pub(super) in_tie_prev: bool,
    pub(super) in_tie_prev_location: bool,
    pub(super) note_partial_incoming: bool,
    pub(super) in_partial_tie: bool,
    pub(super) note_tie_start: bool,
    pub(super) note_tie_end: bool,
    pub(super) note_depth: usize,
    pub(super) note_hidden: bool,
    /// Note state (inside Chord)
    pub(super) in_note_elem: bool,
    pub(super) note_midi: i32,
    pub(super) note_tpc: i32,
    pub(super) note_tpc2: Option<i32>,
    pub(super) note_head: NoteHead,
    pub(super) note_microtone_cents: i16,
    pub(super) in_accidental: bool,
    pub(super) note_tab_string: Option<u8>,
    pub(super) note_tab_fret: Option<u8>,
    pub(super) note_fingerings: Vec<u8>,
    pub(super) note_fingering_offsets: Vec<Option<(f64, f64)>>,
    pub(super) fingering_offset: Option<(f64, f64)>,
    pub(super) note_string_number: Option<u8>,
    pub(super) note_technique: Option<GuitarTechnique>,
}

/// Reader state for chord elements.
pub(super) struct ChordState {
    /// Chord / Rest state
    pub(super) in_chord: bool,
    pub(super) in_rest_elem: bool,
    pub(super) chord_duration: Option<Duration>,
    pub(super) chord_dots: u8,
    pub(super) chord_voice: usize,
    pub(super) chord_stem_up: Option<bool>,
    pub(super) chord_beam: BeamState,
    pub(super) chord_explicit_unbeamed: bool,
    pub(super) last_voice_index: usize,
    pub(super) beam_group_starts: [usize; 4],
    pub(super) chord_pitches: Vec<Pitch>,
    pub(super) chord_tab_positions: Vec<TabPosition>,
    pub(super) chord_tie_start: bool,
    pub(super) chord_tie_end: bool,
    /// MuseScore ties each note of a chord separately.
    pub(super) chord_tie_starts: Vec<bool>,
    pub(super) chord_accidentals: Vec<AccidentalDisplay>,
    pub(super) chord_ghosts: Vec<bool>,
    /// Each chord note's own fingering (MuseScore puts `<Fingering>` in the `<Note>`).
    pub(super) chord_pitch_fingerings: Vec<Option<u8>>,
    pub(super) chord_fingerings: Vec<u8>,
    pub(super) chord_fingering_offsets: Vec<Option<(f64, f64)>>,
    pub(super) chord_string_number: Option<u8>,
    pub(super) chord_tie_ends: Vec<bool>,
    pub(super) chord_partial_incoming: Vec<bool>,
    pub(super) chord_tie_sources: Vec<Option<acorde_core::TieSourceLocation>>,
    pub(super) chord_is_grace: bool,
    pub(super) chord_grace_slash: bool,
    pub(super) chord_arpeggiate: Option<bool>,
    /// A chord's `<staffMove>`: a signed staff count within its part.
    pub(super) chord_staff_move: i64,
    pub(super) rest_depth: usize,
    pub(super) rest_hidden: bool,
    pub(super) rest_offset_y: Option<f64>,
    pub(super) chord_notes_hidden: usize,
    pub(super) in_arpeggio: bool,
    pub(super) chord_tremolo: Option<u8>,
    pub(super) chord_tremolo_pair: bool,
    pub(super) in_tremolo: bool,
    pub(super) chord_articulations: Vec<Articulation>,
    pub(super) in_articulation: bool,
    /// `<ChordLine>`: a fall (1), doit (2), plop (3) or scoop (4) on the chord.
    pub(super) in_chord_line: bool,
    pub(super) chord_line_subtype: String,
    pub(super) articulation_subtype: String,
    pub(super) in_beam: bool,
    pub(super) beam_stem_up: Option<bool>,
    pub(super) in_tuplet: bool,
    pub(super) tuplet_actual_notes: Option<u8>,
    pub(super) tuplet_normal_notes: Option<u8>,
    pub(super) current_tuplet: Option<TupletInfo>,
    /// A `<Fermata>` written before the chord or rest it sits over.
    pub(super) pending_fermata: bool,
    pub(super) in_fermata: bool,
    pub(super) fermata_inverted: bool,
    pub(super) marcato_down: bool,
    pub(super) detached_legato: bool,
}

/// Reader state for measure elements.
pub(super) struct MeasureState {
    /// Parsing context flags (using depth markers for clear nesting)
    pub(super) current_staff_id: Option<usize>,
    pub(super) in_measure: bool,
    pub(super) cur_measure_num: u32,
    /// MuseScore `<Measure len="n/d">`: authored length of a pickup or irregular bar.
    pub(super) cur_measure_len: Option<acorde_core::MeasureLength>,
    /// The bar is the multi-measure rest MuseScore draws in place of the empty
    /// bars it also writes, so it is not one of the score's bars.
    pub(super) is_multi_measure_rest: bool,
    /// Per-measure state
    pub(super) cur_key: Option<KeySignature>,
    pub(super) cur_time: Option<TimeSignature>,
    pub(super) cur_time_symbol: Option<TimeSymbol>,
    /// Clefs read in this measure: (voice slot, beats into that voice, clef).
    pub(super) cur_clef_events: Vec<(usize, f64, Clef)>,
    /// A clef written after the last note of a bar (where MuseScore keeps a change that
    /// begins the next bar, so its courtesy clef precedes the barline), per staff id.
    pub(super) pending_next_clefs: HashMap<usize, Clef>,
    pub(super) cur_tempo: Option<u16>,
    pub(super) cur_tempo_hidden: bool,
    /// Wording of an opening tempo that prints no metronome equation.
    pub(super) cur_tempo_text: Option<String>,
    /// Where the open `<Tempo>` stands, and the note symbols and text it prints.
    pub(super) tempo_position: f64,
    pub(super) tempo_qpm: Option<f64>,
    pub(super) tempo_symbols: Vec<String>,
    pub(super) tempo_tail: String,
    pub(super) cur_metronome: Option<acorde_core::MetronomeMark>,
    pub(super) cur_tempo_changes: Vec<acorde_core::TempoChange>,
    /// A hidden first-bar tempo is the score's playback tempo, not a written change.
    pub(super) hidden_opening_tempos: HashMap<usize, u16>,
    pub(super) cur_voices: [Vec<Note>; 4],
    pub(super) cur_channel_switches: Vec<acorde_core::VoiceChannelSwitch>,
    /// Feature J: repeat barlines and volta
    pub(super) cur_barline_left: Barline,
    pub(super) cur_barline_right: Barline,
    pub(super) cur_barline_written: bool,
    /// Whether the last bar read for each staff wrote its own `<BarLine>`.
    pub(super) last_barline_written: HashMap<usize, bool>,
    pub(super) cur_volta: Option<VoltaBracket>,
    pub(super) cur_texts: Vec<StyledText>,
    pub(super) cur_timed_dynamics: Vec<acorde_core::TimedDynamicDirection>,
    /// Rehearsal marks, markers and jumps of the bar being read, and a breath mark's symbol.
    pub(super) cur_rehearsal: Option<String>,
    pub(super) cur_navigation: Option<String>,
    pub(super) jump_words: Option<&'static str>,
    pub(super) cur_figured_bass: Vec<FiguredBassFigure>,
    /// Feature M: MuseScore 4.x voice wrapper container
    pub(super) in_measure_voice_wrapper: bool,
    pub(super) measure_voice_index: usize,
    pub(super) voice_wrapper_depth: usize,
    pub(super) voice_location_depth: Option<usize>,
    pub(super) voice_has_backward_location: bool,
    pub(super) voice_backward_beats: f64,
    pub(super) voice_backward: WholeFraction,
    /// The voice's own length while its cursor is behind it.
    pub(super) backward_base: Option<WholeFraction>,
    /// The onset of a chord or rest read behind its voice's end, and the bar's
    /// such events, placed in free voices when the bar closes.
    pub(super) backward_event_onset: Option<WholeFraction>,
    pub(super) backward_events: Vec<(WholeFraction, Note)>,
    /// MuseScore measure repeats: 3.x `<RepeatMeasure>`, 4.x `<measureRepeatCount>` plus
    /// `<MeasureRepeat><subtype>n</subtype>`. MuseScore stores no notes for them.
    pub(super) cur_measure_repeat: Option<u8>,
    pub(super) in_measure_repeat_elem: bool,
    /// MuseScore `<LayoutBreak>` and `<BarLine>` measure presentation.
    pub(super) in_layout_break: bool,
    pub(super) cur_system_break: bool,
    pub(super) cur_page_break: bool,
    pub(super) cur_section_break: bool,
    pub(super) in_barline_elem: bool,
}

/// Everything the event handlers share while one document is read.
pub(crate) struct MscxReader {
    pub(super) element_count: usize,
    pub(super) base_score: Score,
    pub(super) metadata: ScoreMetadata,
    /// Staff data: 1-based staff ID → measures
    pub(super) staff_measures: HashMap<usize, Vec<Measure>>,
    /// Bars that end a system MuseScore has locked.
    pub(crate) system_lock_breaks: Vec<usize>,
    pub(super) staff_clefs: HashMap<usize, Clef>,
    /// Preserve score Staff order for Part declarations that omit an id.
    pub(super) score_staff_order: Vec<usize>,
    /// Staves whose first bar opens with a TAB clef, which the model has no clef for.
    pub(super) tab_clef_staves: Vec<usize>,
    pub(super) staff_tablature: HashMap<usize, TablatureConfig>,
    pub(super) staff_presentation_lines: HashMap<usize, u8>,
    /// `<Style><createMultiMeasureRests>`: empty bars draw as multi-measure rests.
    pub(super) create_multi_measure_rests: bool,
    /// Element depth, to tell a Rest's or Note's own `<visible>` from a child element's.
    pub(super) element_depth: usize,
    /// MSCX can contain one main Score followed by nested excerpt Scores. Their
    /// Part and Staff ids reuse the main score's ids and must not enter its model.
    pub(super) main_score_seen: bool,
    pub(super) ignored_score_depth: Option<usize>,
    /// Accumulated text for the current element
    pub(super) text: String,
    pub(super) part: PartState,
    pub(super) spanner: SpannerState,
    pub(super) marks: MarksState,
    pub(super) signature: SignatureState,
    pub(super) note: NoteState,
    pub(super) chord: ChordState,
    pub(super) measure: MeasureState,
}

impl MscxReader {
    pub(crate) fn new() -> Self {
        let element_count = 0usize;
        let base_score = Score::default();
        let metadata = base_score.metadata.clone();
        // Part metadata
        let parts_meta: Vec<PartMeta> = Vec::new();
        let in_part = false;
        let cur_part_name = String::new();
        let cur_part_short_name = String::new();
        let cur_part_program: u8 = 0;
        // The part's written-to-sounding interval (`Instrument/transposeChromatic`) and, per staff
        // id, the interval its notes were converted by: MuseScore stores concert pitches.
        let cur_part_transpose: i8 = 0;
        let staff_transpose: HashMap<usize, i8> = HashMap::new();
        let cur_part_channel: u8 = 0;
        let cur_part_staff_ids: Vec<Option<usize>> = Vec::new();
        let cur_part_staff_count = 0usize;
        let cur_part_default_clefs: Vec<Option<Clef>> = Vec::new();
        let cur_part_staff_group_specs: Vec<StaffGroupSpec> = Vec::new();
        let in_bar_line_span = false;
        let in_instrument = false;
        let in_channel = false;
        let selected_channel_priority: u8 = 0;
        let candidate_channel_priority: u8 = 0;
        let candidate_channel_program: u8 = 0;
        let candidate_midi_channel: u8 = 0;
        let candidate_channel_name = String::new();
        let cur_named_channels = Vec::new();
        let cur_drums: Vec<acorde_core::PercussionInstrument> = Vec::new();
        let cur_drum: Option<acorde_core::PercussionInstrument> = None;
        // Staff data: 1-based staff ID → measures
        let staff_measures: HashMap<usize, Vec<Measure>> = HashMap::new();
        let staff_clefs: HashMap<usize, Clef> = HashMap::new();
        // Preserve score Staff order for Part declarations that omit an id.
        let score_staff_order: Vec<usize> = Vec::new();
        let tab_clef_staves = Vec::new();
        let instrument_clef_staff = 1usize;
        let instrument_clefs: Vec<(usize, Clef)> = Vec::new();
        let staff_tablature: HashMap<usize, TablatureConfig> = HashMap::new();
        let staff_presentation_lines: HashMap<usize, u8> = HashMap::new();
        // Score metadata
        let in_meta_tag = false;
        let meta_tag_name = String::new();
        // Parsing context flags (using depth markers for clear nesting)
        let current_staff_id: Option<usize> = None;
        let in_measure = false;
        let cur_measure_num = 0u32;
        // MuseScore `<Measure len="n/d">`: authored length of a pickup or irregular bar.
        let cur_measure_len: Option<acorde_core::MeasureLength> = None;
        let is_multi_measure_rest = false;
        // Per-measure state
        let cur_key: Option<KeySignature> = None;
        let cur_time: Option<TimeSignature> = None;
        let cur_time_symbol: Option<TimeSymbol> = None;
        // Clefs read in this measure: (voice slot, beats into that voice, clef).
        let cur_clef_events: Vec<(usize, f64, Clef)> = Vec::new();
        // A clef written after the last note of a bar (where MuseScore keeps a change that
        // begins the next bar, so its courtesy clef precedes the barline), per staff id.
        let pending_next_clefs: HashMap<usize, Clef> = HashMap::new();
        let cur_tempo: Option<u16> = None;
        let cur_tempo_hidden = false;
        let cur_tempo_text = None;
        let tempo_position = 0.0;
        let tempo_qpm = None;
        let tempo_symbols = Vec::new();
        let tempo_tail = String::new();
        let cur_metronome = None;
        let cur_tempo_changes = Vec::new();
        // A hidden first-bar tempo is the score's playback tempo, not a written change.
        let hidden_opening_tempos: HashMap<usize, u16> = HashMap::new();
        let cur_voices: [Vec<Note>; 4] = [vec![], vec![], vec![], vec![]];
        let cur_channel_switches: Vec<acorde_core::VoiceChannelSwitch> = Vec::new();
        // Feature J: repeat barlines and volta
        let cur_barline_left = Barline::Normal;
        let cur_barline_right = Barline::Normal;
        let cur_barline_written = false;
        let last_barline_written = HashMap::new();
        let cur_volta: Option<VoltaBracket> = None;
        let cur_texts: Vec<StyledText> = Vec::new();
        let cur_timed_dynamics = Vec::new();
        // Rehearsal marks, markers and jumps of the bar being read, and a breath mark's symbol.
        let cur_rehearsal: Option<String> = None;
        let jump_words = None;
        let cur_navigation: Option<String> = None;
        let in_rehearsal = false;
        let in_marker = false;
        let in_jump = false;
        let in_breath = false;
        let mark_text = String::new();
        let marker_label = String::new();
        let jump_fields: [String; 3] = Default::default();
        let breath_symbol = String::new();
        let score_texts: Vec<StyledText> = Vec::new();
        let cur_figured_bass: Vec<FiguredBassFigure> = Vec::new();
        // Feature M: MuseScore 4.x voice wrapper container
        let in_measure_voice_wrapper = false;
        let measure_voice_index: usize = 0;
        let voice_wrapper_depth = 0usize;
        let voice_location_depth: Option<usize> = None;
        let voice_has_backward_location = false;
        let voice_backward_beats = 0.0f64;
        let voice_backward: WholeFraction = (0, 1);
        // The voice's own length while its cursor is behind it.
        let backward_base: Option<WholeFraction> = None;
        // The onset of a chord or rest read behind its voice's end, and the bar's
        // such events, placed in free voices when the bar closes.
        let backward_event_onset: Option<WholeFraction> = None;
        let backward_events: Vec<(WholeFraction, Note)> = Vec::new();
        // MuseScore tab staff metadata (3.x/4.x use StaffType/StringData).
        let in_staff_type = false;
        let staff_type_is_tab = false;
        let staff_type_lines: u8 = 5;
        let staff_tuning: Vec<i16> = Vec::new();
        let in_string_data = false;
        // KeySig parsing
        let in_keysig = false;
        let keysig_accidental: i8 = 0;
        // MuseScore 4 writes `<concertKey>` and, on a transposing staff, `<actualKey>`.
        let keysig_actual: Option<i8> = None;
        let keysig_mode = String::new();
        // TimeSig parsing
        let in_timesig = false;
        let timesig_n: u8 = 4;
        let timesig_d: u8 = 4;
        let timesig_hidden = false;
        let timesig_subtype = 0u8;
        // Clef parsing
        let in_clef_elem = false;
        let clef_type_str = String::new();
        // Tempo parsing
        let in_tempo_elem = false;
        // Chord / Rest state
        let in_chord = false;
        let in_rest_elem = false;
        let chord_duration: Option<Duration> = None;
        let chord_dots: u8 = 0;
        let chord_voice: usize = 0;
        let chord_stem_up: Option<bool> = None;
        let chord_beam = BeamState::None;
        let chord_explicit_unbeamed = false;
        let last_voice_index = 0usize;
        let beam_group_starts = [0usize; 4];
        let chord_pitches: Vec<Pitch> = Vec::new();
        let chord_tab_positions: Vec<TabPosition> = Vec::new();
        let chord_tie_start = false;
        // A glissando starting (`<next>`) or ending (`<prev>`) at a note of the chord.
        let chord_glissando = (false, false);
        let spanner_is_glissando = false;
        let chord_tie_end = false;
        // MuseScore ties each note of a chord separately.
        let chord_tie_starts: Vec<bool> = Vec::new();
        let chord_accidentals: Vec<AccidentalDisplay> = Vec::new();
        // `<Style><createMultiMeasureRests>`: empty bars draw as multi-measure rests.
        let create_multi_measure_rests = false;
        let chord_ghosts: Vec<bool> = Vec::new();
        // Each chord note's own fingering (MuseScore puts `<Fingering>` in the `<Note>`).
        let chord_pitch_fingerings: Vec<Option<u8>> = Vec::new();
        let chord_fingerings: Vec<u8> = Vec::new();
        let chord_fingering_offsets = Vec::new();
        let in_fingering = false;
        let fingering_text = String::new();
        let fingering_is_string = false;
        let note_string_number: Option<u8> = None;
        let chord_string_number: Option<u8> = None;
        let note_ghost = false;
        let note_accidental_display = AccidentalDisplay::Auto;
        let chord_tie_ends: Vec<bool> = Vec::new();
        let chord_partial_incoming: Vec<bool> = Vec::new();
        let chord_tie_sources: Vec<Option<acorde_core::TieSourceLocation>> = Vec::new();
        let note_tie_source: Option<acorde_core::TieSourceLocation> = None;
        let in_tie_prev = false;
        let in_tie_prev_location = false;
        let note_partial_incoming = false;
        let in_partial_tie = false;
        let note_tie_start = false;
        let note_tie_end = false;
        let chord_slur_start = false; // Feature L
        let chord_is_grace = false;
        let chord_grace_slash = false;
        let chord_arpeggiate: Option<bool> = None;
        // A chord's `<staffMove>`: a signed staff count within its part.
        let chord_staff_move: i64 = 0;
        // Element depth, to tell a Rest's or Note's own `<visible>` from a child element's.
        let element_depth = 0usize;
        // MSCX can contain one main Score followed by nested excerpt Scores. Their
        // Part and Staff ids reuse the main score's ids and must not enter its model.
        let main_score_seen = false;
        let ignored_score_depth = None;
        let rest_depth = 0usize;
        let note_depth = 0usize;
        let rest_hidden = false;
        let rest_offset_y = None;
        let note_hidden = false;
        let chord_notes_hidden = 0usize;
        let in_arpeggio = false;
        let chord_tremolo: Option<u8> = None;
        let chord_tremolo_pair = false;
        let in_tremolo = false;
        let chord_articulations: Vec<Articulation> = Vec::new();
        let in_articulation = false;
        // `<ChordLine>`: a fall (1), doit (2), plop (3) or scoop (4) on the chord.
        let in_chord_line = false;
        let chord_line_subtype = String::new();
        let articulation_subtype = String::new();
        let in_beam = false;
        let beam_stem_up: Option<bool> = None;
        let in_tuplet = false;
        let tuplet_actual_notes: Option<u8> = None;
        let tuplet_normal_notes: Option<u8> = None;
        let current_tuplet: Option<TupletInfo> = None;
        let in_harmony = false;
        let harmony_name = String::new();
        let harmony_root: Option<i32> = None;
        let harmony_bass: Option<i32> = None;
        let harmony_placement: Option<String> = None;
        let harmony_function: Option<String> = None;
        let pending_chord_symbol: Option<ChordSymbol> = None;
        let in_text_element = false;
        let in_vbox = false;
        let mscx_text_is_score_level = false;
        let mscx_text_style = TextStyle::Generic;
        let mscx_text_style_name = String::new();
        let in_title_frame = false;
        let title_frame_seen = false;
        let title_frame = TitleFrame::default();
        let hide_lone_instrument_name = true;
        let mscx_text_value = String::new();
        let mscx_text_breaks = Vec::new();
        let rich_text = String::new();
        let rich_breaks = Vec::new();
        let tempo_words = String::new();
        let legacy_mordents = false;
        let mscx_text_offset_x: Option<f64> = None;
        let mscx_text_offset_y: Option<f64> = None;
        let mscx_text_position = 0.0;
        let navigation_position = 0.0;
        let in_figured_bass = false;
        let in_figured_bass_item = false;
        let figured_bass_number = String::new();
        let figured_bass_prefix: Option<String> = None;
        let figured_bass_suffix: Option<String> = None;
        let figured_bass_extender = false;
        // Note state (inside Chord)
        let in_note_elem = false;
        let note_midi: i32 = 60;
        let note_tpc: i32 = 14;
        let note_tpc2: Option<i32> = None;
        let note_head = NoteHead::Normal;
        let note_microtone_cents: i16 = 0;
        let in_accidental = false;
        let note_tab_string: Option<u8> = None;
        let note_tab_fret: Option<u8> = None;
        let note_fingerings: Vec<u8> = Vec::new();
        let note_fingering_offsets = Vec::new();
        let fingering_offset = None;
        let note_technique: Option<GuitarTechnique> = None;
        // Spanner/Tie state (Note level)
        let in_spanner = false;
        let spanner_is_tie = false;
        let spanner_has_next = false;
        let spanner_has_prev = false;
        // Feature L: Slur Spanner state (Chord level)
        let in_chord_slur_spanner = false;
        let chord_slur_has_next = false;
        let chord_slur_has_prev = false;
        let chord_slur_end = false;
        let chord_slur_in_next = false;
        let chord_slur_location = SlurLocation::default();
        let chord_cross_slurs: Vec<SlurLocation> = Vec::new();
        let cross_voice_slurs: Vec<CrossVoiceSlur> = Vec::new();
        let text_lines = Vec::new();
        let line_begin_text = String::new();
        let line_dashed = false;
        let line_hooked = false;
        // Voice-level line spanners (HairPin, Pedal, and MuseScore 3.x Slur). A `<next>` marker
        // starts the line at the following chord of that voice; a `<prev>` marker ends it at the
        // voice's preceding chord or rest.
        let line_spanner: Option<MscxLineKind> = None;
        let in_line_body = false;
        let in_line_segment = false;
        let line_subtype: Option<String> = None;
        let line_hairpin_above: Option<bool> = None;
        let line_has_next = false;
        let line_has_prev = false;
        let pending_hairpin: [Option<(HairpinKind, Option<bool>)>; 4] = [None; 4];
        let pending_pedal: [bool; 4] = [false; 4];
        // A MuseScore trill line: the "tr" sign and its wavy line.
        let pending_trill: [bool; 4] = [false; 4];
        let pending_ottava: [Option<acorde_core::OttavaKind>; 4] = [None; 4];
        let pending_slur: [bool; 4] = [false; 4];
        // MuseScore measure repeats: 3.x `<RepeatMeasure>`, 4.x `<measureRepeatCount>` plus
        // `<MeasureRepeat><subtype>n</subtype>`. MuseScore stores no notes for them.
        let cur_measure_repeat: Option<u8> = None;
        let in_measure_repeat_elem = false;
        // MuseScore `<LayoutBreak>` and `<BarLine>` measure presentation.
        let in_layout_break = false;
        let cur_system_break = false;
        let cur_page_break = false;
        let cur_section_break = false;
        let in_barline_elem = false;
        // Feature J: Volta Spanner state (Measure level)
        let in_volta_spanner = false;
        let volta_text = String::new();
        let volta_has_next = false;
        // A volta Spanner with only a `<prev>` marks where the ending stops: the bar before it.
        let volta_has_prev = false;
        let volta_in_prev = false;
        let volta_prev_is_prior_measure = false;
        let volta_has_body = false;
        let volta_endings = String::new();
        let open_volta_numbers: Vec<u8> = Vec::new();
        let open_volta_number: Option<u8> = None;
        let volta_hooked = false;
        // A `<Fermata>` written before the chord or rest it sits over.
        let pending_fermata = false;
        let in_fermata = false;
        let fermata_inverted = false;
        let marcato_down = false;
        let detached_legato = false;
        // Feature K: Dynamic state
        let in_dynamic_elem = false;
        let pending_dynamic: Option<Dynamic> = None;
        let dynamic_offset = None;
        let pending_dynamic_offset = None;
        // Feature K: Lyric state
        let in_lyrics_elem = false;
        let lyrics_text = String::new();
        let lyrics_syllabic = String::new();
        // MuseScore `<Lyrics><no>` is the zero-based verse; completed lyrics of the current chord.
        let lyrics_no: Option<u8> = None;
        let lyrics_extend = false;
        let chord_lyrics: Vec<(Option<u8>, Lyric)> = Vec::new();
        // Accumulated text for the current element
        let text = String::new();
        Self {
            element_count,
            base_score,
            metadata,
            staff_measures,
            system_lock_breaks: Vec::new(),
            staff_clefs,
            score_staff_order,
            tab_clef_staves,
            staff_tablature,
            staff_presentation_lines,
            create_multi_measure_rests,
            element_depth,
            main_score_seen,
            ignored_score_depth,
            text,
            part: PartState {
                parts_meta,
                in_part,
                cur_part_name,
                cur_part_short_name,
                cur_part_program,
                cur_part_transpose,
                staff_transpose,
                cur_part_channel,
                cur_part_staff_ids,
                cur_part_staff_count,
                cur_part_default_clefs,
                cur_part_staff_group_specs,
                in_bar_line_span,
                in_instrument,
                in_channel,
                selected_channel_priority,
                candidate_channel_priority,
                candidate_channel_program,
                candidate_midi_channel,
                candidate_channel_name,
                cur_named_channels,
                cur_drums,
                cur_drum,
                instrument_clef_staff,
                instrument_clefs,
            },
            spanner: SpannerState {
                chord_glissando,
                spanner_is_glissando,
                chord_slur_start,
                in_spanner,
                spanner_is_tie,
                spanner_has_next,
                spanner_has_prev,
                in_chord_slur_spanner,
                chord_slur_has_next,
                chord_slur_has_prev,
                chord_slur_end,
                chord_slur_in_next,
                chord_slur_location,
                chord_cross_slurs,
                cross_voice_slurs,
                text_lines,
                line_begin_text,
                line_dashed,
                line_hooked,
                line_spanner,
                in_line_body,
                in_line_segment,
                line_subtype,
                line_hairpin_above,
                line_has_next,
                line_has_prev,
                pending_hairpin,
                pending_pedal,
                pending_trill,
                pending_ottava,
                pending_slur,
                in_volta_spanner,
                volta_text,
                volta_has_next,
                volta_has_prev,
                volta_in_prev,
                volta_prev_is_prior_measure,
                volta_has_body,
                volta_endings,
                open_volta_numbers,
                open_volta_number,
                volta_hooked,
            },
            marks: MarksState {
                in_meta_tag,
                meta_tag_name,
                in_rehearsal,
                in_marker,
                in_jump,
                in_breath,
                mark_text,
                marker_label,
                jump_fields,
                breath_symbol,
                score_texts,
                in_harmony,
                harmony_name,
                harmony_root,
                harmony_bass,
                harmony_placement,
                harmony_function,
                pending_chord_symbol,
                in_text_element,
                in_vbox,
                mscx_text_is_score_level,
                mscx_text_style,
                mscx_text_style_name,
                in_title_frame,
                title_frame_seen,
                title_frame,
                hide_lone_instrument_name,
                mscx_text_value,
                mscx_text_breaks,
                rich_text,
                rich_breaks,
                tempo_words,
                legacy_mordents,
                mscx_text_offset_x,
                mscx_text_offset_y,
                mscx_text_position,
                navigation_position,
                in_figured_bass,
                in_figured_bass_item,
                figured_bass_number,
                figured_bass_prefix,
                figured_bass_suffix,
                figured_bass_extender,
                in_dynamic_elem,
                pending_dynamic,
                dynamic_offset,
                pending_dynamic_offset,
                in_lyrics_elem,
                lyrics_text,
                lyrics_syllabic,
                lyrics_no,
                lyrics_extend,
                chord_lyrics,
            },
            signature: SignatureState {
                in_staff_type,
                staff_type_is_tab,
                staff_type_lines,
                staff_tuning,
                in_string_data,
                in_keysig,
                keysig_accidental,
                keysig_actual,
                keysig_mode,
                in_timesig,
                timesig_n,
                timesig_d,
                timesig_hidden,
                timesig_subtype,
                in_clef_elem,
                clef_type_str,
                in_tempo_elem,
            },
            note: NoteState {
                in_fingering,
                fingering_text,
                fingering_is_string,
                note_ghost,
                note_accidental_display,
                note_tie_source,
                in_tie_prev,
                in_tie_prev_location,
                note_partial_incoming,
                in_partial_tie,
                note_tie_start,
                note_tie_end,
                note_depth,
                note_hidden,
                in_note_elem,
                note_midi,
                note_tpc,
                note_tpc2,
                note_head,
                note_microtone_cents,
                in_accidental,
                note_tab_string,
                note_tab_fret,
                note_fingerings,
                note_fingering_offsets,
                fingering_offset,
                note_string_number,
                note_technique,
            },
            chord: ChordState {
                in_chord,
                in_rest_elem,
                chord_duration,
                chord_dots,
                chord_voice,
                chord_stem_up,
                chord_beam,
                chord_explicit_unbeamed,
                last_voice_index,
                beam_group_starts,
                chord_pitches,
                chord_tab_positions,
                chord_tie_start,
                chord_tie_end,
                chord_tie_starts,
                chord_accidentals,
                chord_ghosts,
                chord_pitch_fingerings,
                chord_fingerings,
                chord_fingering_offsets,
                chord_string_number,
                chord_tie_ends,
                chord_partial_incoming,
                chord_tie_sources,
                chord_is_grace,
                chord_grace_slash,
                chord_arpeggiate,
                chord_staff_move,
                rest_depth,
                rest_hidden,
                rest_offset_y,
                chord_notes_hidden,
                in_arpeggio,
                chord_tremolo,
                chord_tremolo_pair,
                in_tremolo,
                chord_articulations,
                in_articulation,
                in_chord_line,
                chord_line_subtype,
                articulation_subtype,
                in_beam,
                beam_stem_up,
                in_tuplet,
                tuplet_actual_notes,
                tuplet_normal_notes,
                current_tuplet,
                pending_fermata,
                in_fermata,
                fermata_inverted,
                marcato_down,
                detached_legato,
            },
            measure: MeasureState {
                current_staff_id,
                in_measure,
                cur_measure_num,
                cur_measure_len,
                is_multi_measure_rest,
                cur_key,
                cur_time,
                cur_time_symbol,
                cur_clef_events,
                pending_next_clefs,
                cur_tempo,
                cur_tempo_hidden,
                cur_tempo_text,
                tempo_position,
                tempo_qpm,
                tempo_symbols,
                tempo_tail,
                cur_metronome,
                cur_tempo_changes,
                hidden_opening_tempos,
                cur_voices,
                cur_channel_switches,
                cur_barline_left,
                cur_barline_right,
                cur_barline_written,
                last_barline_written,
                cur_volta,
                cur_texts,
                cur_timed_dynamics,
                cur_rehearsal,
                cur_navigation,
                jump_words,
                cur_figured_bass,
                in_measure_voice_wrapper,
                measure_voice_index,
                voice_wrapper_depth,
                voice_location_depth,
                voice_has_backward_location,
                voice_backward_beats,
                voice_backward,
                backward_base,
                backward_event_onset,
                backward_events,
                cur_measure_repeat,
                in_measure_repeat_elem,
                in_layout_break,
                cur_system_break,
                cur_page_break,
                cur_section_break,
                in_barline_elem,
            },
        }
    }
}

/// Texts of the title frame, by the role their style gives them.
#[derive(Default)]
pub(super) struct TitleFrame {
    pub(super) title: Vec<String>,
    pub(super) subtitle: Vec<String>,
    pub(super) composer: Vec<String>,
    pub(super) lyricist: Vec<String>,
}

impl TitleFrame {
    /// The slot for a frame text style, or `None` for a style without a metadata field.
    pub(super) fn slot(&mut self, style: &str) -> Option<&mut Vec<String>> {
        match style.to_ascii_lowercase().as_str() {
            "title" => Some(&mut self.title),
            "subtitle" => Some(&mut self.subtitle),
            "composer" => Some(&mut self.composer),
            "poet" | "lyricist" => Some(&mut self.lyricist),
            _ => None,
        }
    }
}

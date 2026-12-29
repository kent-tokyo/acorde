use super::*;
use acorde_core::{BeamState, DynamicDirectionComponent, TupletDisplay, WrittenHarmony};
use std::collections::HashSet;

/// Signatures, clefs, transposition and staff details in force or being read.
pub(super) struct AttrsState {
    pub(super) current_time: TimeSignature,
    pub(super) current_time_symbol: Option<TimeSymbol>,
    pub(super) current_time_display: Option<acorde_core::TimeDisplay>,
    pub(super) pending_time_text: Vec<(String, String)>,
    pub(super) pending_beats_text: String,
    pub(super) pending_senza_misura: bool,
    pub(super) pending_time_symbol: Option<String>,
    pub(super) current_time_hidden: bool,
    pub(super) current_key: KeySignature,
    pub(super) current_key_steps: Vec<acorde_core::KeyStep>,
    /// The open bar's unnumbered keys, with their positions in beats.
    pub(super) bar_keys: Vec<acorde_core::MidMeasureKey>,
    pub(super) pending_key_step: Option<String>,
    /// `<key number="n">` of a lower staff: the key to restore and the staff to give it to.
    pub(super) staff_key: Option<(usize, KeySignature, bool)>,
    pub(super) staff_keys: Vec<(usize, usize, KeySignature)>,
    pub(super) current_clef: Clef,
    pub(super) current_clef_display: Option<acorde_core::ClefDisplay>,
    pub(super) current_clef_staff_number: usize,
    /// The <clef> being read (sign, line), and clef changes for staves after the first:
    /// (part, staff index, measure index, at the start of the measure, clef).
    pub(super) in_clef: bool,
    pub(super) clef_sign: String,
    pub(super) clef_line: Option<u8>,
    pub(super) clef_octave_change: i8,
    /// Clef changes as (part, staff, bar, beats into the bar, clef); 0 beats = at its start.
    pub(super) staff_clef_events: Vec<(
        usize,
        usize,
        usize,
        f64,
        Clef,
        Option<acorde_core::ClefDisplay>,
    )>,
    /// Set when the current `<attributes>` changes the first staff's clef at its bar's start;
    /// other attributes (a key or time change, a mid-bar clef) leave the bar's clef alone.
    pub(super) first_staff_bar_clef_read: bool,
    /// Whether the open `<attributes>` writes a `<key>` or a `<time>` of its own.
    pub(super) key_written: bool,
    pub(super) time_written: bool,
    /// What the current part's first bar has written, the clefs by staff index.
    pub(super) first_bar_key: bool,
    pub(super) first_bar_time: bool,
    pub(super) first_bar_clefs: Vec<usize>,
    /// Beats/beat-type pairs of the open `<time>`; more than one is a multiple signature.
    pub(super) pending_time_parts: Vec<(u32, u32)>,
    pub(super) pending_time_beats: Option<(u32, bool)>,
    pub(super) pending_time_composite: bool,
    pub(super) in_measure_style: bool,
    /// `<measure-repeat type="start">n</measure-repeat>` repeats the previous n measures until a
    /// `type="stop"` marker; the start element's text is read at its end tag.
    pub(super) measure_repeat_active: Option<u8>,
    pub(super) measure_repeat_start_pending: bool,
    pub(super) in_staff_details: bool,
    pub(super) staff_details_number: usize,
    pub(super) staff_lines: Option<u8>,
    pub(super) in_staff_tuning: bool,
    pub(super) staff_tuning_line: Option<u8>,
    pub(super) staff_tuning_step: Step,
    pub(super) staff_tuning_alter: i8,
    pub(super) staff_tuning_octave: i8,
    pub(super) staff_tunings: Vec<(u8, i16)>,
    pub(super) staff_capo: Option<u8>,
    pub(super) in_multiple_rest: bool,
    pub(super) in_transpose: bool,
    pub(super) transpose_chromatic: i32,
    pub(super) transpose_octaves: i32,
    pub(super) transpose_staff: Option<usize>,
}

impl Default for AttrsState {
    fn default() -> Self {
        Self {
            current_time: TimeSignature::default(),
            current_time_symbol: None,
            current_time_display: None,
            pending_time_text: Vec::new(),
            pending_beats_text: String::new(),
            pending_senza_misura: false,
            pending_time_symbol: None,
            current_time_hidden: false,
            current_key: KeySignature::default(),
            current_key_steps: Vec::new(),
            bar_keys: Vec::new(),
            pending_key_step: None,
            staff_key: None,
            staff_keys: Vec::new(),
            current_clef: Clef::Treble,
            current_clef_display: None,
            current_clef_staff_number: 1usize,
            in_clef: false,
            clef_sign: String::new(),
            clef_line: None,
            clef_octave_change: 0,
            staff_clef_events: Vec::new(),
            first_staff_bar_clef_read: false,
            key_written: false,
            time_written: false,
            first_bar_key: false,
            first_bar_time: false,
            first_bar_clefs: Vec::new(),
            pending_time_parts: Vec::new(),
            pending_time_beats: None,
            pending_time_composite: false,
            in_measure_style: false,
            measure_repeat_active: None,
            measure_repeat_start_pending: false,
            in_staff_details: false,
            staff_details_number: 1usize,
            staff_lines: None,
            in_staff_tuning: false,
            staff_tuning_line: None,
            staff_tuning_step: Step::C,
            staff_tuning_alter: 0i8,
            staff_tuning_octave: 4i8,
            staff_tunings: Vec::new(),
            staff_capo: None,
            in_multiple_rest: false,
            in_transpose: false,
            transpose_chromatic: 0,
            transpose_octaves: 0,
            transpose_staff: None,
        }
    }
}

/// The note being read, with its notations.
pub(super) struct NoteState {
    pub(super) in_note: bool,
    pub(super) note_slur_start: bool,
    pub(super) note_slur_end: bool,
    pub(super) note_tie_start: bool,
    pub(super) note_tie_end: bool,
    pub(super) note_glissando_start: bool,
    pub(super) note_glissando_end: bool,
    pub(super) in_notations: bool,
    pub(super) notations_hidden: bool,
    pub(super) notations_articulation_start: usize,
    pub(super) in_artic_block: bool,
    pub(super) in_ornament_block: bool,
    pub(super) in_technical_block: bool,
    pub(super) pending_fingerings: Vec<u8>,
    pub(super) pending_string_number: Option<u8>,
    pub(super) pending_fret: Option<u8>,
    pub(super) pending_technique_text: Option<String>,
    pub(super) pending_articulations: Vec<Articulation>,
    pub(super) pending_hidden_articulations: Vec<usize>,
    pub(super) pending_tremolo: bool,
    pub(super) pending_tremolo_pair: Option<String>,
    pub(super) note_arpeggiate: Option<bool>,
    pub(super) note_arpeggio_number: Option<u16>,
    pub(super) note_arpeggio_undirected: bool,
    pub(super) pending_note_head: Option<NoteHead>,
    pub(super) in_pitch: bool,
    pub(super) note_step: Step,
    pub(super) note_octave: i8,
    pub(super) note_alter: i8,
    pub(super) note_microtone_cents: i16,
    pub(super) note_duration_ticks: Option<u32>,
    pub(super) note_type: String,
    pub(super) note_accidental_display: AccidentalDisplay,
    pub(super) note_parenthesized: bool,
    pub(super) note_dots: u8,
    pub(super) note_rest: bool,
    pub(super) note_is_measure_rest: bool,
    pub(super) note_rest_display: bool,
    pub(super) note_fermata_inverted: bool,
    pub(super) in_unpitched: bool,
    pub(super) note_is_unpitched: bool,
    pub(super) note_instrument_id: Option<String>,
    /// (part, kit instrument id, display position) of unpitched notes, first one per id wins.
    pub(super) kit_display_positions: Vec<(usize, String, i8)>,
    pub(super) note_offset_x: Option<f64>,
    pub(super) note_offset_y: Option<f64>,
    pub(super) note_relative_x: Option<f64>,
    pub(super) note_relative_y: Option<f64>,
    pub(super) note_chord: bool,
    pub(super) note_voice: u32,
    pub(super) note_staff: usize,
    pub(super) note_is_grace: bool,
    pub(super) note_grace_slash: bool,
    pub(super) note_is_cue: bool,
    pub(super) note_hidden: bool,
    /// `<notehead>none</notehead>` with `<stem>none</stem>`: a note that sounds (a sustained
    /// tone written as a tied tuplet, say) but is not drawn, which the model calls hidden.
    pub(super) note_head_none: bool,
    pub(super) note_stem_none: bool,
    pub(super) note_tuplet_actual: Option<u8>,
    pub(super) note_tuplet_normal: Option<u8>,
    pub(super) note_tuplet_boundary: Option<TupletBoundary>,
    /// Tuplet brackets open at the current note, and the stops the current note gives.
    pub(super) open_tuplets: u8,
    pub(super) note_tuplet_stops: u8,
    pub(super) note_tuplet_display: Option<TupletDisplay>,
    /// `<tuplet-actual><tuplet-number>` of a tuplet start: the number to print.
    pub(super) in_tuplet_actual: bool,
    pub(super) note_tuplet_number: Option<u8>,
    pub(super) in_time_modification: bool,
    pub(super) note_trill_line_start: bool,
    pub(super) note_trill_line_end: bool,
    pub(super) note_stem_up: Option<bool>,
    pub(super) note_beam: BeamState,
    pub(super) note_beam_level: u8,
    pub(super) note_secondary_beams: Vec<BeamState>,
    pub(super) pending_guitar_technique: Option<GuitarTechnique>,
    pub(super) note_slide_stop: bool,
    pub(super) note_technique_stop: bool,
    pub(super) note_head_name: Option<String>,
    pub(super) note_extra_notations: Vec<String>,
    pub(super) note_non_arpeggiate: Option<String>,
    /// The open `<slide>` element is a `type="stop"`.
    pub(super) slide_is_stop: bool,
    pub(super) note_detached_legato: bool,
    pub(super) note_marcato_down: bool,
    pub(super) pending_guitar_bend_alter_cents: Option<i16>,
    pub(super) note_inline_dynamic: Option<Dynamic>,
    pub(super) note_inline_dynamic_above: Option<bool>,
}

impl Default for NoteState {
    fn default() -> Self {
        Self {
            in_note: false,
            note_slur_start: false,
            note_slur_end: false,
            note_tie_start: false,
            note_tie_end: false,
            note_glissando_start: false,
            note_glissando_end: false,
            in_notations: false,
            notations_hidden: false,
            notations_articulation_start: 0usize,
            in_artic_block: false,
            in_ornament_block: false,
            in_technical_block: false,
            pending_fingerings: Vec::new(),
            pending_string_number: None,
            pending_fret: None,
            pending_technique_text: None,
            pending_articulations: Vec::new(),
            pending_hidden_articulations: Vec::new(),
            pending_tremolo: false,
            pending_tremolo_pair: None,
            note_arpeggiate: None,
            note_arpeggio_number: None,
            note_arpeggio_undirected: false,
            pending_note_head: None,
            in_pitch: false,
            note_step: Step::C,
            note_octave: 4i8,
            note_alter: 0i8,
            note_microtone_cents: 0i16,
            note_duration_ticks: None,
            note_type: "quarter".to_string(),
            note_accidental_display: AccidentalDisplay::Auto,
            note_parenthesized: false,
            note_dots: 0,
            note_rest: false,
            note_is_measure_rest: false,
            note_rest_display: false,
            note_fermata_inverted: false,
            in_unpitched: false,
            note_is_unpitched: false,
            note_instrument_id: None,
            kit_display_positions: Vec::new(),
            note_offset_x: None,
            note_offset_y: None,
            note_relative_x: None,
            note_relative_y: None,
            note_chord: false,
            note_voice: 1u32,
            note_staff: 1usize,
            note_is_grace: false,
            note_grace_slash: false,
            note_is_cue: false,
            note_hidden: false,
            note_head_none: false,
            note_stem_none: false,
            note_tuplet_actual: None,
            note_tuplet_normal: None,
            note_tuplet_boundary: None,
            open_tuplets: 0u8,
            note_tuplet_stops: 0u8,
            note_tuplet_display: None,
            in_tuplet_actual: false,
            note_tuplet_number: None,
            in_time_modification: false,
            note_trill_line_start: false,
            note_trill_line_end: false,
            note_stem_up: None,
            note_beam: acorde_core::BeamState::None,
            note_beam_level: 1,
            note_secondary_beams: Vec::new(),
            pending_guitar_technique: None,
            note_slide_stop: false,
            note_technique_stop: false,
            note_head_name: None,
            note_extra_notations: Vec::new(),
            note_non_arpeggiate: None,
            slide_is_stop: false,
            note_detached_legato: false,
            note_marcato_down: false,
            pending_guitar_bend_alter_cents: None,
            note_inline_dynamic: None,
            note_inline_dynamic_above: None,
        }
    }
}

/// Slurs, hairpins, pedals, octave lines and other spans still open.
pub(super) struct SpansState {
    pub(super) note_spanner_events: Vec<ParsedSpannerEvent>,
    pub(super) pending_direction_spanner_events: Vec<ParsedSpannerEvent>,
    pub(super) open_spanners: HashMap<(NotationSpannerKind, u16), Vec<OpenSpanner>>,
    /// MusicXML can serialize an upper staff before an earlier event on a lower staff.
    /// Resolve note slurs after parsing, ordered by their musical position within each part.
    pub(super) slur_events: Vec<(NoteAddr, f64, ParsedSpannerEvent)>,
    pub(super) open_ottava_types: HashMap<u16, String>,
    /// A `<wedge>` in the current direction: Some(Some(kind)) starts a hairpin, Some(None)
    /// stops one. Settled at the direction's end, when its `<staff>` is known.
    pub(super) pending_direction_wedge: Option<Option<HairpinKind>>,
    pub(super) pending_direction_wedge_number: u16,
    /// Hairpins waiting for the next note of their staff, keyed by (staff, wedge number).
    pub(super) staff_hairpin_starts: HashMap<(usize, u16), (HairpinKind, Option<bool>)>,
    /// Started hairpins by (staff, wedge number): the voice they began in and their record.
    pub(super) open_hairpin_voices: HashMap<(usize, u16), (usize, usize)>,
    /// Started hairpins whose stop is placed by time once the whole part is known.
    pub(super) hairpin_records: Vec<HairpinRecord>,
    /// Pedal number -> `resume`/`change` of its open start.
    pub(super) pedal_start_types: HashMap<u16, &'static str>,
    /// Stops read before their start (written later in the file, but later in time).
    pub(super) early_hairpin_stops: Vec<(usize, u16, (usize, f64))>,
    /// Where each waiting start was written: (measure index, quarter-note offset).
    pub(super) staff_hairpin_start_positions: HashMap<(usize, u16), (usize, f64)>,
    /// For a waiting start, the first later note on another staff of the part. When a
    /// stop arrives before any note of the start's own staff (a wedge written for the
    /// lower staff of a piano voice that stays on the upper staff), the start falls back
    /// to this note instead of attaching after its own stop and being lost.
    pub(super) staff_hairpin_fallbacks: HashMap<(usize, u16), NoteAddr>,
    pub(super) pending_ottava_start: Option<OttavaKind>,
    /// Independent score-time directions: document order need not match playback order.
    pub(super) pending_timed_pedals: Vec<(bool, u16, bool)>,
    pub(super) timed_pedal_events: Vec<(usize, usize, usize, acorde_core::TimedPedalDirection)>,
}

impl Default for SpansState {
    fn default() -> Self {
        Self {
            note_spanner_events: Vec::new(),
            pending_direction_spanner_events: Vec::new(),
            open_spanners: HashMap::new(),
            slur_events: Vec::new(),
            open_ottava_types: HashMap::new(),
            pending_direction_wedge: None,
            pending_direction_wedge_number: 1u16,
            staff_hairpin_starts: HashMap::new(),
            open_hairpin_voices: HashMap::new(),
            hairpin_records: Vec::new(),
            pedal_start_types: HashMap::new(),
            early_hairpin_stops: Vec::new(),
            staff_hairpin_start_positions: HashMap::new(),
            staff_hairpin_fallbacks: HashMap::new(),
            pending_ottava_start: None,
            pending_timed_pedals: Vec::new(),
            timed_pedal_events: Vec::new(),
        }
    }
}

/// Chord symbols and figured bass.
pub(super) struct HarmonyState {
    pub(super) in_harmony: bool,
    pub(super) in_harmony_root: bool,
    pub(super) in_harmony_bass: bool,
    pub(super) harmony_root_step: String,
    pub(super) harmony_root_alter: i8,
    pub(super) harmony_kind: String,
    pub(super) harmony_written: WrittenHarmony,
    pub(super) in_harmony_numeral: bool,
    pub(super) in_numeral_key: bool,
    pub(super) harmony_kind_text: Option<String>,
    pub(super) harmony_function: Option<String>,
    pub(super) harmony_bass_step: String,
    pub(super) harmony_bass_alter: i8,
    pub(super) harmony_placement: Option<String>,
    pub(super) in_harmony_degree: bool,
    pub(super) harmony_degrees: Vec<ChordDegree>,
    pub(super) harmony_degree_value: String,
    pub(super) harmony_degree_alter: String,
    pub(super) harmony_degree_type: String,
    pub(super) pending_chord: Option<ChordSymbol>,
    pub(super) pending_extra_chords: Vec<ChordSymbol>,
    pub(super) in_figured_bass: bool,
    pub(super) figured_bass_text: String,
    pub(super) in_figured_figure: bool,
    pub(super) figured_figure_number: String,
    pub(super) figured_figure_alter: String,
    pub(super) figured_figure_prefix: String,
    pub(super) figured_figure_suffix: String,
    pub(super) figured_figure_extender: bool,
    pub(super) figured_extend_type: Option<String>,
    pub(super) figured_extend_types: Vec<Option<String>>,
    pub(super) figured_bass_duration: Option<f64>,
    pub(super) figured_bass_offset_beats: f64,
    pub(super) figured_bass_figures: Vec<FiguredBassFigure>,
    /// Figure groups belong to the next regular note, whose staff is not known yet.
    pub(super) pending_figured_groups: Vec<FiguredBassGroup>,
    pub(super) pending_figured_texts: Vec<StyledText>,
}

impl Default for HarmonyState {
    fn default() -> Self {
        Self {
            in_harmony: false,
            in_harmony_root: false,
            in_harmony_bass: false,
            harmony_root_step: String::new(),
            harmony_root_alter: 0,
            harmony_kind: String::new(),
            harmony_written: acorde_core::WrittenHarmony::default(),
            in_harmony_numeral: false,
            in_numeral_key: false,
            harmony_kind_text: None,
            harmony_function: None,
            harmony_bass_step: String::new(),
            harmony_bass_alter: 0,
            harmony_placement: None,
            in_harmony_degree: false,
            harmony_degrees: Vec::new(),
            harmony_degree_value: String::new(),
            harmony_degree_alter: String::new(),
            harmony_degree_type: String::new(),
            pending_chord: None,
            pending_extra_chords: Vec::new(),
            in_figured_bass: false,
            figured_bass_text: String::new(),
            in_figured_figure: false,
            figured_figure_number: String::new(),
            figured_figure_alter: String::new(),
            figured_figure_prefix: String::new(),
            figured_figure_suffix: String::new(),
            figured_figure_extender: false,
            figured_extend_type: None,
            figured_extend_types: Vec::new(),
            figured_bass_duration: None,
            figured_bass_offset_beats: 0.0f64,
            figured_bass_figures: Vec::new(),
            pending_figured_groups: Vec::new(),
            pending_figured_texts: Vec::new(),
        }
    }
}

/// Lyrics of the current note.
#[derive(Default)]
pub(super) struct LyricState {
    pub(super) in_lyric: bool,
    /// `<extend>` (start, or untyped) under the current lyric: a melisma line follows it.
    pub(super) lyric_extend: bool,
    /// An `<elision>` read since the last `<text>`: its connector joins the next syllable on.
    pub(super) lyric_elision: Option<String>,
    pub(super) lyric_text: String,
    pub(super) lyric_syllabic: String,
    /// Source `<lyric number>` of the lyric being read, and the note's completed lyrics.
    pub(super) lyric_number: Option<u8>,
    pub(super) lyric_placement_above: Option<bool>,
    pub(super) note_lyrics: Vec<(Option<u8>, Lyric)>,
}

/// The current `<direction>` and what it leaves waiting for a note.
pub(super) struct DirectionState {
    pub(super) in_direction: bool,
    pub(super) in_direction_type: bool,
    /// Direction dynamics are resolved by written time after parsing all voices; inline
    /// notations belong to their note.
    pub(super) in_dynamics: bool,
    pub(super) pending_direction_dynamic: Option<Dynamic>,
    pub(super) pending_dynamic_components: Vec<DynamicDirectionComponent>,
    pub(super) pending_direction_staff: usize,
    pub(super) direction_dynamics: Vec<(usize, usize, usize, f64, PlacedDynamic)>,
    pub(super) pending_tempo_text: Option<String>,
    pub(super) pending_expression_text: Option<String>,
    pub(super) pending_rehearsal: Option<String>,
    pub(super) pending_rehearsal_parts: Vec<String>,
    pub(super) pending_navigation: Option<String>,
    /// The words that named the pending navigation ("D.S."), kept for a bar's second jump.
    pub(super) pending_navigation_words: Option<String>,
    pub(super) pending_section_break: bool,
    pub(super) pending_sound_tempo: Option<f64>,
    pub(super) in_metronome: bool,
    pub(super) metronome_beat_unit: Option<Duration>,
    /// The first beat unit and its dots, once a second one makes the mark an equation.
    pub(super) metronome_left: Option<(Duration, u8)>,
    pub(super) metronome_dots: u8,
    pub(super) metronome_per_minute: Option<String>,
    pub(super) metronome_words_before: String,
    pub(super) metronome_parentheses: bool,
    pub(super) pending_metronome: Option<MetronomeMark>,
    pub(super) pending_direction_placement: Option<String>,
    pub(super) pending_direction_offset_x: Option<f64>,
    pub(super) pending_direction_offset_y: Option<f64>,
    pub(super) pending_direction_relative_x: Option<f64>,
    pub(super) pending_direction_relative_y: Option<f64>,
    pub(super) pending_words_enclosure: Option<String>,
    /// The separate `<words>` of the open direction.
    pub(super) pending_word_runs: Vec<String>,
    /// The open direction's text came from `<other-dynamics>`.
    pub(super) pending_other_dynamics: bool,
    pub(super) words_unprinted: bool,
    pub(super) pending_rehearsal_enclosure: Option<String>,
    pub(super) pending_direction_position_beats: Option<f64>,
    pub(super) pending_harp_pedal_diagrams: Vec<HarpPedalDiagram>,
    pub(super) pending_harp_pedal_diagram: Option<HarpPedalDiagram>,
    pub(super) pending_accordion_registration: Option<AccordionRegistration>,
    pub(super) pending_accordion_registrations: Vec<AccordionRegistration>,
    pub(super) pending_bellows: Vec<BellowsDirection>,
    pub(super) in_harp_pedals: bool,
    pub(super) in_harp_pedal_tuning: bool,
    pub(super) harp_pedal_step: Step,
    pub(super) harp_pedal_alter: i8,
}

impl Default for DirectionState {
    fn default() -> Self {
        Self {
            in_direction: false,
            in_direction_type: false,
            in_dynamics: false,
            pending_direction_dynamic: None,
            pending_dynamic_components: Vec::new(),
            pending_direction_staff: 0usize,
            direction_dynamics: Vec::new(),
            pending_tempo_text: None,
            pending_expression_text: None,
            pending_rehearsal: None,
            pending_rehearsal_parts: Vec::new(),
            pending_navigation: None,
            pending_navigation_words: None,
            pending_section_break: false,
            pending_sound_tempo: None,
            in_metronome: false,
            metronome_beat_unit: None,
            metronome_left: None,
            metronome_dots: 0u8,
            metronome_per_minute: None,
            metronome_words_before: String::new(),
            metronome_parentheses: false,
            pending_metronome: None,
            pending_direction_placement: None,
            pending_direction_offset_x: None,
            pending_direction_offset_y: None,
            pending_direction_relative_x: None,
            pending_direction_relative_y: None,
            pending_words_enclosure: None,
            pending_word_runs: Vec::new(),
            pending_other_dynamics: false,
            words_unprinted: false,
            pending_rehearsal_enclosure: None,
            pending_direction_position_beats: None,
            pending_harp_pedal_diagrams: Vec::new(),
            pending_harp_pedal_diagram: None,
            pending_accordion_registration: None,
            pending_accordion_registrations: Vec::new(),
            pending_bellows: Vec::new(),
            in_harp_pedals: false,
            in_harp_pedal_tuning: false,
            harp_pedal_step: Step::C,
            harp_pedal_alter: 0i8,
        }
    }
}

/// `<part-list>`: names, instruments and part groups.
pub(super) struct PartListState {
    /// Acorde currently stores a part's connector globally; later changes are diagnosed.
    pub(super) part_symbols: Vec<Option<ParsedPartSymbol>>,
    pub(super) part_symbol_bounds: Option<(Option<usize>, Option<usize>)>,
    /// Collect <midi-instrument> data from <score-part> declarations.
    pub(super) part_midi: HashMap<String, (u8, u8, Option<u8>, Option<u8>)>,
    pub(super) part_names: HashMap<String, (String, String, bool, bool)>,
    pub(super) part_percussion: HashMap<String, Vec<PercussionInstrument>>,
    pub(super) in_score_part: bool,
    pub(super) score_part_id: String,
    pub(super) pending_part_name: String,
    pub(super) pending_part_abbreviation: String,
    pub(super) pending_part_name_hidden: bool,
    pub(super) pending_part_abbreviation_hidden: bool,
    pub(super) pending_midi_channel: u8,
    pub(super) pending_midi_program: u8,
    pub(super) pending_midi_volume: Option<u8>,
    pub(super) pending_midi_pan: Option<u8>,
    pub(super) in_midi_instrument: bool,
    pub(super) midi_instrument_id: String,
    pub(super) midi_program_by_id: HashMap<String, u8>,
    /// A `<sound><midi-instrument>` inside a measure changes the part's program there:
    /// (part, measure, quarter-note offset, program), resolved to ticks after parsing.
    pub(super) in_sound_midi_instrument: bool,
    pub(super) sound_program_changes: Vec<(usize, usize, f64, u8)>,
    /// Standard MusicXML puts <midi-unpitched> in <midi-instrument id="..."> matching a
    /// <score-instrument>; collected per id and applied when the <score-part> closes.
    pub(super) midi_unpitched_by_id: HashMap<String, u8>,
    pub(super) in_score_instrument: bool,
    pub(super) score_instrument_id: String,
    pub(super) score_instrument_name: Option<String>,
    pub(super) score_instrument_key: Option<u8>,
    /// <part-group> tracking: map group number → (start_part_index, symbol, barlines_connect)
    pub(super) open_groups: HashMap<String, (usize, PartGroupSymbol, bool)>,
    pub(super) in_part_group: bool,
    pub(super) part_group_number: String,
    pub(super) part_group_type: String,
    pub(super) part_group_symbol: PartGroupSymbol,
    pub(super) part_group_barlines: bool,
    pub(super) part_list_part_count: usize,
}

impl Default for PartListState {
    fn default() -> Self {
        Self {
            part_symbols: Vec::new(),
            part_symbol_bounds: None,
            part_midi: HashMap::new(),
            part_names: HashMap::new(),
            part_percussion: HashMap::new(),
            in_score_part: false,
            score_part_id: String::new(),
            pending_part_name: String::new(),
            pending_part_abbreviation: String::new(),
            pending_part_name_hidden: false,
            pending_part_abbreviation_hidden: false,
            pending_midi_channel: 0,
            pending_midi_program: 0,
            pending_midi_volume: None,
            pending_midi_pan: None,
            in_midi_instrument: false,
            midi_instrument_id: String::new(),
            midi_program_by_id: HashMap::new(),
            in_sound_midi_instrument: false,
            sound_program_changes: Vec::new(),
            midi_unpitched_by_id: HashMap::new(),
            in_score_instrument: false,
            score_instrument_id: String::new(),
            score_instrument_name: None,
            score_instrument_key: None,
            open_groups: std::collections::HashMap::new(),
            in_part_group: false,
            part_group_number: String::new(),
            part_group_type: String::new(),
            part_group_symbol: PartGroupSymbol::None,
            part_group_barlines: false,
            part_list_part_count: 0,
        }
    }
}

/// Work, identification and credit text.
pub(super) struct HeaderState {
    pub(super) in_work: bool,
    pub(super) in_credit: bool,
    pub(super) credit_page: u32,
    pub(super) credit_types: Vec<String>,
    pub(super) credit_text: String,
    pub(super) credit_formatting_lost: bool,
    pub(super) credit_word_count: usize,
    /// First-page credits without a <credit-type>, centered above the music: (font size, text).
    pub(super) credit_centered_top: bool,
    pub(super) credit_right: bool,
    pub(super) untyped_composer: String,
    pub(super) credit_font_size: f32,
    pub(super) credit_default_y: Option<f32>,
    pub(super) untyped_title_credits: Vec<UntypedCredit>,
    pub(super) in_identification: bool,
    pub(super) creator_type: String,
}

impl Default for HeaderState {
    fn default() -> Self {
        Self {
            in_work: false,
            in_credit: false,
            credit_page: 1u32,
            credit_types: Vec::new(),
            credit_text: String::new(),
            credit_formatting_lost: false,
            credit_word_count: 0usize,
            credit_centered_top: false,
            credit_right: false,
            untyped_composer: String::new(),
            credit_font_size: 0.0f32,
            credit_default_y: None,
            untyped_title_credits: Vec::new(),
            in_identification: false,
            creator_type: String::new(),
        }
    }
}

/// Position in time and the voice slots used in the current measure.
pub(super) struct CursorState {
    pub(super) measure_ordinal: usize,
    pub(super) current_measure_number: u32,
    pub(super) current_divisions: u32,
    /// Whether this part has stated `<divisions>`, or one was inferred from a typed note.
    pub(super) divisions_authored: bool,
    /// `<voice>` is a string in MusicXML; names that are not numbers get synthetic numbers.
    pub(super) named_voices: HashMap<(usize, String), u32>,
    /// The latest note of each (staff, voice), where a wedge stop lands.
    pub(super) last_voice_notes: HashMap<(usize, usize), NoteAddr>,
    pub(super) last_staff_voice: HashMap<usize, usize>,
    pub(super) in_barline: bool,
    pub(super) barline_location: String,
    pub(super) in_backup: bool,
    pub(super) in_forward: bool,
    pub(super) measure_cursor_ticks: u32,
    /// How far a clamped `<backup>` reached before the measure start; a later
    /// `<forward>` first moves back up through it, as the exporter intended.
    pub(super) backup_deficit_ticks: u32,
    /// Furthest cursor position reached in the current measure (notes and `<forward>`).
    pub(super) measure_content_ticks: u32,
    /// Voice slots of the first staff holding a full-measure rest, which needs no padding.
    pub(super) measure_rest_slots: Vec<usize>,
    pub(super) voice_cursor_ticks: HashMap<(usize, usize), u32>,
    /// Current-measure occupancy and part-wide slot preference are separate: source voice
    /// numbers may exceed four across a score while each measure still fits four editing slots.
    pub(super) source_voice_slots: HashMap<(usize, u32), usize>,
    pub(super) preferred_source_voice_slots: HashMap<(usize, u32), usize>,
    pub(super) last_note_start: Option<(usize, usize, u32)>,
    /// Owning staff of the previous note when it was a cross-staff placement, so chord members
    /// follow their chord head.
    pub(super) last_note_cross_home: Option<usize>,
    pub(super) last_note_address: Option<NoteAddr>,
    pub(super) previous_measure_last_note_address: Option<NoteAddr>,
}

impl Default for CursorState {
    fn default() -> Self {
        Self {
            measure_ordinal: 0usize,
            current_measure_number: 0u32,
            current_divisions: 480u32,
            divisions_authored: false,
            named_voices: HashMap::new(),
            last_voice_notes: HashMap::new(),
            last_staff_voice: HashMap::new(),
            in_barline: false,
            barline_location: String::new(),
            in_backup: false,
            in_forward: false,
            measure_cursor_ticks: 0u32,
            backup_deficit_ticks: 0u32,
            measure_content_ticks: 0u32,
            measure_rest_slots: Vec::new(),
            voice_cursor_ticks: HashMap::new(),
            source_voice_slots: HashMap::new(),
            preferred_source_voice_slots: HashMap::new(),
            last_note_start: None,
            last_note_cross_home: None,
            last_note_address: None,
            previous_measure_last_note_address: None,
        }
    }
}

/// Everything the event handlers share while one document is read.
pub(super) struct MusicXmlReader<'a> {
    pub(super) tolerated: &'a mut Vec<crate::Diagnostic>,
    pub(super) overfull_homes: HashSet<(usize, usize, u32)>,
    pub(super) score: Score,
    pub(super) element_count: usize,
    pub(super) depth: usize,
    pub(super) current_text: String,
    pub(super) part_index: Option<usize>,
    pub(super) attrs: AttrsState,
    pub(super) note: NoteState,
    pub(super) spans: SpansState,
    pub(super) harmony: HarmonyState,
    pub(super) lyric: LyricState,
    pub(super) direction: DirectionState,
    pub(super) part_list: PartListState,
    pub(super) header: HeaderState,
    pub(super) cursor: CursorState,
}

impl<'a> MusicXmlReader<'a> {
    pub(super) fn new(xml: &str, tolerated: &'a mut Vec<crate::Diagnostic>) -> Self {
        let mut score = Score::default();
        score.parts.clear();
        Self {
            tolerated,
            overfull_homes: overfull_staff_voice_homes(xml),
            score,
            element_count: 0usize,
            depth: 0usize,
            current_text: String::new(),
            part_index: None,
            attrs: Default::default(),
            note: Default::default(),
            spans: Default::default(),
            harmony: Default::default(),
            lyric: Default::default(),
            direction: Default::default(),
            part_list: Default::default(),
            header: Default::default(),
            cursor: Default::default(),
        }
    }
}

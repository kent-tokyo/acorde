use super::*;

/// Reader state for harm elements.
pub(crate) struct HarmState {
    pub(super) in_harm: bool,
    pub(super) harm_text: String,
    pub(super) harm_start_id: Option<String>,
    pub(super) harm_end_id: Option<String>,
    pub(super) harm_tstamp: Option<f64>,
    pub(super) harm_tstamp2: Option<String>,
    pub(super) harm_placement: Option<String>,
    pub(super) harm_extender: bool,
    pub(super) harm_degree: Option<String>,
    pub(super) harm_function: Option<String>,
    pub(super) harm_type: Option<String>,
    pub(super) harm_chord_ref: Option<String>,
    pub(super) in_figured_bass: bool,
    pub(super) figured_bass_text: String,
    pub(super) in_figured_bass_figure: bool,
    pub(super) figured_bass_figures: Vec<FiguredBassFigure>,
    pub(super) figured_bass_figure_text: String,
    pub(super) figured_bass_figure_extender: bool,
    pub(super) pending_harm_symbols: Vec<PendingHarmSymbol>,
    pub(crate) current_chord_definition: Option<ChordDefinition>,
}

/// Reader state for layout elements.
pub(super) struct LayoutState {
    pub(super) staff_grp_depth: usize,
    pub(super) open_staff_groups: Vec<(Vec<usize>, PartGroupSymbol, bool, bool)>,
    pub(super) staff_groups: Vec<StaffGroup>,
    pub(super) staff_group_explicit: Vec<bool>,
    pub(super) layout_stack: Vec<MeiLayoutGroup>,
    pub(super) layout_root: Option<MeiLayoutGroup>,
    pub(super) in_layout_label: bool,
    pub(super) layout_label_in_staff_def: bool,
    pub(super) layout_label_text: String,
    pub(super) open_staff_def: Option<usize>,
    pub(super) open_staff_def_lines: Option<u8>,
    pub(super) staff_def_tuning: Vec<(u8, i16)>,
    pub(super) in_score_def: bool,
}

/// Reader state for note elements.
pub(super) struct NoteState {
    pub(super) in_syllable: bool,
    pub(super) syllable_text: String,
    pub(super) pending_lyric: Option<acorde_core::Lyric>,
    pub(super) in_ornament: bool,
    pub(super) ornament_text: String,
    pub(super) pending_articulations: Vec<Articulation>,
    pub(super) current_tuplet: Option<TupletInfo>,
    pub(super) note_ids: HashMap<String, (usize, usize, usize, usize)>,
    pub(super) pitch_ids: HashMap<String, usize>,
    pub(super) open_chord: Option<BytesStart<'static>>,
    pub(super) chord_started: bool,
    pub(super) note_element_depth: usize,
    pub(super) current_verse: u8,
    pub(super) syllable_wordpos: Option<String>,
    /// `con="u"`: an underscore (melisma extender) connects this syllable onward.
    pub(super) syllable_extender: bool,
    pub(super) beam_starts: Vec<usize>,
}

/// Reader state for control elements.
pub(super) struct ControlState {
    pub(super) in_dynamic: bool,
    pub(super) dynamic_text: String,
    pub(super) pending_dynamic: Option<Dynamic>,
    pub(super) in_rehearsal: bool,
    pub(super) rehearsal_text: String,
    pub(super) in_direction: bool,
    /// `<tempo>` text (Allegro…) and the staff it names; a `<dynam>` that is not a dynamic
    /// (cresc., dolce) becomes expression text on its staff.
    pub(super) tempo_text_target: Option<usize>,
    pub(super) tempo_text_buffer: String,
    /// Where in its bar the open `<tempo>` stands, when not at the start.
    pub(super) tempo_text_position: Option<f64>,
    pub(super) dynam_text_target: Option<(Option<String>, usize)>,
    pub(super) direction_text: String,
    pub(super) pending_slurs: Vec<(String, String)>,
    pub(super) pending_ties: Vec<(String, String)>,
    pub(super) pending_ottavas: Vec<(String, String, OttavaKind)>,
    pub(super) pending_pedals: Vec<(String, String)>,
    pub(super) direction_style: Option<(TextStyle, Option<String>, usize)>,
    pub(super) direction_untyped: Option<(Option<String>, usize)>,
    pub(super) direction_position: Option<f64>,
    pub(super) timed_dynamic: Option<(usize, f64, Option<bool>)>,
    pub(super) dynam_anchor: Option<PendingMeiAnchor>,
    pub(super) pending_dynams: Vec<(PendingMeiAnchor, Dynamic)>,
    pub(super) pending_hairpins: Vec<(PendingMeiAnchor, HairpinKind, Option<bool>)>,
    pub(super) pending_marks: Vec<(PendingMeiAnchor, Articulation, bool)>,
    pub(super) pending_arpeggios: Vec<(PendingMeiAnchor, bool)>,
}

/// Everything the event handlers share while one document is read.
pub(crate) struct MeiReader {
    pub(crate) score: Score,
    pub(super) current_measure: Option<usize>,
    /// An open `<ending>`: its number, and the first bar read inside it.
    pub(super) open_ending: Option<u8>,
    /// An ending played on several passes (`@label="1., 2."`, `@n="1-2"`).
    pub(super) open_ending_passes: Vec<u8>,
    pub(super) open_ending_discontinue: bool,
    pub(super) ending_first_measure: Option<usize>,
    pub(super) ending_last_measure: Option<usize>,
    pub(super) current_staff: usize,
    pub(super) title: String,
    pub(super) in_title: bool,
    pub(super) note_count: usize,
    pub(super) element_count: usize,
    pub(super) default_time_signature: TimeSignature,
    pub(super) current_layer: usize,
    pub(super) in_layer: bool,
    pub(super) staff_ppq: HashMap<usize, u32>,
    pub(super) score_ppq: Option<u32>,
    pub(super) in_section: bool,
    pub(super) pending_time_change: Option<TimeSignature>,
    pub(super) pending_key_change: Option<KeySignature>,
    pub(super) pending_time_symbol: Option<acorde_core::TimeSymbol>,
    /// Keys a `<staffDef>` gives one staff (from its next measure on), and the bars where one
    /// staff's key differs from the others' (not copied from the first staff).
    pub(super) pending_staff_keys: HashMap<usize, KeySignature>,
    /// The line each percussion clef was drawn on, where it is not the middle one.
    pub(super) percussion_clef_lines: Vec<(usize, u8)>,
    pub(super) staff_key_measures: HashSet<usize>,
    /// The same for meters a `<staffDef>` gives one staff (a part in another meter).
    pub(super) pending_staff_times: HashMap<usize, TimeSignature>,
    pub(super) staff_time_measures: HashSet<usize>,
    pub(super) pending_clef_changes: Vec<(usize, Clef)>,
    pub(super) measure_changes: Vec<usize>,
    /// Bars marked `@metcon="false"`: their content, not the meter, gives their length.
    pub(super) irregular_measures: Vec<usize>,
    pub(crate) harm: HarmState,
    pub(super) layout: LayoutState,
    pub(super) note: NoteState,
    pub(super) control: ControlState,
}

impl MeiReader {
    pub(crate) fn new() -> Self {
        let mut score = Score::default();
        let mut part = Part::new("MEI", "MEI");
        let current_measure: Option<usize> = None;
        // An open `<ending>`: its number, and the first bar read inside it.
        let open_ending: Option<u8> = None;
        // An ending played on several passes (`@label="1., 2."`, `@n="1-2"`).
        let open_ending_passes: Vec<u8> = Vec::new();
        let open_ending_discontinue = false;
        let ending_first_measure: Option<usize> = None;
        let ending_last_measure: Option<usize> = None;
        let current_staff: usize = 0;
        let title = String::new();
        let in_title = false;
        let note_count = 0usize;
        let element_count = 0usize;
        let default_time_signature = TimeSignature::default();
        let current_layer = 0usize;
        let in_dynamic = false;
        let dynamic_text = String::new();
        let pending_dynamic: Option<Dynamic> = None;
        let in_syllable = false;
        let syllable_text = String::new();
        let pending_lyric: Option<acorde_core::Lyric> = None;
        let in_ornament = false;
        let ornament_text = String::new();
        let in_harm = false;
        let harm_text = String::new();
        let harm_start_id: Option<String> = None;
        let harm_end_id: Option<String> = None;
        let harm_tstamp: Option<f64> = None;
        let harm_tstamp2: Option<String> = None;
        let harm_placement: Option<String> = None;
        let harm_extender = false;
        let harm_degree: Option<String> = None;
        let harm_function: Option<String> = None;
        let harm_type: Option<String> = None;
        let harm_chord_ref: Option<String> = None;
        let in_figured_bass = false;
        let figured_bass_text = String::new();
        let in_figured_bass_figure = false;
        let figured_bass_figures: Vec<FiguredBassFigure> = Vec::new();
        let figured_bass_figure_text = String::new();
        let figured_bass_figure_extender = false;
        let in_rehearsal = false;
        let rehearsal_text = String::new();
        let in_direction = false;
        // `<tempo>` text (Allegro…) and the staff it names; a `<dynam>` that is not a dynamic
        // (cresc., dolce) becomes expression text on its staff.
        let tempo_text_target: Option<usize> = None;
        let tempo_text_buffer = String::new();
        let tempo_text_position = None;
        let dynam_text_target: Option<(Option<String>, usize)> = None;
        let direction_text = String::new();
        let pending_articulations: Vec<Articulation> = Vec::new();
        let current_tuplet: Option<TupletInfo> = None;
        let note_ids: HashMap<String, (usize, usize, usize, usize)> = HashMap::new();
        let pitch_ids: HashMap<String, usize> = HashMap::new();
        let pending_slurs: Vec<(String, String)> = Vec::new();
        let pending_ties: Vec<(String, String)> = Vec::new();
        let pending_ottavas: Vec<(String, String, OttavaKind)> = Vec::new();
        let pending_pedals: Vec<(String, String)> = Vec::new();
        let pending_harm_symbols: Vec<PendingHarmSymbol> = Vec::new();
        let staff_grp_depth = 0usize;
        let open_staff_groups: Vec<(Vec<usize>, PartGroupSymbol, bool, bool)> = Vec::new();
        let staff_groups: Vec<StaffGroup> = Vec::new();
        let staff_group_explicit: Vec<bool> = Vec::new();
        let layout_stack: Vec<MeiLayoutGroup> = Vec::new();
        let layout_root: Option<MeiLayoutGroup> = None;
        let in_layout_label = false;
        let layout_label_in_staff_def = false;
        let layout_label_text = String::new();
        let open_chord: Option<BytesStart<'static>> = None;
        let chord_started = false;
        let note_element_depth = 0usize;
        let current_verse: u8 = 1;
        let syllable_wordpos: Option<String> = None;
        // `con="u"`: an underscore (melisma extender) connects this syllable onward.
        let syllable_extender = false;
        let in_layer = false;
        let open_staff_def: Option<usize> = None;
        let open_staff_def_lines: Option<u8> = None;
        let staff_def_tuning: Vec<(u8, i16)> = Vec::new();
        let in_score_def = false;
        let staff_ppq: HashMap<usize, u32> = HashMap::new();
        let score_ppq: Option<u32> = None;
        let direction_style: Option<(TextStyle, Option<String>, usize)> = None;
        let direction_untyped: Option<(Option<String>, usize)> = None;
        let direction_position = None;
        let timed_dynamic = None;
        let in_section = false;
        let pending_time_change: Option<TimeSignature> = None;
        let pending_key_change: Option<KeySignature> = None;
        let pending_time_symbol = None;
        // Keys a `<staffDef>` gives one staff (from its next measure on), and the bars where one
        // staff's key differs from the others' (not copied from the first staff).
        let pending_staff_keys: HashMap<usize, KeySignature> = HashMap::new();
        let percussion_clef_lines = Vec::new();
        let staff_key_measures: HashSet<usize> = HashSet::new();
        // The same for meters a `<staffDef>` gives one staff (a part in another meter).
        let pending_staff_times: HashMap<usize, TimeSignature> = HashMap::new();
        let staff_time_measures: HashSet<usize> = HashSet::new();
        let pending_clef_changes: Vec<(usize, Clef)> = Vec::new();
        let measure_changes: Vec<usize> = Vec::new();
        let dynam_anchor: Option<PendingMeiAnchor> = None;
        let pending_dynams: Vec<(PendingMeiAnchor, Dynamic)> = Vec::new();
        let pending_hairpins: Vec<(PendingMeiAnchor, HairpinKind, Option<bool>)> = Vec::new();
        let pending_marks: Vec<(PendingMeiAnchor, Articulation, bool)> = Vec::new();
        let pending_arpeggios: Vec<(PendingMeiAnchor, bool)> = Vec::new();
        let beam_starts: Vec<usize> = Vec::new();
        let current_chord_definition: Option<ChordDefinition> = None;
        score.parts.clear();
        part.staves.push(Staff::new(acorde_core::Clef::Treble));
        score.parts.push(part);
        Self {
            score,
            current_measure,
            open_ending,
            open_ending_passes,
            open_ending_discontinue,
            ending_first_measure,
            ending_last_measure,
            current_staff,
            title,
            in_title,
            note_count,
            element_count,
            default_time_signature,
            current_layer,
            in_layer,
            staff_ppq,
            score_ppq,
            in_section,
            pending_time_change,
            pending_key_change,
            pending_time_symbol,
            pending_staff_keys,
            percussion_clef_lines,
            staff_key_measures,
            pending_staff_times,
            staff_time_measures,
            pending_clef_changes,
            measure_changes,
            irregular_measures: Vec::new(),
            harm: HarmState {
                in_harm,
                harm_text,
                harm_start_id,
                harm_end_id,
                harm_tstamp,
                harm_tstamp2,
                harm_placement,
                harm_extender,
                harm_degree,
                harm_function,
                harm_type,
                harm_chord_ref,
                in_figured_bass,
                figured_bass_text,
                in_figured_bass_figure,
                figured_bass_figures,
                figured_bass_figure_text,
                figured_bass_figure_extender,
                pending_harm_symbols,
                current_chord_definition,
            },
            layout: LayoutState {
                staff_grp_depth,
                open_staff_groups,
                staff_groups,
                staff_group_explicit,
                layout_stack,
                layout_root,
                in_layout_label,
                layout_label_in_staff_def,
                layout_label_text,
                open_staff_def,
                open_staff_def_lines,
                staff_def_tuning,
                in_score_def,
            },
            note: NoteState {
                in_syllable,
                syllable_text,
                pending_lyric,
                in_ornament,
                ornament_text,
                pending_articulations,
                current_tuplet,
                note_ids,
                pitch_ids,
                open_chord,
                chord_started,
                note_element_depth,
                current_verse,
                syllable_wordpos,
                syllable_extender,
                beam_starts,
            },
            control: ControlState {
                in_dynamic,
                dynamic_text,
                pending_dynamic,
                in_rehearsal,
                rehearsal_text,
                in_direction,
                tempo_text_target,
                tempo_text_buffer,
                tempo_text_position,
                dynam_text_target,
                direction_text,
                pending_slurs,
                pending_ties,
                pending_ottavas,
                pending_pedals,
                direction_style,
                direction_untyped,
                direction_position,
                timed_dynamic,
                dynam_anchor,
                pending_dynams,
                pending_hairpins,
                pending_marks,
                pending_arpeggios,
            },
        }
    }
}

use super::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Note {
    pub id: String,
    pub is_rest: bool,
    /// MusicXML unpitched note; `pitches` then stores display placement only.
    #[serde(default)]
    pub is_unpitched: bool,
    /// Optional source instrument identifier (for example MusicXML note-level `instrument@id`).
    #[serde(default)]
    pub instrument_id: Option<String>,
    /// Horizontal nudge in tenths from the note's computed (rhythmic) position, set by hosts.
    /// MusicXML import does not fill it from `default-x`, which is an absolute position in the
    /// source engraver's layout; MusicXML export writes it as part of `relative-x`.
    #[serde(default)]
    pub offset_x: Option<f64>,
    /// Vertical nudge in tenths from the note's staff position; see `offset_x`.
    #[serde(default)]
    pub offset_y: Option<f64>,
    /// MusicXML note-level horizontal adjustment in tenths.
    #[serde(default)]
    pub relative_x: Option<f64>,
    /// MusicXML note-level vertical adjustment in tenths.
    #[serde(default)]
    pub relative_y: Option<f64>,
    /// Single note: one pitch. Chord: multiple pitches (same duration).
    pub pitches: Vec<Pitch>,
    /// Staff position a rest is authored at (MusicXML `display-step`/`display-octave`); kept for
    /// interchange.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest_display: Option<Pitch>,
    #[serde(default)]
    pub tab_position: Option<super::super::notation::TabPosition>,
    /// One tablature position per pitch; the first entry mirrors `tab_position`.
    /// This is populated for chords so each pitch can occupy a distinct string.
    #[serde(default)]
    pub tab_positions: Vec<super::super::notation::TabPosition>,
    pub duration: Duration,
    pub dot_count: u8,
    pub tie_start: bool,
    pub tie_end: bool,
    /// Per-pitch tie starts, parallel to `pitches`, for a chord whose notes are not all tied.
    /// Empty (the usual case) means `tie_start` applies to every pitch. A vector whose length
    /// differs from `pitches` is ignored in favour of `tie_start`; see [`Note::pitch_tie_start`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitch_tie_starts: Vec<bool>,
    /// Per-pitch tie ends, parallel to `pitches`; empty means `tie_end` applies to every pitch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitch_tie_ends: Vec<bool>,
    /// MuseScore incoming partial ties, parallel to `pitches`. These indicate
    /// ties from a repeat or jump and are distinct from ordinary tie endpoints.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitch_incoming_partial_ties: Vec<bool>,
    /// Per-pitch explicit relative predecessor locations, if supplied by the source.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitch_tie_sources: Vec<Option<TieSourceLocation>>,
    /// Per-pitch accidental display, parallel to `pitches`. Empty (the usual case) leaves every
    /// accidental to the notation rules; pitches past the end are `Auto`, and a vector longer
    /// than `pitches` is ignored. See [`Note::accidental_display`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitch_accidentals: Vec<AccidentalDisplay>,
    /// Per-pitch parenthesized noteheads (ghost notes), parallel to `pitches`: MusicXML
    /// `<notehead parentheses="yes">`, MEI `@enclose="paren"`, MuseScore `<ghost>`, Guitar Pro
    /// ghost notes. Empty (the usual case) means none; pitches past the end are not
    /// parenthesized, and a vector longer than `pitches` is ignored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitch_parentheses: Vec<bool>,
    /// Left-hand fingering per chord member, parallel to `pitches` (MusicXML `<fingering>` on
    /// each `<chord/>` note, MuseScore `<Fingering>` in each `<Note>`, Guitar Pro fingering on
    /// each string). Empty unless a chord's fingerings belong to particular notes;
    /// `fingering`/`fingerings` still hold them all for display.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitch_fingerings: Vec<Option<u8>>,
    pub beam: BeamState,
    /// Authored beam levels 2 and up (MusicXML `<beam number="2">` onwards), the first entry
    /// being level 2; `BeamState::None` fills a level that carries no mark. Empty leaves the
    /// secondary beams to the note's duration. Editing the beam or duration clears it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secondary_beams: Vec<BeamState>,
    /// An authored instruction to leave this short note unbeamed. An absent beam mark is
    /// unspecified and may be grouped by an opt-in display policy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub explicit_unbeamed: bool,
    /// The fermata in `articulations` is authored inverted (below the note); kept for interchange.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fermata_inverted: bool,
    pub articulations: Vec<Articulation>,
    /// Indices of articulations retained for performance but not printed.
    /// Out-of-range indices have no effect; editing commands keep indices aligned.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_articulations: Vec<usize>,
    /// Two-note tremolo endpoint ("start" or "stop"); absent for a single-note tremolo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tremolo_pair: Option<String>,
    pub dynamic: Option<Dynamic>,
    /// Hand-set move of [`Self::dynamic`] from its default place, as (x, y) in staff spaces
    /// with y downward (MuseScore `<offset>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_offset: Option<(f64, f64)>,
    /// Hand-set moves of the fingerings, parallel to [`Self::fingerings`]; see
    /// [`Self::dynamic_offset`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fingering_offsets: Vec<Option<(f64, f64)>>,
    /// Authored dynamic side: true is above, false is below, None uses layout policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_above: Option<bool>,
    pub stem_up: Option<bool>,
    #[serde(default)]
    pub hairpin_start: Option<HairpinKind>,
    /// Authored hairpin side: true is above, false is below, None uses the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hairpin_above: Option<bool>,
    #[serde(default)]
    pub hairpin_end: bool,
    #[serde(default)]
    pub tuplet: Option<TupletInfo>,
    /// Start/stop of an authored tuplet group, independent of the rhythmic ratio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuplet_boundary: Option<TupletBoundary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuplet_display: Option<super::super::notation::TupletDisplay>,
    #[serde(default)]
    pub chord_symbol: Option<ChordSymbol>,
    #[serde(default)]
    pub is_grace: bool,
    /// Acciaccatura: true (slash through stem). Appoggiatura: false.
    #[serde(default)]
    pub grace_slash: bool,
    #[serde(default)]
    pub ottava_start: Option<OttavaKind>,
    #[serde(default)]
    pub ottava_end: bool,
    #[serde(default)]
    pub lyric: Option<Lyric>,
    /// Lyrics for verse 2 and later, in ascending verse order; verse 1 is [`lyric`](Self::lyric).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_lyrics: Vec<VerseLyric>,
    #[serde(default)]
    pub pedal_start: bool,
    #[serde(default)]
    pub pedal_end: bool,
    #[serde(default)]
    pub slur_start: bool,
    #[serde(default)]
    pub slur_end: bool,
    /// Arpeggiate direction: `Some(true)` = up, `Some(false)` = down, `None` = none.
    #[serde(default)]
    pub arpeggiate: Option<bool>,
    /// MusicXML group joining simultaneous arpeggiated chords across voices/staves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arpeggio_number: Option<u16>,
    /// The source marked the arpeggio without a direction, so none is written on export.
    /// [`arpeggiate`](Self::arpeggiate) is then `Some(true)`, the direction it is played in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub arpeggio_undirected: bool,
    /// Which chord members carry the arpeggio mark, parallel to `pitches`. Empty (the usual
    /// case) means every member; a vector longer than `pitches` is ignored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitch_arpeggios: Vec<bool>,
    /// Technique/style instruction attached to this note ("pizz.", "arco", "con sord.", etc.).
    #[serde(default)]
    pub technique_text: Option<String>,
    /// Semitones from the note to the auxiliary note of its trill or shake, when the source
    /// names it (a Guitar Pro trill fret). `None` leaves the auxiliary to the key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trill_interval_semitones: Option<i8>,
    #[serde(default)]
    pub glissando_start: bool,
    #[serde(default)]
    pub glissando_end: bool,
    #[serde(default)]
    pub cross_staff: Option<CrossStaff>,
    /// Left-hand fingering number (0 = open / thumb, 1–5 = fingers).
    #[serde(default)]
    pub fingering: Option<u8>,
    /// Alternate left-hand fingering candidates, in source order. The first
    /// entry mirrors `fingering` when present.
    #[serde(default)]
    pub fingerings: Vec<u8>,
    /// String number for plucked/bowed string instruments (1 = highest string).
    #[serde(default)]
    pub string_number: Option<u8>,
    #[serde(default)]
    pub note_head: NoteHead,
    /// Cue note (small-sized, does not count toward beat total).
    #[serde(default)]
    pub is_cue: bool,
    /// Not drawn (MusicXML `print-object="no"`, MEI `@visible="false"`, MuseScore
    /// `<visible>0</visible>`): the note or rest still takes its time and sounds, as a hidden
    /// rest in a second voice or a written-out trill does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Start of a multi-note trill line span.
    #[serde(default)]
    pub trill_line_start: bool,
    /// End of a multi-note trill line span.
    #[serde(default)]
    pub trill_line_end: bool,
    /// A slide ends at this note (MusicXML `<slide type="stop">`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub slide_stop: bool,
    /// The note ends a hammer-on or pull-off (`type="stop"`) rather than starting one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub technique_stop: bool,
    /// A notehead shape [`NoteHead`](crate::NoteHead) has no variant for, by its MusicXML
    /// name (`square`, `circle-x`, …); printed as a normal head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notehead_name: Option<String>,
    /// A bracket saying the chord is not arpeggiated: `top` or `bottom` of its span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub non_arpeggiate: Option<String>,
    /// Chord symbols after the first where several stand on this note, in source order;
    /// the first is [`Note::chord_symbol`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_chord_symbols: Vec<ChordSymbol>,
    /// The notehead of each chord pitch, by MusicXML name, where members differ. Aligned with
    /// [`Note::pitches`]; used only while it still agrees with [`Note::note_head`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitch_note_heads: Vec<String>,
    /// MusicXML marks acorde keeps for interchange but neither draws nor plays, written as
    /// `group/element`, such as `ornaments/schleifer`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_notations: Vec<String>,
    /// The staccato and tenuto in [`Note::articulations`] were written as one
    /// MusicXML `<detached-legato/>`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub detached_legato: bool,
    /// The marcato in [`Note::articulations`] points down (MusicXML `<strong-accent type="down">`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub marcato_down: bool,
    /// Guitar-specific playing technique (bend, slide, hammer-on, pull-off).
    #[serde(default)]
    pub guitar_technique: Option<GuitarTechnique>,
    /// MusicXML bend amount in cents when supplied by the source.
    #[serde(default)]
    pub guitar_bend_alter_cents: Option<i16>,
    /// Ordered bend curve points. Position is relative note time in per-mille (0..=1000).
    #[serde(default)]
    pub guitar_bend_curve: Vec<GuitarBendPoint>,
}

/// One point of an authored guitar bend curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuitarBendPoint {
    pub position_per_mille: u16,
    pub alter_cents: i16,
}

impl Note {
    /// Articulations whose source visibility permits engraving; playback retains all marks.
    pub fn visible_articulations(&self) -> impl Iterator<Item = &Articulation> {
        self.articulations
            .iter()
            .enumerate()
            .filter_map(|(index, mark)| {
                (!self.hidden_articulations.contains(&index)).then_some(mark)
            })
    }

    /// Select one authored fingering candidate without changing the score.
    pub fn select_fingering(
        &self,
        policy: super::super::notation::FingeringSelectionPolicy,
    ) -> Option<u8> {
        let candidates = if self.fingerings.is_empty() {
            self.fingering.into_iter().collect::<Vec<_>>()
        } else {
            self.fingerings.clone()
        };
        match policy {
            super::super::notation::FingeringSelectionPolicy::SourceOrder => {
                candidates.first().copied()
            }
            super::super::notation::FingeringSelectionPolicy::LowestNumber => {
                candidates.iter().copied().min()
            }
            super::super::notation::FingeringSelectionPolicy::HighestNumber => {
                candidates.iter().copied().max()
            }
        }
    }

    pub fn new(pitch: Pitch, duration: Duration) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            is_rest: false,
            is_unpitched: false,
            instrument_id: None,
            offset_x: None,
            offset_y: None,
            relative_x: None,
            relative_y: None,
            pitches: vec![pitch],
            rest_display: None,
            tab_position: None,
            tab_positions: Vec::new(),
            duration,
            dot_count: 0,
            tie_start: false,
            tie_end: false,
            pitch_tie_starts: Vec::new(),
            pitch_tie_ends: Vec::new(),
            pitch_incoming_partial_ties: Vec::new(),
            pitch_tie_sources: Vec::new(),
            pitch_accidentals: Vec::new(),
            pitch_parentheses: Vec::new(),
            pitch_fingerings: Vec::new(),
            beam: BeamState::None,
            secondary_beams: Vec::new(),
            explicit_unbeamed: false,
            articulations: Vec::new(),
            fermata_inverted: false,
            hidden_articulations: Vec::new(),
            tremolo_pair: None,
            dynamic: None,
            dynamic_offset: None,
            fingering_offsets: Vec::new(),
            dynamic_above: None,
            stem_up: None,
            hairpin_start: None,
            hairpin_above: None,
            hairpin_end: false,
            tuplet: None,
            tuplet_boundary: None,
            tuplet_display: None,
            chord_symbol: None,
            is_grace: false,
            grace_slash: false,
            ottava_start: None,
            ottava_end: false,
            lyric: None,
            additional_lyrics: Vec::new(),
            pedal_start: false,
            pedal_end: false,
            slur_start: false,
            slur_end: false,
            arpeggiate: None,
            arpeggio_number: None,
            arpeggio_undirected: false,
            pitch_arpeggios: Vec::new(),
            technique_text: None,
            trill_interval_semitones: None,
            glissando_start: false,
            glissando_end: false,
            cross_staff: None,
            fingering: None,
            fingerings: Vec::new(),
            string_number: None,
            note_head: NoteHead::Normal,
            is_cue: false,
            hidden: false,
            trill_line_start: false,
            slide_stop: false,
            technique_stop: false,
            notehead_name: None,
            non_arpeggiate: None,
            additional_chord_symbols: Vec::new(),
            pitch_note_heads: Vec::new(),
            extra_notations: Vec::new(),
            detached_legato: false,
            marcato_down: false,
            trill_line_end: false,
            guitar_technique: None,
            guitar_bend_alter_cents: None,
            guitar_bend_curve: Vec::new(),
        }
    }

    pub fn rest(duration: Duration) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            is_rest: true,
            is_unpitched: false,
            instrument_id: None,
            offset_x: None,
            offset_y: None,
            relative_x: None,
            relative_y: None,
            pitches: Vec::new(),
            rest_display: None,
            tab_position: None,
            tab_positions: Vec::new(),
            duration,
            dot_count: 0,
            tie_start: false,
            tie_end: false,
            pitch_tie_starts: Vec::new(),
            pitch_tie_ends: Vec::new(),
            pitch_incoming_partial_ties: Vec::new(),
            pitch_tie_sources: Vec::new(),
            pitch_accidentals: Vec::new(),
            pitch_parentheses: Vec::new(),
            pitch_fingerings: Vec::new(),
            beam: BeamState::None,
            secondary_beams: Vec::new(),
            explicit_unbeamed: false,
            articulations: Vec::new(),
            fermata_inverted: false,
            hidden_articulations: Vec::new(),
            tremolo_pair: None,
            dynamic: None,
            dynamic_offset: None,
            fingering_offsets: Vec::new(),
            dynamic_above: None,
            stem_up: None,
            hairpin_start: None,
            hairpin_above: None,
            hairpin_end: false,
            tuplet: None,
            tuplet_boundary: None,
            tuplet_display: None,
            chord_symbol: None,
            is_grace: false,
            grace_slash: false,
            ottava_start: None,
            ottava_end: false,
            lyric: None,
            additional_lyrics: Vec::new(),
            pedal_start: false,
            pedal_end: false,
            slur_start: false,
            slur_end: false,
            arpeggiate: None,
            arpeggio_number: None,
            arpeggio_undirected: false,
            pitch_arpeggios: Vec::new(),
            technique_text: None,
            trill_interval_semitones: None,
            glissando_start: false,
            glissando_end: false,
            cross_staff: None,
            fingering: None,
            fingerings: Vec::new(),
            string_number: None,
            note_head: NoteHead::Normal,
            is_cue: false,
            hidden: false,
            trill_line_start: false,
            slide_stop: false,
            technique_stop: false,
            notehead_name: None,
            non_arpeggiate: None,
            additional_chord_symbols: Vec::new(),
            pitch_note_heads: Vec::new(),
            extra_notations: Vec::new(),
            detached_legato: false,
            marcato_down: false,
            trill_line_end: false,
            guitar_technique: None,
            guitar_bend_alter_cents: None,
            guitar_bend_curve: Vec::new(),
        }
    }

    /// Copy for a repeated measure: a fresh id and the same sounding content, without ties,
    /// slurs, lines, lyrics, chord symbol, or dynamic, which belong to the written original.
    pub fn repeated_copy(&self) -> Note {
        let mut copy = self.clone();
        copy.id = Uuid::new_v4().to_string();
        copy.tie_start = false;
        copy.tie_end = false;
        copy.pitch_incoming_partial_ties.clear();
        copy.pitch_tie_sources.clear();
        copy.slur_start = false;
        copy.slur_end = false;
        copy.hairpin_start = None;
        copy.hairpin_above = None;
        copy.hairpin_end = false;
        copy.pedal_start = false;
        copy.pedal_end = false;
        copy.ottava_start = None;
        copy.ottava_end = false;
        copy.glissando_start = false;
        copy.glissando_end = false;
        copy.trill_line_start = false;
        copy.trill_line_end = false;
        copy.lyric = None;
        copy.additional_lyrics.clear();
        copy.chord_symbol = None;
        copy.additional_chord_symbols.clear();
        copy.dynamic = None;
        copy
    }

    /// Whether the pitch at `index` starts a tie: its own flag when per-pitch ties are recorded,
    /// otherwise the chord-level `tie_start`.
    pub fn pitch_tie_start(&self, index: usize) -> bool {
        per_pitch_flag(
            &self.pitch_tie_starts,
            self.pitches.len(),
            index,
            self.tie_start,
        )
    }

    /// Whether the pitch at `index` ends a tie; see [`Note::pitch_tie_start`].
    pub fn pitch_tie_end(&self, index: usize) -> bool {
        per_pitch_flag(
            &self.pitch_tie_ends,
            self.pitches.len(),
            index,
            self.tie_end,
        )
    }

    /// Record which pitches of this note start (`starts`) and end (`ends`) a tie. The chord-level
    /// flags become "any pitch", and per-pitch vectors are kept only when the pitches differ, so a
    /// uniformly tied chord stays in the plain form. Slices whose length is not the pitch count
    /// are ignored.
    pub fn set_pitch_ties(&mut self, starts: &[bool], ends: &[bool]) {
        let count = self.pitches.len();
        if starts.len() == count {
            self.tie_start = starts.iter().any(|tied| *tied);
            self.pitch_tie_starts = if starts.iter().all(|tied| *tied == self.tie_start) {
                Vec::new()
            } else {
                starts.to_vec()
            };
        }
        if ends.len() == count {
            self.tie_end = ends.iter().any(|tied| *tied);
            self.pitch_tie_ends = if ends.iter().all(|tied| *tied == self.tie_end) {
                Vec::new()
            } else {
                ends.to_vec()
            };
        }
    }

    /// How the accidental of the pitch at `index` is shown (`Auto` when not recorded).
    pub fn accidental_display(&self, index: usize) -> AccidentalDisplay {
        if self.pitch_accidentals.len() > self.pitches.len() {
            return AccidentalDisplay::Auto;
        }
        self.pitch_accidentals
            .get(index)
            .copied()
            .unwrap_or_default()
    }

    /// Set how the accidental of the pitch at `index` is shown. The vector is dropped again
    /// when every pitch is back to `Auto`.
    pub fn set_accidental_display(&mut self, index: usize, display: AccidentalDisplay) {
        if index >= self.pitches.len() {
            return;
        }
        if self.pitch_accidentals.len() > self.pitches.len() {
            self.pitch_accidentals.clear();
        }
        self.pitch_accidentals
            .resize(self.pitches.len(), AccidentalDisplay::Auto);
        self.pitch_accidentals[index] = display;
        if self
            .pitch_accidentals
            .iter()
            .all(|display| *display == AccidentalDisplay::Auto)
        {
            self.pitch_accidentals.clear();
        }
    }

    /// The fingering of the chord member at `index`, when fingerings are recorded per pitch.
    pub fn pitch_fingering(&self, index: usize) -> Option<u8> {
        if self.pitch_fingerings.len() > self.pitches.len() {
            return None;
        }
        self.pitch_fingerings.get(index).copied().flatten()
    }

    /// Record the fingering of the chord member at `index` (and add it to the displayed
    /// fingerings).
    pub fn set_pitch_fingering(&mut self, index: usize, fingering: u8) {
        if index >= self.pitches.len() {
            return;
        }
        if self.pitch_fingerings.len() > self.pitches.len() {
            self.pitch_fingerings.clear();
        }
        if self.pitch_fingerings.len() <= index {
            self.pitch_fingerings.resize(index + 1, None);
        }
        self.pitch_fingerings[index] = Some(fingering);
        if self.fingering.is_none() {
            self.fingering = Some(fingering);
        }
        self.fingerings.push(fingering);
    }

    /// Whether the pitch at `index` carries the note's arpeggio mark.
    pub fn pitch_arpeggiated(&self, index: usize) -> bool {
        self.arpeggiate.is_some()
            && (self.pitch_arpeggios.len() > self.pitches.len()
                || self.pitch_arpeggios.get(index).copied().unwrap_or(true))
    }

    /// Whether the notehead of the pitch at `index` is in parentheses (a ghost note).
    pub fn is_parenthesized(&self, index: usize) -> bool {
        self.pitch_parentheses.len() <= self.pitches.len()
            && self.pitch_parentheses.get(index).copied().unwrap_or(false)
    }

    /// Put the notehead of the pitch at `index` in parentheses or take it out. The vector is
    /// dropped again when no pitch is parenthesized.
    pub fn set_parenthesized(&mut self, index: usize, parenthesized: bool) {
        if index >= self.pitches.len() {
            return;
        }
        if self.pitch_parentheses.len() > self.pitches.len() {
            self.pitch_parentheses.clear();
        }
        self.pitch_parentheses.resize(self.pitches.len(), false);
        self.pitch_parentheses[index] = parenthesized;
        if !self.pitch_parentheses.contains(&true) {
            self.pitch_parentheses.clear();
        }
    }

    /// Per-pitch tie starts as a full vector (chord-level flag repeated when not recorded).
    pub fn pitch_tie_starts_or_uniform(&self) -> Vec<bool> {
        (0..self.pitches.len())
            .map(|index| self.pitch_tie_start(index))
            .collect()
    }

    /// Per-pitch tie ends as a full vector (chord-level flag repeated when not recorded).
    pub fn pitch_tie_ends_or_uniform(&self) -> Vec<bool> {
        (0..self.pitches.len())
            .map(|index| self.pitch_tie_end(index))
            .collect()
    }

    /// A plain whole rest, the form MusicXML `<rest measure="yes"/>` and MuseScore
    /// `durationType=measure` import to. Alone in a voice it is a measure rest; see
    /// [`voice_duration_beats`].
    pub fn is_plain_whole_rest(&self) -> bool {
        self.is_rest
            && matches!(self.duration, Duration::Whole)
            && self.dot_count == 0
            && self.tuplet.is_none()
            && !self.is_grace
            && !self.is_cue
    }

    pub fn beats(&self) -> f64 {
        if self.is_grace || self.is_cue {
            return 0.0;
        }
        let base = self.duration.beats(self.dot_count);
        if let Some(ref t) = self.tuplet {
            base * (t.normal_notes as f64) / (t.actual_notes as f64)
        } else {
            base
        }
    }
}

impl Duration {
    /// Returns the largest single duration that fills the given number of beats.
    pub fn whole_filling_beats(beats: f64) -> Duration {
        if beats >= 16.0 {
            Duration::Longa
        } else if beats >= 8.0 {
            Duration::Breve
        } else if beats >= 4.0 {
            Duration::Whole
        } else if beats >= 2.0 {
            Duration::Half
        } else if beats >= 1.0 {
            Duration::Quarter
        } else if beats >= 0.5 {
            Duration::Eighth
        } else if beats >= 0.25 {
            Duration::Sixteenth
        } else if beats >= 0.125 {
            Duration::ThirtySecond
        } else if beats >= 0.0625 {
            Duration::SixtyFourth
        } else {
            Duration::HundredTwentyEighth
        }
    }
}

/// Written tuplet ranges (inclusive note indices), using explicit boundaries when present.
/// Legacy scores without boundaries are split at complete written note-value groups.
pub fn tuplet_group_ranges(voice: &[Note]) -> Vec<(usize, usize)> {
    let mut groups = Vec::new();
    let mut open: Option<(usize, TupletInfo, u64, bool)> = None;
    let mut previous_timed = 0;
    for (index, note) in voice.iter().enumerate() {
        if note.is_grace {
            continue;
        }
        let has_start = matches!(
            note.tuplet_boundary,
            Some(TupletBoundary::Start | TupletBoundary::StartStop)
        );
        let has_stop = matches!(
            note.tuplet_boundary,
            Some(TupletBoundary::Stop | TupletBoundary::StartStop)
        );
        let must_close = open
            .as_ref()
            .is_some_and(|(_, ratio, _, _)| note.tuplet.as_ref() != Some(ratio) || has_start);
        if must_close && let Some((start, _, _, _)) = open.take() {
            groups.push((start, previous_timed));
        }
        if let Some(ratio) = &note.tuplet {
            let (numerator, denominator) = note.duration.as_fraction();
            let base = 4096 * u64::from(numerator) / u64::from(denominator.max(1));
            let dots = u32::from(note.dot_count.min(4));
            let written = base * ((1u64 << (dots + 1)) - 1) / (1u64 << dots);
            let (_, current_ratio, total_written, explicit) =
                open.get_or_insert_with(|| (index, ratio.clone(), 0, has_start));
            *total_written += written;
            let count = u64::from(current_ratio.actual_notes.max(1));
            let unit = *total_written / count;
            let legacy_complete = !*explicit
                && *total_written % count == 0
                && unit > 0
                && unit.is_power_of_two()
                && unit <= 4096;
            if (has_stop || legacy_complete)
                && let Some((start, _, _, _)) = open.take()
            {
                groups.push((start, index));
            }
        }
        previous_timed = index;
    }
    if let Some((start, _, _, _)) = open {
        groups.push((start, previous_timed));
    }
    groups
}

// ── NoteAddr ──────────────────────────────────────────────────────────────────

/// Physical address of a note within a score.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteAddr {
    pub part: usize,
    pub staff: usize,
    pub measure: usize,
    pub voice: usize,
    pub note: usize,
}

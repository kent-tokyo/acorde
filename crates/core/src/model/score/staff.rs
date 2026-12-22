use super::*;

/// The semantic notation mode of a staff, independent of renderer-specific styling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum StaffKind {
    #[default]
    Standard,
    Tablature,
    Percussion,
}

/// A score-level notehead convention selected for an entire staff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum StaffNoteheadScheme {
    #[default]
    Standard,
    PitchNames,
    ShapeNotes,
}

/// How a tablature staff exposes rhythmic duration in addition to fret numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TablatureRhythmDisplay {
    /// Fret numbers only; duration remains available in the score model.
    #[default]
    FretOnly,
    /// Add stems and flags to the tablature staff's fret numbers.
    Stems,
}

/// Renderer-independent staff appearance and semantic settings.
///
/// Values are expressed in staff-space units, never pixels. Existing tablature
/// tuning data remains in [`Staff::tablature`]; `kind` records how a renderer
/// should interpret the staff.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct StaffPresentation {
    #[serde(default)]
    pub kind: StaffKind,
    #[serde(default = "default_staff_line_count")]
    pub lines: u8,
    #[serde(default = "default_staff_line_distance")]
    pub line_distance: f32,
    #[serde(default)]
    pub small: bool,
    #[serde(default)]
    pub cutaway: bool,
    #[serde(default = "default_staff_visible")]
    pub visible: bool,
    #[serde(default)]
    pub notehead_scheme: StaffNoteheadScheme,
    /// Tablature-only duration presentation. Ignored on non-tablature staves.
    #[serde(default)]
    pub tablature_rhythm_display: TablatureRhythmDisplay,
    /// Tablature fret-label convention. Ignored on non-tablature staves.
    #[serde(default)]
    pub tablature_fret_mark_style: TablatureFretMarkStyle,
}

pub(super) const fn default_staff_line_count() -> u8 {
    5
}

pub(super) const fn default_staff_line_distance() -> f32 {
    1.0
}

pub(super) const fn default_staff_visible() -> bool {
    true
}

impl Default for StaffPresentation {
    fn default() -> Self {
        Self {
            kind: StaffKind::Standard,
            lines: default_staff_line_count(),
            line_distance: default_staff_line_distance(),
            small: false,
            cutaway: false,
            visible: true,
            notehead_scheme: StaffNoteheadScheme::Standard,
            tablature_rhythm_display: TablatureRhythmDisplay::FretOnly,
            tablature_fret_mark_style: TablatureFretMarkStyle::Arabic,
        }
    }
}

/// Glyph convention used to label tablature frets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TablatureFretMarkStyle {
    #[default]
    Arabic,
    RomanUpper,
    RomanLower,
}

impl StaffPresentation {
    pub(super) fn for_clef(clef: &Clef) -> Self {
        let mut presentation = Self::default();
        if matches!(clef, Clef::Percussion) {
            presentation.kind = StaffKind::Percussion;
        }
        presentation
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Staff {
    pub clef: Clef,
    pub measures: Vec<Measure>,
    /// Semitones to add to written pitch for concert pitch / MIDI output.
    /// -2 = Bb instrument (clarinet, trumpet), -9 = Eb instrument (alto sax), etc.
    #[serde(default)]
    pub transpose_semitones: i8,
    #[serde(default)]
    pub tablature: Option<TablatureConfig>,
    #[serde(default)]
    pub presentation: StaffPresentation,
}

impl Staff {
    /// The meter in force at `measure_index`: that bar's time signature or the last one before
    /// it, else `default` (the score's). A bar without its own signature continues the meter
    /// of the change before it, not the score's opening one.
    pub fn meter_at<'a>(
        &'a self,
        measure_index: usize,
        default: &'a TimeSignature,
    ) -> &'a TimeSignature {
        self.measures
            .iter()
            .take(measure_index.saturating_add(1))
            .rev()
            .find_map(|measure| measure.time_sig.as_ref())
            .unwrap_or(default)
    }

    /// A bar's length in beats: its `actual_length`, else the meter in force there.
    pub fn measure_beats(&self, measure_index: usize, default: &TimeSignature) -> f64 {
        self.measures.get(measure_index).map_or_else(
            || self.meter_at(measure_index, default).total_beats(),
            |measure| measure.duration_beats(self.meter_at(measure_index, default)),
        )
    }

    pub fn new(clef: Clef) -> Self {
        Self {
            presentation: StaffPresentation::for_clef(&clef),
            clef,
            measures: Vec::new(),
            transpose_semitones: 0,
            tablature: None,
        }
    }

    /// Resolve the tablature tuning and capo active at a physical measure.
    ///
    /// A measure-local change starts at its own boundary and continues until
    /// replaced or cleared. Line-count changes are rejected by validation so
    /// the staff geometry remains stable within a system.
    pub fn tablature_at(&self, measure_index: usize) -> Option<TablatureConfig> {
        let mut active = self.tablature.clone();
        for measure in self.measures.iter().take(measure_index.saturating_add(1)) {
            if let Some(change) = &measure.tablature_change {
                active = Some(change.clone());
            }
        }
        active
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoltaBracket {
    /// Ending number (1, 2, …); the first when the ending serves several passes.
    pub number: u8,
    /// "begin" | "mid" | "end" | "begin_end"
    pub kind: String,
    /// Every pass the ending is played on when it serves several (`1, 2` or `1-3`); empty
    /// (the usual case) means `number` alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub numbers: Vec<u8>,
}

impl VoltaBracket {
    /// The passes this ending is played on, in order.
    pub fn passes(&self) -> Vec<u8> {
        if self.numbers.is_empty() {
            vec![self.number]
        } else {
            self.numbers.clone()
        }
    }

    /// Whether the ending is played on repeat pass `pass` (1 = first time through).
    pub fn plays_on(&self, pass: u8) -> bool {
        if self.numbers.is_empty() {
            self.number == pass
        } else {
            self.numbers.contains(&pass)
        }
    }

    /// The ending's label as scores print it: `1`, `1, 2`, `1-3` (a run of three or more).
    pub fn label(&self) -> String {
        let passes = self.passes();
        match passes.as_slice() {
            [first, .., last]
                if passes.len() >= 3 && passes.windows(2).all(|pair| pair[1] == pair[0] + 1) =>
            {
                format!("{first}-{last}")
            }
            _ => passes
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    /// Pass numbers from a label such as `1`, `1, 2`, `1.2.` or `1-3`.
    pub fn parse_passes(label: &str) -> Vec<u8> {
        let mut passes = Vec::new();
        for part in label
            .split([',', ' ', '.', '+', '/'])
            .filter(|part| !part.is_empty())
        {
            if let Some((from, to)) = part.split_once(['-', '–'])
                && let (Ok(from), Ok(to)) = (from.trim().parse::<u8>(), to.trim().parse::<u8>())
                && from <= to
                && to - from < 32
            {
                passes.extend(from..=to);
            } else if let Ok(pass) = part.trim().parse::<u8>() {
                passes.push(pass);
            }
        }
        passes.sort_unstable();
        passes.dedup();
        passes
    }
}

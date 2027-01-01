# Migration notes

This page lists changes that can require consumer action. Release history is in
[`CHANGELOG.md`](../CHANGELOG.md); current format scope is in the
[coverage matrix](notation-coverage.md). Additive JSON fields are serde-defaulted unless stated
otherwise, so stored score JSON remains readable. Rust consumers that use exhaustive `match` or
struct literals must still update for added variants and fields.

## v3.8.0: irregular MEI bars and a separate reed file

No stable Rust item was removed or changed incompatibly, and stored score JSON stays readable.
What differs from 3.7.0:

- **MEI:** pickups and other bars shorter or longer than the meter now keep their length. MEI files
  written by 3.7.0 or earlier do not mark such bars, so they still read with the old timing. Export
  them again from the original score.
- **WebAssembly:** the recorded reeds are no longer inside the `.wasm` file. The npm package ships
  them as `reeds.bin`, and `AcordePlayer` loads them when a score needs them. Make sure your
  bundler or server serves that file, or pass `reeds` (a URL or the bytes). If you create a
  `ScoreSynth` yourself, call `load_reed_recordings` first; without it those parts are synthesized.
- **Measured print:** the bundled text font is a subset without the staff-position characters
  U+EB90–EB9F.
- **SVG markup:** glyph outlines use relative path commands. Code that reads the coordinates of `d`
  attributes must handle `c` and `l`; update stored snapshots.

## v3.7.0: richer default sound and new SVG markup

No stable Rust item was removed or changed incompatibly, and stored score JSON stays readable.
What differs from 3.6.0:

- **Sound:** `acorde audio-render` and `AcordePlayer` add a room reverb and a peak limiter,
  resample the SoundFont's samples more finely, and play accordion, bandoneon and concertina
  parts with their own reeds. For the earlier audio, pass `--basic` (the earlier CLI default) or
  `--full-sf2`, or `options: { sound: "dry" }` in the player. Existing `acorde-soundfont` functions
  produce the same audio as before.
- **Reed recordings:** the CLI and `acorde-wasm` contain recordings from TinySOL under CC BY 4.0.
  Keep the [credit](../crates/soundfont/assets/ATTRIBUTION.md) when you redistribute them. In Rust
  they are behind the `recorded-reeds` feature, off by default.
- **SVG markup:** music symbols are Leland outlines. Open noteheads are `<path>` elements (they
  keep `cx`, `cy`, `rx` and `ry`), a trill is a `<g class="acorde-articulation acorde-trill">`
  instead of a `<text>`, all flags of a note are one `acorde-flag` path, and
  `acorde-rest-flag` is replaced by one `acorde-rest-short` path. Update CSS selectors, scripts and
  stored snapshots that depend on them. Files are about 30% larger.

## v3.6.0: learned models are optional

The models trained on DCML data (CC BY-NC-SA 4.0) are no longer in default builds; see
[MODELS.md](../crates/analysis/MODELS.md) for their terms. This breaks
Rust code that uses the items below, which a minor release normally never does; it is an
exception made for the licence. Nothing else in the stable Rust API was removed, and stored score
JSON stays readable.

- **Rust:** `analyze_learned_cadences`, `learned_cadence_probabilities`, `LearnedCadence` and
  `LEARNED_CADENCE_THRESHOLD` need the `learned-models` feature:

  ```toml
  acorde-analysis = { version = "=3.6.0", features = ["learned-models"] }
  ```

  `analyze_phrase_cadences` needs no feature.
- **WASM and Python:** the functions remain, but the published packages have no such models. The
  WASM learned cadence function throws and Python's `Score.analyze_cadences` raises
  `RuntimeError`. Build from source with the `learned-models` feature to use them.
- **CLI and MCP:** the release binaries report an error for `analyze-cadences --method learned`
  and for the `learned_cadences` kind of MCP `analyze_score`. Install with
  `cargo install acorde-cli --features learned-models` to keep both.
- `analyze_harmony` stays everywhere with a different default model, so its labels, local keys
  and `model_id` differ from 3.5.0. The feature selects the 3.5.0 model.

## v3.0.0: extensible public types and experimental arrangement APIs

Public enums and public structs with five or more public fields are now `#[non_exhaustive]`
(#496). The rules and the full list are in [API extensibility](api-extensibility.md).

- A `match` on these enums outside the defining crate needs a wildcard arm (`_ => ...`). The
  enums that stay exhaustive are `Step`, `IntervalQuality`, `HarpPedalPosition`,
  `SpannerEndpoint` and `HairpinKind` in `acorde-core`, and `KeyMode`, `TriadQuality`,
  `ChromaticMediant`, `HexatonicSystem`, `RowForm` and `SetOrientation` in `acorde-analysis`.
- A struct literal for these structs no longer compiles, with or without `..Default::default()`.
  Start from a constructor or `Default` and assign the fields you need:

  ```rust
  let mut text = StyledText::new(TextStyle::Expression, "dolce");
  text.placement = Some("above".into());
  ```

  New constructors are `StyledText::new`, `NotationSpanner::new`, `MetronomeMark::new` and
  `ScaleVoiceRangeCmd::new`.
  `Default` is new on `ChordSymbol`, `FiguredBassFigure`, `FiguredBassGroup`, `ChordDefinition`,
  `ChordDefinitionMember`, `ChordBarre`, `PercussionInstrument`, `Measure`, `TimedPedalDirection`,
  `PlaybackEvent`, `OmrMeasureProposal`, the editing commands (`AddNoteCmd`, `AddPartCmd`,
  `SetMeasureTextCmd` and others), and the layout glyph types (`GlyphMetrics`, `GlyphPlacement`,
  `GlyphResourceDescriptor`). `Duration` defaults to `Quarter` and `TextStyle` to `Generic`.
- Structs with fewer than five public fields, such as `TimeSignature`, `KeySignature`,
  `TupletInfo` and `NoteAddr`, stay exhaustive and can still be built with literals.
- `acorde_layout::SpanMark` gains `endpoints()` for code that only needs the first and last note.

The arrangement modules of `acorde-core` are behind the `unstable-arrangement` cargo feature
(#497): accordion and standard-bass arrangement, chord plans and proposals, ensemble forms,
countermelodies, inner voices, harmony arrangement, comping and grooves, rhythm sections,
performer editions, melodic insertion, phrase harmony and melody, and rhythm engraving. Enable the
feature to keep using them:

```toml
acorde-core = { version = "3", features = ["unstable-arrangement"] }
# or, through the umbrella crate
acorde = { version = "3", features = ["unstable-arrangement"] }
```

These items carry no SemVer promise from 3.0: minor releases may change them, and the changelog
notes each change. `expand_harmony` and the other `harmony_expansion` items stay stable.
`acorde-wasm` enables the feature in its `full` (default) and `viewer` profiles, so the browser
API is unchanged; other feature sets must name `unstable-arrangement` to keep the arrangement
bindings. The CLI
always includes the arrangement commands.

Arrangement replay configs carry the crate version in their engine marker. Configs created by
2.0.1 are rejected by 3.0.0; regenerate them from the original score and saved choices, and review
the result. Do not edit version markers by hand. The minimum supported Rust version remains 1.89.

## v2.0.1: standard-bass screening errors

`HarmonyGrooveStandardBassError` gains `InvalidStaffSelection`,
`UnsupportedPartControls`, `UnsupportedScoreEffect`, and `InvalidScore`.
Rust consumers using exhaustive matches must add arms for these variants.
This is a source compatibility change in a patch release.

`PrintLayoutError` also gains `InvalidPageTurnTiming`. Exhaustive Rust matches
on that enum must handle the new variant.

Arrangement replay configs include an engine version. Preset and layer configs
created by 1.3.15 or 2.0.0 are rejected by 2.0.1; regenerate them from the original score
and saved choices, and review the result. Do not edit version markers by hand.

## v2.0.0: score model and measured print

This major release adds public fields to score-model types including `Note`,
`Measure`, `Lyric`, `ChordSymbol`, `Part`, `ScoreMetadata`, and `StyledText`,
and variants to public enums including `PartGroupSymbol` and notation spanner
kinds. Complete Rust struct literals and exhaustive `match` expressions must
be updated for the new fields and variants. Prefer the available constructors
and defaults where appropriate. Additive Score JSON fields use serde defaults;
this does not make Rust source literals compatible. Empty print titles and
false part-name visibility flags are omitted on serialization and default when
absent; authored non-default values are retained. New enum values may require
updates in consumers that validate or match serialized values.

Measured printing is opt-in: it uses caller-supplied text-font bytes and does
not replace the existing default renderer. The current qualification and
remaining limits are recorded in the [engraving protocol](engraving-parity.md);
this release does not claim parity with Verovio. Import/export reports identify
implemented loss diagnostics, which are not exhaustive.

Arrangement replay contracts that derive their engine marker from the crate
version may reject previously saved configurations. Regenerate those configs
from their source and options and review the output; do not edit their version
markers by hand. The minimum supported Rust version remains 1.89.
The transcription workspace is an experimental repository example; it does
not add an audio-transcription API to the published crates.

## v1.3.15: standard-bass accompaniment staves

New standard-bass scores from `arrange_accordion_preset` and
`arrange_accordion_layers` (including their shuffle APIs) use staff 0 for the
melody and any added melody voice, staff 1 for the treble-clef accompaniment
chords, and staff 2 for the bass-clef accompaniment bass. A held bass and chord
produce two written notes and two addresses at the same beat. The staff
placement preserves the original sounding pitches and durations.

For highlighting, resolve `generated_notes` against the score returned in the
same result. For accompaniment-only playback in these accordion results,
collect generated addresses on every staff after the melody staff
(`address.part === 0 && address.staff > 0` in JavaScript). In particular,
replace filters such as `address.staff === 1` in the Composer Playground when
updating its WASM package. The same filter covers free bass and the old
two-staff layout. Use the new score's addresses after regenerating an
arrangement.

New preset configs use `1.3.15+arrangement-presets.3`; new free-layer configs
use `1.3.15+arrangement-layers.2`. The replay APIs still accept the v1.3.14
`arrangement-presets.2` and `arrangement-layers.1` configs and reproduce their
two-staff layout. To adopt the new three-staff layout, regenerate a config
from the original source and saved selection or options, then update any
address-based highlighting and accompaniment filters. Do not change an engine
marker by hand. Free-bass results and the explicit-chord and physical
button/profile APIs retain their documented layouts.

## v1.3.14: chord proposals and versioned arrangement replay

The minimum supported Rust version remains 1.89. `ChordProposalRequest` and
`ResolvedChordProposal` add `max_changed_spans: Option<u8>` and
`contextual_nonchord_tones: bool`. Complete Rust struct literals must supply
both fields (or use `..Default::default()` for `ChordProposalRequest`). Old
stored JSON gets defaults, and default-valued fields remain omitted when
serialized. This JSON behavior does not preserve Rust source compatibility.

Preset, free-layer, explicit-plan and other versioned arrangement replay
configs carry the workspace version in their engine markers. A 1.3.13 config
can be rejected by 1.3.14 even if its source score is unchanged. Recreate the
config from the original source and saved options, then review the new result
before saving it. Do not change an `engine_version` string by hand: proposal
selection and generated music can differ between releases.

### Opt-in accompaniment voicing

The new `AccordionVoicingOptions` type includes optional
`min_melody_gap_semitones`. Callers of a pre-release main snapshot using a
complete literal must add `min_melody_gap_semitones: None` or use
`..Default::default()`; this type was not in v1.3.13. JSON callers can omit
it. `AccordionVoicing` reports an optional
`melody_ceiling_midi` with a serde default for old stored reports. Both fields
are omitted when `None`, so disabled melody clearance preserves the previous
JSON shape. See the [melody gap contract](accordion-layered-arrangement.md#keeping-block-chords-below-the-melody).

### Chord proposal generation v2

New generated chord proposals use `conservative-v2`, `simplified-v2` and
`jazz-color-v2` IDs and can differ musically from v1. Update host code that
selects generated candidates by exact ID. `provided-v1`, request fields and
contract version 1 are unchanged. Previously saved `ResolvedChordProposal`
values replay their stored plan rather than regenerating it; this remains
subject to the existing source-fingerprint check. See the
[progression search contract](chord-plans.md#progression-search-v2).

> **Published source-compatibility exception:** 1.2.19 added the public
> `SvgRenderOptions::staff_gap` field. Complete external struct literals written for 1.2.18 no
> longer compile in 1.2.19 or 1.2.20, despite the patch version. Pin `=1.2.18` or migrate the
> literal before updating; do not assume a later 1.2 patch restores the old literal form.

## v1.3.13: analysis event alignment and arrangement plans

The minimum supported Rust version remains 1.89. Preset and free-layer engine
markers now use `1.3.13+arrangement-presets.2` and
`1.3.13+arrangement-layers.1`. Reselect saved inputs before replaying an older
configuration. New explicit arrangement plans use
`1.3.13+arrangement-plan.1` and validate the source fingerprint and engine
version when replayed. The plan and seeded-selection APIs are opt-in.

`AnalysisResult` schema version and analysis cache keys advance from 13 to 14.
Voice-leading and SATB diagnostics use simultaneous written onsets in each
physical measure. Hosts comparing saved analysis JSON, exact rule IDs, or
category counts should regenerate their expected results. Score JSON is not
changed by this analysis-only update.

`analyze-vertical` JSON advances from schema 1 to 3. Schema 2 added
`timeline_issues`. A physical bar with missing or unequal measures, invalid
note duration, or an overfull voice is omitted from inferred sonorities and
reported there. Consumers should inspect this field before treating missing
labels as a harmonic-analysis error.
Vertical harmony now uses concert pitches for transposing staves and active
instruments. On equal physical bars, the default pass converts explicit
written keys to concert keys and emits Roman numerals when contributing staves
agree;
otherwise it keeps the chord label without a Roman numeral. Call
`analyze_vertical_sonorities_in_key` with a concert key when key reconciliation
is unavailable. Regenerate expected vertical-harmony labels for transposing
scores.
Scores whose parts divide the same validated total duration into different
physical bars can now produce vertical sonorities. Their output `measure` and
`beat` refer to the first available staff; note evidence keeps its original
part and measure. Check these coordinates when consuming `analyze-vertical`
JSON. These scores now receive Roman numerals when the active staves' concert
keys agree. Supply a concert key when they do not agree or cannot be inferred.
Schema 3 adds the `arpeggiated_bars` Boolean. Its default is `false`, which
keeps the vertical-only label pass. `--arpeggiated-bars` adds lower-confidence
labels from exact tertian chords in short forward windows, with later-note
evidence and separate rule IDs. Consumers that need purely simultaneous
labels should leave the flag off.

## v1.3.12: arrangement markers and optional button labels

The minimum supported Rust version remains 1.89. Preset and free-layer engine
markers include the workspace version. Reselect saved inputs to produce
`1.3.12+arrangement-presets.2` and `1.3.12+arrangement-layers.1` before replay.

`arrange_standard_bass_with_annotations` is an opt-in Rust and full/viewer WASM
API. It adds caller-supplied bass and chord button IDs as technique text to
new attacks; tied continuations receive no new label. The original source,
chord symbols and playback schedule are unchanged. These labels do not imply
physical location, fingering or reach. Existing arrangement calls keep their
signatures and behavior.

The release WASM build uses `wasm-opt -Oz` to meet the existing artifact-size
limit. Hosts that distribute their own WASM build should compare its size and
runtime performance under their actual build settings. Runtime speed was not
measured as part of this release.

## v1.3.11: saved arrangements and analysis output

The minimum supported Rust version remains 1.89. Preset and free-layer engine
markers include the workspace version, so reselect saved inputs to create
1.3.11 configurations before replay. New vertical-sonority and contextual
melodic-insertion APIs are opt-in. The existing melodic-insertion signature is
unchanged, but insertion into a score with supported typed references now
remaps their note addresses.

`roman_numeral` and figured analysis now label diminished chords on the raised
seventh in minor keys as leading-tone chords. Consumers comparing serialized
analysis results or exact Roman labels should review those results after
upgrading; other chromatic roots are still unsupported.

`PrintSystemBreakStrategy::NotationDensity` with staff-aware height and a
`measures_per_system` cap above four can produce different system breaks and
staff sizes for lyric-free scores of at least five staves. The public
four-measure default is unchanged. Reproducible exports that use a higher cap
should pin the Acorde version and review their pages after upgrading. An
explicit `systems_per_page` above two retains the previous height reservation.

## v1.3.10: Rust source compatibility and saved arrangements

The minimum supported Rust version remains 1.89. This patch release adds public fields to
`Measure` (`figured_bass_groups`), `Note` (`pitch_incoming_partial_ties`,
`pitch_tie_sources`), `ScoreFragmentMeasureAttributes` (`figured_bass_groups`),
`PrintConfig` (`system_spacing`), `StandardBassCandidate` (`label`, `realization`),
and standard-bass arrangement options/results (`harmony_source`, `edition_kinds`).
Complete Rust struct literals need the new fields. `ScoreChange::FiguredBassGroupsChanged`,
`ScorePatch::SetFiguredBassGroups`, `SvgGlyphSource::Smufl`, and
`PdfError::MusicFontText` require updates to exhaustive matches. Serde defaults let newer
versions read older score JSON; they do not preserve Rust source compatibility or make
new values readable by older consumers.

`PrintConfig.system_spacing` defaults to `Justified`, so page geometry can change even
without a caller option. Set `SystemSpacing::Packed` to retain packed placement.
SMuFL SVG output needs a host-supplied music font; the current PDF adapter rejects it
with `MusicFontText`. The default vector SVG glyphs remain unchanged.

Preset and free-layer engine markers include the workspace version. Reselect saved chords,
presets, and layer options to create 1.3.10 configurations before replaying them. The
local `acorde mcp` server is available through the CLI; hosts that depended on the old
CLI subcommand set should account for its additional `mcp` command.

## v1.3.10: positioned figured-bass groups

`Measure::figured_bass_groups` retains separate MusicXML figure groups, their beat positions,
explicit durations, following-note voice slots, and per-figure extender types. Older JSON defaults
this field to an empty vector; complete Rust `Measure` literals and `ScoreFragmentMeasureAttributes` literals must
initialize it. On imported MusicXML, `figured_bass` retains the final group for compatibility.
When editing the final group, update both fields before MusicXML export; conflicting values are
reported as an error rather than silently discarding either edit. Positioned groups are emitted
before their corresponding voice note when their timing can be represented. The export
report warns when MSCX, MEI, or ABC cannot preserve these positions or extender types. Groups
must be ordered by voice and beat for export. Continuation across measures and full engraving
validation remain open.

## v1.3.10: incoming MuseScore partial ties

`Note::pitch_incoming_partial_ties` and `Note::pitch_tie_sources` are serde-defaulted vectors
parallel to the chord's pitches. Rust code using complete `Note` struct literals must initialize
both, usually with `Vec::new()`.
An incoming partial tie is distinct from `tie_end`: it represents a continuation across a repeat
or jump and is retained through MSCX. Re-import original MuseScore files to recover it. MusicXML,
MEI, and ABC export reports identify this data as unsupported rather than silently claiming it
survives conversion. Explicit predecessor locations are retained in MSCX; other nonadjacent
note-spanner endpoints and outgoing partial ties are reported when they may not be retained.
MuseScore jump-tie metadata and complex navigation are not yet fully supported.

## v1.3.9: saved arrangement markers

Preset and free-layer engine markers include the workspace version. Reselect saved chords, presets
and layer options to produce 1.3.9 resolved configurations before replaying them.

## v1.3.9: standard-bass chord capability

Standard-bass preset and chord-plan capability checks now accept `dominant` (G7,
D7, etc.) and reject `augmented` and `diminished` triads under the default model.
This is a behavioral compatibility change: saved selections using those triads
may no longer generate a standard-bass preset. Select a supported harmony, an
explicit instrument-profile arrangement, or free bass after reviewing the part.
Major/minor-seventh chords remain unsupported by this default preset model.
The default assumes all twelve bass roots and major, minor and dominant-seventh
chord buttons, with an ideal four-note dominant seventh. It is a model, not a
claim about a particular instrument. For actual rows, roots and omitted fifths,
use the new profiled `bass-pulse` API or profile-based simplified arrangement
and inspect the resulting button/action report. New profile API types are
additive; no fields or variants were added to the existing public types.

## v1.3.9: driving accompaniment patterns

`AccordionPattern::DrivingBassChord` and `AccordionPattern::DrivingBassChordLight`
are new enum variants. Exhaustive Rust matches need updating, and older readers
cannot deserialize these new values. Existing configuration structures and
preset IDs are unchanged. See the [preset contract](accordion-preset-contract.md)
for timing, expression and standard-bass rate constraints.

## v1.3.9: 2/4 accompaniment patterns

`AccordionPattern::FineBassChord` and `AccordionPattern::Habanera` add enum
variants. Rust callers matching `AccordionPattern` exhaustively must handle
both; old consumers cannot deserialize these new values. Existing preset IDs
and their output are unchanged. See the [preset contract](accordion-preset-contract.md)
for meter, pickup and chord-change constraints.

## v1.3.9: authored hairpin placement

`Note.hairpin_above` records an explicit above/below hairpin position. Complete Rust `Note`
struct literals need the new field; older score JSON defaults to `None`. MusicXML, MSCX and MEI
retain it, while ABC and MIDI export reports identify the unsupported visual position.
When a hairpin would overlap notes on an adjacent visible staff, SVG rendering can increase the
configured `staff_gap` to reserve clearance. Print rendering uses the same gap
when checking system height; a fixed print system that is too short returns `SystemTooShort`.

## v1.3.8: selectable shared dynamics

`PlaybackOptions.shared_dynamics` and `shared_hairpins` select individual marks to share across
a part's staves. Existing JSON defaults both lists to empty; complete Rust `PlaybackOptions`
struct literals must add them or use `..Default::default()`. Selection is a playback option,
not a persisted score or an automatic interpretation of imported placement.

## v1.3.8: explicitly written accidentals

`AccidentalDisplay::Explicit` distinguishes an ordinary written accidental from an automatic or
cautionary one. Rust code that exhaustively matches this enum must handle the new variant. Older
score JSON remains readable; older consumers may not recognize newly serialized `Explicit` values.
ABC, MIDI, and MuseScore export reports identify the cases where this distinction cannot round-trip.

## v1.3.8: hidden time signatures

`Measure.time_sig_hidden` preserves hidden MusicXML and MuseScore meter changes. Set it in
complete Rust `Measure` literals; existing score JSON defaults to `false`. Exhaustive matches on
`ScoreChange` and `ScorePatch` must also handle the new time-visibility variants. ABC, MEI and
MIDI export reports identify the unsupported visibility separately from the musical meter.

## v1.3.8: Rust toolchain and saved arrangements

The workspace now requires Rust 1.89 or newer. Preset and free-layer engine markers include
the workspace version; reselect saved inputs to create a v1.3.8 configuration before replay.

## v1.3.8: playback and interchange

### Measured tremolo playback

`Note` now includes the serde-defaulted `tremolo_pair` field, so Rust callers constructing
`Note` with a complete struct literal must set it (usually `None`). MusicXML two-note tremolo
start/stop endpoints are retained here. In default playback, a measured single-note tremolo is
now expanded into attacks at its written stroke rate, including all chord pitches; hosts should
not expand its `Tremolo` articulation again. Two-note alternating playback is not implemented.
The MIDI serializer has its own timing path and does not yet expand these attacks.

### MuseScore named instrument channels

`Part::named_channels` and `Measure::channel_switches` retain named instrument programs and
voice-specific switches from MuseScore. Both fields default to empty when older JSON is read;
Rust callers using complete `Part` or `Measure` literals must initialize them. Default playback
sets each event's program according to its voice's authored switch. MIDI output assigns separate
available channels to simultaneous programs and reports an error if no channel is available.
MSCX export preserves switches at representable positions within that voice's rhythmic extent;
its export report identifies positions it cannot write exactly. MusicXML, MEI and ABC export reports
identify the unsupported named-channel data. Channel-specific controller differences and some
source formatting remain outside this partial implementation.

### Timed pedal directions

`Measure::timed_pedals` retains MusicXML no-line pedal directions at positions that can fall
inside a note. Full `Measure` struct literals must initialize this serde-defaulted field.
MusicXML exports these directions with offsets; MIDI and the offline render manifest emit their
press and release at the corresponding score time, including repeated measures. In full or
viewer WASM builds, hosts can read these controls from `build_offline_render_manifest`'s
`semantic_events`; `to_playback_events_ex` returns note events and cannot express a release in
the middle of a held note. The playback-only WASM profile does not expose the manifest API.
MSCX, MEI and ABC export reports warn when these timed directions cannot be represented.

## v1.3.7

Re-import MusicXML to retain common/cut time symbols, written metronome marks,
positioned direction words, and part volume/pan. Regenerate print SVG/PDF,
MIDI, or WAV output to apply the placement and playback corrections.

The new `Measure.time_symbol` and `Measure.metronome_mark` fields and
`StyledText.position_beats` require values in complete Rust struct literals;
the new score change/patch variants require updates to exhaustive matches.
Older score JSON remains readable through the fields' defaults.
Preset and free-layer engine markers include the workspace
version; reselect saved inputs to create a v1.3.7 configuration before replay.
The new WAV peak target and ornament realization are opt-in.

## v1.3.6

The new `AccordionPattern` waltz variants require updates to exhaustive Rust matches.
Existing preset and free-layer configuration structs keep their field shapes. Their engine
markers include the workspace version, so select the saved chords and technique again to
create a v1.3.6 configuration before replaying under v1.3.6. The new drone API is separate:
pass an explicit MIDI bass pitch and omit `layers` when no chord-derived voice is needed.

Re-import ABC with closing bars or MSCZ with initial staff clefs to apply those parser and
export fixes. Regenerate SVG where inline meter changes or print directions affected layout.
The same-score alphaTab timing observation is fixture-specific, not a compatibility claim.

## v1.3.5

No Rust struct-literal change is required for the preset configuration types. New
`AccordionPresetConfig.input_fingerprint` values start with `v2:`; the existing string field
still carries the full replay identity. Re-parse the same source score, then pass the saved
configuration to `arrange_from_resolved_preset`. The new score's source note IDs are used in
the output. An older 16-digit fingerprint from v1.3.4 remains valid only with the exact
original Score and `1.3.4+arrangement-presets.1` engine marker. To migrate it, load that
original Score and select the saved preset and chords again to obtain a `v2:` configuration.

Re-import ABC sources that rely on implicit alternate-ending closure; previously parsed score
JSON does not gain that correction automatically. Regenerate accompaniment if an in-measure
chord change or redundant chord label affected the old pattern phase. Chord extraction and
melody-aware proposals are opt-in and bounded; inspect their diagnostics before arranging.

## v1.3.4

No intentional Rust source migration is required for the added print, comparison, and audio APIs.
Rebuild exhaustive matches as usual when adopting a newer version. The full-SF2 renderer is
opt-in and requires a caller-supplied licensed SF2 asset; unsupported or unrouted MIDI automation
now returns an error rather than being silently omitted. Regenerate page SVG/PDF and audio output
if your host relies on the corrected print placement or playback control schedule.

## v1.3.3

Rust code using a complete `Note` struct literal must add `tuplet_boundary: None` or an authored
`TupletBoundary` value. `Note::new` and `Note::rest` set the default automatically, and older score
JSON remains readable. Re-import ABC or MusicXML that contains adjacent same-ratio tuplet groups
to retain their written boundaries; a previously normalized score cannot recover them on its own.
Regenerate playback or PDF output if shortened bars, tied staccato, or page bounds affected it.

The new accordion reduction, arrangement, and seeded-preset APIs are opt-in. Hosts should inspect
their structured diagnostics and source mappings before using a generated score.

## v1.3.2

No Rust source migration is required. Re-import original MusicXML or MSCZ files to pick up the
newly retained import semantics; existing canonical score JSON is not rewritten automatically.
Playback schedules and exported MIDI should be regenerated from the corrected score and timing
logic. Browser hosts that need only MSCZ playback events can opt into the `playback-only` WASM
profile with `--no-default-features`; the default full profile is unchanged.

## v1.3.1

No Rust source migration is required for the new WASM viewer profile or MSCZ fixes. Re-import an
original MSCZ file if a previously imported canonical score has incorrect alternate endings,
voice slots, or initial clefs. The corrected parser does not rewrite stored scores automatically.
WASM hosts can opt into the `viewer` feature set; the existing full build remains the default.

## v1.3.0

`SvgRenderOptions` again has its original four public fields: `width`, `staff_size`,
`measures_per_system`, and `interactive`. If you need a non-default inter-staff gap, use:

```rust
let config = SvgRenderConfig::new(options).with_staff_gap(8.0);
let svg = render_svg_with_config(&score, &config)?;
```

Versions 1.2.19 and 1.2.20 added `staff_gap` directly to `SvgRenderOptions`; that was a
source-breaking change in patch releases and those versions are withdrawn from use.

## v1.2 series

| Release | Consumer action |
|---|---|
| 1.2.20 | No additional Rust-source migration. ABC key signatures and the MSCZ Open Container index extend format behaviour; retain the 1.2.19 SVG-options exception above. |
| 1.2.19 | `SvgRenderOptions` gains `staff_gap`; direct struct literals must set a finite positive value or use `..Default::default()`. It is measured in staff spaces and defaults to 10. |
| 1.2.18 | `acorde-omr` is an optional review-first adapter; use its report/command-plan boundary rather than treating image analysis as automatic conversion. `OmrRhythmicEvent` gains serde-defaulted `is_unpitched`, `instrument_id`, and `tab_positions`; `RecognitionConfig.time_signature` defaults to 4/4. Browser transport and `acorde-pdf` remain host-facing additive crates. |
| 1.2.17 | Add `VoltaBracket.numbers` to literals; handle `Duration::{Breve,HundredTwentyEighth}` and new `Articulation` values. `Note.pitch_fingerings` is parallel to chord pitches. |
| 1.2.16 | Handle octave and C-family `Clef` values. `Note.pitch_accidentals` and `pitch_parentheses` are parallel per-pitch fields. |
| 1.2.15 | Handle `Command::{UnrollRepeats,RealizeChordSymbols}`. MIDI import now rebuilds meter-based measures, voices, and barline ties; out-of-range pitches are warnings. |
| 1.2.14 | `Note.hidden` retains timing/playback but hides SVG. Use `Staff::meter_at` or `measure_beats` for in-score meter changes. |
| 1.2.13 | MSCX output always encloses voices in `<voice>`; raw-XML consumers must accept canonical output. MEI/MSCX support broadened but remains subset based. |
| 1.2.12 | Handle added `Dynamic` and `NotationSpannerKind` variants. `Lyric.extend` retains melisma extenders; 8va/8vb direction follows MusicXML semantics. |
| 1.2.11 | `Measure.mid_clefs` preserves in-measure clef changes. Struct literals, split/join code, patches, and serializers must retain it. |
| 1.2.10–1.2.8 | Per-pitch ties, Guitar Pro import, and revised SVG geometry can change serialized output or golden SVGs; update snapshots rather than string-matching old geometry. |
| 1.2.7–1.2.5 | `Measure.actual_length`, `measure_repeat`, and `Note.additional_lyrics` model pickups, repeats, and lyric verses. Use constructors or defaults instead of incomplete literals. |

## Earlier compatibility boundaries

- **v1.1.7 and earlier:** Use `Command::SetMeasureText` for undoable measure text. SVG metadata
  consumers must check its contract version before reading newer fields.
- **Typed spanners:** `Score.spanners` is additive. Typed endpoints take precedence over matching
  legacy note flags during MusicXML serialization; structural edits remove a span if an endpoint
  disappears instead of retargeting it.
- **v1.2.0 SoundFont:** construct `SoundFontPresetZone` through its constructors. SF3 consumers
  should use materialized-zone decode methods; the legacy first-stream helper remains only for
  compatibility.

## Upgrade checklist

1. Update all Acorde crates together to the same version.
2. Rebuild code with exhaustive enum matches and model struct literals.
3. Rebaseline raw XML, MEI, MSCX, SVG, or browser metadata snapshots only after inspecting the
   semantic change.
4. Re-import original source files when a corrected parser interpretation changes their canonical
   score (for example hidden notation, clefs, or 8va/8vb direction).
5. Run the focused format/browser/print checks for the surfaces your host uses.

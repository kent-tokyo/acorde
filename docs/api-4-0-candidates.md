# API changes to consider for 4.0

This is a list of source-breaking changes that would be worth making in the next major release. The
rule in section 2 was adopted on 2026-12-31. The rest is a proposal. Nothing here is scheduled, and
no code has changed. It covers the stable tier of the
eight library crates at `8dd1167` (just after 3.7.0), read from rustdoc JSON. The arrangement
modules behind `unstable-arrangement` are left out because they carry no SemVer promise.

The use counts below are text searches of this workspace outside the crate that owns the type, tests
and fuzz targets included. They say how much of our own code a change touches. They say nothing
about code we cannot see.

## Where things stand

- 173 of the 175 stable enums are settled: 161 are `#[non_exhaustive]` and 12 are closed on purpose.
- Every public struct with five or more fields has the attribute, apart from three of the types in
  section 1 and `NoteAddr`, which is exempt on purpose.
- 220 small structs are exhaustive because of the 3.0 rule "fewer than five public fields". That
  rule is the main thing to revisit.

The inventory script had two stale paths. `HarpPedalPosition` and `NoteAddr` moved into submodules
in a refactoring, so the script reported them as missing the attribute. That is corrected. `ScaleDirection` (ascending,
descending or both) is now listed as closed, since that is the whole set.

## 1. Types that missed the 3.0 rule

These were added after 3.0 without `#[non_exhaustive]`, and nothing in CI noticed.

| Type | Crate | Proposal |
| --- | --- | --- |
| `FiguredBassRules` (16 fields) | analysis | Add it. `Default` exists. |
| `AccordionRegistration` (5 fields) | core | Add it. `Default` exists. |
| `PageStaff` (5 fields) | omr | Add it. It is output, so no constructor is needed. |
| `DoubtReason` | omr | Add it. More reasons are likely. |
| `PitchComparison` | analysis | Add it. |

## 2. Decide by role, not by field count

Several public functions exist only because a small options or result struct could not gain a field:

| What 3.x had to do | What it would be in 4.0 |
| --- | --- |
| `SvgRenderConfig` wraps `SvgRenderOptions`, which is frozen at four fields | One options type |
| `compute_layout_with_display_beams` beside `compute_layout` | A field on `LayoutConfig` |
| `read_pages_with_confidence` returns `(Draft, Vec<NoteConfidence>)` | A field on `Draft` |
| `Measure::key_steps` sits beside `Measure::key_sig` | A field on `KeySignature` |

Adopted rule: a struct is exhaustive only if it is a value or an address whose meaning fixes its
fields. Options, results, reports, notation records and edit commands are `#[non_exhaustive]` at any size.
New types follow it from now on. The existing types below wait for 4.0.

**Results and reports.** Callers only read these, so the change costs them little.

- core: `ChangeHint`, `ScoreFragment`, `ScoreFragmentVoice`, `ExpandedHarmony`,
  `AuthoredChordResult`, `AuthoredChordDiagnostic`, `MusicalComparisonResult`,
  `MusicalComparisonDiagnostic`, `OfflineRenderDiagnostic`, `OfflineRenderSemanticFrameEvent`,
  `TablaturePerformanceReport`, `PlaybackTimingCaseReport`, `PlaybackTimingCorpusReport`,
  `StructuralChangeDiagnostic`, `ValidationReport`, `OmrCommandPlan`, `OmrDiagnostic`
- analysis: `AnalysisChangeExplanation`, `AnalysisDiff`, `AnalysisEditResult`,
  `AnalysisPassResult`, `AnalysisCacheStats`, `MotifOccurrence`, `MotifPattern`,
  `SetClassObservation`, `FeatureValue`, `KeyCorrelation`, `MeasureKey`, `WindowedKey`,
  `VerticalAnalysisReport`, `VerticalCadenceReport`, `VerticalSonority`, `VerticalTimelineIssue`,
  `RomanTextError`
- layout: `RowLayout`, `PartPageTurn`, `PartPageTurnPlan`, `PrintMeasurements`,
  `PrintLayoutResult`, `PageRenderTree`, `PageRenderNode`, `SpanSegment`, `PageSpanSegment`,
  `MeasuredSystem`
- io: `ImportReport`, `ExportReport`
- render-svg: `HarmonyRangeMetadata`, `HarpPedalDiagramMetadata`, `MicrotoneMarkerCoverage`,
  `RenderPreflightIssue`, `RenderedViewMetadata`, `StaffPresentationMetadata`, `TabFretMetrics`
- soundfont: `ProviderCapabilities`, `SoundFontAsset`, `SoundFontPreset`, `MixRenderResult`,
  `PcmPeakReport`
- omr: `DetectedStaffSystem`, `RecognitionDiagnostic`, `RecognitionReport`, `Doubt`, `Draft`,
  `PageLayout`, `PageSystem`

`AnalysisPassResult` is built by callers who implement `AnalysisPass`, so it needs a constructor.
`RowLayout` and `PrintMeasurements` may too.

**Options.** Callers build these, so each needs `Default` or a constructor first.
`LayoutConfig`, `SvgRenderOptions`, `SvgAnnotation`, `SvgAnnotationCollisionPolicy`,
`PdfRenderOptions`, `SvgPdfPage`, `PlaybackConfig`, `MixRenderConfig`, `DetuneConfig`,
`ReverbConfig`, `SidechainConfig`, `RecognitionConfig`, `MusicalComparisonOptions`,
`PublicationSection`, `PublicationPageTemplate`, `PartGroupMark`.

**Notation records in the score model.** These follow file formats that keep surprising us.

| Type | Uses to update | | Type | Uses to update |
| --- | ---: | --- | --- | ---: |
| `KeySignature` | 72 | | `StaffGroup` | 11 |
| `TupletInfo` | 56 | | `PartGroup` | 10 |
| `VoltaBracket` | 56 | | `TimedDynamicDirection` | 7 |
| `Lyric` | 42 | | `TupletDisplay` | 4 |
| `TablatureConfig` | 34 | | `MetronomeText` | 3 |
| `MidMeasureClef` | 11 | | `BellowsMark` | 2 |

Also in this group, with four uses or fewer each: `ScoreSettings`, `TempoChange`,
`HarpPedalDiagram`, `HarmonyNumeral`, `ViewStyle`, `NamedInstrumentChannel`, `VoiceChannelSwitch`,
`ObjectStyleOverride`, `StyleImportProvenance`, `PitchExpression`, `VibratoExpression`, `OmrPage`,
`OmrUnresolvedItem`.

**Edit commands.** Of the 110 `*Cmd` structs, 52 are `#[non_exhaustive]` and 58 are not, purely
because of their size. `SetKeySignatureCmd` holds only `fifths` and has no room for a mode. All 58
should get the attribute and a `new`, so every command is built the same way.

**Keep exhaustive.** `Pitch`, `TimeSignature`, `NoteAddr`, `VoiceAddr`, `CrossStaff`,
`TabPosition`, `MeasureLength`, `GuitarBendPoint`, `ChordDegree`, `VerseLyric`, `InstrumentRange`,
`HarmonyPitchClass`, `PitchExpressionPoint`, `SpelledInterval`, `Triad`, the raw MIDI events, and
the page, system, span and glyph geometry types. Their fields are the definition of the thing, and
callers gain from writing them as literals. `Pitch` already carries `microtone_cents`, so it has no
obvious field left to add. Small structs not named on this page, mostly selections, targets and
ranges, stay as they are unless someone finds a field they need.

## 3. Lists with a fixed length

`Dynamic::ALL` is `[Dynamic; 21]`, `ScaleKind::ALL` in `acorde-analysis` is `[ScaleKind; 19]` and
`KeyProfile::ALL` is `[KeyProfile; 5]`. The enums are `#[non_exhaustive]`, but adding a variant
changes the type of the constant, so in practice they are still closed. Make them
`&'static [Self]`. This is what stops the rarer dynamics in #834.
`RowForm::ALL` can stay, because `RowForm` is closed.

## 4. Fields inside enum variants

`#[non_exhaustive]` on an enum does not cover the fields of its variants. Core alone has 171 stable
variants with named fields, and adding a field to any of them breaks a `match`. The ones most
likely to grow are `ScoreChange` (40) and `ScorePatch` (38), then `ValidationError` (24). Mark the
variants themselves for output-only enums. `ScorePatch` can be built by callers, so check that
first and give it payload structs if needed.

## 5. Other crates' types in our errors

A major update of these dependencies is a breaking change for us, because their types are public in
our error enums:

| Error | Exposes |
| --- | --- |
| `acorde_omr::Error::Png` | `png::DecodingError` |
| `PdfError` | `harumi::Error`, `roxmltree::Error`, `lyon_tessellation::TessellationError` |
| `PdfPagesError` | `harumi::Error` |
| `OutlineTextError` | `roxmltree::Error` |

Keep the message and the `source()` chain, but hold the inner error privately. `acorde-io` already
does this with strings. `serde_json::Value` in `AnalysisPassResult` and `to_tone_midi_json` can
stay, since `serde_json` is unlikely to leave 1.x.

## 6. Tempo as a decimal

`ScoreSettings::tempo_bpm`, `Measure::tempo`, `Measure::tempo_ramp_to`, `SetTempoCmd::bpm` and
`MetronomeMark::per_minute` are `u16`. Real files use values such as 88.5. In 3.x the exact value
lives in `Measure::tempo_changes`, with a rule that it applies only while it still rounds to
`Measure::tempo`. In 4.0 the tempo itself can be `f64` and that rule can go. About 320 field reads
and writes in the workspace, tests included, need a look. Old JSON still reads, because an integer
parses as `f64`.

## 7. Functions to merge or remove

- `analyze_chords` is another name for `analyze_score`. Deprecate it now and remove it in 4.0.
- `render_svg`, `_with_config`, `_with_layout`, `_with_layout_config` and `_with_annotations`, and
  the two metadata variants, can shrink once there is one options type.
- `resolve_glyph_collisions` and `resolve_glyph_horizontal_collisions` come in seven variants.
  One function with options would do.
- `serialize_musicxml_with_auto_beams` should be an option of a MusicXML writer.
- `render_offline_wav_with_options` and `parse_gpif` return tuples. Return a named result, and an
  `ImportReport` for `parse_gpif`.
- `respell_staff_region` returns `(usize, usize)` with nothing in the type to say which is which.
- `ScoreViewLayoutOverrides::style_overrides` is a string bridge superseded by
  `typed_style_overrides`.

The replacements can be added in 3.x and the old names marked `#[deprecated]`, so that 4.0 only
deletes. No stable item is marked `#[deprecated]` today.

## 8. Larger model changes, probably not worth it in 4.0

- **Per-pitch data on `Note`.** Nine `pitch_*` vectors and `tab_positions` run parallel to
  `pitches`, and `fingering`/`fingerings` and `tab_position`/`tab_positions` store the same thing
  twice. A `ChordNote` struct would be cleaner. It would also change the score JSON that every
  JavaScript and Python user reads.
- **Spanner flags on `Note`.** `slur_start`, `hairpin_end` and the like overlap with
  `Score::spanners`. They are used about 740 times in the workspace, tests included.
- **Positions in `f64` beats.** An exact fraction would be more correct, but `MeasureLength`
  already covers bar lengths, and the change reaches every position field and the JSON.

If any of these is wanted, it deserves its own design note.

## #834

Only two of the remaining items were held for a major release. The rarer dynamics need section 3.
Nested tuplets were held for a new field on `TupletInfo` (section 2). They might also fit in 3.x
as an extra field on `Note`, which is `#[non_exhaustive]`; that has not been tried. The other open
items, such as 256th notes and `wavy-line` continue, can be added in 3.x.

## Suggested order

1. In 3.x: add constructors for the types in section 2 and the replacement functions in section 7,
   and deprecate the old names.
2. In CI: fail when a new stable type has no decision, so that section 1 does not happen again.
3. In 4.0: sections 1 to 6, then delete the deprecated names. Update
   [migrations.md](migrations.md) and the rules in [API extensibility](api-extensibility.md).

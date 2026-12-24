# music21 analysis parity

This page tracks which music21 10.5.2 analysis features Acorde provides and
how closely each one agrees with music21 on the same input. Deterministic
features (set theory, slicing, profiles with fixed weights) are checked for
exact agreement; estimation tasks with a right answer (keys, harmony,
cadences) are judged against independent labels in
[analysis-evaluation.md](analysis-evaluation.md).

The oracle fixtures are generated once with music21 and committed, so CI
does not install music21.

## Feature map

| music21 | Acorde | Agreement with music21 |
|---|---|---|
| `Chord.normalOrder`, `primeForm`, `forteClass`, `intervalVector`, `hasZRelation` | `PitchClassSet::{normal_order, prime_form, forte_class, interval_vector}`, `SetClass::z_related` | 4,095 / 4,095 non-empty sets, all five fields (test `set_theory_music21`) |
| `getZRelation` | `SetClass::z_partner`, `forte_name_with_z` (`4-Z15A`) | via the same table |
| `Stream.chordify` + `forteClass` per chord | `chordify`, `analyze_set_classes`, CLI `acorde analyze-set-classes` | 4,758 / 4,758 slices on 60 Bach chorales ([report](archive/analysis-music21-chordify-bach-v1.json)) |
| `analysis.discrete`: `KrumhanslSchmuckler`/`KrumhanslKessler`, `AardenEssen`, `SimpleWeights`, `BellmanBudge`, `TemperleyKostkaPayne` | `KeyProfile`, `pitch_class_durations`, `correlate_key_profile`, `estimate_key_with_profile`, CLI `acorde analyze-key-profile --profile …` | 60 / 60 chorales per profile: distribution, best key and all 24 correlations (±1e-9); 480 / 480 fixed correlations (test `key_profiles_music21`) |
| `analysis.windowed.WindowedAnalysis` (overlap, noOverlap) | `windowed_key_analysis`, `--window N [--no-overlap]` | 3,185 / 3,185 four-quarter windows per profile |
| `analysis.floatingKey.KeyAnalyzer` | `floating_keys`, `--floating-radius N` | 948 / 948 measures against music21 with its cache aliasing removed; 790 / 948 against music21 as shipped (see below) |
| `features.jSymbolic`: all 72 extractors music21 implements: pitch (P1–P16, P19–P22), melodic-interval (M1–M19), instrument (I1, I3, I6, I8, I11–I20), rhythm (R15, R17–R25, R30, R36), meter (R31–R35) and texture (T1–T3) | `extract_features`, CLI `acorde analyze-features` | 60 Bach chorales: 4,274 / 4,320 feature values; the 46 others are T2/T3 and all 60 agree once music21's duplicated chords are removed (below). Repository fixtures: 1,561 / 1,584, all differences from three fixtures whose import differs (a cross-staff file and the two `<duration>`/type conflicts above) ([report](archive/analysis-music21-features-v2.json)) |
| `features.native`: `QualityFeature`, `TonalCertainty`, `UniqueNoteQuarterLengths`, `MostCommonNoteQuarterLength`(`Prevalence`), `RangeOfNoteQuarterLengths`, `UniquePitchClassSetSimultaneities`, `UniqueSetClassSimultaneities`, the eight simultaneity-prevalence features (CS3–CS10), `IncorrectlySpelledTriadPrevalence`, `ChordBassMotionFeature`, `LandiniCadence` | `extract_native_features`, `analyze-features` field `native_features` | 60 Bach chorales: 1,140 / 1,140 values (19 features). Repository fixtures: 393 / 418; the differences are the two `<duration>`/type conflicts, keys without `<mode>` (music21 then analyzes the key, or raises when there are no notes; Acorde reads major) and one chord-symbol file on which music21 raises `RecursionError` ([report](archive/analysis-music21-features-v2.json)) |
| `analysis.neoRiemannian`: `P`, `L`, `R`, `N`, `S`, `LRP_combinations`, `isNeoR`, `chromaticMediants`, `isChromaticMediant`, `disjunctMediants`, `hexatonicSystem`, `completeHexatonic` | `Triad`, `NeoRiemannianOp`, `ChromaticMediant`, `HexatonicSystem` | 24 / 24 triads, every function (test `transformations_music21`) |
| `serial.TwelveToneRow`: `zeroCenteredTransformation`, `originalCenteredTransformation`, `matrix`, `findZeroCenteredTransformations`, `findOriginalCenteredTransformations`, `isAllInterval`, `areCombinatorial` | `ToneRow`, `RowForm` | 151 / 151 rows (all historical rows in music21 plus seeded random rows), every function |
| `Chord`: `root`, `bass`, `inversion`, `inversionName`, `quality`, `third`/`fifth`/`seventh`, `commonName`, `pitchedCommonName`, `isTriad`…`isSwissAugmentedSixth`; `Interval`: `niceName`, `semiSimpleNiceName`, `directedSimpleName` | `SpelledChord`, `SpelledInterval` | 5,237 / 5,237 chords (every distinct sonority of 60 Bach chorales plus 3,000 seeded random chords), all 28 fields; 1,999 / 1,999 random intervals (test `chord_identity_music21`). music21 raises in `quality` for 5 chords with members beyond quadruply altered; Acorde answers `Other` |
| `voiceLeading.VoiceLeadingQuartet`: motion tests, `parallelFifth`/`Octave`/`Unison`, `hiddenFifth`/`Octave`, `antiParallelMotion`, `voiceOverlap`, `voiceCrossing`, `isProperResolution` (with or without key), `leapNotSetWithStep`, `motionType`, `opensIncorrectly`, `closesIncorrectly` | `SpelledQuartet`, `SpelledKey`, `MotionType` | 8,521 / 8,521 quartets (adjacent-voice moves of 20 Bach chorales in their analyzed keys plus 4,000 seeded random quartets), 21 fields (test `voice_leading_music21`). `opensIncorrectly`/`closesIncorrectly`: 6,521 / 6,521 quartets in keys (test `roman_music21`) |
| `roman.romanNumeralFromChord` (with and without key, `preferSecondaryDominants`), `RomanNumeral.figure`/`romanNumeral`/`scaleDegree`/`key`/`functionalityScore`, `analysis.harmonicFunction.romanToFunction` | `roman_numeral_from_chord`, `RomanNumeralLabel`, `HarmonicFunction` | 8,304 / 8,304 chords × 2 settings, 7 fields each (every distinct sonority of 60 Bach chorales in its analyzed key and with no key, plus 3,000 seeded random chords; 2,719 distinct figures). music21 raises on 141 further random chords with triple accidentals or intervals beyond quadruply altered (test `roman_music21`) |
| `analysis.patel.nPVI`, `melodicIntervalVariability`; `analysis.metrical.thomassenMelodicAccent`; `analysis.discrete.Ambitus.getPitchSpan`; `analysis.enharmonics.EnharmonicSimplifier.bestPitches` (melodic and chord rules) | `npvi`, `melodic_interval_variability`, `thomassen_melodic_accents`, `pitch_span`, `simplify_enharmonics` (on sequences of durations or pitches) | every part of 60 Bach chorales plus 4,500 seeded random sequences: 1,766 nPVI, 1,766 MIV and accent sequences, 3,556 spans and respellings (test `melodic_music21`) |
| `roman.RomanNumeral(figure, key)`: `pitches`, `root`, `scaleDegree`, `romanNumeral`, `secondaryRomanNumeralKey` (inversions, `o`/`ø`/`+`/`d7` qualities, front alterations, secondary numerals, `It`/`Ger`/`Fr`/`Sw`, `N6`, `Cad64`, figured-bass alterations, `[addN]`, `[noN]`, `[#5]`, minor-key sixth and seventh degrees) | `roman_numeral_chord`, `RomanNumeralChord`, CLI `acorde realize-roman FIGURE --key K`, WASM `realize_roman_numeral` | 17,099 / 17,099 figure–key pairs (every figure `romanNumeralFromChord` wrote in the Roman numeral oracle, 98 textbook figures and 3,000 seeded random figures, each in three keys): pitches with octaves, root, degree, numeral and secondary key for the 15,557 music21 reads, and a refusal for the 1,542 it cannot (test `roman_figures_music21`) |
| `scale` (`MajorScale` … `LocrianScale`, the six hypo modes, `HarmonicMinorScale`, `MelodicMinorScale`, `OctatonicScale` both modes, `WholeToneScale`, `ChromaticScale`): `getPitches` (range, direction incl. `BI`), `pitchFromDegree` (`equateTermini`), `getScaleDegreeFromPitch` (`name`/`pitchClass`/`step`), `nextPitch`, `deriveRanked`, `deriveAll` | `ConcreteScale`, `ScaleKind`, CLI `acorde scale KIND TONIC [--min --max --direction]` and `acorde derive-scale KIND PITCH…`, WASM `scale_pitches` | 19,959 / 19,959 queries over 19 kinds and 33 tonics each (test `scales_music21`); 105 more are left out because music21 breaks a tie between nodes at random. music21 raises `AttributeError` where `pitchFromDegree` finds no pitch (Acorde: `None`), and its module-wide `pitchFromDegree` cache is keyed by class and type only, so the two octatonic modes read each other's answers; the oracle clears that cache per query |
| `romanNumeralFromChord` on every chord of `Score.chordify()` in `Score.analyze('key')` | `analyze_roman_numerals` (`RomanKeySource::Global`, `Local(radius)`, `Fixed(key)`), CLI `acorde analyze-roman [--key K] [--local R] [--secondary]`, WASM `analyze_roman_numerals` | 4,980 / 4,980 slices on 60 Bach chorales, with and without secondary dominants: offset, length, spelled pitches, key, figure, numeral, degree, functionality score and function ([report](archive/analysis-music21-roman-bach-v1.json), [secondary](archive/analysis-music21-roman-secondary-bach-v1.json)) |
| nPVI on `notesAndRests`, `melodicIntervalVariability`, `thomassenMelodicAccent`, `Ambitus`, `segmentByRests.Segmenter` on each part | `analyze_melody`, `MelodicProfile`, CLI `acorde analyze-melody`, WASM `analyze_melody` | 266 / 266 parts of 60 Bach chorales, all eight measures ([report](archive/analysis-music21-melody-bach-v1.json)) |
| `VoiceLeadingQuartet` on located score quartets | `analyze_voice_leading_quartets` (now with parallel unison, hidden fifth/octave, crossing, overlap, `leapNotSetWithStep`, `motion_type`), CLI `acorde analyze-voice-leading` | 30,837 / 30,861 quartets of 60 Bach chorales, 12 fields; the 24 others are a unison moving to an octave or back, which `parallel_octave` excludes by its own definition and `SpelledQuartet::parallel_octave` counts as music21 does ([report](archive/analysis-music21-voice-leading-bach-v1.json)) |
| `analysis.transposition.TranspositionChecker` | `PitchClassSet::distinct_transpositions` | built on `normal_order`, which matches music21 on all 4,095 sets |
| `romanText` (`converter.parse(..., format='romantext')`: beats incl. `b1.66.5`, `fast`/`slow`/additive/`Cut` meters, keys, pivot chords, `NC`, measure copies, gaps, repeat letters, pickup `m0`, `Sixth Minor`/`Seventh Minor`; variants skipped) | `parse_romantext`, `write_romantext`, `RomanTextAnalysis`, CLI `acorde read-romantext FILE [--rntxt]`; `roman_numeral_chord_with` and `Minor67Default` for `RomanNumeral(..., sixthMinor=, seventhMinor=)` | When-in-Rome (1,662 files): every one of the 1,633 files music21 reads agrees, 263,354 / 263,354 chords (measure, offset, length, figure, key, pitches, pivot); Acorde refuses the other 29 as music21 does. music21's own corpus: 68 / 68 files, 8,112 / 8,112 chords. Writing and reading back: 1,692 / 1,701 files equal ([report](archive/analysis-music21-romantext-v1.json)). Minor sixth/seventh rules: 20,752 / 20,752 figure–key–rule cases (test `roman_minor67_music21`; 16 more where music21 spells quadruple sharps are left out) |
| `romanText.tsvConverter` (`TsvHandler(path, dcml_version=2)`: DCML harmony tables to `RomanNumeral`, added and replaced tones as `[addN]`/`[noN]`, `Cad64`, `d` prefix for major-minor sevenths, local keys as numerals of the global key) | `read_dcml_harmonies`, `DcmlHarmony`, CLI `acorde read-dcml-harmonies FILE` | 608 harmony tables of 19 DCML corpora: 112,478 / 112,478 rows agree (measure, ending, beat, figure, key, pitches, no chord; `scripts/compare_dcml_harmony_tables.py`, [report](archive/analysis-music21-dcml-tsv-v1.json)). Test `dcml_harmonies_music21`: 11,957 generated labels (no corpus data), including 19 music21 refuses |
| `harmony.chordSymbolFigureFromChord` (with `includeChordType`) | `chord_symbol_figure_from_chord`, `ChordSymbolFigure` | 5,011 / 5,011 chords (every distinct sonority of 60 Bach chorales plus 3,000 seeded random chords): figure and kind, with the names after `add`/`omit` sorted because music21 lists them in set order; music21 raises `IntervalException` on 5 of them and Acorde refuses the same 5 (test `chord_symbols_music21`) |
| `harmony.ChordSymbol(figure)`: pitches, `root()`, `bass()`, `chordKind`, `chordStepModifications` (all `CHORD_TYPES` abbreviations, slash basses, `7b9`-style figures, `add`/`omit`/`subtract`/`alter`) | `realize_chord_symbol`, `RealizedChordSymbol`, CLI `acorde realize-chord-symbol FIGURE` | 16,337 / 16,337 figures in test `chord_symbol_realizations_music21` (pitches in music21's order with octaves, root, bass, kind; 3,000 refused as music21 refuses them); a further 71,000 random figures agreed when checked once |
| `voiceLeading.ThreeNoteLinearSegment`: `couldBePassingTone`, `couldBeDiatonicPassingTone`, `couldBeChromaticPassingTone`, `couldBeNeighborTone`, `couldBeDiatonicNeighborTone`, `couldBeChromaticNeighborTone` | `ThreeNoteLinearSegment` | 8,264 / 8,264 runs of three notes (every run in the parts of 60 Bach chorales plus 6,000 seeded random runs), all six tests, including where music21 raises (test `linear_segments_music21`) |
| `analysis.metrical.labelBeatDepth` (`subdivideNestedHierarchy(depth=3)`, `getBeatDepth`) | `beat_depth` | 53,853 / 53,853 offsets: every n/d with n ≤ 18 and d ≤ 32 at every 1/24 and 1/20 quarter of the bar (test `beat_depth_music21`) |
| `search.serial`: `ContiguousSegmentSearcher.byLength` (`reps` = `skipConsecutive`, `rowsOnly`, `includeAll`, `ignoreAll`; `includeChords`), `SegmentMatcher`, `TransposedSegmentMatcher`, `TransformedSegmentMatcher`, `MultisetSegmentMatcher`, `TransposedMultisetMatcher`, `TransposedInvertedMultisetMatcher` | `contiguous_segments`, `find_segments`, `SegmentRepeats`, `SegmentMatch` (on one line of notes and chords) | 5,280 / 5,280 searches on 66 lines (soprano, bass and chordify of 12 Bach chorales, 30 seeded random lines of notes and chords): every segment, and for matches the active and matched rows, including music21's shared segment objects that show the last row they matched (test `segment_search_music21`) |
| `search.base`: `rhythmicSearch`, `noteNameSearch`, `noteNameRhythmicSearch` (`Wildcard`, `WildcardDuration`), `approximateNoteSearch` (and `NoRhythm`, `OnlyRhythm`, `Weighted`), `translateStreamToString` (and `NoRhythm`, `OnlyRhythm`), `translateDiatonicStreamToString`, `translateIntervalsAndSpeed`, `mostCommonMeasureRhythms`; Python `difflib.SequenceMatcher.ratio` | `rhythmic_search`, `note_name_search`, `note_name_rhythmic_search`, `SearchItem`, `staff_search_events`, `approximate_note_search`, `sequence_matcher_ratio`, `translate_*`, `most_common_measure_rhythms`; CLI `acorde search-melody`, `most-common-rhythms`, `similar-melodies` | 60 Bach chorales: encodings and bar rhythms of 266 / 266 parts, and all four rankings of the 60 against the first ([report](archive/analysis-music21-search-v1.json)). Test `search_music21`: 1,500 generated melodies, patterns and rankings (ratios bit for bit, including `autojunk` on 200+ elements) |
| `search.segment`: `translateMonophonicPartToSegments`, `indexScoreParts`, `scoreSimilarity` (with `difflib`) | `search_segments`, `segment_similarity`, CLI `acorde segment-similarity` | Seven music21 corpus scores: segment pairs and ratios of both encodings, 17,262 / 17,262 |
| `analysis.pitchAnalysis.pitchAttributeCount` (`name`, `nameWithOctave`, `step`, `octave`, `pitchClass`, `midi`), `analysis.elements.attributeCount(..., 'quarterLength')` | `pitch_attribute_count`, `PitchAttribute`, `quarter_length_count`; CLI `acorde count-pitches`, `acorde count-lengths` | 60 Bach chorales: 360 / 360 pitch counts and 266 / 266 per-part length counts, in `most_common()` order |
| `figuredBass`: `realizer.FiguredBassLine(key).realize(rules, numParts, maxPitch)`, `Realization.getNumSolutions`, `getAllPossibilityProgressions`; `notation.Notation` (shorthand, modifiers, extenders), `realizerScale.FiguredBassScale.getPitchNames` (major, minor, dorian, phrygian), every `rules.Rules` setting except overlaid parts, the `possibility` single and consecutive rules, and the `resolution` voicings of dominant sevenths, diminished sevenths and augmented sixths | `realize_figured_bass`, `FiguredBassRealization` (`pitch_names`, `solution_count`, `progressions`), `FiguredBassRules`, `figured_bass_pitch_names`; CLI `acorde realize-figured-bass "C3 A2:6 G2:7 C3" --key C` | 1,500 / 1,500 generated lines in test `figured_bass_music21` (keys, modes, figures, 2–4 parts, highest pitch and random rule settings): pitch names, solution counts and, up to 20,000 solutions, every progression in music21's order (digest), and the 202 lines music21 refuses; a further 6,000 lines from another seed agreed when checked once. Not ported: `figuredBassFromStream`, `overlayPart`, harmony-object lines and score output (`generate*Realization`); quarter-tone modifiers are refused; hypophrygian is not offered (music21's key signature for it disagrees with the scale) |
| `features.native.LanguageFeature` (trigram language guess from lyrics) | — | not yet |


### Combining analyses

music21 analyses compose on a `Stream`: take some parts or bars
(`score.parts[0]`, `measures(5, 12)`), `chordify()` them into a new stream,
then run any analysis on the result or show and write it. Acorde does the
same with `select_score` and `ScoreSelection` (parts, `(part, staff)`
pairs, voice slots, an inclusive bar range) and `chordify_score`, which
writes the sounding slices as tied chords on a grand staff that renders,
exports and analyzes like any score. A selection keeps the score's shape,
so the note addresses every analysis reports still point into the
original. CLI: `acorde analyze-selection FILE --parts 0 --measures 4-11
[--chordify] --analyses roman,local-keys,learned-cadences,…` runs several
analyses on one selection in one call, and `acorde chordify FILE OUT`
writes the reduction. WASM: `select_score`, `chordify_score`. MCP:
`analyze_score` takes `parts`, `voices`, `start_measure`, `end_measure` and
`chordify`.

Beyond music21: `Triad::shortest_plr_path` finds a shortest P/L/R path between any two triads, which music21 does not offer.
Also beyond music21: `SetClass::tni_name`, `transpositional_invariance`,
`is_inversionally_symmetric` and `SetClass::all_of_cardinality` (Forte's
223 classes in order) need no `Chord` object, and every slice keeps the
source `NoteAddr` of each sounding note.

Results for both key tasks are in the [key-profile report](archive/analysis-music21-key-profiles-bach-v1.json).

music21's `floatingKey` returns its per-measure cache by reference, so once
a measure has been smoothed its already-smoothed values are added again to
later measures. Acorde smooths every measure from the unsmoothed neighbour
values, which is what the algorithm describes; the comparison script runs
music21 both ways.

The native simultaneity features follow music21's `chordify` of the
tie-joined score exactly as shipped: each measure is sliced at the starts and
ends of its own notes and rests, so a joined note that crosses a bar line
keeps its whole length in the measure where it starts and makes extra
chords there, and the next measure is sliced without it. The instrument
features group staves by `<instrument-name>` as `partitionByInstrument`
does and take the program from the matching `<midi-instrument>`; with no
program music21 raises for I1 and I3, and Acorde reports null.

music21 runs `chordify` on the tie-joined score for the texture features;
a joined note that crossed a bar line then comes back as a second chord at
the same offset holding only that note, which lowers the average voice count.
The comparison re-slices music21's chords at every boundary and unites their
parts; Acorde agrees with that on every chorale.

## Cadences against DCML labels

music21 has no cadence detector, so cadences are scored against the cadence
labels of six DCML corpora under a protocol frozen before any rule was
written ([protocol](archive/analysis-dcml-cadence-protocol-v1.json)).
Corelli, Schumann *Kinderszenen* and the Chopin mazurkas (217 movements)
were used for development; Grieg *Lyric Pieces*, Tchaikovsky *The Seasons*
and Dvořák *Silhouettes* (90 pieces) were scored once, after the rule was
committed. A prediction counts when its position and class (authentic,
half, deceptive, evaded, plagal) both match a label. The music21 baseline is
the dominant-to-tonic outer-voice recipe from
`scripts/compare_mozart_cadence_tools.py`.

| Split | `analyze-cadences --method phrase` | existing `analyze-cadences --infer-key` | music21 recipe-v1 |
|---|---|---|---|
| Development (1,484 labels) | F1 0.550 (720 correct of 1,134) | F1 0.054 | F1 0.047 |
| Holdout (757 labels) | **F1 0.247** (134 correct of 326, P 0.41, R 0.18) | F1 0.075 | F1 0.052 |

Reports: [development](archive/analysis-dcml-cadences-development-v1.json),
[holdout](archive/analysis-dcml-cadences-holdout-v1.json). The phrase
method finds authentic and half cadences only; on the holdout it recovers
122 of 465 authentic and 12 of 246 half cadences. The development score
is dominated by Corelli (F1 0.654); on the Schumann and Chopin piano music
it was 0.345 and 0.320, closer to the holdout (Grieg 0.322, Tchaikovsky
0.104, Dvořák 0.149).

### Second holdout (protocol v2)

[Protocol v2](archive/analysis-dcml-cadence-protocol-v2.json) moved the six
v1 corpora into development and set aside J. C. Bach's sonatas, Handel's
keyboard suites and Liszt's *Années de pèlerinage* (54 movements, 706
labels). On the six development corpora, rule tweaks (eighth-note arrivals,
a shorter arrival window, the `regions` keys below) and a logistic filter
over candidates did not improve every corpus, and the filter scored below the
rule when each corpus was held out in turn, so the phrase rule was frozen
unchanged ([freeze](archive/analysis-dcml-v2-holdout-freeze.json)) and
scored once.

| Holdout v2 (706 labels) | `--method phrase` | `--infer-key` | music21 recipe-v1 |
|---|---|---|---|
| All | **F1 0.309** (147 correct of 245, P 0.60, R 0.21) | F1 0.067 | F1 0.048 |
| Handel | 0.651 | 0.294 | 0.129 |
| J. C. Bach | 0.354 | 0.053 | 0.037 |
| Liszt | 0.192 | 0.061 | 0.056 |

[Report](archive/analysis-dcml-cadences-holdout-v2.json). Authentic
cadences: 140 of 409 found; half cadences 7 of 217; deceptive 0 of 24.
Three Liszt movements could not be read (`MSCX backward voice location
before a rest is unsupported`), so every tool predicts nothing there and
their labels count as missed. The first scoring run stopped on that error
before printing any result; the scorer now records unreadable scores, and
the second run is the one reported.

### Third holdout (protocol v3) and the learned detector

The phrase rule finds few half cadences and none of the other kinds, so its
recall stayed near 20%. [Protocol v3](archive/analysis-dcml-cadence-protocol-v3.json)
makes every corpus scored so far development (the nine above and Mozart's
piano sonatas, 415 movements, 4,062 labels) and sets aside five corpora no
cadence work had opened: Medtner's *Forgotten Tales*, W. F. Bach's sonatas,
Clara Schumann's lieder, Couperin's *Pièces de clavecin* and Rachmaninoff's
piano pieces (71 movements, 512 labels). They were chosen by corpus, on
aggregate label counts only, before any v3 change.

`analyze-cadences --method learned` (`analyze_learned_cadences`, in builds with the
[`learned-models` feature](../crates/analysis/MODELS.md)) scores
every sounding slice with gradient-boosted trees over 186 features: the
bass, top voice, previous and next bass in the local key (`regions`),
pitch-class content of the arrival and the two quarters before it, metre,
rhythmic slowing, rests, fermatas and the phrase rule's own verdict. It was
trained on development with `scripts/train_dcml_cadence_model.py`; model
size and the 0.25 threshold were chosen by leaving one development corpus
out at a time (F1 0.477, recall 0.45, against 0.401 and 0.31 for the phrase
rule on the same corpora). The model was then frozen
([freeze](archive/analysis-dcml-v3-holdout-freeze.json)) and the holdout
scored once.

| Holdout v3 (512 labels) | `--method learned` | `--method phrase` | music21 recipe-v1 |
|---|---|---|---|
| All | **F1 0.3933** (164 correct of 322, P 0.51, R 0.32) | F1 0.2344 (79 of 162, R 0.15) | F1 0.0377 (R 0.02) |
| Clara Schumann | 0.4779 | 0.3333 | 0.2078 |
| Couperin | 0.5 | 0.2727 | 0.0 |
| Medtner | 0.3562 | 0.2733 | 0.0085 |
| Rachmaninoff | 0.225 | 0.0909 | 0.0 |
| W. F. Bach | 0.4318 | 0.1231 | 0.0179 |

[Report](archive/analysis-dcml-cadences-holdout-v3.json). Recall doubles:
authentic cadences 121 of 317 (phrase rule 76), half cadences
43 of 163 (phrase rule 3). The detector reports authentic and half
cadences only; deceptive, evaded and plagal labels (32 here) count as
missed. `--infer-key` scores F1 0.0291.

## Local keys against DCML labels

The DCML harmony tables give a local key at every label. The gold key is
that numeral read on the global key's major or natural-minor scale, and a
tool scores when tonic spelling and mode both match, at every labelled
position ([protocol](archive/analysis-dcml-local-key-protocol-v1.json),
same corpora and split as cadence protocol v2). music21's
`floatingKey.KeyAnalyzer` window was chosen on development (2 measures, the
best of 1, 2, 4 and 8). `analyze-local-keys --method regions` is the key path
with the Bellman-Budge profiles, one-measure windows, change cost 1.0 and
0.3 per fifth, all chosen on development.

| Split | `--method regions` | `--method path` | music21 floatingKey |
|---|---|---|---|
| Development (37,199 positions) | **27,876 (74.9%)** | 25,690 (69.1%) | 23,728 (63.8%) |
| Holdout (10,480 positions) | **7,545 (72.0%)** | 7,097 (67.7%) | 6,546 (62.5%) |

Reports: [development](archive/analysis-dcml-local-keys-development-v1.json),
[holdout](archive/analysis-dcml-local-keys-holdout-v1.json). `regions`
leads on each holdout corpus (Handel 350 vs 327, J. C. Bach 4,610 vs 4,215,
Liszt 2,585 vs 2,004). The three unreadable Liszt movements (906 positions)
count as wrong for both tools.

### Re-measured after 3.2.0 (all 54 holdout movements read)

The three Liszt movements (Sonetto 47, Sonetto 104, *Après une lecture du
Dante*) move a voice's cursor back before a chord or rest, so that it
overlaps what the voice already holds. The MuseScore reader now keeps each
such event at its onset in a free voice of the bar instead of refusing the
file, and ignores backward steps of 1/960 of a whole note or less (tuplet
rounding). Both holdouts were then scored again with the frozen candidates,
unchanged, on main after 3.2.0 (`e2d385c` plus this reader change). Nothing
was tuned on these numbers; they replace the counts that treated the three
movements as unreadable.

| Holdout v2, re-measured | Acorde | music21 |
|---|---|---|
| Local key, exact at 10,480 positions | **8,010 (76.4%)** `regions` (`path` 7,433) | 6,862 (65.5%) floatingKey, window 2 |
| Cadences, 706 labels | **F1 0.318** (153 correct of 257, P 0.60, R 0.22) | F1 0.048 recipe-v1 (Acorde `--infer-key` 0.072) |

Liszt alone: local key 3,050 vs 2,320, cadences F1 0.220 (was 0.192). J. C.
Bach and Handel are unchanged. Reports:
[cadences](archive/analysis-dcml-cadences-holdout-v2-remeasure.json),
[local keys](archive/analysis-dcml-local-keys-holdout-v1-remeasure.json).

music21 reads a copied RomanText measure by setting the current key on
each chord. Its `RomanNumeral.key` setter takes new pitches from the new
key without reading the figure again, so decisions made in the first key
stay: `vi` read in C minor (raised, A C E) becomes A# C# E# in C major, and
`Fr` read in G major keeps G# in B major where a fresh `Fr` in B has G. The
setter does nothing when the key is already the current one. Acorde does the
same, so 7 copied chords that a written figure cannot carry are the only
differences when its own RomanText output is read back.

music21 builds an interval by looking its specifier up in a list at an
offset from perfect or major, so a large negative offset wraps around to the
end of the list (Python's negative index) and only offsets past either end
raise. `ThreeNoteLinearSegment` and `chordSymbolFigureFromChord` raise
exactly there, and Acorde answers `None` or an error on the same inputs.

## Reproduce

```sh
python3 -B scripts/generate_music21_set_class_oracle.py \
  crates/analysis/tests/fixtures/music21_set_classes.tsv
cargo test -p acorde-analysis --test set_theory_music21
cargo build -p acorde-cli
python3 -B scripts/compare_music21_chordify.py target/debug/acorde SCORE...
python3 -B scripts/compare_music21_key_profiles.py target/debug/acorde SCORE...
python3 -B scripts/compare_music21_features.py target/debug/acorde SCORE...
python3 -B scripts/generate_music21_roman_figure_oracle.py \
  crates/analysis/tests/fixtures/music21_roman_figures.tsv
python3 -B scripts/compare_music21_roman.py target/debug/acorde [--secondary] SCORE...
python3 -B scripts/compare_music21_melody.py target/debug/acorde SCORE...
python3 -B scripts/compare_music21_voice_leading.py target/debug/acorde SCORE...
python3 -B scripts/generate_music21_minor67_oracle.py \
  crates/analysis/tests/fixtures/music21_minor67.tsv
python3 -B scripts/compare_music21_romantext.py target/debug/acorde RNTXT...
python3 -B scripts/generate_music21_chord_symbol_oracle.py \
  crates/analysis/tests/fixtures/music21_chord_symbols.tsv
python3 -B scripts/generate_music21_linear_segment_oracle.py \
  crates/analysis/tests/fixtures/music21_linear_segments.tsv
python3 -B scripts/generate_music21_beat_depth_oracle.py \
  crates/analysis/tests/fixtures/music21_beat_depth.tsv
python3 -B scripts/generate_music21_segment_search_oracle.py \
  crates/analysis/tests/fixtures/music21_segment_search.tsv
python3 -B scripts/compare_dcml_cadences.py target/debug/acorde DCML_ROOT holdout --music21
python3 -B scripts/compare_dcml_cadences.py target/debug/acorde DCML_ROOT holdout --music21 \
  --protocol docs/archive/analysis-dcml-cadence-protocol-v2.json
python3 -B scripts/compare_dcml_local_keys.py target/debug/acorde DCML_ROOT holdout \
  --variant regions --variant path --music21 --windows 2
```

`compare_music21_chordify.py` removes chord symbols before music21's
`chordify` (music21 would otherwise sound them as chords) and joins adjacent
slices with equal pitch-class content on both sides, since the two tools
split held notes at different boundaries. A slice agrees when its offset,
length, pitch classes and Forte class are equal.

On the repository's own MusicXML fixtures 169 of 189 music21 slices agree.
The differences are import, not analysis: `multipart.musicxml` gives a note a
`<duration>` that disagrees with its written type, and
`issue_476_musescore475_lesson.musicxml` has voices whose `<duration>` and
written type differ; music21 follows `<duration>`.

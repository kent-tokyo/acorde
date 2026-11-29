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
| `features.jSymbolic`: 57 pitch (P1–P16, P19–P21), melodic-interval (M1–M19), rhythm (R15, R17–R25, R30, R36), meter (R31–R35) and texture (T1–T3) features | `extract_features`, CLI `acorde analyze-features` | 60 Bach chorales: 3,374 / 3,420 feature values; the 46 others are T2/T3 and all 60 agree once music21's duplicated chords are removed (below). Repository fixtures: 1,231 / 1,254, all differences from three fixtures whose import differs (a cross-staff file and the two `<duration>`/type conflicts above) ([report](archive/analysis-music21-features-v1.json)) |
| `analysis.neoRiemannian`: `P`, `L`, `R`, `N`, `S`, `LRP_combinations`, `isNeoR`, `chromaticMediants`, `isChromaticMediant`, `disjunctMediants`, `hexatonicSystem`, `completeHexatonic` | `Triad`, `NeoRiemannianOp`, `ChromaticMediant`, `HexatonicSystem` | 24 / 24 triads, every function (test `transformations_music21`) |
| `serial.TwelveToneRow`: `zeroCenteredTransformation`, `originalCenteredTransformation`, `matrix`, `findZeroCenteredTransformations`, `findOriginalCenteredTransformations`, `isAllInterval`, `areCombinatorial` | `ToneRow`, `RowForm` | 151 / 151 rows (all historical rows in music21 plus seeded random rows), every function |
| instrument features (I*), `QualityFeature` | — | not yet |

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

music21 runs `chordify` on the tie-joined score for the texture features;
a joined note that crossed a bar line then comes back as a second chord at
the same offset holding only that note, which lowers the average voice count.
The comparison re-slices music21's chords at every boundary and unites their
parts; Acorde agrees with that on every chorale.

## Reproduce

```sh
python3 -B scripts/generate_music21_set_class_oracle.py \
  crates/analysis/tests/fixtures/music21_set_classes.tsv
cargo test -p acorde-analysis --test set_theory_music21
cargo build -p acorde-cli
python3 -B scripts/compare_music21_chordify.py target/debug/acorde SCORE...
python3 -B scripts/compare_music21_key_profiles.py target/debug/acorde SCORE...
python3 -B scripts/compare_music21_features.py target/debug/acorde SCORE...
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

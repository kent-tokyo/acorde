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
| ambitus, `patel.nPVI`, `features.jSymbolic` | — | planned |
| `analysis.neoRiemannian`, `serial.ToneRow` | — | planned |

Beyond music21: `SetClass::tni_name`, `transpositional_invariance`,
`is_inversionally_symmetric` and `SetClass::all_of_cardinality` (Forte's
223 classes in order) need no `Chord` object, and every slice keeps the
source `NoteAddr` of each sounding note.

Results for both key tasks are in the [key-profile report](archive/analysis-music21-key-profiles-bach-v1.json).

music21's `floatingKey` returns its per-measure cache by reference, so once
a measure has been smoothed its already-smoothed values are added again to
later measures. Acorde smooths every measure from the unsmoothed neighbour
values, which is what the algorithm describes; the comparison script runs
music21 both ways.

## Reproduce

```sh
python3 -B scripts/generate_music21_set_class_oracle.py \
  crates/analysis/tests/fixtures/music21_set_classes.tsv
cargo test -p acorde-analysis --test set_theory_music21
cargo build -p acorde-cli
python3 -B scripts/compare_music21_chordify.py target/debug/acorde SCORE...
python3 -B scripts/compare_music21_key_profiles.py target/debug/acorde SCORE...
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

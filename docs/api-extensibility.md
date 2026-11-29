# Public type extensibility

Since 3.0, public enums and large public structs are `#[non_exhaustive]` (#496), and the
arrangement modules of `acorde-core` sit behind the `unstable-arrangement` cargo feature (#497).
Minor releases can then add fields and variants without breaking downstream Rust code, and
`cargo semver-checks` (see [CONTRIBUTING](../CONTRIBUTING.md#compatibility-policy)) keeps the
stable surface honest. The consumer-side changes are in the
[3.0.0 migration notes](migrations.md#v300-extensible-public-types-and-experimental-arrangement-apis).

The per-type list is generated, not hand-written:
[`api-extensibility.json`](api-extensibility.json) holds one row per publicly reachable struct or
enum in the eight library crates (904 types at 3.0.0). Each row gives the path, the source location,
the tier, the decision, the field or variant count, and whether a `Default` impl or a constructor
exists. To change a decision, change the rules or the lists in
[`scripts/api_extensibility_inventory.py`](../scripts/api_extensibility_inventory.py) and
regenerate. The command is in the script's docstring.

## Rules

| Type | Decision | Reason |
| --- | --- | --- |
| Enum in `CLOSED_ENUMS` | `closed`: stays exhaustive | Its variant set is fixed, such as the seven pitch steps, start/end, or the four twelve-tone row forms. Consumers benefit from exhaustive `match`. |
| Any other enum, including every error enum | `non-exhaustive` | Variants have been added in minor and patch releases (for example `PrintLayoutError` and `HarmonyGrooveStandardBassError` in 2.0.1). |
| Struct with fewer than 5 public fields, or in `EXHAUSTIVE_RECORDS` | `small-record`: stays exhaustive | Small value records such as `TimeSignature`, `TupletInfo` and `NoteAddr` rarely grow, and consumers build them with literals. |
| Larger struct with only public fields, plus `Default` or a constructor | `non-exhaustive` | Consumers build it from `Default` or the constructor and then set fields. |
| Larger struct with only public fields, with neither | `non-exhaustive+constructor` | Add `Default` or a constructor in the same change if consumers build it. |
| Struct with private fields, or unit struct | `no-action` | It already cannot be built with a literal. |

A row whose type already carries the attribute reads `already-non-exhaustive`. In the stable tier
at 3.0.0 every row is `already-non-exhaustive`, `closed`, `small-record` or `no-action`; a new
`non-exhaustive` or `non-exhaustive+constructor` row in that tier is a type that still needs the
attribute.

## Summary at 3.0.0

| Tier | Kind | Decision | Count |
| --- | --- | --- | ---: |
| stable | enum | already-non-exhaustive | 135 |
| stable | enum | closed | 11 |
| stable | struct | already-non-exhaustive | 158 |
| stable | struct | small-record | 203 |
| stable | struct | no-action | 16 |
| experimental | enum | already-non-exhaustive | 9 |
| experimental | enum | non-exhaustive | 69 |
| experimental | struct | non-exhaustive | 7 |
| experimental | struct | non-exhaustive+constructor | 122 |
| experimental | struct | small-record | 174 |

Structs that consumers build gained `Default` or a constructor in 3.0, for example
`StyledText::new`, `NotationSpanner::new`, `MetronomeMark::new`, and `Default` on `ChordSymbol`,
`Measure`, `PlaybackEvent`, the editing commands such as `AddNoteCmd`, and the print glyph types.
`Duration` defaults to `Quarter` and `TextStyle` to `Generic`.

## Experimental arrangement tier (#497)

The arrangement modules sit behind `unstable-arrangement` on `acorde-core`. They are the modules
matched by `ARRANGEMENT_MODULE_PREFIXES` in the inventory script, the rows tagged `experimental`.
`harmony_expansion` (`expand_harmony`) stays stable because `acorde-io` chord labels use it.

- Items behind `unstable-arrangement` carry no SemVer promise. Minor releases may change them, and
  the changelog notes each change. Experimental rows do not need the rules above.
- `acorde` forwards the feature as `acorde/unstable-arrangement`.
- `acorde-wasm` has the same feature and enables it in its `full` (default) and `viewer`
  profiles, so the browser API keeps its arrangement bindings. Other builds, such as
  `playback-only`, leave them out unless the feature is named.
- The `acorde` CLI binary always enables it; the binary has no Rust API.
- The CI SemVer job uses the tool's default feature set, which skips `unstable-*` features, and
  checks `acorde-wasm` with its stable features named explicitly.

# Score distance, conversion quality, evidence and highlighting

Four opt-in pieces for saying what changed between two scores, what a conversion kept, and why an
analysis says what it says. Existing comparison, diff and patch APIs are unchanged. The ideas come
from TSM diff (arXiv:2610.38545), a dual notation/playback evaluation (arXiv:2608.04511) and
ScorePrompts (arXiv:2609.13291); the code and the definitions are Acorde's own, and none of the
papers' code, models or data are used.

## Score distance

`acorde_core::score_distance(reference, current)` first aligns the two bar sequences, so an inserted
or removed bar is reported as that bar alone, then matches the notes of each aligned pair as
[`compare_musical_positions`](musical-position-diff.md) does. Parts, staves and voices are paired by
position. The result has the bar alignment, note changes, changed bar attributes, a time distance
in quarter notes, an edit distance, and a similarity from 0 to 100:

- time distance: per voice, the length where sounding pitches or note boundaries differ;
- edit distance: 1 per added or removed note, 0.5 per differing domain (pitch, timing, notation) of
  a changed note, 0.5 per changed bar attribute; engraving choices such as stem direction and beams
  are listed but cost nothing;
- similarity: `100 * (1 - (time_ratio + edit_ratio) / 2)`.

These are Acorde's definitions. They are not the TSM diff paper's values.

## Conversion quality

`acorde_core::assess_quality` reports two things and does not merge them:

- **notation**: for each category (pitch, spelling, duration, ties and slurs, articulation,
  dynamic, lyric, chord symbol, layout) how much of the reference is found at the same place. A
  category the reference does not use has no rate, not 100 %.
- **playback**: symbolic playback events matched by pitch and start time (precision, recall, and
  the share of matched notes with the same length and velocity). It is not an audio or listening
  measure.

```sh
acorde quality-report source.musicxml converted.mei
acorde quality-report source.musicxml --via mei --min-notation 0.99 --min-playback 0.99
acorde score-diff original.musicxml arranged.musicxml --svg changes.svg
```

## Evidence for explanations

`acorde_analysis::explain_passage(score, start, end, focus)` returns claims about a range of bars
(harmony, cadences, local key and changes of key, difficulty measurements, repeated passages). Each
names its method, says whether its certainty is a model probability, a correlation, a fixed rule or
a measurement, and lists the source notes. Difficulty is reported as measurements (busiest bar,
widest leap, largest chord), not as a level.

## Highlighting

`acorde_render_svg::render_svg_with_highlights` draws a box over chosen notes, with a different
line style for added, removed and changed notes. `diff_highlights` turns distance changes into
boxes.

## MCP

`explain_passage` and `compare_scores` are read-only tools; `render_svg_preview` takes
`highlights`.

# Accordion performance marks

These `unstable-arrangement` helpers add the information a player reads or hears to an
accordion score. They are Rust APIs; the one-call edition is also in WASM and the CLI. Every result is a proposal: instruments and schools
differ, so a performer should review it.

## Stradella layouts

`stradella_profile(buttons)` builds the usual left-hand layout for 8, 12, 24, 32, 48, 60,
72, 80, 96 or 120 bass buttons. It returns the `LocatedStandardBassProfile` that the
standard-bass screening and accompaniment APIs already accept. Button IDs are
`<row>:<column>`, such as `bass:C`, `counter:C`, `major:C`, `minor:C`, `seventh:C` and
`dim:C`, and a button position is its column on the line of fifths.

Bass buttons sound in C2–B2 and chord buttons in C3–B3. The seventh and diminished chord
buttons sound three notes, without the fifth. The reach between a bass and a chord button
defaults to five columns. Instruments with the same button count can differ, so use
`build_stradella_profile(first_column, columns, rows)` to describe yours.

## Button notation and fingering

For the actions returned by `arrange_profiled_accompaniment`:

- `annotate_stradella_notation` writes `M`, `m`, `7` or `d` on the first chord button and
  on each change, and a tenuto on counter-bass notes.
- `propose_stradella_fingering` gives each action a finger from 2 to 5, and
  `apply_stradella_fingering` writes them. `FourThree` uses the ring finger on the bass
  and the middle finger on the major chord; `ThreeTwo` uses the middle and index fingers.

With `FourThree` the usual figures are `4 3` for bass and major chord, `4 3 2 3` for an
alternating bass with a major chord and `4 2 3 2` with other chords. The order is the
written order, not the repeated playback order.

## Bellows

`propose_bellows_marks(score, part, options)` estimates air use from duration, dynamic and
the number of reeds in the written register. A stroke lasts eight seconds at mezzo-forte
with one reed by default. It reverses at a rest, barline or slur end where it can, never
inside a slur or tie, and reports bars where no reversal fits. A rest, or an end on a grace
note, closes a slur. It reads repeats and endings once. `apply_bellows_proposal` writes the marks on the first staff of the part.

## Registers

`accordion_register(name, beat)` and `accordion_register_name(mark)` convert between the
twelve common switch names and the written register symbol. `Musette` is three 8' reeds and
`ImitationMusette` is two 8' reeds with the 4' reed.

`apply_accordion_registers(score, events)` is opt-in. It adds the 16' and 4' octaves to the
playback events of a staff with register marks and detunes extra 8' reeds by 12 cents.
Events on staves without marks do not change.

## Solo from any score

`arrange_accordion_solo(score, options)` (also in WASM, and `acorde accordion-solo` in the
CLI) needs no settings:

```bash
acorde accordion-solo quartet.mxl solo.musicxml --level full --bass 96
```

| Level | Right hand | Left hand |
| --- | --- | --- |
| `easy` | The melody | Bass and chord |
| `standard` (default) | One note under the melody | Alternating bass |
| `full` | Two notes and moving lines | The source's own bass (`bass-line`) |

A piece in 3/4 throughout takes `waltz-bass` at every level but `full`, and a single line
takes `alternating-bass` at `full`. The melody is the first staff with lyrics, or the first
that plays in at least half as many bars as the busiest one. All chords and keys are read
as in the edition below.

The notes are beamed by beat and the words of a song are left out, so that they do not
collide with the chord names. `fingering: true` (CLI `--fingering`) writes finger numbers on
both hands.

When the instrument lacks a button, chords lose their inversions, then the accompaniment
becomes a plain pulse, and then the whole piece moves to the nearest playable key
(`transpose_to_fit: false` turns this off). If no key has every button, the piece stays in
its own key and each missing chord is played as the chord on the instrument that shares the
most notes with it, listed in `substitutions`. The result also says which melody staff and
pattern were used and how far the piece moved.

## One call

`arrange_accordion_edition(score, options)` takes a monophonic melody and positioned
chords and returns a marked standard-bass score: accompaniment on the built-in layout for
`bass_buttons`, button notation, fingering, an optional register and bellows marks. It
returns no score when any step fails.

Chords are voiced as players usually play them: no added notes, the third and seventh kept,
and a chord button on the chord's own root where one will do, so a dominant seventh uses the
seventh button and drops the fifth. Sixth, minor and major seventh, half-diminished and
diminished seventh chords combine a bass with a chord button of another root. Every chord
that is not simply its own root's buttons is listed in `voicings`. Leaving out the fifth is
always allowed; leaving out another tone, such as the ninth of a minor ninth, needs
`allow_chord_omissions`. Augmented and suspended chords have no Stradella voicing; see
below. An alternating bass moves to the chord's own fifth, or to the root when
the fifth is the bass. The same JSON is accepted by the WASM export
`arrange_accordion_edition(scoreJson, optionsJson)` and by the CLI:

```bash
acorde accordion-edition melody.musicxml request.json edition.musicxml
```

```json
{
  "pattern": "alternating-bass",
  "bass_buttons": 72,
  "register": "master",
  "selection": {
    "bass_mode": "standard-bass",
    "chords": [
      {"measure_index": 0, "offset_beats": 0, "chord": {"root": "C", "kind": "major"}}
    ]
  }
}
```

Patterns are `bass-pulse`, `alternating-bass`, `offbeat-chords`, `waltz-bass`,
`waltz-alternating-bass`, `march`, `tango`, `habanera` and `bass-line`;
`profiled_accompaniment_capabilities` lists the meters of each. The first three cover 1/4 to
7/4, 2/2, 3/2, 1/8 to 9/8, 12/8, and 2/16 to 7/16, 9/16 and 12/16, so a piece may change
meter from bar to bar. A bass
starts each group: 5 is 3+2, or 2+3 where the melody attacks the third beat and not the
fourth, 7 is 2+2+3 and 8 is 3+3+2. Chords may change between beats. A
pickup bar takes the end of a full bar. The right hand may hold chords.

Augmented and suspended chords have no Stradella chord button. With
`allow_chord_omissions` they are played on the bass alone and listed in `voicings` with an
empty `chord_button_id`.

With `"chords": []` the edition uses the chord symbols written in the melody, or proposes
a progression from the melody when there are none; `chord_source` in the result says
`given`, `written` or `proposed`.

Written chords are never replaced by proposed ones. The left hand rests until the first
written chord, as at a pickup. If the symbols cannot be read into one plan, the result is
`written-chords-unusable`. Proposals follow the top note of double stops and treat a modal
key as the major or minor key on the same tonic.

### Piano, song and ensemble scores

A score with more than one part, staff or voice is reduced to one melody staff (the first
staff of the first part, or `melody: {"part": 1, "staff": 0}`). Without chord symbols the
chords are read from all the notes (`chord_source` is `sounding`): major, minor, dominant
seventh and diminished, at most one a beat. On 16 Bach chorales whose published analyses
match the score, the root agreed at 82% of chords (four more of the first twenty, whose
analyses do not line up with the score, agree under 40%), so a performer should check them.

For a solo, a bar in which the melody staff only rests takes the highest line another
staff plays there (listed in `melody_handoffs`), up to `right_hand_harmony` notes that
other parts strike together with a melody note are added within an octave under it (2 by
default for several staves, 0 turns it off; short and tied notes stay single), and a chord
read with its third, fifth or seventh lowest keeps that bass.

A rest inside a melody bar takes what another staff plays wholly inside it, moved to the
octave nearest the melody. Where the melody holds one note and another staff moves, the
moving line becomes a second voice of the right hand within an octave of the held note
(`right_hand_harmony: 0` turns this off too). The `bass-line` pattern follows the source's
own bass: a bass button wherever the lowest part strikes a new
note, down to sixteenths, and a chord
button on each beat while it holds.

`right_hand_range` (`{"lowest": 53, "highest": 93}`, MIDI numbers) moves notes outside the
keyboard by octaves and lists the bars in `octave_moves`. A reduced score is kept within 48
to 96 without it.

`right_hand_chords` adds up to two chord tones under untied right-hand notes of a half note
or longer. `right_hand_fingering` writes a fingering (1 is the thumb) on the top line for
`right_hand_keyboard`:

| Value | Keyboard | Outside row | Second row | Third row |
| --- | --- | --- | --- | --- |
| `piano` (default) | Piano keys | | | |
| `button-c` | Chromatic buttons, C system | C Eb F# A | C# E G A# | D F G# B |
| `button-b` | Chromatic buttons, B system | B D F G# | C Eb F# A | C# E G A# |

The button rows are [the layouts described here](https://www.accordionwise.com/playing_chromatic_accordion.html);
some B-system charts number the inner rows differently. Button fingering mostly leaves the
thumb free and does not use a fourth or fifth row. Schools differ widely, so treat it as a
starting point.

When the instrument lacks a button the piece needs, `transpositions` lists up to three
semitone shifts, nearest first, at which the accompaniment can be played.

`fingering` may be `four-three` (default) or `three-two`, and `bellows` may set
`max_seconds_per_stroke` and `first_direction`.

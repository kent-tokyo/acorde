# Performance expression

`to_playback_events` keeps bends, slides, glissandi, vibrato and jazz articulations as notation
semantics on each event. `realize_pitch_expressions` turns them into one pitch curve per event,
in cents relative to the event's integer `pitch_midi`. Performance MIDI
(`serialize_performance_midi`, `acorde performance-midi`) and full-SF2 WAV rendering
(`acorde audio-render --full-sf2`) both use it, so a file and a rendered WAV bend the same notes
the same way.

| Mark | Realization |
|---|---|
| Microtone (`microtone_cents`) | Constant offset for the whole note |
| Guitar bend curve | Followed point by point across the sounding duration |
| Slide (`GuitarTechnique::Slide`) | Moves to the next note of the voice during the last 0.12 s (at most half the note) |
| Glissando (typed spanner or legacy flags) | Moves to its end note across the whole note |
| Scoop / plop | Starts 200 cents below / 300 cents above and reaches the pitch within 0.1 s |
| Doit / falloff | Leaves the pitch 500 cents up / 700 cents down during the last 0.2 s |
| Vibrato | ±30 cents at 5.5 Hz |

Glides are clamped to two octaves. Performance MIDI sets an RPN pitch-bend range of 24 semitones
on every melodic channel and samples moving curves every 10 ms. A note whose pitch moves while
another note sounds on its channel is moved to a free channel for its duration, so a bend in one
voice does not detune a held chord.

## Ornaments

`PlaybackRealizationProfile::OrnamentArpeggioV2` (the performance MIDI default and
`audio-render --realize-ornaments`) plays ornaments in the key. The auxiliary note is the next
scale step above or below in the staff's key signature; an accidental written on that step earlier
in the bar stays in force. Trills and shakes alternate at about 14 notes per second, with at least
four attacks. Mordents play three quick notes and turns four, then the main note holds the rest
of its value. `OrnamentArpeggioV1` keeps its earlier chromatic, four-attack figures.

## Guitar techniques

The same profile plays guitar techniques imported from Guitar Pro, MusicXML or MuseScore:

| Mark | Realization |
|---|---|
| Dead note (x notehead on a pitched part) | 40 ms at 30 lower velocity |
| Palm mute (`P.M.`) | At most 0.18 s, 12 lower velocity |
| Let ring | Sounds until the next attack on its string (or its pitch without tablature), at most two beats past its written end |
| Ghost note (parenthesized) | 30 lower velocity |
| Hammer-on / pull-off | The following attack is not picked again: 20 lower velocity |
| Natural harmonic on a tab fret (12, 7, 5, 4, 3 and their octaves) | Sounds the string's harmonic, for example E4 for fret 7 on the A string, when the note is written at its fretted pitch on a staff with a tuning |
| Trill with a named auxiliary (Guitar Pro trill fret) | Alternates with that note instead of the key's next step |
| Tremolo picking, pick strokes, brushes | Tremolo strokes and arpeggiated brushes, as for any instrument |

These are deterministic defaults, not claims about a particular performance practice.

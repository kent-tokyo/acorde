# Test text font

`Tuffy.ttf` is copied from the `fontdb` 0.23.0 test fixtures. Its copyright
holders released it to the public domain; the original notice is in
[`LICENSE.txt`](LICENSE.txt). SHA-256:
`b97cd5005278b24aabb69b8b6ead98860955599558f6e8119483b575a5fdce98`.

The font is used only by font-metrics and measured-print tests. Library callers
supply their own licensed TrueType or OpenType text font.

# Score excerpts

`wolf_die_nacht_piano_m1-2.musicxml` is the piano part of bars 1–2 of Hugo Wolf,
*Eichendorff-Lieder* No. 19 "Die Nacht" (OpenScore Lieder, CC0-1.0, upstream
revision 38c5db51, blob 3c502e93), converted by MuseScore 3.2.3 with
presentation-only elements removed. A cross-staff slur under "zart und
ausdrucksvoll" leaves the direction no horizontal lane.

`cresc_beside_melisma_line.musicxml` is bars 1–4 of Robert Franz, 6 Gesänge
op. 14 No. 6 "Frage nicht" (OpenScore Lieder, CC0-1.0, upstream revision
38c5db51, blob 7df4f609), converted by MuseScore 3.2.3 with page layout and
credits removed. The "cresc." in bar 2 sits beside the melisma line of "Dein,".

`rit_before_next_bars_dynamic.musicxml` is bars 1–26 of Amelia Lehmann, "When
Love is Kind" (OpenScore Lieder, CC0-1.0, upstream revision 38c5db51, blob
c4f79879), converted by MuseScore 3.2.3 with page layout and credits removed.
The piano's "rit:" in bar 25 sits between the staves just before bar 26's
"p dolce".

`cross_staff_gap_marks.musicxml` was written for these tests (no upstream
source). One beamed run of sixteenths starts on the lower staff and rises above
the upper one, with an ottava and a diminuendo hung between the staves: the
pattern of Debussy's Étude "pour les huit doigts", bar 34, where the ottava
label sat on the upper staff's bottom line.

`cross_staff_long_slur.musicxml` was written for these tests (no upstream
source). A slur spans two beamed runs of sixteenths that each start on the lower
staff and climb above the upper one: the shape of the long slur in the same
Debussy bar, which was drawn through the high noteheads.

`dashes_after_words.musicxml` was written for these tests (no upstream
source). "cresc." with a dashed continuation sits under a beamed run that falls
below the staff: the shape of Handel's "Harmonious Blacksmith" variation 5, bar
4, where the dashes ran through the noteheads the word had been moved below.

`dashes_beside_upper_lyrics.musicxml` was written for these tests (no upstream
source). A lower part's "cresc." with a dashed continuation shares its height
with the upper part's lyrics: the shape of Pergolesi's "Quando corpus
morietur", bar 14, where the alto's dashes ran over the soprano's hyphen.

`extender_before_other_voice_syllable.musicxml` was written for these tests (no
upstream source). The second verse's syllable holds over a tie while the staff's
other voice sings the next second-verse syllable: the shape of an OpenScore
Lieder song (lc4999332, bar 5), where the melisma line ran through "the".

`label_under_upper_staff_slur.musicxml` was written for these tests (no
upstream source). A long slur under the upper staff's lower voice sags toward
the lower staff's chord symbols: the shape of Tchaikovsky's "The Seasons" no. 6,
bars 84–85, where the slur ran through a harmony label.

`dynamic_beside_label_between_staves.musicxml` was written for these tests (no
upstream source). A lower-staff "p" written above that staff shares the gap
between the staves with harmony labels at the same beat: the shape of the
continuo part of Pergolesi's "Eja mater fons amoris", bar 6, where the dynamic
and the "i6" label were drawn over each other.

`tie_and_slur_across_tenor_clef_break.musicxml` was written for these tests (no
upstream source). A tie and a slur carried over a system break in a voice
written in the octave-transposing treble clef: the shape of Schütz's "Eins
bitte ich vom Herren", where the continued slur was drawn through the clef's
"8".

`grace_slur_past_principal_stem.musicxml` was written for these tests (no
upstream source). A slur below the notes starts on a grace note and runs past
its principal note, whose stem points down toward the slur: the shape of
Couperin's Concert Royal no. 4, Sarabande, bar 9, where the slur dived several
spaces below the staff to clear that stem from the grace note's head.

`long_movement_title.musicxml` was written for these tests (no upstream
source). A movement title written as a whole sentence: the shape of
Couperin's "Le Parnasse, ou L'Apothéose de Corelli", whose scene
descriptions ran from one edge of the paper to the other.

`bar_number_beside_labelled_system.musicxml` was written for these tests (no
upstream source). Three parts with part abbreviations over several pages: the
layout of Schütz's "Das Blut Jesu Christi", where a system indented for the
abbreviations had its bar number pulled onto the treble clef.

`inner_voice_slur_above_upper_stems.musicxml` was written for these tests (no
upstream source). An inner voice slurred above while the upper voice's stems
also point up: the shape of bar 16 of W. F. Bach's Keyboard Sonata in D major
(Vivace), where the inner slur rose over the upper stems in a spike.

`bar_number_under_figured_bass.musicxml` was written for these tests (no
upstream source). A figured continuo line over several systems: the layout of
Schütz's "Ich beuge meine Knie", where a system's bar number stood on the line
of the figures above it.

`inner_voice_slur_one_end_under_upper_stem.musicxml` was written for these
tests (no upstream source). An inner voice slurred above from a note inside
the upper voice's tied chord to a note where no upper stem stands: the shape
of bar 16 of Grieg's "Valse melancolique", where the slur rose over the chord's
stem in a narrow arch.

`words_level_with_chord_symbol.musicxml` was written for these tests (no
upstream source). A word under the upper staff of a piano system beside an
analysis label over the lower staff, from the same bar, where "cresc." and
"V/VII" read as one word.

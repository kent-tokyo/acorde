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

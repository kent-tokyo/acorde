# Engraving and print parity protocol

This page summarizes how Acorde's print output is compared with Verovio and which gates remain
open. The [full protocol and dated evidence](engraving-parity-history.md) keep the exact inputs,
hashes, commands, and per-score results. The [roadmap](../ROADMAP.md#1-engraving-and-print-verovio-641)
tracks current priorities.

## Current status

With the v114 cohort the print output met all four gates for the first time, and on 2026-12-17 the
maintainer recorded the engraving goal (print output beyond Verovio 6.4.1 under these gates) as met. Rendering speed
and memory, where Verovio still leads (see gate 4 below), are tracked as separate work. The claim rests on one frozen
cohort of 24 inputs and these gates; it is not a measure of human preference.

The v114 cohort (24 inputs: 6 piano, 6 vocal, 6 chamber, 6 part; 2026-12-12) is the first frozen cohort to pass
gates 1-3. It was run once: all 24 inputs rendered in 88 pages against Verovio 6.4.1's 119, none took more pages than
Verovio, no element left the page, no text stood over notation or other text, and every pitched-event audit matched but
one, where the source writes septuplets with rounded durations. The review of all 88 pages found no wrong or omitted mark
and no collision that obstructs reading; it noted two minor points that do not (a bass arpeggio's slur crossing the end
of a wedge in Grieg's op. 38 no. 3, as Verovio's does, and a "cresc." dashed line level with a triplet bracket in
Villa-Lobos's Bachianas Brasileiras no. 4; both were fixed afterwards). Gate 4 evidence was recorded on 2026-12-17 for the frozen candidate (e3be6527). Native/WASM placement agreed on all 24 inputs and 88 pages (maximum coordinate difference 6.1e-6 mm against a 1e-4 tolerance; native pages byte-identical to the evaluated SVGs; [evidence](archive/print-parity-holdout-v114-wasm.json)). The candidate's CI passed the full test suite on macOS, Linux and Windows (runs 48965833895 and 49082581711). On one Linux host (4 vCPU Xeon, Node.js), Acorde's WASM build took a median 2.8 times Verovio's time per input (40.1 s against 6.7 s in total; faster on 1 of 24) and peaked at about 625 MiB against Verovio's 213 MiB ([evidence](archive/print-parity-holdout-v114-benchmark.json)). Gate 4 asks for these measurements, not for a speed or memory lead; speed and memory remain a gap to Verovio. Acorde 3.4.0 was re-measured on 2026-12-23 on the same 24 inputs (18 byte-identical to the
gate 4 ones; the rest were re-exported by another MuseScore 3 build), on a different host: median time ratio 2.42,
21.4 s against 5.3 s in total, and a median peak of 244 MiB against 211 MiB
([evidence](archive/print-parity-v114-benchmark-3.4.0.json)). This is development evidence, not a gate.
Before v114, the reserved cohorts v3 (2026-11-28), v4, v5, v6, v7, v8 (all
2026-11-29), v9, v10 (24 inputs each), v11 (22 inputs), v12, v13, v14 (24 inputs each), v15 (23
inputs; all 2026-11-30), v16 (24 inputs), v17 (21 inputs), v18, v19 (24 inputs each; all
2026-12-01), v20, v21, v22, v23 (24 inputs each, 2026-12-02), v24, v25, v26, v27, v28, v29, v30, v31, v32, v33, v34, v35, v36, v37, v38, v39, v40, v41, v42, v43, v44, v45, v46, v47, v48, v49, v50, v51, v52, v53, v54, v55, v56, v57, v58, v59, v60, v61, v62, v63, v64, v65, v66, v67, v68, v69, v70, v71, v72, v73, v74, v75, v77, v78, v79, v80, v81, v82, v83, v84, v85, v86, v87, v88, v89, v90, v91, v92, v93, v94, v95, v96, v97, v98, v99, v100, v101, v102, v103, v104, v105, v106, v107, v108, v109, v110, v111, v112 and v113 failed their frozen runs and are
now development data. The v113 cohort (24 inputs, 2026-12-12) was run once and failed gate 3. All 24 inputs rendered in 95 pages against Verovio 6.4.1's 119 and none took more pages than Verovio, but in the PDMX Morricone "The Mission" (double bass part) a crescendo starting on the note of the opening "pp" was drawn under the letters, and the "pp" was pushed below the wedge, nearer the next system than its own staff. A wedge starting on a note with a dynamic on the same side now begins after the dynamic, level with it. The v114 cohort is reserved from the same sources. The v112 cohort (24 inputs, 2026-12-12) was run once and failed: the PDMX Weill "Youkali" (chorus) did not render, because it writes a dynamic as the words "m𝒇" with a mathematical bold italic f that no frozen face has. The other 23 inputs rendered in 101 pages against Verovio 6.4.1's 127, none took more pages than Verovio and every pitched-event audit matched. Measured print now sets a styled mathematical letter or digit that no face has as its plain form, so the dynamic reads "mf" and the chorus prints in 3 pages, as Verovio does. The v113 cohort is reserved from the same sources. The v111 cohort (24 inputs, 2026-12-12) was run once and failed: the PDMX "黄河颂" (Yellow River Cantata, voice and piano) did not render, because its simplified Chinese title, credits and lyrics use characters that neither Tuffy nor the IPAGothic fallback has. The other 23 inputs rendered in 48 pages against Verovio 6.4.1's 64, none took more pages than Verovio and every pitched-event audit matched. Measured print now accepts text fonts up to 32 MiB, as CJK collections need, and the v112 protocol passes WenQuanYi Zen Hei after IPAGothic; the song then prints in 6 pages, as Verovio does. The v112 cohort is reserved from the same sources. The v110 cohort (24 inputs, 2026-12-12) was run once and failed gate 3. All 24 inputs rendered in 73 pages against Verovio 6.4.1's 95, none took more pages than Verovio and every pitched-event audit matched, but in the PDMX Lutkin "The Lord bless you and keep you" the piano's "dim. poco a poco e rit.", written under the treble, was set under the bass staff to clear the bass notes while its dashed line stayed between the staves and touched a stem there, on that system and the next. A dashed line now follows its word to the staff the word was set by, on later systems too. The v111 cohort is reserved from the same sources. The v109 cohort (24 inputs, 2026-12-12) was run once and failed: four inputs did not render. Three PDMX scores (Stanford "The Blue Bird", Gossec's Gavotte and a trumpet part of a Chopin prélude) write their composer credit over two lines, and measured print measured the whole credit as one string, line break included. In Nielsen's wind quintet op. 43 a slur running through a system that leaves out the silent staves was placed by the systems' top difference, not by its own staff, so it floated in a gap that grew on every pass until the system was taller than the page. The other 20 inputs rendered in 63 pages against Verovio 6.4.1's 93, none over Verovio, and every pitched-event audit matched. Composer credits now print line by line and a continuing slur or span keeps its own staff's height; the quintet now prints in 49 pages against Verovio's 71. The v110 cohort is reserved from the same sources. The v108 cohort (24 inputs, 2026-12-12) was run once and failed gate 1. All 24 inputs rendered in 85 pages against Verovio 6.4.1's 110, none took more pages than Verovio and every pitched-event audit matched, but the PDMX "Speechless" printed its lyricists "Benj Pasek & Justin Paul" as "Benj Pasek&Justin Paul": the importer trimmed the text on either side of the XML reference. Creators, rights, work and movement titles now keep those spaces. The v109 cohort is reserved from the same sources. The v107 cohort (24 inputs, 2026-12-12) was run once and failed gate 1. All 24 inputs rendered in 118 pages against Verovio 6.4.1's 149, none took more pages than Verovio and every pitched-event audit matched, but in the PDMX Byrd "Teach me, O Lord" the systems the choir sings alone left out the empty organ staves and still drew the organ's brace, a stray curl under the system. A staff connector now joins only the staves a system keeps. The v108 cohort is reserved from the same sources. The v106 cohort (24 inputs, 2026-12-12) was run once and failed: three inputs did not render. Two PDMX scores carry Japanese titles, credits, lyrics or instrument names that the frozen text font cannot set, and in the PDMX Verdi "Coro di Zingari" two seventeen-line libretto blocks over one bar and a text nudged seventy spaces to the source's page foot made a system taller than the page. The 21 rendered inputs took 89 pages against Verovio 6.4.1's 117 and none took more pages than Verovio. Measured print now takes fallback text fonts, and the v107 protocol passes a Japanese face (IPAGothic) with Tuffy. The v105 cohort (24 inputs, 2026-12-12) was run once and failed gate 3. All 24 inputs rendered in 79 pages against Verovio 6.4.1's 100 and none took more pages than Verovio, but in the bongo part of the PDMX "Siboney" each unbeamed sixteenth's flag touched the sixteenth rest after it: the column plan reserved a notehead's width for a flagged note, not its flag. The v106 cohort is reserved from the same sources. The v104 cohort (24 inputs, 2026-12-11) was run once and failed gate 1. All 24 inputs rendered in 88 pages against Verovio 6.4.1's 122 and none took more pages than Verovio, but the PDMX Debussy "Petite pièce" repeats its opening tempo words beside one metronome mark, and Acorde printed the mark with both. The v105 cohort is reserved from the same sources. The v103 cohort (24 inputs, 2026-12-11; vocal, chamber and part from PDMX, kent's choice) was run once and failed gate 3. All 24 inputs rendered in 112 pages against Verovio 6.4.1's 158 and none took more pages than Verovio, but the PDMX part of Lasso's "Matona mia cara" printed neither its composer nor its lyricist: the source names them only in typed credits, and Acorde read composers and lyricists from identification creators alone. The v102 cohort (12 inputs, 2026-12-11; kent chose to run the inputs that remained) was run once
and failed gate 3. All 12 inputs rendered in 36 pages against Verovio 6.4.1's 47 and none took more pages than Verovio,
but in Brahms's "Mein wundes Herz" each slur from a bass note beamed between the staves up to the next treble note was
drawn as a hairline spike. From v103 the vocal, chamber and part inputs come from PDMX, a public-domain MuseScore corpus on Zenodo (kent chose it on 2026-12-11), by the metadata rule in [the v103 selection](../benchmarks/print/parity-holdout-selection-v103.json). The v101 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
90 pages against Verovio 6.4.1's 112 and none took more pages than Verovio, but in Jaëll's "En ramant" the sharp of a low
C sharp touched the syllable under it: the lyric line cleared the notehead, not the accidental below it. The v101 selection
left the OpenScore Lieder songs nearly exhausted: the v102 selection holds 12 inputs (6 piano, 4 vocal, 1 chamber, 1 part).
The v100 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
72 pages against Verovio 6.4.1's 80, but Warlock's "Sweet Content" took 5 pages against 4: its sung bars that change meter
reserved the new time signature and then half the first syllable after it, which may reach back under the signature,
and the song took 13 systems where Verovio sets 12. The v99 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
83 pages against Verovio 6.4.1's 100, but Schoenberg's "Streng ist uns das Glück und Spröde" took 3 pages against 2: a bass
"p" at a sixteenth beamed from the treble down to the bass was cleared past the stem onto the treble note, and its
reservation grew the gap between the piano staves until four bars filled a page. The v98 cohort (24 inputs, 2026-12-11) was run once and failed gate 1. All 24 inputs rendered in
70 pages against Verovio 6.4.1's 87 and none took more pages than Verovio, but in Hensel's "Nachtwanderer" a beam under
the bass staff closed the lane of a bar's first "Ped.", and it was carried two beats on, past the release, under the next
press. The v97 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
71 pages against Verovio 6.4.1's 89 and none took more pages than Verovio, but in Zumsteeg's "Des Kaufmanns Liebeswerbung"
a long lyricist credit ran over the composer's name and off the page. The v96 cohort (24 inputs, 2026-12-11) was run once and failed gate 1. All 24 inputs rendered in
79 pages against Verovio 6.4.1's 99 and none took more pages than Verovio, but Warlock's "Whenas the rye reach to the chin"
marks passages with pedal lines whose sign is hidden, and each was printed with a "Ped.". The v95 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
76 pages against Verovio 6.4.1's 100, but in Faltis's "Heimkehr", a voice in 3/2 over a piano in 9/4, a pedal press late
in a piano bar was placed by the voice's shorter bar and drawn in the next bar beside its own "Ped.". Greger's "O, geh
nicht vorüber" took 2 pages against 1, but Verovio saved that page only by running words together. The v94 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
75 pages against Verovio 6.4.1's 87, but Obradors's "Del cabello más sutil" took 4 pages against 3: each eleven-note run
starts in the left hand and ends in the right inside one tuplet, and it was split into two groups, each with its own "11". The v93 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
71 pages against Verovio 6.4.1's 85 and none took more pages than Verovio, but in Fauré's "C'est l'extase" a piano
triplet's digit stood in the voice's line of words, reading "dorman3". The v92 cohort (24 inputs, 2026-12-11) was run once and failed gate 1. All 24 inputs rendered in
88 pages against Verovio 6.4.1's 104 and none took more pages than Verovio, but Holmès's "Dans les bois" writes white
words (a boxed dot and single dots) as invisible spacers, and they were printed in black. The v91 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
59 pages against Verovio 6.4.1's 66, but Lang's "Rausche, rausche, froher Bach!" took 3 pages against 2: a second voice in
unison under the sung melody was set beside it, and its four-verse bars stayed wider than Verovio's. The v90 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
78 pages against Verovio 6.4.1's 90, but Holmès's "Sérénade d'hiver" took 6 pages against 5: its bass staff changes clef
at every barline, and each change was paid for twice, so systems held two bars where Verovio sets three. The v89 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
99 pages against Verovio 6.4.1's 107, but Stanford's "Sailing at Dawn" (solo, choir and piano) took 22 pages against 15:
every resting choir staff was printed in every system, where Verovio leaves empty staves out after the first. The v88 cohort (24 inputs, 2026-12-11) was run once and failed: 23 inputs rendered in 67
pages against Verovio 6.4.1's 78, but Bach's English Suite no. 1 Allemande did not import, because a voice numbered for
the treble staff was written on the bass staff as that staff's fifth voice. The v87 cohort (24 inputs, 2026-12-11) was run once and failed gate 1. All 24 inputs rendered in
78 pages against Verovio 6.4.1's 95 and none took more pages than Verovio, but in Warlock's "My gostly fader" every
breath mark was drawn as a thin slanting stroke over its note instead of a comma over the staff after it. The v86 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
71 pages against Verovio 6.4.1's 86, but Franz's "Und die Rosen, die prangen" took 3 pages against 2: its verse lines sat
a whole font size under the stem tips and 2.9 spaces apart, so a page held two systems where Verovio's held three. The v85 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
73 pages against Verovio 6.4.1's 87 and none took more pages than Verovio, but in Grandval's "Les clochettes" a first
ending the source never stops ran over every later system to the end of the song, and an ending marked unprinted was
printed. The v84 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
80 pages against Verovio 6.4.1's 85 and none took more pages than Verovio, but in Mahler's "Gieng heut morgen übers
Feld" a staccato under a low note was pushed beneath its syllable, away from the note. The v83 cohort (24 inputs, 2026-12-11) was run once and failed gate 3. All 24 inputs rendered in
55 pages against Verovio 6.4.1's 60, but Butterworth's "The lads in their hundreds" took 6 pages against 4 (a slur
continued on the next system bowed up to fourteen spaces) and Franz's "Waldfahrt" voice part took 2 against 1. The v82 cohort (24 inputs, 2026-12-10) was run once and failed gate 3. All 24 inputs rendered in
81 pages against Verovio 6.4.1's 95, none took more pages than Verovio and the pitch audit was clean, but in Beethoven's
Sonata no. 1/iv the bass staff's opening "p" was lifted through the resting treble staff and drawn over the tempo word. The v81 cohort (24 inputs, 2026-12-10) was run once and failed gate 1. All 24 inputs rendered in
88 pages against Verovio 6.4.1's 111 and none took more pages than Verovio, but every accent was drawn as an upright caret
rather than the horizontal ">" wedge, so it read as a marcato. The v80 cohort (24 inputs, 2026-12-10) was run once and failed gate 3. All 24 inputs rendered in
59 pages against Verovio 6.4.1's 68, none took more pages than Verovio and the pitch audit was clean, but in the violin 2
part of Mozart's K. 464/ii a slur pushed aside by the dynamics under its notes hung below them, detached from its notes,
and in Johanna Kinkel's "Wunsch" the movement title overprinted a long composer credit. The v79 cohort (24 inputs, 2026-12-10) was run once and failed gate 1. All 24 inputs rendered in
68 pages against Verovio 6.4.1's 81 and none took more pages than Verovio, but in Marie Jaëll's "La mer" the piano's
lower staff turns to bass clef in bar 22 and the upper staff's notes that cross to it there were drawn in the treble
clef it had before, so they read as other pitches. The v78 cohort (2026-12-10) failed gate 3. All 24 inputs rendered in
100 pages against Verovio 6.4.1's 118 and none took more pages than Verovio, but in Josephine Lang's "Namenlos" a tie
from a cross-staff note in the piano's lower staff to its upper staff reserved its ink on one staff, which widened the gap
it spans until the last system's piano staves stood several times their normal distance apart. The v77 cohort
(2026-12-09) failed on Debussy's "Rondel", which lost its dedication ("A Madame S. Bardac"), an untyped first-page
credit above the title that Verovio prints. The v75 cohort failed the same
way: two Chopin mazurkas lost their untyped title credits, one printed its part ids as staff labels, and a song lost its
lyricist. From v75 a page that Verovio saves only through collisions in its own rendering, confirmed in per-page review,
does not count against Acorde (kent, 2026-12-05); every other input over Verovio's page count still fails gate 3.
The v76 selection was void and never run: every OpenScore Lieder collection had been used, so it found only 2 of
6 vocal inputs and the fetch step refused it before any source was opened. From v77 one Lieder song is one work: songs
no cohort selected are eligible even when their collection was used (kent, 2026-12-06), while collections opened before
v20 stay excluded whole.
See [the v114 protocol](../benchmarks/print/parity-holdout-protocol-v114.json) and
[its evaluation](archive/print-parity-holdout-v114-evaluation.json); earlier failed runs are in
[v113](archive/print-parity-holdout-v113-evaluation.json),
[v112](archive/print-parity-holdout-v112-evaluation.json),
[v111](archive/print-parity-holdout-v111-evaluation.json),
[v110](archive/print-parity-holdout-v110-evaluation.json),
[v109](archive/print-parity-holdout-v109-evaluation.json),
[v108](archive/print-parity-holdout-v108-evaluation.json),
[v107](archive/print-parity-holdout-v107-evaluation.json),
[v106](archive/print-parity-holdout-v106-evaluation.json),
[v105](archive/print-parity-holdout-v105-evaluation.json),
[v104](archive/print-parity-holdout-v104-evaluation.json),
[v103](archive/print-parity-holdout-v103-evaluation.json),
[v102](archive/print-parity-holdout-v102-evaluation.json),
[v101](archive/print-parity-holdout-v101-evaluation.json),
[v100](archive/print-parity-holdout-v100-evaluation.json),
[v99](archive/print-parity-holdout-v99-evaluation.json),
[v98](archive/print-parity-holdout-v98-evaluation.json),
[v97](archive/print-parity-holdout-v97-evaluation.json),
[v96](archive/print-parity-holdout-v96-evaluation.json),
[v95](archive/print-parity-holdout-v95-evaluation.json),
[v94](archive/print-parity-holdout-v94-evaluation.json),
[v93](archive/print-parity-holdout-v93-evaluation.json),
[v92](archive/print-parity-holdout-v92-evaluation.json),
[v91](archive/print-parity-holdout-v91-evaluation.json),
[v90](archive/print-parity-holdout-v90-evaluation.json),
[v89](archive/print-parity-holdout-v89-evaluation.json),
[v88](archive/print-parity-holdout-v88-evaluation.json),
[v87](archive/print-parity-holdout-v87-evaluation.json),
[v86](archive/print-parity-holdout-v86-evaluation.json),
[v85](archive/print-parity-holdout-v85-evaluation.json),
[v84](archive/print-parity-holdout-v84-evaluation.json),
[v83](archive/print-parity-holdout-v83-evaluation.json),
[v82](archive/print-parity-holdout-v82-evaluation.json),
[v81](archive/print-parity-holdout-v81-evaluation.json),
[v80](archive/print-parity-holdout-v80-evaluation.json),
[v79](archive/print-parity-holdout-v79-evaluation.json),
[v78](archive/print-parity-holdout-v78-evaluation.json),
[v77](archive/print-parity-holdout-v77-evaluation.json),
[v75](archive/print-parity-holdout-v75-evaluation.json),
[v74](archive/print-parity-holdout-v74-evaluation.json),
[v73](archive/print-parity-holdout-v73-evaluation.json),
[v72](archive/print-parity-holdout-v72-evaluation.json),
[v71](archive/print-parity-holdout-v71-evaluation.json),
[v70](archive/print-parity-holdout-v70-evaluation.json),
[v69](archive/print-parity-holdout-v69-evaluation.json),
[v68](archive/print-parity-holdout-v68-evaluation.json),
[v67](archive/print-parity-holdout-v67-evaluation.json),
[v66](archive/print-parity-holdout-v66-evaluation.json),
[v65](archive/print-parity-holdout-v65-evaluation.json),
[v64](archive/print-parity-holdout-v64-evaluation.json),
[v63](archive/print-parity-holdout-v63-evaluation.json),
[v62](archive/print-parity-holdout-v62-evaluation.json),
[v61](archive/print-parity-holdout-v61-evaluation.json),
[v60](archive/print-parity-holdout-v60-evaluation.json),
[v59](archive/print-parity-holdout-v59-evaluation.json),
[v58](archive/print-parity-holdout-v58-evaluation.json),
[v57](archive/print-parity-holdout-v57-evaluation.json),
[v56](archive/print-parity-holdout-v56-evaluation.json),
[v55](archive/print-parity-holdout-v55-evaluation.json),
[v54](archive/print-parity-holdout-v54-evaluation.json),
[v53](archive/print-parity-holdout-v53-evaluation.json),
[v52](archive/print-parity-holdout-v52-evaluation.json),
[v51](archive/print-parity-holdout-v51-evaluation.json),
[v50](archive/print-parity-holdout-v50-evaluation.json),
[v49](archive/print-parity-holdout-v49-evaluation.json),
[v48](archive/print-parity-holdout-v48-evaluation.json),
[v47](archive/print-parity-holdout-v47-evaluation.json),
[v46](archive/print-parity-holdout-v46-evaluation.json),
[v45](archive/print-parity-holdout-v45-evaluation.json),
[v44](archive/print-parity-holdout-v44-evaluation.json),
[v43](archive/print-parity-holdout-v43-evaluation.json),
[v42](archive/print-parity-holdout-v42-evaluation.json),
[v41](archive/print-parity-holdout-v41-evaluation.json),
[v40](archive/print-parity-holdout-v40-evaluation.json),
[v39](archive/print-parity-holdout-v39-evaluation.json),
[v38](archive/print-parity-holdout-v38-evaluation.json),
[v37](archive/print-parity-holdout-v37-evaluation.json),
[v36](archive/print-parity-holdout-v36-evaluation.json),
[v35](archive/print-parity-holdout-v35-evaluation.json),
[v34](archive/print-parity-holdout-v34-evaluation.json),
[v33](archive/print-parity-holdout-v33-evaluation.json),
[v32](archive/print-parity-holdout-v32-evaluation.json),
[v31](archive/print-parity-holdout-v31-evaluation.json),
[v30](archive/print-parity-holdout-v30-evaluation.json),
[v29](archive/print-parity-holdout-v29-evaluation.json),
[v28](archive/print-parity-holdout-v28-evaluation.json),
[v27](archive/print-parity-holdout-v27-evaluation.json),
[v26](archive/print-parity-holdout-v26-evaluation.json),
[v25](archive/print-parity-holdout-v25-evaluation.json),
[v24](archive/print-parity-holdout-v24-evaluation.json),
[v23](archive/print-parity-holdout-v23-evaluation.json),
[v22](archive/print-parity-holdout-v22-evaluation.json),
[v21](archive/print-parity-holdout-v21-evaluation.json),
[v20](archive/print-parity-holdout-v20-evaluation.json),
[v19](archive/print-parity-holdout-v19-evaluation.json),
[v18](archive/print-parity-holdout-v18-evaluation.json),
[v17](archive/print-parity-holdout-v17-evaluation.json),
[v16](archive/print-parity-holdout-v16-evaluation.json),
[v15](archive/print-parity-holdout-v15-evaluation.json),
[v14](archive/print-parity-holdout-v14-evaluation.json),
[v13](archive/print-parity-holdout-v13-evaluation.json),
[v12](archive/print-parity-holdout-v12-evaluation.json),
[v11](archive/print-parity-holdout-v11-evaluation.json),
[v10](archive/print-parity-holdout-v10-evaluation.json),
[v9](archive/print-parity-holdout-v9-evaluation.json), [v8](archive/print-parity-holdout-v8-evaluation.json),
[v7](archive/print-parity-holdout-v7-evaluation.json), [v6](archive/print-parity-holdout-v6-evaluation.json),
[v5](archive/print-parity-holdout-v5-evaluation.json) and [v4](archive/print-parity-holdout-v4-evaluation.json).
Following the user's 2026-11-15 instruction ([#390](https://github.com/kent-tokyo/acorde/issues/390)),
the implementing assistant reviews every page at print size. That review is not independent
evidence. Page count alone is not a quality score.

## How a comparison is run

- **Inputs.** Development uses the ten licensed inputs of the
  [6.4.1 comparison](archive/print-corpus-verovio-6-4-1.md) and the retired 24-input cohort.
  Reserved inputs are pinned by upstream revision and Git blob, prepared without Acorde, and
  frozen before algorithm changes. See [Fixed inputs and boundaries](engraving-parity-history.md#fixed-inputs-and-boundaries).
- **Paper and sizes.** A4 portrait with 14 mm horizontal and 16 mm vertical margins, a separate
  Letter check, a matched 1.8 mm staff space, and the public default configuration evaluated on
  its own. Typography floors are 4.05 mm for lyrics, 3.24 mm for expression/tempo text and chord
  names, and 2.7 mm for measure and ending numbers. See
  [Physical comparison and success conditions](engraving-parity-history.md#physical-comparison-and-success-conditions).
- **Order of work.** Measured text and glyph bounds, measured system breaks, per-system collision
  resolution before pagination, shared SVG/PDF placement, then default and matched-size development
  runs before a frozen reserved evaluation. See [Implementation sequence](engraving-parity-history.md#implementation-sequence).

## Gates still to pass

1. **Notation correctness.** No unexplained omitted or wrong essential marks, wrong pitch/voice
   association, page-edge clipping, or confirmed reading-obstructing collisions on any input.
2. **Legibility.** Requested staff space and typography floors hold without hiding marks, with no
   unexplained near-empty final pages or excessive inter-system stretching.
3. **Assistant review.** Per score and page, no unresolved material Acorde disadvantage in source
   fidelity, spacing, typography, collisions, or page use.
   An input that takes more pages than Verovio is such a disadvantage, unless the review confirms
   that Verovio saved the page only through collisions in its own rendering (from v75; kent,
   2026-12-05).
4. **Generalization and reproducibility.** Each of the four input groups passes on a frozen reserved
   cohort, with native/WASM placement agreement, macOS/Linux/Windows tests, and same-host
   performance and memory measurements.

The full wording of each gate is in [the protocol](engraving-parity-history.md#physical-comparison-and-success-conditions).

## Evidence index

### 2026-11-21 integration checkpoint and follow-ups

Start with the [checkpoint itself](engraving-parity-history.md#2026-11-21-integration-checkpoint). Follow-up
observations by topic:

| Topic | Records |
| --- | --- |
| Page layout and balancing | [Aloha Oe page review, articulation-reflow candidate](engraving-parity-history.md#aloha-oe-page-review-articulation-reflow-candidate), [Balancing a one-system final page](engraving-parity-history.md#balancing-a-one-system-final-page), [One-shot staff-gap relaxation](engraving-parity-history.md#one-shot-staff-gap-relaxation), [Page balancing with explicit breaks](engraving-parity-history.md#page-balancing-with-explicit-breaks), [MusicXML print break boundaries](engraving-parity-history.md#musicxml-print-break-boundaries), [Reuse of measured row geometry](engraving-parity-history.md#reuse-of-measured-row-geometry) |
| Part names, labels and groups | [Part-name sizing experiment](engraving-parity-history.md#part-name-sizing-experiment), [Opening-system label inset](engraving-parity-history.md#opening-system-label-inset), [Page-start label insets](engraving-parity-history.md#page-start-label-insets), [First-page title credits](engraving-parity-history.md#first-page-title-credits), [Hidden part names and symbol-free groups](engraving-parity-history.md#hidden-part-names-and-symbol-free-groups), [MusicXML multistaff part symbols](engraving-parity-history.md#musicxml-multistaff-part-symbols), [Grouped barlines](engraving-parity-history.md#grouped-barlines), [Harpsichord grand-staff brace and page review](engraving-parity-history.md#harpsichord-grand-staff-brace-and-page-review), [Part-name margins and lyric/beam clearance](engraving-parity-history.md#part-name-margins-and-lyricbeam-clearance) |
| Text, directions and rehearsal marks | [Text clearance from spanning barlines](engraving-parity-history.md#text-clearance-from-spanning-barlines), [MusicXML rectangular text enclosures](engraving-parity-history.md#musicxml-rectangular-text-enclosures), [Boxed direction and owning measure](engraving-parity-history.md#boxed-direction-and-owning-measure), [Default rehearsal-mark enclosure](engraving-parity-history.md#default-rehearsal-mark-enclosure), [Multiple rehearsal directions in one measure](engraving-parity-history.md#multiple-rehearsal-directions-in-one-measure), [Rehearsal text components inside a direction](engraving-parity-history.md#rehearsal-text-components-inside-a-direction), [Rerender after rehearsal import changes](engraving-parity-history.md#rerender-after-rehearsal-import-changes), [Staff ownership of written directions](engraving-parity-history.md#staff-ownership-of-written-directions), [Outlined text in collision screening](engraving-parity-history.md#outlined-text-in-collision-screening) |
| Lyrics | [Lyric alignment under voice displacement](engraving-parity-history.md#lyric-alignment-under-voice-displacement), [Lyric-side data preservation](engraving-parity-history.md#lyric-side-data-preservation), [Above-staff lyrics in measured print](engraving-parity-history.md#above-staff-lyrics-in-measured-print), [Cross-staff lyric continuation checkpoint](engraving-parity-history.md#cross-staff-lyric-continuation-checkpoint), [Lyric extenders that change staff within a system](engraving-parity-history.md#lyric-extenders-that-change-staff-within-a-system) |
| Voices and ties | [Displaced voice spacing](engraving-parity-history.md#displaced-voice-spacing), [Tie starts at system breaks and voice changes](engraving-parity-history.md#tie-starts-at-system-breaks-and-voice-changes), [Voice-changing ties when the source voice rests](engraving-parity-history.md#voice-changing-ties-when-the-source-voice-rests), [Ties after a voice ends](engraving-parity-history.md#ties-after-a-voice-ends) |
| Test infrastructure | [Page-fragment parsing and default tests](engraving-parity-history.md#page-fragment-parsing-and-default-tests) |

### Earlier candidates

- [Baseline observations](engraving-parity-history.md#baseline-observations)
- [2026-11-15, candidate v18](engraving-parity-history.md#development-progress-2026-11-15-candidate-v18)
- [Candidate v41: retired-cohort development rerun](engraving-parity-history.md#retired-cohort-development-rerun-candidate-v41)
- [Candidate v47: authored dynamic placement and integrated checks](engraving-parity-history.md#authored-dynamic-placement-and-integrated-checks-candidate-v47)
- [Candidates v47–v49: equal-size rerun and hidden notation repairs](engraving-parity-history.md#equal-size-rerun-and-hidden-notation-repairs-candidates-v47v49)
- [Post-v49: Gossec page correction under review](engraving-parity-history.md#gossec-page-correction-under-review-post-v49-working-candidate)
- [After 0bf6a641: numbered-wedge development check](engraving-parity-history.md#numbered-wedge-development-check-after-0bf6a641)

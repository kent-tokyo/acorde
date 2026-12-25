# Engraving and print parity protocol

## 2026-11-21 integration checkpoint

The measured-print branch was merged with main at `9fdfff1d`. Workspace
all-feature `cargo check --offline`, formatting, and the 264 IO round-trip
tests passed. The 24 retired development sources were fetched again with their
pinned Git blob identities and independently prepared as MusicXML. They remain
development data; the final reserved cohort has not been evaluated here.

The integrated debug `print_mxl` example rendered `chamber-sq14387632` on
28 A4 pages with measured print, an eight-measure limit and Tuffy. The shared
MusicXML SHA-256 is `924ce674731e2c15c613019051b3a7a6a8612ec3b86efffe824d936d5494f21f`,
the binary SHA-256 is `2bd10482d9c4abe7ce3164a9f0e84b1343838697d5d221059fab562cdc0702cd`,
and the PDF SHA-256 is `3431b3bca3fc627478e5ad031d7ed95b75eeee45781c99ffdaadc2a1806d4ec9`.
The fourth part's source measure 324 contains `p` two beats into a sustained
note. SVG measure ownership places that mark in the following measure, index
325; no dynamic was found in index 324. A separate `pp` in measure index 71
is also absent in the SVG ownership screen. This reproduces the timing defect
on the integrated revision. It requires a score-time representation and
round-trip, rendering, and playback checks. The screen alone does not verify
the other marks or the complete PDF.

The subsequent timed-dynamic development build records directions between note
onsets in the staff-local measure, exports their offsets, and applies them to
following playback events. The SVG ownership screen now locates one dynamic in
each of part 4's measure indices 71 and 324, with none in 325. On the rasterized
page 22 the assistant observed the `p` below the sustained cello note, within
the source measure. The new PDF SHA-256 is
`43c8f7bedf8ac3175bdc184dd3fa2109c3550deea41ae01a9fa178cc0d114b23`;
the debug example SHA-256 is
`993f1d83897683ffdcecaf6a27f1547861c14a70a253a728654d811d716fa88a`.
IO round-trip tests (264), dynamic-offset tests (6), measured-print tests (23),
and focused timed-dynamic command/playback tests passed. This is a single-score
development check, not the full-corpus or comparative page review.

Follow-up work preserves coincident imported directions instead of replacing
one with another, and retains timed dynamics in score-fragment attributes.
Focused round-trip and fragment tests cover those cases. Measured page margins
also reserve dynamic space and reject non-finite or negative timed positions.
The full IO round-trip suite (264) and measured-print suite (23) passed after
these changes. The PDF hashes above identify the preceding build; this later
source has not yet been rerendered for the 24-input comparison.

The [subsequent 24-input development rendering](archive/print-parity-development-20261121.json)
used the same prepared MusicXML for both engines. All 24 inputs produced output:
213 Acorde pages and 179 Verovio pages. This is a page inventory, not a visual
or notation correctness pass. For `vocal-lc6302395`, the outputs have 13 and
8 pages respectively. The assistant compared the first pages at matched page
width: Acorde has two systems and a large lower-page blank area, while Verovio
has three. Acorde's second system contains a long hairpin near the piano's
upper staff and additional crowding around the middle staves. Full source and
page review, collision classification, Letter, defaults, WASM and performance
checks remain pending. The source diff and output hashes in the receipt identify
the tested build; the preparation log separately records MuseScore export exits.

The [automated screen](archive/print-parity-screen-20261121.json) found no
Acorde page-edge, text/notation, text/text, lyric/staff, dynamic/staff or
text/curve candidates across the 24 inputs under that detector. It counted
926 elements outside the nominal page margins; these require classification.
The full candidate-level report remains in the local evaluation directory and
its SHA-256 is recorded in the summary. A zero count is not a visual pass.

The 13/8 vocal comparison above preserves the source's staff-size instructions.
Screening measured Verovio's smallest staff at 1.26 mm and Acorde's at 1.8 mm,
so those page counts do not compare equal staff sizes. A separate shared input
normalizes the authored staff-size to 100%, preserving the rest of the parsed
MusicXML. Its [receipt](archive/print-parity-vocal-equal-20261121.json) records
the hashes and measurements. Both outputs then measure approximately 1.8 mm
on every staff; Acorde uses 13 pages and Verovio 11. The two-page difference
and authored-size behavior remain open for review.

The [ten-input development screen](archive/print-parity-fixed-ten-20261121.json)
rendered 16 pages per engine. Six MSCZ-to-MusicXML MuseScore exports exited with
the known teardown crash after writing output; those inputs need independent source
fidelity review. The screen found one Acorde text/curve candidate: in OMR-1003,
`'No!'` overlapped the lower staff's staccato. The assistant confirmed it in the
PDF. Measured reflow now reserves articulation ink against adjacent staffs, and
the new fixture regression checks the lyric and articulation ink bounds. The
rerendered PDF (`734610528408f25226fe61c08b6a342ccf8f689066dc8051bc6d3279dd23a78b`)
no longer has that candidate; the assistant inspected the page. The full
measured-print suite passed 24 tests.

After this change the [24-input rerender](archive/print-parity-development-reflow-20261121.json)
completed for both engines, with 214 Acorde and 179 Verovio pages. The
[automated screen](archive/print-parity-screen-reflow-20261121.json) found no
Acorde page-edge or selected collision candidates; 931 marks fell outside the
nominal margins and require classification. One quartet increased from 18 to
19 Acorde pages. Comparing its before/after page 3 shows the same first two
systems with more space above the cello on the second system; the third system
moved to the next page. The page count increase is recorded for further review,
as are other layouts and all source fidelity checks.

The [34-input import inventory](archive/print-parity-event-audit-20261121.json)
compares shared MusicXML to the release CLI's score JSON by written onset,
duration, voice, staff, pitch spelling, grace/cue/visibility and ties. The raw
pitched inventory matches 33 inputs; OMR-1036 adds 38 model events because the
audit excludes source `<unpitched>` percussion. A second inventory using their
display-step and display-octave matches all 119 events in that input. Across all
34 inputs it matches 43,769 pitched or unpitched display events. This does not
establish percussion sounding pitch, rest or direction correctness, source-to-
MusicXML export fidelity, or final SVG/PDF visibility.

### Aloha Oe page review, articulation-reflow candidate

The assistant inspected all three Acorde PDF pages at 110 dpi and all three
Verovio SVG pages fitted to the same page width. The shared MusicXML SHA-256 is
`9e79bc1ed711b586f0b3ab4535544b3d77d9f0633c26c7eb395d4e3671e6d921`.
The screen counted 646 noteheads, 146 lyric syllables, five slurs and two ties
in Acorde, matching the shared MusicXML inventory for those categories. That
count and this page review are not a note-by-note original-source audit.

- Page 1: the previously observed lyric/staff collision is not apparent in
  this candidate. Acorde keeps Women and Men rest staves in the second system;
  Verovio hides them and fits a third system on the page.
- Page 2: Acorde has two systems and keeps the solo staff above the chorus after
  the chorus begins. Verovio uses two systems and hides the solo staff in its
  second system. The displayed lyric lines are readable in both at this scale.
- Page 3: Acorde uses two full-width systems. Verovio has one short final system,
  leaving substantially more blank space. Its earlier systems contain more bars,
  so this page is not a like-for-like density comparison.

The Acorde raster hashes in page order are
`0f718aa7ccb3b081699ee5c41c646740dc70f7debc9c9da95384e527175380a2`,
`6200fb3496a038265d6269f6ab985e0ab2d7fd627ae0b489fa5b4c751362d230`,
`14ddc2693495a1588cb150673b48b0efdd115b5b6bbfa22c80ee91de074ff790`.
The Verovio raster hashes are
`77c681828d74bda141321f479d510b66ec006b4e8b92a1e9ef760d579fbfee94`,
`d6e938dc4fdcd129cad9b87f6a2280e387cf40397bd1321d0b44a7cae9f96857`,
`3f79764c7b373e2314900a37ba039f3f585035812e0a46bb6b4454ce8aed7f5c`.
This is a single non-independent assistant review of the earlier candidate;
other input pages and the latest build remain to be reviewed.

After the articulation reflow, the [fixed ten rerender and screen](archive/print-parity-fixed-ten-reflow-20261121.json)
also completed for both engines. Source-to-SVG count discrepancies were examined
as candidates: the 28 hidden staccatos in `part-sq27449398` must remain hidden;
the Quilter MusicXML contains two wedge starts with no stops and both engines
omit them, while Acorde reports an unterminated hairpin. In `chamber-sq7551068`,
part 4, physical measure index 192 (source number 100), one `<dynamics>` group
contains `<p/>`, `other-dynamics` text `Das zweite mal`, and `<pp/>`. Acorde
printed the latter two components but lost the first in that candidate. An
intermediate parser revision reported `musicxml.multiple-dynamics-in-direction`
for this loss; that warning was superseded by the group preservation below.

The follow-up implementation preserves that dynamics group as ordered components
and serializes it back to MusicXML. In a rerender of the same source (SHA-256
`de11bdad52c1a6fc6cec1389ea5dda7a1204cb8c323208abbb90332637a7593d`),
the assistant inspected page 16 and observed `p Das zweite mal pp` below the
cello staff in source order. The PDF SHA-256 is
`ca8e7668163fc40dd612fc5ba1dfb7a28b8cb6ebc7877319e9eff6afa68a1f0c`;
the release example SHA-256 is
`5ef42614a885acdad06485a61ac420f33e433e460e0bd0889c45c04ba1061568`.
The first dynamic and the `pp` in this composite are currently drawn with text
outlines. The rendering still needs comparison of music-glyph styling and
spacing against the source. Playback retains the previous last-mark behavior;
it does not interpret `second time` as repeat-specific playback. Eight offset
and grouping tests, 264 IO round-trip tests, 25 measured-print tests and focused
library Clippy passed. The 34-input results above predate this group change.

The subsequent [24-input](archive/print-parity-development-composite-20261121.json)
and [ten-input](archive/print-parity-fixed-ten-composite-20261121.json) renders
completed in both engines after composite directions and cutaway visibility
changes. The 24 inputs used 212 Acorde pages and 179 Verovio pages; the ten
used 16 pages each. The [automatic screen](archive/print-parity-screen-composite-20261121.json)
found zero Acorde page-edge, text/notation, text/text, lyric/staff,
dynamic/staff or text/curve candidates across these inputs. It recorded 921
and 63 elements beyond nominal margins in the two sets, respectively. This is
not a substitute for classifying those elements or inspecting all pages.
An authored cutaway staff now remains visible for a timed dynamic or visible
pedal over rests, with native SVG and measured-print regression tests.

The [margin audit](archive/print-parity-margin-audit-20261121.json), produced by
[`audit_print_margins.py`](../scripts/audit_print_margins.py) with page hashes
checked, classifies the 984 prior Acorde margin candidates as 750 part labels,
228 page numbers, five titles and one volta line. These labels and page numbers
are deliberately placed in the nominal page margins. The leftmost part-label
ink is 3.04 mm from the paper edge and some long names are small; real printer
hardware and physical readability remain to be checked.

The single notation candidate was a continued volta on page 15 of
`chamber-sq8437358`, with its top line at 13.93 mm against a 16 mm top margin.
Measured preflight now reserves each continuation's actual top extent. The
rerendered score retained 16 pages, and the screen counted 80 margin elements
instead of 81, with zero page-edge or selected text collisions. The PDF SHA-256
is `759c73c0171c22c2cc567f97c10871f243f29c219b0f4e94c0a3e89cf0a6bce8`.
A multi-page regression checks every volta against the top margin; the test
failed without the reservation and passes with it. The latest 34-input output
has not yet been regenerated after this change.

The subsequent [24-input](archive/print-parity-development-volta-20261121.json)
and [ten-input](archive/print-parity-fixed-ten-volta-20261121.json) renders
completed in both engines. In the [repeat margin audit](archive/print-parity-margin-volta-20261121.json),
the 983 remaining candidates are all part labels (750), page numbers (228),
or titles (5). The part-label size and printer-edge clearance concerns above
remain unresolved. This is a margin classification, not a complete legibility
or collision audit of the new output.

### Part-name sizing experiment

The measured path now reserves the minimum extra left inset needed for the
widest unbreakable word at 2.7 mm, wraps names at word boundaries, and retains
the existing 3 mm paper-edge clearance. It reserves no extra space for short
names that already fit, or when part names are disabled. An automated test
checks `Violoncello` size and ink position and confirms `Piano` needs no inset.
The [24-input](archive/print-parity-development-labelfit-20261121.json) and
[ten-input](archive/print-parity-fixed-ten-labelfit-20261121.json) renders
all completed. The [margin audit](archive/print-parity-margin-labelfit-20261121.json)
measured the 759 part-label candidates outside nominal margins at a minimum
font size of 2.75 mm and a minimum ink-to-paper-edge distance of 3.06 mm.

This is not yet a satisfactory final layout. The 24-input Acorde total rose
from 212 to 218 pages: five inputs changed page counts, including
`piano-wq117n11` from one page to two. Its second page contains one system
and substantial blank space, observed in raster SHA-256
`f693e9273d6569242a9fe4869ee1b32492b7a6dfcd8e6069f98529943cd1ff35`.
The name lane is currently reserved on every system even though labels appear
only on each page's first system. Variable system widths and per-page label
requirements need further work before accepting this candidate. Actual printer
clearance also remains unverified.

### Opening-system label inset

The measured path now measures full and repeated names separately. When the
full name is wider than its abbreviation, only the opening system receives
the additional inset; later systems retain their width. The measured output
reports `first_system_inset_mm`, and collision preflight uses that inset as
the opening row's left boundary. This is still a partial solution: the widest
repeated name or fallback full name reserves space on *all* systems, rather
than just the first system on each page.

The [24-input rerender](archive/print-parity-development-first-row-20261121.json)
and [fixed-ten rerender](archive/print-parity-fixed-ten-first-row-20261121.json)
completed in both engines, using the same prepared inputs as the previous
experiment. The Acorde development total decreased from 218 to 217 pages;
`piano-wq117n11` returned from two pages to one with four systems. Its PDF
SHA-256 is `2e5b30676395daa104d91cf8293542b94dc2874702c419193c5b92d1d0aaff6d`.
The assistant reviewed its full page raster: the full name is on the opening
system and later systems start farther left, with no empty second page. This
is not a note-by-note original comparison. The other 23 development inputs
had unchanged page counts relative to the previous experiment. Relative to
the 212-page pre-label-reservation baseline, four chamber inputs still add
five pages in total.

The [margin audit](archive/print-parity-margin-first-row-20261121.json)
recorded 1,008 candidates across the 34 inputs: 770 part labels, 233 page
numbers, and five titles. Among the labels outside the nominal margins, the
minimum measured font size was 2.75 mm and the minimum ink-to-paper-edge
clearance was 3.06 mm. This is not a general collision audit, a full visual
review, or proof of printer clearance. The development inputs remain unsuitable
as a final unseen acceptance set.

### Page-start label insets

The next candidate reserves the full or repeated name only on each page's
first system. It discovers page starts after pagination and repeats system
breaking with the necessary insets. Previously observed starts remain reserved
in the solver, so the set grows monotonically and terminates even when page
boundaries move; stale starts can conservatively constrain later layouts.
`MeasuredPrintOutput.system_insets_mm` records the applied system offsets.
Cross-system ties, slurs, directions and tablature connections use the actual
edges of their respective systems. Regression tests cover a multipage score
and continuation ties and slurs on systems with different left edges.

Both engines rendered all [24 development inputs](archive/print-parity-development-page-insets-20261121.json)
and all [ten fixed inputs](archive/print-parity-fixed-ten-page-insets-20261121.json).
Acorde's development total decreased from 217 to 214 pages; compared with the
212-page baseline before label sizing, `chamber-sq7551068` and
`chamber-sq8812200` each remain one page longer. The 34-input
[margin audit](archive/print-parity-margin-page-insets-20261121.json) found
993 candidates: 758 part labels, 230 page numbers and five titles. The measured
labels outside nominal margins had a minimum size of 2.75 mm and minimum
paper-edge distance of 3.06 mm. The assistant inspected page 2 of
`chamber-sq8812200` (raster SHA-256
`44d985cf6086115db110daee321868a03d0be8a8649ebffc793874db1436a9ef`):
only its first system has the additional name inset. This is not a complete
visual or source-fidelity review, and physical printer clearance remains
unverified. The render report records the candidate source diff at render time;
a subsequently added regression test does not alter the rendering code.

### Balancing a one-system final page

The final page of `chamber-sq8812200` in the preceding default run had one
system. An experiment removing the initial two-sided timed-dynamic margin
reservation retained the 36-page and 20-page results for the two chamber
inputs and was reverted; the changed ink positions were not otherwise
validated. With the existing opt-in `FinalPagePolicy::Balance`, the 36-page
input also ended with one system. Its measured final-page heights showed
that a chain of legal boundary shifts could move a system onto the final page.

For measured layouts using `Balance`, pagination now tries that chain when
the last page has one system. It commits the chain only if the recipient pages
all fit their available heights and the chain ends at a page with a spare
system. Otherwise it retains the previous result. The default
`AllowSingleSystem` policy is unchanged; this does not remove the one-system
final page in the default run or prove a general solution for every possible
partition. Layout tests cover a feasible multi-page chain and an infeasible
move.

A same-input A4 trial with `Balance` retained 36 pages and changed the last
four page system counts from 3, 2, 2, 1 to 2, 2, 2, 2. Input MusicXML SHA-256
`9c1a19ede6f1eba3bb12760aa4f5f3639d677c84f4eeb52e7a745ed5b79bf3ad`,
configuration SHA-256
`7dbd1fa0544b38656baa3fa541d69aba37f7fee979826b266c2776fe0d0743e3`,
PDF SHA-256
`9c5f4c588d6643b66ccba82969f59ebf7d3b2749b68492153e21a97dc62e6d29`.
The assistant inspected the final-page raster SHA-256
`e011038c5f6ea5707428d14197333e1eed769183653bcfb568dcf9e146aa7867`:
it contains two systems, with no apparent overlap between them. The `pizz.`
mark near the second system's opening barline appears to touch the line; a
similar placement is visible in the earlier default rendering, but exact ink
bounds and original-source intent have not yet been assessed. This one-page
review is not a corpus-wide or original-to-output fidelity audit.

### Text clearance from spanning barlines

The apparent contact on the final page was confirmed at 300 dpi: the dot of
viola `pizz.` at measure 637 crossed the system barline. The independent MXL
source contains that text above the viola with `relative-x="-60.00"` and
`enclosure="rectangle"`; the latter is rendered by Verovio but currently
omitted by Acorde and remains a source-fidelity defect. This finding is based
on the original MXL content and Verovio SVG, not a comparison to the original
engraved page.

The measured preflight now includes actual barline strokes as horizontal
obstacles for text when their vertical ink ranges overlap. It preserves the
measure ownership and moves the text only as needed for the nearest available
clearance; later collision passes still apply. A licensed
[regression excerpt](../crates/render-svg/tests/fixtures/wolf_italian_serenade_pizz_excerpt.musicxml)
retains source measures 636–643, with initial attributes copied from measure 1.
The test failed on the prior code with a conservative italic-ink right edge of
196.70 against a barline at 194.59 internal units, and passes with the fix.
On the full score's default-layout final page, Chrome measured the outlined
text's right edge at 246.91 and the barline center at 247.98 in a 840-pixel
page view; the line stroke was 0.65 units wide. This verifies clearance for
this case, not every line and glyph in the corpus.

Both engines completed the [24 development](archive/print-parity-development-barline-20261121.json)
and [ten fixed](archive/print-parity-fixed-ten-barline-20261121.json) inputs;
each Acorde page count was unchanged from the preceding candidate, totaling
214 and 16 respectively. The [34-input margin audit](archive/print-parity-margin-barline-20261121.json)
again classified 993 candidates as 758 part labels, 230 page numbers and five
titles; label font size and paper-edge minima remained 2.75 mm and 3.06 mm.
This is not a complete collision or source-fidelity audit. The final-pass
PNG of the excerpt has SHA-256
`9ca26fd49ca51108fe84183c1fc4c2b6a1698bfae60cba59b78760df37081f5a`.

### MusicXML rectangular text enclosures

`StyledText.enclosure` now preserves the authored MusicXML enclosure value in
Score JSON and through MusicXML import/export. Its default is absent for old
JSON. The existing `SetMeasureText` command carries the field through
undo/redo. This adds a public Rust struct field: callers using struct literals
need to add it, so release versioning needs review. Other enclosure values are
preserved in MusicXML but currently cause an explicit renderer error; score-level
text enclosures are also not yet supported. Non-MusicXML interchange fidelity
for the new field has not been established.

For measure-level `rectangle`, measured print uses the supplied font's ink
bounds, synthetic italic slant and padding for the frame; collision preflight
moves the frame and its text together. Screen SVG has an approximate frame.
The source excerpt test checks JSON and MusicXML round trips and confirms the
frame and its stroke clear the barline. A 1500-pixel assistant review of the
full score's final page (PNG SHA-256
`406a3b1dc87a6fd14d5ca259abebe38742e177433065f7201b630b6f4baf51a0`)
shows the viola's boxed `pizz.`. Chrome measured its frame's right edge at
244.08 against the barline center at 247.98 in an 840-pixel page view; the
line stroke width was 0.65. The resulting box is to the left of the barline
that begins its owning measure, whereas the MusicXML attaches the direction
to the following measure and gives it a negative relative-x offset. Whether
this position communicates the intended onset requires comparison against the
original engraving; Verovio places the text within its owning measure. This
addresses the omitted rectangle, not that unresolved placement difference,
every possible enclosure, or a full original-page audit.

Both engines rendered all [24 development inputs](archive/print-parity-development-enclosure-20261121.json)
and [ten fixed inputs](archive/print-parity-fixed-ten-enclosure-20261121.json).
The Acorde page totals remain 214 and 16. The [margin audit](archive/print-parity-margin-enclosure-20261121.json)
again found 993 candidates: 758 part labels, 230 page numbers and five titles;
minimum label size and edge distance remained 2.75 mm and 3.06 mm. After this
render, the parser was corrected to keep words and rehearsal enclosures separate
when they share a direction; a scan found no such mixed direction in these 34
prepared inputs. This is not an exhaustive collision or cross-platform verification.

### Boxed direction and owning measure

The original OpenScore MXL assigns the boxed viola `pizz.` to measure 637
with `relative-x="-60.00"`. Verovio 6.4.1 places the box inside that measure.
An independent import of the same MXL by MuseScore Studio 4.7.5 also places it
inside measure 637. MuseScore wrote a readable 19-page PDF (SHA-256
`eae8c98efe735a1d0d66f468e01f302e0df592dcef40e9f679ae2741e91471d4`),
although its log reported a mutex exception at teardown; this is not a clean
export success. The assistant reviewed its last page (PNG SHA-256
`dfdd6020ed0a6090929a1d8327ef9f01d3abc307d0c403bcdb1f584b388db9be`)
and Verovio's last page (PNG SHA-256
`b4604ea4c85ef307c6bacb5d008be11233c6dcb8f042b67f0bb5cb03ac09c35f`).
The original typeset source referenced by the transcription is IMSLP #40911;
its [catalogue record](https://imslp.org/wiki/Italian_Serenade_(Wolf,_Hugo))
identifies the 1903 Lauterbach & Kuhn score, but that source PDF was not
available to the web tool and has not been visually inspected. MuseScore is
an independent rendering of the MusicXML, not the original engraved source.

Measured print now records each measure's physical left boundary. When the
center of a rectangular text enclosure would lie before the boundary of its
own measure, preflight keeps the frame inside that measure and clears the
barline. Other text and boxed text already centered in their measure retain
their existing positioning policy. This deliberately overrides a large
negative visual offset in the affected case; the MusicXML offset remains in
the model and serialization. The excerpt regression failed before the fix
and passes afterward. In the full Acorde final-page output, Chrome measured the
box left at 251.88 and its barline center at 247.98 in an 840-pixel page view
(barline stroke width 0.65). The assistant reviewed the Acorde final page
(PNG SHA-256 `faeb5f0a6e062ceb6f09a83a6a7e1599e9c282e3225cf29a22fb80702a2b7b66`).
This resolves the observed measure association in this input; it does not prove
that overriding every such authored offset is always musically appropriate.

The [24-input](archive/print-parity-development-owned-box-20261121.json) and
[fixed-ten](archive/print-parity-fixed-ten-owned-box-20261121.json) runs
completed in both engines with unchanged Acorde totals of 214 and 16 pages.
The [margin audit](archive/print-parity-margin-owned-box-20261121.json) found
993 candidates, classified as 758 part labels, 230 page numbers and five titles;
label minima were 2.75 mm and 3.06 mm to the paper edge. In the pictured
score Acorde still uses 36 pages and Verovio 25 under the recorded renderer
settings; the full-page comparison and same-staff-size attribution remain
open, as do the single-system final-page issue under the default policy and
the complete original-source review.

### One-shot staff-gap relaxation

On `chamber-sq8812200`, browser measurements of the first system showed a
1.8 mm staff space in both Acorde and Verovio. In Acorde, early crowded
placements caused staff-gap reservations to grow; after ink moved, the former
monotone algorithm retained reservations larger than the final ink required.
Simply shrinking on every pass failed to converge on two Gossec tests and was
reverted. The current measured path first converges with growth-only reflow,
then tries one shrink to observed ink requirements, bounded by the initial
gaps. Subsequent passes only grow gaps again. Each reserved system height
includes 0.05 mm for sub-threshold top/bottom adjustments. This can still
increase some gaps: on `sq8812200` page 1, the first inter-staff distance
increased from 25.58 to 27.84 mm, and on `sq14387632` some other gaps also
increased. The approach is a candidate, not an optimal packing proof.

All [24 development inputs](archive/print-parity-development-gap-relax-20261122.json)
and [ten fixed inputs](archive/print-parity-fixed-ten-gap-relax-20261122.json)
rendered in both engines. The Acorde development total changed from 214 to
208 pages, with four chamber inputs changing 28→27, 19→16, 20→19 and 36→35.
The fixed ten remained 16 pages. A [limited before/after collision screen](archive/print-parity-screen-gap-relax-20261122.json)
of the four changed scores found zero candidates for its text/notation,
text/text, lyric/staff, dynamic/staff and text/curve checks in either version.
It does not cover all possible engraving collisions. The [margin audit](archive/print-parity-margin-gap-relax-20261122.json)
found 963 candidates, comprising 734 part labels, 224 page numbers and five
titles; label minima were 2.75 mm and 3.06 mm from the edge.

Two alternating release runs per version on the same ARM64 macOS host and
`sq8812200` input are recorded in the [benchmark receipt](archive/print-parity-gap-benchmark-20261122.json).
Baseline elapsed 5.447–5.525 s with maximum RSS 257.5–270.1 MB; this candidate
elapsed 7.500–7.569 s with RSS 321.5–323.1 MB. These few runs do not establish
performance parity. The assistant inspected Acorde's first and final pages
(raster SHA-256 `4560cd265528b8a40dd370db4f203a0bc0c970a0200f6ba93166baae0fa61946`
and `9774bb0b214d5848fe1fe8195f0f266d4bf2afc06b9c6ffe1cccd4d5e40b6ace`);
the final page still has a single system under the default policy. The Gossec
regression checks that the second-violin-to-viola distance in the first system
stays below 21 mm while retaining its existing slur and fingering checks.
Complete page review, performance work, and final reserved validation remain open.

### Default rehearsal-mark enclosure

[MusicXML 4.0](https://www.w3.org/2021/06/musicxml40/musicxml-reference/elements/rehearsal/)
specifies a square enclosure when a rehearsal mark omits `enclosure`. The SVG
and measured-print paths now apply that default, honor explicit `none`, and
support explicit `square` and `rectangle`. The original absence remains absent
in the model and serialized MusicXML. Measured preflight uses the same frame
geometry as outlined output, including stroke clearance; rehearsal marks may
still straddle the preceding barline. Other unsupported enclosure shapes remain
explicit rendering errors.

Both engines rendered all [24 development inputs](archive/print-parity-development-rehearsal-20261122.json)
and [ten fixed inputs](archive/print-parity-fixed-ten-rehearsal-20261122.json).
Only `chamber-sq14387632` and `chamber-sq8812200` changed Acorde SVGs. The
development total rose from 208 to 209 Acorde pages against 179 Verovio pages;
the fixed ten stayed at 16 pages for each engine. The latter chamber score rose
from 35 to 36 Acorde pages against 25 Verovio pages. The [limited collision
screen](archive/print-parity-screen-rehearsal-20261122.json) for the two changed
scores found zero candidates in its text/notation, text/text, lyric/staff,
dynamic/staff and text/curve checks before and after. It does not cover every
possible collision or prove visual quality. The [margin audit](archive/print-parity-margin-rehearsal-20261122.json)
recorded 968 candidates: 738 part labels, 225 page numbers and five titles.

The assistant inspected the first and last Acorde pages of `sq8812200` (raster
SHA-256 `2e73b37474bb43022d99a4d91e1417204e5b383d6573003732ecf5a2ab69d3ef`
and `8e08d7431939090b7b8fea25b64a9205e976fb7104ad367507185216b47822d7`).
The first page displays the square around rehearsal A; the last has two systems.
The input MXL SHA-256 is `d8b8aa0a69fde21920b48798e2e7d7b56d822ac0b2e056a937678a373caa5276`.
The original printed edition has not been inspected, and the source rehearsal
font weight and size are not preserved in the current model. Full-page review,
final reserved validation, performance and the overall parity gates remain open.

### Multiple rehearsal directions in one measure

The MusicXML parser previously kept only the first rehearsal direction in a
measure. Separate later directions are now retained in `Measure.texts`, while
`Measure.rehearsal` remains the first mark for legacy consumers. A synthetic
round-trip test covers three directions in one measure, including a repeated
label, beat offsets, placement and enclosure; a measured-print test verifies
that all three appear and only the two boxed marks have frames. The 34-input corpus
has not been rerendered after this parser change. On the earlier `sq8812200`
page 35, source measures 623 and 624 each have their own `rit.`; measure 625
has `KK` and `a tempo`. These are not duplicate additions. The original MXL
specifies bold text, which remains outside the current model's fidelity.

### Rehearsal text components inside a direction

[MusicXML direction-type](https://www.w3.org/2021/06/musicxml40/musicxml-reference/elements/direction-type/)
allows multiple rehearsal elements; the [direction specification](https://www.w3.org/2021/06/musicxml40/musicxml-reference/elements/direction/)
says that such components follow one another visually by default. The parser used
to discard all but the last. It now joins their text in source order and keeps
spaces, while `parse_musicxml_with_report` emits `musicxml.rehearsal-components-flattened`.
The first enclosure is retained but per-component formatting, relative positions,
and grouping are not represented; this remains a known fidelity failure rather
than full support. A focused test covers the joined text, mixed enclosures,
diagnostic and serialized text. All 34 prepared development and fixed inputs
were scanned: none contains multiple rehearsals within one direction or leading/
trailing whitespace in rehearsal elements. That scan is not a rerender or a
full source-fidelity audit.

### Rerender after rehearsal import changes

The release printer built at `e1ed75bba121a8c79c7109026780e17e278c087f`
rerendered all 24 prepared development and ten fixed inputs with the same
font and measured A4 settings. The [receipt](archive/print-parity-rerender-rehearsals-e1ed75bb.json)
records the verified input, binary and font hashes. All 34 Acorde SVG page sets
and PDFs match the earlier `036c70f4` candidate byte for byte: 209 development
and 16 fixed pages. This establishes unchanged outputs on these inputs, not
visual correctness, source fidelity or equality with Verovio. Verovio was not
rerun. The branch push does not trigger CI: the workflow runs on main pushes and
pull requests, and no pull request was present at the time of this check. Linux,
Windows, WASM and the final reserved-corpus gates remain unverified.

### Harpsichord grand-staff brace and page review

The assistant compared the full one-page Acorde and Verovio renderings of
`piano-wq117n11` with the prepared MusicXML and inspected the relevant MuseScore
source. The source MSCX explicitly groups its two staves with a brace; the shared
MusicXML contains two staves but no explicit part symbol. Acorde inferred braces
for named pianos, but not `Harpsichord`, so omitted the brace on every system.
The existing conservative two-visible-standard-staff inference now also covers
that name and harpsichord instrument IDs; explicit staff groups still take
precedence. The assistant inspected the new Acorde PDF: all four systems show a
brace. The pre-change Acorde and Verovio raster SHA-256 values are
`45e7c16773ac3fadd34473441f1d106d139cef50b310ee126236b3a37060ee37` and
`1de6fd6884438ee48208364225c98ddc9b5cb4e7676b89a6389f5d2fbebced0e`;
the corrected Acorde raster is
`ca27d72545697f0637d6c4a0e60160d16427db3716f40add6b221d6d2f10c08f`.
Source MSCX SHA-256 is `a9e00d29a0adbb62286009b62928a0053bd61f495c56fd5f6f0f2331c0befdac`;
the independently exported shared XML is
`9cd06c88841fd1c3c5d5d454b5acd6a54f94aefd4c36f9f74746fb3dc215f50f`.
MuseScore's export produced XML before its recorded teardown crash, so that
output is not by itself proof of complete source fidelity.

The [34-input Acorde rerender](archive/print-parity-harpsichord-corpus-20261122.json)
completed with 225 total pages. Only `piano-wq117n11` and `piano-wq117n12`
changed SVG/PDF hashes; each remains one page. The [limited collision screen](archive/print-parity-harpsichord-screen-20261122.json)
found zero text/notation, text/text, lyric/staff, dynamic/staff and text/curve
candidates for those two scores before and after. It does not test every
collision or the physical printer edge. A focused MusicXML-to-measured-print test,
keyboard inference tests and render-SVG library Clippy passed.

This is not a passing page review: the original title text and prepared XML
credit include `Wq.117/11`, which Acorde omits. Also, source and shared XML
measure 12 attach `arpeggio` to staff 2, but Acorde prints it above staff 1;
`adagio` belongs above staff 1. The parser currently attaches text directions
to the first staff despite the MusicXML direction staff field. The two engines'
remaining notation and source correspondence have not been checked note by note,
and the single reviewer has prior familiarity with both outputs.

### Staff ownership of written directions

The parser now attaches ordinary expression and rehearsal directions to the
MusicXML `staff` within the part, even when the direction precedes that staff's
first note. Additional-staff expression and rehearsal texts are emitted with
staff and beat offsets on MusicXML export; the round-trip regression includes
repeated rehearsal text, placement, enclosure and offsets. Tempo-bearing text,
navigation, and harp-pedal diagrams still use the first staff's existing global
model path; this change does not claim those are staff-faithful.

Measured preflight tries to keep an above-staff text direction in the interior
lane of its own lower staff, using stem clearance and the staff-gap reflow. If
no horizontal lane exists it retains the previous outward escape, so ownership
on the page is not guaranteed in every dense score. In `piano-wq117n11`, the
assistant inspected the new PDF at page and enlarged detail scale. `arpeggio`
now appears above staff 2 and clears the previously intersecting stem; `adagio`
remains above staff 1. The page raster SHA-256 is
`8b08dcccbc72cb3a22e534e7d61349c8947d280cb9d85cdad63dc6ccaa293cc9`;
the PDF SHA-256 is
`23c66fae32d427bfec28ceca3c67b8aaf859d724ecfc7fa079806f6c325d6e4d`.
The missing title credit and full note-by-note source review remain open.

The [34-input rerender](archive/print-parity-staff-text-corpus-20261122.json)
completed: 209 development and 16 fixed pages. Six development outputs differ
from the earlier pre-harpsichord baseline, including the two harpsichord scores
already changed by the brace fix. A [limited before/after screen](archive/print-parity-staff-text-screen-20261122.json)
of those six found no candidates in its text/notation, text/text, lyric/staff,
dynamic/staff and text/curve checks. It does not check every stem collision or
establish general readability. Twelve focused MusicXML tests, all 37 measured
print tests and targeted IO/render-SVG Clippy passed on macOS. Complete page
review, the reserved corpus and cross-platform/WASM gates remain pending.

### First-page title credits

MusicXML work and movement metadata do not necessarily match the text printed
on the first page. The prepared 34-input set includes 19 scores with typed
first-page title or subtitle credits differing from the work title. The score
model now retains the first title/subtitle credit text separately, retains work
numbers, and serializes those values back to MusicXML. Score JSON supplies
empty defaults for old data; metadata diff/patch and the metadata editing
command include the new fields. This is a public Rust schema change and needs
semver review. For first-page and title-page output, authored credit text takes
precedence over inferred work/movement headings, with multiline credits split
into separate lines and extra vertical reservation.

This is not full MusicXML credit support: individual credit-word formatting,
coordinates and style runs are lost with a diagnostic; extra title credits and
later-page titles are also diagnosed and not preserved. Other credit roles are
unchanged. The assistant inspected the first page of `piano-wq117n11` and
`piano-n07`. The former now includes `Wq.117/11`; the latter shows `Träumerei`
and `(Daydreaming)` on separate lines. Their raster SHA-256 hashes are
`363cdfde01e878d54cab2d260ac6bd37d7cb156d1406bdd82b7b9081781761fd` and
`29d8fa06c8db4fb120efea76897f5a5ef1a41fd338018bdca07265c5dd31d7c3`.
This is a review of those page headings, not a full comparison of the scores.

The [34-input rerender](archive/print-parity-title-credit-corpus-20261122.json)
completed with 225 Acorde pages, unchanged in aggregate relative to the earlier
baseline. Twenty-four outputs differ from that baseline, which also precedes
the harpsichord and staff-direction changes. Verovio was not rerun. Focused
old-JSON, metadata patch/command, MusicXML and multiline print/title-page tests
passed; 38 measured-print tests, 142 layout tests and scoped library Clippy
passed on macOS. The corpus receipt pins the production diff and executable;
the newly added IO test file, not included by `git diff` before staging, has
SHA-256 `68d7d1f1cb33fee5f62d2fc02c04250ae7b754c4abe56bc38a7c08ad62e5df45`.
Full visual review, additional credit fidelity, cross-platform and reserved
corpus gates remain open. A [first-page header screen](archive/print-parity-title-credit-header-audit-20261122.json)
measured 84 title, subtitle and composer items across 34 inputs, finding no
paper-edge or mutual bounding-box intersections. It does not compare headings
against notation or establish physical print quality.

### Hidden part names and symbol-free groups

On `piano-n07`, the assistant compared the two renderers' first pages with the
shared MusicXML. It explicitly hides `Piano` and `Pno.` and declares a
`group-symbol` of `none`, yet the prior Acorde page printed both names and a
spurious group line. [MusicXML specifies](https://www.w3.org/2021/06/musicxml40/musicxml-reference/elements/group-symbol/)
that a missing group symbol also defaults to none. The model now distinguishes
that symbol while retaining separate group barline semantics, and imports and
exports name and abbreviation visibility without deleting either name. Print
layout and measured label-width calculation honor each visibility flag. Name
visibility changes use the complete-score patch fallback; old JSON defaults to
visible names. New public `Part`/`PartLabel` fields and a `PartGroupSymbol`
variant require semver review.

The assistant inspected the new first-page raster, SHA-256
`d12abe43367ffe63824a35f61355def3afa16597e568291d1c1917ae612de626`;
the hidden names and extraneous group line no longer appear, while the
inferred grand-staff brace remains. This verifies the identified display defect,
not the entire page or its original-edition fidelity. MusicXML's other group
symbol `square`, explicit part-symbol details and default brace inference for
non-keyboard multistaff parts remain incomplete.

The same change also makes font-width caching measure the displayed title credit
instead of only the work metadata; a focused long-title test verifies composer
separation. A hidden name no longer requires glyphs in the selected font. The
[34-input rerender](archive/print-parity-part-display-corpus-20261122.json)
completed with 225 Acorde pages; 26 differ from the older pre-brace baseline,
including earlier changes. The [header screen](archive/print-parity-part-display-header-20261122.json)
found no paper-edge or mutual bounding-box intersections among 84 title,
subtitle and composer items. It does not test every notation collision.
MusicXML round-trip, old-JSON/patch, mixed visibility and glyph tests passed;
41 measured-print tests plus one added focused test, 142 layout tests and
all-feature scoped library Clippy passed on macOS. The full visual, platform,
WASM and reserved-cohort gates remain pending.

### MusicXML multistaff part symbols

[MusicXML](https://www.w3.org/2021/06/musicxml40/musicxml-reference/elements/part-symbol/)
defaults a multistaff part to a brace, and `part-symbol` can choose a symbol
and a subset of staves. Import now records a static connector, including an
explicit `none`, in `Part.staff_groups` and exports its first connector as
MusicXML. A missing connector becomes the MusicXML default brace for any
multistaff part. `square` is represented separately from the curved `bracket`,
including MEI `bracketsq` interchange, and both are drawn with distinct end
shapes. `PartGroupSymbol::Square` extends the public JSON/Rust enum and needs
semver review.

A synthesized three-staff organ example places a square bracket on staves 1–2;
the assistant inspected its PDF raster. Source and raster SHA-256 values are
`a77b8e340cfdc4379334850f209738e4dac1a4f4f9c09e151d4acad81b9a4dd7` and
`948b5a60bd7f67b4d457b5fa787c2f36d4a69e8a7fa795fe4e4dd443daad76ee`.
The example also exposes an unresolved defect: measure barlines currently span
the entire visible system even when a connector applies to only some staves or
a group requests separate barlines. Connector geometry is not proof of correct
barline grouping. Later changes of `part-symbol` are diagnosed but not modeled;
position and color are diagnosed but not preserved. MusicXML export represents
only the first static staff group and reports loss for additional groups or an
independent disconnected-barline setting.

All [34 prepared inputs](archive/print-parity-part-symbol-corpus-20261122.json)
rendered with 225 Acorde pages, unchanged in aggregate relative to the older
baseline; that baseline predates several fixes and is not a direct attribution
of visual changes. None of those shared inputs contains an explicit part-symbol;
19 explicitly declare a multistaff part. The new explicit-symbol and range
checks therefore use synthetic inputs. Five focused IO tests, 264 all-feature
IO round-trip tests, 43 measured-print tests and scoped all-feature Clippy
passed on macOS. The source diff fingerprint in the receipt excludes the then
untracked IO test, whose SHA-256 is
`257762954e9c8be67eb05685f712c33657250a6efcb79b3d75b24f4ef2253edd`.
Full page review, barline grouping, cross-platform/WASM and reserved-cohort
gates remain pending.

### Grouped barlines

The system-wide barline defect described above has been addressed for static
part and staff groups: connected staves share a line, disconnected staves have
separate lines, differing styles remain separate, and repeat dots are placed
once on each visible staff. The MusicXML importer now assigns part-level
barlines to the corresponding measure on secondary staves even when those
staves contain no notes in that measure. A synthesized three-staff organ
example and the first page of a Brahms voice, viola and piano score were
inspected; the organ raster SHA-256 is
`547eb118cf2d59737d70974a7d03c5b0df30583cd024dbe6a28ae78ce0aa75e2`.
`Mensurstrich` and conflicting nested group settings remain unverified or
unsupported; the existing limitations on later part-symbol changes remain.

All [34 inputs](archive/print-parity-barline-corpus-20261122.json) rendered
successfully, producing 225 pages. The production source diff SHA-256 at this
run was `0d4cb4f8f483a97a6a6012b548924ed730e7a7130725773a18c94a4845065479`;
the receipt's full diff hash predates a later test and changelog addition.
Six focused MusicXML tests, 264 IO round-trip tests, 209 SVG structural tests,
45 measured-print tests plus a separate cutaway test, and scoped all-feature
library Clippy passed on macOS.

A [bounding-box screen](archive/print-parity-barline-screen-20261122.json)
of the 225 pages found 16 potential notehead/barline intersections across six
scores. Its [script](archive/print-parity-barline-screen-20261122.py) tests
selected element classes and can produce false positives; it is not a complete
collision or visual audit. The 14 piano candidates were also present in the
[older output](archive/print-parity-barline-screen-before-20261122.json),
which predates other changes as well. One candidate, the opening note of
measure 16 of `piano-n07`, was visually confirmed to touch the barline and
remains unresolved. The other two candidates have not been compared with the
older output. The full visual, cross-platform, WASM and reserved-cohort gates
remain pending; these checks do not establish parity with Verovio.

### Displaced voice spacing

Measured column footprints now include voice separation and authored horizontal
note offsets. They reserve both the opening lead and inter-column space using
the conservative separation needed when shared voice alignment is disabled.
A synthetic three-voice regression reproduced a notehead crossing the opening
barline before this change and clears it after. The measured-print suite passed
47 tests, the structural suite 209, and scoped all-feature SVG library Clippy
passed on macOS.

The same [34-input screen](archive/print-parity-voice-spacing-screen-20261122.json)
completed with 228 pages and no candidates in its selected element classes,
compared with 16 candidates on 225 pages before this change. The method and
limitations are described in the preceding section; this is not a complete
collision audit. `piano-BI105-1op30-1`, `vocal-lc6810863`, and
`vocal-lc5133602` each gained one page, so pagination efficiency needs further
review. On the reviewed `piano-n07` page 2, the previously confirmed measure 16
notehead clears the barline, but the final page has substantial unused space.
The raster SHA-256 is
`fde66777c8d98a7cb2e7226641cd7c2f1181a90bb043d07ed912f25f99096b3d`.
The release printer SHA-256 is
`f25b6e37768f68f3542cc71a044ec8be7f4714c979c7fbeee6901d86a80e4068`;
the production source diff against `52f97f9c` has SHA-256
`48ac8661116782a4470d61ac9f1aa03c11ff37d1a09395aac7ca75819305a95a`.
All four final gates remain pending, including complete visual review and
cross-platform/WASM and reserved-cohort verification.

### Page balancing with explicit breaks

With `FinalPagePolicy::Balance`, an explicit page break used to disable balancing
throughout the score. Balancing now treats each run between explicit breaks as
a separate segment, preserving each break and the system order. The existing
default remains `AllowSingleSystem`; repeat-preserving ranges, publication
sections starting new pages and publication spacers still use the prior
unbalanced path. The same policy applies to fixed and measured system heights.

As an experiment, a page break was inserted into the prepared
`piano-BI105-1op30-1` input at measure index 22. With the same measured print
configuration and balancing enabled, the page system counts changed from
`[4, 4, 1]` to `[4, 3, 2]` while the explicit break and three-page count were
preserved. The final page was visually inspected; this is an altered development
input, not an independent acceptance score. Its input SHA-256 is
`d794905823b7ed61620e0880495954486ef2dd722e1576ba8d1c373d3aebb47d`, the
configuration SHA-256 is
`2cfec5dd04e4a362fac653b6b1d6da4f756743793031da1ea7038d2065c07801`, and the
final-page raster SHA-256 is
`50ec342680d7350ee497690a7763720c691fe03b8951478783b35efe4a9e6e7b`.
The release binary SHA-256 is
`403e914dd3a4d5f95a43fa7c2f92a8111d391bb33f305cdf3ec14ff00574e8a5`;
the layout diff against `c3f68326` has SHA-256
`1c17eeb620fcb52061c33dc415904bec1ab9f74598312ba192a7b30f99181bfb`.
The layout suite passed 143 tests and scoped all-feature layout library Clippy
passed on macOS. This does not address the extra pages or complete the visual,
cross-platform, WASM, performance or reserved-corpus gates.

### MusicXML print break boundaries

[MusicXML `print`](https://www.w3.org/2021/06/musicxml40/musicxml-reference/elements/print/)
specifies a break before its containing measure, while the score model stores
one after the preceding measure. Import and export now convert that boundary
in both directions, and import handles paired as well as empty `print` tags.
A first-measure break needs no preceding boundary. A trailing model break has
no following MusicXML measure and is reported as export loss. Explicit
`new-system="no"`, `new-page="no"`, `blank-page`, and `page-number` settings
are reported as unsupported pagination constraints rather than silently claimed
as preserved.

This also corrects the interpretation of the preceding page-balancing
experiment: the inserted MusicXML directive belonged *before* measure index 22,
but the earlier importer incorrectly placed the break after it. With the fix,
the same modified input places index 22 at the start of page 3; source-authored
paired print directives also take effect, and this output has four pages.
Its PDF SHA-256 is
`7793626b9a0c06a9e1b2a9e9f810887c4cb82accfd4255a96e7fc9079bb31c68`.
The former three-page result remains evidence of the balancing algorithm only,
not of correct MusicXML boundary fidelity.

Of the 34 development/fixed inputs, 24 contain 1,517 break-bearing `print`
elements with children, including duplicate directives across parts. Earlier
page-count and visual assessments did not reflect those directives. The
[same limited screen](archive/print-parity-musicxml-break-screen-20261122.json)
completed all 34 inputs, now 303 pages, with zero candidates in the selected
barline/notation element classes. This is not an all-page visual or full
collision audit. The release binary used for that run had SHA-256
`3da64e778ce2c903653414676652f73b1d6e9faf301e0915aba8857ebdd6afd3`;
the later diagnostic-only addition for unsupported attributes does not alter
the geometry tested. Three focused IO tests, 264 round-trip tests, an
import-to-measured-pagination test, and scoped all-feature IO library Clippy
passed on macOS. All final parity gates remain pending.

### Outlined text in collision screening

The comparison screen previously selected outlined text but then discarded it
unless it contained a text node. Measured print represents that text as paths
with a `data-text` attribute, so older text-collision and typography results
could miss it. The screen now uses that attribute, decodes HTML entities in
its result, and records the positions and classes of elements in page margins.
A Chrome regression uses outlined lyric ink with no text node and verifies
notehead, staff-line and stem intersections, font measurement, text decoding,
and an element inside a margin. Older zero-candidate text screens must not be
treated as evidence about outlined text.

The [rerun](archive/print-parity-outlined-text-screen-20261122.json) used the
same 34 inputs and 303 pages as the preceding break-boundary screen. Within
its selected element classes and thresholds, it reports zero text/notehead,
text/text, lyric/staff-line, dynamic/staff-line and text/curve candidates,
and zero elements beyond the paper edge. These are automated screens, not a
complete collision audit or an all-page visual review. It records 1,229
individual margin-crossing shapes: 922 part-label shapes, 303 page-number
shapes and four title shapes. Part labels reach 3.06 mm from the paper edge,
page numbers reach 5.96 mm from the bottom, and title ink reaches 6.99 mm
from the top. They are inside the nominal margins by design; physical printer
clearance remains unverified. The screen script SHA-256 is
`f45396ccb76c2e2bb7458cd0aa56883e15238d8b5a1ef1624545aaa946787cdf`, and
the release printer SHA-256 is
`3da64e778ce2c903653414676652f73b1d6e9faf301e0915aba8857ebdd6afd3`.
This printer predates the diagnostic-only addition described above. The
corpus remains development evidence and all final gates remain pending.

### Part-name margins and lyric/beam clearance

Measured print now reserves a name lane inside the configured content margin
on each page's first system. It sizes names to at least 2.7 mm, wraps on words,
and leaves non-page-start systems unindented. Tests cover the default margin,
a 20 mm left margin with an additional 2 mm safe area, repeated page labels,
and disabled labels. This changes measured pagination; legacy rendering is
unchanged.

In the first candidate, the narrower systems exposed two defects. A Gossec
grace-note phrase formed an excessive slur bow because it reserved full-size
notehead clearance for a smaller grace head. The measured path now scales that
clearance; the regression also checks that the slur stays clear of the head.
In `Just for To-day`, the syllable `guide` touched a piano beam. Preflight now
reserves the actual ink of individually displaced lyrics and ordinary beams
when calculating the gap between staves. Beams in measures containing
cross-staff notes are excluded from this new beam reservation to avoid assigning
their ink to the wrong staff; that case remains to be solved separately. The
rendered page 3 was inspected
after the fix: the beam clears `guide`, but that syllable remains visibly below
the verse baseline, an unresolved readability defect. The page raster SHA-256
is `a70e9989bd810444d3aa42b15dfce03501a02809708a04313af0fe65c951cbd8`.

All 34 development/fixed inputs rendered, producing 310 pages versus 303 before
this change. Four scores gained pages: the largest, `chamber-sq8812200`, rose
from 51 to 55. The [text and margin screen](archive/print-parity-label-margin-screen-20261122.json)
reports no part-label shapes beyond its left-margin threshold (13.5 mm for the
14 mm setting), no page-edge candidates and no candidates in its selected
text/notation, text/text, lyric/staff or text/curve classes. The remaining 314
margin shapes are 310 page numbers and four titles. The separate
[barline screen](archive/print-parity-label-margin-barline-20261122.json)
reports zero candidates. These limited screens do not establish visual parity.
The release printer SHA-256 is
`0feb32eb424947b2975bbaef15b3c7ad82e0f276ad2c8d1ce445ae4eefa2356c`, and
the four-file production diff against `c0024fce` has SHA-256
`455d05e88bb7c87fcc57cb33e1636fd9f4416cf2608b4c44dfc96a6d88225537`.
The measured-print suite passed 49 tests, the structural suite 209, and scoped
all-feature SVG library Clippy passed on macOS. Full visual, platform, WASM,
performance and reserved-corpus gates remain open.

### Lyric alignment under voice displacement

The `guide` syllable described above was lowered by the annotation collision
solver because its preceding syllable's box overlapped after voice separation.
Measured text-lane spacing now reserves the possible horizontal displacement
of both adjacent events, including authored offsets, for shared and separated
voice alignment. The `Just for To-day` regression checks that the two syllables
share a baseline and that the lower staff's beam still clears the lyric ink.
The assistant inspected its final page; `guide` is level with the surrounding
words. The page raster SHA-256 is
`67747d8360a488a5060502e9d31220f89b29c81f3c847a379844b52b73280957`.

The comparison screen now reports first-verse baseline differences exceeding
0.15 mm within each individual measure and voice. A synthetic regression and
the earlier displaced `guide` output both trigger it. This limited screen does
not cover other verses, cross-measure alignment, or source correctness. The
[34-input result](archive/print-parity-lyric-baselines-20261122.json) contains
one candidate, `Write` / `this` in `openscore_omr_score_1003`. Their baselines
differ by 0.56 mm. The source specifies lyrics above the staff, but the current
score model does not preserve that placement and the renderer places them
below; this is a separate unresolved notation defect. MusicXML import now
reports any authored lyric placement as a loss instead of silently dropping it.
The OMR page raster SHA-256 is
`4636aa35ee349a1c1623dda0237bf71b34f09bcc58cc87be38ce4783611a4826`.

All 34 inputs rendered on 310 pages, unchanged in aggregate and per score from
the preceding candidate. The selected text/notation, text/text, lyric/staff,
text/curve and [barline](archive/print-parity-lyric-line-barline-20261122.json)
screens found zero candidates; they are not complete visual or collision
audits. The release printer SHA-256 is
`6ef4655916c2a89a5549e886c47a4132dde3c571429796ed4e24358439e3ed6b`;
the renderer diff against `3446e305` has SHA-256
`335943c6affc7deefdd216a7e3fb7a48e6b88d54a9a52ad3a685acce6890f321`.
The binary predates the diagnostic-only import change. The measured-print suite
passed 49 tests, MusicXML round-trip passed 264 tests, the placement diagnostic
and both Chrome screen tests passed, and scoped IO and SVG library Clippy
passed on macOS. Full visual, native/WASM, platform, performance and reserved
validation remain pending.

### Lyric-side data preservation

`Lyric::placement_above` now preserves an explicitly above or below MusicXML
lyric independently for each verse. Unspecified placement remains `None`, old
JSON defaults to `None`, and `SetLyric` retains the field through undo and redo.
MusicXML writes the preserved side back; invalid source values are diagnosed.
The ABC, MEI, MSCX and MIDI export reports flag explicit lyric side metadata
that their current exporters do not preserve. This changes the Score JSON
schema and public Rust struct literals; semver and downstream compatibility
review are required.

This is the data-preservation stage, not above-staff engraving support. SVG and
measured print still place the lyric below the staff, and the MusicXML import
report warns when it encounters `above`. The OMR `Write` / `this` example and
its source-placement mismatch therefore remain unresolved. The renderer also
needs side-aware verse lanes, collision and staff-gap reservation, hyphens and
extenders across systems, and all-page checks before this limitation can be
removed.

Three focused MusicXML/other-export tests, 264 IO round-trip tests, the core
edit/undo/redo test, 49 measured-print tests, 209 SVG structural tests, a
no-default-features IO check, and scoped all-feature core, IO and SVG library
Clippy passed on macOS. The initially unscoped core test command
ran out of disk while linking an unrelated integration test; the targeted
library test passed after removing one inactive, ignored incremental cache.
No new corpus or platform run was performed for this data-only stage, and all
final parity gates remain pending.

### Above-staff lyrics in measured print

The measured print path now places lyrics explicitly marked `above` on an upper
lane and leaves below/unspecified lyrics on the lower lane. It reserves the
actual upper lyric ink in the system and adjacent-staff gap, uses the note
height of the staff for a conservative upper baseline, and places additional
above verses outward. Above-side hyphens and extenders use the upper baseline
across systems. Synthetic regressions check mixed above/below verses, clearance
from a high note and the paper margin, and above-side hyphen/extender segments
over a system break.

The assistant inspected `openscore_omr_score_1003`, whose shared MusicXML has
nine above-side lyrics: they now appear above the staff and the previously
recorded `Write` / `this` baseline discrepancy is absent. The page raster
SHA-256 is `d0973e12bda1cde35efb9570608e3b689870694f117109e2fc6e7e8e90c2e655`.
The [34-input screen](archive/print-parity-upper-lyrics-screen-20261122.json)
completed at 310 pages, unchanged per input; it found no candidates in its
selected text, first-verse same-measure baseline, staff-line or curve checks.
The [barline screen](archive/print-parity-upper-lyrics-barline-20261122.json)
also found zero candidates. These screens do not establish full fidelity or
complete collision freedom. The release printer SHA-256 is
`d9930834c2649fabfe6007de05872a939e45b833e7eafa0e19ec1f5bbd200215`;
the four renderer source-file diff against `deabcf2e` has SHA-256
`68f931cacb86fa662b9cf1c440b81c348afd95a9a68cbe532b01e29df3bb1657`.

This is partial support: ordinary non-measured SVG still puts these lyrics
below, and cross-staff lyrics, mixed-side continuations, cross-page placement,
and interactions with unusually high spans have not received comprehensive
verification. The upper baseline currently uses a conservative whole-staff
bound, which can waste space. The import warning remains. The measured-print
suite passed 51 tests, plus focused high-note and continuation tests; 209 SVG
structural tests, three MusicXML placement tests and scoped all-feature IO/SVG
library Clippy passed on macOS. Full visual, platform, WASM, performance and
reserved-corpus gates remain open.

### Cross-staff lyric continuation checkpoint

A two-staff regression exposed an above-staff lyric extender moving to the
source staff after a page break. Measured rendering now tracks the written
staff for the lyric lane and each extender segment. Preflight assigns the
syllable and line ink to that staff and reserves inter-staff space for the
line. The synthetic two-page test checks that both extender segments remain
between the two staves; it does not establish general cross-staff engraving
quality. Cross-staff hyphens that change staff or side, lower-side lyric
clearance, and broader visual cases remain unverified. The previous 34-input
screen predates this change and was not rerun for this checkpoint. Final parity
and platform gates remain open.

The follow-up [34-input screen](archive/print-parity-cross-staff-lyrics-screen-20261122.json)
used the same input hashes and the release printer with SHA-256
`29429ce85fb7ac0cd2df7117edda419f3d1d1eb5f59071e164500a1a849b62ef`.
All 310 pages and per-input page counts matched the earlier run. Its selected
text/notation, text/text, lyric/staff, lyric-baseline, dynamic/staff and
text/curve checks found no candidates; no elements crossed a page edge. The
314 margin candidates comprised 310 page numbers and four titles, matching the
previous screen. The synthetic regression additionally measures the first
syllable's font ink and verifies that it lies between the staves and shares
the extender baseline. This screen is not a complete visual review, and the
corpus does not establish comprehensive cross-staff lyric coverage.

### Lyric extenders that change staff within a system

An above-staff melisma can start on one staff and continue on notes written on
another staff without a new syllable. Previously the whole system segment used
the last note's staff, moving its start away from the syllable. Measured print
now splits the horizontal continuation at the midpoint between the notes where
staff ownership changes, and calculates an upper lane for a destination staff
without its own syllable. A two-staff synthetic test verifies the two segments,
correct staff metadata, clearance from both staff lines, and the transition
point. Mixed-staff hyphens, mixed-side continuations and broader visual review
remain open. The measured-print suite (53 tests), SVG structural suite (209
tests), and all-feature SVG library Clippy passed on macOS.

The [34-input screen](archive/print-parity-lyric-staff-switch-screen-20261122.json)
used unchanged input hashes and release printer SHA-256
`4437c8aadc2523b369b65ba4f56272a5581c80f5fa37957a7aab8ce78027ab3d`.
The 310 pages and each input's page count matched the previous run. The selected
text, lyric, dynamic, curve and page-edge checks found no candidates; the
margin screen found the same 310 page numbers and four titles. The screen is
not an all-page visual review or comprehensive coverage of staff changes.

### Tie starts at system breaks and voice changes

A source-to-output check of `piano-n07` found an outgoing B-flat tie in source
measure 16 whose next same-voice note occurs on the next system at a different
pitch. The renderer incorrectly used that next system's x-coordinate as the
right edge of the current system, suppressing the open tie. It now clips the
stub to the current system. Separately, when the next same-voice note does not
match, measured print searches other voices at the same onset for an explicitly
tied destination of the same pitch before drawing an open stub. Focused tests
cover both cases, and retain the existing same-system unmatched-tie check.

For the source MusicXML SHA-256
`88e680bee8d72008ef6b35d9b73e30c4ebed3984d70367ab4ad545400325607c`, the
rerendered two-page score has 42 raw tie paths versus 41 previously; the
missing open arc is present on page 1. The PDF SHA-256 is
`487d9e449769c4261e18ceec19fc7dc43b2781c0b7b7ae6525eb3187b56d1de7` and
printer SHA-256 is
`cd6bbf742cfe60336a15385711c33bbb3eecd79bc96b8b095aa89f3354b11dda`.
Raw counts include split arcs and do not prove source-to-output tie fidelity.
The measured suite (55), structural suite (209), and SVG all-feature library
Clippy passed on macOS. Other scores, voice changes involving rests, full-page
review and the final parity gates remain open.

### Voice-changing ties when the source voice rests

Measured print now looks for an explicit same-pitch tie end at the corresponding
beat in another voice when the original voice's next event is a rest. Comparing
musical onsets avoids depending on displaced rest or notehead x-coordinates.
Synthetic tests check the connection, a later tied note that must not be joined,
and a page break with one tie segment on each page. Voice changes without a next
event in the original voice were addressed in the subsequent checkpoint; the
wider source-fidelity audit remains open.

The [34-input screen](archive/print-parity-tie-rest-screen-20261122.json) used
unchanged input hashes and printer SHA-256
`8597ee359947a1706e5ae737be73fefc50b8b2f770ebecdc08daa17d56391789`.
All 310 pages and per-score page counts matched the earlier screen. Its selected
text, lyric, dynamic, curve and page-edge checks found zero candidates; 310 page
numbers and four titles remained in the margin inventory. Since that earlier
screen predates both tie changes, raw tie paths increased from 17 to 19 in
`piano-BI115-1op33-1`, 41 to 42 in `piano-n07`, and 121 to 122 in
`vocal-lc6302395`; these counts include system fragments and are not proof of
correctness. The 56-test measured suite, 209-test structural suite, focused
page-break test and SVG all-feature library Clippy passed on macOS. Complete
visual, cross-platform and reserved-cohort gates remain open.

### Ties after a voice ends

When a voice has no following event, measured print now searches for an
explicitly tied matching pitch in another voice at the end beat of the source
note. A destination in the following measure is eligible only when that beat
reaches the effective measure length, including an authored actual length.
Synthetic checks cover a voice ending inside the bar, a page break, a matching
note without a tie end, and an incomplete voice that must not jump over the
remaining beats to the next measure. This does not establish all tie fidelity,
including arbitrary cross-staff destinations and ambiguous source notation.

The [34-input screen](archive/print-parity-tie-voice-end-screen-20261122.json)
used unchanged input hashes and release printer SHA-256
`e1002004feb917a54fd9cea32aac2e52f1d75d25d4d0e15cfb56c43c74512bf3`.
Page counts remained 310 in total and unchanged per score. Selected text,
lyric, dynamic, curve and page-edge checks found zero candidates; 310 page
numbers and four titles remained in the margin inventory. In
`vocal-lc5093434`, raw tie paths increased from 22 to 23; the change is a
candidate for source-by-source review, not an independently verified mark.
The measured suite (59 tests), the additional focused skipped-beat test,
structural suite (209), and SVG all-feature library Clippy passed on macOS.
Full visual, cross-platform and final reserved-cohort gates remain open.

### Reuse of measured row geometry

Profiling the 643-measure chamber input showed repeated pagination attempts:
20 system-break passes, each previously remeasuring every row even when its
physical measure indices were unchanged. A per-engraving cache now reuses row
geometry for the same score and measure sequence. The cache is limited to
4,096 entries and an estimated 2 MiB of owned keys and geometry; on reaching
either limit, other rows are measured normally. Hash-map overhead and the rest
of engraving memory are not included in that estimate, and the cache-limit
fallback has not been stress-tested on a very large score.

The [same-input comparison](archive/print-parity-geometry-cache-exact-20261122.json)
rendered all 24 development inputs and ten fixed inputs. All 34 PDFs and
all 224 Acorde SVG pages matched the uncached renderer byte for byte. The
existing margin and limited collision screens therefore describe the same
output, but still do not amount to a complete visual or collision review.
The 33 measured-print tests passed, including the Gossec regression.

In the [same-host alternating benchmark](archive/print-parity-geometry-cache-benchmark-20261122.json),
the uncached reflow candidate took 7.698 and 8.510 s; the bounded cache took
6.623 and 6.981 s. Maximum RSS was 323.3–327.0 MB and 320.4–323.5 MB,
respectively. All four produced the same 35-page PDF hash. This is two runs
per version on one score; timing varies and this is not final performance or
memory qualification. The measured cached runs remain slower than the
5.447–5.525 s observed in the earlier benchmark before staff-gap relaxation,
which was a separate run and cannot establish a controlled percentage change.

### Page-fragment parsing and default tests

In a diagnostic run of `sq8812200`, a print pass rendered roughly 5,800
fragments; extracting their vertical extents took about 45–49 ms of an
approximately 180 ms page-render operation. The extent parser constructed
short attribute-search strings for every tag. It now uses equivalent static
prefixes, with tests for text, arcs, rectangles, circles, ellipses, polygons,
and similarly named unrelated attributes. `roxmltree` is also declared as a
test dependency so the existing bowing-sign test compiles when `font-metrics`
is disabled; no runtime feature was added.

The [exact-output comparison](archive/print-parity-fragment-prefix-exact-20261122.json)
covered the 24 development and ten fixed inputs: all 34 PDFs and 224 SVG pages
matched the reference artifacts byte for byte. The reference artifacts precede
the row-cache optimization, whose own exact-output receipt establishes their
identity with the immediate baseline. Default-feature renderer unit tests
passed. The existing collision and margin screens apply to those same bytes,
within their previously stated limitations.

The [same-host benchmark](archive/print-parity-fragment-prefix-benchmark-20261122.json)
recorded two alternating runs each on `sq8812200`: 7.846 and 8.802 s before,
7.566 and 8.158 s after. The ranges overlap, so these few observations do not
establish a reliable speedup. Maximum RSS was about 323 MB before and 316 MB
after; all four PDF hashes matched. Full visual, cross-platform and final
reserved-corpus gates remain open.

This program targets conventional keyboard, vocal, chamber-score, and extracted-part
engraving against **Verovio 6.4.1**. The starting source is Acorde
`f48944024039cce2abb404af60d9ffc9dedc1502`, not a newly released artifact.
The user requested on 2026-11-15 that the implementing assistant perform the
visual assessment instead of waiting for human reviewers. Record that assessment
as a single assistant's review, never as independent human or statistical evidence.

## Fixed inputs and boundaries

- Development: the ten licensed inputs in
  [the existing comparison](archive/print-corpus-verovio-6-4-1.md).
- First reserved cohort, now retired to development after a failed frozen run:
  [24 selected inputs](../benchmarks/print/parity-holdout-selection-v1.json),
  six each for keyboard, vocal, chamber, and extracted-part output. The selection
  pins upstream revisions and Git blobs before opening source scores or renderings.
  The source contents and SHA-256 hashes must be frozen before algorithm changes.
- Retain full selected files. Some upstream files represent movements rather than
  whole multi-movement works; do not describe 24 files as 24 complete compositions.
  Keep related movements/cycle members in the same development or reserved cohort.
- MXL supplies independent MusicXML. Export MSCX through a pinned MuseScore build,
  preserving notation, text, lyrics, and credits. Do not use Acorde to prepare these
  held-out shared inputs. Record any exporter error and compare with original source.
- Preserve input loss and source ambiguity separately from layout defects. Do not
  drop a difficult input, omit a mark, or silently reinterpret a source to pass a gate.
- Source files remain in an external evaluation directory. Preserve upstream license,
  authorship, revision, hash, and attribution; no corpus downloads occur during tests.

## Physical comparison and success conditions

Use A4 portrait, 14 mm horizontal and 16 mm vertical margins, plus a separate Letter
check. Fix the same 1.8 mm staff space for the matched-size comparison. Also evaluate
the public default configuration independently. Music glyphs may differ in design;
the comparison must not require pixel identity with Verovio.

Proposed print typography floors, fixed before implementation: 4.05 mm font size for
lyrics, 3.24 mm for expression/tempo text and chord names, and 2.7 mm for measure and
ending numbers. These are role-specific engineering targets; font size alone does not
establish legibility. Record actual ink bounds and visual readability as well.

1. **Notation correctness:** zero unexplained omitted/wrong essential marks, wrong
   pitch/voice association, page-edge clipping, or confirmed reading-obstructing
   collisions on all development and final reserved inputs. Count split span segments
   by source ownership, not by raw SVG group counts. Review ambiguous source notation
   against the original rather than accepting either renderer as a gold standard.
2. **Legibility:** preserve requested staff space and typography floors without
   hiding marks. Inspect every page at physical-scale equivalent with detailed crops
   for dense regions. Count unintended text/staff-line intersections, stems, beams,
   articulations, slurs and ties as well as the existing text/notehead screen.
   Page count is secondary to correctness and readability; record utilization and
   avoid unexplained near-empty final pages or excessive inter-system stretching.
3. **Assistant review:** per score and page record source fidelity, spacing, typography,
   collisions and page use; compare randomized A/B filenames where practicable, but
   disclose prior familiarity and the single implementing reviewer's lack of independence.
   Do not compute human-preference confidence intervals from one assistant's ratings.
   Pass only if no unresolved material Acorde disadvantage remains in any category.
4. **Generalization and reproducibility:** freeze candidate source/binary/font hashes
   before opening final reserved renders. Require each of the four input groups to pass,
   record every exclusion/failure, and make no overall claim from an aggregate alone.
   After a reserved score informs a fix, mark the cohort as development and select a
   disjoint cohort before another final gate. Require native/WASM placement agreement,
   macOS/Linux/Windows tests, and same-host performance/memory measurements. Missing
   platform evidence remains pending, not a pass.

## Implementation sequence

1. Measured text and glyph bounds shared with rendering, in staff-space/mm units.
2. Minimum/ideal rhythmic-column and measure widths; deterministic measured system
   breaks that preserve authored breaks, pickup, multirests and keep-together ranges.
3. Per-system collision resolution and height measurement before pagination; fixed
   staff space, bounded reflow, explicit diagnostics for infeasible constraints.
4. Shared final placement for SVG/PDF, music-glyph outlines, text-font resources and
   full-page output verification. Preserve the existing layout ownership contracts.
5. Default and matched-size development runs, then frozen reserved evaluation.

Core retains score semantics only. Layout owns neutral geometry and page planning;
renderers provide glyph/font measurements without filesystem or OS dependencies.
New layout behavior begins opt-in. Preserve existing defaults until the gates pass.

## Baseline observations

The [2026-11-15 rerun](archive/print-parity-baseline-v1.json) reproduces 18 pages / 54
systems for Acorde and 16 / 40 for Verovio. Acorde lyrics remain 3.08–3.42 mm.
The run uses debug binaries, Tuffy.ttf and the existing eight-measure density option;
it is a geometry comparison, not a release-performance result.

Assistant inspection of Aloha Oe page 1 found lyrics from the Voice staff extending
into the following Women staff in the second system. The old bounding-box screen
reports zero text/notation candidates because staff lines are not included in its
notation selector. This is an unresolved baseline readability defect, and demonstrates
why candidate counts cannot substitute for visual inspection.

Current gate status: **1 pending, 2 pending, 3 pending, 4 pending**.

The frozen v20 run opened all 24 inputs. Fourteen produced Acorde PDFs and ten failed;
Verovio rendered all 24. The independent shared-MusicXML pitched-event audit matched
all 24, but this did not establish correctness of hidden objects, tuplets, text, or PDF
visibility. The complete cohort is now development data, before any fixes informed by
its outputs. See the [freeze](archive/print-parity-freeze-v20.json),
[results](archive/print-parity-holdout-v20.json), and
[retirement receipt](archive/print-parity-holdout-v20-status.json).
The next final gate requires a separately selected disjoint cohort.

A [second 24-input selection](../benchmarks/print/parity-holdout-selection-v2.json)
now pins six inputs per group, using a fixed SHA-256 ordering of metadata without
file-size or notation filters. Related works/cycles and matching imported fixtures
are excluded. The selection script and metadata hashes record the sampling rule.
[All source blobs and SHA-256 hashes](archive/print-parity-holdout-source-hashes-v2.json)
are verified; their score contents and renderings remain unopened until the next
candidate and font freeze. Selection is not an evaluation result.

Subsequent development exposed valid empty outline paths rejected by PDF, missing
inline music glyphs, lost Roman-numeral/custom harmony spelling, hidden rests printed
by the PDF backend, and lost tuplet display instructions. Cross-staff stems and beam
digits were incorrectly treated as independent staff-gap requirements, causing
unbounded reflow. These repairs remain under qualification. The reflow bound is now
16 passes. Cross-staff slur/hairpin crossings remain visible for review; they are not
silently excluded from the visual gate. Crowded directions may move outside the
grand staff while retaining their source part and temporal ownership.

## Final holdout v3 selection (#499)

A [third 24-input selection](../benchmarks/print/parity-holdout-selection-v3.json) is
disjoint from v1 and v2. Its piano inputs come from three DCMLab corpora that neither
earlier cohort used (Grieg, Tchaikovsky, Dvořák). Vocal, chamber and part inputs come
from the same pinned OpenScore revisions, excluding every v1 and v2 work and the
matching imported fixtures. [`select_final_v3.py`](../benchmarks/print/select_final_v3.py)
reproduces it from blob-less clones; it reads tree listings and selected blob sizes only.
[All 24 source hashes](archive/print-parity-holdout-source-hashes-v3.json) are verified.
The [protocol](../benchmarks/print/parity-holdout-protocol-v3.json) fixes Verovio 6.4.1,
A4 margins, a 1.8 mm staff space and eight measures per system. Score contents and
renderings are unopened. The cohort runs once, after the candidate freeze and after
#498 closes; selection is not an evaluation result.

## Retired-cohort development rerun (candidate v41)

The [v41 rerun](archive/print-parity-development-v41.json) produced all 24 Acorde
PDFs, versus 14 in v20. All 41,610 pitched events matched the shared MusicXML
inventory. Page-edge, text/notehead, text/text and lyric/dynamic staff-line screens
were zero, but 47 text/curve candidates remained (including articulations, ties,
beams and ornaments). These are unresolved screening candidates, not 47 confirmed
engraving defects. The assistant confirmed collisions in the C. P. E. Bach and
Schumann piano pages. Brahms used 16 Acorde pages versus 8 Verovio pages, with
excessive spacing still under investigation. This candidate does not pass the gates.

The [development repair receipt](archive/print-parity-development-repairs-v41.json)
records 1,166 tests in 45 suites before the later geometry repairs and 13 measured
print integration tests after them. The latter include shared filled unison heads,
visible tuplet counts, and sampled slur clearance on the full Brahms fixture.
Final native/WASM, cross-platform, default/Letter, performance, and complete visual
qualification remain pending. Frozen v41 binaries were retained with a separate
hash-checked copy receipt; v20 intermediate PDFs/HTML/native JSON were losslessly
compressed after checking they were not open, with original and archive hashes.

The [v43 four-input diagnostic](archive/print-parity-diagnostic-v43.json) clears
those four inputs' automatic screens after adding articulation/beam/tie obstacles
and per-staff spacing for interleaved rhythms. All 7,457 pitched events match.
C. P. E. Bach shrank from two pages to one; Brahms from sixteen to twelve versus
Verovio's eight. Two first pages were inspected; complete visual review and the
remaining corpus rerun are still pending. The v44 source only factors a type alias
and collapses an equivalent conditional after this diagnostic. Its first Clippy
attempt failed from disk exhaustion, so that attempt is not a successful check.
After losslessly archiving completed older-candidate files, the identical v44 retry
passed all-feature, all-target release Clippy for core, io, layout, render-svg, PDF
and WASM with warnings denied. The final cross-platform check is separate.

## Authored dynamic placement and integrated checks (candidate v47)

The v44 macOS release workspace run passed 2,296 tests in 94 suites, with one
existing ignored test. The branch then incorporated main at `ed6c6d0f`; the only
merge conflict was the two independent Unreleased changelog additions, both retained.
CI on that merge ran the tests but failed the three OS jobs during Clippy on two
Rust 1.100 `chunks_exact_to_as_chunks` warnings. The equivalent `as_chunks` calls
now replace those expressions; that CI failure is not a three-platform pass.

Development PDF inspection found that explicit MusicXML dynamic placement was
discarded. The optional `Note::dynamic_above` field and `SetDynamicPlacement`
preserve it through import, edit/undo/redo and export. Direction dynamics resolve
against the physical written staff, including cross-staff beams. Annotation bands
also follow that staff. In measured print, an unspecified expression on a lyric-free
upper staff of a multi-staff part starts below its staff; explicit sides retain
priority. Crowded interior text can still move outside that same part.
The targeted checks pass: five MusicXML dynamic/offset round-trip tests, the core
backward-compatibility/undo test, sixteen measured-print tests, and six-crate
all-feature/all-target release Clippy on local Rust 1.97. The CI lint repair still
needs its Rust 1.100 rerun. All-page, native/WASM and reserved-corpus gates remain pending.

Brahms remains twelve pages in this diagnostic. The first page's dynamic is restored
above the lower piano staff; `legato` is now below the piano rather than among the
viola annotations. This is one-page development inspection, not a complete review.
The shared source also has an explicitly 70%-sized viola staff in Verovio while
Acorde currently prints it at full size. Median staff-space reporting hides this
difference. Subsequent matched-size comparisons must report every staff's size and
separate authored-size output from a common physical-size comparison; the original
eight-page Verovio result is not an equal-all-staves-size paper-use benchmark.
Setting only explicit staff-size percentages to 100 in a separate shared input
produces eleven Verovio pages. The normalization receipt verifies that every other
parsed source element is unchanged. The authored input remains retained separately.
The screening HTML now declares UTF-8: earlier live-text Verovio screening could
misdecode non-ASCII lyrics, so its text-collision counts need rerunning. The separate
PDF review generator already declared UTF-8 and is not affected by this HTML fix.

## Equal-size rerun and hidden notation repairs (candidates v47–v49)

The [24-input rerun](archive/print-parity-development-v47.json) succeeds for both
engines at a shared 1.8 mm staff size: Acorde uses 210 pages and Verovio 182.
All 41,610 pitched events match. Acorde has no page-edge, text/notehead, text/text,
lyric/staff or dynamic/staff candidates, but three text/curve candidates remain.
The [original ten inputs](archive/print-parity-original-development-v47.json)
produce sixteen pages per engine and match 2,159 pitched events. Their historical
Acorde MSCZ conversion is retained; this does not establish independent MSCZ fidelity.

[Native/WASM placement checks](archive/print-parity-wasm-development-v47.json)
pass all 34 development inputs at tolerance 0.0001, with maximum coordinate
variation 0.00000733. This is geometric agreement, not a source-fidelity or visual
pass. [CI on d65041b3](archive/print-parity-ci-v47.json) passes the three OS test
jobs, browser contracts and measured-print Chrome tests. The WASM build job fails
its size gate: 7,338,641 bytes against 7,220,000. The next candidate records this
increase, narrows the full-profile gate to 7,380,000, and adds a separate release
build and size gate for opt-in measured print. These new gates still require CI.

The three candidates came from Gossec RH 189 page 8. Source inspection found
nonprinting notation containers: across the 34 inputs these contain 560 tuplet
endpoints and 91 articulation containers. The v49 repair preserves hidden
articulations as performance data and optional JSON indices, with validated editing,
undo/redo and separate hidden MusicXML containers on export. Hidden tuplets retain
their timing but suppress both number and bracket. This covers these two notation
kinds; it is not universal support for every possible hidden notation element.

Fingerings and technique text now participate in measured collision clearance.
Fingerings start next to their owning staff and move only to clear actual ink.
The [Gossec diagnostic](archive/print-parity-hidden-notations-v49.json) has no
text/curve candidates on all eighteen pages. Assistant inspection of page 8 confirms
that the three second-violin fingerings sit near that staff and the hidden
first-violin tuplets are absent. This is a one-page review, not an all-page pass.
The [subsequent page 1–2 review](archive/print-parity-gossec-review-v49.json)
finds additional material defects: above-staff bowing symbols are inverted, short
grace-note slurs reach the main-note stem tip, and system-start measure numbers
need clearance from clefs. The full-page review therefore fails this candidate.
The v49 workspace run also stopped at a missing embedded fixture mapping after
258 round-trip tests passed. That mapping is now supplied for both new fixtures;
v50 additionally preserves new note print fields in score diffs/patches and melodic
voice copying. Its full workspace run is pending.
Current-candidate full-corpus, native/WASM, default/Letter, final reserved input,
performance and complete assistant review remain pending. All four gates stay pending.

## Gossec page correction under review (post-v49 working candidate)

The renderer now keeps up-bow and down-bow shapes upright on either side of a
staff, puts system-start measure numbers clear of the clef, and anchors short
grace-note connectors at noteheads. Grace stems no longer pull the anchor of a
longer phrase slur to a distant tip. The span drawing and collision placement
pass share the same final curve. The Gossec regression checks both the short
connector and the longer, authored curve.

The source has two numbered slurs beginning on the same grace note in measure
2. Their MusicXML Bézier Y values imply a short curve below and a longer curve
above. The latter initially appeared unusually high in Acorde. Assistant
inspection of the source reversed an exploratory idea to put it below; the
working correction retains the authored sides and reduces its excess height.
This distinction matters because Verovio's preferred shape alone cannot
override the source.

Physical A4 PDFs of Gossec were regenerated with Verovio 6.4.1 and Acorde's
measured path. The [partial review and artifact hashes](archive/print-parity-gossec-working-review.json)
cover inspected Acorde pages 1, 2 and 8. These show the corrected bowing,
grace slurs, measure numbers and earlier fingering repair. The page-use result
remains open: Acorde uses 18 pages against Verovio's 16, and its opening page
has two systems against three. A trial reducing the initial staff gap to 4.5
staff spaces increased Acorde's total to 19 pages and was reverted. A full
source/ink audit and all-page physical review are still required. These pages
are development evidence only, not a reserved-corpus pass.

The [ea80a7d5 development rerun](archive/print-parity-development-ea80.json)
renders all 24 retired inputs from the [preparation receipt](archive/print-parity-development-preparation-ea80.json).
At the shared 1.8 mm staff size, Acorde uses **213 pages** and Verovio **179**.
The [independent pitched-event audit](archive/print-parity-development-audit-ea80.json)
matches 41,610 written events on the prepared MusicXML, including voice,
onset, duration, spelling, grace/cue/hidden state and per-pitch ties. Automatic
page-edge, text/notehead, text/text, lyric/staff, dynamic/staff and sampled
text/curve screens report zero Acorde candidates. Those screens do not inspect
all ink or prove the notation complete. Raw mark-count shortfalls appear in ten
scores and need source-ownership review; several scores also have substantially
more Acorde pages, including one vocal score at 13 versus 8 and a quartet at
36 versus 25. The current comparison is therefore **not a gate pass**.

MuseScore produced both extracted-part files and diagnostics for this
development rerun; eleven export processes ended with its known teardown crash
after writing nonempty files and were recorded as such, not as clean exits.
One extracted part has two pitched events assigned to a
different voice number in the exported MusicXML than in the source. The
prepared MusicXML is the common renderer input, so the 41,610-event agreement
does not resolve that source-to-export difference. Thirteen prepared input hashes
also differ from the historical v47 preparation; page-count changes between
those runs are not attributed solely to the renderer.

Follow-up on the ea80a7d5 shortfall list found outgoing ties with no matching
destination pitch or a following rest. The measured renderer had either
connected one chord tie to an unrelated note or omitted the open end. It now
draws one short partial arc for each tied pitch without asserting a false
connection. In the four affected development scores, raw Acorde tie counts
changed from **15 to 18**, **8 to 10**, **39 to 41**, and **16 to 17**; source
start counts are respectively 18, 10, 40, and 17. A split tie can yield more
than one drawn segment, so this is a candidate-screen repair rather than a
complete tie-fidelity audit. The full development rerun and source check must
be repeated on the new candidate. The other mark shortfalls remain open.

## Development progress (2026-11-15, candidate v18)

The opt-in `font-metrics` renderer and `measured-print` PDF/WASM feature accept
caller-supplied font bytes. Rustybuzz measures and outlines the same shaped text.
The measured API chooses measured system breaks with the configured measure count
as an upper bound and derives actual system heights. The legacy fixed-count/density
selector and nominal system height do not select another algorithm inside this API.
The existing public legacy rendering path remains separate.

Measured rhythmic columns now reserve accidentals on their actual left side.
Per-system reservations consider horizontal overlap before adding adjacent staff
extents. A bounded final-placement pass reserves slurs, tuplets, lyric baselines,
directions and hairpins before pagination. This covers selected generated geometry,
not a proof against every possible collision.

PDF review exposed Harumi 1.23.8 filling text contours independently. The adapter
tessellates compound nonzero fills with pinned Lyon 1.0.22, preserving transparent
counters without painting white over surrounding notation. Regression tests check
painted area and absence of bridge strokes.

Source investigations also fixed empty/ranged written metronome text and surrounding
word order, numbered cross-staff arpeggios, additional-verse lyric connectors, and
placement of numbered slurs sharing endpoints. Playback tempo remains independent
of an empty written metronome value. The model additions have serde defaults;
their public Rust struct-literal compatibility requires a release-version decision.

The [v18 development screen](archive/print-parity-development-v18.json) contains
ten successful outputs: **16 pages / 38 systems**, versus Verovio's 16 / 40.
Staff space is 1.8 mm and lyrics are 4.05 mm. Page-edge, text/notehead, text/text,
lyric/staff, dynamic/staff and sampled text/curve screens (including hairpins)
report zero candidates for Acorde. These are screens, not correctness proofs.

The [assistant review](archive/print-parity-review-v18.json) records all 16 Acorde
PDF pages inspected at physical-scale equivalent. All 16 Verovio page image hashes
match the reference pages inspected earlier. No unresolved reading-obstructing
defect was observed on these development pages. The implementing assistant was
unblinded and familiar with these inputs; this is not an independent preference study.
Disclosed observations include lost second-verse italic styling in Aloha Oe,
OMR-1035's 2.66 mm instrument label, source wedges with missing/duplicate endpoints,
and authored-break policy differences. These were not silently removed from the corpus.

The [independent shared-MusicXML audit](archive/print-parity-source-audit-v18.json)
matches all **2,159 pitched events** in spelling, physical staff, source voice,
onset, duration, grace/cue/hidden state and per-pitch ties. It does not audit every
rest, text or visual mark. The MSCZ development inputs still use Acorde conversion
to shared MusicXML, so this is not independent MSCZ import-fidelity evidence.

The [native/WASM rerun](archive/print-parity-wasm-development-v18.json) matches all
ten canonical scores, layouts and SVG tokens within 0.0001 renderer units;
maximum numerical delta is 0.0000047461. Debug timings are not release benchmarks.
Chrome 157 headless execution passed 67 WASM tests in 20 suites, including actual
measured engraving with the supplied font. The current macOS all-feature workspace
run passed 2,286 tests in 94 suites, with one ignored test. An earlier attempt ran
out of disk during linking; its failure is retained separately from the successful
rerun after removal of this task's unused build caches. Six-crate all-target Clippy
passed. Linux and Windows execution remain pending.

All ten inputs also rendered with default `PrintConfig` inside the measured API
and with Letter paper; their automatic screens are zero. The four-measure default
produces 20 pages and Letter/eight-measure mode 16 pages. These are distinct
configurations, not claims about the unchanged legacy default renderer.
The [variant review](archive/print-parity-variants-review-v18.json) covers 67
pages, reusing exact raster hashes for unchanged A4 Verovio pages. Magnified
inspection exposed repeat dots too close to the barline strokes in OMR-1033 and
Freilachs. This supersedes the earlier no-obstruction observation for those
marks: v18 is not a development pass. Candidate v20 separates the strokes and
dots and increases the measured trailing reservation; its rerender is pending.

The release WASM development benchmark records two warmups and nine samples
per engine/input in separate Node processes on the same host. Acorde median
parse/render times range from 5.1 to 36.4 ms versus 8.6 to 82.5 ms for Verovio;
Acorde process maximum RSS is higher (251–422 MiB versus 207–245 MiB).
Concurrent host activity was uncontrolled, and Acorde also serializes canonical
JSON and outlines text. These observations do not establish strict performance
superiority or memory parity. The saved benchmark is the pre-repeat-fix v18
candidate and must be distinguished from the final frozen candidate.

The v18 status above is historical. The entire first 24-input reserved cohort was
opened under the v20 freeze and retired after that run failed, as recorded above.
Corrections informed by those inputs require fresh qualification, a disjoint final
reserved cohort, final-candidate performance/memory and cross-platform execution,
and final artifact integration. Current overall gates remain pending.

## Numbered-wedge development check (after 0bf6a641)

MusicXML could contain two numbered wedges starting at one note, while the legacy
`Note::hairpin_start` held only one. The parser now records each complete wedge as
a typed spanner. Layout uses the typed endpoints without drawing the legacy flag
again; rendering uses each span's placement. A wedge attached to a note beamed
across staves is anchored to that note's displayed staff. MusicXML export retains
number and placement. The release example rendered three previously deficient
development inputs from the same prepared XML and Tuffy font. The [working
receipt](archive/print-parity-hairpin-working-review.json) pins inputs, binary,
PDFs and the one page inspected here.

Raw Acorde hairpin path counts changed from 10 to 11 against 11 source starts
for the piano input; from 102 to 110 against 105 for the vocal input; and from
127 to 139 against 139 for the chamber input. The five extra vocal paths are
continuation segments for wedges crossing system or page breaks. A separate pair
of wedges shares a start note in measure 48. A part/measure start-count screen has no
remaining deficit in these three inputs. This does not prove exact endpoint,
side, timing or page-wide notation fidelity. The assistant inspected vocal page
3 after the cross-staff fix: both short wedges in measures 21 and 22 are now
visible, but their vertical placement and the large lower-page whitespace need
comparison with Verovio and review of the entire score. The full 24-input
development corpus, default/Letter configurations and final reserved cohort have
not been rerun for this candidate. All four gates remain pending.

The vocal score currently has 25 Acorde systems on 13 A4 pages, versus 23
Verovio systems on 8 pages. Measured Acorde system heights on this input range
from about 85 to 106 mm within a 265 mm content height, so many pages cannot
hold a third system at the present staff size and spacing. A local trial reducing
the initial gap for scores with at least three staves from 6 to 4.5 staff spaces
still produced 13 pages; the trial was reverted. The remaining page-use gap
requires source-aware ink and inter-staff geometry review.

## Exterior ink in the top and bottom margins (#498)

Measured print kept all ink inside the 16 mm top and bottom margins. The first
system on a page therefore reserved its tallest ink below the top margin, and
the last system reserved its lowest ink above the bottom margin. Verovio keeps
its staves inside the same margins but lets ink outside the staves extend into
them. In a run allowing up to 16 measures per system, Verovio's first staff line
sat a median 4.5 staff spaces below the top margin on the Wolf quartet, against
7.1 for Acorde.

Measured print now keeps staff lines inside the configured margins and lets ink
outside the outer staves use up to 6 mm of the top and bottom margins
(`EXTERIOR_INK_MARGIN_MM`). Ink stays at least 10 mm from the page edge with
the default margins, above the page number. Text and glyph sizes, the staff
space and the inter-staff gaps are unchanged.

The [measurement](archive/print-page-use-498-v1.json) used 18 of the 24 retired
inputs: the 6 chamber, 6 vocal and 6 piano scores. It used A4, a 1.8 mm staff
space, at most eight measures per system, encoded print breaks stripped for both
engines, and Verovio 6.4.1.

| Candidate | Acorde pages | Verovio pages | Ratio |
| --- | ---: | ---: | ---: |
| main at 446f6d83 | 183 | 156 | 1.173 |
| Exterior ink in margins | 171 | 156 | 1.096 |

The Brahms song (`lc6302395`) fell from 13 to 12 pages and the Wolf quartet
(`sq8812200`) from 35 to 31. No input gained a page. Missing-mark shortfalls,
text/notation, text/text, text/curve, lyric and dynamic screens stayed at zero
for every input.

The margin screen counts 932 elements past the nominal margins after the
change, against 183 before. Before, all 183 were page numbers, which sit in the
bottom margin by design. After, 171 are page numbers. The other 761 are ink
outside the staves: noteheads and ledger lines above the staff, slurs, stems,
measure numbers, articulations, rehearsal marks and first-page titles. All of
them lie between 10.45 mm and 284.69 mm from the top edge, within the 6 mm
allowance. No staff line is in a margin.

The six extracted-part inputs still need a MuseScore-prepared input and were
not rerun. This is development evidence on retired inputs; the v3 holdout has
not been opened.

## Final holdout v3 result (#499): fail

The v3 cohort was run once on 2026-11-28, after #498 closed, from commit
aac0e629 (origin/main). The [candidate freeze](archive/print-parity-freeze-v3.json)
was written before any source was fetched. It holds the selection hash (matching
the protocol), 416 source-file hashes, the release `print_mxl`, `measured_print`
and CLI binaries, the Tuffy font, Verovio 6.4.1 and MuseScore 4.7.5
([`freeze_print_holdout.py`](../scripts/freeze_print_holdout.py)). All 24 fetched
sources matched their pinned blob hashes. [Preparation](archive/print-parity-holdout-v3-preparation.json)
and the [evaluation](archive/print-parity-holdout-v3-evaluation.json) each ran once
without changes to the scripts or their invocations. The evaluation file in the
repository is a compact copy
([`compact_print_holdout_evaluation.py`](../scripts/compact_print_holdout_evaluation.py)):
candidate lists are reduced to counts, and the full file's sha256 is recorded.

Result against the print gate: **fail**.

- `vocal-lc6794671`: Acorde produced no output. `print_mxl` stopped with
  `DirectionTooWide` (a direction wider than the available system width), after
  135 import diagnostics. Verovio rendered it on 9 pages
  ([row](archive/print-parity-holdout-v3-vocal-lc6794671.json)).
- `vocal-lc6570310` and `vocal-lc6425416`: Acorde drew one hairpin fewer than the
  source in each. These are unexplained missing marks until reviewed.
- `piano-op08n08`: MuseScore aborted during conversion ("mutex lock failed",
  exit -6) and wrote no MusicXML, so neither engine was evaluated. This is a
  preparation failure, not an Acorde result.

On the 22 inputs that both engines rendered, Acorde had no element past the page edge, no pitched-event
import differences, staff space 1.7993–1.8007 mm, one text/notation candidate
(`piano-op37a05`) and two text/curve candidates. Elements in the margins ranged
from 11 to 59 on piano and vocal inputs and from 72 to 1,509 on chamber and part
inputs; these include the 6 mm exterior-ink allowance and page numbers. Acorde used
605 pages to Verovio's 399 on those 22 rows. Encoded breaks are kept, so page
counts are reported but are not a gate criterion. The blind visual review was not
run, because the gate had already failed.

Following the run rule, the v3 cohort now retires to development. A later final
claim needs a new untouched cohort and a new freeze.

## Cohort run history (v3 to v113)

Moved verbatim from [engraving parity](engraving-parity.md) on 2026-12-26.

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

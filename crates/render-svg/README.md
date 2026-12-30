# acorde-render-svg

Draw sheet music as SVG without MuseScore or a display. Also usable from Python and JavaScript:
see the [MusicXML to SVG guide](https://github.com/kent-tokyo/acorde/blob/main/docs/guides/render-musicxml-to-svg.md).

Pure Rust/WASM SVG rendering driven by `acorde-core` and `acorde-layout`. The renderer is
deterministic, has no browser or DOM dependency, and never reads font files. It exposes full-score,
layout-aware, per-row, physical print-page, metadata, preflight, and annotation rendering APIs.

The opt-in `parallel` feature makes measured print try its closer line settings on separate
threads: the same output, sooner for some long scores, with more peak memory.

With the opt-in `font-metrics` feature, `engrave_print_pages(&score, &config, font_bytes)`
measures text from a caller-supplied TrueType/OpenType face, chooses measured system
breaks, resolves per-system height, and returns outlined page SVGs plus their exact
`PrintLayoutResult`. It uses 1.8 mm staff space and 4.05 mm lyrics at scale 1.0;
A smaller `config.scale`, down to 0.25, engraves a proportionally larger
sheet and shrinks it to the paper, for scores too tall at full size; other scales return a
typed error. `measures_per_system` is an upper bound (8 is the
matched-size evaluation setting). Measured breaking/heights replace the legacy break
selector and nominal system height within this explicit API. The legacy APIs keep
their existing behavior. Bold and italic text use synthetic weight/slant of the
provided face. `engrave_print_pages_with_fallback_fonts` adds fallback faces for
characters the main face lacks, such as a Japanese font for Japanese titles, credits,
lyrics and instrument names. Pass the returned layout and pages to `acorde_pdf::export_print_layout_pdf`
for matching PDF geometry. See [the qualification protocol](../../docs/engraving-parity.md)
for evidence and remaining limits; this feature does not yet carry an overall parity claim.

For an editing view, `engrave_print_preview_pages` engraves the score once, without the
search for better system and page breaks. It is about 2.5 to 4 times faster on long scores;
export with `engrave_print_pages`.

Inline SMuFL and Unicode music symbols in measured print text use the bundled
"Acorde Music Text" face, a 0.66 MB subset of Bravura Text 1.482 made by
`scripts/subset_music_font.py` (renamed as the SIL Open Font License requires). It leaves out
Latin letters and the staff-position characters U+EB90–EB9F with their ligatures; those now
return a missing-glyph error. Ordinary text uses the caller's face; missing glyphs still return
a typed error. The font is outlined into SVG/PDF and requires no installed fonts. The pinned
upstream hash and the license are in [`fonts/bravura-text`](fonts/bravura-text). The public
`TextFont::new` API stays strictly bound to its caller-supplied face.

The legacy APIs emit notation as font-independent geometry. Text, lyrics, chord symbols, and host annotation
marks remain SVG text, so callers own font choice, font metrics, embedding, and publication
typography. The renderer validates non-finite geometry, invalid XML characters, unsupported glyph
requests, malformed TAB positions, and bounded annotation/text inputs before emitting SVG.

```rust
use acorde_core::Score;
use acorde_render_svg::{render_svg, SvgRenderOptions};

let svg = render_svg(&Score::default(), &SvgRenderOptions::default())?;
# let _ = svg;
# Ok::<(), acorde_render_svg::RenderError>(())
```

`render_preview_svg` renders only the first measures of a score on one small system, without
score-level text, for song lists and file pickers:

```rust
use acorde_core::Score;
use acorde_render_svg::{render_preview_svg, PreviewOptions};

let preview = render_preview_svg(&Score::default(), &PreviewOptions::new(4).with_width(320.0))?;
# let _ = preview;
# Ok::<(), acorde_render_svg::RenderError>(())
```

## Built-in symbols

Clefs, accidentals, flags, rests, open noteheads, time signatures, dynamics, tuplet numbers,
fermatas, turns, mordents and braces are outlines of [Leland](https://github.com/MuseScoreFonts/Leland),
MuseScore's music font, written as plain `<path>` elements: no font file is loaded and none has to
be installed. The outlines ([`src/outlines.rs`](src/outlines.rs)) are © MuseScore BVBA under the
SIL Open Font License 1.1 ([license](fonts/leland-outlines/LICENSE.txt)), which asks that its
notice travel with software that contains them. Scores you render are not affected by it.
`scripts/generate_glyph_outlines.py` regenerates the file.

## SMuFL music fonts (opt-in)

`SvgRenderConfig::new(options).with_smufl_font("Bravura")` draws music symbols as SMuFL code
points in `<text font-family="Bravura" font-size="…">` elements instead of vector paths. This API
requires the host to load the family (for example with CSS `@font-face`). Without the setting the
built-in outlines are used.

- Mapped: G/F/C/percussion clefs; black, half, whole and breve noteheads plus X, plus, diamond,
  triangle and slash heads; whole to 128th and breve rests; flats, naturals, sharps, double sharps
  and double flats; combined 8th–128th flags; time-signature digits and common/cut time; dynamic
  letters; staccato, accent, tenuto, marcato, staccatissimo, fermata, breath mark, caesura; bows,
  harmonic, open string, stopped and snap pizzicato; trill, mordent, inverted mordent, shake, turn
  and inverted turn.
- Everything else stays vector: stems, beams, barlines, ledger lines, slurs, ties, the longa,
  longa rests, microtone markers, tuplet numbers, trill lines, segno and coda signs and the
  remaining articulations.
- Each glyph sits on its SMuFL origin: baseline on the staff line or pitch, one em equal to four
  staff spaces. Articulations and ornaments are centred on the vector anchor using Bravura's
  bounding boxes, so other fonts may sit slightly higher or lower.
- Layout is unchanged: spacing still uses the vector glyph widths, so a wider or narrower font
  glyph can crowd or leave extra space next to its neighbour.
- `glyph_coverage_for(&SvgGlyphSource::Smufl { .. })` reports the resource id
  `smufl:<family>`. `render_print_page_svgs_with_glyphs` accepts the source for print pages. A page
  may then declare `GlyphResourcePolicy::HostProvided("smufl:<family>")`.
- PDF export does not support SMuFL text yet. `acorde-pdf` rejects such SVG with
  `PdfError::MusicFontText` instead of printing missing glyphs (see `docs/pdf-export.md`).

For source files with unspecified eighth-note beams, use
`render_svg_with_config(&score, &SvgRenderConfig::new(options).with_auto_beams())`.
This groups short notes by the active meter for display only. Authored beams and explicit
unbeamed marks are preserved; the score and interchange exports are unchanged. To store the
same groups in the score instead, call `acorde_core::Score::apply_auto_beams` before rendering.

## Host integration

Interactive output includes stable note-address hooks. `render_svg_metadata` supplies the matching
typed note, text, TAB, and technique data; call `svg_contract_version()` before consuming fields
added by later releases. `render_preflight()` reports source-located capability issues before a
host mounts SVG. Rows can be rendered independently for virtualized views.
`render_print_page_svgs()` accepts a validated `PrintLayoutResult` and emits one millimetre-sized
SVG per page using its system breaks and positions. Unsupported host resources return an error.
The matching vector PDF path is in `acorde-pdf`.

`RenderAnnotation` permits bounded, deterministic host text marks. Hosts supply their own
viewport geometry and can opt into the renderer's priority-based collision pass; the renderer does
not infer text metrics. Missing authored TAB positions render as an explicit marker rather than a
guessed string/fret.

Ties never cross a rest, microtones retain exact cents as explicit markers, and unpitched notes
retain display placement without inventing a percussion sound identity. These are bounded semantic
projections, not claims of font-aware publication engraving.

See the [browser contract](../../docs/browser-rendering.md) for the WASM boundary and the
[security contract](../../docs/security/threat-model.md) for SVG and annotation input rules.

[API documentation](https://docs.rs/acorde-render-svg) · [Repository](https://github.com/kent-tokyo/acorde)

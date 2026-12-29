#!/usr/bin/env node
// Report text that stands on other text or on noteheads in rendered SVG.
//
//   node scripts/check_svg_overlaps.mjs FILE.svg...
//
// Boxes come from the browser's own layout, so this reads what a viewer sees. Only the ink
// that overlaps by more than a pixel counts. Exits 1 when anything is reported.
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

const { chromium } = createRequire(import.meta.url)("playwright");
const TEXT = [
  "chord-symbol",
  "lyric",
  "fingering",
  "dynamic",
  "measure-text",
  "measure-number",
  "metronome",
  "tempo",
  "rehearsal",
];
const files = process.argv.slice(2);
if (files.length === 0) {
  console.error("usage: check_svg_overlaps.mjs FILE.svg...");
  process.exit(2);
}

const browser = await chromium.launch();
const page = await browser.newPage();
let total = 0;
for (const file of files) {
  await page.setContent(readFileSync(file, "utf8"));
  const found = await page.evaluate((kinds) => {
    const box = (element) => {
      const r = element.getBoundingClientRect();
      // A text box reserves room above and below its letters.
      const pad = element.tagName === "text" ? r.height * 0.2 : 0;
      return { l: r.left, r: r.right, t: r.top + pad, b: r.bottom - pad };
    };
    const select = (name) => [...document.querySelectorAll(`.acorde-${name}`)];
    const texts = kinds.flatMap((kind) =>
      select(kind).map((element) => ({ kind, element, ...box(element) })),
    );
    const heads = select("notehead").map((element) => ({ kind: "notehead", element, ...box(element) }));
    const hit = (a, b) => Math.min(a.r, b.r) - Math.max(a.l, b.l) > 1 && Math.min(a.b, b.b) - Math.max(a.t, b.t) > 1;
    const out = [];
    const label = (x) => `${x.kind} "${x.element.textContent.trim().slice(0, 24)}" at ${Math.round(x.l)},${Math.round(x.t)}`;
    texts.forEach((a, i) => {
      for (const b of texts.slice(i + 1)) {
        if (!a.element.contains(b.element) && !b.element.contains(a.element) && hit(a, b)) out.push(`${label(a)} / ${label(b)}`);
      }
      for (const b of heads) if (hit(a, b)) out.push(`${label(a)} / ${label(b)}`);
    });
    return out;
  }, TEXT);
  for (const line of found) console.log(`${file}: ${line}`);
  total += found.length;
}
await browser.close();
console.log(`${total} overlap(s) in ${files.length} file(s)`);
process.exit(total ? 1 : 0);

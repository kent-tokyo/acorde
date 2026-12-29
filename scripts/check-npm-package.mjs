#!/usr/bin/env node
// Pack the built `acorde-wasm` npm package, install the tarball into a scratch project,
// and use both entry points the way a consumer would.
//
//   node scripts/check-npm-package.mjs [<package dir>]

import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const pkg = resolve(process.argv[2] ?? join(root, "target", "npm", "acorde-wasm"));
const scratch = mkdtempSync(join(tmpdir(), "acorde-npm-check-"));
const run = (cmd, args, cwd) => execFileSync(cmd, args, { cwd, stdio: ["ignore", "pipe", "inherit"] }).toString();

run("npm", ["pack", pkg, "--pack-destination", scratch], scratch);
const tarball = readdirSync(scratch).find((name) => name.endsWith(".tgz"));
writeFileSync(join(scratch, "package.json"), JSON.stringify({ name: "check", private: true, type: "module" }));
run("npm", ["install", "--no-audit", "--no-fund", "--ignore-scripts", `./${tarball}`], scratch);

const abc = "X:1\\nT:npm check\\nM:4/4\\nL:1/4\\nK:C\\nC D E F | G A B c | c B A G | F E D C |]\\n";
const check = `
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import assert from "node:assert/strict";
import init, * as web from "acorde-wasm";
import * as nodeEsm from "acorde-wasm/node";

const require = createRequire(import.meta.url);
const nodeCjs = require("acorde-wasm/node");
const wasm = readFileSync(require.resolve("acorde-wasm/acorde_wasm_bg.wasm"));
await init({ module_or_path: wasm });

const abc = "${abc}";
for (const api of [web, nodeEsm, nodeCjs]) {
  const svg = api.parse_abc_render_svg(abc, "{}");
  assert.ok(svg.startsWith("<svg"));
  // Preview bindings exist from 3.2.0; older tags can still be packaged.
  if (typeof api.parse_abc_preview_svg === "function") {
    const preview = api.parse_abc_preview_svg(abc, JSON.stringify({ measures: 2, width: 320 }));
    assert.ok(preview.includes('width="320.00"'));
    assert.ok(preview.includes("1 systems"));
  }
  assert.equal(JSON.parse(api.parse_abc(abc)).metadata.title, "npm check");
}
assert.equal(require("acorde-wasm/package.json").name, "acorde-wasm");
// The browser player ships from 3.3.0; older tags can still be packaged.
if (typeof web.ScoreSynth === "function") {
  const { AcordePlayer } = await import("acorde-wasm/player");
  assert.equal(typeof AcordePlayer.create, "function");
  const soundfont = readFileSync("${join(root, "tests", "fixtures", "UprightPianoKW-small-20190703.sf2").replaceAll("\\", "/")}");
  if (typeof web.load_reed_recordings === "function") {
    web.load_reed_recordings(readFileSync(require.resolve("acorde-wasm/reeds.bin")));
    assert.equal(web.score_uses_free_reeds(web.parse_abc(abc)), false);
  }
  const synth = new web.ScoreSynth(web.parse_abc(abc), "", soundfont, 16000);
  const left = new Float32Array(4096);
  const right = new Float32Array(4096);
  assert.equal(synth.render(left, right), 4096);
  assert.ok(left.some((sample) => Math.abs(sample) > 1e-3));
  if (typeof synth.set_rate === "function") {
    synth.seek_secs(0);
    synth.set_part_gain(0, 0);
    assert.equal(synth.render(left, right), 4096);
    assert.ok(left.every((sample) => Math.abs(sample) < 1e-6));
    synth.set_rate(2);
    synth.set_range_secs(1, 1.5);
    assert.equal(synth.render(left, right), 4000);
    assert.equal(synth.render(left, right), 0);
  }
  synth.free();
}
console.log("acorde-wasm npm package: web and node entry points work");
`;
writeFileSync(join(scratch, "check.mjs"), check);
process.stdout.write(run("node", ["check.mjs"], scratch));

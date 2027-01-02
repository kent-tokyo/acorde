#!/usr/bin/env node
// Build the `acorde-wasm` npm package from crates/wasm.
//
//   node scripts/build-npm-package.mjs [--out <dir>] [--skip-build] [--no-opt]
//
// The package holds two wasm-pack builds of the same bindings:
//   web/   --target web     ES module with an async `init()`; browsers, Vite, webpack 5
//   node/  --target nodejs  CommonJS that loads the .wasm synchronously; Node.js
// The version comes from the Cargo workspace, so the npm and crates.io versions match.
// Requires wasm-pack and the wasm32-unknown-unknown Rust target.

import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const outIndex = args.indexOf("--out");
const out = resolve(outIndex >= 0 ? args[outIndex + 1] : join(root, "target", "npm", "acorde-wasm"));
const skipBuild = args.includes("--skip-build");
// --no-opt skips wasm-opt (larger .wasm) for local checks where binaryen is unavailable.
const noOpt = args.includes("--no-opt");

function workspaceVersion() {
  const cargo = readFileSync(join(root, "Cargo.toml"), "utf8");
  const section = cargo.split(/^\[workspace\.package\]\s*$/m)[1] ?? "";
  const match = section.match(/^version\s*=\s*"([^"]+)"/m);
  if (!match) throw new Error("workspace.package.version not found in Cargo.toml");
  return match[1];
}

const targets = [
  { dir: "web", target: "web", type: "module" },
  { dir: "node", target: "nodejs", type: "commonjs" },
];

if (!skipBuild) {
  rmSync(out, { recursive: true, force: true });
  for (const { dir, target } of targets) {
    execFileSync(
      "wasm-pack",
      [
        "build",
        join(root, "crates", "wasm"),
        "--release",
        "--target",
        target,
        "--out-dir",
        join(out, dir),
        "--out-name",
        "acorde_wasm",
        ...(noOpt ? ["--no-opt"] : []),
      ],
      {
        stdio: "inherit",
        // Whole-program optimization: about 5% smaller .wasm with identical output. Set
        // here, not in Cargo.toml, so that it does not slow every release build in CI.
        env: { ...process.env, CARGO_PROFILE_RELEASE_LTO: "fat", CARGO_PROFILE_RELEASE_CODEGEN_UNITS: "1" },
      },
    );
  }
}

for (const { dir, type } of targets) {
  const sub = join(out, dir);
  if (!existsSync(join(sub, "acorde_wasm_bg.wasm"))) {
    throw new Error(`missing ${dir} build in ${sub}`);
  }
  // wasm-pack writes its own package.json, README and .gitignore per build; the package
  // has one manifest at the root. A one-field package.json keeps each folder's module type.
  for (const file of ["README.md", ".gitignore", "LICENSE-MIT", "LICENSE-APACHE"]) {
    rmSync(join(sub, file), { force: true });
  }
  writeFileSync(join(sub, "package.json"), `${JSON.stringify({ type }, null, 2)}\n`);
}

const version = workspaceVersion();
const manifest = {
  name: "acorde-wasm",
  version,
  description:
    "Sheet music in JavaScript: parse MusicXML, MIDI, ABC, MEI, MuseScore and Guitar Pro, render SVG, analyze and play, in the browser and Node.js (WebAssembly)",
  license: "(MIT OR Apache-2.0) AND CC-BY-4.0",
  author: "kent-tokyo",
  homepage: "https://github.com/kent-tokyo/acorde/blob/main/docs/without-rust.md",
  repository: {
    type: "git",
    url: "git+https://github.com/kent-tokyo/acorde.git",
    directory: "crates/wasm",
  },
  bugs: "https://github.com/kent-tokyo/acorde/issues",
  keywords: [
    "music", "notation", "sheet-music", "music-notation", "score", "musicxml", "mxl", "midi", "abc", "abc-notation",
    "musescore", "mscz", "guitar-pro", "mei", "svg", "wasm", "webassembly", "music-player", "music-analysis",
  ],
  main: "./node/acorde_wasm.js",
  module: "./web/acorde_wasm.js",
  types: "./web/acorde_wasm.d.ts",
  exports: {
    ".": {
      types: "./web/acorde_wasm.d.ts",
      default: "./web/acorde_wasm.js",
    },
    "./web": {
      types: "./web/acorde_wasm.d.ts",
      default: "./web/acorde_wasm.js",
    },
    "./node": {
      types: "./node/acorde_wasm.d.ts",
      default: "./node/acorde_wasm.js",
    },
    "./player": {
      types: "./player.d.ts",
      default: "./player.js",
    },
    "./acorde_wasm_bg.wasm": "./web/acorde_wasm_bg.wasm",
    "./reeds.bin": "./reeds.bin",
    "./package.json": "./package.json",
  },
  files: ["web", "node", "player.js", "player.d.ts", "README.md", "LICENSE-MIT", "LICENSE-APACHE", "LICENSE-LELAND-OFL", "ATTRIBUTION-REEDS.md", "reeds.bin"],
  engines: { node: ">=18" },
};

mkdirSync(out, { recursive: true });
writeFileSync(join(out, "package.json"), `${JSON.stringify(manifest, null, 2)}\n`);
copyFileSync(join(root, "npm", "README.md"), join(out, "README.md"));
for (const file of ["player.js", "player.d.ts"]) {
  copyFileSync(join(root, "npm", file), join(out, file));
}
copyFileSync(join(root, "LICENSE-MIT"), join(out, "LICENSE-MIT"));
copyFileSync(join(root, "LICENSE-APACHE"), join(out, "LICENSE-APACHE"));
// The built-in music symbols are outlines of the Leland font.
copyFileSync(
  join(root, "crates/render-svg/fonts/leland-outlines/LICENSE.txt"),
  join(out, "LICENSE-LELAND-OFL"),
);
// The recorded accordion reeds, loaded by the player at run time, are CC BY 4.0.
// Tags made before `reeds.bin` was split out have it compiled into the WebAssembly.
if (existsSync(join(root, "crates/soundfont/assets/reeds.bin"))) {
  copyFileSync(join(root, "crates/soundfont/assets/reeds.bin"), join(out, "reeds.bin"));
}
copyFileSync(join(root, "crates/soundfont/assets/ATTRIBUTION.md"), join(out, "ATTRIBUTION-REEDS.md"));
console.log(`acorde-wasm ${version} package ready in ${out}`);

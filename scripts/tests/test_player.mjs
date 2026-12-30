// Call-order tests for npm/player.js, without a browser or the WASM build.
// The same properties are model-checked in formal/tla/Player.tla.
//
//   node --test scripts/tests/test_player.mjs

import { test, after } from "node:test";
import assert from "node:assert/strict";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const scratch = mkdtempSync(join(tmpdir(), "acorde-player-"));
mkdirSync(join(scratch, "web"));
writeFileSync(join(scratch, "package.json"), '{"type":"module"}');
copyFileSync(fileURLToPath(new URL("../../npm/player.js", import.meta.url)), join(scratch, "player.js"));
writeFileSync(join(scratch, "web", "acorde_wasm.js"), "export class ScoreSynth {}\n");
const { AcordePlayer } = await import(pathToFileURL(join(scratch, "player.js")));
after(() => rmSync(scratch, { recursive: true, force: true }));

// Intervals still running, so a leaked one is visible.
const timers = new Set();
let nextTimer = 1;
globalThis.setInterval = () => {
  timers.add(nextTimer);
  return nextTimer++;
};
globalThis.clearInterval = (id) => timers.delete(id);

const node = () => ({
  connect() {},
  disconnect() {},
  start() {},
  stop() {},
  gain: { value: 1, setValueAtTime() {}, exponentialRampToValueAtTime() {} },
  frequency: { value: 0 },
});

function setup({ suspended = false } = {}) {
  timers.clear();
  let resume;
  const context = {
    state: suspended ? "suspended" : "running",
    currentTime: 0,
    sampleRate: 48000,
    resume: () => new Promise((done) => (resume = () => ((context.state = "running"), done()))),
    createGain: node,
    createBufferSource: node,
    createOscillator: node,
    createBuffer: () => ({ copyToChannel() {} }),
  };
  let freed = false;
  const use = () => assert.ok(!freed, "synthesizer used after free()");
  let position = 0;
  const synth = {
    duration_secs: () => (use(), 10),
    seek_secs: (s) => (use(), (position = s)),
    position_secs: () => (use(), position),
    render: (left) => (use(), (position += left.length / 48000), left.length),
    sounding_notes_json: () => (use(), "[]"),
    set_looping: () => use(),
    free: () => (freed = true),
  };
  const player = new AcordePlayer(context, synth, {});
  return { player, context, resume: () => resume() };
}

for (const halt of ["pause", "stop", "dispose"]) {
  test(`${halt}() while play() waits for the context cancels it`, async () => {
    const { player, resume } = setup({ suspended: true });
    const started = player.play();
    player[halt]();
    resume();
    await started;
    assert.equal(player.playing, false);
    assert.equal(timers.size, 0);
  });
}

test("play() after a cancelled one still starts", async () => {
  const { player, resume } = setup({ suspended: true });
  const first = player.play();
  player.stop();
  resume();
  await first;
  await player.play();
  assert.equal(player.playing, true);
  assert.equal(timers.size, 1);
});

for (const [name, act] of [
  ["pause", (p) => p.pause()],
  ["stop", (p) => p.stop()],
  ["dispose", (p) => p.dispose()],
  ["seek", (p) => p.seek(5)],
]) {
  test(`${name}() from the first onposition leaves no stray timer`, async () => {
    const { player } = setup();
    let done = false;
    player.onposition = () => {
      if (done) return;
      done = true;
      act(player);
    };
    await player.play();
    assert.equal(timers.size, player.playing ? 1 : 0);
  });
}

test("stop() from the onposition of seek() is not undone", async () => {
  const { player } = setup();
  await player.play();
  player.onposition = () => {
    player.onposition = null;
    player.stop();
  };
  player.seek(5);
  assert.equal(player.playing, false);
  assert.equal(timers.size, 0);
});

test("seek() keeps playing with one timer", async () => {
  const { player } = setup();
  await player.play();
  player.seek(5);
  assert.equal(player.playing, true);
  assert.equal(timers.size, 1);
});

test("calls after dispose() do nothing and never touch the freed synthesizer", async () => {
  const { player } = setup();
  await player.play();
  player.dispose();
  player.onposition = () => {};
  player.stop();
  player.pause();
  player.seek(3);
  await player.play();
  player.playbackRate = 2;
  player.playbackRange = { start: 1, end: 2 };
  player.loop = true;
  player.setPartVolume(0, 0.5);
  player.setPartMuted(0, true);
  player.dispose();
  assert.equal(player.playing, false);
  assert.equal(timers.size, 0);
});

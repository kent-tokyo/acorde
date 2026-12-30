// Built-in score player for browsers: acorde's SF2 synthesizer (ScoreSynth) on Web Audio.
//
//   import init from "acorde-wasm";
//   import { AcordePlayer } from "acorde-wasm/player";
//   await init();
//   const player = await AcordePlayer.create({ scoreJson, soundfont });
//   player.onposition = (seconds, notes) => highlight(notes);
//   player.play();
//
// Audio is rendered on the main thread in short blocks and queued a little ahead of the
// audio clock, so no worklet or cross-origin isolation is needed.

import * as wasm from "./web/acorde_wasm.js";

const BLOCK_FRAMES = 4096;
const LOOKAHEAD_SECS = 0.3;
const TICK_MS = 25;

/** The load of the default reeds, shared by every player. */
let defaultReeds = null;

// The recorded accordion reeds are a separate file so that apps which only show scores do not
// download them. They are fetched the first time a score with a free-reed part is played.
async function loadReeds(reeds, scoreJson) {
  if (reeds === false || typeof wasm.load_reed_recordings !== "function") return;
  if (!wasm.score_uses_free_reeds(scoreJson)) return;
  const load = async (source) => {
    const bytes =
      source instanceof ArrayBuffer || ArrayBuffer.isView(source)
        ? source
        : await (await fetchOk(source)).arrayBuffer();
    wasm.load_reed_recordings(new Uint8Array(bytes.buffer ?? bytes, bytes.byteOffset ?? 0, bytes.byteLength));
  };
  try {
    if (reeds !== undefined) await load(reeds);
    else await (defaultReeds ??= load(new URL("./reeds.bin", import.meta.url)));
  } catch (error) {
    defaultReeds = null;
    console.warn("acorde: could not load the reed recordings; free reeds are synthesized.", error);
  }
}

async function fetchOk(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${response.status} ${response.statusText}: ${url}`);
  return response;
}

export class AcordePlayer {
  /**
   * @param {object} config
   * @param {string} config.scoreJson Score JSON, for example from `parse_musicxml`.
   * @param {ArrayBuffer|Uint8Array} config.soundfont SF2 or SF3 SoundFont bytes.
   * @param {object} [config.options] Partial PlaybackOptions (tempo override, metronome, …),
   *   plus `sound` ("rich", the default, or "dry") and `reverb` (0 to 1).
   * @param {string|URL|ArrayBuffer|Uint8Array|false} [config.reeds] Where the recorded
   *   accordion reeds come from; the packaged `reeds.bin` if omitted, `false` to synthesize.
   * @param {AudioContext} [config.audioContext] Context to play into; one is created if omitted.
   * @param {AudioNode} [config.destination] Output node; defaults to the context destination.
   */
  static async create({ scoreJson, soundfont, options = {}, reeds, audioContext, destination } = {}) {
    const context = audioContext ?? new AudioContext();
    if (options.sound !== "dry") await loadReeds(reeds, scoreJson);
    const bytes = soundfont instanceof Uint8Array ? soundfont : new Uint8Array(soundfont);
    const synth = new wasm.ScoreSynth(scoreJson, JSON.stringify(options), bytes, context.sampleRate);
    return new AcordePlayer(context, synth, destination ?? context.destination);
  }

  constructor(context, synth, destination) {
    this.context = context;
    this.synth = synth;
    this.output = context.createGain();
    this.output.connect(destination);
    /** Called about every 25 ms while playing with (seconds, sounding note addresses). */
    this.onposition = null;
    /** Called once when playback reaches the end. */
    this.onend = null;
    this._sources = [];
    this._timer = null;
    this._startContextTime = 0;
    this._startPosition = 0;
    this._queuedUntil = 0;
    this._position = 0;
    this._playing = false;
    this._disposed = false;
    /** Counts pause, stop and dispose, which cancel a start that is still pending. */
    this._cancels = 0;
    /** Counts halts, so a running tick can tell a callback replaced its playback. */
    this._halts = 0;
    this._rate = 1;
    this._range = null;
    this._loop = false;
    this._blocks = [];
    this._gains = new Map();
    this._muted = new Set();
    this._soloed = new Set();
    this._parts = new Set();
    /** Play one measure of clicks before `play()` starts the score. */
    this.countIn = false;
  }

  /** Length in seconds, including a one-second release tail. */
  get duration() {
    return this._disposed ? 0 : this.synth.duration_secs();
  }

  get playing() {
    return this._playing;
  }

  /** Playback position in seconds of the score at speed 1. */
  get currentTime() {
    if (!this._playing) return this._position;
    const now = this.context.currentTime;
    // The queued block now sounding tells where in the score the audio is, loops included.
    let block = null;
    for (const item of this._blocks) {
      if (item.time <= now) block = item;
      else break;
    }
    if (!block) return this._startPosition;
    return Math.min(block.position + (now - block.time) * block.rate, block.end);
  }

  /** Speed, 0.25 to 4; 1 is the written tempo. Pitch does not change. */
  get playbackRate() {
    return this._rate;
  }

  set playbackRate(value) {
    const rate = Math.min(4, Math.max(0.25, Number(value)));
    if (this._disposed || !Number.isFinite(rate) || rate === this._rate) return;
    this._restart(() => {
      this._rate = rate;
      this.synth.set_rate(rate);
    });
  }

  /** The `{ start, end }` seconds being played, or `null` for the whole score. */
  get playbackRange() {
    return this._range;
  }

  set playbackRange(range) {
    if (this._disposed) return;
    this._restart(() => {
      const start = range ? Math.max(0, Math.min(range.start, this.duration)) : 0;
      const end = range ? Math.max(0, Math.min(range.end, this.duration)) : 0;
      this._range = range && end > start ? { start, end } : null;
      this.synth.set_range_secs(this._range ? start : 0, this._range ? end : 0);
      if (this._range && (this._position < start || this._position >= end)) this._position = start;
    });
  }

  /** Start the range (or the whole score) again when it ends. */
  get loop() {
    return this._loop;
  }

  set loop(value) {
    if (this._disposed) return;
    this._loop = Boolean(value);
    this.synth.set_looping(this._loop);
  }

  /** Set the volume of one part (0 to 4, 1 by default), from the next note. */
  setPartVolume(part, volume) {
    this._gains.set(part, volume);
    this._applyPart(part);
  }

  setPartMuted(part, muted) {
    if (muted) this._muted.add(part);
    else this._muted.delete(part);
    this._applyPart(part);
  }

  /** While any part is soloed, only soloed parts sound. */
  setPartSolo(part, solo) {
    if (solo) this._soloed.add(part);
    else this._soloed.delete(part);
    for (const other of this._parts) this._applyPart(other);
    this._applyPart(part);
  }

  /** Volume of the metronome clicks enabled by the `metronome` option. */
  set metronomeVolume(volume) {
    if (this._disposed) return;
    this.synth.set_metronome_gain(volume);
  }

  _applyPart(part) {
    if (this._disposed) return;
    this._parts.add(part);
    const silent = this._muted.has(part) || (this._soloed.size > 0 && !this._soloed.has(part));
    this.synth.set_part_gain(part, silent ? 0 : (this._gains.get(part) ?? 1));
  }

  /** Apply a change that affects queued audio: stop, change, and resume. */
  _restart(change) {
    const wasPlaying = this._playing;
    if (wasPlaying) {
      this._position = this.currentTime;
      this._halt();
    }
    change();
    if (wasPlaying) this._start(false);
  }

  /** Output gain, 1 by default. */
  get volume() {
    return this.output.gain.value;
  }

  set volume(value) {
    this.output.gain.value = value;
  }

  async play() {
    if (this._disposed || this._playing) return;
    const cancels = this._cancels;
    if (this.context.state === "suspended") await this.context.resume();
    if (this._playing || cancels !== this._cancels) return;
    this._start(this.countIn);
  }

  _start(countIn) {
    const first = this._range ? this._range.start : 0;
    const last = this._range ? this._range.end : this.duration;
    if (this._position >= last || this._position < first) this._position = first;
    this.synth.seek_secs(this._position);
    this._playing = true;
    this._startPosition = this._position;
    let start = this.context.currentTime + 0.05;
    if (countIn) start = this._clickCountIn(start);
    this._startContextTime = start;
    this._queuedUntil = start;
    // The interval comes first: the first tick calls onposition, which may halt.
    this._timer = setInterval(() => this._tick(), TICK_MS);
    this._tick();
  }

  /** Schedule one measure of clicks and return the time the score starts. */
  _clickCountIn(time) {
    const beats = this.synth.count_in_beats();
    const step = this.synth.count_in_beat_secs() / this._rate;
    for (let beat = 0; beat < beats; beat += 1) {
      const at = time + beat * step;
      const click = this.context.createOscillator();
      const level = this.context.createGain();
      click.frequency.value = beat === 0 ? 1600 : 1000;
      level.gain.setValueAtTime(0.3, at);
      level.gain.exponentialRampToValueAtTime(0.001, at + 0.05);
      click.connect(level);
      level.connect(this.output);
      click.start(at);
      click.stop(at + 0.05);
      this._sources.push(click);
    }
    return time + beats * step;
  }

  pause() {
    this._cancels += 1;
    if (!this._playing) return;
    this._position = this.currentTime;
    this._halt();
  }

  stop() {
    if (this._disposed) return;
    this._cancels += 1;
    this._halt();
    this._position = this._range ? this._range.start : 0;
    this._emit(this._position);
  }

  /** Jump to `seconds`; playback continues from there if it was playing. */
  seek(seconds) {
    if (this._disposed) return;
    const wasPlaying = this._playing;
    this._halt();
    this._position = Math.max(0, Math.min(seconds, this.duration));
    const cancels = this._cancels;
    this._emit(this._position);
    // onposition may have paused, stopped or disposed the player.
    if (wasPlaying && cancels === this._cancels) this.play();
  }

  /** Note addresses (`part:staff:measure:voice:note`) sounding at `seconds`. */
  soundingNotes(seconds = this.currentTime) {
    if (this._disposed) return [];
    return JSON.parse(this.synth.sounding_notes_json(seconds));
  }

  /** Release the synthesizer. Later calls on the player do nothing. */
  dispose() {
    if (this._disposed) return;
    this._cancels += 1;
    this._halt();
    this._disposed = true;
    this.output.disconnect();
    this.synth.free();
  }

  _halt() {
    this._playing = false;
    this._halts += 1;
    clearInterval(this._timer);
    this._timer = null;
    for (const source of this._sources) {
      source.onended = null;
      try {
        source.stop();
      } catch {
        // Already stopped.
      }
      source.disconnect();
    }
    this._sources = [];
    this._blocks = [];
  }

  _emit(seconds) {
    if (this.onposition) this.onposition(seconds, this.soundingNotes(seconds));
  }

  _tick() {
    if (!this._playing) return;
    const now = this.context.currentTime;
    while (this._queuedUntil < now + LOOKAHEAD_SECS) {
      let from = this.synth.position_secs();
      const last = this._range ? this._range.end : this.duration;
      // A looping synthesizer starts the range again inside the next call.
      if (this._loop && from >= last - 1 / this.context.sampleRate) {
        from = this._range ? this._range.start : 0;
      }
      const left = new Float32Array(BLOCK_FRAMES);
      const right = new Float32Array(BLOCK_FRAMES);
      const frames = this.synth.render(left, right);
      if (frames === 0) break;
      const buffer = this.context.createBuffer(2, frames, this.context.sampleRate);
      buffer.copyToChannel(left.subarray(0, frames), 0);
      buffer.copyToChannel(right.subarray(0, frames), 1);
      const source = this.context.createBufferSource();
      source.buffer = buffer;
      source.connect(this.output);
      source.start(this._queuedUntil);
      source.onended = () => {
        this._sources = this._sources.filter((item) => item !== source);
      };
      this._sources.push(source);
      this._blocks.push({ time: this._queuedUntil, position: from, rate: this._rate, end: last });
      this._queuedUntil += frames / this.context.sampleRate;
    }
    while (this._blocks.length > 1 && this._blocks[1].time <= now) this._blocks.shift();
    const position = this.currentTime;
    const halts = this._halts;
    this._emit(position);
    if (halts !== this._halts) return;
    const last = this._range ? this._range.end : this.duration;
    if (!this._loop && now >= this._queuedUntil && this.synth.position_secs() >= last - 0.001) {
      this._halt();
      this._position = last;
      if (this.onend) this.onend();
    }
  }
}

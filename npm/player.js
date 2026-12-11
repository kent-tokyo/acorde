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

import { ScoreSynth } from "./web/acorde_wasm.js";

const BLOCK_FRAMES = 4096;
const LOOKAHEAD_SECS = 0.3;
const TICK_MS = 25;

export class AcordePlayer {
  /**
   * @param {object} config
   * @param {string} config.scoreJson Score JSON, for example from `parse_musicxml`.
   * @param {ArrayBuffer|Uint8Array} config.soundfont SF2 SoundFont bytes.
   * @param {object} [config.options] Partial PlaybackOptions (tempo override, metronome, …).
   * @param {AudioContext} [config.audioContext] Context to play into; one is created if omitted.
   * @param {AudioNode} [config.destination] Output node; defaults to the context destination.
   */
  static async create({ scoreJson, soundfont, options = {}, audioContext, destination } = {}) {
    const context = audioContext ?? new AudioContext();
    const bytes = soundfont instanceof Uint8Array ? soundfont : new Uint8Array(soundfont);
    const synth = new ScoreSynth(scoreJson, JSON.stringify(options), bytes, context.sampleRate);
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
  }

  /** Length in seconds, including a one-second release tail. */
  get duration() {
    return this.synth.duration_secs();
  }

  get playing() {
    return this._playing;
  }

  /** Playback position in seconds. */
  get currentTime() {
    if (!this._playing) return this._position;
    const elapsed = this.context.currentTime - this._startContextTime;
    return Math.min(this._startPosition + Math.max(0, elapsed), this.duration);
  }

  /** Output gain, 1 by default. */
  get volume() {
    return this.output.gain.value;
  }

  set volume(value) {
    this.output.gain.value = value;
  }

  async play() {
    if (this._playing) return;
    if (this.context.state === "suspended") await this.context.resume();
    if (this._position >= this.duration) this._position = 0;
    this.synth.seek_secs(this._position);
    this._playing = true;
    this._startPosition = this._position;
    this._startContextTime = this.context.currentTime + 0.05;
    this._queuedUntil = this._startContextTime;
    this._tick();
    this._timer = setInterval(() => this._tick(), TICK_MS);
  }

  pause() {
    if (!this._playing) return;
    this._position = this.currentTime;
    this._halt();
  }

  stop() {
    this._halt();
    this._position = 0;
    this._emit(0);
  }

  /** Jump to `seconds`; playback continues from there if it was playing. */
  seek(seconds) {
    const wasPlaying = this._playing;
    this._halt();
    this._position = Math.max(0, Math.min(seconds, this.duration));
    this._emit(this._position);
    if (wasPlaying) this.play();
  }

  /** Note addresses (`part:staff:measure:voice:note`) sounding at `seconds`. */
  soundingNotes(seconds = this.currentTime) {
    return JSON.parse(this.synth.sounding_notes_json(seconds));
  }

  dispose() {
    this._halt();
    this.output.disconnect();
    this.synth.free();
  }

  _halt() {
    this._playing = false;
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
  }

  _emit(seconds) {
    if (this.onposition) this.onposition(seconds, this.soundingNotes(seconds));
  }

  _tick() {
    if (!this._playing) return;
    const now = this.context.currentTime;
    while (this._queuedUntil < now + LOOKAHEAD_SECS) {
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
      this._queuedUntil += frames / this.context.sampleRate;
    }
    const position = this.currentTime;
    this._emit(position);
    if (position >= this.duration) {
      this._halt();
      this._position = this.duration;
      if (this.onend) this.onend();
    }
  }
}

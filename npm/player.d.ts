export interface AcordePlayerConfig {
  /** Score JSON, for example from `parse_musicxml`. */
  scoreJson: string;
  /** SF2 or SF3 SoundFont bytes. */
  soundfont: ArrayBuffer | Uint8Array;
  /**
   * Partial PlaybackOptions (tempo override, metronome, realization profile, …), plus the
   * synthesizer's `sound` ("rich", the default, or "dry") and `reverb` level (0 to 1).
   */
  options?: Record<string, unknown>;
  /**
   * Where the recorded accordion reeds come from: a URL or the bytes of `reeds.bin`. The
   * packaged file is fetched when omitted, only for scores with an accordion, bandoneon or
   * concertina; `false` synthesizes those instead.
   */
  reeds?: string | URL | ArrayBuffer | Uint8Array | false;
  /** Context to play into; one is created if omitted. */
  audioContext?: AudioContext;
  /** Output node; defaults to the context destination. */
  destination?: AudioNode;
}

/** Built-in score player: acorde's SF2 synthesizer on Web Audio. Call `init()` first. */
export declare class AcordePlayer {
  static create(config: AcordePlayerConfig): Promise<AcordePlayer>;
  readonly context: AudioContext;
  /** Called about every 25 ms while playing, and after `seek` and `stop`. */
  onposition: ((seconds: number, notes: string[]) => void) | null;
  /** Called once when playback reaches the end. */
  onend: (() => void) | null;
  /** Length in seconds, including a one-second release tail. */
  readonly duration: number;
  readonly playing: boolean;
  /** Playback position in seconds. */
  readonly currentTime: number;
  /** Output gain, 1 by default. */
  volume: number;
  /** Speed, 0.25 to 4; 1 is the written tempo. Pitch does not change. */
  playbackRate: number;
  /** Seconds of the score (at speed 1) to play, or `null` for all of it. */
  playbackRange: { start: number; end: number } | null;
  /** Start the range (or the whole score) again when it ends. */
  loop: boolean;
  /** Play one measure of clicks before `play()` starts the score. */
  countIn: boolean;
  /** Volume of one part, by part index (0 to 4), from the next note. */
  setPartVolume(part: number, volume: number): void;
  setPartMuted(part: number, muted: boolean): void;
  /** While any part is soloed, only soloed parts sound. */
  setPartSolo(part: number, solo: boolean): void;
  /** Volume of the metronome clicks enabled by the `metronome` option. */
  set metronomeVolume(volume: number);
  play(): Promise<void>;
  pause(): void;
  stop(): void;
  /** Jump to `seconds`; playback continues from there if it was playing. */
  seek(seconds: number): void;
  /** Note addresses (`part:staff:measure:voice:note`) sounding at `seconds`. */
  soundingNotes(seconds?: number): string[];
  dispose(): void;
}

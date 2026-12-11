export interface AcordePlayerConfig {
  /** Score JSON, for example from `parse_musicxml`. */
  scoreJson: string;
  /** SF2 SoundFont bytes. */
  soundfont: ArrayBuffer | Uint8Array;
  /** Partial PlaybackOptions (tempo override, metronome, realization profile, …). */
  options?: Record<string, unknown>;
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
  play(): Promise<void>;
  pause(): void;
  stop(): void;
  /** Jump to `seconds`; playback continues from there if it was playing. */
  seek(seconds: number): void;
  /** Note addresses (`part:staff:measure:voice:note`) sounding at `seconds`. */
  soundingNotes(seconds?: number): string[];
  dispose(): void;
}

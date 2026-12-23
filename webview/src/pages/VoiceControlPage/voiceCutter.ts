/** This much of a pause may end a whole command, such as "scroll down". */
export const SHORT_PAUSE_MS = 280;
/** This much ends anything. */
export const LONG_PAUSE_MS = 850;
/** Kept from before the first loud moment, so the first word is whole. */
const PRE_ROLL_MS = 350;
/** Speech must last this long; a key press or a cough does not. */
const LEAST_SPEECH_MS = 160;
/** Loud this long in a row begins speech. */
const ONSET_MS = 60;
/**
 * While the app itself speaks, what the browser's echo cancelling leaves of its voice must not count as
 * the user's. A short "stop" must, and it has a gap inside: the gap takes from what was loud so far
 * instead of starting over.
 */
const GUARDED = { louder: 2.5, onsetMs: 100 };
/** Whisper hears 30 seconds at once. */
const MAX_SPEECH_MS = 28_000;

export interface CutterEvents {
  /** Speech began. */
  onBegin?(): void;
  /** The sound of the utterance as it comes, from just before its first word. */
  onSound?(samples: Float32Array): void;
  /** A short pause: what was said so far. More may follow. */
  onPause?(samples: Float32Array): void;
  /** Speech went on after a short pause. */
  onResume?(): void;
  /** The whole utterance, or null when it was only a noise. */
  onEnd?(samples: Float32Array | null): void;
}

/** The loudness of a chunk, 0…1. */
export function rmsOf(chunk: Float32Array): number {
  let sum = 0;
  for (const sample of chunk) sum += sample * sample;
  return Math.sqrt(sum / Math.max(1, chunk.length));
}

/**
 * Cuts a running microphone into utterances. What counts as speech follows the noise of the room: a
 * level well above the quietest of the last seconds. Two pauses are told, so a command that is
 * whole after the short one does not wait for the long one.
 */
export class VoiceCutter {
  private noise = 0.004;
  private parts: Float32Array[] = [];
  private lengthMs = 0;
  private speechMs = 0;
  private quietMs = 0;
  private onsetMs = 0;
  private speaking = false;
  private paused = false;
  /** Held open by a key: only `release` ends the utterance. */
  private held = false;
  private guarded = false;

  constructor(private readonly sampleRate: number, private readonly events: CutterEvents) {}

  push(chunk: Float32Array): void {
    const ms = (chunk.length / this.sampleRate) * 1000;
    const level = rmsOf(chunk);
    // Falls to a quieter room at once and rises to a louder one over seconds, slower while speaking.
    const rise = this.speaking ? 0.0004 : 0.003;
    this.noise = level < this.noise ? this.noise * 0.7 + level * 0.3 : this.noise + (level - this.noise) * rise * (ms / 10);
    this.noise = Math.max(0.0008, Math.min(0.03, this.noise));
    const loud = level > Math.max(0.0065, this.noise * (this.speaking ? 2 : 3)) * (this.guarded && !this.speaking ? GUARDED.louder : 1);

    this.parts.push(chunk);
    this.lengthMs += ms;
    if (!this.speaking) {
      if (loud) this.onsetMs += ms;
      else this.onsetMs = this.guarded ? Math.max(0, this.onsetMs - ms) : 0;
      while (this.parts.length > 1 && this.lengthMs - this.msOf(this.parts[0]) >= PRE_ROLL_MS + this.onsetMs) {
        this.lengthMs -= this.msOf(this.parts.shift()!);
      }
      if (this.onsetMs < (this.guarded ? GUARDED.onsetMs : ONSET_MS) && !this.held) return;
      this.speaking = true;
      this.paused = false;
      this.speechMs = this.onsetMs;
      this.quietMs = 0;
      this.events.onBegin?.();
      this.events.onSound?.(this.joined());
      return;
    }
    this.events.onSound?.(chunk);
    if (loud) {
      this.speechMs += ms;
      this.quietMs = 0;
      if (this.paused) {
        this.paused = false;
        this.events.onResume?.();
      }
    } else {
      this.quietMs += ms;
    }
    if (this.lengthMs >= MAX_SPEECH_MS) return this.end();
    if (this.held) return;
    if (this.quietMs >= LONG_PAUSE_MS) return this.end();
    if (this.quietMs >= SHORT_PAUSE_MS && !this.paused && this.speechMs >= LEAST_SPEECH_MS) {
      this.paused = true;
      this.events.onPause?.(this.joined());
    }
  }

  /** The user holds the key: speech begins now, however quiet. */
  hold(): void {
    this.held = true;
  }

  /** The key was let go: what was said is the whole utterance. */
  release(): void {
    this.held = false;
    if (this.speaking) this.end();
  }

  /** The app speaks, so only a clearly louder voice begins speech. */
  guard(on: boolean): void {
    this.guarded = on;
  }

  /** Forgets what is being said, because it was taken already or is not wanted. */
  drop(): void {
    this.speaking = false;
    this.paused = false;
    this.parts = [];
    this.lengthMs = this.speechMs = this.quietMs = this.onsetMs = 0;
  }

  private end(): void {
    const whole = this.speechMs >= LEAST_SPEECH_MS ? this.joined() : null;
    this.drop();
    this.events.onEnd?.(whole);
  }

  private msOf(chunk: Float32Array): number {
    return (chunk.length / this.sampleRate) * 1000;
  }

  private joined(): Float32Array {
    const all = new Float32Array(this.parts.reduce((sum, part) => sum + part.length, 0));
    let at = 0;
    for (const part of this.parts) {
      all.set(part, at);
      at += part.length;
    }
    return all;
  }
}

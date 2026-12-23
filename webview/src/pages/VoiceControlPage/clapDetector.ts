/** The sound is looked at in pieces this long: a clap is over in a few of them. */
const PIECE_MS = 8;
/** A clap rises out of the quiet at once: this many times the sound before it, and at least this loud. */
const RISE = 5;
const LEAST = 0.06;
/** It is down to this part of its loudest within this time; a word or music goes on. */
const FALLEN = 0.35;
const FALL_MS = 110;
/** A clap hisses: its wave crosses zero this often per sample. A voice or a thud does not. */
const CROSSINGS = 0.09;
/** Between one clap and the next. */
const NEXT_FROM_MS = 130;
const NEXT_WITHIN_MS = 800;
const CLAPS = 3;

/** Tells when somebody claps three times in a row. It gets the microphone's running sound. */
export class ClapDetector {
  private readonly size: number;
  private rest = new Float32Array(0);
  private now = 0;
  private before = 0.01;
  private clap: { at: number; peak: number } | null = null;
  private claps: number[] = [];

  constructor(sampleRate: number, private readonly onClaps: () => void) {
    this.size = Math.max(16, Math.round((sampleRate * PIECE_MS) / 1000));
  }

  push(chunk: Float32Array): void {
    const all = new Float32Array(this.rest.length + chunk.length);
    all.set(this.rest);
    all.set(chunk, this.rest.length);
    let at = 0;
    for (; at + this.size <= all.length; at += this.size) this.piece(all.subarray(at, at + this.size));
    this.rest = all.slice(at);
  }

  private piece(samples: Float32Array): void {
    this.now += PIECE_MS;
    let sum = 0;
    let crossings = 0;
    for (let i = 0; i < samples.length; i += 1) {
      sum += samples[i] * samples[i];
      if (i > 0 && samples[i] >= 0 !== samples[i - 1] >= 0) crossings += 1;
    }
    const level = Math.sqrt(sum / samples.length);
    if (this.clap) {
      this.clap.peak = Math.max(this.clap.peak, level);
      if (level < this.clap.peak * FALLEN) {
        this.heard(this.clap.at);
        this.clap = null;
      } else if (this.now - this.clap.at > FALL_MS) {
        // It went on: somebody speaks, or music plays.
        this.clap = null;
        this.claps = [];
      }
      return;
    }
    if (level > LEAST && level > this.before * RISE && crossings / samples.length > CROSSINGS) {
      this.clap = { at: this.now, peak: level };
      return;
    }
    this.before = this.before * 0.8 + level * 0.2;
  }

  private heard(at: number): void {
    const last = this.claps[this.claps.length - 1];
    if (last !== undefined && at - last < NEXT_FROM_MS) return;
    if (last !== undefined && at - last > NEXT_WITHIN_MS) this.claps = [];
    this.claps.push(at);
    if (this.claps.length < CLAPS) return;
    this.claps = [];
    this.onClaps();
  }
}

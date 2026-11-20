/** A level (0…1) at or above this counts as speech. */
export const SPEECH_LEVEL = 0.15;
/** A level below this counts as quiet; one between the two is not speech, but it breaks a pause. */
export const SILENCE_LEVEL = 0.08;
/** This long a pause after speech ends a phrase, which then goes to the model while listening goes on. */
export const PAUSE_MS = 900;
/** Kept from before the first loud moment, so the start of the first word is not cut off. */
export const PRE_ROLL_MS = 300;
/** A phrase is cut here even mid-speech: Whisper listens in 30-second windows. */
export const MAX_PHRASE_MS = 25_000;

/**
 * Cuts a running microphone into phrases. Every chunk of samples comes with its level; a phrase
 * starts at the first speech (with a little of what came before) and ends at a pause after speech,
 * or when it is as long as one request should be. Quiet with no speech in it is never a phrase, so
 * silence costs no request.
 */
export class PhraseCutter {
  private speaking = false;
  private parts: Float32Array[] = [];
  private phraseMs = 0;
  private quietMs = 0;
  private before: Float32Array[] = [];

  constructor(private readonly sampleRate: number) {}

  /** One chunk; the phrase it ends, if it ends one. */
  push(chunk: Float32Array, level: number): Float32Array | null {
    const ms = (chunk.length / this.sampleRate) * 1000;
    if (!this.speaking) {
      if (level < SPEECH_LEVEL) {
        this.before.push(chunk);
        let keptMs = this.before.reduce((sum, part) => sum + (part.length / this.sampleRate) * 1000, 0);
        while (this.before.length > 1 && keptMs - (this.before[0].length / this.sampleRate) * 1000 >= PRE_ROLL_MS) {
          keptMs -= (this.before[0].length / this.sampleRate) * 1000;
          this.before.shift();
        }
        return null;
      }
      this.speaking = true;
      this.parts = [...this.before];
      this.phraseMs = this.parts.reduce((sum, part) => sum + (part.length / this.sampleRate) * 1000, 0);
      this.before = [];
      this.quietMs = 0;
    }
    this.parts.push(chunk);
    this.phraseMs += ms;
    this.quietMs = level >= SILENCE_LEVEL ? 0 : this.quietMs + ms;
    return this.quietMs >= PAUSE_MS || this.phraseMs >= MAX_PHRASE_MS ? this.cut() : null;
  }

  /** What is left when listening stops: the phrase under way, if speech was heard in it. */
  flush(): Float32Array | null {
    return this.speaking ? this.cut() : null;
  }

  private cut(): Float32Array {
    const length = this.parts.reduce((sum, part) => sum + part.length, 0);
    const phrase = new Float32Array(length);
    let at = 0;
    for (const part of this.parts) {
      phrase.set(part, at);
      at += part.length;
    }
    this.speaking = false;
    this.parts = [];
    this.phraseMs = 0;
    this.quietMs = 0;
    return phrase;
  }
}

/** [samples] at [rate] as samples at [target], by linear interpolation; the same array when equal. */
export function resample(samples: Float32Array, rate: number, target: number): Float32Array {
  if (rate === target || samples.length === 0) return samples;
  const length = Math.max(1, Math.round((samples.length * target) / rate));
  const out = new Float32Array(length);
  const step = rate / target;
  for (let i = 0; i < length; i++) {
    const position = i * step;
    const index = Math.floor(position);
    const next = Math.min(index + 1, samples.length - 1);
    const fraction = position - index;
    out[i] = samples[Math.min(index, samples.length - 1)] * (1 - fraction) + samples[next] * fraction;
  }
  return out;
}

/** The level of a chunk on the meter's scale: its loudest sample, doubled, at most 1. */
export function levelOf(chunk: Float32Array): number {
  let peak = 0;
  for (const sample of chunk) peak = Math.max(peak, Math.abs(sample));
  return Math.min(1, peak * 2);
}

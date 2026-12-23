import { toBase64 } from '../ChatPage/ChatInput/dictation/wav';

type State = 'begin' | 'more' | 'end' | 'drop' | 'words';

/** What `SEND_VOICE_AUDIO` carries. */
export interface VoiceAudio {
  state: State;
  audio?: string;
  text?: string;
  beganAgoMs?: number;
}

interface Waiting {
  state: State;
  sound: Float32Array[];
  text?: string;
  beganAt?: number;
  answer?: (taken: boolean) => void;
}

/** The samples (−1…1) as 16-bit ones, base64. */
export function pcm16(parts: readonly Float32Array[]): string {
  const view = new DataView(new ArrayBuffer(parts.reduce((sum, part) => sum + part.length, 0) * 2));
  let at = 0;
  for (const part of parts) {
    for (const sample of part) {
      const value = Math.max(-1, Math.min(1, sample || 0));
      view.setInt16(at, value < 0 ? value * 0x8000 : value * 0x7fff, true);
      at += 2;
    }
  }
  return toBase64(new Uint8Array(view.buffer));
}

/**
 * Carries the user's voice to the core while they speak. The core answers messages side by side, so
 * the next goes only once the one before was answered; what is said meanwhile goes together.
 */
export class LiveVoice {
  private waiting: Waiting[] = [];
  private busy = false;

  constructor(
    private readonly send: (audio: VoiceAudio) => Promise<{ taken: boolean }>,
    private readonly onProblem: (failure: unknown) => void,
  ) {}

  begin(): void {
    // Nobody waits for what was left of the one before.
    this.waiting.push({ state: 'begin', sound: [] });
  }

  push(samples: Float32Array): void {
    const last = this.waiting[this.waiting.length - 1];
    if (last && (last.state === 'begin' || last.state === 'more')) last.sound.push(samples);
    else this.waiting.push({ state: 'more', sound: [samples] });
    this.next();
  }

  /** The user is done. Whether it was for the app; `text` when it is known already. */
  end(text: string | undefined, beganAt: number): Promise<boolean> {
    return new Promise(answer => {
      this.waiting.push({ state: 'end', sound: [], text, beganAt, answer });
      this.next();
    });
  }

  /** It was no speech, or was taken already. */
  drop(): void {
    // What did not go yet need not go.
    while (this.waiting[this.waiting.length - 1]?.state === 'more') this.waiting.pop();
    if (this.waiting[this.waiting.length - 1]?.state === 'begin') {
      this.waiting.pop();
      return;
    }
    this.waiting.push({ state: 'drop', sound: [] });
    this.next();
  }

  /** The words of what ended last. */
  words(text: string): void {
    this.waiting.push({ state: 'words', sound: [], text });
    this.next();
  }

  private next(): void {
    const first = this.busy ? undefined : this.waiting.shift();
    if (!first) return;
    this.busy = true;
    const { state, sound, text, beganAt, answer } = first;
    this.send({
      state,
      ...(sound.length > 0 && { audio: pcm16(sound) }),
      ...(text && { text }),
      ...(beganAt !== undefined && { beganAgoMs: Math.max(0, Date.now() - beganAt) }),
    }).then(
      result => answer?.(result.taken),
      (failure: unknown) => {
        this.onProblem(failure);
        answer?.(true);
      },
    ).finally(() => {
      this.busy = false;
      this.next();
    });
  }
}

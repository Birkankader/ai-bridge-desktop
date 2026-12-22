/** The table's sounds, made here rather than loaded: a kick, a knock, a goal, a win. Kept off or on per computer. */

export const SOUND_KEY = 'aibridge:officeFoosballSound';

export function readSoundOn(): boolean {
  try {
    return window.localStorage.getItem(SOUND_KEY) !== 'off';
  } catch {
    return true;
  }
}

export function writeSoundOn(on: boolean): void {
  try {
    if (on) window.localStorage.removeItem(SOUND_KEY);
    else window.localStorage.setItem(SOUND_KEY, 'off');
  } catch {
    // Private or full storage: the choice lasts until the page closes.
  }
}

export class Sounds {
  on = readSoundOn();
  private context: AudioContext | null = null;
  private noise: AudioBuffer | null = null;

  /** Ready to sound; called from a press, which is when a page may start to. */
  wake(): void {
    if (this.context || typeof AudioContext !== 'function') return;
    try {
      this.context = new AudioContext();
      const buffer = this.context.createBuffer(1, this.context.sampleRate / 5, this.context.sampleRate);
      const data = buffer.getChannelData(0);
      for (let i = 0; i < data.length; i += 1) data[i] = Math.random() * 2 - 1;
      this.noise = buffer;
    } catch {
      this.context = null;
    }
  }

  kick(): void {
    this.burst(900, 0.05, 0.4);
    this.tone(150, 0.07, 0.35, 'triangle', 0, 80);
  }

  knock(): void {
    this.burst(2200, 0.025, 0.13);
  }

  goal(mine: boolean): void {
    this.burst(500, 0.18, 0.4);
    (mine ? [523, 659, 784] : [392, 330]).forEach((note, i) => this.tone(note, 0.2, 0.18, 'triangle', 0.1 + i * 0.1));
  }

  end(won: boolean): void {
    (won ? [523, 659, 784, 1047, 784, 1047] : [440, 392, 349, 294]).forEach((note, i) => this.tone(note, 0.24, 0.2, 'triangle', 0.35 + i * 0.13));
  }

  dispose(): void {
    void this.context?.close().catch(() => undefined);
    this.context = null;
  }

  private tone(from: number, seconds: number, volume: number, type: OscillatorType, delay = 0, to = from): void {
    const context = this.context;
    if (!context || !this.on) return;
    const at = context.currentTime + delay;
    const source = context.createOscillator();
    source.type = type;
    source.frequency.setValueAtTime(from, at);
    source.frequency.exponentialRampToValueAtTime(to, at + seconds);
    source.connect(this.fade(context, volume, at, seconds));
    source.start(at);
    source.stop(at + seconds + 0.02);
  }

  private burst(pitch: number, seconds: number, volume: number): void {
    const context = this.context;
    if (!context || !this.noise || !this.on) return;
    const at = context.currentTime;
    const source = context.createBufferSource();
    source.buffer = this.noise;
    const filter = context.createBiquadFilter();
    filter.type = 'bandpass';
    filter.frequency.value = pitch;
    source.connect(filter).connect(this.fade(context, volume, at, seconds));
    source.start(at);
    source.stop(at + seconds + 0.02);
  }

  private fade(context: AudioContext, volume: number, at: number, seconds: number): GainNode {
    const gain = context.createGain();
    gain.gain.setValueAtTime(volume, at);
    gain.gain.exponentialRampToValueAtTime(0.0001, at + seconds);
    gain.connect(context.destination);
    return gain;
  }
}

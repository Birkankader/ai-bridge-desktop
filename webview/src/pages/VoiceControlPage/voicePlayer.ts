/** What a live model's voice comes in: 16-bit samples at this rate. */
export const VOICE_RATE = 24_000;
/** The first piece waits this long, so the next is there before it ends. */
const HEAD_START_S = 0.06;

/** The samples (−1…1) of base64 16-bit ones. */
export function samplesOf(audio: string): Float32Array<ArrayBuffer> {
  const bytes = Uint8Array.from(atob(audio), letter => letter.charCodeAt(0));
  const view = new DataView(bytes.buffer);
  const samples = new Float32Array(Math.floor(bytes.length / 2));
  for (let i = 0; i < samples.length; i++) samples[i] = view.getInt16(i * 2, true) / 0x8000;
  return samples;
}

/** Plays a live model's voice as it comes, piece after piece without a gap, and is silent at once. */
export class VoicePlayer {
  private context: AudioContext | null = null;
  private playing = new Set<AudioBufferSourceNode>();
  /** When the last piece ends, by the context's clock. */
  private until = 0;
  private closed = false;

  /** [onChange] is told when it begins to speak and when it is done. */
  constructor(
    private readonly onChange: (speaking: boolean) => void,
    private readonly open: () => AudioContext = () => new AudioContext({ sampleRate: VOICE_RATE }),
  ) {}

  play(audio: string): void {
    const samples = samplesOf(audio);
    if (this.closed || samples.length === 0) return;
    const context = this.context ??= this.open();
    if (context.state === 'suspended') void context.resume().catch(() => undefined);
    const buffer = context.createBuffer(1, samples.length, VOICE_RATE);
    buffer.copyToChannel(samples, 0);
    const source = context.createBufferSource();
    source.buffer = buffer;
    source.connect(context.destination);
    const at = Math.max(this.until, context.currentTime + (this.playing.size === 0 ? HEAD_START_S : 0));
    this.until = at + samples.length / VOICE_RATE;
    if (this.playing.size === 0) this.onChange(true);
    this.playing.add(source);
    source.onended = () => {
      if (this.playing.delete(source) && this.playing.size === 0) this.onChange(false);
    };
    source.start(at);
  }

  stop(): void {
    if (this.playing.size === 0) return;
    const playing = [...this.playing];
    this.playing.clear();
    this.until = 0;
    for (const source of playing) {
      source.onended = null;
      source.stop();
      source.disconnect();
    }
    this.onChange(false);
  }

  /** The user speaks: nothing is played until they are done. */
  hush(on: boolean): void {
    this.closed = on;
    if (on) this.stop();
  }

  close(): void {
    this.hush(true);
    void this.context?.close().catch(() => undefined);
    this.context = null;
  }
}

/** Says the app's answers aloud with the system's voices, and knows its own voice when it hears it. */

function wordsOf(text: string): string[] {
  return text.toLocaleLowerCase('tr').normalize('NFKD').replace(/[^\p{L}\p{N}\s]/gu, '').split(/\s+/).filter(Boolean);
}

/** Whether what the microphone heard is the app's own answer coming back from the speakers. */
export function isEcho(heard: string, spoken: string): boolean {
  const said = new Set(wordsOf(spoken));
  const words = wordsOf(heard);
  if (words.length === 0 || said.size === 0) return false;
  const known = words.filter(word => said.has(word)).length;
  return known / words.length >= 0.75;
}

/** The voice for [language], the one that runs on this computer first. */
export function voiceFor(voices: readonly SpeechSynthesisVoice[], language: string): SpeechSynthesisVoice | null {
  const fits = voices.filter(voice => voice.lang.toLowerCase().startsWith(language.toLowerCase()));
  return fits.find(voice => voice.localService) ?? fits[0] ?? null;
}

/** Guesses between the two languages the app speaks, so an English answer is not read as Turkish. */
export function languageOf(text: string, fallback: string): string {
  if (/[ğışİĞŞ]/.test(text)) return 'tr';
  if (/\b(the|is|are|and|you|your|to|of)\b/i.test(text)) return 'en';
  return fallback;
}

export class SpokenReply {
  /** The latest words said aloud, and when they ended; null while they are being said. */
  private spoken = '';
  private endedAt: number | null = 0;

  constructor(private readonly synth: SpeechSynthesis | undefined = globalThis.speechSynthesis) {}

  say(text: string, language: string): void {
    if (!this.synth || !text.trim()) return;
    this.synth.cancel();
    const utterance = new SpeechSynthesisUtterance(text);
    const wanted = languageOf(text, language);
    utterance.lang = wanted;
    utterance.voice = voiceFor(this.synth.getVoices(), wanted);
    utterance.rate = 1.1;
    const over = () => { if (this.spoken === text) this.endedAt = Date.now(); };
    utterance.onend = over;
    utterance.onerror = over;
    this.spoken = text;
    this.endedAt = null;
    this.synth.speak(utterance);
  }

  stop(): void {
    this.synth?.cancel();
    if (this.endedAt === null) this.endedAt = Date.now();
  }

  /** Whether [heard] is only this voice, heard while it spoke or just after. */
  hears(heard: string): boolean {
    const recent = this.endedAt === null || Date.now() - this.endedAt < 4_000;
    return recent && isEcho(heard, this.spoken);
  }

  get speaking(): boolean {
    return this.endedAt === null;
  }
}

import { describe, expect, it, vi } from 'vitest';
import { isEcho, languageOf, SpokenReply, voiceFor } from '../spokenReply';

describe('spoken replies', () => {
  it('knows its own words from a new command', () => {
    const said = 'Takvimi açtım, yarın iki toplantınız var.';
    expect(isEcho('yarın iki toplantınız var', said)).toBe(true);
    expect(isEcho('toplantıyı sil', said)).toBe(false);
    expect(isEcho('dur', said)).toBe(false);
  });

  it('picks the language of the answer and a voice that runs here', () => {
    expect(languageOf('The page is open.', 'tr')).toBe('en');
    expect(languageOf('Açıldı.', 'en')).toBe('tr');
    const voices = [
      { lang: 'tr-TR', localService: false, name: 'far' },
      { lang: 'tr-TR', localService: true, name: 'near' },
    ] as SpeechSynthesisVoice[];
    expect(voiceFor(voices, 'tr')?.name).toBe('near');
    expect(voiceFor(voices, 'en')).toBeNull();
  });

  it('listens for its echo only while it speaks and shortly after', () => {
    vi.stubGlobal('SpeechSynthesisUtterance', class { constructor(public text: string) {} });
    vi.useFakeTimers();
    const synth = { cancel: vi.fn(), speak: vi.fn(), getVoices: () => [] } as unknown as SpeechSynthesis;
    const reply = new SpokenReply(synth);
    reply.say('Sayfayı açtım', 'tr');
    expect(reply.hears('sayfayı açtım')).toBe(true);
    reply.stop();
    vi.advanceTimersByTime(5_000);
    expect(reply.hears('sayfayı açtım')).toBe(false);
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });
});

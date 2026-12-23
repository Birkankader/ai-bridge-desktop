import { describe, expect, it, vi } from 'vitest';
import { pcm16 } from '../liveVoice';
import { samplesOf, VoicePlayer } from '../voicePlayer';

function player() {
  const sources: { at: number; stop: ReturnType<typeof vi.fn>; onended: (() => void) | null }[] = [];
  const context = {
    currentTime: 1, state: 'running', destination: {}, close: () => Promise.resolve(),
    createBuffer: () => ({ copyToChannel: vi.fn() }),
    createBufferSource: () => {
      const source = { at: 0, stop: vi.fn(), onended: null, connect: vi.fn(), disconnect: vi.fn(), start(at: number) { source.at = at; } };
      sources.push(source);
      return source;
    },
  };
  const changes: boolean[] = [];
  const it = new VoicePlayer(speaks => changes.push(speaks), () => context as unknown as AudioContext);
  return { it, sources, changes };
}
const second = pcm16([new Float32Array(24_000)]);

describe('VoicePlayer', () => {
  it('reads what it is sent', () => {
    const samples = samplesOf(pcm16([new Float32Array([0, -1, 0.5])]));
    expect(samples).toHaveLength(3);
    expect(samples[1]).toBe(-1);
    expect(samples[2]).toBeCloseTo(0.5, 3);
  });

  it('plays the pieces one after another and says when it speaks', () => {
    const { it, sources, changes } = player();
    it.play(second);
    it.play(second);
    expect(sources[1].at - sources[0].at).toBeCloseTo(1);
    sources[0].onended?.();
    expect(changes).toEqual([true]);
    sources[1].onended?.();
    expect(changes).toEqual([true, false]);
  });

  it('is silent at once, and while the user speaks', () => {
    const { it, sources, changes } = player();
    it.play(second);
    it.hush(true);
    expect(sources[0].stop).toHaveBeenCalled();
    it.play(second);
    expect(sources).toHaveLength(1);
    it.hush(false);
    it.play(second);
    expect(sources).toHaveLength(2);
    expect(changes).toEqual([true, false, true]);
  });
});

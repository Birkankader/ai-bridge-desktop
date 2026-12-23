import { describe, expect, it } from 'vitest';
import { ClapDetector } from '../clapDetector';

const RATE = 16_000;

/** [seconds] of quiet with claps at [times]: a burst of noise that dies away. */
function sound(seconds: number, times: number[], burstMs = 25): Float32Array {
  let seed = 7;
  const noise = () => {
    seed = (seed * 16_807) % 2_147_483_647;
    return (seed / 2_147_483_647) * 2 - 1;
  };
  const samples = Float32Array.from({ length: seconds * RATE }, () => noise() * 0.004);
  for (const time of times) {
    const from = Math.round(time * RATE);
    for (let i = 0; i < RATE * 0.3 && from + i < samples.length; i += 1) {
      samples[from + i] += noise() * 0.7 * Math.exp(-i / ((RATE * burstMs) / 1000));
    }
  }
  return samples;
}

function claps(samples: Float32Array): number {
  let count = 0;
  const detector = new ClapDetector(RATE, () => { count += 1; });
  for (let at = 0; at < samples.length; at += 512) detector.push(samples.slice(at, at + 512));
  return count;
}

describe('ClapDetector', () => {
  it('hears three claps in a row, once', () => {
    expect(claps(sound(3, [0.5, 0.9, 1.3]))).toBe(1);
    expect(claps(sound(3, [0.5, 0.75, 1.0]))).toBe(1);
  });

  it('leaves two claps, slow ones and long sounds alone', () => {
    expect(claps(sound(3, [0.5, 0.9]))).toBe(0);
    expect(claps(sound(5, [0.5, 1.6, 2.7, 3.8]))).toBe(0);
    expect(claps(sound(3, [0.5, 0.9, 1.3], 400))).toBe(0);
  });

  it('does not take a deep voice for claps', () => {
    const voice = Float32Array.from({ length: RATE * 3 }, (_, i) => {
      const syllable = Math.max(0, Math.sin((2 * Math.PI * 2.5 * i) / RATE));
      return 0.5 * syllable * Math.sin((2 * Math.PI * 160 * i) / RATE);
    });
    expect(claps(voice)).toBe(0);
  });
});

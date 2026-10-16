import { describe, expect, it } from 'vitest';
import { calculateContextWindowPercent } from '../contextWindow';

describe('calculateContextWindowPercent', () => {
  it('measures current input against the full model window', () => {
    // The input count already contains the system prompt and cache tokens.
    expect(calculateContextWindowPercent(100_000, 200_000, 64_000)).toBe(50);
    expect(calculateContextWindowPercent(100_000, 1_000_000, 64_000)).toBe(10);
  });

  it('keeps the same percentage across output limits', () => {
    expect(calculateContextWindowPercent(100_000, 200_000, 8_000)).toBe(50);
    expect(calculateContextWindowPercent(100_000, 200_000, 128_000)).toBe(50);
  });

  it('bounds the display and does not invent a capacity for unknown windows', () => {
    expect(calculateContextWindowPercent(250_000, 200_000, 0)).toBe(100);
    expect(calculateContextWindowPercent(-1, 200_000, 0)).toBe(0);
    expect(calculateContextWindowPercent(100_000, 0, 0)).toBe(0);
    expect(calculateContextWindowPercent(NaN, 200_000, 0)).toBe(0);
  });
});

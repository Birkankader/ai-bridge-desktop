import { describe, expect, it } from 'vitest';
import {
  RECONNECT_INITIAL_DELAY_MS,
  RECONNECT_JITTER_RATIO,
  RECONNECT_MAX_DELAY_MS,
  reconnectDelayMs,
} from '../reconnectBackoff';

describe('reconnectDelayMs', () => {
  it('documents the policy as constants: 1 s start, 15 s cap, +/-20 % jitter', () => {
    expect(RECONNECT_INITIAL_DELAY_MS).toBe(1_000);
    expect(RECONNECT_MAX_DELAY_MS).toBe(15_000);
    expect(RECONNECT_JITTER_RATIO).toBe(0.2);
  });

  it('doubles from one second and stops at the cap (no jitter at the midpoint)', () => {
    const delays = [1, 2, 3, 4, 5, 6, 7].map((attempt) => reconnectDelayMs(attempt, () => 0.5));
    expect(delays).toEqual([1_000, 2_000, 4_000, 8_000, 15_000, 15_000, 15_000]);
  });

  it('shortens the delay by 20 % at the low end of the jitter range', () => {
    expect(reconnectDelayMs(1, () => 0)).toBe(800);
    expect(reconnectDelayMs(3, () => 0)).toBe(3_200);
  });

  it('never exceeds the cap, even at the high end of the jitter range', () => {
    expect(reconnectDelayMs(1, () => 0.999999)).toBeLessThanOrEqual(1_200);
    expect(reconnectDelayMs(10, () => 0.999999)).toBeLessThanOrEqual(15_000);
    expect(reconnectDelayMs(50, () => 0.999999)).toBe(15_000);
  });

  it('treats attempts below one as the first attempt', () => {
    expect(reconnectDelayMs(0, () => 0.5)).toBe(1_000);
    expect(reconnectDelayMs(-3, () => 0.5)).toBe(1_000);
  });

  it('keeps every random sample inside [0.8 * base, min(15000, 1.2 * base)]', () => {
    for (let attempt = 1; attempt <= 12; attempt++) {
      const base = Math.min(15_000, 1_000 * 2 ** (attempt - 1));
      const lower = Math.round(0.8 * base);
      const upper = Math.min(15_000, Math.round(1.2 * base));
      for (let i = 0; i < 1_000; i++) {
        const delay = reconnectDelayMs(attempt);
        expect(delay).toBeGreaterThanOrEqual(lower);
        expect(delay).toBeLessThanOrEqual(upper);
      }
    }
  });
});

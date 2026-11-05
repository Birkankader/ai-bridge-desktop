import { afterEach, describe, expect, it } from 'vitest';
import { clampRailWidth, persistRailWidth, readRailWidth, RAIL_WIDTH_PX } from '../railState';

describe('rail width', () => {
  afterEach(() => localStorage.removeItem('aibridge:shell:rail-width'));

  it('clamps to 240–400 and rounds fractions', () => {
    expect(clampRailWidth(100)).toBe(240);
    expect(clampRailWidth(400)).toBe(400);
    expect(clampRailWidth(500)).toBe(400);
    expect(clampRailWidth(301.6)).toBe(302);
    expect(clampRailWidth(Number.NaN)).toBe(RAIL_WIDTH_PX);
  });

  it('starts at 288 and remembers what was stored, even an unusable value', () => {
    expect(readRailWidth()).toBe(288);
    persistRailWidth(330);
    expect(readRailWidth()).toBe(330);
    localStorage.setItem('aibridge:shell:rail-width', 'not-a-number');
    expect(readRailWidth()).toBe(288);
  });
});

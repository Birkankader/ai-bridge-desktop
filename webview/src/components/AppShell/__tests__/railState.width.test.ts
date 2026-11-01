import { afterEach, describe, expect, it } from 'vitest';
import { clampRailWidth, persistRailWidth, readRailWidth, RAIL_WIDTH_PX } from '../railState';

describe('rail width', () => {
  afterEach(() => localStorage.removeItem('aibridge:shell:rail-width'));

  it('clamps to 240–360 and rounds fractions', () => {
    expect(clampRailWidth(100)).toBe(240);
    expect(clampRailWidth(400)).toBe(360);
    expect(clampRailWidth(301.6)).toBe(302);
    expect(clampRailWidth(Number.NaN)).toBe(RAIL_WIDTH_PX);
  });

  it('starts at 264 and remembers what was stored, even an unusable value', () => {
    expect(readRailWidth()).toBe(264);
    persistRailWidth(330);
    expect(readRailWidth()).toBe(330);
    localStorage.setItem('aibridge:shell:rail-width', 'not-a-number');
    expect(readRailWidth()).toBe(264);
  });
});

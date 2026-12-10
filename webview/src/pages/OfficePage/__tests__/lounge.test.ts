import { describe, expect, it } from 'vitest';
import { clampRoomPlace, LOUNGE_DEPTH, LOUNGE_WIDTH, loungeBounds, loungePoint, readRoomPlace, windowsOf } from '../room/lounge';
import { turnedFootprint } from '../room/places';

const FLOOR = { minX: -6, maxX: 6, minZ: -3.7, maxZ: 3.1 };

describe('the lounge', () => {
  it('numbers the desk windows from the left and adds its own last', () => {
    const desk = windowsOf(FLOOR, false);
    expect(desk.length).toBe(Math.max(1, Math.floor((12 - 3) / 3.4)));
    expect(desk.every(pane => !pane.lounge)).toBe(true);
    expect(desk.map(pane => pane.x)).toEqual([...desk.map(pane => pane.x)].sort((a, b) => a - b));
    const all = windowsOf(FLOOR, true);
    expect(all.slice(0, desk.length)).toEqual(desk);
    expect(all[desk.length]).toEqual({ x: FLOOR.maxX + LOUNGE_WIDTH / 2, lounge: true });
    // A narrow room still has one window.
    expect(windowsOf({ minX: 0, maxX: 3, minZ: 0, maxZ: 3 }, false).length).toBe(1);
  });

  it('measures a place from the right edge of the desks and the back wall', () => {
    const point = loungePoint(FLOOR, { x: 1, z: 2 });
    expect(point.x).toBeCloseTo(7, 9);
    expect(point.z).toBeCloseTo(-1.7, 9);
    expect(loungeBounds(FLOOR)).toEqual({ minX: 6, maxX: 6 + LOUNGE_WIDTH, minZ: -3.7, maxZ: -3.7 + LOUNGE_DEPTH });
  });

  it('keeps a thing, turned, inside the lounge, in steps the server keeps', () => {
    const footprint = { minX: -0.9, maxX: 0.9, minZ: -0.4, maxZ: 0.4 };
    for (const place of [
      { x: -5, z: -5, turn: 0 },
      { x: 50, z: 50, turn: 0 },
      { x: 0.2, z: 3, turn: Math.PI / 2 },
      { x: 3.333333, z: 2.666666, turn: 7 },
    ]) {
      const kept = clampRoomPlace(place, footprint);
      const reach = turnedFootprint(footprint, kept.turn);
      expect(kept.x + reach.minX).toBeGreaterThanOrEqual(-0.006);
      expect(kept.x + reach.maxX).toBeLessThanOrEqual(LOUNGE_WIDTH + 0.006);
      expect(kept.z + reach.minZ).toBeGreaterThanOrEqual(-0.006);
      expect(kept.z + reach.maxZ).toBeLessThanOrEqual(LOUNGE_DEPTH + 0.006);
      expect(Math.abs(kept.turn)).toBeLessThanOrEqual(Math.PI);
      expect(Math.round(kept.x * 100) / 100).toBeCloseTo(kept.x, 9);
      expect(Math.round(kept.turn * 1000) / 1000).toBeCloseTo(kept.turn, 9);
    }
    expect(clampRoomPlace({ x: 3.333333, z: 2.666666, turn: 0 })).toEqual({ x: 3.33, z: 2.67, turn: 0 });
    // Sent as the numbers they are, without a tail of float error.
    expect(clampRoomPlace({ x: 4.7700000001, z: 2.91, turn: -0.5240001 })).toEqual({ x: 4.77, z: 2.91, turn: -0.524 });
    expect(clampRoomPlace({ x: Number.NaN, z: Number.POSITIVE_INFINITY, turn: 0 })).toEqual({ x: LOUNGE_WIDTH / 2, z: LOUNGE_DEPTH / 2, turn: 0 });
  });

  it('reads only a place inside the lounge', () => {
    expect(readRoomPlace({ x: 1, z: 2, turn: 0.5 })).toEqual({ x: 1, z: 2, turn: 0.5 });
    expect(readRoomPlace({ x: 1, z: 2, turn: 2 * Math.PI + 0.5 })!.turn).toBeCloseTo(0.5, 9);
    for (const value of [null, [], {}, { x: 1, z: 2 }, { x: -0.1, z: 1, turn: 0 }, { x: 1, z: LOUNGE_DEPTH + 0.1, turn: 0 }, { x: '1', z: 1, turn: 0 }]) {
      expect(readRoomPlace(value), JSON.stringify(value)).toBeNull();
    }
  });
});

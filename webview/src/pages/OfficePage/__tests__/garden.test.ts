import { describe, expect, it } from 'vitest';
import { blanketGeometry, canStand, edgeOf, gardenOf, gardenSpot, groundAt, isIndoors, SNOW_LEVEL } from '../room/garden';

const DESKS = { minX: -5, maxX: 4, minZ: -4, maxZ: 3 };
const LOUNGE = { minX: 4, maxX: 9, minZ: -4, maxZ: 4 };
const garden = gardenOf([DESKS, LOUNGE]);

describe('the garden round the office', () => {
  it('lies round every floor, under it, with its firs on the snow', () => {
    expect(garden.around).toEqual({ minX: -5, maxX: 9, minZ: -4, maxZ: 4 });
    for (const fir of garden.firs) {
      expect(isIndoors(garden, fir), `${fir.x},${fir.z}`).toBe(false);
      expect(edgeOf(garden, fir), `${fir.x},${fir.z}`).toBeGreaterThan(0);
    }
    // The blanket never comes up through the floor.
    const position = blanketGeometry(garden).getAttribute('position');
    for (let i = 0; i < position.count; i += 1) expect(position.getY(i)).toBeLessThan(0);
    expect(groundAt(garden, { x: 0, z: 4 })).toBeCloseTo(SNOW_LEVEL, 0);
  });

  it('has snowmen stand only on the snow, off the walls, the firs and each other', () => {
    expect(canStand(garden, { x: 0, z: 0 }, 0.2)).toBe(false);
    expect(canStand(garden, { x: 6, z: 3.5 }, 0.2)).toBe(false);
    const free = { x: 0, z: 4 };
    expect(canStand(garden, free, 0.2)).toBe(true);
    expect(canStand(garden, free, 0.2, [{ x: 0.3, z: 4, r: 0.2 }])).toBe(false);
    expect(canStand(garden, { x: 0, z: 9 }, 0.2)).toBe(false);
    // The office server knows no place left of the desks' floor or behind it.
    expect(canStand(garden, { x: -6, z: 0 }, 0.2)).toBe(false);
    for (const fir of garden.firs) expect(canStand(garden, fir, 0.1)).toBe(false);
  });

  it('puts a snowman an older app built indoors before the front wall, one beside the other', () => {
    const outside = { x: 0, z: 4 };
    expect(gardenSpot(garden, outside, 0.2)).toEqual(outside);
    const standing: { x: number; z: number; r: number }[] = [];
    for (let i = 0; i < 6; i += 1) {
      const spot = gardenSpot(garden, { x: 1, z: 0 }, 0.25, standing);
      expect(canStand(garden, spot, 0.25, standing), `${i}`).toBe(true);
      expect(spot.z).toBeGreaterThan(garden.around.maxZ);
      standing.push({ ...spot, r: 0.25 });
    }
  });
});

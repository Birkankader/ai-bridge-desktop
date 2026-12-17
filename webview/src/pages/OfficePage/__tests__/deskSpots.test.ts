import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { buildDesk, deskKey, PLACES } from '../room/desk';
import { baseSlot, copyNumber, deskKeys, isCopy, orderKeys } from '../room/deskKeys';
import { deskCount, deskSpot, freeDeskPlace, takeOffKey } from '../room/deskSpots';
import type { DeskSlot } from '../room/items';
import { lookOf } from '../room/look';
import { DAY, Geometries, Materials } from '../room/materials';
import { HALF_DEPTH, HALF_WIDTH, type Footprint } from '../room/places';
import type { Screens } from '../room/props';

/** A square outline `size` metres a side around its middle. */
function square(size: number): Footprint {
  return { minX: -size / 2, maxX: size / 2, minZ: -size / 2, maxZ: size / 2 };
}

/** Every thing a small square, a plant a bigger one, and a slot that starts empty has nothing. */
function outlines(size = 0.1) {
  return (id: string | null, slot: DeskSlot): Footprint | null => {
    if (id === null && (slot === 'plant' || slot === 'deco' || slot === 'gadget' || slot === 'audio')) return null;
    return square(slot === 'plant' ? 0.16 : size);
  };
}

function overlaps(a: Footprint, b: Footprint): boolean {
  return a.minX < b.maxX && a.maxX > b.minX && a.minZ < b.maxZ && a.maxZ > b.minZ;
}

describe('the keys of a desk', () => {
  it('names a slot and its copies, two to nine, and nothing else', () => {
    expect(baseSlot('plant')).toBe('plant');
    expect(baseSlot('plant.2')).toBe('plant');
    expect(baseSlot('plant.9')).toBe('plant');
    for (const key of ['plant.1', 'plant.10', 'plant.0', 'plant.x', 'plant.2.3', 'chair', 'chair.2', '']) expect(baseSlot(key), key).toBeNull();
    expect(isCopy('plant.3')).toBe(true);
    expect(isCopy('plant')).toBe(false);
    expect(copyNumber('lamp.4')).toBe(4);
    expect(copyNumber('lamp')).toBe(1);
  });

  it('builds each slot, then the copies of its own kind, in order', () => {
    const keys = deskKeys({ 'plant.3': 'plant.cactus', 'plant.2': 'plant.bonsai', 'lamp.2': 'plant.bonsai', 'monitor.2': 'monitor.triple' });
    expect(keys.slice(-3)).toEqual(['monitor.2', 'plant.2', 'plant.3']);
    expect(keys).not.toContain('lamp.2');
    expect(orderKeys(['plant.2', 'deco', 'monitor', 'plant', 'chair'])).toEqual(['monitor', 'plant', 'plant.2', 'deco']);
  });
});

describe('where a desk thing goes', () => {
  it('goes into its slot while nothing bought stands there, in place of what the desk starts with', () => {
    expect(deskSpot('plant.bonsai', undefined, undefined, outlines())).toEqual({ slot: 'plant', place: null });
    expect(deskSpot('monitor.triple', { plant: 'plant.bonsai' }, undefined, outlines())).toEqual({ slot: 'monitor', place: null });
    expect(deskSpot('chair.office', undefined, undefined, outlines())).toBeNull();
  });

  it('goes into the first free copy, at a free spot near its slot, when the slot holds one bought', () => {
    const items = { plant: 'plant.bonsai', 'plant.2': 'plant.cactus' };
    const spot = deskSpot('plant.bonsai', items, { 'plant.2': { x: -0.4, z: -0.15, turn: 0 } }, outlines());
    expect(spot?.slot).toBe('plant.3');
    const place = spot!.place!;
    expect(Math.abs(place.x)).toBeLessThanOrEqual(HALF_WIDTH);
    expect(Math.abs(place.z)).toBeLessThanOrEqual(HALF_DEPTH);
    // Off every other thing on the desk, mats aside.
    const mine = { minX: place.x - 0.08, maxX: place.x + 0.08, minZ: place.z - 0.08, maxZ: place.z + 0.08 };
    const others: Array<[string, Footprint]> = [
      ['plant', square(0.16)], ['plant.2', square(0.16)], ['monitor', square(0.1)], ['keyboard', square(0.1)], ['lamp', square(0.1)], ['drink', square(0.1)],
    ];
    const at = (key: string) => (key === 'plant.2' ? { x: -0.4, z: -0.15 } : PLACES[baseSlot(key)!]);
    for (const [key, outline] of others) {
      const where = at(key);
      expect(overlaps(mine, { minX: where.x + outline.minX, maxX: where.x + outline.maxX, minZ: where.z + outline.minZ, maxZ: where.z + outline.maxZ }), key).toBe(false);
    }
    // The same answer on every computer.
    expect(deskSpot('plant.bonsai', items, { 'plant.2': { x: -0.4, z: -0.15, turn: 0 } }, outlines())).toEqual(spot);
  });

  it('cannot go on a desk without room, nor past the ninth of a kind', () => {
    // Every thing as big as the desk: nothing more fits beside the plant.
    expect(deskSpot('plant.cactus', { plant: 'plant.bonsai' }, undefined, outlines(2))).toBeNull();
    const nine = Object.fromEntries([['plant', 'plant.bonsai'], ...[2, 3, 4, 5, 6, 7, 8, 9].map(n => [`plant.${n}`, 'plant.bonsai'])]);
    expect(deskSpot('plant.bonsai', nine, undefined, () => square(0.01))).toBeNull();
    expect(freeDeskPlace(square(3), { x: 0, z: 0, turn: 0 }, [])).toBeNull();
  });

  it('goes into its slot whatever stands there with an office server that keeps one of each', () => {
    expect(deskSpot('plant.cactus', { plant: 'plant.bonsai' }, undefined, outlines(2), false)).toEqual({ slot: 'plant', place: null });
  });

  it('counts the ones the user has and the ones on the desk, and takes the last one off first', () => {
    const equipped = { plant: 'plant.bonsai', 'plant.2': 'plant.bonsai', 'plant.3': 'plant.cactus', lamp: 'lamp.lava' };
    expect(deskCount('plant.bonsai', ['plant.bonsai', 'lamp.lava'], { 'plant.bonsai': 2 }, equipped)).toEqual({ owned: 3, onDesk: 2 });
    expect(deskCount('lamp.lava', ['plant.bonsai', 'lamp.lava'], undefined, equipped)).toEqual({ owned: 1, onDesk: 1 });
    expect(takeOffKey('plant.bonsai', equipped)).toBe('plant.2');
    expect(takeOffKey('lamp.lava', equipped)).toBe('lamp');
    expect(takeOffKey('deco.duck', equipped)).toBeNull();
  });
});

describe('a desk with more than one of a kind', () => {
  const screens: Screens = {
    code: new THREE.CanvasTexture(document.createElement('canvas')),
    idle: new THREE.MeshBasicMaterial(),
    off: new THREE.MeshStandardMaterial(),
  } as unknown as Screens;

  it('builds each copy where it was put, and keys the desk by its copies', () => {
    const items = { plant: 'plant.bonsai', 'plant.2': 'plant.cactus' };
    const desk = buildDesk(lookOf('someone'), items, 7, { palette: DAY, materials: new Materials(), geometries: new Geometries(), screens }, {
      'plant.2': { x: -0.3, z: 0.1, turn: 0.5 },
    });
    expect(desk.parts.has('plant.2')).toBe(true);
    expect(desk.placeOf('plant.2')).toEqual({ x: -0.3, z: 0.1, turn: 0.5 });
    expect(desk.placeOf('plant')).toEqual(PLACES.plant);
    // A copy has nothing of its own to start with.
    const bare = buildDesk(lookOf('someone'), { 'plant.2': 'monitor.triple' }, 7, { palette: DAY, materials: new Materials(), geometries: new Geometries(), screens });
    expect(bare.parts.has('plant.2')).toBe(false);
    expect(deskKey(items)).not.toBe(deskKey({ plant: 'plant.bonsai' }));
  });
});

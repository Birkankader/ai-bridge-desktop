import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { buildKitchen, buildKitchenMat, buildKitchenWall, ORDER_SPOT } from '../room/kitchen';
import { DAY, Geometries, Materials, NIGHT } from '../room/materials';
import { DESK_HEIGHT } from '../room/props';
import { KITCHEN, kitchenOf } from '../room/wander';

beforeEach(() => {
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
});

afterEach(() => {
  vi.restoreAllMocks();
});

const materials = new Materials();
const geometries = new Geometries();
const size = (object: THREE.Object3D) => {
  object.updateMatrixWorld(true);
  return new THREE.Box3().setFromObject(object, true);
};

describe('the kitchen', () => {
  it('stands on the floor within the place the walks keep off', () => {
    for (const palette of [DAY, NIGHT]) {
      const kitchen = buildKitchen(palette, materials, geometries);
      kitchen.update?.(4);
      const box = size(kitchen.object);
      expect(box.min.y).toBeGreaterThan(-0.005);
      expect(box.min.x).toBeGreaterThan(-0.03);
      expect(box.max.x).toBeLessThan(KITCHEN.wide + 0.03);
      expect(box.max.z).toBeLessThan(KITCHEN.deep + 0.06);
    }
  });

  it('has its counter as high as the desks, so the robot takes an order as it sets one down', () => {
    expect(KITCHEN.top).toBe(DESK_HEIGHT);
    // The order waits on the counter, not on the fridge or over its edge.
    expect(ORDER_SPOT.x).toBeGreaterThan(KITCHEN.fridge + 0.1);
    expect(ORDER_SPOT.x).toBeLessThan(KITCHEN.wide - 0.1);
    expect(ORDER_SPOT.z).toBeLessThan(KITCHEN.deep - 0.1);
  });

  it('keeps to the back wall of any office, with its shelf on the wall and a mat flat before it', () => {
    const corner = kitchenOf({ minX: -3, maxX: 5, minZ: -2, maxZ: 4 });
    expect(corner.minZ).toBe(-2);
    expect(corner.maxX - corner.minX).toBeCloseTo(KITCHEN.wide, 6);
    expect(size(buildKitchenWall('Kitchen', materials, geometries)).max.z).toBeLessThan(0.4);
    expect(size(buildKitchenMat(DAY, materials, geometries)).max.y).toBeLessThan(0.03);
  });
});

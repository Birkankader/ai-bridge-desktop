import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Geometries, Materials } from '../room/materials';
import { buildSnow, buildTree } from '../room/season';

beforeEach(() => {
  // jsdom draws no canvas: the flakes are then plain points.
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('New Year in the office', () => {
  it('lets snow fall over the room, inside it and from above the walls, by the clock', () => {
    const bounds = { minX: -5, maxX: 7, minZ: -4, maxZ: 3 };
    const snow = buildSnow(bounds, 4);
    const positions = snow.object.geometry.getAttribute('position') as THREE.BufferAttribute;
    expect(positions.count).toBe(12 * 7 * 5);
    for (const t of [0, 3.2, 1_797_314_400.5]) {
      snow.update(t);
      for (let i = 0; i < positions.count; i += 1) {
        expect(positions.getX(i)).toBeGreaterThanOrEqual(bounds.minX - 0.2);
        expect(positions.getX(i)).toBeLessThanOrEqual(bounds.maxX + 0.2);
        expect(positions.getY(i)).toBeGreaterThan(0);
        expect(positions.getY(i)).toBeLessThanOrEqual(4);
        expect(positions.getZ(i)).toBeGreaterThanOrEqual(bounds.minZ - 0.11);
        expect(positions.getZ(i)).toBeLessThanOrEqual(bounds.maxZ + 0.11);
      }
    }
    // The same moment is the same snow; a later one is not.
    snow.update(10);
    const at10 = Array.from(positions.array);
    snow.update(11);
    expect(Array.from(positions.array)).not.toEqual(at10);
    snow.update(10);
    expect(Array.from(positions.array)).toEqual(at10);
    snow.dispose();
  });

  it('has no more flakes than a computer should draw, however large the room', () => {
    const snow = buildSnow({ minX: 0, maxX: 60, minZ: 0, maxZ: 60 }, 4);
    expect(snow.object.geometry.getAttribute('position').count).toBe(1600);
    snow.dispose();
  });

  it('stands a slim tree with lights in the corner', () => {
    const materials = new Materials();
    const geometries = new Geometries();
    const tree = buildTree(materials, geometries, true);
    tree.update(12.5);
    tree.object.updateMatrixWorld(true);
    const box = new THREE.Box3().setFromObject(tree.object);
    expect(box.min.y).toBeGreaterThan(-0.01);
    expect(box.max.y).toBeGreaterThan(1.2);
    // Off the walkways round the corner, presents included.
    expect(Math.max(-box.min.x, box.max.x, -box.min.z, box.max.z)).toBeLessThanOrEqual(0.42);
    materials.dispose();
    geometries.dispose();
  });
});

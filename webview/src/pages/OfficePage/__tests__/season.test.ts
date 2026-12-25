import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { edgeOf, gardenOf, isIndoors } from '../room/garden';
import { Geometries, Materials } from '../room/materials';
import { buildGarland, buildPresents, buildSnow, buildTree, countdownAt, MOST_PRESENTS, TREE_REACH } from '../room/season';

beforeEach(() => {
  // jsdom draws no canvas: the flakes are then plain points.
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
});

afterEach(() => {
  vi.restoreAllMocks();
});

const DESKS = { minX: -5, maxX: 7, minZ: -4, maxZ: 3 };
const LOUNGE = { minX: 7, maxX: 11, minZ: -4, maxZ: 4 };

describe('the snow outside at New Year', () => {
  it('falls round the building by the clock, and never inside it', () => {
    const snow = buildSnow([DESKS, LOUNGE], 4);
    const garden = gardenOf([DESKS, LOUNGE]);
    const positions = snow.object.geometry.getAttribute('position') as THREE.BufferAttribute;
    expect(positions.count).toBeGreaterThan(200);
    for (const t of [0, 3.2, 1_797_314_400.5]) {
      snow.update(t);
      for (let i = 0; i < positions.count; i += 1) {
        const at = { x: positions.getX(i), z: positions.getZ(i) };
        expect(isIndoors(garden, at), `${at.x},${at.z}`).toBe(false);
        expect(edgeOf(garden, at)).toBeGreaterThan(-0.2);
        expect(positions.getY(i)).toBeGreaterThan(-0.2);
        expect(positions.getY(i)).toBeLessThanOrEqual(4);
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

  it('leaves out the flakes that would be seen in front of the room, as if they fell in it', () => {
    const snow = buildSnow([DESKS], 4);
    const positions = snow.object.geometry.getAttribute('position') as THREE.BufferAttribute;
    const camera = new THREE.OrthographicCamera(-10, 10, 10, -10, 0.1, 100);
    camera.position.set(20, 20, 20);
    camera.lookAt(1, 0, 0);
    camera.updateMatrixWorld(true);
    snow.update(5, camera);
    const sight = new THREE.Raycaster();
    const room = new THREE.Box3(new THREE.Vector3(DESKS.minX, 0, DESKS.minZ), new THREE.Vector3(DESKS.maxX, 2.5, DESKS.maxZ));
    const direction = camera.getWorldDirection(new THREE.Vector3());
    let shown = 0;
    for (let i = 0; i < positions.count; i += 1) {
      const at = new THREE.Vector3().fromBufferAttribute(positions, i);
      if (at.y < -100) continue;
      shown += 1;
      sight.set(at, direction);
      expect(sight.ray.intersectsBox(room)).toBe(false);
    }
    expect(shown).toBeGreaterThan(100);
    expect(shown).toBeLessThan(positions.count);
    snow.dispose();
  });

  it('has no more flakes than a computer should draw, however large the room', () => {
    const snow = buildSnow([{ minX: 0, maxX: 90, minZ: 0, maxZ: 90 }], 4);
    expect(snow.object.geometry.getAttribute('position').count).toBeLessThanOrEqual(1600);
    snow.dispose();
  });
});

describe('the room dressed for New Year', () => {
  const materials = new Materials();
  const geometries = new Geometries();
  const size = (object: THREE.Object3D) => {
    object.updateMatrixWorld(true);
    return new THREE.Box3().setFromObject(object, true);
  };

  it('stands a tree on the floor that reaches no farther than the room keeps free for it', () => {
    const tree = buildTree(materials, geometries);
    tree.update?.(12.5);
    const box = size(tree.object);
    expect(box.min.y).toBeGreaterThan(-0.01);
    expect(box.max.y).toBeGreaterThan(1.2);
    expect(box.max.y).toBeLessThan(2.4);
    expect(Math.max(-box.min.x, box.max.x, -box.min.z, box.max.z)).toBeLessThanOrEqual(TREE_REACH);
  });

  it('lays a present for everyone, up to as many as fit under the tree', () => {
    const few = buildPresents(['#ff0000', '#00ff00'], materials, geometries);
    const many = buildPresents(Array.from({ length: 40 }, () => '#ff0000'), materials, geometries);
    const most = buildPresents(Array.from({ length: MOST_PRESENTS }, () => '#ff0000'), materials, geometries);
    const parts = (group: THREE.Object3D) => { let n = 0; group.traverse(() => { n += 1; }); return n; };
    expect(parts(few)).toBeGreaterThan(1);
    expect(size(many).equals(size(most))).toBe(true);
  });

  it('hangs a garland as long as its wall', () => {
    const garland = buildGarland(6, [0.5], materials, geometries);
    garland.update?.(1);
    const box = size(garland.object);
    expect(box.max.x - box.min.x).toBeGreaterThan(5.5);
    expect(box.max.x - box.min.x).toBeLessThan(6.6);
  });
});

describe('the countdown on the sign', () => {
  it('counts the days to the last evening of the year, and greets the new one through January', () => {
    expect(countdownAt(new Date(2026, 11, 25, 23, 59))).toEqual({ kind: 'days', days: 6 });
    expect(countdownAt(new Date(2026, 11, 30, 0, 1))).toEqual({ kind: 'days', days: 1 });
    expect(countdownAt(new Date(2026, 11, 31, 12))).toEqual({ kind: 'tonight' });
    expect(countdownAt(new Date(2027, 0, 1))).toEqual({ kind: 'begun', year: 2027 });
  });
});

import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { buildBoards, buildPanelling, buildPendant, buildStringLights } from '../room/dressing';
import { DAY, Geometries, Materials, NIGHT } from '../room/materials';
import { SeeThrough } from '../room/seeThrough';

function thing(x: number, z: number, material: THREE.Material): THREE.Group {
  const group = new THREE.Group();
  const mesh = new THREE.Mesh(new THREE.BoxGeometry(0.8, 2, 0.8), material);
  mesh.position.y = 1;
  // As the dot over a person's head is: a picture, which a ray asks the camera for.
  group.add(mesh, new THREE.Sprite());
  group.position.set(x, 0, z);
  return group;
}

describe('SeeThrough', () => {
  it('draws only what hides the figure see-through, and leaves its own material on it', () => {
    const camera = new THREE.PerspectiveCamera();
    camera.position.set(0, 2.5, 5);
    camera.updateMatrixWorld();
    const own = new THREE.MeshStandardMaterial({ color: '#336699' });
    const before = thing(0, 2, own);
    const behind = thing(0, -2, own);
    const beside = thing(3, 2, own);
    const scene = new THREE.Group();
    scene.add(before, behind, beside);
    scene.updateMatrixWorld(true);
    const past = new SeeThrough();
    past.look(0.1, camera, new THREE.Vector3(0, 0, 0), () => [before, behind, beside]);
    expect([before, behind, beside].map(object => past.has(object))).toEqual([true, false, false]);
    const drawn = () => [before, behind, beside].map(object => ((object.children[0] as THREE.Mesh).material as THREE.Material).opacity);
    let during: number[] = [];
    past.draw(() => { during = drawn(); });
    expect(during[0]).toBeLessThan(0.5);
    expect(during.slice(1)).toEqual([1, 1]);
    expect(drawn()).toEqual([1, 1, 1]);
    expect((before.children[0] as THREE.Mesh).material).toBe(own);
    // Walked on: it is whole again a moment later.
    for (let i = 0; i < 6; i += 1) past.look(0.1, camera, new THREE.Vector3(9, 0, 5), () => [before, behind, beside]);
    expect(past.has(before)).toBe(false);
    past.clear();
  });
});

describe('what the room is finished with', () => {
  it('lays the same boards on every computer, inside the walls', () => {
    const bounds = { minX: -3, maxX: 5, minZ: -2, maxZ: 2.5 };
    const materials = new Materials();
    const boards = [0, 1].map(() => buildBoards(bounds, DAY.boards, materials));
    const [a, b] = boards.map(board => Array.from(board.geometry.getAttribute('position').array));
    expect(a).toEqual(b);
    const box = new THREE.Box3().setFromObject(boards[0]);
    expect(box.min.x).toBeGreaterThanOrEqual(bounds.minX - 1e-5);
    expect(box.max.x).toBeLessThanOrEqual(bounds.maxX + 1e-5);
    expect(box.min.z).toBeGreaterThanOrEqual(bounds.minZ - 1e-5);
    expect(box.max.z).toBeLessThanOrEqual(bounds.maxZ + 1e-5);
    expect(box.max.y - box.min.y).toBeLessThan(1e-6);
  });

  it('keeps the panelling under the windows and the lamps over the heads, by day and by night', () => {
    for (const palette of [DAY, NIGHT]) {
      const materials = new Materials();
      const geometries = new Geometries();
      const panelling = new THREE.Box3().setFromObject(buildPanelling(6, palette, materials, geometries));
      expect(panelling.max.y).toBeLessThan(0.9);
      expect(panelling.max.x - panelling.min.x).toBeCloseTo(6, 3);
      const lamp = new THREE.Box3().setFromObject(buildPendant(2.6, palette, materials, geometries));
      expect(lamp.min.y).toBeGreaterThan(1.9);
      expect(lamp.max.y).toBeLessThan(2.65);
      const lights = new THREE.Box3().setFromObject(buildStringLights(8, palette, materials, geometries));
      expect(lights.max.x - lights.min.x).toBeLessThan(8.1);
      materials.dispose();
      geometries.dispose();
    }
  });
});

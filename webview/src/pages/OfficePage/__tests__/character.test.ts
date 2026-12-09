import * as THREE from 'three';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { buildCharacter, SEAT_HEIGHT, type Character } from '../room/character';
import { lookOf } from '../room/look';
import { Geometries, Materials } from '../room/materials';

// jsdom draws no canvas: the sleeper's "z" is drawn on none, as on a computer without one.
beforeAll(() => {
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
});

function figure(): Character {
  return buildCharacter(lookOf('bkader'), new Materials(), new Geometries(), 7);
}

/** The lowest and highest point of the figure's meshes (the zs, sprites, left out). */
function heights(character: Character): { min: number; max: number } {
  character.root.updateMatrixWorld(true);
  const box = new THREE.Box3();
  character.root.traverse(object => {
    if ((object as THREE.Mesh).isMesh) box.union(new THREE.Box3().setFromObject(object));
  });
  return { min: box.min.y, max: box.max.y };
}

function labelHeight(character: Character): number {
  character.root.updateMatrixWorld(true);
  return character.labelAnchor.getWorldPosition(new THREE.Vector3()).y;
}

describe('buildCharacter', () => {
  it('sits until the room stands it up', () => {
    const character = figure();
    expect(character.motion).toEqual({ stand: 0, walk: 0, step: 0 });
    character.setState('idle');
    character.update(1, 10);
    const seated = heights(character);
    // The feet are on the floor and the name tag where it always was.
    expect(seated.min).toBeCloseTo(0, 1);
    expect(labelHeight(character)).toBeCloseTo(SEAT_HEIGHT + 0.98);
  });

  it('stands with its feet on the floor, taller by the thigh, its name tag rising with it', () => {
    const character = figure();
    character.setState('idle');
    character.update(1, 10);
    const seated = heights(character);
    const seatedLabel = labelHeight(character);
    character.motion.stand = 1;
    character.update(1, 10);
    const standing = heights(character);
    expect(standing.min).toBeGreaterThan(-0.02);
    expect(standing.min).toBeLessThan(0.02);
    expect(standing.max - seated.max).toBeGreaterThan(0.25);
    expect(labelHeight(character) - seatedLabel).toBeGreaterThan(0.25);
  });

  it('keeps a foot on the floor all through a stride', () => {
    const character = figure();
    character.setState('working');
    character.motion.stand = 1;
    character.motion.walk = 1;
    for (let step = 0; step < Math.PI * 2; step += 0.2) {
      character.motion.step = step;
      character.update(step, 10);
      const { min } = heights(character);
      expect(min, `at step ${step.toFixed(1)}`).toBeGreaterThan(-0.06);
      expect(min, `at step ${step.toFixed(1)}`).toBeLessThan(0.03);
    }
  });

  it('swings its legs the opposite ways', () => {
    const character = figure();
    character.motion.stand = 1;
    character.motion.walk = 1;
    character.motion.step = Math.PI / 2;
    character.update(0, 10);
    character.root.updateMatrixWorld(true);
    // At the top of the swing one foot is in front of the hips and the other behind them. A foot
    // hangs below its knee, the only mesh there that is not a capsule.
    const feet: number[] = [];
    character.root.traverse(object => {
      const mesh = object as THREE.Mesh;
      if (mesh.isMesh && mesh.geometry.type !== 'CapsuleGeometry' && Math.abs(mesh.position.y + 0.49) < 1e-6) {
        feet.push(mesh.getWorldPosition(new THREE.Vector3()).z);
      }
    });
    expect(feet).toHaveLength(2);
    expect(Math.sign(feet[0])).toBe(-Math.sign(feet[1]));
  });
});

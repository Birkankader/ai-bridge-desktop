import * as THREE from 'three';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { buildCharacter, reachFor, SEAT_HEIGHT, type Character, type Treat } from '../room/character';
import { HELD_FROM, HELD_UNTIL } from '../room/gifts';
import { DESK_HEIGHT } from '../room/props';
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

describe('a gift on the desk', () => {
  /** Where the room puts a gift: right of the keyboard, in the seated figure's own space. */
  const AT = { x: -0.38, y: DESK_HEIGHT, z: 0.4 };

  function treat(phase: number): Treat {
    return { phase, at: AT, height: 0.094, kind: 'drink', tilt: 0.9 };
  }

  function seated(state: 'idle' | 'working', phase: number): Character {
    const character = figure();
    character.setState(state);
    for (let i = 0; i < 4; i += 1) character.update(i, 10);
    character.motion.treat = treat(phase);
    character.update(5, 10);
    character.root.updateMatrixWorld(true);
    return character;
  }

  it('reaches the hand to a point within reach', () => {
    const shoulder = new THREE.Group();
    shoulder.position.set(-0.2, 0.34, 0);
    const elbow = new THREE.Group();
    elbow.position.y = -0.23;
    shoulder.add(elbow);
    const hand = new THREE.Object3D();
    hand.position.y = -0.2;
    elbow.add(hand);
    const out = { sx: 0, sz: 0, ex: 0 };
    for (const target of [
      { x: -0.1, y: 0.47, z: 0.25 },
      { x: -0.43, y: 0.25, z: 0.3 },
      { x: -0.2, y: 0.1, z: 0.2 },
      { x: 0.05, y: 0.4, z: 0.2 },
    ]) {
      reachFor(target, shoulder.position, out);
      shoulder.rotation.set(out.sx, 0, out.sz);
      elbow.rotation.set(out.ex, 0, 0);
      shoulder.updateMatrixWorld(true);
      const at = hand.getWorldPosition(new THREE.Vector3());
      expect(at.distanceTo(new THREE.Vector3(target.x, target.y, target.z)), JSON.stringify(target)).toBeLessThan(1e-6);
      // The elbow bends forward, never backward.
      expect(out.ex).toBeLessThanOrEqual(0);
    }
  });

  it('holds nothing between sips, nor before taking it or after putting it down', () => {
    for (const phase of [-1, HELD_FROM - 0.05, HELD_UNTIL + 0.05]) {
      expect(seated('idle', phase).held.visible, `${phase}`).toBe(false);
    }
    expect(seated('working', 0.5).held.visible).toBe(true);
  });

  it('takes it from where it stands on the desk', () => {
    for (const state of ['idle', 'working'] as const) {
      const character = seated(state, HELD_FROM + 0.001);
      const at = character.held.getWorldPosition(new THREE.Vector3());
      expect(at.distanceTo(new THREE.Vector3(AT.x, AT.y, AT.z)), state).toBeLessThan(0.04);
    }
  });

  it('brings it up to the mouth, upright on the way', () => {
    const lifting = seated('idle', 0.28);
    const up = new THREE.Vector3(0, 1, 0).applyQuaternion(lifting.held.getWorldQuaternion(new THREE.Quaternion()));
    expect(up.y).toBeGreaterThan(0.999);
    const drinking = seated('idle', 0.5);
    const at = drinking.held.getWorldPosition(new THREE.Vector3());
    // Its rim at the face: well above the desk, in front of the chest.
    expect(at.y + 0.094).toBeGreaterThan(SEAT_HEIGHT + 0.45);
    expect(at.y).toBeGreaterThan(DESK_HEIGHT + 0.15);
    expect(at.z).toBeGreaterThan(0.05);
    expect(at.z).toBeLessThan(0.4);
    // Tipped toward the mouth there.
    const tipped = new THREE.Vector3(0, 1, 0).applyQuaternion(drinking.held.getWorldQuaternion(new THREE.Quaternion()));
    expect(tipped.z).toBeLessThan(-0.3);
  });

  it('lets it be while the figure stands', () => {
    const character = figure();
    character.motion.stand = 1;
    character.motion.treat = treat(0.5);
    character.update(1, 10);
    expect(character.held.visible).toBe(false);
  });
});

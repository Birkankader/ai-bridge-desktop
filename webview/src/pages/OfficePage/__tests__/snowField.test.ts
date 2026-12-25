import * as THREE from 'three';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { gardenOf, isIndoors } from '../room/garden';
import { Geometries, Materials } from '../room/materials';
import { SnowField } from '../room/snowField';
import { BALL_MAX, type Snowman } from '../room/snowman';

beforeAll(() => {
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
});

const DESKS = { minX: -5, maxX: 5, minZ: -4, maxZ: 3 };
const garden = gardenOf([DESKS]);
/** A place on the snow before the front wall, and the same as the server keeps it. */
const FREE = { x: 0, z: 4 };
const local = (point: { x: number; z: number }) => ({ x: point.x - DESKS.minX, z: point.z - DESKS.minZ });
const snowman = (id: number, at: { x: number; z: number }, balls = 1): Snowman => ({
  id, ...local(at), balls: Array.from({ length: balls }, (_, i) => ({ r: 0.25 - i * 0.05, ...local(at) })), parts: [], by: 'ada',
});

describe('the snowmen in the garden', () => {
  let field: SnowField;
  beforeEach(() => {
    field = new SnowField(new Materials(), new Geometries());
    field.lay(garden);
  });
  const standing = () => (field.group.children[0] as THREE.Group).children.map(object => ({ x: object.position.x, z: object.position.z, shown: object.visible }));

  it('are rolled on the snow and not on the office’s floor', () => {
    expect(field.canRoll(FREE)).toBe(true);
    expect(field.canRoll({ x: 0, z: 0 })).toBe(false);
    field.setSnowmen([snowman(1, FREE)]);
    expect(field.canRoll(FREE)).toBe(false);
  });

  it('start as a ball that grows while it is held, up to a limit, at the place the server is asked for', () => {
    field.startBall(FREE);
    expect(field.canRoll({ x: 2, z: 4 })).toBe(false);
    field.growBall(1);
    field.growBall(60);
    expect(field.endBall()).toEqual({ ...local(FREE), r: BALL_MAX });
    expect(field.endBall()).toBeNull();
    // It stays until the server names it.
    field.setSnowmen([{ ...snowman(1, FREE), balls: [{ r: BALL_MAX, ...local(FREE) }] }]);
    expect(field.canRoll({ x: 2, z: 4 })).toBe(true);
  });

  it('are dragged to another place, or onto another one, and back from where nothing can stand', () => {
    field.setSnowmen([snowman(1, FREE), snowman(2, { x: 2, z: 4 })]);
    field.startDrag(1, FREE);
    field.dragTo({ x: 1, z: 4.1 });
    expect(field.dragging).toBe(true);
    expect(field.drop()).toEqual({ action: 'move', id: 1, x: 6, z: 8.1 });
    field.startDrag(1, { x: 1, z: 4.1 });
    field.dragTo({ x: 2, z: 4 });
    expect(field.drop()).toEqual({ action: 'stack', id: 1, onto: 2 });
    expect(standing()[0].shown).toBe(false);
    field.forget();
    expect(standing()[0]).toMatchObject({ x: 0, z: 4, shown: true });
    field.startDrag(1, FREE);
    field.dragTo({ x: 0, z: 0 });
    expect(field.drop()).toBeNull();
    expect(standing()[0]).toMatchObject({ x: 0, z: 4 });
  });

  it('stand outside even when their place is on the office’s floor', () => {
    field.setSnowmen([snowman(1, { x: 0, z: 0 }), snowman(2, { x: 0.2, z: 1 })]);
    const [first, second] = standing();
    expect(isIndoors(garden, first)).toBe(false);
    expect(isIndoors(garden, second)).toBe(false);
    expect(Math.hypot(first.x - second.x, first.z - second.z)).toBeGreaterThan(0.5);
  });
});

import { describe, expect, it } from 'vitest';
import {
  addPlace, createBody, findWay, isFree, placeOn, pushOut, readRoam, ROAM_RADIUS, ROAM_SPEED, slide, stepBody,
  type Box, type RoamFloor, type Track,
} from '../room/roam';
import type { Point } from '../room/wander';

const box = (x: number, z: number, halfX: number, halfZ: number, turn = 0): Box => ({ x, z, turn, minX: -halfX, maxX: halfX, minZ: -halfZ, maxZ: halfZ });

/** A room of 6 by 4 metres with what is given standing in it. */
function floorOf(boxes: Box[] = [], rounds: RoamFloor['rounds'] = []): RoamFloor {
  return { rooms: [{ minX: 0, maxX: 6, minZ: 0, maxZ: 4 }], boxes, rounds };
}

/** Walks `body` toward `want` for `seconds`, checking every frame that it stands in nothing. */
function walk(floor: RoamFloor, from: Point, want: Point, seconds: number, dt = 1 / 60): Point {
  const body = createBody(from, 0);
  for (let t = 0; t < seconds; t += dt) {
    stepBody(body, want, dt, floor);
    expect(isFree(floor, body, ROAM_RADIUS - 0.02)).toBe(true);
  }
  return body;
}

describe('a free walk', () => {
  it('goes where it is steered, at walking speed, and turns that way', () => {
    const body = createBody({ x: 1, z: 2 }, 0);
    for (let i = 0; i < 60; i += 1) stepBody(body, { x: ROAM_SPEED, z: 0 }, 1 / 60, floorOf());
    expect(body.x).toBeGreaterThan(1 + ROAM_SPEED * 0.8);
    expect(body.x).toBeLessThan(1 + ROAM_SPEED);
    expect(body.z).toBeCloseTo(2, 5);
    expect(body.heading).toBeCloseTo(Math.PI / 2, 2);
    expect(body.walk).toBeGreaterThan(0.9);
  });

  it('stops at the walls and at what stands in the way, and slides along it', () => {
    const wall = walk(floorOf(), { x: 5, z: 2 }, { x: 3, z: 0 }, 2);
    expect(wall.x).toBeLessThanOrEqual(6 - ROAM_RADIUS + 0.01);
    const desk = floorOf([box(3, 2, 0.5, 0.5)]);
    const ahead = walk(desk, { x: 1, z: 2 }, { x: 2, z: 0 }, 2);
    expect(ahead.x).toBeCloseTo(2.5 - ROAM_RADIUS, 1);
    // At an angle it goes on along the side of it and past.
    const past = walk(desk, { x: 1, z: 2 }, { x: 1.6, z: 1.2 }, 1.6);
    expect(past.z).toBeGreaterThan(2.7);
  });

  it('walks through nothing thin, however long a frame takes', () => {
    const board = floorOf([box(3, 2, 0.02, 2)]);
    expect(walk(board, { x: 2, z: 2 }, { x: 3.4, z: 0 }, 2, 0.25).x).toBeLessThan(3);
  });

  it('is moved out of a thing put down on it', () => {
    const turned = floorOf([box(3, 2, 0.6, 0.3, 0.7)]);
    const out = pushOut(turned, { x: 3.1, z: 2.05 });
    expect(isFree(turned, out, ROAM_RADIUS - 0.01)).toBe(true);
    expect(slide(turned, out, out)).toEqual(out);
  });
});

describe('the way to a click', () => {
  it('is a straight line where nothing stands, and goes around what does', () => {
    expect(findWay(floorOf(), { x: 1, z: 1 }, { x: 5, z: 3 })).toEqual([{ x: 5, z: 3 }]);
    const shelf = floorOf([box(3, 1.4, 0.2, 1.4)]);
    const way = findWay(shelf, { x: 1, z: 1 }, { x: 5, z: 1 });
    expect(way?.length).toBeGreaterThan(1);
    expect(way?.[way.length - 1]).toEqual({ x: 5, z: 1 });
    // Past the open end of the shelf.
    expect(Math.max(...(way ?? []).map(point => point.z))).toBeGreaterThan(2.8);
  });

  it('ends on the free floor beside a thing that was clicked', () => {
    const desk = floorOf([box(4, 2, 0.5, 0.5)]);
    const end = findWay(desk, { x: 1, z: 2 }, { x: 4, z: 2 })?.pop();
    expect(end).toBeDefined();
    expect(isFree(desk, end as Point)).toBe(true);
  });

  it('is none where everything is shut off', () => {
    expect(findWay(floorOf([box(3, 2, 0.1, 2)]), { x: 1, z: 2 }, { x: 5, z: 2 })).toBeNull();
  });
});

describe("someone else's walk", () => {
  const at = (x: number, ms: number) => ({ id: 'ayse', x, z: 1, heading: 0, at: ms });

  it('is drawn between the places the server passed on', () => {
    const track: Track = { places: [] };
    addPlace(track, at(1, 1000));
    addPlace(track, at(1, 1000));
    addPlace(track, at(2, 1200));
    expect(track.places).toHaveLength(2);
    expect(placeOn(track, 1100)?.x).toBeCloseTo(1.5);
    expect(placeOn(track, 5000)?.x).toBe(2);
    expect(placeOn({ places: [] }, 0)).toBeNull();
  });

  it('starts off from where they stood, not back when they stopped', () => {
    const track: Track = { places: [] };
    addPlace(track, at(1, 1000));
    addPlace(track, at(2, 9000));
    expect(placeOn(track, 5000)?.x).toBe(1);
  });

  it('turns the short way round', () => {
    const track: Track = { places: [] };
    addPlace(track, { ...at(1, 0), heading: 3 });
    addPlace(track, { ...at(1, 100), heading: -3 });
    expect(Math.abs(placeOn(track, 50)?.heading ?? 0)).toBeCloseTo(Math.PI, 1);
  });
});

describe('readRoam', () => {
  it('reads who walks and whether everyone may carry things', () => {
    expect(readRoam({
      roamers: [
        { id: 'can', x: 1, z: 2, heading: 0.5, at: 7, doing: { kind: 'sit', target: 'item.3', since: 5 }, carry: null },
        { id: 'elif', x: 1, z: 2, heading: 0, at: 7, carry: 4 },
        { id: '', x: 1, z: 2, heading: 0, at: 7 },
        { id: 'x', x: 'a' },
      ],
      carry: true,
    })).toEqual({
      roamers: [
        { id: 'can', x: 1, z: 2, heading: 0.5, at: 7, doing: { kind: 'sit', target: 'item.3', since: 5 }, carry: undefined },
        { id: 'elif', x: 1, z: 2, heading: 0, at: 7, doing: undefined, carry: 4 },
      ],
      carry: true,
    });
  });

  it('knows a server without it', () => {
    expect(readRoam(null)).toBeNull();
    expect(readRoam(undefined)).toBeNull();
  });
});

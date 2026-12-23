import { describe, expect, it } from 'vitest';
import { layoutFor, type Layout } from '../room/layout';
import { LOUNGE_DEPTH, MAX_OFFICE_X, readRoomPlace } from '../room/lounge';
import {
  coverOf,
  fitsOffice,
  isOfficePlace,
  officeFloorOf,
  placeAt,
  pointOf,
  reachesPast,
  settleLounge,
  settleOffice,
  TREE_CORNER,
  type OfficePlace,
} from '../room/officeFloor';
import { floorPlan, isClear, type Bounds } from '../room/wander';

/**
 * The room inside its walls, as OfficeScene's floorBounds makes it while something for the office
 * stands among the desks: with the floor in front of the last row (FRONT_ROOM).
 */
function floorOf(layout: Layout): Bounds {
  const { minX, maxX, minZ, maxZ } = layout.bounds;
  return { minX: minX - 1.6, maxX: maxX + 1.6, minZ: minZ - 1.7, maxZ: maxZ + 1.1 + 1.8 };
}

function officeOf(people: number) {
  const layout = layoutFor(people);
  const plan = floorPlan(layout, floorOf(layout));
  return { plan, floor: officeFloorOf(plan) };
}

/** A plant's footprint and a sofa's. */
const PLANT = { minX: -0.25, maxX: 0.25, minZ: -0.25, maxZ: 0.25 };
const SOFA = { minX: -0.9, maxX: 0.9, minZ: -0.4, maxZ: 0.4 };

function overlaps(a: Bounds, b: Bounds): boolean {
  return a.minX < b.maxX && a.maxX > b.minX && a.minZ < b.maxZ && a.maxZ > b.minZ;
}

describe('the desks’ floor for the office’s things', () => {
  it('keeps the walkways, the desks and the tree’s corner free', () => {
    for (const people of [1, 4, 9, 16]) {
      const { plan, floor } = officeOf(people);
      // A figure on any walkway: no thing that fits may stand there.
      for (const x of [plan.left, plan.right]) {
        for (let z = plan.rungs[0]; z <= plan.rungs[plan.rungs.length - 1]; z += 0.25) {
          const place = { x: x - plan.floor.minX, z: z - plan.floor.minZ, turn: 0 };
          expect(fitsOffice(floor, place, PLANT), `${people}: ${x}, ${z}`).toBe(false);
        }
      }
      for (const z of plan.rungs) {
        for (let x = plan.left; x <= plan.right; x += 0.25) {
          const place = { x: x - plan.floor.minX, z: z - plan.floor.minZ, turn: 0 };
          expect(fitsOffice(floor, place, PLANT), `${people}: ${x}, ${z}`).toBe(false);
        }
      }
      for (const desk of plan.desks) {
        const middle = { x: (desk.minX + desk.maxX) / 2 - plan.floor.minX, z: (desk.minZ + desk.maxZ) / 2 - plan.floor.minZ, turn: 0 };
        expect(fitsOffice(floor, middle, PLANT)).toBe(false);
      }
      const corner = { x: floor.width - TREE_CORNER / 2, z: floor.depth - TREE_CORNER / 2, turn: 0 };
      expect(fitsOffice(floor, corner, PLANT)).toBe(false);
    }
  });

  it('finds a free spot for a sofa and a plant in a room of any size', () => {
    for (const people of [1, 2, 4, 6, 9, 16]) {
      const { plan, floor } = officeOf(people);
      for (const footprint of [PLANT, SOFA]) {
        const place = settleOffice(floor, { x: floor.width / 2, z: 0.4, turn: 0 }, footprint);
        expect(place, `${people}`).not.toBeNull();
        expect(fitsOffice(floor, place!, footprint)).toBe(true);
        // Nobody walks into it: every point of it is off the walkways.
        const cover = coverOf(place!, footprint);
        const world = { minX: cover.minX + plan.floor.minX, maxX: cover.maxX + plan.floor.minX, minZ: cover.minZ + plan.floor.minZ, maxZ: cover.maxZ + plan.floor.minZ };
        for (const rung of plan.rungs) expect(overlaps(world, { minX: plan.left, maxX: plan.right, minZ: rung - 0.2, maxZ: rung + 0.2 })).toBe(false);
      }
    }
  });

  it('settles a place the same way every time, off what stands there already, and keeps a free one', () => {
    const { floor } = officeOf(6);
    const first = settleOffice(floor, { x: floor.width / 2, z: 0.4, turn: 0.3 }, SOFA)!;
    expect(settleOffice(floor, first, SOFA)).toEqual(first);
    expect(settleOffice(floor, { x: floor.width / 2, z: 0.4, turn: 0.3 }, SOFA)).toEqual(first);
    const second = settleOffice(floor, first, SOFA, [coverOf(first, SOFA)])!;
    expect(second).not.toEqual(first);
    expect(overlaps(coverOf(first, SOFA), coverOf(second, SOFA))).toBe(false);
    expect(second.floor).toBe('office');
  });

  it('says so when nothing is free near the place', () => {
    const { floor } = officeOf(4);
    const huge = { minX: -30, maxX: 30, minZ: -30, maxZ: 30 };
    expect(settleOffice(floor, { x: 1, z: 1, turn: 0 }, huge)).toBeNull();
  });

  it('has room for a small thing without growing, and grows only for one that needs the floor in front', () => {
    for (const people of [1, 2, 4, 6, 9, 16]) {
      // As OfficeScene's floorBounds makes it while nothing needs the floor in front of the last row.
      const layout = layoutFor(people);
      const { minX, maxX, minZ, maxZ } = layout.bounds;
      const base = officeFloorOf(floorPlan(layout, { minX: minX - 1.6, maxX: maxX + 1.6, minZ: minZ - 1.7, maxZ: maxZ + 1.1 }));
      const plant = settleOffice(base, { x: base.width / 2, z: 0.4, turn: 0 }, PLANT);
      expect(plant, `${people}`).not.toBeNull();
      expect(reachesPast(base.depth, plant!, PLANT), `${people}`).toBe(false);
      // A sofa fits there only in a large office; otherwise it has room on the floor in front.
      const sofa = settleOffice(base, { x: base.width / 2, z: 0.4, turn: 0 }, SOFA)
        ?? settleOffice(officeOf(people).floor, { x: base.width / 2, z: 0.4, turn: 0 }, SOFA);
      expect(sofa, `${people}`).not.toBeNull();
      expect(reachesPast(base.depth, sofa!, SOFA), `${people}`).toBe(!fitsOffice(base, sofa!, SOFA));
      expect(reachesPast(base.depth, { x: base.width / 2, z: base.depth + 0.5, turn: 0, floor: 'office' }, PLANT)).toBe(true);
      expect(reachesPast(base.depth, { x: base.width / 2, z: base.depth - 0.1, turn: 0, floor: 'office' }, PLANT)).toBe(true);
      // The lounge's places count from its own back wall: never past the desks' floor.
      expect(reachesPast(base.depth, { x: 2, z: base.depth + 3, turn: 0 }, PLANT)).toBe(false);
    }
  });

  it('is one floor with the lounge while a thing is placed', () => {
    const { floor } = officeOf(4);
    const among: OfficePlace = { x: 1.25, z: 0.5, turn: 0, floor: 'office' };
    expect(pointOf(floor, among)).toEqual({ x: 1.25 - floor.width, z: 0.5 });
    expect(placeAt(floor, pointOf(floor, among), 0)).toEqual(among);
    expect(placeAt(floor, { x: 2, z: 3 }, 0.5)).toEqual({ x: 2, z: 3, turn: 0.5 });
    expect(isOfficePlace(placeAt(floor, { x: 2, z: LOUNGE_DEPTH + 1 }, 0))).toBe(true);
    expect(pointOf(floor, { x: 2, z: 3, turn: 0 })).toEqual({ x: 2, z: 3 });
  });

  it('reads a place among the desks from the server, and refuses a floor it does not know', () => {
    expect(readRoomPlace({ x: 12, z: 30, turn: 0, floor: 'office' })).toEqual({ x: 12, z: 30, turn: 0, floor: 'office' });
    expect(readRoomPlace({ x: 2, z: 3, turn: 0, floor: null })).toEqual({ x: 2, z: 3, turn: 0 });
    expect(readRoomPlace({ x: 2, z: 3, turn: 0, floor: 'roof' })).toBeNull();
    expect(readRoomPlace({ x: MAX_OFFICE_X + 1, z: 3, turn: 0, floor: 'office' })).toBeNull();
  });

  it('leaves the walkways to the walkers', () => {
    const { plan, floor } = officeOf(9);
    // A plant settled anywhere stands where a walker on the plan is never sent.
    for (let x = 0.3; x < floor.width; x += 0.7) {
      for (let z = 0.3; z < floor.depth; z += 0.7) {
        const place = settleOffice(floor, { x, z, turn: 0 }, PLANT);
        if (!place) continue;
        const middle = { x: place.x + plan.floor.minX, z: place.z + plan.floor.minZ };
        const onWay = plan.rungs.some(rung => Math.abs(middle.z - rung) < 0.3 && middle.x > plan.left - 0.3 && middle.x < plan.right + 0.3)
          || [plan.left, plan.right].some(rail => Math.abs(middle.x - rail) < 0.3 && middle.z > plan.rungs[0] - 0.3 && middle.z < plan.rungs[plan.rungs.length - 1] + 0.3);
        expect(onWay, `${x}, ${z}`).toBe(false);
        expect(isClear(plan, middle, 0.1), `${x}, ${z}`).toBe(true);
      }
    }
  });
});

describe('settleLounge', () => {
  const half = { minX: -0.4, maxX: 0.4, minZ: -0.4, maxZ: 0.4 };
  const cover = (x: number, z: number): Bounds => coverOf({ x, z, turn: 0 }, half);
  const meet = (a: Bounds, b: Bounds) => Math.min(a.maxX, b.maxX) - Math.max(a.minX, b.minX) > 0.035 && Math.min(a.maxZ, b.maxZ) - Math.max(a.minZ, b.minZ) > 0.035;

  it('leaves a thing where it was put down when nothing is there', () => {
    expect(settleLounge({ x: 2, z: 2, turn: 0 }, half, half, [cover(4, 4)], 1.2)).toEqual({ x: 2, z: 2, turn: 0 });
  });

  it('puts it beside what stands there, near and inside the walls', () => {
    const spot = settleLounge({ x: 0.6, z: 0.6, turn: 0 }, half, half, [cover(0.7, 0.7)], 1.2);
    expect(meet(coverOf(spot, half), cover(0.7, 0.7))).toBe(false);
    expect(Math.hypot(spot.x - 0.6, spot.z - 0.6)).toBeLessThan(1.3);
    expect(coverOf(spot, half).minX).toBeGreaterThanOrEqual(0);
    expect(coverOf(spot, half).maxZ).toBeLessThanOrEqual(LOUNGE_DEPTH);
  });

  it('still puts it down in a lounge with no room for it', () => {
    const full = [{ minX: 0, maxX: 6, minZ: 0, maxZ: LOUNGE_DEPTH }];
    expect(settleLounge({ x: 2, z: 2, turn: 0 }, half, half, full, 1.2)).toEqual({ x: 2, z: 2, turn: 0 });
  });
});

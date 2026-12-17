import { describe, expect, it } from 'vitest';
import { layoutFor, type Layout } from '../room/layout';
import {
  BALL_MAX, BALL_MIN, ballSize, canStand, cellAt, cellDepth, DEEP, NONE, PLOW_EVERY, plowAt, plowDock, plowRoute,
  runStart, SNOW_DEEP, snowDepths, snowGrid, TRAMPLED, WALK, type SnowGrid,
} from '../room/snowfall';
import { floorPlan, type Bounds, type FloorPlan, type Point } from '../room/wander';

/** The room inside its walls, as OfficeScene's floorBounds makes it. */
function floorOf(layout: Layout): Bounds {
  const { minX, maxX, minZ, maxZ } = layout.bounds;
  return { minX: minX - 1.6, maxX: maxX + 1.6, minZ: minZ - 1.7, maxZ: maxZ + 1.1 };
}

function planOf(people: number): FloorPlan {
  const layout = layoutFor(people);
  return floorPlan(layout, floorOf(layout));
}

/** The middle of a cell of deep snow with deep snow all round it: somewhere a ball can be rolled. */
function deepSpot(grid: SnowGrid): Point {
  for (let row = 1; row < grid.rows - 1; row += 1) {
    for (let col = 1; col < grid.cols - 1; col += 1) {
      let all = true;
      for (let dr = -1; dr <= 1 && all; dr += 1) for (let dc = -1; dc <= 1 && all; dc += 1) all = grid.kinds[(row + dr) * grid.cols + col + dc] === DEEP;
      if (all) return { x: grid.bounds.minX + (col + 0.5) * grid.cell, z: grid.bounds.minZ + (row + 0.5) * grid.cell };
    }
  }
  throw new Error('no deep snow');
}

/** Points every this far along each walkway, between where they meet. */
function walkways(plan: FloorPlan): Point[] {
  const points: Point[] = [];
  const top = plan.rungs[0];
  const bottom = plan.rungs[plan.rungs.length - 1];
  for (let z = top; z <= bottom; z += 0.1) points.push({ x: plan.left, z }, { x: plan.right, z });
  for (const z of plan.rungs) for (let x = plan.left; x <= plan.right; x += 0.1) points.push({ x, z });
  return points;
}

describe('the snow plough', () => {
  for (const people of [1, 6, 20]) {
    it(`sets out from its pad and comes back to it, for ${people} people`, () => {
      const plan = planOf(people);
      const route = plowRoute(plan);
      const dock = plowDock(plan);
      expect(route.points[0]).toEqual(dock);
      expect(route.points[route.points.length - 1]).toEqual(dock);
      expect(route.duration).toBeLessThan(PLOW_EVERY);
      expect(route.length).toBeGreaterThan(0);
    });

    it(`clears every walkway, for ${people} people`, () => {
      const plan = planOf(people);
      const grid = snowGrid(plan, plowRoute(plan));
      const kinds = walkways(plan).map(point => grid.kinds[cellAt(grid, point)]);
      expect(kinds.every(kind => kind === WALK || kind === NONE)).toBe(true);
      expect(kinds.filter(kind => kind === WALK).length).toBeGreaterThan(kinds.length * 0.9);
    });
  }

  it('is on its pad between runs, facing the room, and out on the walkways during one', () => {
    const plan = planOf(6);
    const route = plowRoute(plan);
    const start = 1_800_000 * PLOW_EVERY;
    expect(runStart(start + 10)).toBe(start);
    const parked = plowAt(route, start + route.duration + 1);
    expect(parked).toMatchObject({ x: route.dock.x, z: route.dock.z, heading: 0, running: false });
    const out = plowAt(route, start + (route.duration - 3) / 2);
    expect(out.running).toBe(true);
    const grid = snowGrid(plan, route);
    expect(grid.kinds[cellAt(grid, out)]).toBe(WALK);
    // The same moment is the same place, whenever it is asked.
    expect(plowAt(route, start + 30)).toEqual(plowAt(route, start + 30 + PLOW_EVERY));
  });
});

describe('the snow on the floor', () => {
  const plan = planOf(6);
  const route = plowRoute(plan);
  const grid = snowGrid(plan, route);
  const desk = plan.desks[0];

  it('lies nowhere under a desk, trodden around the chairs and deep along the walls', () => {
    expect(grid.kinds[cellAt(grid, { x: (desk.minX + desk.maxX) / 2, z: (desk.minZ + desk.maxZ) / 2 })]).toBe(NONE);
    expect(grid.kinds[cellAt(grid, { x: desk.minX + 0.3, z: desk.maxZ + 0.35 })]).toBe(TRAMPLED);
    const corner = cellAt(grid, { x: plan.floor.minX + 0.6, z: plan.floor.maxZ - 0.1 });
    expect(grid.kinds[corner]).toBe(DEEP);
    expect(cellDepth(grid, corner, 0)).toBeGreaterThan(SNOW_DEEP * 0.75);
  });

  it('keeps off what stands among the desks', () => {
    const point = { x: plan.floor.minX + 0.6, z: plan.floor.maxZ - 0.3 };
    const blocked = snowGrid(plan, route, [{ minX: point.x - 0.2, maxX: point.x + 0.2, minZ: point.z - 0.2, maxZ: point.z + 0.2 }]);
    expect(blocked.kinds[cellAt(blocked, point)]).toBe(NONE);
  });

  it('builds up on a walkway from when the plough last went over it, never deeper than elsewhere', () => {
    const index = grid.pass.findIndex(pass => pass > 20);
    expect(grid.kinds[index]).toBe(WALK);
    const passed = 50 * PLOW_EVERY + grid.pass[index];
    expect(cellDepth(grid, index, passed + 0.01)).toBeLessThan(0.0001);
    const later = cellDepth(grid, index, passed + PLOW_EVERY / 2);
    expect(later).toBeGreaterThan(0.005);
    expect(cellDepth(grid, index, passed + PLOW_EVERY * 0.9)).toBeGreaterThan(later);
    // Just before the plough comes back, as much as a whole run lets fall.
    expect(cellDepth(grid, index, passed + PLOW_EVERY - 0.01)).toBeCloseTo(cellDepth(grid, index, passed - 0.01), 6);
    expect(cellDepth(grid, index, passed - 0.01)).toBeLessThanOrEqual(SNOW_DEEP);
  });

  it('is gone where a ball was rolled', () => {
    const point = { x: plan.floor.minX + 0.6, z: plan.floor.maxZ - 0.3 };
    const depths = snowDepths(grid, 0, [{ ...point, r: 0.2 }]);
    expect(depths[cellAt(grid, point)]).toBe(0);
    expect(depths[cellAt(grid, { x: point.x, z: point.z - 1 })]).toBeGreaterThan(0);
  });
});

describe('snowballs', () => {
  const plan = planOf(6);
  const grid = snowGrid(plan, plowRoute(plan));
  const depths = snowDepths(grid, 0, []);
  const deep = deepSpot(grid);

  it('are rolled only on deep snow, off the walkways and the desks', () => {
    expect(canStand(grid, depths, deep, BALL_MIN)).toBe(true);
    expect(canStand(grid, depths, { x: plan.left, z: plan.rungs[1] }, BALL_MIN)).toBe(false);
    const desk = plan.desks[0];
    expect(canStand(grid, depths, { x: (desk.minX + desk.maxX) / 2, z: desk.maxZ + 0.3 }, BALL_MIN)).toBe(false);
  });

  it('keep off each other, and none is rolled where the snow is gone', () => {
    expect(canStand(grid, depths, deep, BALL_MIN, [{ ...deep, r: 0.2 }])).toBe(false);
    const rolled = snowDepths(grid, 0, [{ ...deep, r: 0.2 }]);
    expect(canStand(grid, rolled, deep, BALL_MIN)).toBe(false);
    // A snowman may still be stood there.
    expect(canStand(grid, rolled, deep, BALL_MIN, [], false)).toBe(true);
  });

  it('grow while rolled, up to a limit', () => {
    expect(ballSize(0)).toBe(BALL_MIN);
    expect(ballSize(1)).toBeGreaterThan(BALL_MIN);
    expect(ballSize(60)).toBe(BALL_MAX);
  });
});

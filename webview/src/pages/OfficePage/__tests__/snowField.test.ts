import { describe, expect, it } from 'vitest';
import { layoutFor } from '../room/layout';
import { Geometries, Materials } from '../room/materials';
import { SnowField } from '../room/snowField';
import { DEEP, plowRoute, snowGrid, WALK, type SnowGrid } from '../room/snowfall';
import { readPlow } from '../room/snowman';
import { floorPlan, type FloorPlan, type Point } from '../room/wander';

const NOW = 1_800_000_000;

function planOf(people: number): FloorPlan {
  const layout = layoutFor(people);
  const { minX, maxX, minZ, maxZ } = layout.bounds;
  return floorPlan(layout, { minX: minX - 1.6, maxX: maxX + 1.6, minZ: minZ - 1.7, maxZ: maxZ + 1.1 });
}

function fieldOf(plan: FloorPlan): SnowField {
  const field = new SnowField(new Materials(), new Geometries());
  field.lay(plan, []);
  return field;
}

/** The middle of a cell of this kind that the plough comes by at least `after` seconds after it set off. */
function spotOf(grid: SnowGrid, kind: number, after = 0): Point {
  const index = grid.kinds.findIndex((found, at) => found === kind && (kind !== WALK || grid.pass[at] >= after));
  return { x: grid.bounds.minX + ((index % grid.cols) + 0.5) * grid.cell, z: grid.bounds.minZ + (Math.floor(index / grid.cols) + 0.5) * grid.cell };
}

describe('the snow on two computers', () => {
  const plan = planOf(6);
  const route = plowRoute(plan);
  const grid = snowGrid(plan, route);

  it('is gone where a ball was pushed before the page was open, as deep as for who saw it', () => {
    const at = spotOf(grid, DEEP);
    const saw = fieldOf(plan);
    saw.update(NOW, 0);
    const usual = saw.depthAt(at);
    saw.push('ayse', at, 0.2, 0, 0);
    saw.unpush('ayse');
    // The server tells the same place to someone who opens the page two minutes later.
    const place = [Math.round((at.x - plan.floor.minX) * 100), Math.round((at.z - plan.floor.minZ) * 100), 20, NOW];
    const later = fieldOf(plan);
    later.setPlow(readPlow({ trail: [place] }));
    saw.update(NOW + 120, 0);
    later.update(NOW + 120, 0);
    expect(later.depthAt(at)).toBeGreaterThan(0);
    expect(later.depthAt(at)).toBeLessThan(usual);
    expect(later.depthAt(at)).toBeCloseTo(saw.depthAt(at), 6);
  });

  it('knows the run of the plough before the last, which only who was there saw', () => {
    const at = spotOf(grid, WALK, 30);
    const [first, second] = [NOW * 1000, (NOW + 400) * 1000];
    const saw = fieldOf(plan);
    saw.setPlow(readPlow({ start: first, by: 'ayse' }));
    saw.update(NOW + 390, 0);
    saw.setPlow(readPlow({ start: second, by: 'ayse', before: first }));
    const later = fieldOf(plan);
    later.setPlow(readPlow({ start: second, by: 'ayse', before: first }));
    for (const field of [saw, later]) field.update(NOW + 400, 0);
    expect(later.depthAt(at)).toBe(saw.depthAt(at));
    const without = fieldOf(plan);
    without.setPlow(readPlow({ start: second, by: 'ayse' }));
    without.update(NOW + 400, 0);
    expect(later.depthAt(at)).toBeLessThan(without.depthAt(at));
  });

  it('reads what the server tells and leaves out what it cannot read', () => {
    expect(readPlow({})).toEqual({ start: null, by: null, before: null, trail: [] });
    expect(readPlow({ start: 5, by: 'a', before: 2, trail: [[100, 250, 20, 9], [1, 2], 'x', [1, null, 3, 4]] }))
      .toEqual({ start: 5, by: 'a', before: 2, trail: [{ x: 1, z: 2.5, r: 0.2, at: 9000 }] });
    expect(readPlow(null)).toBeNull();
  });
});

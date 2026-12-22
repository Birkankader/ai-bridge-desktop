import { describe, expect, it } from 'vitest';
import type { ActTargets } from '../room/acts';
import { besideTable, playSpot, STAND } from '../room/foosballSpot';
import { layoutFor, SIDE_DEPTH, type Layout } from '../room/layout';
import { loungePoint, windowsOf } from '../room/lounge';
import { floorPlan, homeOf } from '../room/wander';

function floorOf(layout: Layout) {
  const { minX, maxX, minZ, maxZ } = layout.bounds;
  return { minX: minX - 1.6, maxX: maxX + 1.6, minZ: minZ - 1.7, maxZ: maxZ + 1.1 };
}

describe('the players at the foosball table', () => {
  const layout = layoutFor(9);
  const plan = floorPlan(layout, floorOf(layout));
  const homes = layout.seats.map(seat => homeOf(seat, seat.deskZ + seat.side * (SIDE_DEPTH + 0.34), plan));
  const at = loungePoint(plan.floor, { x: 3, z: 3 });

  it.each([0, 0.7, Math.PI / 2, Math.PI])('stand across from each other, facing the table, turned by %f', turn => {
    const table = { ...at, turn };
    const targets: ActTargets = {
      windows: windowsOf(plan.floor, true),
      plants: new Map(),
      blocks: new Map([[5, { minX: at.x - 0.8, maxX: at.x + 0.8, minZ: at.z - 0.8, maxZ: at.z + 0.8 }]]),
    };
    for (const home of homes) {
      const spots = ([0, 1] as const).map(side => playSpot(plan, home, side, 5, table, targets));
      const ends = spots.map(spot => spot.path[spot.path.length - 1]);
      expect(Math.hypot(ends[0].x - ends[1].x, ends[0].z - ends[1].z)).toBeCloseTo(STAND * 2);
      spots.forEach((spot, side) => {
        const end = ends[side];
        expect(Math.hypot(end.x - at.x, end.z - at.z)).toBeCloseTo(STAND);
        // One step the way they face brings them to the table's middle.
        expect(end.x + Math.sin(spot.face) * STAND).toBeCloseTo(at.x);
        expect(end.z + Math.cos(spot.face) * STAND).toBeCloseTo(at.z);
        expect(spot.path.length).toBeGreaterThan(1);
        expect(spot.path.every(point => Number.isFinite(point.x) && Number.isFinite(point.z))).toBe(true);
      });
    }
  });

  it('turns with the table', () => {
    const point = besideTable({ x: 1, z: 2, turn: Math.PI / 2 }, 0, 1);
    expect(point.x).toBeCloseTo(2);
    expect(point.z).toBeCloseTo(2);
  });
});

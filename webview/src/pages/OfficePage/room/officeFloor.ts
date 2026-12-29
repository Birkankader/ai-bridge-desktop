import { clampRoomPlace, LOUNGE_DEPTH, MAX_OFFICE_X, MAX_OFFICE_Z, type RoomPlace } from './lounge';
import { normalizeTurn, turnedFootprint, type Footprint } from './places';
import { BOWL_MAT, matSpot } from './bowls';
import { FIGURE_RADIUS, type Bounds, type FloorPlan } from './wander';

/**
 * A thing for the office may stand among the desks too, not only in the lounge: on the floor between
 * the walls and the walkways (along the back wall under the windows, along the side walls, in front of
 * the last row). Its place there is `"floor": "office"`, `x` from the desks' floor's left wall and `z`
 * from its back wall, as the office server keeps it, so it stays by the same walls when rows of desks
 * are added in front. Nothing may stand on a desk, a chair, a walkway, the furniture by the walls, the
 * way into the lounge or the corner the New Year's tree stands in; a thing whose place has become one
 * of those (the room grew) stands at the nearest free spot instead, worked out the same way on every
 * computer. Pure numbers, so it is tested without a renderer.
 */

/** Things keep this far off the walls and off each other. */
const GAP = 0.05;
/** How far a walking figure needs on each side of a walkway's middle, and a little more. */
const AISLE = FIGURE_RADIUS + 0.12;
/** Beyond a desk's ends and its two sides: the chairs, the person standing up beside them, their way out. */
const DESK_ENDS = 0.95;
const DESK_SIDES = 1.0;
/** The corner in front on the right, kept for the New Year's tree. */
export const TREE_CORNER = 1.3;
/** The search for a free spot goes in steps of this much. */
const STEP = 0.1;

/** The desks' floor as a thing sees it: its size, and what it keeps off, in its own coordinates. */
export interface OfficeFloor {
  width: number;
  depth: number;
  blocks: Bounds[];
}

/** A place among the desks, as the server keeps it. */
export interface OfficePlace extends RoomPlace {
  floor: 'office';
}

/** Whether a place is one among the desks. */
export function isOfficePlace(place: RoomPlace | null | undefined): place is OfficePlace {
  return (place as OfficePlace | null | undefined)?.floor === 'office';
}

/** The desks' floor of a plan, `floor` being the room inside its walls. */
export function officeFloorOf(plan: FloorPlan): OfficeFloor {
  const { floor } = plan;
  const width = floor.maxX - floor.minX;
  const depth = floor.maxZ - floor.minZ;
  const local = (b: Bounds): Bounds => ({ minX: b.minX - floor.minX, maxX: b.maxX - floor.minX, minZ: b.minZ - floor.minZ, maxZ: b.maxZ - floor.minZ });
  const first = plan.rungs[0];
  const last = plan.rungs[plan.rungs.length - 1];
  const blocks: Bounds[] = [];
  for (const desk of plan.desks) {
    blocks.push(local({ minX: desk.minX - DESK_ENDS, maxX: desk.maxX + DESK_ENDS, minZ: desk.minZ - DESK_SIDES, maxZ: desk.maxZ + DESK_SIDES }));
  }
  // The walkways: one along each side, one across behind every row of chairs.
  for (const x of [plan.left, plan.right]) blocks.push(local({ minX: x - AISLE, maxX: x + AISLE, minZ: first - AISLE, maxZ: last + AISLE }));
  for (const z of plan.rungs) blocks.push(local({ minX: plan.left - AISLE, maxX: plan.right + AISLE, minZ: z - AISLE, maxZ: z + AISLE }));
  blocks.push(local({ minX: plan.shelf.minX, maxX: plan.shelf.maxX + 0.1, minZ: plan.shelf.minZ - 0.1, maxZ: plan.shelf.maxZ + 0.1 }));
  // The kitchen, and the robot that waits at its end.
  blocks.push(local({ minX: plan.kitchen.minX - 0.1, maxX: plan.dock.x + 0.4, minZ: plan.kitchen.minZ, maxZ: plan.kitchen.maxZ + 0.1 }));
  // The cats' bowls past it, where they stand unless something stood there before them.
  const mat = matSpot(plan);
  blocks.push(local({ minX: mat.x - BOWL_MAT.wide / 2 - 0.05, maxX: mat.x + BOWL_MAT.wide / 2 + 0.05, minZ: floor.minZ, maxZ: mat.z + BOWL_MAT.deep / 2 + 0.3 }));
  for (const round of plan.rounds) {
    const r = round.r + 0.1;
    blocks.push(local({ minX: round.x - r, maxX: round.x + r, minZ: round.z - r, maxZ: round.z + r }));
  }
  // The way into the lounge crosses the strip right of the right walkway, anywhere along the lounge.
  blocks.push(local({ minX: plan.right, maxX: floor.maxX, minZ: floor.minZ, maxZ: floor.minZ + LOUNGE_DEPTH + 0.3 }));
  blocks.push({ minX: width - TREE_CORNER, maxX: width, minZ: depth - TREE_CORNER, maxZ: depth });
  return { width, depth, blocks };
}

/** Where a thing at `place` covers the floor, turned. */
export function coverOf(place: RoomPlace, footprint: Footprint): Bounds {
  const reach = turnedFootprint(footprint, place.turn);
  return { minX: place.x + reach.minX, maxX: place.x + reach.maxX, minZ: place.z + reach.minZ, maxZ: place.z + reach.maxZ };
}

function overlaps(a: Bounds, b: Bounds, gap = 0): boolean {
  return a.minX < b.maxX + gap && a.maxX > b.minX - gap && a.minZ < b.maxZ + gap && a.maxZ > b.minZ - gap;
}

/** Whether a thing with `footprint` may stand at `place` among the desks, off `others` (what stands there already). */
export function fitsOffice(floor: OfficeFloor, place: RoomPlace, footprint: Footprint, others: readonly Bounds[] = []): boolean {
  const cover = coverOf(place, footprint);
  if (cover.minX < GAP || cover.maxX > floor.width - GAP || cover.minZ < GAP || cover.maxZ > floor.depth - GAP) return false;
  if (place.x < 0 || place.x > MAX_OFFICE_X || place.z < 0 || place.z > MAX_OFFICE_Z) return false;
  return !floor.blocks.some(block => overlaps(cover, block)) && !others.some(other => overlaps(cover, other, GAP));
}

function rounded(value: number, step: number): number {
  return Math.round(value / step) / Math.round(1 / step) || 0;
}

/**
 * The free spot among the desks nearest `place` for a thing with `footprint`, keeping its turn, or
 * null when the floor has none within `most` metres. Looked for in rings around the wanted place, the nearest of the first
 * ring that has one; ties go to the one further back, then further left, so every computer picks the same.
 */
export function settleOffice(floor: OfficeFloor, place: RoomPlace, footprint: Footprint, others: readonly Bounds[] = [], most = Infinity): OfficePlace | null {
  const turn = rounded(normalizeTurn(place.turn), 0.001);
  const at = (x: number, z: number): OfficePlace => ({ x: rounded(x, 0.01), z: rounded(z, 0.01), turn, floor: 'office' });
  const wanted = at(place.x, place.z);
  if (fitsOffice(floor, wanted, footprint, others)) return wanted;
  // Far enough to reach every corner of the floor from anywhere on it.
  const rings = Math.ceil(Math.min(most, Math.hypot(floor.width, floor.depth)) / STEP);
  for (let ring = 1; ring <= rings; ring += 1) {
    let best: OfficePlace | null = null;
    let bestDistance = Infinity;
    for (let i = -ring; i <= ring; i += 1) {
      for (const [dx, dz] of [[i, -ring], [i, ring], [-ring, i], [ring, i]]) {
        const spot = at(wanted.x + dx * STEP, wanted.z + dz * STEP);
        const distance = Math.hypot(spot.x - wanted.x, spot.z - wanted.z);
        if (distance > bestDistance + 1e-9) continue;
        if (best && Math.abs(distance - bestDistance) <= 1e-9 && (spot.z > best.z || (spot.z === best.z && spot.x >= best.x))) continue;
        if (!fitsOffice(floor, spot, footprint, others)) continue;
        best = spot;
        bestDistance = distance;
      }
    }
    if (best) return best;
  }
  return null;
}

/** How much two things in the lounge may stand into each other: a cushion gives way. */
const LOUNGE_SLACK = 0.03;

/** Whether the `base` of a thing at `place` in the lounge stands in none of `others`. */
export function fitsLounge(place: RoomPlace, base: Footprint, others: readonly Bounds[]): boolean {
  const cover = coverOf(place, base);
  return !others.some(other => overlaps(cover, other, -LOUNGE_SLACK));
}

/**
 * Where a thing someone puts down in the lounge stands: at `place`, or the nearest spot within `most`
 * metres where its `base` stands in none of `others`; at `place` after all in a lounge too full for that.
 */
export function settleLounge(place: RoomPlace, footprint: Footprint, base: Footprint, others: readonly Bounds[], most: number): RoomPlace {
  const wanted = clampRoomPlace(place, footprint);
  const isFree = (spot: RoomPlace) => fitsLounge(spot, base, others);
  if (isFree(wanted)) return wanted;
  for (let reach = STEP; reach <= most; reach += STEP) {
    const steps = Math.max(8, Math.round((Math.PI * 2 * reach) / STEP));
    for (let i = 0; i < steps; i += 1) {
      const angle = (i / steps) * Math.PI * 2;
      const spot = clampRoomPlace({ ...wanted, x: wanted.x + Math.sin(angle) * reach, z: wanted.z + Math.cos(angle) * reach }, footprint);
      if (isFree(spot)) return spot;
    }
  }
  return wanted;
}

/**
 * Whether a thing at `place` among the desks reaches past the front of a floor `depth` deep, less what
 * it keeps off the wall: the room needs the floor in front of the last row for it. A place in the
 * lounge never does.
 */
export function reachesPast(depth: number, place: RoomPlace, footprint: Footprint): boolean {
  return isOfficePlace(place) && coverOf(place, footprint).maxZ > depth - GAP;
}

/**
 * While a thing is placed, the lounge and the desks' floor are one floor in the lounge's coordinates:
 * the desks' floor is the part left of the lounge, `x` from `-width` to 0. A point there is the place
 * among the desks it falls on, or the lounge's.
 */
export function placeAt(floor: OfficeFloor, point: { x: number; z: number }, turn: number): RoomPlace {
  if (point.x < 0 || point.z > LOUNGE_DEPTH) return { x: point.x + floor.width, z: point.z, turn, floor: 'office' };
  return { x: point.x, z: point.z, turn };
}

/** Where a place stands in the lounge's coordinates: a place among the desks is left of it. */
export function pointOf(floor: OfficeFloor, place: RoomPlace): { x: number; z: number } {
  return isOfficePlace(place) ? { x: place.x - floor.width, z: place.z } : { x: place.x, z: place.z };
}

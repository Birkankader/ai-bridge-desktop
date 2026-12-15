import type { Look } from './look';
import { lookOf } from './look';
import { seeded } from './props';
import { SANTA_HAT, SANTA_SUIT } from './wear';
import { FIGURE_RADIUS, WALK_SPEED, walkSeed, type FloorPlan, type Home, type Point } from './wander';

/**
 * The office's visitor: someone who is not one of the office, who comes on the days and hours the
 * office server's admin sets and walks the aisles all the while, stopping behind someone's chair to
 * look at their screen, at the water cooler, the bookshelf or a window. Like a walk of a person
 * (wander.ts) where the figure is follows only from the room and the moment on the server's clock, the
 * visit's start included, so every computer shows the visitor at the same place at the same moment.
 * Pure numbers, so it is tested without a renderer.
 */

/** Seconds of one stop: the walk to a spot, then the time there. */
export const VISIT_SLOT = 40;
/** The least time at a spot; a long way is walked faster to leave it. */
const LINGER = 10;
/** One full stride covers this much floor. */
const STRIDE = 0.7;
/** How fast the visitor turns to face what they look at, radians a second. */
const TURN_SPEED = 4;
const TAU = Math.PI * 2;

/** A place the visitor stops at: where, which way they face, and the walkway it is on. */
export interface VisitSpot extends Point {
  face: number;
  /** The rung it is on, or null for a spot on a side walkway. */
  rung: number | null;
}

/** Where the visitor is at a moment. */
export interface VisitorPose extends Point {
  heading: number;
  /** 0 standing still, 1 striding. */
  walk: number;
  /** The stride's phase, radians. */
  step: number;
}

/**
 * The spots of the room worth a stop: behind every chair (`homes`, in the order of the seats), on the
 * walkway behind it, looking at the person's screen; the cooler and the bookshelf; under each back
 * window (`windows`, their middles along x), looking out.
 */
export function visitSpots(plan: FloorPlan, homes: readonly Home[], windows: readonly number[]): VisitSpot[] {
  const spots: VisitSpot[] = [];
  for (const home of homes) {
    const z = plan.rungs[home.rung];
    if (z === undefined) continue;
    spots.push({ x: home.chair.x, z, rung: home.rung, face: Math.atan2(0, home.chair.z - z) });
  }
  for (const sight of plan.sights) spots.push({ x: sight.x, z: sight.z, rung: null, face: sight.face ?? 0 });
  for (const x of windows) {
    if (x > plan.left + FIGURE_RADIUS && x < plan.right - FIGURE_RADIUS) spots.push({ x, z: plan.rungs[0], rung: 0, face: Math.PI });
  }
  return spots;
}

/** The way from one spot to another along the walkways: along the rung, the nearer side walkway, the other rung. */
export function visitWay(plan: FloorPlan, from: VisitSpot, to: VisitSpot): Point[] {
  const path: Point[] = [{ x: from.x, z: from.z }];
  if (from.rung !== null && from.rung === to.rung) {
    path.push({ x: to.x, z: to.z });
  } else {
    const fromRail = from.rung === null ? from.x : null;
    const toRail = to.rung === null ? to.x : null;
    let rail: number;
    if (fromRail !== null) rail = fromRail;
    else if (toRail !== null) rail = toRail;
    else {
      const viaLeft = Math.abs(from.x - plan.left) + Math.abs(to.x - plan.left);
      const viaRight = Math.abs(from.x - plan.right) + Math.abs(to.x - plan.right);
      rail = viaLeft <= viaRight ? plan.left : plan.right;
    }
    if (fromRail !== null && toRail !== null && fromRail !== toRail) {
      // From one side walkway to the other, across the nearer end rung.
      const ends = [plan.rungs[0], plan.rungs[plan.rungs.length - 1]];
      const across = ends.reduce((best, z) => (Math.abs(z - from.z) + Math.abs(z - to.z) < Math.abs(best - from.z) + Math.abs(best - to.z) ? z : best));
      path.push({ x: fromRail, z: across }, { x: toRail, z: across });
    } else {
      path.push({ x: rail, z: from.z }, { x: rail, z: to.z });
    }
    path.push({ x: to.x, z: to.z });
  }
  return path.filter((point, i) => i === 0 || Math.hypot(point.x - path[i - 1].x, point.z - path[i - 1].z) > 1e-6);
}

/**
 * The spot of stop `slot` of a visit that began at `since` (seconds). The even stops are picked from
 * the spots at even places of the list and the odd ones from the rest, so two stops in a row are never
 * the same spot, and a stop is found without the ones before it.
 */
export function visitSpot(spots: readonly VisitSpot[], since: number, slot: number): VisitSpot | null {
  if (spots.length === 0) return null;
  if (spots.length === 1) return spots[0];
  const half = slot % 2;
  const count = Math.floor((spots.length - half + 1) / 2);
  const pick = Math.floor(seeded(walkSeed(0x5157, since, slot))() * count) % count;
  return spots[pick * 2 + half];
}

function angleTo(from: number, to: number): number {
  return ((((to - from + Math.PI) % TAU) + TAU) % TAU) - Math.PI;
}

/**
 * Where the visitor is at `t` (seconds on the server's clock) of a visit that began at `since`: in
 * each slot they walk from the last spot to the next and stay there, facing what they look at. Null
 * when the room has nowhere to stop.
 */
export function visitorPose(plan: FloorPlan, spots: readonly VisitSpot[], since: number, t: number): VisitorPose | null {
  const slot = Math.max(0, Math.floor((t - since) / VISIT_SLOT));
  const to = visitSpot(spots, since, slot);
  if (!to) return null;
  const from = slot > 0 ? visitSpot(spots, since, slot - 1) ?? to : to;
  const into = Math.max(0, t - since - slot * VISIT_SLOT);
  const way = visitWay(plan, from, to);
  let length = 0;
  for (let i = 0; i + 1 < way.length; i += 1) length += Math.hypot(way[i + 1].x - way[i].x, way[i + 1].z - way[i].z);
  const speed = Math.max(WALK_SPEED, length / (VISIT_SLOT - LINGER));
  const walking = length / speed;
  if (into < walking && length > 1e-6) {
    let left = into * speed;
    for (let i = 0; i + 1 < way.length; i += 1) {
      const a = way[i];
      const b = way[i + 1];
      const piece = Math.hypot(b.x - a.x, b.z - a.z);
      if (left <= piece || i + 2 === way.length) {
        const share = piece > 0 ? Math.min(1, left / piece) : 1;
        // Easing in and out of the stride over the first and last steps.
        const walk = Math.min(1, into / 0.4, (walking - into) / 0.4);
        return { x: a.x + (b.x - a.x) * share, z: a.z + (b.z - a.z) * share, heading: Math.atan2(b.x - a.x, b.z - a.z), walk, step: ((into * speed) * TAU / STRIDE) % TAU };
      }
      left -= piece;
    }
  }
  // At the spot: turned from the last heading of the way to face what is looked at.
  const last = way.length > 1 ? Math.atan2(way[way.length - 1].x - way[way.length - 2].x, way[way.length - 1].z - way[way.length - 2].z) : to.face;
  const turn = angleTo(last, to.face);
  const turned = Math.min(1, Math.max(0, (into - walking) * TURN_SPEED / Math.max(1e-6, Math.abs(turn))));
  return { x: to.x, z: to.z, heading: last + turn * turned, walk: 0, step: ((length) * TAU / STRIDE) % TAU };
}

/**
 * How the visitor looks: a man in a light-blue dress shirt and dark trousers, grey hair, glasses and a
 * moustache; at New Year in a Santa Claus suit and hat with a full white beard.
 */
export function visitorLook(newYear: boolean): Look {
  const look = lookOf('office-visitor', {
    body: 'man', skin: '#e2b08c', hairStyle: 'short', hairColor: newYear ? '#e9e4da' : '#8b8b8b',
    shirt: '#a9c7ea', pants: '#2f3a56', glasses: 'square', beard: newYear ? 'full' : 'mustache', headphones: 'off',
  });
  return { ...look, wear: newYear ? { top: SANTA_SUIT, hat: SANTA_HAT } : { top: 'top.dressshirt' } };
}

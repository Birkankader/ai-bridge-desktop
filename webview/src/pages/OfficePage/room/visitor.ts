import type { Look } from './look';
import { lookOf } from './look';
import { seeded } from './props';
import { SANTA_HAT, SANTA_SUIT } from './wear';
import { FIGURE_RADIUS, WALK_SPEED, walkSeed, type FloorPlan, type Home, type Point } from './wander';

/**
 * The office's visitor: someone who is not one of the office, who comes on the days and hours the
 * office server's admin sets and walks the aisles all the while, stopping behind someone's chair to
 * look at their screen and say a word of encouragement, at the water cooler, the bookshelf or a
 * window. Two stops of three are behind the chair of someone at their desk. Like a walk of a person
 * (wander.ts) where the figure is follows only from the room and the moment on the server's clock, the
 * visit's start included, so every computer shows the visitor at the same place at the same moment.
 * Pure numbers, so it is tested without a renderer.
 */

/** The id the visitor's speech bubbles and chat lines go by: no person's id has a colon. */
export const VISITOR_ID = 'visitor:';
/** How many words of encouragement the visitor has (`office:visitor.words.<n>`). */
export const VISITOR_WORDS = 12;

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
  /** The person whose chair it is behind, for a spot behind a chair. */
  person?: string;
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
 * The spots of the room worth a stop: behind every chair (`homes`, in the order of the seats, each the
 * chair of `people` at the same place when given), on the walkway behind it, looking at the person's
 * screen; the cooler and the bookshelf; under each back window (`windows`, their middles along x),
 * looking out.
 */
export function visitSpots(plan: FloorPlan, homes: readonly Home[], windows: readonly number[], people?: readonly string[]): VisitSpot[] {
  const spots: VisitSpot[] = [];
  homes.forEach((home, i) => {
    const z = plan.rungs[home.rung];
    if (z === undefined) return;
    const person = people?.[i];
    spots.push({ x: home.chair.x, z, rung: home.rung, face: Math.atan2(0, home.chair.z - z), ...(person ? { person } : {}) });
  });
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
  return halfPick(spots, since, slot, slot % 2);
}

/** One of the spots at the even (`half` 0) or odd (1) places of `spots`, by the stop; any one of one. */
function halfPick(spots: readonly VisitSpot[], since: number, slot: number, half: number): VisitSpot | null {
  if (spots.length === 0) return null;
  if (spots.length === 1) return spots[0];
  const count = Math.floor((spots.length - half + 1) / 2);
  const pick = Math.floor(seeded(walkSeed(0x5157, since, slot))() * count) % count;
  return spots[pick * 2 + half];
}

/**
 * The spot of stop `slot` while the people of `present` are at their desks: two stops of three behind
 * one of their chairs (the third at the cooler, the bookshelf or a window), and every other stop when
 * only one of them is there. Two chairs in a row are at places of the list of another evenness, so the
 * visitor never stops twice in a row at one spot while there is another. Without anyone at their desk
 * it is {@link visitSpot} over the spots that are no chair.
 */
export function visitStop(spots: readonly VisitSpot[], present: ReadonlySet<string>, since: number, slot: number): VisitSpot | null {
  const chairs = spots.filter(spot => spot.person !== undefined && present.has(spot.person));
  const others = spots.filter(spot => spot.person === undefined);
  if (chairs.length === 0) return visitSpot(others.length > 0 ? others : spots, since, slot);
  if (others.length === 0) return visitSpot(chairs, since, slot);
  const atChair = chairs.length === 1 ? slot % 2 === 0 : slot % 3 !== 2;
  return atChair ? halfPick(chairs, since, slot, slot % 2) : halfPick(others, since, slot, 0);
}

/**
 * Whether the visitor says something at stop `slot` while `present` people are at their desks, speaking
 * once in `talkMinutes`: never at 0, at every desk at 1. Otherwise the visit is cut into stretches that
 * long and they speak at the first stop of each that is behind a chair (see {@link visitStop}). The
 * stretches take turns between the even and the odd stops, which are behind different people's chairs, so
 * everyone has their turn. It follows from the stop alone, so every computer hears the same.
 */
export function visitTalks(slot: number, talkMinutes: number, present: number): boolean {
  if (talkMinutes <= 0 || present <= 0) return false;
  if (talkMinutes <= 1) return true;
  const stretch = (talkMinutes * 60) / VISIT_SLOT;
  // The stretch a stop belongs to starts at most three stops before it, so it is this one or the last.
  for (const index of [Math.floor(slot / stretch), Math.floor(slot / stretch) - 1]) {
    if (index < 0) continue;
    let first = Math.ceil(index * stretch);
    while (present === 1 ? first % 2 !== 0 : first % 3 === 2 || first % 2 !== index % 2) first += 1;
    if (first === slot) return true;
  }
  return false;
}

/** Which of `count` words of encouragement the visitor says at stop `slot` of the visit that began at `since`. */
export function visitWord(since: number, slot: number, count: number): number {
  if (count <= 0) return 0;
  return Math.floor(seeded(walkSeed(0x7a1c, since, slot))() * count) % count;
}

function angleTo(from: number, to: number): number {
  return ((((to - from + Math.PI) % TAU) + TAU) % TAU) - Math.PI;
}

/** The stop of a visit `t` seconds of the server's clock falls in. */
export function visitSlot(since: number, t: number): number {
  return Math.max(0, Math.floor((t - since) / VISIT_SLOT));
}

/** The way of one stop and how long it is walked, in seconds. */
function stopWalk(plan: FloorPlan, from: VisitSpot, to: VisitSpot): { way: Point[]; length: number; speed: number; walking: number } {
  const way = visitWay(plan, from, to);
  let length = 0;
  for (let i = 0; i + 1 < way.length; i += 1) length += Math.hypot(way[i + 1].x - way[i].x, way[i + 1].z - way[i].z);
  const speed = Math.max(WALK_SPEED, length / (VISIT_SLOT - LINGER));
  return { way, length, speed, walking: length / speed };
}

/** The spot of each stop: a list (see {@link visitSpot}) or a function of the stop. */
export type VisitSpots = readonly VisitSpot[] | ((slot: number) => VisitSpot | null);

function spotOf(spots: VisitSpots, since: number, slot: number): VisitSpot | null {
  return typeof spots === 'function' ? spots(slot) : visitSpot(spots, since, slot);
}

/**
 * When the visitor is at the spot of stop `slot` (seconds on the server's clock), done walking; null when
 * the room has nowhere to stop.
 */
export function visitArrival(plan: FloorPlan, spots: VisitSpots, since: number, slot: number): number | null {
  const to = spotOf(spots, since, slot);
  if (!to) return null;
  const from = slot > 0 ? spotOf(spots, since, slot - 1) ?? to : to;
  return since + slot * VISIT_SLOT + stopWalk(plan, from, to).walking;
}

/**
 * Where the visitor is at `t` (seconds on the server's clock) of a visit that began at `since`: in
 * each slot they walk from the last spot to the next and stay there, facing what they look at. Null
 * when the room has nowhere to stop.
 */
export function visitorPose(plan: FloorPlan, spots: VisitSpots, since: number, t: number): VisitorPose | null {
  const slot = visitSlot(since, t);
  const to = spotOf(spots, since, slot);
  if (!to) return null;
  const from = slot > 0 ? spotOf(spots, since, slot - 1) ?? to : to;
  const into = Math.max(0, t - since - slot * VISIT_SLOT);
  const { way, length, speed, walking } = stopWalk(plan, from, to);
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

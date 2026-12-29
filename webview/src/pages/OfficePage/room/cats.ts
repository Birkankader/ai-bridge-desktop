import { bowlSpot, BOWLS, type BowlId } from './bowls';
import { visitWay, type VisitSpot } from './visitor';
import { isClear, walkSeed, type Bounds, type FloorPlan, type Point } from './wander';
import { seeded } from './props';

/**
 * The office's two cats: an orange tabby that hardly keeps still, and a black one that would rather
 * sleep. As with the visitor (visitor.ts), where a cat is follows from the room, the bowls and the
 * server's clock alone, so every computer shows both at the same place at the same moment. The time is
 * cut into slots, longer for the calm one; in each a cat walks to its next spot and stays there. When a
 * bowl is filled both come at once, and while one is empty they sit by it and ask. Pure numbers, tested
 * without a renderer.
 */

export const CATS = ['ginger', 'black'] as const;
export type CatId = typeof CATS[number];

/** What a cat does where it is. */
export type CatDoing = 'walk' | 'sit' | 'groom' | 'play' | 'lie' | 'sleep' | 'eat' | 'beg';

interface Nature {
  /** Seconds from leaving one spot to leaving the next. */
  slot: number;
  /** Metres a second, and the seconds of a slot that are at least spent at the spot. */
  speed: number;
  linger: number;
  /** Seconds after a bowl is full until it sets off to it, and how long it eats. */
  hears: number;
  eats: number;
  /** One slot in this many is at a bowl; while one is empty, one in `asks`. */
  meals: number;
  asks: number;
  /** Which side of a bowl it stands on. */
  side: -1 | 1;
}

export const NATURES: Readonly<Record<CatId, Nature>> = {
  ginger: { slot: 24, speed: 1.5, linger: 8, hears: 3, eats: 12, meals: 11, asks: 4, side: -1 },
  black: { slot: 160, speed: 0.55, linger: 60, hears: 6, eats: 20, meals: 6, asks: 3, side: 1 },
};

/** How far from the middle of a bowl a cat stands to eat from it, and how far to its side of it. */
const AT_BOWL = 0.4;
const BESIDE = 0.15;
/** The room a cat keeps to what stands about. */
const CAT_RADIUS = 0.2;
const TURN_SPEED = 5;
const TAU = Math.PI * 2;

/** A spot a cat goes to: the point of the walkways nearest it (`x`, `z`, `rung`), and where it settles off it. */
export interface CatSpot extends VisitSpot {
  at: Point;
  bowl?: BowlId;
}

/** Where a cat goes in one slot, and whether the bowl there had anything in it. */
export interface CatStop {
  spot: CatSpot;
  empty: boolean;
}

export interface CatPose {
  x: number;
  z: number;
  heading: number;
  doing: CatDoing;
  /** Metres a second it goes now, and how far it came on this way, for its paws. */
  pace: number;
  gone: number;
  /** Since when it does this, in seconds on the server's clock. */
  since: number;
  /** The bowl it asks at. */
  bowl?: BowlId;
}

/** Someone filled a bowl: from `at` (seconds) on it is full. */
export interface Filling {
  bowl: BowlId;
  at: number;
}

function facing(from: Point, to: Point): number {
  return Math.atan2(to.x - from.x, to.z - from.z);
}

/** Where a cat eats from a bowl. */
export function catBowlSpot(plan: FloorPlan, mat: Point, bowl: BowlId, side: -1 | 1): CatSpot {
  const middle = bowlSpot(mat, bowl);
  const at = { x: middle.x + side * BESIDE, z: middle.z + AT_BOWL };
  return { x: at.x, z: plan.rungs[0], rung: 0, face: facing(at, middle), at, bowl };
}

/**
 * The spots a cat likes: beside people's chairs, under the windows, by the shelf and the cooler and
 * along the front wall. A cat settles off the walkways where it can, clear of what stands about
 * (`covers`: the things bought for the office among the desks, in the room's coordinates).
 */
export function catSpots(plan: FloorPlan, chairs: readonly (Point & { rung: number })[], windows: readonly number[], covers: readonly Bounds[] = []): CatSpot[] {
  const spots: CatSpot[] = [];
  const { floor, rungs, left, right } = plan;
  const inside = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));
  const add = (from: { x: number; z: number; rung: number | null }, at: Point, face: number) => {
    const clear = isClear(plan, at, CAT_RADIUS) && covers.every(cover =>
      at.x < cover.minX - CAT_RADIUS || at.x > cover.maxX + CAT_RADIUS || at.z < cover.minZ - CAT_RADIUS || at.z > cover.maxZ + CAT_RADIUS);
    if (clear) spots.push({ ...from, face, at });
  };
  for (const chair of chairs) {
    const z = rungs[chair.rung];
    if (z === undefined) continue;
    const x = inside(chair.x + 0.55, left, right);
    const at = { x, z: z + Math.sign(chair.z - z) * 0.35 };
    add({ x, z, rung: chair.rung }, at, facing(at, chair));
  }
  for (const x of windows) {
    if (x > left && x < right) add({ x, z: rungs[0], rung: 0 }, { x, z: floor.minZ + 0.5 }, Math.PI);
  }
  for (const sight of plan.sights) add({ x: sight.x, z: sight.z, rung: null }, { x: sight.x - 0.12, z: sight.z }, sight.face ?? 0);
  // Along the front, looking into the room; the corners are the plant's and, at New Year, the tree's.
  const last = rungs.length - 1;
  for (let x = floor.minX + 1.5; x < floor.maxX - 1.8; x += 1.7) {
    add({ x: inside(x, left, right), z: rungs[last], rung: last }, { x, z: rungs[last] + 0.45 }, Math.PI);
  }
  return spots;
}

/** The slot of a cat that `t` (seconds on the server's clock) falls in. */
export function catSlot(cat: CatId, t: number): number {
  return Math.floor(t / NATURES[cat].slot);
}

/**
 * Where a cat goes in `slot`: now and then to a bowl, far more often while one is empty; else to one of
 * its spots, never the one of the slot before. `isEmpty` says whether a bowl had nothing in it as the
 * slot began. Null when the room has nowhere for it.
 */
export function catStop(cat: CatId, plan: FloorPlan, spots: readonly CatSpot[], mat: Point | null, isEmpty: (bowl: BowlId) => boolean, slot: number): CatStop | null {
  const nature = NATURES[cat];
  const random = seeded(walkSeed(cat === 'ginger' ? 0x5a21 : 0x3c17, 0, slot));
  if (mat) {
    const empty = BOWLS.filter(isEmpty);
    const every = empty.length > 0 ? nature.asks : nature.meals;
    if (slot % every === nature.asks - 1) {
      const from = empty.length > 0 ? empty : BOWLS;
      const bowl = from[Math.floor(random() * from.length) % from.length];
      return { spot: catBowlSpot(plan, mat, bowl, nature.side), empty: empty.length > 0 };
    }
  }
  if (spots.length === 0) return null;
  // The even slots take from the even places of the list, the odd ones from the rest.
  const half = spots.length > 1 ? Math.abs(slot) % 2 : 0;
  const count = spots.length > 1 ? Math.floor((spots.length - half + 1) / 2) : 1;
  return { spot: spots[(Math.floor(random() * count) % count) * 2 + half], empty: false };
}

function wayOf(plan: FloorPlan, from: CatSpot, to: CatSpot): { way: Point[]; length: number } {
  const same = from === to || (from.at.x === to.at.x && from.at.z === to.at.z);
  // Two bowls beside each other: straight across.
  const near = from.bowl !== undefined && to.bowl !== undefined;
  const way = same ? [to.at] : near ? [from.at, to.at] : [from.at, ...visitWay(plan, from, to), to.at];
  let length = 0;
  for (let i = 0; i + 1 < way.length; i += 1) length += Math.hypot(way[i + 1].x - way[i].x, way[i + 1].z - way[i].z);
  return { way, length };
}

/** One way a cat goes: from one spot to another from `start` on, there at `arrival`. */
interface Leg {
  from: CatSpot;
  to: CatStop;
  start: number;
  arrival: number;
  way: Point[];
  length: number;
}

function legOf(plan: FloorPlan, from: CatSpot, to: CatStop, start: number, speed: number): Leg {
  const { way, length } = wayOf(plan, from, to.spot);
  return { from, to, start, arrival: start + length / speed, way, length };
}

/** What a cat does at a spot it has been at for `into` seconds. */
function doingAt(cat: CatId, stop: CatStop, into: number): CatDoing {
  if (stop.spot.bowl !== undefined) {
    if (stop.empty) return 'beg';
    return into < NATURES[cat].eats ? 'eat' : into < NATURES[cat].eats + 8 ? 'groom' : 'sit';
  }
  if (cat === 'black') return into < 6 ? 'sit' : into < 18 ? 'groom' : into < 30 ? 'lie' : 'sleep';
  // Never the same thing for long: it sits, chases its tail and washes itself.
  const phase = into % 11;
  return phase < 3 ? 'sit' : phase < 6.5 ? 'play' : phase < 8 ? 'sit' : 'groom';
}

function turnBetween(from: number, to: number): number {
  return ((((to - from + Math.PI) % TAU) + TAU) % TAU) - Math.PI;
}

function poseOn(cat: CatId, leg: Leg, t: number): CatPose {
  const { way, length, start, arrival, to } = leg;
  if (t < arrival && length > 1e-6) {
    const pace = length / (arrival - start);
    const gone = Math.max(0, t - start) * pace;
    let left = gone;
    for (let i = 0; i + 1 < way.length; i += 1) {
      const a = way[i];
      const b = way[i + 1];
      const piece = Math.hypot(b.x - a.x, b.z - a.z);
      if (piece > 0 && (left <= piece || i + 2 === way.length)) {
        const share = Math.min(1, left / piece);
        return { x: a.x + (b.x - a.x) * share, z: a.z + (b.z - a.z) * share, heading: facing(a, b), doing: 'walk', pace, gone, since: start };
      }
      left -= piece;
    }
  }
  const into = Math.max(0, t - arrival);
  const came = way.length > 1 ? facing(way[way.length - 2], way[way.length - 1]) : to.spot.face;
  const turn = turnBetween(came, to.spot.face);
  const turned = Math.min(1, (into * TURN_SPEED) / Math.max(1e-6, Math.abs(turn)));
  return {
    x: to.spot.at.x, z: to.spot.at.z, heading: came + turn * turned, doing: doingAt(cat, to, into), pace: 0, gone: length, since: arrival,
    ...(to.spot.bowl !== undefined ? { bowl: to.spot.bowl } : {}),
  };
}

/**
 * Where a cat is at `t` (seconds on the server's clock) and what it does there. `stops` gives where it
 * goes in a slot ({@link catStop}); `fillings` are the last times the bowls were filled: the cat gets up
 * for one a little after, from the spot it is at or as soon as it reaches one, eats, and goes on to
 * where its slots have it by then. Null when it has nowhere to be.
 */
export function catPose(cat: CatId, plan: FloorPlan, mat: Point | null, stops: (slot: number) => CatStop | null, fillings: readonly Filling[], t: number): CatPose | null {
  const nature = NATURES[cat];
  const slotLeg = (slot: number): Leg | null => {
    const to = stops(slot);
    if (!to) return null;
    const from = stops(slot - 1) ?? to;
    const start = slot * nature.slot;
    const { length } = wayOf(plan, from.spot, to.spot);
    return legOf(plan, from.spot, to, start, Math.max(nature.speed, length / (nature.slot - nature.linger)));
  };
  const last = (at: number) => slotLeg(catSlot(cat, at));
  if (mat) {
    // What a filling changes is over within a few slots; one shortly before it changes where it began.
    const reach = nature.slot * 4 + 90;
    const recent: Filling[] = [];
    let next = t;
    for (const filling of fillings.filter(one => one.at + nature.hears <= t).sort((a, b) => b.at - a.at)) {
      if (next - filling.at >= reach) break;
      recent.unshift(filling);
      next = filling.at;
    }
    if (recent.length > 0) {
      /** The ways it goes other than its slots have it, and until when they hold. */
      let legs: Leg[] = [];
      let until = -Infinity;
      for (const filling of recent) {
        const called = filling.at + nature.hears;
        const under = called < until ? legs.filter(leg => leg.start <= called).pop() ?? null : last(called);
        if (!under) return null;
        const before = called < until ? legs.filter(leg => leg.start <= called) : [];
        // Not from the middle of a way: once it is there, and once it has eaten when it came for a bowl.
        const eating = before.includes(under) && under.to.spot.bowl !== undefined ? nature.eats : 0.5;
        const start = Math.max(called, under.arrival + eating);
        const there = legOf(plan, under.to.spot, { spot: catBowlSpot(plan, mat, filling.bowl, nature.side), empty: false }, start, nature.speed * 1.25);
        const up = there.arrival + nature.eats + (cat === 'black' ? 8 : 2);
        // Back to where its slots have it once it gets there.
        let slot = catSlot(cat, up);
        let back: Leg | null = null;
        for (let tries = 0; tries < 12; tries += 1, slot += 1) {
          const to = stops(slot);
          if (!to) return null;
          back = legOf(plan, there.to.spot, to, up, nature.speed);
          if (back.arrival <= (slot + 1) * nature.slot) break;
        }
        if (!back) return null;
        legs = [...(before.length > 0 ? before : [under]), there, back];
        until = (slot + 1) * nature.slot;
      }
      if (t < until) {
        const leg = legs.filter(one => one.start <= t).pop();
        if (leg) return poseOn(cat, leg, t);
      }
    }
  }
  const leg = last(t);
  return leg && poseOn(cat, leg, t);
}

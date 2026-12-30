import { BOWL_GAP, BOWL_MAT, bowlSpot, BOWLS, type BowlId } from './bowls';
import { visitWay, type VisitSpot } from './visitor';
import { isClear, walkSeed, type Bounds, type FloorPlan, type Point } from './wander';
import { seeded } from './props';

/**
 * The office's two cats: an orange tabby that hardly keeps still, and a black one that would rather
 * sleep. As with the visitor (visitor.ts), where a cat is follows from the room, the bowls and the
 * server's clock alone, so every computer shows both at the same place at the same moment. The time is
 * cut into slots, longer for the calm one; in each a cat walks to its next spot and stays there. When a
 * bowl is filled both come at once, and while one is empty they sit by it and ask.
 *
 * They never sit on each other or walk through each other: each has its own place at each bowl, and the
 * ginger one gives way. The black one's ways are known in advance, so the ginger one settles where the
 * other neither is nor comes by, and walks around it or waits until it is past ({@link CatPair}). Pure
 * numbers, tested without a renderer.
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
  /** It keeps out of the other one's way. */
  yields: boolean;
}

export const NATURES: Readonly<Record<CatId, Nature>> = {
  ginger: { slot: 24, speed: 1.5, linger: 8, hears: 3, eats: 12, meals: 11, asks: 4, side: -1, yields: true },
  black: { slot: 160, speed: 0.55, linger: 60, hears: 6, eats: 20, meals: 6, asks: 3, side: 1, yields: false },
};

/**
 * How far from the middle of a bowl a cat stands to eat from it, and how far to its side of it: a quarter
 * of the way between the bowls, so the four places at them are as far from each other as can be.
 */
const AT_BOWL = 0.37;
const BESIDE = BOWL_GAP / 4;
/** How far to its own side of the bowl it puts its nose, so two heads fit over one bowl. */
const NOSE = 0.07;
/** The room a cat keeps to what stands about. */
const CAT_RADIUS = 0.2;
/** Half as wide as it is: what it needs to walk by something. */
const CAT_SIDE = 0.12;
/** How far apart the middles of the cats stay: at rest, and side by side at the bowls or walking by. */
export const REST_ROOM = 0.7;
export const PASS_ROOM = 0.42;
/** How far off the middle of the walkways the one that gives way walks around the other. */
const LANE = 0.45;
/** The longest it waits for the other to pass, in whole seconds, and how finely its way is checked. */
const MAX_WAIT = 8;
const CHECK_EVERY = 0.1;
/** Seconds a filling changes the cats' ways at the most. */
const REMEMBERED = 1800;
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
  return { x: at.x, z: plan.rungs[0], rung: 0, face: facing(at, { x: middle.x + side * NOSE, z: middle.z }), at, bowl };
}

/** Whether a cat at `at` touches nothing that stands about, `radius` around it. */
function catFits(plan: FloorPlan, covers: readonly Bounds[], at: Point, radius = CAT_RADIUS): boolean {
  return isClear(plan, at, radius) && covers.every(cover =>
    at.x < cover.minX - radius || at.x > cover.maxX + radius || at.z < cover.minZ - radius || at.z > cover.maxZ + radius);
}

/**
 * The spots a cat likes: beside people's chairs, under the windows, by the shelf and the cooler and
 * along the front wall. A cat settles off the walkways where it can, clear of what stands about
 * (`covers`: the things bought for the office among the desks, in the room's coordinates) and of the
 * bowls' `mat`.
 */
export function catSpots(plan: FloorPlan, chairs: readonly (Point & { rung: number })[], windows: readonly number[], covers: readonly Bounds[] = [], mat: Point | null = null): CatSpot[] {
  const spots: CatSpot[] = [];
  const { floor, rungs, left, right } = plan;
  const inside = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));
  const add = (from: { x: number; z: number; rung: number | null }, at: Point, face: number) => {
    const byBowls = mat !== null && at.z < mat.z + AT_BOWL + REST_ROOM && Math.abs(at.x - mat.x) < BOWL_MAT.wide / 2 + REST_ROOM;
    if (!byBowls && catFits(plan, covers, at)) spots.push({ ...from, face, at });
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
 * slot began, and `room` how near the other cat comes to a place during the slot: it takes the next place
 * with enough of it, or the one with the most. Null when the room has nowhere for it.
 */
export function catStop(cat: CatId, plan: FloorPlan, spots: readonly CatSpot[], mat: Point | null, isEmpty: (bowl: BowlId) => boolean, slot: number, room: (at: Point) => number = () => Infinity): CatStop | null {
  const nature = NATURES[cat];
  const random = seeded(walkSeed(cat === 'ginger' ? 0x5a21 : 0x3c17, 0, slot));
  if (mat) {
    const empty = BOWLS.filter(isEmpty);
    const every = empty.length > 0 ? nature.asks : nature.meals;
    if (slot % every === nature.asks - 1) {
      const from = empty.length > 0 ? empty : BOWLS;
      const bowl = from[Math.floor(random() * from.length) % from.length];
      const spot = catBowlSpot(plan, mat, bowl, nature.side);
      if (room(spot.at) >= PASS_ROOM) return { spot, empty: empty.length > 0 };
    }
  }
  if (spots.length === 0) return null;
  // The even slots take from the even places of the list, the odd ones from the rest.
  const half = spots.length > 1 ? Math.abs(slot) % 2 : 0;
  const count = spots.length > 1 ? Math.floor((spots.length - half + 1) / 2) : 1;
  const first = Math.floor(random() * count) % count;
  let best: CatSpot | null = null;
  let most = -Infinity;
  for (let i = 0; i < count && most < REST_ROOM; i += 1) {
    const spot = spots[((first + i) % count) * 2 + half];
    const free = room(spot.at);
    if (best && free <= most) continue;
    best = spot;
    most = free;
  }
  return best && { spot: best, empty: false };
}

function lengthOf(way: readonly Point[]): number {
  let length = 0;
  for (let i = 0; i + 1 < way.length; i += 1) length += Math.hypot(way[i + 1].x - way[i].x, way[i + 1].z - way[i].z);
  return length;
}

function wayOf(plan: FloorPlan, from: CatSpot, to: CatSpot): { way: Point[]; length: number } {
  const same = from === to || (from.at.x === to.at.x && from.at.z === to.at.z);
  // From one bowl to the other as well: back to the walkway first, never across the other cat's place.
  const way = same ? [to.at] : [from.at, ...visitWay(plan, from, to), to.at];
  return { way, length: lengthOf(way) };
}

/** One way a cat goes: from one spot to another from `start` on, off at `leaves` and there at `arrival`. */
interface Leg {
  from: CatSpot;
  to: CatStop;
  start: number;
  leaves: number;
  arrival: number;
  way: Point[];
  length: number;
}

function legOf(plan: FloorPlan, from: CatSpot, to: CatStop, start: number, speed: number): Leg {
  const { way, length } = wayOf(plan, from, to.spot);
  return { from, to, start, leaves: start, arrival: start + length / speed, way, length };
}

/** Lays out a way from `start` on, as things are known at `known`, to be there by `by` if it can. */
type Planner = (from: CatSpot, to: CatStop, start: number, speed: number, known: number, by: number) => Leg;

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
  const { way, length, start, leaves, arrival, from, to } = leg;
  // Waiting for the other one to pass.
  if (t < leaves) return { x: from.at.x, z: from.at.z, heading: from.face, doing: 'sit', pace: 0, gone: 0, since: start };
  if (t < arrival && length > 1e-6) {
    const pace = length / (arrival - leaves);
    const gone = Math.max(0, t - leaves) * pace;
    let left = gone;
    for (let i = 0; i + 1 < way.length; i += 1) {
      const a = way[i];
      const b = way[i + 1];
      const piece = Math.hypot(b.x - a.x, b.z - a.z);
      if (piece > 0 && (left <= piece || i + 2 === way.length)) {
        const share = Math.min(1, left / piece);
        return { x: a.x + (b.x - a.x) * share, z: a.z + (b.z - a.z) * share, heading: facing(a, b), doing: 'walk', pace, gone, since: leaves };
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
 * where its slots have it by then. `planned` lays its ways out, straight on unless it gives way
 * ({@link CatPair}). Null when it has nowhere to be.
 */
export function catPose(cat: CatId, plan: FloorPlan, mat: Point | null, stops: (slot: number) => CatStop | null, fillings: readonly Filling[], t: number, planned: Planner = (from, to, start, speed) => legOf(plan, from, to, start, speed)): CatPose | null {
  const nature = NATURES[cat];
  const slotLeg = (slot: number): Leg | null => {
    const to = stops(slot);
    if (!to) return null;
    const from = stops(slot - 1) ?? to;
    const start = slot * nature.slot;
    const { length } = wayOf(plan, from.spot, to.spot);
    return planned(from.spot, to, start, Math.max(nature.speed, length / (nature.slot - nature.linger)), start, start + nature.slot);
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
      for (const [i, filling] of recent.entries()) {
        const called = filling.at + nature.hears;
        const under = called < until ? legs.filter(leg => leg.start <= called).pop() ?? null : last(called);
        if (!under) return null;
        const before = called < until ? legs.filter(leg => leg.start <= called) : [];
        // Not from the middle of a way: once it is there, and once it has eaten when it came for a bowl.
        const eating = before.includes(under) && under.to.spot.bowl !== undefined ? nature.eats : 0.5;
        const start = Math.max(called, under.arrival + eating);
        const there = planned(under.to.spot, { spot: catBowlSpot(plan, mat, filling.bowl, nature.side), empty: false }, start, nature.speed * 1.25, filling.at, Infinity);
        // The one that gives way stays until its next slot: where this one had it, the other may come by now.
        const next = (catSlot(cat, called) + 1) * nature.slot;
        const up = Math.max(there.arrival + nature.eats + (cat === 'black' ? 8 : 2), nature.yields ? next : 0);
        legs = [...(before.length > 0 ? before : [under]), there];
        // Where it goes then is worked out once it gets up.
        until = Infinity;
        if (up > (i + 1 < recent.length ? recent[i + 1].at + nature.hears : t)) continue;
        // Back to where its slots have it once it gets there.
        let slot = catSlot(cat, up);
        let back: Leg | null = null;
        for (let tries = 0; tries < 12; tries += 1, slot += 1) {
          const to = stops(slot);
          if (!to) return null;
          back = planned(there.to.spot, to, up, nature.speed, filling.at, (slot + 1) * nature.slot);
          if (back.arrival <= (slot + 1) * nature.slot) break;
        }
        if (!back) return null;
        legs.push(back);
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

/** What the cats' room is made of. */
export interface CatGround {
  plan: FloorPlan;
  /** The bowls' mat. */
  mat: Point;
  /** Where a cat settles ({@link catSpots}), and the things bought for the office among the desks. */
  spots: readonly CatSpot[];
  covers: readonly Bounds[];
}

/**
 * Both cats of a room. The black one goes its ways as if it were alone; the ginger one, which gives way,
 * sees them ahead: it settles where the other keeps away from for the whole slot, and of the ways there
 * it takes the first that stays clear of the other, in the middle of the walkways or beside it, at once or
 * a few seconds later. What was worked out is kept, so a cat under way never changes its mind.
 */
export class CatPair {
  private readonly stops: Record<CatId, Map<number, CatStop | null>> = { ginger: new Map(), black: new Map() };
  private readonly ways = new Map<string, Leg>();
  /** The fillings heard of. A bowl tells only its last; the ways after the one before still hold. */
  private heard: Filling[] = [];

  /** `isEmpty` says whether a bowl had nothing in it at a time, in seconds. */
  constructor(private readonly ground: CatGround, private readonly isEmpty: (bowl: BowlId, t: number) => boolean) {}

  /** Where a cat is at `t`, with the last fillings of the bowls, or without bowls (`fillings` null). */
  pose(cat: CatId, fillings: readonly Filling[] | null, t: number): CatPose | null {
    const { plan } = this.ground;
    const mat = fillings ? this.ground.mat : null;
    for (const filling of fillings ?? []) {
      if (this.heard.some(one => one.bowl === filling.bowl && one.at === filling.at)) continue;
      this.heard = [...this.heard.filter(one => one.at > filling.at - REMEMBERED), filling];
    }
    const filled = fillings ? this.heard : [];
    const stops = (slot: number) => this.stop(cat, mat, filled, slot, t);
    if (!NATURES[cat].yields) return catPose(cat, plan, mat, stops, filled, t);
    return catPose(cat, plan, mat, stops, filled, t, (from, to, start, speed, known, by) => {
      const key = [start, known, from.at.x, from.at.z, to.spot.at.x, to.spot.at.z].join(' ');
      let leg = this.ways.get(key);
      if (!leg) {
        leg = this.wayAround(from, to, start, speed, by, at => this.other(mat, filled, known, at));
        this.ways.set(key, leg);
        for (const [old, { arrival }] of this.ways) if (arrival < t - 600) this.ways.delete(old);
      }
      return leg;
    });
  }

  /** Where the one that goes its own ways is at `at`, going by the fillings known at `known`. */
  private other(mat: Point | null, fillings: readonly Filling[], known: number, at: number): Point | null {
    return catPose('black', this.ground.plan, mat, slot => this.stop('black', mat, fillings, slot, known), fillings.filter(filling => filling.at <= known), at);
  }

  private stop(cat: CatId, mat: Point | null, fillings: readonly Filling[], slot: number, now: number): CatStop | null {
    const kept = this.stops[cat].get(slot);
    if (kept !== undefined) return kept;
    const { plan, spots } = this.ground;
    const nature = NATURES[cat];
    const start = slot * nature.slot;
    let seen: Point[] | null = null;
    const room = (at: Point): number => {
      if (!seen) {
        seen = [];
        for (let t = start; t <= start + nature.slot + MAX_WAIT; t += 0.5) {
          const other = this.other(mat, fillings, start, t);
          if (other) seen.push(other);
        }
      }
      return seen.reduce((least, other) => Math.min(least, Math.hypot(other.x - at.x, other.z - at.z)), Infinity);
    };
    const stop = catStop(cat, plan, spots, mat, bowl => this.isEmpty(bowl, start), slot, nature.yields ? room : undefined);
    // A bowl may still be filled before a slot of the black one begins; the ginger one asks as it sets off.
    if (start > now && !nature.yields) return stop;
    this.stops[cat].set(slot, stop);
    for (const old of this.stops[cat].keys()) if (old < slot - 12) this.stops[cat].delete(old);
    return stop;
  }

  /** The first way that keeps clear of the other cat, or the one that comes least near it. */
  private wayAround(from: CatSpot, to: CatStop, start: number, speed: number, by: number, other: (t: number) => Point | null): Leg {
    const { plan, covers } = this.ground;
    const straight = legOf(plan, from, to, start, speed);
    if (straight.length < 1e-6) return straight;
    const met: (Point | null)[] = [];
    const nearest = (leg: Leg): number => {
      let least = Infinity;
      for (let i = 0; start + i * CHECK_EVERY <= leg.arrival; i += 1) {
        const t = start + i * CHECK_EVERY;
        if (met.length <= i) met.push(other(t));
        const there = met[i];
        if (!there) continue;
        const here = poseOn('ginger', leg, t);
        least = Math.min(least, Math.hypot(there.x - here.x, there.z - here.z));
      }
      return least;
    };
    const ways = [straight.way];
    if (straight.way.length > 2) {
      for (const [x, z] of [[0, LANE], [0, -LANE], [LANE, 0], [-LANE, 0], [LANE, LANE], [LANE, -LANE], [-LANE, LANE], [-LANE, -LANE]]) {
        const way = straight.way.map((point, i) => (i === 0 || i === straight.way.length - 1 ? point : { x: point.x + x, z: point.z + z }));
        if (this.isFree(way, covers)) ways.push(way);
      }
    }
    let best = straight;
    let most = nearest(straight);
    for (let wait = 0; wait <= MAX_WAIT; wait += 1) {
      for (const way of ways) {
        if (most >= PASS_ROOM) return best;
        const length = lengthOf(way);
        const leaves = start + wait;
        const leg = { ...straight, way, length, leaves, arrival: leaves + length / speed };
        if (leg.arrival >= by) continue;
        const room = nearest(leg);
        if (room > most) [best, most] = [leg, room];
      }
    }
    return best;
  }

  /** Whether a cat gets along a way, its ends aside, where it settles anyway. */
  private isFree(way: readonly Point[], covers: readonly Bounds[]): boolean {
    for (let i = 1; i + 2 < way.length; i += 1) {
      const [a, b] = [way[i], way[i + 1]];
      const steps = Math.max(1, Math.ceil(Math.hypot(b.x - a.x, b.z - a.z) / 0.15));
      for (let k = 0; k <= steps; k += 1) {
        if (!catFits(this.ground.plan, covers, { x: a.x + (b.x - a.x) * k / steps, z: a.z + (b.z - a.z) * k / steps }, CAT_SIDE)) return false;
      }
    }
    return true;
  }
}

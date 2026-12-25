import type { Character } from './character';
import { SIDE_DEPTH, type Layout, type Seat } from './layout';
import { seeded } from './props';

/**
 * A person who is around gets up now and then, walks along the room's aisles to a spot, stays a
 * few seconds and walks back to their chair. Every computer shows the same walk at the same moment:
 * when and where someone walks follows only from their id, the moment they became idle (the office
 * server's `since`) and the room, and where the figure is follows from the moment on the server's
 * clock. Nothing is stepped frame by frame and nothing is drawn by chance. Pure numbers, so it is
 * tested without a renderer: the plan of the floor, the way to a spot and back, a person's walks,
 * and the figure's pose at a moment.
 *
 * The aisles are a ladder: a walkway along each side of the room, past the ends of the desks
 * (the rails), and a walkway across the room behind every row of chairs (the rungs). A walk goes
 * from the chair a step aside, straight back to the rung behind it, along that rung, and if the
 * spot is on another rung, along the nearer rail to it. It comes back the same way, so it never
 * crosses a desk, a chair or the furniture by the walls.
 */

export interface Point {
  x: number;
  z: number;
}

export interface Bounds {
  minX: number;
  maxX: number;
  minZ: number;
  maxZ: number;
}

/** Something round on the floor to keep off. */
export interface Round extends Point {
  r: number;
}

/** A place to walk to, and which way to face there (null: wherever the walk ended). */
export interface Spot extends Point {
  /** The rung it is on, or null for a spot on a rail. */
  rung: number | null;
  face: number | null;
}

export interface FloorPlan {
  /** Inside the walls. */
  floor: Bounds;
  /** Every desk top, both sides. */
  desks: Bounds[];
  /** The bookshelf against the left wall. */
  shelf: Bounds;
  /** The kitchen against the back wall, in its left corner. */
  kitchen: Bounds;
  /** Where the gift robot waits: at the end of the kitchen's counter. */
  dock: Point;
  /** The plants in the corners and the cooler. */
  rounds: Round[];
  /** x of the walkway along the left and the right side of the room. */
  left: number;
  right: number;
  /** z of each walkway across the room, back to front. */
  rungs: number[];
  /** Spots worth a walk: the cooler, the bookshelf and the kitchen. */
  sights: Spot[];
}

/** One person's chair and the way out of it. */
export interface Home {
  chair: Point;
  /** Beside the chair: where the person stands up and sits down. */
  side: Point;
  /** Which way the seated person faces, as a turn about y (0 faces +z). */
  heading: number;
  /** The cosine and sine of {@link heading}, to place the figure in the chair's own space. */
  cos: number;
  sin: number;
  /** The rung behind the chair. */
  rung: number;
}

/** Where the figure is and how it moves at one moment. */
export interface Pose {
  x: number;
  z: number;
  /** Which way it faces, as a turn about y (0 faces +z). */
  heading: number;
  /** 0 seated, 1 standing. */
  stand: number;
  /** 0 standing still, 1 striding. */
  walk: number;
  /** The stride's phase in radians, advanced by the floor covered. */
  step: number;
}

/** One stretch of a walk, from `t0` to `t1` seconds on the server's clock. */
export type Segment =
  /** Up from the chair to beside it. */
  | { kind: 'rise'; t0: number; t1: number }
  /** Down from beside the chair, from `from` of the way up (1 standing). */
  | { kind: 'sit'; t0: number; t1: number; from: number }
  /** Turning on the spot at `at`, before going along piece `leg` of `way`. */
  | { kind: 'turn'; t0: number; t1: number; at: Point; from: number; to: number; step: number; back: boolean; way: readonly Point[]; leg: number }
  /** Along piece `leg` of `way`, from `a` to `b`. */
  | { kind: 'move'; t0: number; t1: number; a: Point; b: Point; heading: number; step: number; length: number; back: boolean; way: readonly Point[]; leg: number }
  /** Standing at the spot. */
  | { kind: 'stay'; t0: number; t1: number; at: Point; heading: number; step: number };

/** One walk from the chair and back, its every moment laid out in advance. */
export interface Walk {
  /** Which walk of whose idle time: the moment it began and the slot. */
  key: string;
  start: number;
  end: number;
  /** The way out, from beside the chair to the spot. */
  path: readonly Point[];
  segments: Segment[];
  /** Cut short: the person was called back to their desk. */
  recalled: boolean;
}

/** What one computer shows of one person: the walk under way, if any, and the figure's pose. */
export interface Follower {
  /** The walk shown, or null while the figure sits. */
  shown: Walk | null;
  /** The key of the last walk shown, so one that was cut short is not taken up again. */
  last: string | null;
  /** The slot last looked up and its walk, so a frame builds nothing. */
  slot: { key: string; walk: Walk | null } | null;
  /** Whether the figure has been placed since it was made or the room was last drawn still. */
  joined: boolean;
  pose: Pose;
}

/** From the walls to the side walkways' middle is this much less than to the desks' ends. */
const SIDE_AISLE = 0.6;
/** From the first desk's middle back to the rung behind it, and from the last one's to the front rung. */
const BACK_AISLE = 2.5;
const FRONT_AISLE = 2.1;
/**
 * The office's kitchen (kitchen.ts), its back to the back wall: how far its left end is from the left
 * wall, how wide and deep it is, how much of that the fridge at its left end takes, and how high its
 * counter is: as a desk, so the robot reaches it. In metres; it stays left of the first window.
 */
export const KITCHEN = { off: 0.45, wide: 2.1, deep: 0.56, fridge: 0.6, top: 0.76 } as const;
/** How far beside the chair a person stands up. */
export const STEP_ASIDE = 0.55;
/** Room a walking figure needs around its middle, arms included. */
export const FIGURE_RADIUS = 0.28;
/** Floor a figure covers in a second; called back to work it hurries. */
export const WALK_SPEED = 0.85;
export const HURRY = 1.7;
/** How fast a figure turns on the spot, in radians a second (half a turn in about 0.6 seconds). */
const TURN_SPEED = 5;
/** Seconds to get up from the chair and to sit back down. */
export const RISE_SECONDS = 0.9;
export const SIT_SECONDS = 0.9;
/**
 * Seconds after a person became idle before their first walk may begin. Every computer hears of the
 * new state within one presence (15 seconds), so they all know it before anyone gets up.
 */
export const FIRST_WALK = 20;
/**
 * The time after that is cut into slots this long, one walk at most in each, starting somewhere in
 * the slot's first {@link SPREAD} seconds; {@link MAX_TRIP} keeps the longest walk inside its slot.
 */
export const CYCLE = 75;
export const SPREAD = 25;
/** The share of slots without a walk, so the rhythm is not a clock's. */
const SKIP = 0.15;
/** Seconds at a spot. */
export const LINGER_MIN = 3;
export const LINGER_MAX = 7;
/** A walk goes at least this far, so nobody gets up to stand behind their own chair. */
const MIN_TRIP = 1.5;
/** The longest way out, along the aisles. */
export const MAX_TRIP = 12;
/** One full stride, two steps, covers this much floor. */
const STRIDE = 0.7;
/** While turning on the spot the feet step as if covering this much floor a second. */
const SHUFFLE = 0.35;
/** How fast the stride starts and stops (per second, eased): the one thing each computer eases itself. */
export const STRIDE_RATE = 8;
/** A walk that began this long ago is still taken up as it goes on; a later one waits for the next. */
export const JOIN_GRACE = 1.5;
const TAU = Math.PI * 2;
/** Facing roughly toward the viewer (the camera first looks from +x, +z: `VIEW` in view.ts). */
const TOWARD_VIEWER = Math.atan2(1, 1.25);

// --- the floor ----------------------------------------------------------------------------------

/** Where the kitchen stands on a floor: in the back corner on the left. */
export function kitchenOf(floor: Bounds): Bounds {
  const minX = floor.minX + KITCHEN.off;
  return { minX, maxX: minX + KITCHEN.wide, minZ: floor.minZ, maxZ: floor.minZ + KITCHEN.deep };
}

/** Where the office's music box stands: its back to the left wall, between the bookshelf and the cooler. */
export function jukeboxSpot(floor: Bounds): Point {
  const shelfWidth = Math.min(2.2, (floor.maxZ - floor.minZ) * 0.35);
  return { x: floor.minX + 0.25, z: floor.minZ + 0.35 + shelfWidth + 1.0 };
}

/**
 * The plan of the floor for this layout, `floor` being the room inside its walls. The bookshelf,
 * the cooler, the plants and, in an office with one, the music box stand where OfficeScene's
 * `buildRoom` puts them.
 */
export function floorPlan(layout: Layout, floor: Bounds, jukebox = false): FloorPlan {
  const desks = layout.desks.map(desk => ({
    minX: desk.minX, maxX: desk.maxX, minZ: desk.z - SIDE_DEPTH, maxZ: desk.z + SIDE_DEPTH,
  }));
  const first = layout.desks[0];
  const last = layout.desks[layout.desks.length - 1];
  const rungs = [first.z - BACK_AISLE];
  for (let i = 0; i + 1 < layout.desks.length; i += 1) rungs.push((layout.desks[i].z + layout.desks[i + 1].z) / 2);
  rungs.push(last.z + FRONT_AISLE);
  const left = layout.bounds.minX - SIDE_AISLE;
  const right = layout.bounds.maxX + SIDE_AISLE;

  const depth = floor.maxZ - floor.minZ;
  const shelfWidth = Math.min(2.2, depth * 0.35);
  const shelf = { minX: floor.minX, maxX: floor.minX + 0.4, minZ: floor.minZ + 0.35, maxZ: floor.minZ + 0.35 + shelfWidth };
  const rounds: Round[] = [
    { x: floor.maxX - 0.55, z: floor.minZ + 0.55, r: 0.4 },
    { x: floor.minX + 0.5, z: floor.maxZ - 0.5, r: 0.33 },
  ];
  const sights: Spot[] = [];
  const onRail = (z: number) => z >= rungs[0] && z <= rungs[rungs.length - 1];
  const coolerZ = Math.min(floor.maxZ - 0.6, floor.minZ + 0.35 + shelfWidth + 2.1);
  if (coolerZ > floor.minZ + shelfWidth + 1) {
    rounds.push({ x: floor.minX + 0.4, z: coolerZ, r: 0.27 });
    if (onRail(coolerZ)) sights.push({ x: left, z: coolerZ, rung: null, face: -Math.PI / 2 });
  }
  if (jukebox) rounds.push({ ...jukeboxSpot(floor), r: 0.4 });
  const shelfZ = (shelf.minZ + shelf.maxZ) / 2;
  if (onRail(shelfZ)) sights.push({ x: left, z: shelfZ, rung: null, face: -Math.PI / 2 });
  const kitchen = kitchenOf(floor);
  const dock = { x: kitchen.maxX + 0.36, z: floor.minZ + 0.36 };
  sights.push({ x: left, z: rungs[0], rung: null, face: Math.PI });
  return { floor, desks, shelf, kitchen, dock, rounds, left, right, rungs, sights };
}

/** The chair of `seat`, at `chairZ`, and the way out of it. */
export function homeOf(seat: Seat, chairZ: number, plan: FloorPlan): Home {
  const middle = (plan.left + plan.right) / 2;
  // Step out toward the nearer end of the room.
  const aside = seat.x < middle ? -STEP_ASIDE : STEP_ASIDE;
  const heading = seat.side === 1 ? Math.PI : 0;
  let rung = 0;
  if (seat.side === 1) {
    rung = plan.rungs.findIndex(z => z > chairZ);
    if (rung < 0) rung = plan.rungs.length - 1;
  } else {
    for (let i = 0; i < plan.rungs.length; i += 1) if (plan.rungs[i] < chairZ) rung = i;
  }
  return {
    chair: { x: seat.x, z: chairZ },
    side: { x: seat.x + aside, z: chairZ },
    heading,
    cos: Math.cos(heading),
    sin: Math.sin(heading),
    rung,
  };
}

/** Whether a figure standing at `point` touches nothing: inside the floor, off desks and furniture. */
export function isClear(plan: FloorPlan, point: Point, radius = FIGURE_RADIUS): boolean {
  const { floor } = plan;
  if (point.x < floor.minX + radius || point.x > floor.maxX - radius) return false;
  if (point.z < floor.minZ + radius || point.z > floor.maxZ - radius) return false;
  const inside = (b: Bounds) => point.x > b.minX - radius && point.x < b.maxX + radius
    && point.z > b.minZ - radius && point.z < b.maxZ + radius;
  if (plan.desks.some(inside) || inside(plan.shelf) || inside(plan.kitchen)) return false;
  return plan.rounds.every(round => Math.hypot(point.x - round.x, point.z - round.z) >= round.r + radius);
}

/** Somewhere to walk to from `home`: a sight, or any place on the aisles. */
export function pickSpot(plan: FloorPlan, home: Home, random: () => number): Spot {
  const start = { x: home.side.x, z: plan.rungs[home.rung] };
  const last = plan.rungs.length - 1;
  for (let tries = 0; tries < 8; tries += 1) {
    const roll = random();
    let spot: Spot;
    if (roll < 0.3 && plan.sights.length > 0) {
      spot = plan.sights[Math.floor(random() * plan.sights.length) % plan.sights.length];
    } else if (roll < 0.75) {
      const rung = Math.min(last, Math.floor(random() * plan.rungs.length));
      const x = plan.left + 0.5 + random() * (plan.right - plan.left - 1);
      // On the back walkway, a look out of the windows now and then.
      const face = rung === 0 && random() < 0.5 ? Math.PI : TOWARD_VIEWER + (random() - 0.5) * 2;
      spot = { x, z: plan.rungs[rung], rung, face };
    } else {
      const x = random() < 0.5 ? plan.left : plan.right;
      const z = plan.rungs[0] + random() * (plan.rungs[last] - plan.rungs[0]);
      spot = { x, z, rung: null, face: TOWARD_VIEWER + (random() - 0.5) * 2 };
    }
    if (Math.hypot(spot.x - start.x, spot.z - start.z) >= MIN_TRIP && isClear(plan, spot)
      && wayLength(routeTo(plan, home, spot)) <= MAX_TRIP) return spot;
  }
  // A few steps along the person's own walkway, the way there is more room.
  const toLeft = start.x - plan.left;
  const toRight = plan.right - start.x;
  const go = Math.min(3, Math.max(toLeft, toRight));
  return { x: toLeft > toRight ? start.x - go : start.x + go, z: start.z, rung: home.rung, face: null };
}

/** How far a way goes. */
export function wayLength(way: readonly Point[]): number {
  let length = 0;
  for (let i = 0; i + 1 < way.length; i += 1) length += Math.hypot(way[i + 1].x - way[i].x, way[i + 1].z - way[i].z);
  return length;
}

/** The way from beside the chair to `spot`, along the aisles; the way back is the same reversed. */
export function routeTo(plan: FloorPlan, home: Home, spot: Spot): Point[] {
  const z0 = plan.rungs[home.rung];
  const path: Point[] = [{ x: home.side.x, z: home.side.z }, { x: home.side.x, z: z0 }];
  if (spot.rung === home.rung) {
    path.push({ x: spot.x, z: z0 });
  } else {
    const viaLeft = Math.abs(home.side.x - plan.left) + Math.abs(spot.x - plan.left);
    const viaRight = Math.abs(home.side.x - plan.right) + Math.abs(spot.x - plan.right);
    const rail = spot.rung === null ? spot.x : viaLeft <= viaRight ? plan.left : plan.right;
    path.push({ x: rail, z: z0 });
    if (spot.rung === null) {
      path.push({ x: rail, z: spot.z });
    } else {
      path.push({ x: rail, z: spot.z });
      path.push({ x: spot.x, z: spot.z });
    }
  }
  return withoutRepeats(path);
}

function withoutRepeats(path: Point[]): Point[] {
  return path.filter((point, i) => i === 0 || Math.hypot(point.x - path[i - 1].x, point.z - path[i - 1].z) > 1e-6);
}

// --- a person's walks --------------------------------------------------------------------------

/**
 * One number from a person's seed, the moment they became idle and a slot: mixed, so near inputs
 * part at once. The same on every computer, so every computer draws the same walk from it.
 */
export function walkSeed(seed: number, idleSince: number, slot: number): number {
  const ms = Math.round(idleSince * 1000);
  let h = seed >>> 0;
  for (const part of [ms % 0x1_0000_0000, Math.floor(ms / 0x1_0000_0000), slot]) {
    h = Math.imul(h ^ (part >>> 0), 0x9e3779b1) >>> 0;
    h ^= h >>> 15;
  }
  h = Math.imul(h ^ (h >>> 16), 0x85ebca6b);
  h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
  return (h ^ (h >>> 16)) >>> 0;
}

/**
 * The walk in slot `slot` of the idle time that began at `idleSince` (seconds on the server's
 * clock), or null when that slot has none.
 */
export function walkOf(plan: FloorPlan, home: Home, seed: number, idleSince: number, slot: number): Walk | null {
  const random = seeded(walkSeed(seed, idleSince, slot));
  if (random() < SKIP) return null;
  const start = idleSince + FIRST_WALK + slot * CYCLE + random() * SPREAD;
  const spot = pickSpot(plan, home, random);
  const path = routeTo(plan, home, spot);
  const linger = LINGER_MIN + random() * (LINGER_MAX - LINGER_MIN);
  return buildWalk(home, path, spot.face, start, linger, `${Math.round(idleSince * 1000)}:${slot}`);
}

/** The slot of an idle time that `t` falls in, or -1 before the first one. */
export function slotAt(idleSince: number, t: number): number {
  const slot = Math.floor((t - idleSince - FIRST_WALK) / CYCLE);
  return slot >= 0 ? slot : -1;
}

/** The walk under way at `t` for a person idle since `idleSince`, or null while they sit. */
export function walkAt(plan: FloorPlan, home: Home, seed: number, idleSince: number, t: number): Walk | null {
  const slot = slotAt(idleSince, t);
  if (slot < 0) return null;
  const walk = walkOf(plan, home, seed, idleSince, slot);
  return walk && t >= walk.start && t < walk.end ? walk : null;
}

/** The moments of a walk: up, the way out, a while at the spot, the way back, down. */
export function buildWalk(
  home: Home,
  path: readonly Point[],
  face: number | null,
  start: number,
  linger: number,
  key: string,
): Walk {
  const segments: Segment[] = [{ kind: 'rise', t0: start, t1: start + RISE_SECONDS }];
  const at: Clock = { t: start + RISE_SECONDS, heading: home.heading, step: 0 };
  addWay(segments, path, at, WALK_SPEED, TURN_SPEED, false);
  const spot = path[path.length - 1] ?? home.side;
  if (face !== null) addTurn(segments, spot, at, face, TURN_SPEED, false, path, path.length - 1);
  segments.push({ kind: 'stay', t0: at.t, t1: at.t + linger, at: spot, heading: at.heading, step: at.step });
  at.t += linger;
  addWay(segments, path.slice().reverse(), at, WALK_SPEED, TURN_SPEED, true);
  sitDown(segments, home, at, TURN_SPEED, 1);
  return { key, start, end: at.t, path, segments, recalled: false };
}

/**
 * The walk as it goes on once the person is called back to their desk at `t`: from wherever the
 * figure is, the way it came, hurrying, and down into the chair. Null when the walk is not under way
 * at `t`; the same walk when it is already on its way down.
 */
export function recallWalk(walk: Walk, home: Home, t: number): Walk | null {
  if (t < walk.start || t >= walk.end) return null;
  const index = walk.segments.findIndex(segment => t < segment.t1);
  const segment = walk.segments[index];
  if (!segment || walk.recalled || segment.kind === 'sit') return walk.recalled ? walk : { ...walk, recalled: true };
  const pose = poseAt(walk, home, t);
  const segments: Segment[] = [];
  const at: Clock = { t, heading: pose.heading, step: pose.step };
  if (segment.kind === 'rise') {
    // Not up yet: straight back down from as far up as the figure got.
    const up = Math.min(1, Math.max(0, (t - segment.t0) / (segment.t1 - segment.t0)));
    segments.push({ kind: 'sit', t0: t, t1: t + up * SIT_SECONDS, from: up });
    return { ...walk, end: t + up * SIT_SECONDS, segments, recalled: true };
  }
  addWay(segments, wayBack(walk, segment, pose), at, WALK_SPEED * HURRY, TURN_SPEED * HURRY, true);
  sitDown(segments, home, at, TURN_SPEED * HURRY, 1);
  return { ...walk, end: at.t, segments, recalled: true };
}

/** The way from where the figure is in `segment` back to beside its chair. */
function wayBack(walk: Walk, segment: Segment, pose: Pose): Point[] {
  const here = { x: pose.x, z: pose.z };
  if (segment.kind === 'stay') return walk.path.slice().reverse();
  if (segment.kind !== 'turn' && segment.kind !== 'move') return [here];
  const { way, leg } = segment;
  if (segment.back) {
    // Already on the way back: the rest of it.
    const rest = way.slice(segment.kind === 'move' ? leg + 1 : leg);
    return segment.kind === 'move' ? [here, ...rest] : rest;
  }
  // On the way out: back past the points already passed.
  const passed = way.slice(0, leg + 1).reverse();
  return segment.kind === 'move' ? [here, ...passed] : passed;
}

/**
 * The walk back to the chair of someone who walked about freely (roam.ts), from the first point of
 * `path`, where they face `heading`, to its last, beside the chair, hurrying, and down.
 */
export function walkHome(home: Home, path: readonly Point[], heading: number, start: number, key: string): Walk {
  const segments: Segment[] = [];
  const at: Clock = { t: start, heading, step: 0 };
  addWay(segments, path, at, WALK_SPEED * HURRY, TURN_SPEED * HURRY, true);
  sitDown(segments, home, at, TURN_SPEED * HURRY, 1);
  return { key, start, end: at.t, path: path.slice().reverse(), segments, recalled: true };
}

interface Clock {
  t: number;
  heading: number;
  step: number;
}

/** Turns on the spot at `at` to face `to`, if the figure does not already. */
function addTurn(
  segments: Segment[],
  at: Point,
  clock: Clock,
  to: number,
  speed: number,
  back: boolean,
  way: readonly Point[],
  leg: number,
): void {
  const turn = angleTo(clock.heading, to);
  // Even a hair of a turn is turned, so a walk called back near the end of one does not snap round.
  if (Math.abs(turn) > 1e-9) {
    const t1 = clock.t + Math.abs(turn) / speed;
    segments.push({ kind: 'turn', t0: clock.t, t1, at, from: clock.heading, to: clock.heading + turn, step: clock.step, back, way, leg });
    clock.step = (clock.step + (t1 - clock.t) * SHUFFLE * (TAU / STRIDE)) % TAU;
    clock.t = t1;
  }
  clock.heading = to;
}

/** Along `way`, turning at each corner to face the next piece. */
function addWay(segments: Segment[], way: readonly Point[], clock: Clock, speed: number, turnSpeed: number, back: boolean): void {
  for (let leg = 0; leg + 1 < way.length; leg += 1) {
    const a = way[leg];
    const b = way[leg + 1];
    const length = Math.hypot(b.x - a.x, b.z - a.z);
    if (length < 1e-6) continue;
    const heading = Math.atan2(b.x - a.x, b.z - a.z);
    addTurn(segments, a, clock, heading, turnSpeed, back, way, leg);
    const t1 = clock.t + length / speed;
    segments.push({ kind: 'move', t0: clock.t, t1, a, b, heading, step: clock.step, length, back, way, leg });
    clock.step = (clock.step + length * (TAU / STRIDE)) % TAU;
    clock.t = t1;
  }
}

/** Beside the chair: turns to the desk and sits. */
function sitDown(segments: Segment[], home: Home, clock: Clock, turnSpeed: number, from: number): void {
  addTurn(segments, home.side, clock, home.heading, turnSpeed, true, [home.side], 0);
  segments.push({ kind: 'sit', t0: clock.t, t1: clock.t + from * SIT_SECONDS, from });
  clock.t += from * SIT_SECONDS;
}

// --- the figure at a moment ---------------------------------------------------------------------

function smooth(x: number): number {
  return x * x * (3 - 2 * x);
}

function progress(segment: Segment, t: number): number {
  const length = segment.t1 - segment.t0;
  return length > 0 ? Math.min(1, Math.max(0, (t - segment.t0) / length)) : 1;
}

function seatedPose(home: Home, out: Pose): Pose {
  out.x = home.chair.x;
  out.z = home.chair.z;
  out.heading = home.heading;
  out.stand = 0;
  out.walk = 0;
  out.step = 0;
  return out;
}

/** Up from the chair `up` of the way (smoothed), beside it at 1. */
function risenPose(home: Home, up: number, out: Pose): Pose {
  const s = smooth(Math.min(1, Math.max(0, up)));
  out.x = home.chair.x + (home.side.x - home.chair.x) * s;
  out.z = home.chair.z + (home.side.z - home.chair.z) * s;
  out.heading = home.heading;
  out.stand = s;
  out.walk = 0;
  out.step = 0;
  return out;
}

/** Where the figure of `walk` is at `t`, and how it moves; in its chair outside the walk. */
export function poseAt(walk: Walk | null, home: Home, t: number, out: Pose = { x: 0, z: 0, heading: 0, stand: 0, walk: 0, step: 0 }): Pose {
  if (!walk || t >= walk.end) return seatedPose(home, out);
  const segment = walk.segments.find(s => t < s.t1);
  if (!segment || t < segment.t0) return seatedPose(home, out);
  const p = progress(segment, t);
  switch (segment.kind) {
    case 'rise':
      return risenPose(home, p, out);
    case 'sit':
      return risenPose(home, segment.from * (1 - p), out);
    case 'turn':
      out.x = segment.at.x;
      out.z = segment.at.z;
      out.heading = segment.from + (segment.to - segment.from) * smooth(p);
      out.stand = 1;
      out.walk = 0.5;
      out.step = (segment.step + (t - segment.t0) * SHUFFLE * (TAU / STRIDE)) % TAU;
      return out;
    case 'move':
      out.x = segment.a.x + (segment.b.x - segment.a.x) * p;
      out.z = segment.a.z + (segment.b.z - segment.a.z) * p;
      out.heading = segment.heading;
      out.stand = 1;
      out.walk = 1;
      out.step = (segment.step + p * segment.length * (TAU / STRIDE)) % TAU;
      return out;
    case 'stay':
      out.x = segment.at.x;
      out.z = segment.at.z;
      out.heading = segment.heading;
      out.stand = 1;
      out.walk = 0;
      out.step = segment.step;
      return out;
  }
  return seatedPose(home, out);
}

// --- what one computer shows ---------------------------------------------------------------------

/** A person seated, before anything is shown of them. */
export function createFollower(home: Home): Follower {
  return { shown: null, last: null, slot: null, joined: false, pose: seatedPose(home, { x: 0, z: 0, heading: 0, stand: 0, walk: 0, step: 0 }) };
}

/** The walk of the slot `t` falls in, from the follower's memory when it looked it up before. */
function slotWalk(f: Follower, plan: FloorPlan, home: Home, seed: number, idleSince: number, t: number): Walk | null {
  const slot = slotAt(idleSince, t);
  if (slot < 0) return null;
  const key = `${Math.round(idleSince * 1000)}:${slot}`;
  if (f.slot?.key !== key) f.slot = { key, walk: walkOf(plan, home, seed, idleSince, slot) };
  const walk = f.slot.walk;
  return walk && t >= walk.start && t < walk.end ? walk : null;
}

/**
 * The figure at `t` (seconds on the server's clock). `idleSince` is when the person became idle, or
 * null while they may not walk (working, asleep, or their desk looked at). A walk is taken up only as
 * it begins, or anywhere along it the first time the figure is placed (the room drawn, or shown again
 * after the page was hidden), so a computer that hears of something late never makes a figure jump;
 * a walk under way when the person may no longer walk heads straight back from where it is, and is
 * not taken up again. `dt` eases the stride on and off.
 */
export function follow(
  f: Follower,
  home: Home,
  plan: FloorPlan,
  seed: number,
  t: number,
  idleSince: number | null,
  dt: number,
): Pose {
  const joining = !f.joined;
  f.joined = true;
  if (f.shown && t >= f.shown.end) f.shown = null;
  if (f.shown && idleSince === null && !f.shown.recalled) f.shown = recallWalk(f.shown, home, t);
  if (!f.shown && idleSince !== null) {
    const walk = slotWalk(f, plan, home, seed, idleSince, t);
    if (walk && (joining || (walk.key !== f.last && t - walk.start <= JOIN_GRACE))) {
      f.shown = walk;
      f.last = walk.key;
    }
  }
  const stride = f.pose.walk;
  poseAt(f.shown, home, t, f.pose);
  if (!joining) f.pose.walk = stride + (f.pose.walk - stride) * (1 - Math.exp(-Math.max(0, dt) * STRIDE_RATE));
  return f.pose;
}

/** Back in the chair at once and nothing under way: the room drawn still. The next frame joins again. */
export function settle(f: Follower, home: Home): void {
  f.shown = null;
  f.joined = false;
  seatedPose(home, f.pose);
}

/** Puts the figure where the pose says, in the space of its chair, and tells it how it moves. */
export function placeFigure(pose: Pose, home: Home, character: Pick<Character, 'root' | 'motion'>): void {
  const dx = pose.x - home.chair.x;
  const dz = pose.z - home.chair.z;
  character.root.position.set(dx * home.cos - dz * home.sin, 0, dx * home.sin + dz * home.cos);
  character.root.rotation.y = pose.heading - home.heading;
  character.motion.stand = pose.stand;
  character.motion.walk = pose.walk;
  character.motion.step = pose.step;
}

/** The turn from `from` to `to`, the short way round, in (-pi, pi]. */
export function angleTo(from: number, to: number): number {
  let d = (to - from) % TAU;
  if (d > Math.PI) d -= TAU;
  if (d <= -Math.PI) d += TAU;
  return d;
}

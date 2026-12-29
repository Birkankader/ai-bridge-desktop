import { bowlOf, bowlSpot } from './bowls';
import { LOUNGE_DEPTH, type WallWindow } from './lounge';
import {
  type Bounds,
  buildWalk,
  poseAt,
  routeTo,
  STRIDE_RATE,
  type FloorPlan,
  type Follower,
  type Home,
  type Point,
  type Pose,
  type Spot,
  type Walk,
} from './wander';

/**
 * Doing something in the room: someone asks for it (looking out of a window, a drink at the water
 * cooler, watering a plant, filling a bowl of the cats), the office server keeps it with the moment it took it, and every computer
 * walks that person's figure there along the aisles, has it do it for a while and walks it back to its
 * chair. As with a walk (wander.ts), where the figure is follows only from the room, the person's chair
 * and the moment on the server's clock, so every computer shows it at the same moment. Pure numbers,
 * so it is tested without a renderer.
 */

export const ACT_KINDS = ['watch', 'drink', 'water', 'fill'] as const;
export type ActKind = typeof ACT_KINDS[number];

/** Seconds at the target, doing it. */
export const ACT_SECONDS: Readonly<Record<ActKind, number>> = { watch: 9, drink: 6, water: 5, fill: 5 };
/** Seconds a kind of act takes at its target. */
export function secondsOnTarget(kind: ActKind): number {
  return ACT_SECONDS[kind];
}

/**
 * Seconds from the moment the server took it to the moment the person gets up: every computer
 * waiting on the office's chat hears of it in that time, so none of them shows the figure jump.
 */
export const ACT_DELAY = 1.2;
/** Seconds between the end of one walk and the start of the next. */
export const ACT_GAP = 0.4;
/** How far from the back wall someone stands to look out, and to come into the lounge at all. */
const LOUNGE_IN = 1.3;
/** How far a door into the lounge keeps off its front wall. */
const LOUNGE_OUT = 0.45;
/** How far from a plant in the lounge someone stands to water it. */
const PLANT_REACH = 0.75;
/** How far from the back wall someone stands to fill a bowl. */
const AT_BOWL = 0.86;
/** How far to the figure's right its hand is. */
const RIGHT_HAND = 0.2;
/** How far a figure keeps off the things in the lounge. */
const BODY = 0.3;
/** The step, and the most, a stand in the lounge moves to keep off its things. */
const SHIFT_STEP = 0.1;
const SHIFT_MOST = 2.4;

/** One thing someone asked to do, as the office server keeps it (`at` in ms on its clock). */
export interface Interaction {
  id: number;
  user: string;
  kind: string;
  target: string;
  at: number;
}

/** What there is to do something at in the room as it is drawn now. */
export interface ActTargets {
  /** The windows of the back wall, numbered from the left. */
  windows: readonly WallWindow[];
  /** The plants bought for the office, by their thing's id: where each stands in the room, in the lounge or among the desks. */
  plants: ReadonlyMap<number, Point>;
  /**
   * What stands in the lounge and is not walked over, in the room's coordinates, by its thing's id
   * (a rug is left out). A stand and the way to it keep off them.
   */
  blocks?: ReadonlyMap<number, Bounds>;
  /** The middle of the mat with the cats' bowls; absent or null in an office without them. */
  mat?: Point | null;
}

/** Where to stand and which way to face there, and the way from beside the chair to it. */
export interface ActSpot {
  path: Point[];
  face: number;
}

/** An interaction as the office server sent it (in the chat or a presence), or null when it is not one. */
export function readInteraction(value: unknown): Interaction | null {
  if (!value || typeof value !== 'object') return null;
  const entry = value as Record<string, unknown>;
  if (typeof entry.id !== 'number' || typeof entry.user !== 'string' || typeof entry.kind !== 'string'
    || typeof entry.target !== 'string' || typeof entry.at !== 'number' || !Number.isFinite(entry.at)) return null;
  return { id: entry.id, user: entry.user, kind: entry.kind, target: entry.target, at: entry.at };
}

/** Whether `kind` is something a figure can do. */
export function isActKind(kind: string): kind is ActKind {
  return (ACT_KINDS as readonly string[]).includes(kind);
}

/** The kind of thing to do at a target, or null when nothing is done there. */
export function actOf(target: string): ActKind | null {
  if (/^window\.\d+$/.test(target)) return 'watch';
  if (target === 'cooler') return 'drink';
  if (bowlOf(target)) return 'fill';
  if (target === 'plant.back' || target === 'plant.front' || /^item\.\d+$/.test(target)) return 'water';
  return null;
}

function dedupe(path: Point[]): Point[] {
  return path.filter((point, i) => i === 0 || Math.hypot(point.x - path[i - 1].x, point.z - path[i - 1].z) > 1e-6);
}

function faceToward(from: Point, to: Point): number {
  return Math.atan2(to.x - from.x, to.z - from.z);
}

/** The cooler as the plan has it: where it stands, or null when the room has none. */
function cooler(plan: FloorPlan): Point | null {
  const { floor } = plan;
  const shelfWidth = Math.min(2.2, (floor.maxZ - floor.minZ) * 0.35);
  const z = Math.min(floor.maxZ - 0.6, floor.minZ + 0.35 + shelfWidth + 2.1);
  const x = floor.minX + 0.4;
  const found = plan.rounds.some(round => Math.abs(round.x - x) < 1e-6 && Math.abs(round.z - z) < 1e-6);
  return found ? { x, z } : null;
}

/** Where the way into the lounge leaves the right walkway for a stand at `z`. */
function loungeDoor(plan: FloorPlan, z: number): number {
  const last = plan.rungs.length - 1;
  const low = Math.max(plan.rungs[0], plan.floor.minZ + LOUNGE_IN);
  const high = Math.min(plan.rungs[last], plan.floor.minZ + LOUNGE_DEPTH - LOUNGE_OUT);
  return low > high ? (low + high) / 2 : Math.min(high, Math.max(low, z));
}

/** Into the lounge: along the right walkway to a door at the stand's z, then across to the stand. */
export function loungeWay(plan: FloorPlan, home: Home, stand: Point): Point[] {
  const door = loungeDoor(plan, stand.z);
  const path = routeTo(plan, home, { x: plan.right, z: door, rung: null, face: null });
  path.push({ x: stand.x, z: door }, { x: stand.x, z: stand.z });
  return dedupe(path);
}

/** The point of the walkways nearest `point`: on a side walkway or a rung, whichever is nearer. */
export function nearestWalkway(plan: FloorPlan, point: Point): Spot {
  const last = plan.rungs.length - 1;
  const clamp = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));
  const candidates: Spot[] = [
    { x: plan.left, z: clamp(point.z, plan.rungs[0], plan.rungs[last]), rung: null, face: null },
    { x: plan.right, z: clamp(point.z, plan.rungs[0], plan.rungs[last]), rung: null, face: null },
    ...plan.rungs.map((z, rung) => ({ x: clamp(point.x, plan.left, plan.right), z, rung, face: null })),
  ];
  return candidates.reduce((best, spot) => (Math.hypot(spot.x - point.x, spot.z - point.z) < Math.hypot(best.x - point.x, best.z - point.z) ? spot : best));
}

/** Whether a figure going straight from `a` to `b` (along x or along z) would walk into a block. */
export function crossesBlocks(blocks: readonly Bounds[], a: Point, b: Point): boolean {
  const minX = Math.min(a.x, b.x) - BODY;
  const maxX = Math.max(a.x, b.x) + BODY;
  const minZ = Math.min(a.z, b.z) - BODY;
  const maxZ = Math.max(a.z, b.z) + BODY;
  return blocks.some(block => block.minX < maxX && block.maxX > minX && block.minZ < maxZ && block.maxZ > minZ);
}

/**
 * A stand in the lounge near `x`, `z` that keeps off the things there, and whose way in from the right
 * walkway does too: the nearest one along z, forward only when `forward` (a window is looked out of
 * from further in, never from closer to its wall); the first one free of them when no way in is clear,
 * and `x`, `z` itself when nothing is. The thing the stand is for (`own`) is not in the way.
 */
function freeStand(plan: FloorPlan, x: number, z: number, targets: ActTargets, forward: boolean, own?: number): Point {
  const blocks = [...(targets.blocks ?? new Map<number, Bounds>())].filter(([id]) => id !== own).map(([, block]) => block);
  const wanted = loungeStand(plan, x, z);
  if (blocks.length === 0) return wanted;
  let standing: Point | null = null;
  const steps = Math.round(SHIFT_MOST / SHIFT_STEP);
  for (let i = 0; i <= steps * (forward ? 1 : 2); i += 1) {
    // 0, +1, -1, +2, -2 … steps, or 0, +1, +2 … going forward only.
    const step = forward ? i : (i % 2 === 1 ? (i + 1) / 2 : -i / 2);
    const stand = loungeStand(plan, x, z + step * SHIFT_STEP);
    if (Math.abs(stand.z - (z + step * SHIFT_STEP)) > 1e-6) continue;
    if (crossesBlocks(blocks, stand, stand)) continue;
    standing ??= stand;
    const door = { x: plan.right, z: loungeDoor(plan, stand.z) };
    const turn = { x: stand.x, z: door.z };
    if (!crossesBlocks(blocks, door, turn) && !crossesBlocks(blocks, turn, stand)) return stand;
  }
  return standing ?? wanted;
}

/** A stand in the lounge, kept off its back and front walls and never left of the right walkway. */
function loungeStand(plan: FloorPlan, x: number, z: number): Point {
  return {
    x: Math.max(plan.right, x),
    z: Math.min(plan.floor.minZ + LOUNGE_DEPTH - LOUNGE_OUT, Math.max(plan.floor.minZ + LOUNGE_IN, z)),
  };
}

/**
 * Where someone from `home` goes to do `kind` at `target`, and the way there along the aisles; null
 * when the room has no such target or nothing of that kind is done at it.
 */
export function actSpot(plan: FloorPlan, home: Home, kind: ActKind, target: string, targets: ActTargets): ActSpot | null {
  if (actOf(target) !== kind) return null;
  const last = plan.rungs.length - 1;
  const window = /^window\.(\d+)$/.exec(target);
  if (window) {
    const pane = targets.windows[Number(window[1])];
    if (!pane) return null;
    if (pane.lounge) {
      return { path: loungeWay(plan, home, freeStand(plan, pane.x, plan.floor.minZ + LOUNGE_IN, targets, true)), face: Math.PI };
    }
    // On the back walkway, in front of the window, looking out.
    return { path: routeTo(plan, home, { x: pane.x, z: plan.rungs[0], rung: 0, face: Math.PI }), face: Math.PI };
  }
  if (target === 'cooler') {
    const spot = cooler(plan);
    if (!spot || spot.z < plan.rungs[0] || spot.z > plan.rungs[last]) return null;
    return { path: routeTo(plan, home, { x: plan.left, z: spot.z, rung: null, face: -Math.PI / 2 }), face: -Math.PI / 2 };
  }
  if (target === 'plant.back' || target === 'plant.front') {
    // The big plants in the corners: the room's first two rounds.
    const back = target === 'plant.back';
    const plant = plan.rounds[back ? 0 : 1];
    if (!plant) return null;
    const stand = back ? { x: plan.right, z: plan.rungs[0] } : { x: plan.left, z: plan.rungs[last] };
    const path = routeTo(plan, home, { ...stand, rung: back ? 0 : last, face: null });
    return { path, face: faceToward(stand, plant) };
  }
  const bowl = bowlOf(target);
  if (bowl) {
    if (!targets.mat) return null;
    // From the back walkway a step up to it, the right hand over it.
    const stand = { x: bowlSpot(targets.mat, bowl).x - RIGHT_HAND, z: plan.floor.minZ + AT_BOWL };
    return { path: dedupe([...routeTo(plan, home, { x: stand.x, z: plan.rungs[0], rung: 0, face: null }), stand]), face: Math.PI };
  }
  const item = /^item\.(\d+)$/.exec(target);
  const id = item ? Number(item[1]) : null;
  const plant = id === null ? undefined : targets.plants.get(id);
  if (!plant || id === null) return null;
  if (plant.x <= plan.floor.maxX) {
    // A plant among the desks: watered from the walkway nearest it.
    const stand = nearestWalkway(plan, plant);
    return { path: routeTo(plan, home, stand), face: faceToward(stand, plant) };
  }
  const stand = freeStand(plan, plant.x - PLANT_REACH, plant.z, targets, false, id);
  return { path: loungeWay(plan, home, stand), face: faceToward(stand, plant) };
}

/** How a figure looks doing it: a bowl's water is poured from the can that waters the plants, its food from a bag. */
export function lookOfAct(kind: ActKind, target: string): ActKind {
  return kind === 'fill' && bowlOf(target) === 'water' ? 'water' : kind;
}

/** The walk of one thing done, from the chair at `start` (seconds on the server's clock) and back. */
export function actWalk(plan: FloorPlan, home: Home, kind: ActKind, target: string, targets: ActTargets, start: number, key: string): Walk | null {
  const spot = actSpot(plan, home, kind, target, targets);
  if (!spot) return null;
  return buildWalk(home, spot.path, spot.face, start, ACT_SECONDS[kind], key);
}

/**
 * When the person gets up for a thing the server took at `at` (ms): {@link ACT_DELAY} later, after the
 * person's last thing ends (`busyUntil`, seconds), and after a walk of theirs under way then
 * (`walking`, which gives the walk under way at a moment, if any).
 */
export function actStart(at: number, busyUntil: number | null, walking: (t: number) => Walk | null): number {
  let start = at / 1000 + ACT_DELAY;
  if (busyUntil !== null) start = Math.max(start, busyUntil + ACT_GAP);
  const walk = walking(start);
  if (walk) start = Math.max(start, walk.end + ACT_GAP);
  return start;
}

/**
 * How far into doing it the figure is at `t`: 0 to 1 at the target, -1 on the way there and 2 on the
 * way back (the figure carries what it needs both ways).
 */
export function actPhase(walk: Walk, t: number): number {
  for (const segment of walk.segments) {
    if (segment.kind !== 'stay') continue;
    if (t < segment.t0) return -1;
    if (t >= segment.t1) return 2;
    return (t - segment.t0) / (segment.t1 - segment.t0);
  }
  return -1;
}

/**
 * The figure at `t` while it does something: the act's walk is what the follower shows, so once it
 * ends the room's own walks (`follow`) carry on from it. `dt` eases the stride as `follow` does.
 */
export function followAct(f: Follower, home: Home, walk: Walk, t: number, dt: number): Pose {
  const joining = !f.joined;
  f.joined = true;
  f.shown = walk;
  const stride = f.pose.walk;
  poseAt(walk, home, t, f.pose);
  if (!joining) f.pose.walk = stride + (f.pose.walk - stride) * (1 - Math.exp(-Math.max(0, dt) * STRIDE_RATE));
  return f.pose;
}

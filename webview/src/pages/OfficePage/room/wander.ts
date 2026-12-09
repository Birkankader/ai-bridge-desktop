import type { Character } from './character';
import { SIDE_DEPTH, type Layout, type Seat } from './layout';
import { seeded } from './props';

/**
 * A person who is around gets up now and then, walks along the room's aisles to a spot, stays a
 * few seconds and walks back to their chair. Pure numbers, so it is tested without a renderer:
 * the plan of the floor, the way to a spot and back, and a walker stepped once a frame.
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
  /** The plants in the corners and the cooler. */
  rounds: Round[];
  /** x of the walkway along the left and the right side of the room. */
  left: number;
  right: number;
  /** z of each walkway across the room, back to front. */
  rungs: number[];
  /** Spots worth a walk: the cooler and the bookshelf. */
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

export type Phase = 'seated' | 'rising' | 'out' | 'linger' | 'back' | 'sitting';

export interface Walker {
  phase: Phase;
  /** Where the figure is on the floor and which way it faces. */
  x: number;
  z: number;
  heading: number;
  /** 0 seated, 1 standing. */
  stand: number;
  /** 0 standing still, 1 striding. */
  walk: number;
  /** The stride's phase in radians, advanced by the floor covered. */
  step: number;
  /** Seconds until a seated person gets up. */
  wait: number;
  /** This person's own share of a pause, so people who turn idle together do not rise together. */
  jitter: number;
  /** 0 in the chair, 1 standing beside it: how far rising or sitting has come. */
  rise: number;
  /** The way being walked, and where on it the figure is. */
  path: Point[];
  leg: number;
  along: number;
  /** Seconds in the phase, for lingering and sitting. */
  timer: number;
  /** How long to linger at the spot. */
  linger: number;
  /** Which way to face at the spot. */
  face: number | null;
  /** Called back to the desk: walks faster. */
  hurry: boolean;
  random: () => number;
}

/** From the walls to the side walkways' middle is this much less than to the desks' ends. */
const SIDE_AISLE = 0.6;
/** From the first desk's middle back to the rung behind it, and from the last one's to the front rung. */
const BACK_AISLE = 2.5;
const FRONT_AISLE = 2.1;
/** How far beside the chair a person stands up. */
export const STEP_ASIDE = 0.55;
/** Room a walking figure needs around its middle, arms included. */
export const FIGURE_RADIUS = 0.28;
/** Floor a figure covers in a second; called back to work it hurries. */
export const WALK_SPEED = 0.85;
const HURRY = 1.7;
/** Seconds to get up from the chair and to sit back down. */
export const RISE_SECONDS = 0.9;
export const SIT_SECONDS = 0.9;
/** Seconds between two walks of one person, and before the first one after the room opens. */
export const PAUSE_MIN = 20;
export const PAUSE_MAX = 60;
const FIRST_MIN = 6;
const FIRST_MAX = 40;
/** At least this long seated after the person was busy, plus their own jitter. */
const SETTLE = 8;
const JITTER = 20;
/** Seconds at a spot. */
export const LINGER_MIN = 3;
export const LINGER_MAX = 7;
/** A walk goes at least this far, so nobody gets up to stand behind their own chair. */
const MIN_TRIP = 1.5;
/** One full stride, two steps, covers this much floor. */
const STRIDE = 0.7;
/** How fast the figure turns and starts or stops striding (per second, eased). */
const TURN_RATE = 9;
const STRIDE_RATE = 8;
/** The longest step of the clock a walker takes, so a hidden page does not jump. */
const MAX_DT = 0.25;
/** Facing roughly toward the viewer (the camera first looks from +x, +z: `VIEW` in view.ts). */
const TOWARD_VIEWER = Math.atan2(1, 1.25);

// --- the floor ----------------------------------------------------------------------------------

/**
 * The plan of the floor for this layout, `floor` being the room inside its walls. The bookshelf,
 * the cooler and the plants stand where OfficeScene's `buildRoom` puts them.
 */
export function floorPlan(layout: Layout, floor: Bounds): FloorPlan {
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
  const shelfZ = (shelf.minZ + shelf.maxZ) / 2;
  if (onRail(shelfZ)) sights.push({ x: left, z: shelfZ, rung: null, face: -Math.PI / 2 });
  return { floor, desks, shelf, rounds, left, right, rungs, sights };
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
  if (plan.desks.some(inside) || inside(plan.shelf)) return false;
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
    if (Math.hypot(spot.x - start.x, spot.z - start.z) >= MIN_TRIP && isClear(plan, spot)) return spot;
  }
  // The far end of the person's own walkway.
  const x = Math.abs(start.x - plan.left) > Math.abs(start.x - plan.right) ? plan.left : plan.right;
  return { x, z: start.z, rung: home.rung, face: null };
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

// --- the walker ---------------------------------------------------------------------------------

/** Each viewer's walkers differ, so two computers do not show the same walk at the same time. */
const VIEWER = Math.floor(Math.random() * 0x7fffffff);

/** A generator for one person's walks, from their id's hash; mixed first, so near seeds part at once. */
export function walkerRandom(seed: number): () => number {
  let h = (seed ^ VIEWER) >>> 0;
  h = Math.imul(h ^ (h >>> 16), 0x85ebca6b);
  h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
  return seeded((h ^ (h >>> 16)) >>> 0);
}

/** A seated person, who first gets up a little while after the room opens. */
export function createWalker(home: Home, random: () => number): Walker {
  return {
    phase: 'seated',
    x: home.chair.x,
    z: home.chair.z,
    heading: home.heading,
    stand: 0,
    walk: 0,
    step: 0,
    wait: FIRST_MIN + random() * (FIRST_MAX - FIRST_MIN),
    jitter: random() * JITTER,
    rise: 0,
    path: [],
    leg: 0,
    along: 0,
    timer: 0,
    linger: 0,
    face: null,
    hurry: false,
    random,
  };
}

/**
 * Moves the walker on by `dt` seconds. `free` says the person may wander (around, and nobody
 * looking at their desk); when it is false a walker out in the room turns back and hurries to
 * the chair. Allocates only when a walk starts or turns back, never per frame.
 */
export function stepWalker(w: Walker, home: Home, plan: FloorPlan, dt: number, free: boolean): void {
  const t = dt > 0 ? Math.min(dt, MAX_DT) : 0;
  if (!free) recall(w);
  switch (w.phase) {
    case 'seated':
      if (!free) {
        w.wait = Math.max(w.wait, SETTLE + w.jitter);
        break;
      }
      w.wait -= t;
      if (w.wait <= 0) {
        const spot = pickSpot(plan, home, w.random);
        w.path = routeTo(plan, home, spot);
        w.face = spot.face;
        w.leg = 0;
        w.along = 0;
        w.hurry = false;
        w.phase = 'rising';
      }
      break;
    case 'rising':
      w.rise = Math.min(1, w.rise + t / RISE_SECONDS);
      if (w.rise >= 1) {
        w.phase = 'out';
        w.leg = 0;
        w.along = 0;
      }
      break;
    case 'out':
    case 'back': {
      // Slow while facing away from the way: the figure turns first, then strides.
      const aligned = Math.max(0, Math.cos(angleTo(w.heading, legHeading(w))));
      const speed = WALK_SPEED * (w.hurry ? HURRY : 1) * (0.2 + 0.8 * aligned);
      if (advance(w, t * speed)) {
        if (w.phase === 'out') {
          w.phase = 'linger';
          w.timer = 0;
          w.linger = LINGER_MIN + w.random() * (LINGER_MAX - LINGER_MIN);
        } else {
          w.phase = 'sitting';
          w.timer = 0;
        }
      }
      break;
    }
    case 'linger':
      w.timer += t;
      if (w.timer >= w.linger) {
        w.path = w.path.slice().reverse();
        w.leg = 0;
        w.along = 0;
        w.phase = 'back';
      }
      break;
    case 'sitting':
      w.timer += t;
      // Face the desk first, then sit.
      if (w.timer > 0.5 || Math.abs(angleTo(w.heading, home.heading)) < 0.15) w.rise = Math.max(0, w.rise - t / SIT_SECONDS);
      if (w.rise <= 0) {
        sitDown(w, home);
        w.wait = PAUSE_MIN + w.random() * (PAUSE_MAX - PAUSE_MIN);
      }
      break;
  }
  pose(w, home, t);
}

/** Puts a walker back in its chair at once: the room drawn still, or built again. */
export function settleWalker(w: Walker, home: Home): void {
  if (w.phase === 'seated' && w.stand === 0) return;
  sitDown(w, home);
  w.wait = Math.max(w.wait, SETTLE + w.jitter);
}

/** Puts the figure where the walker is, in the space of its chair, and tells it how it moves. */
export function placeFigure(w: Walker, home: Home, character: Pick<Character, 'root' | 'motion'>): void {
  const dx = w.x - home.chair.x;
  const dz = w.z - home.chair.z;
  character.root.position.set(dx * home.cos - dz * home.sin, 0, dx * home.sin + dz * home.cos);
  character.root.rotation.y = w.heading - home.heading;
  character.motion.stand = w.stand;
  character.motion.walk = w.walk;
  character.motion.step = w.step;
}

/** Called back to the desk: whatever the walker does, it heads for the chair. */
function recall(w: Walker): void {
  switch (w.phase) {
    case 'rising':
      w.phase = 'sitting';
      // Already facing the desk.
      w.timer = 1;
      break;
    case 'out': {
      const back: Point[] = [{ x: w.x, z: w.z }];
      for (let i = w.leg; i >= 0; i -= 1) back.push(w.path[i]);
      w.path = withoutRepeats(back);
      w.leg = 0;
      w.along = 0;
      w.phase = w.path.length > 1 ? 'back' : 'sitting';
      w.timer = 0;
      w.hurry = true;
      break;
    }
    case 'linger':
      w.path = w.path.slice().reverse();
      w.leg = 0;
      w.along = 0;
      w.phase = 'back';
      w.hurry = true;
      break;
    case 'back':
      w.hurry = true;
      break;
    default:
      break;
  }
}

function sitDown(w: Walker, home: Home): void {
  w.phase = 'seated';
  w.x = home.chair.x;
  w.z = home.chair.z;
  w.heading = home.heading;
  w.stand = 0;
  w.walk = 0;
  w.rise = 0;
  w.timer = 0;
  w.hurry = false;
  if (w.path.length > 0) w.path = [];
  w.leg = 0;
  w.along = 0;
}

/** Walks `distance` along the path; true once at its end. */
function advance(w: Walker, distance: number): boolean {
  let left = distance;
  while (w.leg < w.path.length - 1) {
    const a = w.path[w.leg];
    const b = w.path[w.leg + 1];
    const length = Math.hypot(b.x - a.x, b.z - a.z);
    if (w.along + left < length) {
      w.along += left;
      const k = w.along / length;
      w.x = a.x + (b.x - a.x) * k;
      w.z = a.z + (b.z - a.z) * k;
      w.step = (w.step + distance * (Math.PI * 2 / STRIDE)) % (Math.PI * 2);
      return false;
    }
    left -= length - w.along;
    w.leg += 1;
    w.along = 0;
  }
  const end = w.path[w.path.length - 1];
  if (end) {
    w.x = end.x;
    w.z = end.z;
  }
  w.step = (w.step + (distance - left) * (Math.PI * 2 / STRIDE)) % (Math.PI * 2);
  return true;
}

/** Which way the current piece of the path goes. */
function legHeading(w: Walker): number {
  const a = w.path[w.leg];
  const b = w.path[w.leg + 1];
  if (!a || !b) return w.heading;
  return Math.atan2(b.x - a.x, b.z - a.z);
}

/** The turn from `from` to `to`, the short way round, in (-pi, pi]. */
export function angleTo(from: number, to: number): number {
  let d = (to - from) % (Math.PI * 2);
  if (d > Math.PI) d -= Math.PI * 2;
  if (d <= -Math.PI) d += Math.PI * 2;
  return d;
}

function smooth(x: number): number {
  return x * x * (3 - 2 * x);
}

/** Where the figure is, how far it stands and strides, and which way it faces, for this phase. */
function pose(w: Walker, home: Home, t: number): void {
  let goal = w.heading;
  let striding = 0;
  switch (w.phase) {
    case 'seated':
      w.x = home.chair.x;
      w.z = home.chair.z;
      w.stand = 0;
      goal = home.heading;
      break;
    case 'rising':
    case 'sitting': {
      const s = smooth(w.rise);
      w.x = home.chair.x + (home.side.x - home.chair.x) * s;
      w.z = home.chair.z + (home.side.z - home.chair.z) * s;
      w.stand = s;
      goal = home.heading;
      break;
    }
    case 'out':
    case 'back':
      w.stand = 1;
      goal = legHeading(w);
      striding = 1;
      break;
    case 'linger':
      w.stand = 1;
      if (w.face !== null) goal = w.face;
      break;
  }
  w.heading += angleTo(w.heading, goal) * (1 - Math.exp(-t * TURN_RATE));
  w.walk += (striding - w.walk) * (1 - Math.exp(-t * STRIDE_RATE));
  if (w.phase === 'seated') {
    w.heading = home.heading;
    w.walk = 0;
  }
}

import type { Bounds, FloorPlan, Point } from './wander';

/**
 * The snow that lies on the floor among the desks while the office is dressed for New Year, and the
 * robot that ploughs it off the walkways. Deep where nobody walks (outside the walkways: along the walls,
 * under the windows, in front of the last row), a thin trodden layer among the desks inside them, and on
 * the walkways as much as has fallen since the plough last went by. It is in the way of whoever walks
 * about ({@link paceIn}), so the plough waits on its pad by the middle of the back wall until someone
 * sends it out: it goes round the room along the walkways, across every walkway between the rows, and
 * back, and heaps what it brings beside its pad, where a big snowball is ready to roll for a while.
 * Everything follows from the room's plan, when the office server heard the plough was sent out and the
 * moment on its clock, so every computer shows the same snow and the plough at the same place. Pure
 * numbers, so it is tested without a renderer.
 */

/** How deep snow lies where nothing clears it or treads it down, metres. */
export const SNOW_DEEP = 0.06;
/** How deep it lies on a walkway nobody had ploughed for long: people go through it. */
export const SNOW_WAY = SNOW_DEEP * 0.75;
/** How fast it builds up where it was cleared, metres a second: a walkway is full of it again in a quarter of an hour. */
export const SNOW_RATE = SNOW_WAY / 900;
/** How much of the deep snow is left where people sit at their desks. */
export const TRODDEN = 0.35;
/** The plough's pace along the walkways, metres a second; a long way is driven faster, in at most {@link PLOW_MOST}. */
export const PLOW_SPEED = 0.5;
export const PLOW_MOST = 240;
/** Half the width of the plough's blade: as wide as a walking figure needs (FIGURE_RADIUS and a little more). */
export const BLADE = 0.34;
/** Seconds the plough takes, back on its pad, to turn round to face the room again. */
const DOCK_TURN = 2.5;
/** The plough turns towards the point this far ahead of it, so it rounds the corners. */
const LOOK_AHEAD = 0.35;
/** The smallest side of a cell of the snow, metres; a big floor gets bigger cells, at most {@link MOST_CELLS}. */
const CELL = 0.2;
const MOST_CELLS = 9000;
/** Snow is cleared this much further than a ball rolled there, all round. */
const HOLE_MARGIN = 0.08;
/** Snowballs and snowmen: the smallest and the largest ball, and how fast one grows while rolled, m/s. */
export const BALL_MIN = 0.06;
export const BALL_MAX = 0.32;
export const BALL_GROW = 0.07;
/** How much a ball grows for a metre it is pushed through deep snow, metres; through thinner snow less. */
export const BALL_GATHER = 0.055;
/** Seconds after a run until the heap beside the plough's pad has melted away, and the ball it gives. */
export const HEAP_KEEP = 3600;
export const HEAP_BALL = 0.2;
/** At most this many balls make one snowman. */
export const MOST_BALLS = 3;

export const NONE = 0;
export const WALK = 1;
export const TRAMPLED = 2;
export const DEEP = 3;
export type SnowKind = typeof NONE | typeof WALK | typeof TRAMPLED | typeof DEEP;

/** The plough's way around the room, from its pad and back to it, in the room's coordinates. */
export interface PlowRoute {
  points: Point[];
  /** How far along the way each point is, metres. */
  along: number[];
  length: number;
  /** Its pace on this way, metres a second. */
  speed: number;
  /** Seconds from setting out to facing the room again on its pad. */
  duration: number;
  /** The pad, and which way the plough faces there (0 faces +z). */
  dock: Point;
}

/** The snow on the floor, cell by cell. */
export interface SnowGrid {
  /** The floor it covers, in the room's coordinates. */
  bounds: Bounds;
  cell: number;
  cols: number;
  rows: number;
  kinds: Uint8Array;
  /** How deep the snow of a deep cell lies, as a share of {@link SNOW_DEEP}: drifts against the walls, a little uneven. */
  drift: Float32Array;
  /**
   * For a cell the plough clears, how many seconds after setting out it last passes over it; -1
   * elsewhere.
   */
  pass: Float32Array;
}

/** When the plough was last sent out and when before that, in seconds of the server's clock; null for not at all. */
export interface PlowRuns {
  last: number | null;
  before: number | null;
}

export const NEVER_PLOWED: PlowRuns = { last: null, before: null };

/** Where the plough is: its place, which way it faces (0 faces +z) and whether it is out ploughing. */
export interface PlowPose {
  x: number;
  z: number;
  heading: number;
  running: boolean;
}

/** Where a ball was rolled and how big: the snow there is gone. */
export interface Hole extends Point {
  r: number;
}

// --- the plough's way -----------------------------------------------------------------------------

/** Where the plough's pad is: by the middle of the back wall, behind the back walkway (the gift robot's is at the left walkway). */
export function plowDock(plan: FloorPlan): Point {
  return { x: (plan.left + plan.right) / 2, z: Math.min(plan.rungs[0] - 0.2, plan.floor.minZ + 0.35) };
}

/**
 * The plough's way for a plan: from its pad to the back walkway, down the right walkway, across the
 * front one, up the left one and along the back one to the right; then across every walkway between
 * the rows, one after another, back up the side it ends on and to the pad.
 */
export function plowRoute(plan: FloorPlan): PlowRoute {
  const { rungs, left, right } = plan;
  const top = rungs[0];
  const bottom = rungs[rungs.length - 1];
  const middle = (left + right) / 2;
  const dock = plowDock(plan);
  const points: Point[] = [
    dock, { x: middle, z: top }, { x: right, z: top }, { x: right, z: bottom }, { x: left, z: bottom }, { x: left, z: top }, { x: right, z: top },
  ];
  let side = right;
  for (let i = 1; i < rungs.length - 1; i += 1) {
    const other = side === right ? left : right;
    points.push({ x: side, z: rungs[i] }, { x: other, z: rungs[i] });
    side = other;
  }
  points.push({ x: side, z: top }, { x: middle, z: top }, dock);
  const route = points.filter((point, i) => i === 0 || point.x !== points[i - 1].x || point.z !== points[i - 1].z);
  const along = [0];
  for (let i = 1; i < route.length; i += 1) along.push(along[i - 1] + Math.hypot(route[i].x - route[i - 1].x, route[i].z - route[i - 1].z));
  const length = along[along.length - 1];
  const speed = Math.max(PLOW_SPEED, length / PLOW_MOST);
  return { points: route, along, length, speed, duration: length / speed + DOCK_TURN, dock };
}

/** The point `distance` metres along the way, and which way the way goes there. */
function pointAlong(route: PlowRoute, distance: number): { point: Point; dx: number; dz: number } {
  const { points, along } = route;
  const d = Math.min(Math.max(distance, 0), route.length);
  let i = 1;
  while (i < points.length - 1 && along[i] < d) i += 1;
  const a = points[i - 1];
  const b = points[i];
  const span = Math.max(1e-9, along[i] - along[i - 1]);
  const f = Math.min(1, Math.max(0, (d - along[i - 1]) / span));
  return { point: { x: a.x + (b.x - a.x) * f, z: a.z + (b.z - a.z) * f }, dx: (b.x - a.x) / span, dz: (b.z - a.z) / span };
}

/** Where the plough is at `t`, sent out at `start` (null: never), both in seconds of the server's clock. */
export function plowAt(route: PlowRoute, t: number, start: number | null): PlowPose {
  const s = start === null ? Infinity : t - start;
  const driving = route.length / route.speed;
  const { dock } = route;
  if (route.length <= 0 || s < 0 || s >= route.duration) return { x: dock.x, z: dock.z, heading: 0, running: false };
  if (s >= driving) {
    // Back on its pad, it turns round to face the room.
    const end = pointAlong(route, route.length);
    const from = Math.atan2(end.dx, end.dz);
    const turn = shortest(from, 0);
    const f = smooth((s - driving) / (route.duration - driving));
    return { x: dock.x, z: dock.z, heading: from + turn * f, running: true };
  }
  const here = pointAlong(route, s * route.speed);
  const ahead = pointAlong(route, s * route.speed + LOOK_AHEAD);
  const dx = ahead.point.x - here.point.x;
  const dz = ahead.point.z - here.point.z;
  const heading = Math.hypot(dx, dz) > 1e-6 ? Math.atan2(dx, dz) : Math.atan2(here.dx, here.dz);
  return { x: here.point.x, z: here.point.z, heading, running: true };
}

function shortest(from: number, to: number): number {
  let turn = (to - from) % (Math.PI * 2);
  if (turn > Math.PI) turn -= Math.PI * 2;
  if (turn < -Math.PI) turn += Math.PI * 2;
  return turn;
}

function smooth(f: number): number {
  const x = Math.min(1, Math.max(0, f));
  return x * x * (3 - 2 * x);
}

// --- the snow on the floor ------------------------------------------------------------------------

/** A number from 0 to 1 for a cell, the same on every computer. */
function noise(col: number, row: number): number {
  const n = Math.sin(col * 127.1 + row * 311.7) * 43758.5453;
  return n - Math.floor(n);
}

function inside(b: Bounds, x: number, z: number): boolean {
  return x >= b.minX && x <= b.maxX && z >= b.minZ && z <= b.maxZ;
}

/**
 * The snow of a plan: none under the desks, the bookshelf, the cooler, the plants and `blocks` (what
 * else stands on the floor, in the room's coordinates); cleared by the plough along its way; trodden
 * down among the desks inside the walkways, where people sit and come and go; deep everywhere else.
 */
export function snowGrid(plan: FloorPlan, route: PlowRoute, blocks: readonly Bounds[] = []): SnowGrid {
  const bounds = plan.floor;
  const width = bounds.maxX - bounds.minX;
  const depth = bounds.maxZ - bounds.minZ;
  const cell = Math.max(CELL, Math.sqrt((width * depth) / MOST_CELLS));
  const cols = Math.max(1, Math.ceil(width / cell));
  const rows = Math.max(1, Math.ceil(depth / cell));
  const kinds = new Uint8Array(cols * rows).fill(DEEP);
  const pass = new Float32Array(cols * rows).fill(-1);
  const drift = new Float32Array(cols * rows);
  const centre = (col: number, row: number) => ({ x: bounds.minX + (col + 0.5) * cell, z: bounds.minZ + (row + 0.5) * cell });

  const ring = { minX: plan.left, maxX: plan.right, minZ: plan.rungs[0], maxZ: plan.rungs[plan.rungs.length - 1] };
  const solid = [...plan.desks, plan.shelf, ...plan.rounds.map(r => ({ minX: r.x - r.r, maxX: r.x + r.r, minZ: r.z - r.r, maxZ: r.z + r.r })), ...blocks];
  for (let row = 0; row < rows; row += 1) {
    for (let col = 0; col < cols; col += 1) {
      const { x, z } = centre(col, row);
      const index = row * cols + col;
      const wall = Math.min(x - bounds.minX, bounds.maxX - x, z - bounds.minZ, bounds.maxZ - z);
      drift[index] = 0.85 + 0.3 * Math.max(0, 1 - wall / 1.2) + (noise(col, row) - 0.5) * 0.12;
      if (solid.some(b => inside(b, x, z))) kinds[index] = NONE;
      else if (inside(ring, x, z)) kinds[index] = TRAMPLED;
    }
  }

  // The plough's blade clears a lane along its way, wherever the floor has snow.
  const step = cell / 2;
  for (let distance = 0; distance <= route.length; distance += step) {
    const { point } = pointAlong(route, distance);
    const seconds = distance / route.speed;
    const c0 = Math.max(0, Math.floor((point.x - BLADE - bounds.minX) / cell));
    const c1 = Math.min(cols - 1, Math.floor((point.x + BLADE - bounds.minX) / cell));
    const r0 = Math.max(0, Math.floor((point.z - BLADE - bounds.minZ) / cell));
    const r1 = Math.min(rows - 1, Math.floor((point.z + BLADE - bounds.minZ) / cell));
    for (let row = r0; row <= r1; row += 1) {
      for (let col = c0; col <= c1; col += 1) {
        const index = row * cols + col;
        if (kinds[index] === NONE) continue;
        const c = centre(col, row);
        if (Math.abs(c.x - point.x) > BLADE || Math.abs(c.z - point.z) > BLADE) continue;
        kinds[index] = WALK;
        pass[index] = Math.max(pass[index], seconds);
      }
    }
  }
  return { bounds, cell, cols, rows, kinds, drift, pass };
}

/** How deep the snow of a cell lies where nothing cleared it lately. */
export function usualDepth(grid: SnowGrid, index: number): number {
  switch (grid.kinds[index]) {
    case NONE: return 0;
    case TRAMPLED: return SNOW_DEEP * TRODDEN;
    case DEEP: return SNOW_DEEP * grid.drift[index];
    default: return SNOW_WAY;
  }
}

/**
 * How deep the snow of cell `index` lies at `t`, seconds of the server's clock, holes aside. `cleared` is
 * when a ball was last pushed over each cell, in the same seconds.
 */
export function cellDepth(grid: SnowGrid, index: number, t: number, runs: PlowRuns = NEVER_PLOWED, cleared: Float64Array | null = null): number {
  let since = cleared ? t - cleared[index] : Infinity;
  if (grid.kinds[index] === WALK) {
    // In this run if the plough has passed already, else in the one before.
    const at = grid.pass[index];
    const last = runs.last === null ? Infinity : t - runs.last - at;
    const before = runs.before === null ? Infinity : t - runs.before - at;
    since = Math.min(since, last >= 0 ? last : before);
  }
  return Math.min(usualDepth(grid, index), Math.max(0, since * SNOW_RATE));
}

/** How fast one walks through snow this deep, as a share of the pace on bare floor. */
export function paceIn(depth: number): number {
  return 1 - 0.36 * Math.min(1, Math.max(0, depth / SNOW_DEEP));
}

/** How big a ball of radius `r` is after it was pushed `metres` further through snow `depth` deep. */
export function gather(r: number, metres: number, depth: number): number {
  if (depth < SNOW_DEEP * 0.12) return r;
  return Math.min(BALL_MAX, Math.max(BALL_MIN, r) + Math.max(0, metres) * BALL_GATHER * Math.min(1, 0.25 + depth / SNOW_DEEP));
}

/** Where what the plough brings is heaped: by the back wall beside its pad, null where something stands there. */
export function heapAt(grid: SnowGrid, dock: Point): Point | null {
  for (const off of [0.95, -0.95, 1.4, -1.4]) {
    const point = { x: dock.x + off, z: dock.z + 0.05 };
    const free = [-0.25, 0, 0.25].every(dx => [-0.2, 0, 0.2].every(dz => {
      const index = cellAt(grid, { x: point.x + dx, z: point.z + dz });
      return index >= 0 && grid.kinds[index] === DEEP;
    }));
    if (free) return point;
  }
  return null;
}

/** How big the heap is at `t`, 0 to 1: it grows as the plough comes home and melts over {@link HEAP_KEEP} seconds. */
export function heapShare(route: PlowRoute, t: number, runs: PlowRuns): number {
  const of = (start: number | null) => {
    if (start === null || t < start) return 0;
    const home = start + route.duration;
    return t < home ? Math.max(0, 1 - (home - t) / 4) : Math.max(0, 1 - (t - home) / HEAP_KEEP);
  };
  return Math.max(of(runs.last), of(runs.before));
}

/** The depth of every cell at `t` into `out`, none where a ball was rolled (`holes`, in the room's coordinates). */
export function snowDepths(grid: SnowGrid, t: number, holes: readonly Hole[], out: Float32Array = new Float32Array(grid.cols * grid.rows),
  runs: PlowRuns = NEVER_PLOWED, cleared: Float64Array | null = null,
): Float32Array {
  for (let i = 0; i < out.length; i += 1) out[i] = cellDepth(grid, i, t, runs, cleared);
  for (const hole of holes) {
    const reach = hole.r + HOLE_MARGIN;
    const c0 = Math.max(0, Math.floor((hole.x - reach - grid.bounds.minX) / grid.cell));
    const c1 = Math.min(grid.cols - 1, Math.floor((hole.x + reach - grid.bounds.minX) / grid.cell));
    const r0 = Math.max(0, Math.floor((hole.z - reach - grid.bounds.minZ) / grid.cell));
    const r1 = Math.min(grid.rows - 1, Math.floor((hole.z + reach - grid.bounds.minZ) / grid.cell));
    for (let row = r0; row <= r1; row += 1) {
      for (let col = c0; col <= c1; col += 1) {
        const x = grid.bounds.minX + (col + 0.5) * grid.cell;
        const z = grid.bounds.minZ + (row + 0.5) * grid.cell;
        if (Math.hypot(x - hole.x, z - hole.z) <= reach) out[row * grid.cols + col] = 0;
      }
    }
  }
  return out;
}

/** The cell a point of the room falls in, or -1 off the floor. */
export function cellAt(grid: SnowGrid, point: Point): number {
  const col = Math.floor((point.x - grid.bounds.minX) / grid.cell);
  const row = Math.floor((point.z - grid.bounds.minZ) / grid.cell);
  if (col < 0 || row < 0 || col >= grid.cols || row >= grid.rows) return -1;
  return row * grid.cols + col;
}

/**
 * Whether a ball of radius `r` can be rolled, or a snowman stand, at `point`: floor the plough never
 * clears all under it, with snow on it to roll (`needSnow`: not where a ball was rolled already), and
 * off every snowman (`standing`: where each stands and the radius of its bottom ball).
 */
export function canStand(grid: SnowGrid, depths: Float32Array, point: Point, r: number, standing: readonly Hole[] = [], needSnow = true): boolean {
  const reach = Math.max(r, grid.cell / 2);
  for (const dx of [-reach, 0, reach]) {
    for (const dz of [-reach, 0, reach]) {
      const index = cellAt(grid, { x: point.x + dx, z: point.z + dz });
      if (index < 0 || (grid.kinds[index] !== DEEP && grid.kinds[index] !== TRAMPLED)) return false;
      if (needSnow && depths[index] < usualDepth(grid, index) * 0.5) return false;
    }
  }
  return standing.every(other => Math.hypot(other.x - point.x, other.z - point.z) >= other.r + r + 0.04);
}

/** The nearest place to `point`, at most `reach` metres off, where a snowman of radius `r` can stand and `free` has room; null for none. */
export function nearestStand(
  grid: SnowGrid, depths: Float32Array, point: Point, r: number, standing: readonly Hole[], free: (at: Point) => boolean, reach = 1.1,
): Point | null {
  for (let off = 0; off <= reach; off += 0.1) {
    const around = off === 0 ? 1 : 16;
    for (let i = 0; i < around; i += 1) {
      const angle = (i / around) * Math.PI * 2;
      const at = { x: point.x + Math.sin(angle) * off, z: point.z + Math.cos(angle) * off };
      if (canStand(grid, depths, at, r, standing, false) && free(at)) return at;
    }
  }
  return null;
}

/** How big a ball is after being rolled for `seconds`. */
export function ballSize(seconds: number): number {
  return Math.min(BALL_MAX, BALL_MIN + Math.max(0, seconds) * BALL_GROW);
}

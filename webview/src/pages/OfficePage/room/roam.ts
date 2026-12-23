import type { Bounds, Point, Round } from './wander';

/**
 * Walking freely: the user moves their own figure with the keys or a click, and everyone else in the
 * office sees where it goes. Unlike a walk of wander.ts nothing here is laid out in advance: the app of
 * the one who walks moves the figure and sends where it is a few times a second, the office server
 * passes it on, and the others draw it a moment later, gliding from one place it was to the next.
 * Pure numbers, so it is tested without a renderer: what is in the way on the floor, one step of a
 * figure that slides along what it meets, and the figure of someone else between two places.
 */

/** Something with corners on the floor to keep off: its outline around its own middle, and its turn. */
export interface Box extends Point {
  turn: number;
  minX: number;
  maxX: number;
  minZ: number;
  maxZ: number;
}

/** The floor a figure walks freely on: the rooms that open into each other, and what stands in them. */
export interface RoamFloor {
  rooms: readonly Bounds[];
  boxes: readonly Box[];
  rounds: readonly Round[];
}

/** What a figure does where it stands or sits, and at what: a kind of uses.ts. */
export interface Doing {
  kind: string;
  target: string;
  /** When the office server first heard of it, in ms on its clock. */
  since?: number;
}

/** Where a figure is, as it is sent. */
export interface RoamPose {
  /** From the desks' floor's left wall and its back wall, so it stays put when rows are added in front. */
  x: number;
  z: number;
  heading: number;
  doing?: Doing;
  /** The id of the thing the figure carries. */
  carry?: number;
}

/** Someone who walks freely now, as the office server says it. */
export interface Roamer extends RoamPose {
  id: string;
  /** When the server heard it, in ms on its clock. */
  at: number;
}

/** What the office server says of walking freely; its being there says the server lets people walk. */
export interface RoamView {
  roamers: Roamer[];
  /** Whether everyone may carry the office's things to another place, not only who bought them. */
  carry: boolean;
}

/** How far from its middle a figure keeps off things as it walks. */
export const ROAM_RADIUS = 0.24;
/** Floor covered in a second, walking and running. */
export const ROAM_SPEED = 1.9;
export const RUN_SPEED = 3.4;
/** How fast a figure gets up to its speed and stops, and turns, per second, eased. */
const PICK_UP = 11;
const TURN_RATE = 11;
/** One full stride covers this much floor at a walk and at a run. */
const STRIDE_WALK = 1.15;
const STRIDE_RUN = 1.75;
/** A step longer than this is taken in pieces, so nothing thin is walked through. */
const PIECE = 0.08;
const TAU = Math.PI * 2;

/** A figure that walks freely, moved a frame at a time. */
export interface Body extends Point {
  vx: number;
  vz: number;
  heading: number;
  /** 0 standing still, 1 striding. */
  walk: number;
  /** The stride's phase, radians. */
  step: number;
}

export function createBody(at: Point, heading: number): Body {
  return { x: at.x, z: at.z, vx: 0, vz: 0, heading, walk: 0, step: 0 };
}

/** `point` in a box's own space. */
export function toBox(box: Box, point: Point): Point {
  const cos = Math.cos(box.turn);
  const sin = Math.sin(box.turn);
  const dx = point.x - box.x;
  const dz = point.z - box.z;
  return { x: dx * cos - dz * sin, z: dx * sin + dz * cos };
}

/** A point of a box's own space in the room. */
export function fromBox(box: Point & { turn: number }, point: Point): Point {
  const cos = Math.cos(box.turn);
  const sin = Math.sin(box.turn);
  return { x: box.x + point.x * cos + point.z * sin, z: box.z - point.x * sin + point.z * cos };
}

function clamp(value: number, low: number, high: number): number {
  return Math.min(Math.max(value, low), high);
}

/** How far a point is from a box, 0 inside it. */
export function boxDistance(box: Box, point: Point): number {
  const at = toBox(box, point);
  return Math.hypot(at.x - clamp(at.x, box.minX, box.maxX), at.z - clamp(at.z, box.minZ, box.maxZ));
}

function inRooms(floor: RoamFloor, x: number, z: number): boolean {
  return floor.rooms.some(room => x >= room.minX && x <= room.maxX && z >= room.minZ && z <= room.maxZ);
}

const AROUND: readonly (readonly [number, number])[] = [
  [1, 0], [-1, 0], [0, 1], [0, -1], [Math.SQRT1_2, Math.SQRT1_2], [Math.SQRT1_2, -Math.SQRT1_2], [-Math.SQRT1_2, Math.SQRT1_2], [-Math.SQRT1_2, -Math.SQRT1_2],
];

/** Whether a figure `radius` round stands free at `point`: inside the rooms, off everything in them. */
export function isFree(floor: RoamFloor, point: Point, radius = ROAM_RADIUS): boolean {
  for (const [x, z] of AROUND) if (!inRooms(floor, point.x + x * radius, point.z + z * radius)) return false;
  for (const round of floor.rounds) if (Math.hypot(point.x - round.x, point.z - round.z) < round.r + radius) return false;
  return floor.boxes.every(box => boxDistance(box, point) >= radius);
}

/** `point` moved out of whatever it stands in, `radius` off it. */
export function pushOut(floor: RoamFloor, point: Point, radius = ROAM_RADIUS): Point {
  let { x, z } = point;
  for (let pass = 0; pass < 4; pass += 1) {
    let moved = false;
    for (const box of floor.boxes) {
      const at = toBox(box, { x, z });
      const near = { x: clamp(at.x, box.minX, box.maxX), z: clamp(at.z, box.minZ, box.maxZ) };
      const dx = at.x - near.x;
      const dz = at.z - near.z;
      const distance = Math.hypot(dx, dz);
      if (distance >= radius) continue;
      let out: Point;
      if (distance > 1e-6) {
        out = { x: near.x + (dx / distance) * radius, z: near.z + (dz / distance) * radius };
      } else {
        // Inside: out by the nearest side.
        const sides = [
          { by: at.x - box.minX, to: { x: box.minX - radius, z: at.z } },
          { by: box.maxX - at.x, to: { x: box.maxX + radius, z: at.z } },
          { by: at.z - box.minZ, to: { x: at.x, z: box.minZ - radius } },
          { by: box.maxZ - at.z, to: { x: at.x, z: box.maxZ + radius } },
        ];
        out = sides.reduce((best, side) => (side.by < best.by ? side : best)).to;
      }
      ({ x, z } = fromBox(box, out));
      moved = true;
    }
    for (const round of floor.rounds) {
      const dx = x - round.x;
      const dz = z - round.z;
      const distance = Math.hypot(dx, dz);
      if (distance >= round.r + radius) continue;
      const share = (round.r + radius) / Math.max(distance, 1e-6);
      x = distance > 1e-6 ? round.x + dx * share : round.x + round.r + radius;
      z = distance > 1e-6 ? round.z + dz * share : round.z;
      moved = true;
    }
    if (!moved) break;
  }
  return { x, z };
}

/** `point` moved in from the walls, `radius` off them. */
export function holdIn(floor: RoamFloor, point: Point, radius = ROAM_RADIUS): Point {
  const away = ({ minX, maxX, minZ, maxZ }: Bounds, { x, z }: Point) => Math.hypot(x - clamp(x, minX, maxX), z - clamp(z, minZ, maxZ));
  const nearest = floor.rooms.reduce((best, room) => (away(room, point) < away(best, point) ? room : best));
  let x = clamp(point.x, nearest.minX, nearest.maxX);
  let z = clamp(point.z, nearest.minZ, nearest.maxZ);
  // Where a room opens into the next there is no wall.
  if (!inRooms(floor, x - radius, z)) x = Math.max(x, nearest.minX + radius);
  if (!inRooms(floor, x + radius, z)) x = Math.min(x, nearest.maxX - radius);
  if (!inRooms(floor, x, z - radius)) z = Math.max(z, nearest.minZ + radius);
  if (!inRooms(floor, x, z + radius)) z = Math.min(z, nearest.maxZ - radius);
  return { x, z };
}

/** Where a figure at `from` that wants to be at `to` gets: there, along what is in the way, or nowhere. */
export function slide(floor: RoamFloor, from: Point, to: Point, radius = ROAM_RADIUS): Point {
  // What was just pushed off is touched, not stood in.
  const loose = radius - 0.005;
  const wanted = pushOut(floor, to, radius);
  if (isFree(floor, wanted, loose)) return wanted;
  const way = { x: to.x - from.x, z: to.z - from.z };
  let best = from;
  let most = 0;
  for (const candidate of [{ x: to.x, z: from.z }, { x: from.x, z: to.z }]) {
    const at = pushOut(floor, candidate, radius);
    if (!isFree(floor, at, loose)) continue;
    const gained = (at.x - from.x) * way.x + (at.z - from.z) * way.z;
    if (gained > most) {
      most = gained;
      best = at;
    }
  }
  return best;
}

/** The turn from `from` to `to`, the short way round. */
function turnTo(from: number, to: number): number {
  return Math.atan2(Math.sin(to - from), Math.cos(to - from));
}

/** One frame of a figure that wants to move at `want` (metres a second), sliding along what it meets. */
export function stepBody(body: Body, want: Point, dt: number, floor: RoamFloor): void {
  const share = 1 - Math.exp(-dt * PICK_UP);
  body.vx += (want.x - body.vx) * share;
  body.vz += (want.z - body.vz) * share;
  if (want.x === 0 && want.z === 0 && Math.hypot(body.vx, body.vz) < 0.03) {
    body.vx = 0;
    body.vz = 0;
  }
  const length = Math.hypot(body.vx, body.vz) * dt;
  const pieces = Math.max(1, Math.ceil(length / PIECE));
  const before = { x: body.x, z: body.z };
  for (let i = 0; i < pieces; i += 1) {
    const next = slide(floor, body, { x: body.x + (body.vx * dt) / pieces, z: body.z + (body.vz * dt) / pieces });
    body.x = next.x;
    body.z = next.z;
  }
  const moved = Math.hypot(body.x - before.x, body.z - before.z);
  if (Math.hypot(want.x, want.z) > 0.05) {
    body.heading += turnTo(body.heading, Math.atan2(want.x, want.z)) * (1 - Math.exp(-dt * TURN_RATE));
  }
  stride(body, moved, dt);
}

/** Moves a figure's legs for `moved` metres of floor in `dt` seconds. */
export function stride(body: Pick<Body, 'walk' | 'step'>, moved: number, dt: number): void {
  const speed = dt > 0 ? moved / dt : 0;
  const run = clamp((speed - ROAM_SPEED) / (RUN_SPEED - ROAM_SPEED), 0, 1);
  body.step = (body.step + (moved * TAU) / (STRIDE_WALK + (STRIDE_RUN - STRIDE_WALK) * run)) % TAU;
  const wanted = clamp(speed / 0.9, 0, 1);
  body.walk += (wanted - body.walk) * (1 - Math.exp(-dt * 10));
}

// --- the way to a click ---------------------------------------------------------------------------

/** The squares the floor is cut into to look for a way, and how far a way keeps off things. */
const CELL = 0.15;
const WAY_RADIUS = ROAM_RADIUS + 0.03;
/** A click on a thing goes to the nearest free floor this near to it. */
const NEAREST = 2.5;

/** Whether a figure walks straight from `a` to `b` without touching anything. */
export function isClearWay(floor: RoamFloor, a: Point, b: Point, radius = WAY_RADIUS): boolean {
  const length = Math.hypot(b.x - a.x, b.z - a.z);
  const pieces = Math.max(1, Math.ceil(length / 0.06));
  for (let i = 1; i <= pieces; i += 1) {
    const s = i / pieces;
    if (!isFree(floor, { x: a.x + (b.x - a.x) * s, z: a.z + (b.z - a.z) * s }, radius)) return false;
  }
  return true;
}

/** The free floor nearest `point`, or null when there is none near. */
export function nearestFree(floor: RoamFloor, point: Point, radius = WAY_RADIUS): Point | null {
  if (isFree(floor, point, radius)) return { x: point.x, z: point.z };
  for (let reach = 0.1; reach <= NEAREST; reach += 0.1) {
    const steps = Math.max(8, Math.round((TAU * reach) / 0.12));
    for (let i = 0; i < steps; i += 1) {
      const a = (i / steps) * TAU;
      const at = { x: point.x + Math.sin(a) * reach, z: point.z + Math.cos(a) * reach };
      if (isFree(floor, at, radius)) return at;
    }
  }
  return null;
}

interface Node {
  key: number;
  cost: number;
}

/** A heap of nodes, the cheapest first. */
class Heap {
  private readonly nodes: Node[] = [];

  get size(): number {
    return this.nodes.length;
  }

  push(node: Node): void {
    const { nodes } = this;
    let at = nodes.push(node) - 1;
    while (at > 0) {
      const up = (at - 1) >> 1;
      if (nodes[up].cost <= node.cost) break;
      nodes[at] = nodes[up];
      at = up;
    }
    nodes[at] = node;
  }

  pop(): Node | undefined {
    const { nodes } = this;
    const first = nodes[0];
    const last = nodes.pop();
    if (!last || nodes.length === 0) return first;
    let at = 0;
    for (;;) {
      let down = at * 2 + 1;
      if (down >= nodes.length) break;
      if (down + 1 < nodes.length && nodes[down + 1].cost < nodes[down].cost) down += 1;
      if (nodes[down].cost >= last.cost) break;
      nodes[at] = nodes[down];
      at = down;
    }
    nodes[at] = last;
    return first;
  }
}

/**
 * The way from `from` to `to` around everything, as the corners to walk through, `to` (or the free
 * floor nearest it) last; null when there is none.
 */
export function findWay(floor: RoamFloor, from: Point, to: Point): Point[] | null {
  const goal = nearestFree(floor, to);
  const start = nearestFree(floor, from);
  if (!goal || !start) return null;
  if (isClearWay(floor, start, goal)) return [goal];
  const minX = Math.min(...floor.rooms.map(room => room.minX));
  const maxX = Math.max(...floor.rooms.map(room => room.maxX));
  const minZ = Math.min(...floor.rooms.map(room => room.minZ));
  const maxZ = Math.max(...floor.rooms.map(room => room.maxZ));
  const columns = Math.ceil((maxX - minX) / CELL) + 1;
  const rows = Math.ceil((maxZ - minZ) / CELL) + 1;
  const cellOf = (p: Point) => clamp(Math.round((p.z - minZ) / CELL), 0, rows - 1) * columns + clamp(Math.round((p.x - minX) / CELL), 0, columns - 1);
  const pointOf = (key: number): Point => ({ x: minX + (key % columns) * CELL, z: minZ + Math.floor(key / columns) * CELL });
  const free = new Map<number, boolean>();
  const first = cellOf(start);
  const last = cellOf(goal);
  const isOpen = (key: number): boolean => {
    let open = free.get(key);
    if (open === undefined) {
      open = key === first || key === last || isFree(floor, pointOf(key), WAY_RADIUS);
      free.set(key, open);
    }
    return open;
  };
  const end = pointOf(last);
  const ahead = (key: number) => {
    const p = pointOf(key);
    return Math.hypot(p.x - end.x, p.z - end.z);
  };
  const costs = new Map<number, number>([[first, 0]]);
  const came = new Map<number, number>();
  const done = new Set<number>();
  const heap = new Heap();
  heap.push({ key: first, cost: ahead(first) });
  while (heap.size > 0) {
    const node = heap.pop();
    if (!node || done.has(node.key)) continue;
    if (node.key === last) break;
    done.add(node.key);
    const column = node.key % columns;
    const row = Math.floor(node.key / columns);
    const cost = costs.get(node.key) ?? 0;
    for (let dz = -1; dz <= 1; dz += 1) {
      for (let dx = -1; dx <= 1; dx += 1) {
        if ((dx === 0 && dz === 0) || column + dx < 0 || column + dx >= columns || row + dz < 0 || row + dz >= rows) continue;
        const key = node.key + dz * columns + dx;
        if (done.has(key) || !isOpen(key)) continue;
        // Never across the corner of something.
        if (dx !== 0 && dz !== 0 && (!isOpen(node.key + dx) || !isOpen(node.key + dz * columns))) continue;
        const next = cost + CELL * (dx !== 0 && dz !== 0 ? Math.SQRT2 : 1);
        if (next >= (costs.get(key) ?? Infinity)) continue;
        costs.set(key, next);
        came.set(key, node.key);
        heap.push({ key, cost: next + ahead(key) });
      }
    }
  }
  if (last !== first && !came.has(last)) return null;
  const cells: Point[] = [goal];
  for (let key = came.get(last); key !== undefined && key !== first; key = came.get(key)) cells.push(pointOf(key));
  cells.reverse();
  // Straightened: from each corner as far ahead as is walked in a line.
  const way: Point[] = [];
  let at = start;
  let index = 0;
  while (index < cells.length) {
    let next = cells.length - 1;
    while (next > index && !isClearWay(floor, at, cells[next])) next -= 1;
    way.push(cells[next]);
    at = cells[next];
    index = next + 1;
  }
  return way;
}

// --- someone else's figure -------------------------------------------------------------------------

/** How long after it happened someone else's walk is drawn, in ms: a few answers of the server fit in it. */
export const DRAWN_LATE = 320;
const KEPT = 40;

/** Where someone was, as the answers said it, oldest first. */
export interface Track {
  places: Roamer[];
}

/** Adds what an answer says of a person to their track; the same place told twice is kept once. */
export function addPlace(track: Track, roamer: Roamer): void {
  const last = track.places[track.places.length - 1];
  if (last && roamer.at <= last.at) return;
  // Standing for a while and off again: the way starts now, not back when they stopped.
  if (last && roamer.at - last.at > 1000) track.places.push({ ...last, at: roamer.at - 150 });
  track.places.push(roamer);
  if (track.places.length > KEPT) track.places.splice(0, track.places.length - KEPT);
}

/** Where someone is drawn at `time` (ms on the server's clock); null for a track with no place. */
export function placeOn(track: Track, time: number): Roamer | null {
  const { places } = track;
  if (places.length === 0) return null;
  let after = places.findIndex(place => place.at > time);
  if (after === 0) return places[0];
  if (after < 0) after = places.length;
  const a = places[after - 1];
  const b = places[after];
  if (!b) return a;
  const share = (time - a.at) / Math.max(1, b.at - a.at);
  return {
    ...a,
    x: a.x + (b.x - a.x) * share,
    z: a.z + (b.z - a.z) * share,
    heading: a.heading + turnTo(a.heading, b.heading) * share,
  };
}

function isNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value);
}

/** One person of the server's list, or null when it cannot be read. */
function readRoamer(value: unknown): Roamer | null {
  if (!value || typeof value !== 'object') return null;
  const { id, x, z, heading, at, doing, carry } = value as Record<string, unknown>;
  if (typeof id !== 'string' || id === '' || !isNumber(x) || !isNumber(z) || !isNumber(heading) || !isNumber(at)) return null;
  const said = doing && typeof doing === 'object' ? doing as Record<string, unknown> : null;
  return {
    id, x, z, heading, at,
    doing: said && typeof said.kind === 'string' && typeof said.target === 'string'
      ? { kind: said.kind, target: said.target, since: isNumber(said.since) ? said.since : undefined }
      : undefined,
    carry: isNumber(carry) ? carry : undefined,
  };
}

/** The people who walk freely, as an answer of the server lists them. */
export function readRoamers(value: unknown): Roamer[] {
  return Array.isArray(value) ? value.flatMap(entry => readRoamer(entry) ?? []) : [];
}

/** What the presence says of walking freely; null from a server without it. */
export function readRoam(value: unknown): RoamView | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const { roamers, carry } = value as Record<string, unknown>;
  return { roamers: readRoamers(roamers), carry: carry === true };
}

import * as THREE from 'three';
import type { Bounds, Point, Round } from './wander';

/**
 * The garden round the office at New Year: a blanket of snow in soft waves
 * the building stands on, with a few firs at its corners, where people roll snowballs and build snowmen.
 * Pure numbers but for the blanket's mesh, so it is tested without a renderer.
 */

/** How thick the office's walls are: they stand outside the floors. */
export const WALL_THICKNESS = 0.22;
/** How far the snow lies beyond the walls' inner faces, and how round the blanket's corners are. */
export const GARDEN_WIDE = 2;
const CORNER = 1.7;
/** How far in from the blanket's edge its rim starts to hang down. */
const RIM = 0.7;
/** The snow lies this far under the floor. */
export const SNOW_LEVEL = -0.2;
/** A snowman keeps this far off the walls, the firs and other snowmen. */
const GAP = 0.06;

/** A fir in the garden: where, and how tall without its trunk. */
export interface GardenFir extends Point {
  tall: number;
}

export interface Garden {
  /** The floors of the building, inside the walls: the desks' and, while it is drawn, the lounge. */
  floors: Bounds[];
  /** The box all of them fit in. */
  around: Bounds;
  firs: GardenFir[];
}

/** The garden round these floors. */
export function gardenOf(floors: readonly Bounds[]): Garden {
  const around = {
    minX: Math.min(...floors.map(f => f.minX)),
    maxX: Math.max(...floors.map(f => f.maxX)),
    minZ: Math.min(...floors.map(f => f.minZ)),
    maxZ: Math.max(...floors.map(f => f.maxZ)),
  };
  const out = 1;
  const firs = [
    { x: around.minX - out, z: around.minZ - out, tall: 0.95 },
    { x: around.minX + 0.7, z: around.minZ - out, tall: 0.6 },
    { x: around.maxX + out, z: around.minZ - out, tall: 0.85 },
    { x: around.maxX + out, z: around.minZ + 0.8, tall: 0.55 },
    { x: around.minX - out, z: around.maxZ + out, tall: 0.9 },
    { x: around.minX - out, z: around.maxZ - 0.7, tall: 0.6 },
    { x: around.maxX + out, z: around.maxZ + out, tall: 0.5 },
  ];
  return { floors: [...floors], around, firs };
}

/** How far a point of the room is in from the edge of the snow; less than 0 beyond it. */
export function edgeOf(garden: Garden, point: Point): number {
  const { minX, maxX, minZ, maxZ } = garden.around;
  const qx = Math.abs(point.x - (minX + maxX) / 2) - ((maxX - minX) / 2 + GARDEN_WIDE - CORNER);
  const qz = Math.abs(point.z - (minZ + maxZ) / 2) - ((maxZ - minZ) / 2 + GARDEN_WIDE - CORNER);
  return CORNER - Math.hypot(Math.max(qx, 0), Math.max(qz, 0)) - Math.min(Math.max(qx, qz), 0);
}

/** How high the snow lies at a point of the garden: soft waves, hanging down at the rim. */
export function groundAt(garden: Garden, point: Point): number {
  const waves = Math.sin(point.x * 1.9 + 1) + Math.sin(point.z * 2.3) + Math.sin((point.x + point.z) * 1.3);
  const rim = Math.min(1, Math.max(0, 1 - edgeOf(garden, point) / RIM));
  return SNOW_LEVEL + 0.035 * waves - 0.36 * rim ** 2.4;
}

/** Whether a point is within `margin` of a floor, its walls included. */
export function isIndoors(garden: Garden, point: Point, margin = 0): boolean {
  const out = WALL_THICKNESS + margin;
  return garden.floors.some(f => point.x > f.minX - out && point.x < f.maxX + out && point.z > f.minZ - out && point.z < f.maxZ + out);
}

/**
 * Whether a ball of radius `r` can lie, or a snowman stand, at a point of the room: on the snow outside,
 * off the firs and off every snowman (`standing`). Not left of the desks' floor or behind it: the office
 * server keeps a snowman's place from that floor's back left corner, and none before it.
 */
export function canStand(garden: Garden, point: Point, r: number, standing: readonly Round[] = []): boolean {
  const desks = garden.floors[0];
  if (point.x < desks.minX || point.z < desks.minZ) return false;
  if (edgeOf(garden, point) < RIM * 0.5 + r || isIndoors(garden, point, r + GAP)) return false;
  if (garden.firs.some(fir => Math.hypot(fir.x - point.x, fir.z - point.z) < fir.tall * 0.36 + r)) return false;
  return standing.every(other => Math.hypot(other.x - point.x, other.z - point.z) >= other.r + r + GAP);
}

/**
 * Where a snowman the server keeps at `point` stands in the garden: there, or for one whose place is
 * indoors (an older app builds them on the office's floor, and the office grows) the nearest spot before
 * the front wall that is free of `standing`. The same on every computer.
 */
export function gardenSpot(garden: Garden, point: Point, r: number, standing: readonly Round[] = []): Point {
  if (canStand(garden, point, r)) return { x: point.x, z: point.z };
  const { around } = garden;
  const desks = garden.floors[0];
  const low = desks.minX + 0.4;
  const high = around.maxX;
  const wanted = Math.min(high, Math.max(low, point.x));
  const front = { x: wanted, z: around.maxZ + WALL_THICKNESS + r + 0.3 };
  for (let off = 0; off <= high - low; off += 0.1) {
    for (const side of off === 0 ? [0] : [-1, 1]) {
      const x = wanted + side * off;
      if (x < low || x > high) continue;
      for (const z of [front.z, front.z + 0.5]) if (canStand(garden, { x, z }, r, standing)) return { x, z };
    }
  }
  return front;
}

/** The blanket of snow, its corners in the room's coordinates. */
export function blanketGeometry(garden: Garden): THREE.BufferGeometry {
  const { minX, maxX, minZ, maxZ } = garden.around;
  const cx = (minX + maxX) / 2;
  const cz = (minZ + maxZ) / 2;
  const w = (maxX - minX) / 2 + GARDEN_WIDE;
  const d = (maxZ - minZ) / 2 + GARDEN_WIDE;
  const cuts = (size: number) => Math.min(110, Math.max(24, Math.ceil(size / 0.22)));
  const geometry = new THREE.PlaneGeometry(2, 2, cuts(w * 2), cuts(d * 2)).rotateX(-Math.PI / 2);
  const position = geometry.getAttribute('position');
  for (let i = 0; i < position.count; i += 1) {
    const x = position.getX(i) * w;
    const z = position.getZ(i) * d;
    // The square corners of the cloth are drawn in to round ones.
    const qx = Math.abs(x) - (w - CORNER);
    const qz = Math.abs(z) - (d - CORNER);
    const pull = qx > 0 && qz > 0 ? Math.max(qx, qz) / Math.hypot(qx, qz) : 1;
    const at = {
      x: cx + (pull < 1 ? Math.sign(x) * (w - CORNER + qx * pull) : x),
      z: cz + (pull < 1 ? Math.sign(z) * (d - CORNER + qz * pull) : z),
    };
    position.setXYZ(i, at.x, groundAt(garden, at), at.z);
  }
  geometry.computeVertexNormals();
  return geometry;
}

import * as THREE from 'three';
import type { Geometries, Materials } from './materials';
import { mesh } from './props';
import { BALL_MAX, BALL_MIN, MOST_BALLS } from './snowfall';

/**
 * The snowmen of the office: balls of snow people rolled on the floor among the desks, stacked up to
 * three high, with coal eyes, a carrot nose, a scarf and a hat if someone gave them those. The office
 * server keeps them while the office is dressed for New Year; places are on the desks' floor (`x` from
 * its left wall, `z` from its back wall), as an office thing's. Built facing +z, standing on the
 * origin.
 */

export const SNOW_PARTS = ['eyes', 'nose', 'scarf', 'hat'] as const;
export type SnowPart = typeof SNOW_PARTS[number];

export interface SnowBall {
  /** Its radius, metres. */
  r: number;
  /** Where it was rolled, on the desks' floor: the snow there is gone. */
  x: number;
  z: number;
}

export interface Snowman {
  id: number;
  /** Where it stands on the desks' floor. */
  x: number;
  z: number;
  /** One to three balls, the bottom first. */
  balls: SnowBall[];
  parts: SnowPart[];
  /** The person id of whoever rolled its bottom ball. */
  by: string;
}

/** What the user does with the snow, as the office server is asked it: with `onto` a ball goes on top of that snowman, and `plow` sends the plough out. */
export type SnowAction =
  | { action: 'roll'; x: number; z: number; r: number; onto?: number }
  | { action: 'move'; id: number; x: number; z: number }
  | { action: 'stack'; id: number; onto: number }
  | { action: 'decorate'; id: number; part: SnowPart; on: boolean }
  | { action: 'plow' };

/** A place a snowball was pushed over: the middle of the ball on the desks' floor and its radius in metres, and when in ms. */
export interface TrailPlace {
  x: number;
  z: number;
  r: number;
  at: number;
}

/**
 * When the snow plough was last sent out, in ms on the office server's clock (null for not yet), and by
 * whom; when before that, and where snowballs were pushed along lately, so the snow lies the same for
 * everyone, whenever they opened the room.
 */
export interface PlowCall {
  start: number | null;
  by: string | null;
  before: number | null;
  trail: TrailPlace[];
}

/** The view's plough, or null while nobody can send it out: no snow, or a server older than that. */
export function readPlow(value: unknown): PlowCall | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const { start, by, before, trail } = value as Record<string, unknown>;
  return {
    start: isNumber(start) ? start : null,
    by: typeof by === 'string' ? by : null,
    before: isNumber(before) ? before : null,
    trail: Array.isArray(trail) ? trail.flatMap(readTrail) : [],
  };
}

/** The server tells a place as `[x, z, radius]` in centimetres and the second it was pushed over. */
function readTrail(place: unknown): TrailPlace[] {
  if (!Array.isArray(place) || place.length < 4 || !place.slice(0, 4).every(isNumber)) return [];
  const [x, z, r, at] = place as number[];
  return [{ x: x / 100, z: z / 100, r: r / 100, at: at * 1000 }];
}

function isNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value);
}

export function isSnowPart(value: unknown): value is SnowPart {
  return typeof value === 'string' && (SNOW_PARTS as readonly string[]).includes(value);
}

function readBall(value: unknown): SnowBall | null {
  if (!value || typeof value !== 'object') return null;
  const { r, x, z } = value as Record<string, unknown>;
  if (!isNumber(r) || !isNumber(x) || !isNumber(z)) return null;
  return { r: Math.min(BALL_MAX, Math.max(BALL_MIN, r)), x, z };
}

/**
 * The view's snowmen as this version draws them, or null while the office server keeps none (a server
 * before snowmen, or no New Year): then there is nothing to build either.
 */
export function readSnowmen(value: unknown): Snowman[] | null {
  if (!Array.isArray(value)) return null;
  return value.flatMap(entry => {
    if (!entry || typeof entry !== 'object') return [];
    const { id, x, z, balls, parts, by } = entry as Record<string, unknown>;
    if (!isNumber(id) || !Number.isInteger(id) || id <= 0 || !isNumber(x) || !isNumber(z) || !Array.isArray(balls)) return [];
    const read = balls.map(readBall).filter((ball): ball is SnowBall => ball !== null).slice(0, MOST_BALLS);
    if (read.length === 0) return [];
    const kept = Array.isArray(parts) ? SNOW_PARTS.filter(part => parts.includes(part)) : [];
    return [{ id, x, z, balls: read, parts: kept, by: typeof by === 'string' ? by : '' }];
  });
}

/** A key that changes exactly when a snowman would be built differently. */
export function snowmanKey(snowman: Snowman): string {
  return `${snowman.balls.map(ball => ball.r.toFixed(3)).join(',')}|${snowman.parts.join(',')}`;
}

/** How high the middle of each ball is: the bottom one sunk a little in the snow, each one sitting in the one below. */
export function ballHeights(balls: readonly { r: number }[]): number[] {
  const heights: number[] = [];
  balls.forEach((ball, i) => {
    heights.push(i === 0 ? ball.r * 0.88 : heights[i - 1] + (balls[i - 1].r + ball.r) * 0.8);
  });
  return heights;
}

/** How tall a snowman of these balls stands, hat aside. */
export function snowmanHeight(balls: readonly { r: number }[]): number {
  const heights = ballHeights(balls);
  return balls.length === 0 ? 0 : heights[heights.length - 1] + balls[balls.length - 1].r;
}

/** Which way a snowman faces: the room's front, turned a little by its id so a row of them is not a parade. */
export function snowmanHeading(id: number): number {
  const turn = Math.sin(id * 12.9898) * 43758.5453;
  return (turn - Math.floor(turn) - 0.5) * 0.9;
}

/** One snowman, or one ball of snow, of `balls` (the bottom first) wearing `parts`. */
export function buildSnowman(
  balls: readonly { r: number }[],
  parts: readonly SnowPart[],
  materials: Materials,
  geometries: Geometries,
): THREE.Group {
  const group = new THREE.Group();
  const snow = materials.matte('#f6f9ff');
  const ball = geometries.get('snow:ball', () => new THREE.IcosahedronGeometry(1, 2));
  const heights = ballHeights(balls);
  balls.forEach((b, i) => {
    const part = mesh(ball, snow);
    part.scale.setScalar(b.r);
    part.position.y = heights[i];
    part.name = 'snowball';
    group.add(part);
  });
  if (balls.length === 0) return group;
  const head = balls[balls.length - 1].r;
  const top = heights[heights.length - 1];

  // Stick arms on the body: the middle ball of three, the bottom one of two.
  if (balls.length >= 2) {
    const body = balls.length === 3 ? 1 : 0;
    const r = balls[body].r;
    const wood = materials.matte('#6b4a2e');
    const stick = geometries.get('snow:stick', () => new THREE.CylinderGeometry(0.008, 0.011, 1, 6));
    for (const side of [-1, 1]) {
      const arm = mesh(stick, wood);
      const length = r * 1.5;
      arm.scale.y = length;
      arm.rotation.z = side * -1.05;
      arm.position.set(side * (r * 0.9 + length * 0.38), heights[body] + r * 0.25 + length * 0.2, 0);
      group.add(arm);
    }
  }

  if (parts.includes('eyes')) {
    const coal = materials.matte('#1b1d22');
    const eye = geometries.get('snow:eye', () => new THREE.SphereGeometry(1, 8, 6));
    for (const side of [-1, 1]) {
      const e = mesh(eye, coal, false);
      const across = 0.33 * side;
      const up = 0.28;
      e.scale.setScalar(Math.max(0.015, head * 0.13));
      e.position.set(Math.sin(across) * Math.cos(up) * head, top + Math.sin(up) * head, Math.cos(across) * Math.cos(up) * head);
      group.add(e);
    }
  }
  if (parts.includes('nose')) {
    const carrot = mesh(geometries.get('snow:nose', () => new THREE.ConeGeometry(1, 1, 10)), materials.matte('#f07f22'));
    carrot.scale.set(head * 0.13, head * 0.75, head * 0.13);
    carrot.rotation.x = Math.PI / 2;
    carrot.position.set(0, top + head * 0.02, head * 0.95 + head * 0.3);
    group.add(carrot);
  }
  if (parts.includes('scarf')) {
    const wool = materials.matte('#d23a3a');
    // Round the neck: between the head and the ball under it, or the bottom of a lone ball.
    const neckY = balls.length >= 2 ? top - head * 0.82 : top - head * 0.55;
    const neck = balls.length >= 2 ? Math.min(head, balls[balls.length - 2].r) * 0.72 : head * 0.84;
    const ring = mesh(geometries.get('snow:scarf', () => new THREE.TorusGeometry(1, 0.2, 8, 20)), wool);
    ring.scale.set(neck, neck, neck * 0.9);
    ring.rotation.x = Math.PI / 2;
    ring.position.y = neckY;
    group.add(ring);
    const tail = mesh(geometries.roundBox(0.06, 1, 0.025, 0.01), wool);
    tail.scale.y = head * 0.85;
    tail.position.set(neck * 0.45, neckY - head * 0.4, neck * 0.95);
    tail.rotation.z = 0.15;
    group.add(tail);
  }
  if (parts.includes('hat')) {
    const black = materials.matte('#202226');
    const hat = new THREE.Group();
    const brim = mesh(geometries.get('snow:brim', () => new THREE.CylinderGeometry(1, 1, 0.08, 20)), black);
    brim.scale.set(head * 0.78, head * 0.5, head * 0.78);
    hat.add(brim);
    const crown = mesh(geometries.get('snow:crown', () => new THREE.CylinderGeometry(0.92, 1, 1, 20)), black);
    crown.scale.set(head * 0.5, head * 0.7, head * 0.5);
    crown.position.y = head * 0.35;
    hat.add(crown);
    const band = mesh(geometries.get('snow:band', () => new THREE.CylinderGeometry(1.01, 1.01, 0.18, 20)), materials.matte('#c62f2f'), false);
    band.scale.set(head * 0.5, head * 0.7, head * 0.5);
    band.position.y = head * 0.08;
    hat.add(band);
    hat.position.y = top + head * 0.82;
    hat.rotation.z = 0.08;
    group.add(hat);
  }
  return group;
}

import { normalizeTurn, turnedFootprint, type Footprint } from './places';
import type { Bounds, Point } from './wander';

/**
 * The office's lounge: a floor beside the desks' floor, on its right (+x), from the back wall
 * forward, where the things bought for the office stand. It is drawn only while something stands in
 * it or the user is placing something. A place in it is `x` from the desks' floor's right edge and `z`
 * from the back wall, as the office server keeps it. Pure numbers, so it is tested without a renderer.
 */

/** The lounge's size: the office server's `MAX_ROOM_X` and `MAX_ROOM_Z`, the most a middle may reach. */
export const LOUNGE_WIDTH = 6.0;
export const LOUNGE_DEPTH = 6.4;
/**
 * The office server's limits for a place among the desks (`"floor": "office"`, see officeFloor.ts):
 * `x` from the desks' floor's left wall and `z` from its back wall.
 */
export const MAX_OFFICE_X = 40;
export const MAX_OFFICE_Z = 240;
/** Things keep this far off the lounge's walls. */
const WALL_GAP = 0.05;

/** Where a thing stands, in the lounge or with `floor` among the desks, and its turn about y. */
export interface RoomPlace {
  x: number;
  z: number;
  turn: number;
  /** `office` for a place among the desks; absent for the lounge. */
  floor?: 'office';
}

/** A window in the back wall: its middle along x, and whether it is the lounge's. */
export interface WallWindow {
  x: number;
  lounge: boolean;
}

/**
 * The windows of the back wall, numbered from the left: the desks' floor's, as many as its width
 * holds, then, while the lounge is drawn, the lounge's one in the middle of its back wall.
 */
export function windowsOf(floor: Bounds, lounge: boolean): WallWindow[] {
  const width = floor.maxX - floor.minX;
  const count = Math.max(1, Math.floor((width - 3) / 3.4));
  const spacing = (width - 2.6) / count;
  const windows: WallWindow[] = [];
  for (let i = 0; i < count; i += 1) windows.push({ x: floor.minX + 1.9 + spacing * (i + 0.5), lounge: false });
  if (lounge) windows.push({ x: floor.maxX + LOUNGE_WIDTH / 2, lounge: true });
  return windows;
}

/** Where a place of the lounge is in the room. */
export function loungePoint(floor: Bounds, place: Pick<RoomPlace, 'x' | 'z'>): Point {
  return { x: floor.maxX + place.x, z: floor.minZ + place.z };
}

/** The lounge in the room's own coordinates. */
export function loungeBounds(floor: Bounds): Bounds {
  return { minX: floor.maxX, maxX: floor.maxX + LOUNGE_WIDTH, minZ: floor.minZ, maxZ: floor.minZ + LOUNGE_DEPTH };
}

function between(value: number, low: number, high: number): number {
  // A thing too big for the lounge stands in the middle of where it could be.
  if (low > high) return (low + high) / 2;
  return Math.min(Math.max(value, low), high);
}

/**
 * The place a thing may stand at: its outline, turned, inside the lounge, its middle never past the
 * server's limits, in centimetres and thousandths of a radian as it is sent.
 */
export function clampRoomPlace(place: RoomPlace, footprint?: Footprint | null): RoomPlace {
  const turn = normalizeTurn(place.turn);
  const reach = footprint ? turnedFootprint(footprint, turn) : { minX: 0, maxX: 0, minZ: 0, maxZ: 0 };
  const x = between(Number.isFinite(place.x) ? place.x : LOUNGE_WIDTH / 2, WALL_GAP - reach.minX, LOUNGE_WIDTH - WALL_GAP - reach.maxX);
  const z = between(Number.isFinite(place.z) ? place.z : LOUNGE_DEPTH / 2, WALL_GAP - reach.minZ, LOUNGE_DEPTH - WALL_GAP - reach.maxZ);
  // Divided rather than multiplied back, so 4.77 is sent as 4.77 and not 4.7700000000000005.
  const round = (value: number, step: number, low: number, high: number) =>
    Math.min(Math.max(Math.round(value / step) / Math.round(1 / step), low), high) || 0;
  return {
    x: round(x, 0.01, 0, LOUNGE_WIDTH),
    z: round(z, 0.01, 0, LOUNGE_DEPTH),
    turn: round(turn, 0.001, -Math.PI, Math.PI),
  };
}

/**
 * A place the office server sent, or null when it is not one inside the lounge or among the desks (a
 * floor this version does not know included).
 */
export function readRoomPlace(value: unknown): RoomPlace | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const { x, z, turn, floor } = value as Record<string, unknown>;
  if (typeof x !== 'number' || typeof z !== 'number' || typeof turn !== 'number') return null;
  if (![x, z, turn].every(Number.isFinite)) return null;
  if (floor === 'office') {
    if (x < 0 || x > MAX_OFFICE_X || z < 0 || z > MAX_OFFICE_Z) return null;
    return { x, z, turn: normalizeTurn(turn), floor: 'office' };
  }
  if (floor !== undefined && floor !== null) return null;
  if (x < 0 || x > LOUNGE_WIDTH || z < 0 || z > LOUNGE_DEPTH) return null;
  return { x, z, turn: normalizeTurn(turn) };
}

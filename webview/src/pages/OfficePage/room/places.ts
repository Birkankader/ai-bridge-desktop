import { SEAT_WIDTH, SIDE_DEPTH } from './layout';

/**
 * Where the things on a person's desk stand once they arranged it themselves. Pure numbers in the
 * seat's own frame (the desk top's middle at the origin, `x` along the desk, `z` toward the person,
 * `turn` in radians about the vertical as three.js turns `rotation.y`), so they are tested without a
 * renderer. The office server keeps an arrangement as it is sent and only checks that every place is
 * inside the desk top (docs/desktop/OFFICE.md, `POST /v1/desk/arrange`).
 */

export interface DeskPlace {
  x: number;
  z: number;
  turn: number;
}

/** Per slot, where its thing stands; a slot it does not name stands in its standard place. */
export type DeskArrangement = Readonly<Record<string, DeskPlace>>;

/** How far a thing's middle may be from the middle of the desk top: the office server's limits. */
export const HALF_WIDTH = SEAT_WIDTH / 2;
export const HALF_DEPTH = SIDE_DEPTH / 2;
/** How far a thing's outline keeps from the edges of the desk top while it is moved. */
export const EDGE = 0.02;
/** One press of an arrow key, and one with Shift. */
export const STEP = 0.02;
export const BIG_STEP = 0.1;
/** One notch of the wheel, one press of Q or E, one click of a turn button: 15 degrees. */
export const TURN_STEP = Math.PI / 12;

/** A thing's outline seen from above, in its own frame before it is turned. */
export interface Footprint {
  minX: number;
  maxX: number;
  minZ: number;
  maxZ: number;
}

/** A turn in [-π, π]: the server takes nothing outside it. */
export function normalizeTurn(turn: number): number {
  if (!Number.isFinite(turn)) return 0;
  const full = Math.PI * 2;
  const turned = ((((turn + Math.PI) % full) + full) % full) - Math.PI;
  // -0 and a hair past the end read the same as 0 and π.
  return Object.is(turned, -0) ? 0 : turned;
}

/** Where a footprint reaches around its thing's middle once the thing is turned by `turn`. */
export function turnedFootprint(footprint: Footprint, turn: number): Footprint {
  const cos = Math.cos(turn);
  const sin = Math.sin(turn);
  let minX = Infinity;
  let maxX = -Infinity;
  let minZ = Infinity;
  let maxZ = -Infinity;
  for (const x of [footprint.minX, footprint.maxX]) {
    for (const z of [footprint.minZ, footprint.maxZ]) {
      // As three.js turns about y: x' = x cos + z sin, z' = -x sin + z cos.
      const tx = x * cos + z * sin;
      const tz = -x * sin + z * cos;
      minX = Math.min(minX, tx);
      maxX = Math.max(maxX, tx);
      minZ = Math.min(minZ, tz);
      maxZ = Math.max(maxZ, tz);
    }
  }
  return { minX, maxX, minZ, maxZ };
}

function between(value: number, low: number, high: number): number {
  // A thing too big for the desk stands in the middle of where it could be.
  if (low > high) return (low + high) / 2;
  return Math.min(Math.max(value, low), high);
}

/**
 * The place a thing may stand at: its outline, turned, inside the person's desk top with
 * {@link EDGE} to spare, and its middle never past the server's limits.
 */
export function clampPlace(place: DeskPlace, footprint?: Footprint | null): DeskPlace {
  const turn = normalizeTurn(place.turn);
  const reach = footprint ? turnedFootprint(footprint, turn) : { minX: 0, maxX: 0, minZ: 0, maxZ: 0 };
  const x = between(place.x, -HALF_WIDTH + EDGE - reach.minX, HALF_WIDTH - EDGE - reach.maxX);
  const z = between(place.z, -HALF_DEPTH + EDGE - reach.minZ, HALF_DEPTH - EDGE - reach.maxZ);
  return {
    x: between(Number.isFinite(x) ? x : 0, -HALF_WIDTH, HALF_WIDTH),
    z: between(Number.isFinite(z) ? z : 0, -HALF_DEPTH, HALF_DEPTH),
    turn,
  };
}

/** A place as it is sent: millimetres and thousandths of a radian, inside the server's limits. */
export function roundPlace(place: DeskPlace): DeskPlace {
  const round = (value: number, limit: number) =>
    Math.min(Math.max(Math.round(value * 1000) / 1000, -limit), limit) || 0;
  return {
    x: round(place.x, HALF_WIDTH),
    z: round(place.z, HALF_DEPTH),
    turn: round(normalizeTurn(place.turn), Math.PI),
  };
}

/** A place the server sent, or null when it is not one this app can stand a thing at. */
export function readPlace(value: unknown): DeskPlace | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const { x, z, turn } = value as Record<string, unknown>;
  const within = (n: unknown, limit: number): n is number =>
    typeof n === 'number' && Number.isFinite(n) && Math.abs(n) <= limit + 1e-9;
  if (!within(x, HALF_WIDTH) || !within(z, HALF_DEPTH) || !within(turn, Math.PI)) return null;
  return { x, z, turn };
}

/** A slot as the server names one: lower-case letters, digits and dots. */
const SLOT = /^[a-z][a-z0-9.]{0,47}$/;

/** The arrangement the server sent, only the slots with a good place; undefined while there is none. */
export function readArrangement(value: unknown): DeskArrangement | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
  const places: Record<string, DeskPlace> = {};
  for (const [slot, raw] of Object.entries(value)) {
    const place = SLOT.test(slot) ? readPlace(raw) : null;
    if (place) places[slot] = place;
  }
  return Object.keys(places).length > 0 ? places : undefined;
}

/** A key that changes exactly when the arrangement would put something elsewhere. */
export function arrangementKey(arrangement: DeskArrangement | undefined): string {
  if (!arrangement) return '';
  return Object.keys(arrangement).sort().map(slot => {
    const { x, z, turn } = roundPlace(arrangement[slot]);
    return `${slot}@${x},${z},${turn}`;
  }).join(';');
}

function samePlace(a: DeskPlace, b: DeskPlace): boolean {
  const left = roundPlace(a);
  const right = roundPlace(b);
  return left.x === right.x && left.z === right.z && left.turn === right.turn;
}

/**
 * What is sent for `places`: every slot whose thing stands away from its standard place, rounded.
 * A slot left where the app puts it is not named, so it follows the app's standard place.
 */
export function compactArrangement(
  places: Readonly<Record<string, DeskPlace>>,
  standard: Readonly<Record<string, DeskPlace>>,
): DeskArrangement {
  const out: Record<string, DeskPlace> = {};
  for (const slot of Object.keys(places).sort()) {
    const place = places[slot];
    const usual = standard[slot];
    if (!usual || !samePlace(place, usual)) out[slot] = roundPlace(place);
  }
  return out;
}

/** Whether two arrangements put everything in the same places. */
export function sameArrangement(a: DeskArrangement | undefined, b: DeskArrangement | undefined): boolean {
  return arrangementKey(a && Object.keys(a).length > 0 ? a : undefined)
    === arrangementKey(b && Object.keys(b).length > 0 ? b : undefined);
}

/** Whether `point` of the desk lies on the outline of a thing standing at `place`. */
export function onFootprint(point: { x: number; z: number }, place: DeskPlace, footprint: Footprint): boolean {
  const dx = point.x - place.x;
  const dz = point.z - place.z;
  const cos = Math.cos(place.turn);
  const sin = Math.sin(place.turn);
  // Back into the thing's own frame: the turn undone.
  const x = dx * cos - dz * sin;
  const z = dx * sin + dz * cos;
  return x >= footprint.minX && x <= footprint.maxX && z >= footprint.minZ && z <= footprint.maxZ;
}

/**
 * A direction on the floor in the room (`world`, from the camera) as one of the seat's own axes: the
 * one it is closest to, after the seat's turn `yaw` is undone. An arrow key so moves a thing along the
 * desk or toward its owner, whichever looks closest to the arrow on screen.
 */
export function seatDirection(world: { x: number; z: number }, yaw: number): { x: number; z: number } {
  const cos = Math.cos(yaw);
  const sin = Math.sin(yaw);
  const x = world.x * cos - world.z * sin;
  const z = world.x * sin + world.z * cos;
  if (x === 0 && z === 0) return { x: 0, z: 0 };
  return Math.abs(x) >= Math.abs(z) ? { x: Math.sign(x), z: 0 } : { x: 0, z: Math.sign(z) };
}

/**
 * Where everyone sits: long double-sided desks along the x axis, up to {@link PAIRS_PER_DESK} pairs of
 * seats each, in rows along z with an aisle between them. Pure numbers, so it is tested without a
 * renderer.
 */

/** Pairs of facing seats on one desk. Six pairs is twelve people, the reference's long table. */
export const PAIRS_PER_DESK = 6;
/** Width of one seat's part of the desk, along x. */
export const SEAT_WIDTH = 1.7;
/** Depth of one side of the desk, along z. */
export const SIDE_DEPTH = 0.8;
/** From one desk's middle to the next one's. */
export const ROW_GAP = 4.6;

export interface Seat {
  /** Index in the list of people. */
  index: number;
  desk: number;
  pair: number;
  /** `1` sits on the +z side facing -z, `-1` on the -z side facing +z. */
  side: 1 | -1;
  /** Middle of this seat's part of the desk. */
  x: number;
  /** Middle of the desk the seat belongs to. */
  deskZ: number;
}

export interface DeskSpan {
  desk: number;
  /** How many pairs the desk has. */
  pairs: number;
  minX: number;
  maxX: number;
  z: number;
}

export interface Layout {
  seats: Seat[];
  desks: DeskSpan[];
  /** The floor the room needs, walls excluded. */
  bounds: { minX: number; maxX: number; minZ: number; maxZ: number };
}

/** Seats for `count` people; an empty room still has one desk. */
export function layoutFor(count: number): Layout {
  const people = Math.max(count, 0);
  const seatsPerDesk = PAIRS_PER_DESK * 2;
  const deskCount = Math.max(1, Math.ceil(people / seatsPerDesk));
  const desks: DeskSpan[] = [];
  for (let desk = 0; desk < deskCount; desk += 1) {
    const onThisDesk = Math.min(seatsPerDesk, people - desk * seatsPerDesk);
    const pairs = Math.max(2, Math.ceil(Math.max(onThisDesk, 1) / 2));
    // Every desk starts at the same left end, so the rows line up as in an office.
    const width = pairs * SEAT_WIDTH;
    const fullWidth = Math.min(PAIRS_PER_DESK, Math.max(2, Math.ceil(Math.min(people, seatsPerDesk) / 2))) * SEAT_WIDTH;
    const minX = -fullWidth / 2;
    const z = (desk - (deskCount - 1) / 2) * ROW_GAP;
    desks.push({ desk, pairs, minX, maxX: minX + width, z });
  }
  const seats: Seat[] = [];
  for (let index = 0; index < people; index += 1) {
    const desk = Math.floor(index / seatsPerDesk);
    const onDesk = index % seatsPerDesk;
    const pair = Math.floor(onDesk / 2);
    const side: 1 | -1 = onDesk % 2 === 0 ? 1 : -1;
    const span = desks[desk];
    seats.push({ index, desk, pair, side, x: span.minX + (pair + 0.5) * SEAT_WIDTH, deskZ: span.z });
  }
  const minX = Math.min(...desks.map(d => d.minX));
  const maxX = Math.max(...desks.map(d => d.maxX));
  const minZ = desks[0].z - SIDE_DEPTH - 1.2;
  const maxZ = desks[desks.length - 1].z + SIDE_DEPTH + 1.2;
  return { seats, desks, bounds: { minX, maxX, minZ, maxZ } };
}

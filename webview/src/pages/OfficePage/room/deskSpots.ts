import { PLACES, type DeskItems } from './desk';
import { baseSlot, deskKeys, MAX_COPY } from './deskKeys';
import { splitColor } from './itemColors';
import { itemSlot, type DeskSlot } from './items';
import { clampPlace, EDGE, HALF_DEPTH, HALF_WIDTH, roundPlace, turnedFootprint, type DeskArrangement, type DeskPlace, type Footprint } from './places';

/**
 * More than one thing of a kind on a desk: the first stands in its slot (`plant`), each more in a copy
 * of the slot (`plant.2` up to `plant.9`), as the office server keeps them. A thing bought or put on
 * the desk goes into its slot while nothing bought stands there, in place of what everyone starts
 * with; otherwise into the first free copy, at a spot of the desk top no other thing stands on. With
 * no such spot it cannot go on the desk, and the shop does not sell it. Pure numbers but for the
 * outlines, which the room measures, so it is tested without a renderer.
 */

/** How far the outline of a new thing keeps from the outlines of the others. */
const SPACING = 0.01;
/** The search for a free spot goes in steps of this much. */
const SEARCH_STEP = 0.02;

/** Where a thing goes on a desk: the key of its slot, and its place; null for the slot's own place. */
export interface DeskSpot {
  slot: string;
  place: DeskPlace | null;
}

/** Where a thing with this outline at `place` covers the desk top. */
function coverOf(place: DeskPlace, footprint: Footprint): Footprint {
  const reach = turnedFootprint(footprint, place.turn);
  return { minX: place.x + reach.minX, maxX: place.x + reach.maxX, minZ: place.z + reach.minZ, maxZ: place.z + reach.maxZ };
}

function overlaps(a: Footprint, b: Footprint): boolean {
  return a.minX < b.maxX + SPACING && a.maxX > b.minX - SPACING && a.minZ < b.maxZ + SPACING && a.maxZ > b.minZ - SPACING;
}

/** The desk top's mats lie under things: a mat keeps off other mats only, and a thing off everything but mats. */
function isMat(slot: DeskSlot): boolean {
  return slot === 'mousepad';
}

/**
 * The free spot of the desk top nearest `wanted` for a thing with `footprint`, unturned, off `covers`;
 * ties go to the spot further back, then further left, so every computer picks the same. Null when
 * there is none.
 */
export function freeDeskPlace(footprint: Footprint, wanted: DeskPlace, covers: readonly Footprint[]): DeskPlace | null {
  let best: DeskPlace | null = null;
  let bestDistance = Infinity;
  const steps = (half: number) => Math.floor((2 * (half - EDGE)) / SEARCH_STEP);
  for (let i = 0; i <= steps(HALF_WIDTH); i += 1) {
    for (let j = 0; j <= steps(HALF_DEPTH); j += 1) {
      const place = clampPlace({ x: -HALF_WIDTH + EDGE + i * SEARCH_STEP, z: -HALF_DEPTH + EDGE + j * SEARCH_STEP, turn: 0 }, footprint);
      const cover = coverOf(place, footprint);
      // A thing larger than the desk top stands nowhere on it.
      const off = 1e-9 - EDGE;
      if (cover.minX < -HALF_WIDTH - off || cover.maxX > HALF_WIDTH + off || cover.minZ < -HALF_DEPTH - off || cover.maxZ > HALF_DEPTH + off) continue;
      if (covers.some(other => overlaps(cover, other))) continue;
      const distance = Math.hypot(place.x - wanted.x, place.z - wanted.z);
      if (distance > bestDistance + 1e-9) continue;
      if (best && Math.abs(distance - bestDistance) <= 1e-9 && (place.z > best.z || (place.z === best.z && place.x >= best.x))) continue;
      best = place;
      bestDistance = distance;
    }
  }
  return best ? roundPlace(best) : null;
}

/**
 * Where the item `item` goes on a desk holding `items` arranged as `arrangement` (see the module's
 * note); null when it cannot go on it. `footprint` measures a thing: an item by its id, the thing a
 * slot starts with for null (null when the slot starts empty). `copies` false is an office server
 * that keeps one thing a slot: the item then goes into its slot whatever stands there, as it always did.
 */
export function deskSpot(
  item: string,
  items: DeskItems | undefined,
  arrangement: DeskArrangement | undefined,
  footprint: (id: string | null, slot: DeskSlot) => Footprint | null,
  copies = true,
): DeskSpot | null {
  const slot = itemSlot(item);
  if (!slot) return null;
  const held = items?.[slot];
  // The slot's own place, in place of what stands there by itself or the thing being replaced.
  if (!copies || !held || itemSlot(held) !== slot) return { slot, place: null };
  let key: string | null = null;
  for (let n = 2; n <= MAX_COPY && !key; n += 1) {
    if (!items?.[`${slot}.${n}`]) key = `${slot}.${n}`;
  }
  const outline = footprint(item, slot);
  if (!key || !outline) return null;
  const mat = isMat(slot);
  const covers: Footprint[] = [];
  for (const other of deskKeys(items)) {
    const base = baseSlot(other)!;
    if (isMat(base) !== mat) continue;
    const id = items?.[other];
    const drawn = id && itemSlot(id) === base ? footprint(id, base) : other === base ? footprint(null, base) : null;
    if (!drawn) continue;
    covers.push(coverOf(arrangement?.[other] ?? PLACES[base], drawn));
  }
  const place = freeDeskPlace(outline, arrangement?.[slot] ?? PLACES[slot], covers);
  return place ? { slot: key, place } : null;
}

/** How many of an item the user has, the first and its copies, and how many of them stand on the desk, in any colour. */
export function deskCount(item: string, owned: readonly string[], copies: Readonly<Record<string, number>> | undefined, equipped: DeskItems): { owned: number; onDesk: number } {
  const slot = itemSlot(item);
  const onDesk = Object.entries(equipped).filter(([key, id]) => splitColor(id).item === item && slot !== null && baseSlot(key) === slot).length;
  return { owned: (owned.includes(item) ? 1 : 0) + Math.max(0, Math.floor(copies?.[item] ?? 0)), onDesk };
}

/** The key of the slot to take one of an item off the desk from: its last copy first, the slot itself last. */
export function takeOffKey(item: string, equipped: DeskItems): string | null {
  const slot = itemSlot(item);
  if (!slot) return null;
  const keys = deskKeys(equipped).filter(key => baseSlot(key) === slot && splitColor(equipped[key] ?? '').item === item);
  return keys.length > 0 ? keys[keys.length - 1] : null;
}

/**
 * The colour the shop shows an item in: of the one on the desk that Take off would take, which is also the
 * one a new colour paints; else the colour chosen for it (`wanted`). Null is its own look.
 */
export function shownColor(item: string, equipped: DeskItems, wanted: string | null): string | null {
  const key = takeOffKey(item, equipped);
  return key ? splitColor(equipped[key]).color : wanted;
}

import { DESK_SLOTS, itemSlot, type DeskSlot } from './items';

/**
 * The keys of the things on a desk: a slot of the desk (`plant`), or a copy of one (`plant.2` up to
 * `plant.9`) for a second thing of a kind and more, as the office server keeps them.
 */

/** The highest number of a copy: a desk holds at most nine things of a kind. */
export const MAX_COPY = 9;

/** The key of a thing on a desk: a slot, or a copy of one. */
export type DeskKey = string;

/** The slot a key of a desk names, its slot for a copy (`plant.2` is a plant); null for none of the desk's. */
export function baseSlot(key: string): DeskSlot | null {
  const [base, copy, ...rest] = key.split('.');
  if (rest.length > 0 || !(DESK_SLOTS as readonly string[]).includes(base)) return null;
  if (copy === undefined) return base as DeskSlot;
  return /^[2-9]$/.test(copy) && Number(copy) <= MAX_COPY ? base as DeskSlot : null;
}

/** Whether a key is a copy of a slot rather than the slot itself. */
export function isCopy(key: string): boolean {
  return key.includes('.') && baseSlot(key) !== null;
}

/**
 * The keys of a desk's things in the order they are built: each slot of the desk, then the copies of
 * the slots that hold the item of their kind, by slot and number. A copy of an item of another kind is
 * left out, as an item in the wrong slot is.
 */
export function deskKeys(items: Readonly<Record<string, string>> | undefined): DeskKey[] {
  const copies = Object.keys(items ?? {}).filter(key => isCopy(key) && itemSlot(items?.[key] ?? '') === baseSlot(key));
  return [...DESK_SLOTS, ...orderKeys(copies)];
}

/** Keys of a desk in the order of the desk's slots, each slot before its copies, the copies by number; none of the desk's left out. */
export function orderKeys(keys: Iterable<string>): DeskKey[] {
  return [...keys]
    .filter(key => baseSlot(key) !== null)
    .sort((a, b) => DESK_SLOTS.indexOf(baseSlot(a)!) - DESK_SLOTS.indexOf(baseSlot(b)!) || copyNumber(a) - copyNumber(b));
}

/** Which of its kind the thing of a key is on the desk: 1 for the slot, the copy's number for a copy. */
export function copyNumber(key: string): number {
  return isCopy(key) ? Number(key.split('.')[1]) : 1;
}


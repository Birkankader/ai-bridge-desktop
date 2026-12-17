import * as THREE from 'three';
import { footprintOf } from './desk';
import { buildItem, defaultPart, type DeskSlot, type ItemContext } from './items';
import { lookOf } from './look';
import { DAY, Geometries, Materials } from './materials';
import type { Footprint } from './places';
import { buildScreens, type Screens } from './props';

/**
 * The outline seen from above of a thing for a desk, to find it room on the user's desk before it is
 * bought: built once off the room and kept, as it is the same for everyone.
 */

const outlines = new Map<string, Footprint | null>();
let kit: { materials: Materials; geometries: Geometries; screens: Screens } | null = null;

/** The outline of the item `id`, or for null of what the slot starts with (null when it starts empty or the item is not drawn). */
export function deskOutline(id: string | null, slot: DeskSlot): Footprint | null {
  const key = id ?? `start:${slot}`;
  const known = outlines.get(key);
  if (known !== undefined) return known;
  kit ??= { materials: new Materials(), geometries: new Geometries(), screens: buildScreens() };
  const { materials } = kit;
  const owned: THREE.Material[] = [];
  const ctx: ItemContext = {
    palette: DAY,
    ...kit,
    look: lookOf('outline'),
    seed: 0,
    own: material => {
      owned.push(material);
      return materials.own(material);
    },
  };
  const part = id ? buildItem(id, ctx) : defaultPart(slot, ctx);
  const outline = part ? footprintOf(part.object) : null;
  for (const material of owned) materials.release(material);
  outlines.set(key, outline);
  return outline;
}

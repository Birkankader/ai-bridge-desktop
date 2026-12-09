import * as THREE from 'three';
import type { OfficeState } from '../officeTypes';
import { buildItem, defaultPart, DESK_SLOTS, itemSlot, type DeskSlot, type ItemContext, type Part } from './items';
import type { Look } from './look';
import type { Geometries, Materials, RoomPalette } from './materials';
import { DESK_HEIGHT, type Screens } from './props';

/**
 * One person's things on their part of the desk: what everyone starts with, and in each slot
 * where they put something from the office's shop, that instead. Built for side +1 (the person
 * at +z, facing -z) like the rest of the seat.
 */

/** Per slot, the item the person put there, as the office server sends `desk`. */
export type DeskItems = Readonly<Record<string, string>>;

export interface Desk {
  group: THREE.Group;
  setState(state: OfficeState): void;
  update(time: number): void;
  /** Lets go of the materials made for this desk only. */
  dispose(): void;
}

export interface DeskContext {
  palette: RoomPalette;
  materials: Materials;
  geometries: Geometries;
  screens: Screens;
}

/** Where each slot stands, x along the desk and z toward the person, and how it is turned. */
export const PLACES: Readonly<Record<DeskSlot, { x: number; z: number; turn: number }>> = {
  monitor: { x: 0, z: -0.2, turn: 0 },
  keyboard: { x: 0, z: 0.16, turn: 0 },
  mouse: { x: 0.3, z: 0.16, turn: 0 },
  mousepad: { x: 0.3, z: 0.16, turn: 0 },
  lamp: { x: 0.64, z: -0.2, turn: -0.6 },
  plant: { x: -0.68, z: -0.17, turn: 0 },
  drink: { x: 0.56, z: 0.15, turn: 0 },
  audio: { x: -0.47, z: -0.05, turn: 0 },
  deco: { x: 0.64, z: 0.0, turn: -0.5 },
  gadget: { x: -0.52, z: 0.18, turn: 0.4 },
};

/** How high a mouse and keyboard stand on a mat. */
const MAT_THICKNESS = 0.004;

/** A key that changes exactly when the desk would look different. */
export function deskKey(items: DeskItems | undefined): string {
  if (!items) return '';
  return DESK_SLOTS.map(slot => {
    const id = items[slot];
    return id && itemSlot(id) === slot ? `${slot}=${id}` : '';
  }).filter(Boolean).join(';');
}

export function buildDesk(look: Look, items: DeskItems | undefined, seed: number, context: DeskContext): Desk {
  const group = new THREE.Group();
  const owned: THREE.Material[] = [];
  const ctx: ItemContext = {
    ...context,
    look,
    seed,
    own: material => {
      owned.push(material);
      return context.materials.own(material);
    },
  };
  const parts = new Map<DeskSlot, Part>();
  for (const slot of DESK_SLOTS) {
    const id = items?.[slot];
    // An item this app cannot draw, or one in the wrong slot, leaves the slot as it was.
    const part = (id && itemSlot(id) === slot ? buildItem(id, ctx) : null) ?? defaultPart(slot, ctx);
    if (!part) continue;
    const place = PLACES[slot];
    part.object.position.set(place.x, DESK_HEIGHT, place.z);
    part.object.rotation.y = place.turn;
    group.add(part.object);
    parts.set(slot, part);
  }
  const mat = parts.get('mousepad');
  if (mat) {
    parts.get('mouse')?.object.position.setY(DESK_HEIGHT + MAT_THICKNESS);
    if (mat.wide) parts.get('keyboard')?.object.position.setY(DESK_HEIGHT + MAT_THICKNESS);
  }
  const screens = [...parts.values()].flatMap(part => part.screens ?? []);
  const moving = [...parts.values()].filter(part => part.update);
  const mug = [...parts.values()].find(part => part.mug);
  let state: OfficeState = 'idle';
  return {
    group,
    setState(next) {
      state = next;
      for (const unit of screens) {
        unit.mesh.material = next === 'working' ? unit.code : next === 'idle' ? context.screens.idle : context.screens.off;
      }
      // While around, the person holds their plain mug.
      if (mug) mug.object.visible = next !== 'idle';
    },
    update(time) {
      if (state === 'working') {
        for (const unit of screens) {
          if (unit.code.map) unit.code.map.offset.y = (unit.offset + time * 0.06) % 1;
        }
      }
      for (const part of moving) part.update?.(time);
    },
    dispose() {
      for (const material of owned) context.materials.release(material);
      owned.length = 0;
    },
  };
}

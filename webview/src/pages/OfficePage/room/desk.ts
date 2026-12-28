import * as THREE from 'three';
import type { OfficeState } from '../officeTypes';
import { baseSlot, deskKeys, type DeskKey } from './deskKeys';
import { buildItem, defaultPart, itemSlot, type DeskSlot, type ItemContext, type Part } from './items';
import type { Look } from './look';
import type { Geometries, Materials, RoomPalette } from './materials';
import { arrangementKey, onFootprint, type DeskArrangement, type DeskPlace, type Footprint } from './places';
import { DESK_HEIGHT, type Screens } from './props';

/**
 * One person's things on their part of the desk: what everyone starts with, and in each slot
 * where they put something from the office's shop, that instead; a second thing of a kind and more
 * in copies of the slot (`plant.2`, see deskKeys). Built for side +1 (the person at +z, facing -z)
 * like the rest of the seat.
 */

/** Per slot or copy of one, the item the person put there, as the office server sends `desk`. */
export type DeskItems = Readonly<Record<string, string>>;

export interface Desk {
  group: THREE.Group;
  /** The thing of every slot (and copy of one) that has one, a child of `group`. */
  readonly parts: ReadonlyMap<DeskKey, THREE.Object3D>;
  /** Where the thing of a slot stands now. */
  placeOf(slot: DeskKey): DeskPlace | null;
  /** The outline of a slot's thing seen from above, in its own frame before it is turned. */
  footprintOf(slot: DeskKey): Footprint | null;
  /** Moves the thing of a slot; whatever then stands on a mouse pad is lifted onto it. */
  setPlace(slot: DeskKey, place: DeskPlace): void;
  /** Puts every thing back where the desk was built with it. */
  restore(): void;
  /** While arranging, everything stands on the desk: the mug too, which its owner holds while around. */
  reveal(on: boolean): void;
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

/** How high a thing stands on a mat: the mouse, and on a desk mat the keyboard too. */
const MAT_THICKNESS = 0.004;

/** What someone put on their desk from the shop, each with its key and what is drawn; not what every desk has. */
export function boughtParts(desk: Pick<Desk, 'parts'>, items: DeskItems | undefined): { key: DeskKey; item: string; object: THREE.Object3D }[] {
  return [...desk.parts].flatMap(([key, object]) => {
    const item = items?.[key];
    return item && itemSlot(item) === baseSlot(key) ? [{ key, item, object }] : [];
  });
}

/** A key that changes exactly when the desk would look different: its things, or where they stand. */
export function deskKey(items: DeskItems | undefined, arrangement?: DeskArrangement): string {
  const things = items ? deskKeys(items).map(key => {
    const id = items[key];
    return id && itemSlot(id) === baseSlot(key) ? `${key}=${id}` : '';
  }).filter(Boolean).join(';') : '';
  const places = arrangementKey(arrangement);
  return places ? `${things}|${places}` : things;
}

/**
 * The outline of a thing seen from above, in its own frame. The desk sets the thing's own position
 * and turn to its place, so those are left out.
 */
export function footprintOf(object: THREE.Object3D): Footprint {
  const kept = object.position.clone();
  const turn = object.rotation.y;
  object.position.set(0, 0, 0);
  object.rotation.y = 0;
  object.updateMatrixWorld(true);
  const box = new THREE.Box3().setFromObject(object);
  object.position.copy(kept);
  object.rotation.y = turn;
  object.updateMatrixWorld(true);
  if (box.isEmpty()) return { minX: 0, maxX: 0, minZ: 0, maxZ: 0 };
  return { minX: box.min.x, maxX: box.max.x, minZ: box.min.z, maxZ: box.max.z };
}

/**
 * Builds the desk with each thing in its slot's standard place ({@link PLACES}), or where the person
 * put it (`arrangement`, already read with `readArrangement`); a copy stands in its slot's standard place
 * until it has one of its own. A thing whose middle stands on a mouse pad is lifted onto it: at the
 * standard places that is the mouse, and on a desk mat the keyboard too.
 */
export function buildDesk(
  look: Look,
  items: DeskItems | undefined,
  seed: number,
  context: DeskContext,
  arrangement?: DeskArrangement,
): Desk {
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
  const parts = new Map<DeskKey, Part>();
  const objects = new Map<DeskKey, THREE.Object3D>();
  const footprints = new Map<DeskKey, Footprint>();
  const built = new Map<DeskKey, DeskPlace>();
  const places = new Map<DeskKey, DeskPlace>();
  const isMat = (key: DeskKey) => baseSlot(key) === 'mousepad';
  for (const key of deskKeys(items)) {
    const slot: DeskSlot = baseSlot(key)!;
    const id = items?.[key];
    // An item this app cannot draw, or one in the wrong slot, leaves the slot as it was; a copy has
    // nothing of its own to start with.
    const part = (id && itemSlot(id) === slot ? buildItem(id, ctx) : null) ?? (key === slot ? defaultPart(slot, ctx) : null);
    if (!part) continue;
    footprints.set(key, footprintOf(part.object));
    const place = arrangement?.[key] ?? PLACES[slot];
    built.set(key, place);
    places.set(key, place);
    part.object.position.set(place.x, DESK_HEIGHT, place.z);
    part.object.rotation.y = place.turn;
    group.add(part.object);
    parts.set(key, part);
    objects.set(key, part.object);
  }
  /** Lifts onto a mat whatever has its middle on it; the mats themselves lie on the desk. */
  const settle = () => {
    const mats = [...objects.keys()].filter(isMat).flatMap(key => {
      const place = places.get(key);
      const pad = footprints.get(key);
      return place && pad ? [{ place, pad }] : [];
    });
    for (const [key, object] of objects) {
      if (isMat(key)) continue;
      const place = places.get(key);
      const lifted = !!place && mats.some(mat => onFootprint(place, mat.place, mat.pad));
      object.position.setY(DESK_HEIGHT + (lifted ? MAT_THICKNESS : 0));
    }
  };
  settle();
  const put = (slot: DeskKey, place: DeskPlace) => {
    const object = objects.get(slot);
    if (!object) return;
    places.set(slot, place);
    object.position.x = place.x;
    object.position.z = place.z;
    object.rotation.y = place.turn;
  };
  const screens = [...parts.values()].flatMap(part => part.screens ?? []);
  const moving = [...parts.values()].filter(part => part.update);
  const mug = [...parts.values()].find(part => part.mug);
  let state: OfficeState = 'idle';
  let revealed = false;
  return {
    group,
    parts: objects,
    placeOf: slot => places.get(slot) ?? null,
    footprintOf: slot => footprints.get(slot) ?? null,
    setPlace(slot, place) {
      put(slot, place);
      settle();
    },
    restore() {
      for (const [slot, place] of built) put(slot, place);
      settle();
    },
    reveal(on) {
      revealed = on;
      if (mug) mug.object.visible = revealed || state !== 'idle';
    },
    setState(next) {
      state = next;
      for (const unit of screens) {
        unit.mesh.material = next === 'working' ? unit.code : next === 'idle' ? context.screens.idle : context.screens.off;
      }
      // While around, the person holds their plain mug.
      if (mug) mug.object.visible = revealed || next !== 'idle';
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

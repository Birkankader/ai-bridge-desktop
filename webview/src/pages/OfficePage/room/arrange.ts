import * as THREE from 'three';
import { PLACES, type Desk } from './desk';
import { baseSlot, isCopy, orderKeys, type DeskKey } from './deskKeys';
import {
  clampPlace,
  compactArrangement,
  seatDirection,
  TURN_STEP,
  type DeskArrangement,
  type DeskPlace,
} from './places';
import { DESK_HEIGHT } from './props';

/**
 * Arranging one's own desk: the things on it are dragged along the desk top with the mouse (or a
 * finger), turned with the wheel over them, and moved, turned and chosen from the page through
 * {@link ArrangeHandle} (the keys and buttons of the Arrange panel). The places live here until the
 * page reads them with `arrangement()`; nothing is sent from here. Every place is in the seat's own
 * frame, so a desk on the far side of a table, turned by π, works the same way.
 */

/** What the page hears while the desk is arranged. */
export interface ArrangeListener {
  /** Arranging began, or the desk was built again: the slots whose thing stands on it. */
  start?(slots: DeskKey[], arrangement: DeskArrangement): void;
  /** The thing chosen to move, or null. */
  select?(slot: DeskKey | null): void;
  /** Something moved, turned or went back to its standard place. */
  change?(arrangement: DeskArrangement): void;
  /** Arranging ended on its own: the desk is gone from the room. */
  end?(): void;
}

/** What the page asks of the desk being arranged. */
export interface ArrangeHandle {
  /** The slots whose thing stands on the desk, in the order of the desk's slots. */
  slots(): DeskKey[];
  select(slot: DeskKey | null): void;
  /** Moves a thing by `right` and `up` as the screen shows them, in desk units. */
  move(slot: DeskKey, right: number, up: number): void;
  /** Turns a thing by `by` radians; a positive turn is anticlockwise seen from above. */
  turn(slot: DeskKey, by: number): void;
  /** Every thing back in its standard place. */
  reset(): void;
  /** Where the things stand now: only the slots away from their standard place, rounded. */
  arrangement(): DeskArrangement;
}

export interface ArrangeOptions {
  /** The canvas the room is drawn on. */
  element: HTMLElement;
  camera: THREE.Camera;
  /** The seat's own frame: its desk top's middle at the origin, the person at +z. */
  frame: THREE.Object3D;
  desk: Desk;
  /** The arrangement the desk was built with, for the slots that have no thing on the desk now. */
  saved?: DeskArrangement;
  listener: ArrangeListener;
  /** Asks the room for a frame. */
  redraw: () => void;
}

const HOVER_COLOR = '#ffffff';
const SELECTED_COLOR = '#ffcf4d';
/** How far a highlight reaches past a thing's outline. */
const RING_PAD = 0.03;
/** Above the desk and a mat on it, so a highlight is not hidden under the mat. */
const RING_LIFT = 0.007;
/** How much wheel turns a thing by one step: one notch of a mouse wheel. */
const WHEEL_NOTCH = 60;

/** A highlight around a thing: a flat ring on the desk top, turned and stretched with it. */
class Ring {
  readonly holder = new THREE.Group();
  private readonly mesh: THREE.Mesh<THREE.RingGeometry, THREE.MeshBasicMaterial>;

  constructor(geometry: THREE.RingGeometry, color: string, opacity: number) {
    const material = new THREE.MeshBasicMaterial({ color, transparent: true, opacity, depthWrite: false });
    this.mesh = new THREE.Mesh(geometry, material);
    this.mesh.rotation.x = -Math.PI / 2;
    this.mesh.renderOrder = 2;
    this.holder.add(this.mesh);
    this.holder.visible = false;
  }

  show(desk: Desk, slot: DeskKey | null): void {
    const place = slot ? desk.placeOf(slot) : null;
    const outline = slot ? desk.footprintOf(slot) : null;
    if (!place || !outline) {
      this.holder.visible = false;
      return;
    }
    this.holder.visible = true;
    this.holder.position.set(place.x, DESK_HEIGHT + RING_LIFT, place.z);
    this.holder.rotation.y = place.turn;
    this.mesh.position.set((outline.minX + outline.maxX) / 2, 0, (outline.minZ + outline.maxZ) / 2);
    // Turned flat, the ring's own y is the desk's z.
    this.mesh.scale.set(
      Math.max(0.04, (outline.maxX - outline.minX) / 2 + RING_PAD),
      Math.max(0.04, (outline.maxZ - outline.minZ) / 2 + RING_PAD),
      1,
    );
  }

  dispose(): void {
    this.holder.removeFromParent();
    this.mesh.material.dispose();
  }
}

export class DeskArranger implements ArrangeHandle {
  private readonly element: HTMLElement;
  private readonly camera: THREE.Camera;
  private readonly listener: ArrangeListener;
  private readonly redraw: () => void;
  private frame: THREE.Object3D;
  private desk: Desk;
  /** Where each thing on the desk stands while arranging. */
  private readonly places = new Map<DeskKey, DeskPlace>();
  /** Saved places of slots with nothing on the desk now; kept as they are unless reset. */
  private kept: Record<string, DeskPlace> = {};
  private selected: DeskKey | null = null;
  private hovered: DeskKey | null = null;
  private drag: { slot: DeskKey; pointer: number; dx: number; dz: number } | null = null;
  private wheel = 0;
  private readonly raycaster = new THREE.Raycaster();
  private readonly plane = new THREE.Plane(new THREE.Vector3(0, 1, 0), -DESK_HEIGHT);
  private readonly ringGeometry = new THREE.RingGeometry(0.86, 1, 48);
  private readonly hoverRing = new Ring(this.ringGeometry, HOVER_COLOR, 0.65);
  private readonly selectedRing = new Ring(this.ringGeometry, SELECTED_COLOR, 0.95);
  private disposed = false;

  constructor(options: ArrangeOptions) {
    this.element = options.element;
    this.camera = options.camera;
    this.listener = options.listener;
    this.redraw = options.redraw;
    this.frame = options.frame;
    this.desk = options.desk;
    for (const [slot, place] of Object.entries(options.saved ?? {})) {
      if (!this.desk.parts.has(slot)) this.kept[slot] = place;
    }
    this.take(options.frame, options.desk);
    this.element.addEventListener('pointerdown', this.onPointerDown);
    this.element.addEventListener('pointermove', this.onPointerMove);
    this.element.addEventListener('pointerup', this.onPointerUp);
    this.element.addEventListener('pointercancel', this.onPointerUp);
    this.element.addEventListener('pointerleave', this.onPointerLeave);
    this.element.addEventListener('wheel', this.onWheel, { passive: false });
    this.element.style.cursor = 'default';
    this.listener.start?.(this.slots(), this.arrangement());
  }

  /** The desk was built again (someone came or left, the palette changed): carry on on the new one. */
  attach(frame: THREE.Object3D, desk: Desk): void {
    if (this.disposed) return;
    // The old desk is already disposed; only its places are carried over. A copy taken off is gone with
    // its place, as on the office server.
    for (const [slot, place] of this.places) {
      if (!desk.parts.has(slot) && !isCopy(slot)) this.kept[slot] = place;
    }
    this.drag = null;
    this.take(frame, desk);
    if (this.selected && !desk.parts.has(this.selected)) this.choose(null);
    if (this.hovered && !desk.parts.has(this.hovered)) this.hovered = null;
    this.highlight();
    this.listener.start?.(this.slots(), this.arrangement());
  }

  private take(frame: THREE.Object3D, desk: Desk): void {
    const before = new Map(this.places);
    this.frame = frame;
    this.desk = desk;
    this.places.clear();
    for (const slot of desk.parts.keys()) {
      const place = before.get(slot) ?? desk.placeOf(slot);
      if (!place) continue;
      this.places.set(slot, place);
      delete this.kept[slot];
      desk.setPlace(slot, place);
    }
    desk.reveal(true);
    frame.add(this.hoverRing.holder, this.selectedRing.holder);
    this.highlight();
  }

  slots(): DeskKey[] {
    return orderKeys(this.places.keys());
  }

  select(slot: DeskKey | null): void {
    if (this.disposed) return;
    this.choose(slot && this.places.has(slot) ? slot : null);
  }

  move(slot: DeskKey, right: number, up: number): void {
    const place = this.places.get(slot);
    if (!place || this.disposed) return;
    const { right: across, up: away } = this.screenAxes();
    this.put(slot, {
      x: place.x + across.x * right + away.x * up,
      z: place.z + across.z * right + away.z * up,
      turn: place.turn,
    });
  }

  turn(slot: DeskKey, by: number): void {
    const place = this.places.get(slot);
    if (!place || this.disposed) return;
    this.put(slot, { ...place, turn: place.turn + by });
  }

  reset(): void {
    if (this.disposed) return;
    this.kept = {};
    // A copy has no standard place of its own: it stays where it stands.
    for (const slot of this.places.keys()) {
      const base = baseSlot(slot);
      if (base && !isCopy(slot)) this.place(slot, PLACES[base]);
    }
    this.changed();
  }

  arrangement(): DeskArrangement {
    const current = Object.fromEntries(this.places) as Record<string, DeskPlace>;
    return { ...compactArrangement(this.kept, {}), ...compactArrangement(current, PLACES) };
  }

  /** Stops listening and puts the desk back as it was built; the page reads nothing more. */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.element.removeEventListener('pointerdown', this.onPointerDown);
    this.element.removeEventListener('pointermove', this.onPointerMove);
    this.element.removeEventListener('pointerup', this.onPointerUp);
    this.element.removeEventListener('pointercancel', this.onPointerUp);
    this.element.removeEventListener('pointerleave', this.onPointerLeave);
    this.element.removeEventListener('wheel', this.onWheel);
    this.element.style.cursor = '';
    if (this.drag && this.element.hasPointerCapture?.(this.drag.pointer)) {
      this.element.releasePointerCapture(this.drag.pointer);
    }
    this.drag = null;
    this.desk.restore();
    this.desk.reveal(false);
    this.hoverRing.dispose();
    this.selectedRing.dispose();
    this.ringGeometry.dispose();
    this.redraw();
  }

  // --- the pointer ----------------------------------------------------------------------------

  private readonly onPointerDown = (event: PointerEvent) => {
    if (event.button !== 0) return;
    const slot = this.thingAt(event);
    this.choose(slot);
    if (!slot) return;
    const point = this.deskPoint();
    const place = this.places.get(slot);
    if (!point || !place) return;
    event.preventDefault();
    this.drag = { slot, pointer: event.pointerId, dx: place.x - point.x, dz: place.z - point.z };
    this.element.setPointerCapture?.(event.pointerId);
    this.element.style.cursor = 'grabbing';
  };

  private readonly onPointerMove = (event: PointerEvent) => {
    const drag = this.drag;
    if (drag && event.pointerId === drag.pointer) {
      this.aim(event);
      const point = this.deskPoint();
      const place = this.places.get(drag.slot);
      if (point && place) this.put(drag.slot, { x: point.x + drag.dx, z: point.z + drag.dz, turn: place.turn });
      return;
    }
    const slot = this.thingAt(event);
    if (slot !== this.hovered) {
      this.hovered = slot;
      this.highlight();
    }
    this.element.style.cursor = slot ? 'grab' : 'default';
  };

  private readonly onPointerUp = (event: PointerEvent) => {
    if (!this.drag || event.pointerId !== this.drag.pointer) return;
    if (this.element.hasPointerCapture?.(event.pointerId)) this.element.releasePointerCapture(event.pointerId);
    this.drag = null;
    this.element.style.cursor = this.hovered ? 'grab' : 'default';
  };

  private readonly onPointerLeave = () => {
    if (this.drag || !this.hovered) return;
    this.hovered = null;
    this.highlight();
  };

  /** The wheel over a thing turns it, one step a notch; it never zooms while arranging. */
  private readonly onWheel = (event: WheelEvent) => {
    event.preventDefault();
    const slot = this.drag?.slot ?? this.thingAt(event);
    if (!slot) {
      this.wheel = 0;
      return;
    }
    if (slot !== this.selected) this.choose(slot);
    this.wheel += event.deltaMode === 1 ? event.deltaY * 40 : event.deltaY;
    while (Math.abs(this.wheel) >= WHEEL_NOTCH) {
      const down = this.wheel > 0;
      this.wheel += down ? -WHEEL_NOTCH : WHEEL_NOTCH;
      // Down turns clockwise seen from above, as a screw turns in.
      this.turn(slot, down ? -TURN_STEP : TURN_STEP);
    }
  };

  // --- helpers ----------------------------------------------------------------------------------

  private aim(event: { clientX: number; clientY: number }): void {
    const rect = this.element.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return;
    const pointer = new THREE.Vector2(
      ((event.clientX - rect.left) / rect.width) * 2 - 1,
      -((event.clientY - rect.top) / rect.height) * 2 + 1,
    );
    this.raycaster.setFromCamera(pointer, this.camera);
  }

  /** The thing under the pointer: the nearest one drawn. */
  private thingAt(event: { clientX: number; clientY: number }): DeskKey | null {
    this.aim(event);
    // A thing moved since the last frame was drawn has not been carried into its world matrix yet.
    this.frame.updateMatrixWorld(true);
    const owners = new Map<THREE.Object3D, DeskKey>();
    for (const [slot, object] of this.desk.parts) owners.set(object, slot);
    for (const hit of this.raycaster.intersectObjects([...this.desk.parts.values()], true)) {
      let object: THREE.Object3D | null = hit.object;
      let shown = true;
      while (object && !owners.has(object)) {
        shown &&= object.visible;
        object = object.parent;
      }
      if (object && shown && object.visible) return owners.get(object) ?? null;
    }
    return null;
  }

  /** Where the last aimed ray meets the desk top, in the seat's frame. */
  private deskPoint(): { x: number; z: number } | null {
    this.frame.updateMatrixWorld(true);
    const inverse = this.frame.matrixWorld.clone().invert();
    const ray = this.raycaster.ray.clone().applyMatrix4(inverse);
    const point = ray.intersectPlane(this.plane, new THREE.Vector3());
    return point ? { x: point.x, z: point.z } : null;
  }

  /** Screen right and screen up, each as the seat's axis it looks closest to on the desk. */
  private screenAxes(): { right: { x: number; z: number }; up: { x: number; z: number } } {
    this.camera.updateMatrixWorld();
    const right = new THREE.Vector3().setFromMatrixColumn(this.camera.matrixWorld, 0);
    // Away from the viewer along the floor is up on the screen.
    const away = new THREE.Vector3().setFromMatrixColumn(this.camera.matrixWorld, 2).negate();
    const yaw = new THREE.Euler().setFromQuaternion(this.frame.getWorldQuaternion(new THREE.Quaternion()), 'YXZ').y;
    return { right: seatDirection({ x: right.x, z: right.z }, yaw), up: seatDirection({ x: away.x, z: away.z }, yaw) };
  }

  /** Moves a thing as the user asked, kept on the desk top, and tells the page. */
  private put(slot: DeskKey, wanted: DeskPlace): void {
    this.place(slot, clampPlace(wanted, this.desk.footprintOf(slot)));
    this.changed();
  }

  private place(slot: DeskKey, place: DeskPlace): void {
    this.places.set(slot, place);
    this.desk.setPlace(slot, place);
  }

  private changed(): void {
    this.highlight();
    this.listener.change?.(this.arrangement());
  }

  private choose(slot: DeskKey | null): void {
    if (slot === this.selected) return;
    this.selected = slot;
    this.highlight();
    this.listener.select?.(slot);
  }

  private highlight(): void {
    this.selectedRing.show(this.desk, this.selected);
    this.hoverRing.show(this.desk, this.hovered && this.hovered !== this.selected ? this.hovered : null);
    this.redraw();
  }
}

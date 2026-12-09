import * as THREE from 'three';
import { afterEach, describe, expect, it, vi, type Mock } from 'vitest';
import { DeskArranger } from '../room/arrange';
import { footprintOf, PLACES, type Desk } from '../room/desk';
import type { DeskSlot } from '../room/items';
import { HALF_DEPTH, HALF_WIDTH, TURN_STEP, type DeskPlace } from '../room/places';
import { DESK_HEIGHT } from '../room/props';

/**
 * The arranger without WebGL: a camera looking at the room as the page does, a seat's frame, and a desk
 * of boxes with the same surface the real desk has. Pointer events are made by hand over a canvas
 * stand-in of 400 by 300.
 */

const WIDTH = 400;
const HEIGHT = 300;

const SIZES: Partial<Record<DeskSlot, [number, number]>> = {
  monitor: [0.5, 0.1],
  keyboard: [0.4, 0.14],
  mouse: [0.06, 0.1],
};

interface Rig {
  element: HTMLElement;
  camera: THREE.OrthographicCamera;
  frame: THREE.Group;
  desk: Desk;
  arranger: DeskArranger;
  listener: { start: Mock; select: Mock; change: Mock; end: Mock };
  /** Where a point on the desk top, in the seat's frame, shows on the screen. */
  screenOf: (x: number, z: number) => { clientX: number; clientY: number };
}

function rig(yaw = 0, saved?: Record<string, DeskPlace>): Rig {
  const camera = new THREE.OrthographicCamera(-1.4, 1.4, 1.05, -1.05, 0.1, 100);
  camera.position.set(1, 1.15, 1.25).normalize().multiplyScalar(10).add(new THREE.Vector3(0, 0.7, 0));
  camera.lookAt(0, 0.7, 0);
  camera.updateMatrixWorld();
  const frame = new THREE.Group();
  frame.rotation.y = yaw;
  frame.updateMatrixWorld(true);
  const desk = fakeDesk(frame);

  const element = document.createElement('div');
  element.getBoundingClientRect = () => ({
    left: 0, top: 0, width: WIDTH, height: HEIGHT, right: WIDTH, bottom: HEIGHT, x: 0, y: 0, toJSON: () => ({}),
  });
  const listener = {
    start: vi.fn(),
    select: vi.fn(),
    change: vi.fn(),
    end: vi.fn(),
  };
  const arranger = new DeskArranger({ element, camera, frame, desk, saved, listener, redraw: vi.fn() });
  const screenOf = (x: number, z: number) => {
    const point = new THREE.Vector3(x, DESK_HEIGHT, z).applyMatrix4(frame.matrixWorld).project(camera);
    return { clientX: ((point.x + 1) / 2) * WIDTH, clientY: ((1 - point.y) / 2) * HEIGHT };
  };
  return { element, camera, frame, desk, arranger, listener, screenOf };
}

/** A desk of boxes in `frame`, each thing in its standard place, as `buildDesk` makes one. */
function fakeDesk(frame: THREE.Object3D): Desk {
  const group = new THREE.Group();
  frame.add(group);
  const parts = new Map<DeskSlot, THREE.Object3D>();
  const places = new Map<DeskSlot, DeskPlace>();
  const built = new Map<DeskSlot, DeskPlace>();
  for (const [slot, [width, depth]] of Object.entries(SIZES) as Array<[DeskSlot, [number, number]]>) {
    const object = new THREE.Group();
    const box = new THREE.Mesh(new THREE.BoxGeometry(width, 0.08, depth), new THREE.MeshBasicMaterial());
    box.position.y = 0.04;
    object.add(box);
    group.add(object);
    parts.set(slot, object);
    const place = PLACES[slot];
    places.set(slot, place);
    built.set(slot, place);
    object.position.set(place.x, DESK_HEIGHT, place.z);
    object.rotation.y = place.turn;
  }
  const footprints = new Map([...parts].map(([slot, object]) => [slot, footprintOf(object)]));
  const put = (slot: DeskSlot, place: DeskPlace) => {
    const object = parts.get(slot);
    if (!object) return;
    places.set(slot, place);
    object.position.x = place.x;
    object.position.z = place.z;
    object.rotation.y = place.turn;
  };
  return {
    group,
    parts,
    placeOf: slot => places.get(slot) ?? null,
    footprintOf: slot => footprints.get(slot) ?? null,
    setPlace: put,
    restore: () => built.forEach((place, slot) => put(slot, place)),
    reveal: vi.fn(),
    setState: vi.fn(),
    update: vi.fn(),
    dispose: vi.fn(),
  };
}

function pointer(type: string, at: { clientX: number; clientY: number }, extra: Record<string, unknown> = {}): Event {
  const event = new MouseEvent(type, { ...at, button: 0, bubbles: true, cancelable: true });
  Object.assign(event, { pointerId: 1 }, extra);
  return event;
}

function drag(r: Rig, from: { x: number; z: number }, to: { x: number; z: number }): void {
  r.element.dispatchEvent(pointer('pointerdown', r.screenOf(from.x, from.z)));
  r.element.dispatchEvent(pointer('pointermove', r.screenOf(to.x, to.z)));
  r.element.dispatchEvent(pointer('pointerup', r.screenOf(to.x, to.z)));
}

let current: Rig | null = null;
afterEach(() => {
  current?.arranger.dispose();
  current = null;
});

describe('DeskArranger', () => {
  it('starts with the things on the desk, in the order of the desk, and nothing moved', () => {
    const r = (current = rig());
    expect(r.arranger.slots()).toEqual(['monitor', 'keyboard', 'mouse']);
    expect(r.arranger.arrangement()).toEqual({});
    expect(r.listener.start).toHaveBeenCalledWith(['monitor', 'keyboard', 'mouse'], {});
    expect(r.desk.reveal).toHaveBeenCalledWith(true);
  });

  it('drags a thing along the desk top by the same distance the pointer went', () => {
    const r = (current = rig());
    // The pointer takes hold of the mouse a little off its middle, and the middle keeps that offset.
    drag(r, { x: PLACES.mouse.x + 0.01, z: PLACES.mouse.z }, { x: 0.5, z: -0.1 });
    expect(r.listener.select).toHaveBeenCalledWith('mouse');
    const place = r.desk.placeOf('mouse');
    expect(place?.x).toBeCloseTo(0.49, 2);
    expect(place?.z).toBeCloseTo(-0.1, 2);
    expect(r.arranger.arrangement().mouse).toMatchObject({ x: 0.49, z: -0.1 });
    expect(r.listener.change).toHaveBeenCalled();
  });

  it('drags the same way at a seat on the far side of the desk, turned by π', () => {
    const r = (current = rig(Math.PI));
    drag(r, PLACES.keyboard, { x: -0.2, z: 0.05 });
    const place = r.desk.placeOf('keyboard');
    expect(place?.x).toBeCloseTo(-0.2, 2);
    expect(place?.z).toBeCloseTo(0.05, 2);
  });

  it('keeps a dragged thing inside the desk top whatever the pointer does', () => {
    const r = (current = rig());
    r.element.dispatchEvent(pointer('pointerdown', r.screenOf(PLACES.keyboard.x, PLACES.keyboard.z)));
    for (const [x, z] of [[4, 4], [-4, -4], [4, -4], [-4, 4]]) {
      r.element.dispatchEvent(pointer('pointermove', r.screenOf(x, z)));
      const place = r.desk.placeOf('keyboard') as DeskPlace;
      const fit = r.desk.footprintOf('keyboard');
      expect(Math.abs(place.x)).toBeLessThanOrEqual(HALF_WIDTH);
      expect(Math.abs(place.z)).toBeLessThanOrEqual(HALF_DEPTH);
      expect(place.x + (fit?.maxX ?? 0)).toBeLessThanOrEqual(HALF_WIDTH);
      expect(place.x + (fit?.minX ?? 0)).toBeGreaterThanOrEqual(-HALF_WIDTH);
      expect(place.z + (fit?.maxZ ?? 0)).toBeLessThanOrEqual(HALF_DEPTH);
      expect(place.z + (fit?.minZ ?? 0)).toBeGreaterThanOrEqual(-HALF_DEPTH);
    }
  });

  it('moves nothing when the pointer goes down on the bare desk, and chooses nothing', () => {
    const r = (current = rig());
    r.element.dispatchEvent(pointer('pointerdown', r.screenOf(-0.7, 0.3)));
    r.element.dispatchEvent(pointer('pointermove', r.screenOf(0.2, 0.3)));
    expect(r.arranger.arrangement()).toEqual({});
    expect(r.listener.change).not.toHaveBeenCalled();
  });

  it('turns the chosen thing a step a notch of the wheel, and never lets the page scroll', () => {
    const r = (current = rig());
    r.arranger.select('monitor');
    const wheel = (deltaY: number) => {
      const event = new WheelEvent('wheel', { ...r.screenOf(PLACES.monitor.x, PLACES.monitor.z), deltaY, cancelable: true, bubbles: true });
      r.element.dispatchEvent(event);
      return event;
    };
    expect(wheel(-60).defaultPrevented).toBe(true);
    expect(r.desk.placeOf('monitor')?.turn).toBeCloseTo(TURN_STEP);
    wheel(120);
    expect(r.desk.placeOf('monitor')?.turn).toBeCloseTo(-TURN_STEP);
    // Small deltas add up to a notch.
    wheel(30);
    wheel(30);
    expect(r.desk.placeOf('monitor')?.turn).toBeCloseTo(-2 * TURN_STEP);
    // Over bare desk the wheel turns nothing but is still kept from the page.
    const bare = new WheelEvent('wheel', { ...r.screenOf(-0.7, 0.3), deltaY: 200, cancelable: true });
    r.element.dispatchEvent(bare);
    expect(bare.defaultPrevented).toBe(true);
    expect(r.desk.placeOf('monitor')?.turn).toBeCloseTo(-2 * TURN_STEP);
  });

  it('moves and turns from the page as the screen shows it, and keeps them on the desk', () => {
    const r = (current = rig());
    const before = r.desk.placeOf('keyboard') as DeskPlace;
    r.arranger.move('keyboard', 0.1, 0);
    const right = r.desk.placeOf('keyboard') as DeskPlace;
    const a = r.screenOf(before.x, before.z);
    const b = r.screenOf(right.x, right.z);
    expect(b.clientX).toBeGreaterThan(a.clientX);
    r.arranger.move('keyboard', 0, 0.1);
    const up = r.desk.placeOf('keyboard') as DeskPlace;
    expect(r.screenOf(up.x, up.z).clientY).toBeLessThan(b.clientY);
    r.arranger.turn('keyboard', Math.PI * 3);
    expect(Math.abs((r.desk.placeOf('keyboard') as DeskPlace).turn)).toBeLessThanOrEqual(Math.PI);
    for (let i = 0; i < 40; i += 1) r.arranger.move('keyboard', 0.1, 0.1);
    const edge = r.desk.placeOf('keyboard') as DeskPlace;
    expect(Math.abs(edge.x)).toBeLessThanOrEqual(HALF_WIDTH);
    expect(Math.abs(edge.z)).toBeLessThanOrEqual(HALF_DEPTH);
  });

  it('moves to the right of the screen at the seat across the desk too', () => {
    const r = (current = rig(Math.PI));
    const before = r.desk.placeOf('monitor') as DeskPlace;
    r.arranger.move('monitor', 0.05, 0);
    const after = r.desk.placeOf('monitor') as DeskPlace;
    expect(r.screenOf(after.x, after.z).clientX).toBeGreaterThan(r.screenOf(before.x, before.z).clientX);
  });

  it('goes back to the standard places, and says only what stands elsewhere', () => {
    const r = (current = rig());
    r.arranger.move('mouse', 0.1, 0);
    r.arranger.turn('monitor', 0.3);
    expect(Object.keys(r.arranger.arrangement()).sort()).toEqual(['monitor', 'mouse']);
    r.arranger.reset();
    expect(r.arranger.arrangement()).toEqual({});
    expect(r.desk.placeOf('mouse')).toEqual(PLACES.mouse);
  });

  it('keeps a saved place of a thing that is not on the desk now, until reset', () => {
    const saved = { lamp: { x: 0.5, z: 0, turn: 1 } };
    const r = (current = rig(0, saved));
    expect(r.arranger.slots()).not.toContain('lamp');
    expect(r.arranger.arrangement()).toEqual(saved);
    r.arranger.reset();
    expect(r.arranger.arrangement()).toEqual({});
  });

  it('chooses only a thing that stands on the desk', () => {
    const r = (current = rig());
    r.arranger.select('plant');
    expect(r.listener.select).not.toHaveBeenCalled();
    r.arranger.select('mouse');
    r.arranger.select('mouse');
    expect(r.listener.select).toHaveBeenCalledTimes(1);
    r.arranger.select(null);
    expect(r.listener.select).toHaveBeenLastCalledWith(null);
  });

  it('puts the desk back as it was built when it stops, and then does nothing', () => {
    const r = (current = rig());
    r.arranger.move('mouse', 0.1, 0.05);
    r.arranger.dispose();
    expect(r.desk.placeOf('mouse')).toEqual(PLACES.mouse);
    expect(r.desk.reveal).toHaveBeenLastCalledWith(false);
    const calls = r.listener.change.mock.calls.length;
    drag(r, PLACES.mouse, { x: 0, z: 0 });
    r.arranger.move('mouse', 0.1, 0);
    expect(r.listener.change.mock.calls.length).toBe(calls);
  });

  it('rings the thing under the pointer and the chosen one, never both on one thing', () => {
    const r = (current = rig());
    const [hover, chosen] = r.frame.children.filter(child => child !== r.desk.group);
    expect([hover.visible, chosen.visible]).toEqual([false, false]);
    r.element.dispatchEvent(pointer('pointermove', r.screenOf(PLACES.keyboard.x, PLACES.keyboard.z)));
    expect(hover.visible).toBe(true);
    expect(hover.position.x).toBeCloseTo(PLACES.keyboard.x);
    expect(hover.position.z).toBeCloseTo(PLACES.keyboard.z);
    expect(r.element.style.cursor).toBe('grab');
    r.arranger.select('keyboard');
    expect(chosen.visible).toBe(true);
    expect(hover.visible).toBe(false);
    // The ring follows its thing.
    r.arranger.move('keyboard', 0.1, 0);
    expect(chosen.position.x).toBeCloseTo((r.desk.placeOf('keyboard') as DeskPlace).x);
    r.element.dispatchEvent(pointer('pointermove', r.screenOf(-0.7, 0.3)));
    expect(r.element.style.cursor).toBe('default');
    r.arranger.select(null);
    expect(chosen.visible).toBe(false);
  });

  it('carries every place over to the desk when it is built again', () => {
    const r = (current = rig(0, { lamp: { x: 0.5, z: 0, turn: 1 } }));
    r.arranger.move('mouse', -0.1, 0);
    r.arranger.select('mouse');
    const moved = r.desk.placeOf('mouse');
    const frame = new THREE.Group();
    const rebuilt = fakeDesk(frame);
    r.arranger.attach(frame, rebuilt);
    expect(rebuilt.placeOf('mouse')).toEqual(moved);
    expect(rebuilt.reveal).toHaveBeenCalledWith(true);
    expect(frame.children.filter(child => child !== rebuilt.group)).toHaveLength(2);
    expect(r.arranger.arrangement()).toEqual({ lamp: { x: 0.5, z: 0, turn: 1 }, mouse: expect.any(Object) });
    expect(r.listener.start).toHaveBeenLastCalledWith(['monitor', 'keyboard', 'mouse'], r.arranger.arrangement());
    // Stopping puts the new desk back as it was built.
    r.arranger.dispose();
    expect(rebuilt.placeOf('mouse')).toEqual(PLACES.mouse);
  });
});

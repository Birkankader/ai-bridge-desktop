import * as THREE from 'three';
import { DESK_GOODS } from './goods';
import { coatOf, colorsOf, splitColor } from './itemColors';
import { make } from './kit';
import { leopardSpots } from './leopard';
import type { Look } from './look';
import type { Geometries, Materials, RoomPalette } from './materials';
import { buildModel } from './models';
import { buildPlant, mesh, seeded, type Screens } from './props';

/**
 * Everything that can stand on a desk: what every desk has to begin with, and what the office's
 * shop sells (the ids of the office server's `catalog.json`). Each is built with its foot on the
 * desk top at the origin, facing +z, toward the person of a seat built for side +1; the desk puts
 * it in its slot's place. Original low-poly shapes in the room's clay look.
 */

export const DESK_SLOTS = [
  'monitor', 'keyboard', 'mouse', 'mousepad', 'lamp', 'plant', 'drink', 'audio', 'deco', 'gadget',
] as const;
export type DeskSlot = typeof DESK_SLOTS[number];

export interface ItemContext {
  palette: RoomPalette;
  materials: Materials;
  geometries: Geometries;
  screens: Screens;
  look: Look;
  seed: number;
  /** Drawn on its own (the shop's picture), not on a desk: a pair stands close together. */
  alone?: boolean;
  /** Of a thing that comes in colours, the one it is in; absent for its own look. */
  color?: string | null;
  /** A material of this desk only, released when the desk is built again. */
  own<T extends THREE.Material>(material: T): T;
}

/** One screen of a monitor or laptop: lines of code while working, a calm picture, or off. */
export interface ScreenUnit {
  mesh: THREE.Mesh<THREE.PlaneGeometry, THREE.Material>;
  code: THREE.MeshBasicMaterial;
  offset: number;
}

export interface Part {
  object: THREE.Object3D;
  screens?: ScreenUnit[];
  /** Moves what moves (colours, blobs, a clock), `time` in seconds. */
  update?(time: number): void;
  /** The plain mug: the person takes it in hand while around, so the desk hides it then. */
  mug?: boolean;
  /** A mat under the keyboard as well as the mouse. */
  wide?: boolean;
}

type Builder = (ctx: ItemContext) => Part;

const SCREEN_W = 0.56;
const SCREEN_H = 0.34;

function screen(ctx: ItemContext, width: number, height: number, index = 0, tint = '#ffffff'): ScreenUnit {
  const map = ctx.screens.code.clone();
  map.needsUpdate = true;
  map.repeat.set(1, 0.5 * (height / SCREEN_H) * (SCREEN_W / width));
  const offset = ((ctx.seed + index * 31) % 97) / 97;
  map.offset.y = offset;
  const code = ctx.own(new THREE.MeshBasicMaterial({ map, color: tint }));
  const plane = new THREE.Mesh<THREE.PlaneGeometry, THREE.Material>(
    ctx.geometries.get(`screen:${width}:${height}`, () => new THREE.PlaneGeometry(width, height)),
    code,
  );
  return { mesh: plane, code, offset };
}

/** A flat monitor on a stand: `lift` is the stand's height under the screen. */
function flatMonitor(ctx: ItemContext, width: number, height: number, index = 0, lift = 0.22): { group: THREE.Group; unit: ScreenUnit } {
  const { materials: m, geometries: g } = ctx;
  const group = new THREE.Group();
  const body = m.matte('#2b2f36');
  const stand = mesh(g.box(0.05, lift, 0.05), body);
  stand.position.y = lift / 2;
  group.add(stand);
  const base = mesh(g.roundBox(0.24, 0.02, 0.16, 0.01), body);
  base.position.y = 0.01;
  group.add(base);
  const frame = mesh(g.roundBox(width + 0.04, height + 0.04, 0.035, 0.012), body);
  frame.position.y = lift + height / 2;
  group.add(frame);
  const unit = screen(ctx, width, height, index);
  unit.mesh.position.set(0, frame.position.y, 0.019);
  group.add(unit.mesh);
  return { group, unit };
}

function monitors(placed: { group: THREE.Group; unit: ScreenUnit }[], places: [number, number, number][]): Part {
  const object = new THREE.Group();
  placed.forEach(({ group }, i) => {
    const [x, z, turn] = places[i];
    group.position.set(x, 0, z);
    group.rotation.y = turn;
    object.add(group);
  });
  return { object, screens: placed.map(p => p.unit) };
}

/** A colour that walks around the colour wheel: RGB gear. */
function cycle(material: THREE.MeshBasicMaterial, time: number, offset: number, lightness = 0.58): void {
  material.color.setHSL(((time * 0.12 + offset) % 1 + 1) % 1, 0.85, lightness);
}

function glowing(ctx: ItemContext, color: string): THREE.MeshBasicMaterial {
  return ctx.own(new THREE.MeshBasicMaterial({ color }));
}

/** Matte in daylight, lit at night: lamp shades and bulbs. */
function lampLight(ctx: ItemContext, day: string, night: string): THREE.Material {
  return ctx.palette.night ? ctx.materials.glow(night) : ctx.materials.matte(day);
}

function cylinder(g: Geometries, top: number, bottom: number, height: number, segments = 12): THREE.CylinderGeometry {
  return g.get(`cyl:${top}:${bottom}:${height}:${segments}`, () => new THREE.CylinderGeometry(top, bottom, height, segments));
}

function sphere(g: Geometries, radius: number, w = 12, h = 10): THREE.SphereGeometry {
  return g.get(`sph:${radius}:${w}:${h}`, () => new THREE.SphereGeometry(radius, w, h));
}

function capsule(g: Geometries, radius: number, length: number): THREE.CapsuleGeometry {
  return g.get(`cap:${radius}:${length}`, () => new THREE.CapsuleGeometry(radius, length, 4, 10));
}

function at<T extends THREE.Object3D>(object: T, x: number, y: number, z: number): T {
  object.position.set(x, y, z);
  return object;
}

// --- what every desk starts with ----------------------------------------------------------------

function basicMonitor(ctx: ItemContext): Part {
  return monitors([flatMonitor(ctx, SCREEN_W, SCREEN_H)], [[0, 0, 0]]);
}

function basicKeyboard({ materials: m, geometries: g, palette }: ItemContext): Part {
  const object = new THREE.Group();
  const board = mesh(g.roundBox(0.38, 0.025, 0.13, 0.01), m.matte(palette.night ? '#3a3f4a' : '#f3f1ec'));
  board.position.y = 0.0125;
  object.add(board);
  const rows = mesh(g.box(0.34, 0.008, 0.1), m.matte(palette.night ? '#545b69' : '#dedad2'));
  rows.position.y = 0.028;
  object.add(rows);
  return { object };
}

function basicMouse({ materials: m, geometries: g, palette }: ItemContext): Part {
  const mouse = mesh(g.get('mouse', () => new THREE.CapsuleGeometry(0.03, 0.03, 4, 8)), m.matte(palette.night ? '#3a3f4a' : '#f3f1ec'));
  mouse.rotation.x = Math.PI / 2;
  mouse.scale.set(1, 1, 0.5);
  mouse.position.y = 0.015;
  return { object: mouse };
}

function basicLamp(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const body = m.matte('#f1ece3');
  object.add(at(mesh(g.get('lampBase', () => new THREE.CylinderGeometry(0.06, 0.07, 0.025, 14)), body), 0, 0.012, 0));
  object.add(at(mesh(g.get('lampArm', () => new THREE.CylinderGeometry(0.01, 0.01, 0.34, 6)), body), 0, 0.17, 0));
  const shade = mesh(g.get('lampShade', () => new THREE.ConeGeometry(0.08, 0.09, 14, 1, true)), lampLight(ctx, '#f1ece3', '#ffe2a8'));
  shade.position.set(0, 0.34, 0.05);
  shade.rotation.x = 0.5;
  object.add(shade);
  return { object };
}

function bookStack({ materials: m, geometries: g, seed }: ItemContext): Part {
  const object = new THREE.Group();
  const random = seeded(seed + 1);
  const colors = ['#e0625c', '#86b8e8', '#f4d36e', '#93d3b4', '#c6aaf0', '#424a57'];
  const count = 2 + Math.floor(random() * 2);
  for (let i = 0; i < count; i += 1) {
    const book = mesh(g.roundBox(0.2, 0.035, 0.14, 0.006), m.matte(colors[Math.floor(random() * colors.length)]));
    book.position.y = 0.018 + i * 0.036;
    book.rotation.y = (random() - 0.5) * 0.5;
    object.add(book);
  }
  return { object };
}

function basicPlant({ materials, geometries, seed }: ItemContext): Part {
  return { object: buildPlant(seed, 1, materials, geometries) };
}

function plainMug({ materials: m, geometries: g, look }: ItemContext): Part {
  const object = new THREE.Group();
  const color = m.matte(look.mug);
  object.add(at(mesh(g.get('mug', () => new THREE.CylinderGeometry(0.055, 0.05, 0.11, 14)), color), 0, 0.055, 0));
  object.add(at(mesh(g.get('mugHandle', () => new THREE.TorusGeometry(0.03, 0.01, 6, 12)), color), 0.06, 0.055, 0));
  return { object, mug: true };
}

/** What a slot shows while nothing bought stands in it; null leaves it empty. */
export function defaultPart(slot: DeskSlot, ctx: ItemContext): Part | null {
  switch (slot) {
    case 'monitor': return basicMonitor(ctx);
    case 'keyboard': return basicKeyboard(ctx);
    case 'mouse': return basicMouse(ctx);
    case 'lamp':
      if (ctx.look.deskThing === 'lamp') return basicLamp(ctx);
      return ctx.look.deskThing === 'books' ? bookStack(ctx) : null;
    case 'plant': return ctx.look.plant ? basicPlant(ctx) : null;
    case 'drink': return plainMug(ctx);
    default: return null;
  }
}

// --- monitors -----------------------------------------------------------------------------------

function retroMonitor(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const beige = m.matte('#e4dccb');
  object.add(at(mesh(g.roundBox(0.3, 0.03, 0.26, 0.01), beige), 0, 0.015, -0.06));
  object.add(at(mesh(g.roundBox(0.46, 0.4, 0.4, 0.05), beige), 0, 0.23, -0.07));
  object.add(at(mesh(g.roundBox(0.38, 0.3, 0.02, 0.02), m.matte('#cfc6b3')), 0, 0.25, 0.13));
  const unit = screen(ctx, 0.32, 0.24, 0, '#8dffa8');
  unit.mesh.position.set(0, 0.25, 0.141);
  object.add(unit.mesh);
  object.add(at(mesh(g.box(0.08, 0.012, 0.01), m.matte('#5a5446')), 0.13, 0.07, 0.131));
  return { object, screens: [unit] };
}

function wideMonitor(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const body = m.matte('#2b2f36');
  object.add(at(mesh(g.roundBox(0.5, 0.02, 0.15, 0.01), body), 0, 0.01, 0));
  object.add(at(mesh(g.box(0.06, 0.2, 0.04), body), 0, 0.1, -0.02));
  const frame = mesh(g.roundBox(0.96, 0.37, 0.035, 0.014), body);
  frame.position.y = 0.2 + 0.185;
  object.add(frame);
  const unit = screen(ctx, 0.92, 0.33);
  unit.mesh.position.set(0, frame.position.y, 0.019);
  object.add(unit.mesh);
  return { object, screens: [unit] };
}

function dualMonitor(ctx: ItemContext): Part {
  return monitors(
    [flatMonitor(ctx, 0.48, 0.3, 0), flatMonitor(ctx, 0.48, 0.3, 1)],
    [[-0.27, 0.02, 0.2], [0.27, 0.02, -0.2]],
  );
}

function verticalMonitor(ctx: ItemContext): Part {
  return monitors(
    [flatMonitor(ctx, 0.5, 0.31, 0), flatMonitor(ctx, 0.29, 0.48, 1, 0.12)],
    [[-0.17, 0, 0.12], [0.33, 0.04, -0.3]],
  );
}

function tripleMonitor(ctx: ItemContext): Part {
  return monitors(
    [flatMonitor(ctx, 0.4, 0.25, 0), flatMonitor(ctx, 0.4, 0.25, 1), flatMonitor(ctx, 0.4, 0.25, 2)],
    [[-0.43, 0.1, 0.45], [0, 0, 0], [0.43, 0.1, -0.45]],
  );
}

// --- keyboards ----------------------------------------------------------------------------------

/** A board with four rows of keys, `keys` one material or one per row. */
function keyboard(ctx: ItemContext, board: string, keys: THREE.Material | THREE.Material[], height = 0.035): THREE.Group {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  object.add(at(mesh(g.roundBox(0.4, height, 0.14, 0.01), m.matte(board)), 0, height / 2, 0));
  for (let i = 0; i < 4; i += 1) {
    const row = mesh(g.box(0.36, 0.014, 0.024), Array.isArray(keys) ? keys[i] : keys);
    row.position.set(0, height + 0.007 - i * 0.002, -0.045 + i * 0.03);
    object.add(row);
  }
  return object;
}

function mechanicalKeyboard(ctx: ItemContext): Part {
  const m = ctx.materials;
  const object = keyboard(ctx, '#2b2f36', m.matte('#e8e4da'));
  const key = ctx.geometries.box(0.03, 0.016, 0.025);
  object.add(at(mesh(key, m.matte('#e0625c')), -0.165, 0.044, -0.045));
  object.add(at(mesh(ctx.geometries.box(0.05, 0.016, 0.025), m.matte('#f0a660')), 0.155, 0.04, 0.015));
  return { object };
}

function rgbKeyboard(ctx: ItemContext): Part {
  const rows = [0, 1, 2, 3].map(() => glowing(ctx, '#ff5fa2'));
  const object = keyboard(ctx, '#1b1d22', rows);
  const under = glowing(ctx, '#5ff2ff');
  object.add(at(mesh(ctx.geometries.box(0.43, 0.006, 0.17), under, false), 0, 0.003, 0));
  return {
    object,
    update(time) {
      rows.forEach((row, i) => cycle(row, time, i * 0.08));
      cycle(under, time, 0.5, 0.5);
    },
  };
}

function splitKeyboard(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  for (const side of [-1, 1]) {
    const half = new THREE.Group();
    half.add(at(mesh(g.roundBox(0.18, 0.03, 0.13, 0.01), m.matte('#d9d4ca')), 0, 0.015, 0));
    half.add(at(mesh(g.box(0.16, 0.01, 0.1), m.matte('#5fb3b3')), 0, 0.034, 0));
    half.position.x = side * 0.115;
    half.rotation.y = -side * 0.2;
    object.add(half);
  }
  return { object };
}

function retroKeyboard(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const body = new THREE.Group();
  body.add(at(mesh(g.roundBox(0.43, 0.05, 0.17, 0.012), m.matte('#d8cfbd')), 0, 0.025, 0));
  const cream = m.matte('#efe8da');
  const grey = m.matte('#a89f8c');
  for (let i = 0; i < 4; i += 1) {
    body.add(at(mesh(g.box(0.3, 0.018, 0.026), cream), -0.03, 0.058, -0.05 + i * 0.032));
    body.add(at(mesh(g.box(0.05, 0.018, 0.026), grey), 0.16, 0.058, -0.05 + i * 0.032));
  }
  body.add(at(mesh(g.box(0.18, 0.016, 0.024), cream), -0.03, 0.056, 0.078));
  // Tilted toward the person, its front edge lifted off the desk.
  body.rotation.x = 0.08;
  body.position.y = 0.008;
  object.add(body);
  return { object };
}

// --- mice and mats ------------------------------------------------------------------------------

function gamingMouse(ctx: ItemContext): Part {
  const object = new THREE.Group();
  const shell = mesh(capsule(ctx.geometries, 0.034, 0.04), ctx.materials.matte('#1b1d22'));
  shell.rotation.x = Math.PI / 2;
  shell.scale.set(1, 1, 0.55);
  shell.position.y = 0.018;
  object.add(shell);
  const strip = glowing(ctx, '#5ff2ff');
  object.add(at(mesh(ctx.geometries.box(0.008, 0.004, 0.07), strip, false), 0, 0.037, 0));
  object.add(at(mesh(ctx.geometries.box(0.072, 0.004, 0.012), strip, false), 0, 0.006, 0.05));
  return { object, update: time => cycle(strip, time, 0.25) };
}

function verticalMouse({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  // A flattened mouse rolled onto its side, so the hand holds it like a handshake.
  const roll = at(new THREE.Group(), 0, 0.03, 0);
  roll.rotation.z = 1;
  const body = mesh(capsule(g, 0.032, 0.05), m.matte('#596173'));
  body.rotation.x = Math.PI / 2;
  body.scale.set(1, 1, 0.6);
  roll.add(body);
  object.add(roll);
  object.add(at(mesh(g.roundBox(0.075, 0.006, 0.11, 0.003), m.matte('#3b4252')), 0, 0.003, 0));
  return { object };
}

function trackball({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  object.add(at(mesh(g.roundBox(0.1, 0.035, 0.13, 0.02), m.matte('#2f343c')), 0, 0.0175, 0));
  object.add(at(mesh(sphere(g, 0.032, 14, 12), m.shiny('#e0625c')), 0, 0.042, -0.012));
  object.add(at(mesh(g.box(0.035, 0.008, 0.03), m.matte('#545b69')), -0.025, 0.038, 0.045));
  object.add(at(mesh(g.box(0.035, 0.008, 0.03), m.matte('#545b69')), 0.025, 0.038, 0.045));
  return { object };
}

function smallPad({ materials: m, geometries: g }: ItemContext): Part {
  return { object: at(mesh(g.roundBox(0.22, 0.004, 0.18, 0.002), m.matte('#4c7be8'), false), 0, 0.002, 0) };
}

/** The leopard mouse pad, a little larger than the plain one so its spots show, in one of its colours. */
function leopardPad({ materials: m, geometries: g, color }: ItemContext): Part {
  const width = 0.26;
  const depth = 0.22;
  const coat = coatOf('mousepad.leopard', color);
  // Every pad has the same spots, whatever its colour: a new colour is not a new pad.
  let spots: ReturnType<typeof leopardSpots> | undefined;
  const cut = () => (spots ??= leopardSpots(width, depth, 5));
  const object = new THREE.Group();
  object.add(at(mesh(g.roundBox(width, 0.003, depth, 0.0015), m.matte(coat.ground), false), 0, 0.0015, 0));
  object.add(at(mesh(g.get('leopardHearts', () => cut().hearts), m.matte(coat.heart), false), 0, 0.0045, 0));
  object.add(at(mesh(g.get('leopardRings', () => cut().rings), m.matte(coat.ring), false), 0, 0.0045, 0));
  return { object };
}

/** Desk mats lie under the keyboard and the mouse, so they reach left of the mouse's place. */
const MAT_X = -0.24;

function deskMat({ materials: m, geometries: g }: ItemContext): Part {
  // In a group, as the RGB mat is: the desk sets the part's own position to the slot's place.
  const object = new THREE.Group();
  object.add(at(mesh(g.roundBox(0.76, 0.004, 0.28, 0.002), m.matte('#2f6b55'), false), MAT_X, 0.002, 0));
  return { object, wide: true };
}

function rgbMat(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  object.add(at(mesh(g.roundBox(0.76, 0.004, 0.28, 0.002), m.matte('#17191f'), false), MAT_X, 0.002, 0));
  const edge = glowing(ctx, '#ff5fa2');
  for (const [w, d, x, z] of [[0.76, 0.008, 0, -0.14], [0.76, 0.008, 0, 0.14], [0.008, 0.28, -0.38, 0], [0.008, 0.28, 0.38, 0]] as const) {
    object.add(at(mesh(g.box(w, 0.006, d), edge, false), MAT_X + x, 0.003, z));
  }
  return { object, wide: true, update: time => cycle(edge, time, 0.6) };
}

// --- lamps --------------------------------------------------------------------------------------

function globeLamp(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const brass = m.shiny('#c9a46a');
  object.add(at(mesh(cylinder(g, 0.05, 0.06, 0.02, 16), brass), 0, 0.01, 0));
  object.add(at(mesh(cylinder(g, 0.008, 0.008, 0.12, 8), brass), 0, 0.08, 0));
  object.add(at(mesh(sphere(g, 0.085, 18, 14), lampLight(ctx, '#fbf3e4', '#fff1d0')), 0, 0.21, 0));
  return { object };
}

function armLamp(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const red = m.matte('#e8604c');
  object.add(at(mesh(cylinder(g, 0.065, 0.075, 0.025, 16), red), 0, 0.0125, 0));
  const lower = at(new THREE.Group(), 0, 0.025, 0);
  lower.rotation.x = -0.35;
  lower.add(at(mesh(cylinder(g, 0.009, 0.009, 0.26, 8), red), 0, 0.13, 0));
  object.add(lower);
  const upper = at(new THREE.Group(), 0, 0.26, 0);
  upper.rotation.x = 1.75;
  upper.add(at(mesh(cylinder(g, 0.009, 0.009, 0.22, 8), red), 0, 0.11, 0));
  lower.add(upper);
  const head = at(new THREE.Group(), 0, 0.22, 0);
  head.rotation.x = 0.9;
  const shade = mesh(g.get('armShade', () => new THREE.ConeGeometry(0.065, 0.1, 16, 1, true)), red);
  shade.position.y = -0.03;
  head.add(shade);
  head.add(at(mesh(sphere(g, 0.03, 10, 8), lampLight(ctx, '#fff6e6', '#fff1c4')), 0, -0.07, 0));
  upper.add(head);
  return { object };
}

function lavaLamp(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const metal = m.shiny('#7a7f8a');
  object.add(at(mesh(cylinder(g, 0.04, 0.065, 0.09, 16), metal), 0, 0.045, 0));
  const glass = ctx.own(new THREE.MeshStandardMaterial({ color: '#ff9a62', transparent: true, opacity: 0.5, roughness: 0.15 }));
  object.add(at(mesh(cylinder(g, 0.035, 0.048, 0.2, 16), glass, false), 0, 0.19, 0));
  object.add(at(mesh(cylinder(g, 0.022, 0.035, 0.05, 16), metal), 0, 0.315, 0));
  const blobs = [0.024, 0.018, 0.021].map((radius, i) => {
    const blob = mesh(sphere(g, radius, 10, 8), m.glow('#ff5a3c'), false, false);
    blob.position.set((i - 1) * 0.012, 0.12 + i * 0.05, 0);
    object.add(blob);
    return blob;
  });
  return {
    object,
    update(time) {
      blobs.forEach((blob, i) => {
        blob.position.y = 0.115 + (Math.sin(time * 0.35 + i * 2.1) * 0.5 + 0.5) * 0.15;
        blob.scale.y = 1 + Math.sin(time * 0.7 + i) * 0.18;
      });
    },
  };
}

function neonSign(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const board = new THREE.Group();
  board.add(mesh(g.roundBox(0.3, 0.16, 0.015, 0.006), m.matte('#1e2028')));
  const pink = m.glow('#ff5fa2');
  const cyan = m.glow('#5ff2ff');
  // "</>": each bar is centred at (x, y) and turned by `turn` from upright.
  for (const [x, y, turn, length, material] of [
    [-0.104, 0.021, -0.96, 0.075, pink], [-0.104, -0.021, 0.96, 0.075, pink],
    [0.104, 0.021, 0.96, 0.075, pink], [0.104, -0.021, -0.96, 0.075, pink],
    [0, 0, -0.36, 0.12, cyan],
  ] as const) {
    const piece = mesh(g.box(0.012, length, 0.008), material, false, false);
    piece.position.set(x, y, 0.012);
    piece.rotation.z = turn;
    board.add(piece);
  }
  board.position.y = 0.1;
  board.rotation.x = -0.08;
  object.add(board);
  object.add(at(mesh(g.box(0.2, 0.02, 0.06), m.matte('#2b2f36')), 0, 0.01, -0.01));
  return { object };
}

function mushroomLamp(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const stem = mesh(g.get('mushroomStem', () => new THREE.LatheGeometry(
    [[0, 0], [0.05, 0], [0.052, 0.015], [0.03, 0.05], [0.024, 0.11], [0.03, 0.16]].map(([r, y]) => new THREE.Vector2(r, y)), 18,
  )), m.matte('#f6efe2'));
  object.add(stem);
  const cap = mesh(g.get('mushroomCap', () => new THREE.SphereGeometry(0.095, 20, 10, 0, Math.PI * 2, 0, Math.PI / 2)), lampLight(ctx, '#d9483b', '#ff7a5c'));
  cap.position.y = 0.14;
  cap.scale.y = 0.85;
  object.add(cap);
  object.add(at(mesh(cylinder(g, 0.093, 0.075, 0.012, 20), lampLight(ctx, '#f9eeda', '#fff0cf')), 0, 0.136, 0));
  const dot = sphere(g, 0.015, 8, 6);
  for (const [up, around] of [[0.12, 0], [0.75, 0.4], [0.75, 1.75], [0.75, 3], [0.75, 4.4], [0.75, 5.5], [1.25, 1.1], [1.25, 2.4], [1.25, 3.7], [1.25, 5]] as const) {
    const spot = mesh(dot, lampLight(ctx, '#fff8ec', '#fffaf0'), false);
    spot.position.set(Math.sin(up) * Math.cos(around) * 0.092, 0.14 + Math.cos(up) * 0.078, Math.sin(up) * Math.sin(around) * 0.092);
    spot.scale.y = 0.6;
    object.add(spot);
  }
  return { object };
}

/** The outline of a five-pointed star, `outer` from its middle to a point, a point up. */
function starShape(outer: number, inner: number): THREE.Shape {
  const shape = new THREE.Shape();
  for (let i = 0; i < 10; i += 1) {
    const a = Math.PI / 2 + (i / 10) * Math.PI * 2;
    const r = i % 2 === 0 ? outer : inner;
    if (i === 0) shape.moveTo(Math.cos(a) * r, Math.sin(a) * r);
    else shape.lineTo(Math.cos(a) * r, Math.sin(a) * r);
  }
  shape.closePath();
  return shape;
}

/** A paper star on a wooden foot, lit from inside at night. */
function starLantern(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const wood = m.matte('#8a5f3d');
  object.add(at(mesh(cylinder(g, 0.05, 0.055, 0.018, 16), wood), 0, 0.009, 0));
  object.add(at(mesh(cylinder(g, 0.006, 0.006, 0.09, 8), wood), 0, 0.06, 0));
  // Two flat-sided pyramids over one star, so its faces catch the light as folded paper does.
  const paper = lampLight(ctx, '#f7d774', '#ffd35e');
  const fold = g.get('starFold', () => {
    const points: number[] = [];
    const rim = starShape(0.115, 0.048).getPoints(1).slice(0, 10);
    rim.forEach((a, i) => {
      const b = rim[(i + 1) % rim.length];
      points.push(a.x, a.y, 0, b.x, b.y, 0, 0, 0, 0.04);
      points.push(b.x, b.y, 0, a.x, a.y, 0, 0, 0, -0.04);
    });
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute('position', new THREE.Float32BufferAttribute(points, 3));
    geometry.computeVertexNormals();
    return geometry;
  });
  object.add(at(mesh(fold, paper), 0, 0.2, 0));
  return { object };
}

// --- plants -------------------------------------------------------------------------------------

function cactus({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  object.add(at(mesh(cylinder(g, 0.055, 0.045, 0.09), m.matte('#d0805b')), 0, 0.045, 0));
  object.add(at(mesh(cylinder(g, 0.05, 0.05, 0.01), m.matte('#5a4334')), 0, 0.088, 0));
  const green = m.matte('#5fae6e', true);
  object.add(at(mesh(capsule(g, 0.035, 0.12), green), 0, 0.18, 0));
  for (const side of [-1, 1]) {
    const arm = mesh(capsule(g, 0.016, 0.05), green);
    arm.position.set(side * 0.05, 0.2 + side * 0.02, 0);
    object.add(arm);
    const joint = mesh(cylinder(g, 0.014, 0.014, 0.03, 8), green);
    joint.rotation.z = Math.PI / 2;
    joint.position.set(side * 0.035, 0.17 + side * 0.02, 0);
    object.add(joint);
  }
  object.add(at(mesh(sphere(g, 0.016, 8, 6), m.matte('#f29bb5')), 0, 0.29, 0));
  return { object };
}

function succulents({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  object.add(at(mesh(g.roundBox(0.2, 0.06, 0.1, 0.012), m.matte('#f1ece3')), 0, 0.03, 0));
  object.add(at(mesh(g.box(0.18, 0.01, 0.08), m.matte('#5a4334')), 0, 0.058, 0));
  const rosette = g.get('rosette', () => new THREE.DodecahedronGeometry(0.036, 0));
  ['#7fbf8e', '#9cc7a4', '#6aa37a'].forEach((color, i) => {
    const plant = mesh(rosette, m.matte(color, true));
    plant.position.set(-0.058 + i * 0.058, 0.075, 0);
    plant.scale.set(1, 0.6, 1);
    plant.rotation.y = i * 0.7;
    object.add(plant);
    object.add(at(mesh(sphere(g, 0.012, 8, 6), m.matte('#d98fa0', true)), -0.058 + i * 0.058, 0.098, 0));
  });
  return { object };
}

function flowers(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const glass = ctx.own(new THREE.MeshStandardMaterial({ color: '#bfe6ee', transparent: true, opacity: 0.55, roughness: 0.1 }));
  object.add(at(mesh(cylinder(g, 0.035, 0.045, 0.14, 14), glass, false), 0, 0.07, 0));
  const stem = m.matte('#4a9a5e');
  const heads = ['#e8604c', '#f4d36e', '#f29bb5', '#e8604c'];
  heads.forEach((color, i) => {
    const angle = (i / heads.length) * Math.PI * 2 + 0.4;
    const lean = 0.18;
    const holder = at(new THREE.Group(), 0, 0.12, 0);
    holder.rotation.set(Math.sin(angle) * lean, 0, Math.cos(angle) * lean);
    holder.add(at(mesh(cylinder(g, 0.004, 0.004, 0.16, 6), stem), 0, 0.06, 0));
    const head = mesh(sphere(g, 0.022, 8, 6), m.matte(color, true));
    head.position.y = 0.15;
    head.scale.set(1, 1.3, 1);
    holder.add(head);
    object.add(holder);
  });
  return { object };
}

function bonsai({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  object.add(at(mesh(g.roundBox(0.22, 0.045, 0.13, 0.01), m.matte('#3b4252')), 0, 0.0225, 0));
  object.add(at(mesh(g.box(0.2, 0.01, 0.11), m.matte('#5a4334')), 0, 0.045, 0));
  const bark = m.matte('#7a5236', true);
  const trunk = mesh(cylinder(g, 0.012, 0.022, 0.13, 7), bark);
  trunk.position.set(-0.015, 0.1, 0);
  trunk.rotation.z = 0.35;
  object.add(trunk);
  const branch = mesh(cylinder(g, 0.007, 0.011, 0.1, 6), bark);
  branch.position.set(0.02, 0.145, 0);
  branch.rotation.z = -1;
  object.add(branch);
  const leaves = g.get('bonsaiLeaves', () => new THREE.IcosahedronGeometry(0.05, 0));
  for (const [x, y, z, color] of [[-0.06, 0.17, 0, '#4a9a5e'], [0.06, 0.17, 0.01, '#5fae6e'], [0, 0.22, -0.01, '#3f8a55']] as const) {
    const cloud = mesh(leaves, m.matte(color, true));
    cloud.position.set(x, y, z);
    cloud.scale.set(1.4, 0.6, 1.1);
    object.add(cloud);
  }
  return { object };
}

/** A little New Year tree in a pot, its lights blinking in turn. */
function miniTree({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  object.add(at(mesh(cylinder(g, 0.042, 0.032, 0.055, 14), m.matte('#c0392f')), 0, 0.0275, 0));
  object.add(at(mesh(cylinder(g, 0.045, 0.045, 0.012, 14), m.matte('#f4ede0')), 0, 0.052, 0));
  const tiers = [{ r: 0.085, h: 0.11, y: 0.058 }, { r: 0.066, h: 0.095, y: 0.118 }, { r: 0.046, h: 0.085, y: 0.172 }];
  const greens = ['#2e7d43', '#35894b', '#3f9857'];
  const lights: THREE.Mesh[] = [];
  const bulb = sphere(g, 0.008, 8, 6);
  const on = ['#ffd54a', '#ff6b6b', '#6bb8ff'].map(color => m.glow(color));
  const off = m.matte('#8f8a78');
  tiers.forEach((tier, i) => {
    object.add(at(mesh(g.get(`miniTier:${i}`, () => new THREE.ConeGeometry(tier.r, tier.h, 10)), m.matte(greens[i], true)), 0, tier.y + tier.h / 2, 0));
    const around = 6 - i;
    for (let j = 0; j < around; j += 1) {
      const a = (j / around) * Math.PI * 2 + i * 0.7;
      const light = mesh(bulb, on[(i + j) % on.length], false, false);
      light.position.set(Math.cos(a) * tier.r * 0.8, tier.y + tier.h * 0.2, Math.sin(a) * tier.r * 0.8);
      object.add(light);
      lights.push(light);
    }
  });
  const star = mesh(g.get('miniStar', () => new THREE.OctahedronGeometry(0.018)), m.glow('#ffd54a'), false, false);
  star.position.y = 0.27;
  object.add(star);
  return {
    object,
    update(time) {
      lights.forEach((light, i) => {
        light.material = Math.sin(time * 2.4 + i * 1.9) > -0.3 ? on[i % on.length] : off;
      });
    },
  };
}

// --- drinks -------------------------------------------------------------------------------------

function coffeeCup({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  object.add(at(mesh(cylinder(g, 0.04, 0.03, 0.12, 14), m.matte('#f4f1ea')), 0, 0.06, 0));
  object.add(at(mesh(cylinder(g, 0.0415, 0.035, 0.045, 14), m.matte('#a9714b')), 0, 0.062, 0));
  object.add(at(mesh(cylinder(g, 0.043, 0.043, 0.015, 14), m.matte('#2b2f36')), 0, 0.127, 0));
  return { object };
}

function waterBottle({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  object.add(at(mesh(cylinder(g, 0.032, 0.032, 0.2, 16), m.shiny('#4c7be8')), 0, 0.1, 0));
  object.add(at(mesh(cylinder(g, 0.022, 0.022, 0.035, 12), m.matte('#2b2f36')), 0, 0.218, 0));
  const loop = mesh(g.get('bottleLoop', () => new THREE.TorusGeometry(0.014, 0.004, 6, 12)), m.matte('#2b2f36'));
  loop.position.set(0, 0.245, 0);
  object.add(loop);
  return { object };
}

function teaSet({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const china = m.matte('#f4f1ea');
  const blue = m.matte('#86b8e8');
  const pot = mesh(sphere(g, 0.06, 14, 10), china);
  pot.position.y = 0.052;
  pot.scale.y = 0.85;
  object.add(pot);
  object.add(at(mesh(cylinder(g, 0.03, 0.034, 0.015, 12), blue), 0, 0.1, 0));
  object.add(at(mesh(sphere(g, 0.012, 8, 6), blue), 0, 0.113, 0));
  const spout = mesh(cylinder(g, 0.007, 0.013, 0.07, 8), china);
  spout.position.set(0.07, 0.07, 0);
  spout.rotation.z = -0.9;
  object.add(spout);
  const handle = mesh(g.get('teaHandle', () => new THREE.TorusGeometry(0.03, 0.008, 6, 12)), china);
  handle.position.set(-0.062, 0.06, 0);
  object.add(handle);
  object.add(at(mesh(cylinder(g, 0.04, 0.04, 0.006, 14), china), 0.1, 0.003, 0.06));
  object.add(at(mesh(cylinder(g, 0.028, 0.022, 0.035, 12), blue), 0.1, 0.024, 0.06));
  return { object };
}

/** A red mug of hot chocolate: marshmallows on it and a candy cane over the rim. */
function cocoaMug({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const red = m.matte('#b9312f');
  object.add(at(mesh(cylinder(g, 0.044, 0.04, 0.095, 18), red), 0, 0.0475, 0));
  object.add(at(mesh(cylinder(g, 0.0438, 0.0425, 0.022, 18), m.matte('#f6efe4')), 0, 0.048, 0));
  object.children[1].scale.set(1.012, 1, 1.012);
  object.add(at(mesh(cylinder(g, 0.039, 0.039, 0.004, 18), m.matte('#5b3522'), false), 0, 0.0945, 0));
  const handle = mesh(g.get('cocoaHandle', () => new THREE.TorusGeometry(0.026, 0.007, 8, 16)), red);
  handle.position.set(0.05, 0.05, 0);
  object.add(handle);
  const soft = g.roundBox(0.02, 0.016, 0.02, 0.006);
  for (const [x, z, turn] of [[-0.014, 0.01, 0.3], [0.012, 0.014, 1], [0.002, -0.016, 0.6], [-0.02, -0.012, 1.3]] as const) {
    const marshmallow = mesh(soft, m.matte('#fffaf3'));
    marshmallow.position.set(x, 0.102, z);
    marshmallow.rotation.y = turn;
    object.add(marshmallow);
  }
  // The candy cane: a straight end in the mug and a hook over it, in red and white rings.
  const cane = at(new THREE.Group(), 0.022, 0.075, -0.012);
  cane.rotation.z = -0.28;
  const ring = cylinder(g, 0.006, 0.006, 0.013, 8);
  const colors = [m.matte('#ffffff'), m.matte('#d3222e')];
  for (let i = 0; i < 7; i += 1) cane.add(at(mesh(ring, colors[i % 2]), 0, i * 0.0125, 0));
  for (let i = 0; i < 6; i += 1) {
    const a = Math.PI - ((i + 0.5) / 6) * Math.PI;
    const piece = mesh(ring, colors[(i + 1) % 2]);
    piece.position.set(0.022 + Math.cos(a) * 0.022, 0.081 + Math.sin(a) * 0.022, 0);
    piece.rotation.z = a;
    cane.add(piece);
  }
  object.add(cane);
  return { object };
}

function espressoMachine({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const steel = m.shiny('#c9ccd2');
  const dark = m.matte('#2b2f36');
  object.add(at(mesh(g.roundBox(0.15, 0.18, 0.13, 0.015), steel), 0, 0.09, -0.02));
  object.add(at(mesh(g.roundBox(0.15, 0.02, 0.13, 0.008), dark), 0, 0.19, -0.02));
  object.add(at(mesh(cylinder(g, 0.025, 0.025, 0.03, 12), dark), 0, 0.12, 0.06));
  object.add(at(mesh(g.box(0.12, 0.012, 0.06), dark), 0, 0.006, 0.07));
  object.add(at(mesh(cylinder(g, 0.018, 0.015, 0.025, 12), m.matte('#f4f1ea')), 0, 0.025, 0.07));
  object.add(at(mesh(sphere(g, 0.008, 8, 6), m.glow('#ff6b5c'), false, false), 0.05, 0.155, 0.047));
  return { object };
}

// --- audio --------------------------------------------------------------------------------------

/** The audio slot is left of the keyboard; a pair of speakers takes the right side too. */
const SPEAKER_GAP = 0.94;

function speakers({ materials: m, geometries: g, alone }: ItemContext): Part {
  const object = new THREE.Group();
  const box = g.roundBox(0.1, 0.16, 0.1, 0.012);
  const cone = g.get('woofer', () => new THREE.CircleGeometry(0.032, 16));
  const small = g.get('tweeter', () => new THREE.CircleGeometry(0.015, 12));
  const gap = alone ? 0.26 : SPEAKER_GAP;
  for (const [x, turn] of [[0, 0.3], [gap, -0.3]] as const) {
    const speaker = at(new THREE.Group(), x, 0, 0);
    speaker.rotation.y = turn;
    speaker.add(at(mesh(box, m.matte('#2b2f36')), 0, 0.08, 0));
    speaker.add(at(mesh(cone, m.matte('#545b69'), false), 0, 0.06, 0.051));
    speaker.add(at(mesh(small, m.matte('#c9ccd2'), false), 0, 0.125, 0.051));
    object.add(speaker);
  }
  return { object };
}

function headphoneStand({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const dark = m.matte('#2b2f36');
  object.add(at(mesh(cylinder(g, 0.045, 0.05, 0.015, 16), dark), 0, 0.0075, 0));
  object.add(at(mesh(cylinder(g, 0.007, 0.007, 0.2, 8), dark), 0, 0.11, 0));
  object.add(at(mesh(g.box(0.07, 0.012, 0.025), dark), 0, 0.212, 0));
  const band = mesh(g.get('headband', () => new THREE.TorusGeometry(0.068, 0.01, 6, 18, Math.PI)), m.matte('#e8604c'));
  band.position.y = 0.155;
  object.add(band);
  const cup = cylinder(g, 0.036, 0.036, 0.028, 14);
  for (const side of [-1, 1]) {
    const piece = mesh(cup, dark);
    piece.rotation.z = Math.PI / 2;
    piece.position.set(side * 0.07, 0.145, 0);
    object.add(piece);
  }
  return { object };
}

function radio(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  object.add(at(mesh(g.roundBox(0.2, 0.12, 0.08, 0.02), m.matte('#a9714b')), 0, 0.06, 0));
  object.add(at(mesh(g.box(0.09, 0.08, 0.004), m.matte('#f1ece3'), false), -0.045, 0.06, 0.041));
  object.add(at(mesh(g.get('radioDial', () => new THREE.CircleGeometry(0.022, 16)), lampLight(ctx, '#f4d36e', '#ffd27a'), false), 0.05, 0.07, 0.042));
  const knob = mesh(cylinder(g, 0.01, 0.01, 0.012, 10), m.matte('#2b2f36'));
  knob.rotation.x = Math.PI / 2;
  object.add(at(knob, 0.05, 0.03, 0.044));
  const antenna = mesh(cylinder(g, 0.003, 0.003, 0.18, 6), m.shiny('#c9ccd2'));
  antenna.position.set(0.1, 0.19, -0.02);
  antenna.rotation.z = -0.5;
  object.add(antenna);
  return { object };
}

/** A record player; the record turns, its label's mark with it. */
function turntable({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  object.add(at(mesh(g.roundBox(0.22, 0.035, 0.17, 0.008), m.matte('#8a5a3a')), 0, 0.0255, 0));
  for (const x of [-0.09, 0.09]) for (const z of [-0.065, 0.065]) object.add(at(mesh(cylinder(g, 0.01, 0.01, 0.01, 8), m.matte('#1f2126')), x, 0.005, z));
  object.add(at(mesh(cylinder(g, 0.074, 0.074, 0.006, 28), m.shiny('#c9ccd2')), -0.025, 0.046, 0));
  const record = at(new THREE.Group(), -0.025, 0.051, 0);
  record.add(mesh(cylinder(g, 0.071, 0.071, 0.004, 28), m.shiny('#17181c')));
  record.add(at(mesh(cylinder(g, 0.045, 0.045, 0.001, 24), m.matte('#2a2c32'), false), 0, 0.0023, 0));
  record.add(at(mesh(cylinder(g, 0.024, 0.024, 0.002, 18), m.matte('#e8604c'), false), 0, 0.0028, 0));
  record.add(at(mesh(g.box(0.012, 0.001, 0.005), m.matte('#fbf3e4'), false), 0.014, 0.0042, 0));
  record.add(at(mesh(cylinder(g, 0.003, 0.003, 0.012, 6), m.shiny('#c9ccd2'), false), 0, 0.006, 0));
  object.add(record);
  const steel = m.shiny('#c9ccd2');
  object.add(at(mesh(cylinder(g, 0.013, 0.014, 0.03, 12), m.matte('#2b2f36')), 0.082, 0.058, -0.055));
  const arm = at(new THREE.Group(), 0.082, 0.071, -0.055);
  arm.rotation.y = -0.42;
  const tube = mesh(cylinder(g, 0.003, 0.003, 0.12, 6), steel);
  tube.rotation.x = Math.PI / 2;
  tube.position.z = 0.055;
  arm.add(tube);
  arm.add(at(mesh(g.box(0.011, 0.012, 0.02), m.matte('#2b2f36')), 0, -0.006, 0.118));
  object.add(arm);
  object.add(at(mesh(cylinder(g, 0.008, 0.008, 0.008, 10), steel), 0.088, 0.046, 0.06));
  return { object, update: time => { record.rotation.y = -time * 2.2; } };
}

// --- things to look at -------------------------------------------------------------------------

function duck({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const yellow = m.matte('#f7d23a');
  const body = mesh(sphere(g, 0.045, 12, 10), yellow);
  body.position.y = 0.036;
  body.scale.set(1, 0.8, 1.2);
  object.add(body);
  object.add(at(mesh(sphere(g, 0.03, 12, 10), yellow), 0, 0.085, 0.025));
  const beak = mesh(g.get('beak', () => new THREE.ConeGeometry(0.013, 0.03, 8)), m.matte('#f0882c'));
  beak.rotation.x = Math.PI / 2;
  beak.position.set(0, 0.08, 0.065);
  object.add(beak);
  for (const side of [-1, 1]) object.add(at(mesh(sphere(g, 0.005, 6, 4), m.matte('#1b1d22')), side * 0.013, 0.095, 0.05));
  return { object };
}

function photoFrame({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const frame = new THREE.Group();
  frame.add(mesh(g.roundBox(0.13, 0.16, 0.012, 0.005), m.matte('#f1ece3')));
  frame.add(at(mesh(g.get('photoSky', () => new THREE.PlaneGeometry(0.1, 0.13)), m.matte('#86b8e8'), false), 0, 0, 0.0065));
  const hill = mesh(g.get('photoHill', () => new THREE.CircleGeometry(0.06, 16, 0, Math.PI)), m.matte('#5fae6e'), false);
  hill.position.set(-0.01, -0.065, 0.007);
  frame.add(hill);
  frame.add(at(mesh(g.get('photoSun', () => new THREE.CircleGeometry(0.014, 12)), m.matte('#f4d36e'), false), 0.025, 0.035, 0.007));
  frame.position.y = 0.078;
  frame.rotation.x = -0.18;
  object.add(frame);
  return { object };
}

function cat({ materials: m, geometries: g, seed }: ItemContext): Part {
  const object = new THREE.Group();
  const fur = m.matte(['#f0a660', '#8b8b8b', '#2b2f36', '#f4f1ea'][seed % 4], true);
  const body = mesh(sphere(g, 0.05, 10, 8), fur);
  body.position.y = 0.042;
  body.scale.set(0.9, 0.85, 1.1);
  object.add(body);
  object.add(at(mesh(sphere(g, 0.036, 10, 8), fur), 0, 0.1, 0.028));
  const ear = g.get('catEar', () => new THREE.ConeGeometry(0.013, 0.028, 4));
  for (const side of [-1, 1]) {
    object.add(at(mesh(ear, fur), side * 0.019, 0.135, 0.026));
    object.add(at(mesh(sphere(g, 0.005, 6, 4), m.matte('#3f8a55')), side * 0.013, 0.105, 0.06));
  }
  const tail = mesh(g.get('catTail', () => new THREE.TorusGeometry(0.04, 0.009, 6, 12, Math.PI * 0.9)), fur);
  tail.position.set(0.03, 0.02, -0.04);
  tail.rotation.set(-Math.PI / 2, 0, 0.4);
  object.add(tail);
  return { object };
}

function robot({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const steel = m.shiny('#c9ccd2');
  for (const side of [-1, 1]) {
    object.add(at(mesh(g.box(0.018, 0.035, 0.022), m.matte('#545b69')), side * 0.016, 0.0175, 0));
    object.add(at(mesh(g.box(0.012, 0.045, 0.012), steel), side * 0.042, 0.065, 0));
  }
  object.add(at(mesh(g.roundBox(0.065, 0.06, 0.045, 0.01), steel), 0, 0.065, 0));
  object.add(at(mesh(g.roundBox(0.055, 0.042, 0.042, 0.01), steel), 0, 0.118, 0));
  const eye = g.get('robotEye', () => new THREE.CircleGeometry(0.007, 10));
  for (const side of [-1, 1]) object.add(at(mesh(eye, m.glow('#5ff2ff'), false, false), side * 0.013, 0.122, 0.022));
  object.add(at(mesh(cylinder(g, 0.003, 0.003, 0.03, 6), m.matte('#545b69')), 0, 0.154, 0));
  object.add(at(mesh(sphere(g, 0.008, 8, 6), m.glow('#ff6b5c'), false, false), 0, 0.172, 0));
  return { object };
}

function deskGlobe({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const brass = m.shiny('#c9a46a');
  object.add(at(mesh(cylinder(g, 0.04, 0.05, 0.015, 16), m.matte('#7a5236')), 0, 0.0075, 0));
  object.add(at(mesh(cylinder(g, 0.006, 0.006, 0.03, 8), brass), 0, 0.03, 0));
  const tilt = at(new THREE.Group(), 0, 0.11, 0);
  tilt.rotation.z = 0.41;
  const arc = mesh(g.get('globeArc', () => new THREE.TorusGeometry(0.076, 0.004, 6, 24, Math.PI)), brass);
  arc.rotation.z = -Math.PI / 2;
  tilt.add(arc);
  tilt.add(mesh(sphere(g, 0.066, 16, 12), m.matte('#4c8fd6')));
  const land = g.get('globeLand', () => new THREE.IcosahedronGeometry(0.03, 0));
  for (const [lat, lon] of [[0.4, 0.3], [-0.3, 1.4], [0.7, 2.6], [-0.1, 4]] as const) {
    const piece = mesh(land, m.matte('#7fbf8e', true));
    piece.position.setFromSphericalCoords(0.058, Math.PI / 2 - lat, lon);
    piece.lookAt(0, 0, 0);
    piece.scale.set(1, 1, 0.35);
    tilt.add(piece);
  }
  object.add(tilt);
  return { object };
}

function trophy({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const gold = m.shiny('#f2c14e');
  object.add(at(mesh(g.roundBox(0.09, 0.03, 0.09, 0.006), m.matte('#2b2f36')), 0, 0.015, 0));
  object.add(at(mesh(g.box(0.06, 0.03, 0.06), m.matte('#3b4252')), 0, 0.045, 0));
  object.add(at(mesh(cylinder(g, 0.012, 0.02, 0.05, 10), gold), 0, 0.085, 0));
  object.add(at(mesh(cylinder(g, 0.055, 0.025, 0.08, 16), gold), 0, 0.15, 0));
  const handle = g.get('trophyHandle', () => new THREE.TorusGeometry(0.022, 0.006, 6, 12));
  for (const side of [-1, 1]) {
    const piece = mesh(handle, gold);
    piece.position.set(side * 0.055, 0.155, 0);
    object.add(piece);
  }
  return { object };
}

/** Newton's cradle: the ball at one end swings out and back, then the one at the other end. */
function cradle({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const steel = m.shiny('#c9ccd2');
  object.add(at(mesh(g.roundBox(0.17, 0.016, 0.1, 0.006), m.matte('#2b2f36')), 0, 0.008, 0));
  const post = cylinder(g, 0.0035, 0.0035, 0.13, 8);
  const rail = cylinder(g, 0.0035, 0.0035, 0.15, 8);
  for (const z of [-0.04, 0.04]) {
    for (const x of [-0.073, 0.073]) object.add(at(mesh(post, steel), x, 0.081, z));
    const bar = mesh(rail, steel);
    bar.rotation.z = Math.PI / 2;
    object.add(at(bar, 0, 0.146, z));
  }
  const length = 0.095;
  const swing = [-2, -1, 0, 1, 2].map(i => {
    const hung = at(new THREE.Group(), i * 0.0215, 0.146, 0);
    hung.add(at(mesh(sphere(g, 0.0105, 14, 10), steel), 0, -length, 0));
    for (const side of [-1, 1]) {
      const wire = mesh(cylinder(g, 0.0007, 0.0007, Math.hypot(length, 0.04), 4), m.matte('#9aa0aa'), false);
      wire.position.set(0, -length / 2, side * 0.02);
      wire.rotation.x = side * -Math.atan2(0.04, length);
      hung.add(wire);
    }
    object.add(hung);
    return hung;
  });
  return {
    object,
    update(time) {
      const phase = Math.sin(time * 5);
      swing[0].rotation.z = -Math.max(0, phase) * 0.6;
      swing[4].rotation.z = Math.max(0, -phase) * 0.6;
    },
  };
}

/** A snow globe: a little house and a tree in the snow that keeps falling round them. */
function snowGlobe(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  object.add(at(mesh(cylinder(g, 0.055, 0.066, 0.035, 20), m.matte('#8f2f2c')), 0, 0.0175, 0));
  object.add(at(mesh(cylinder(g, 0.0575, 0.0575, 0.006, 20), m.shiny('#e2b43c')), 0, 0.037, 0));
  const middle = 0.098;
  const snow = m.matte('#ffffff');
  const drift = mesh(g.get('globeDrift', () => new THREE.SphereGeometry(0.063, 18, 8, 0, Math.PI * 2, Math.PI * 0.62, Math.PI * 0.38)), snow, false);
  object.add(at(drift, 0, middle, 0));
  const floor = middle - 0.0235;
  object.add(at(mesh(cylinder(g, 0.058, 0.058, 0.002, 18), snow, false), 0, floor, 0));
  object.add(at(mesh(g.box(0.026, 0.02, 0.022), m.matte('#d98a4e')), -0.016, floor + 0.01, 0.006));
  const roof = mesh(g.get('globeRoof', () => new THREE.ConeGeometry(0.024, 0.018, 4).rotateY(Math.PI / 4)), m.matte('#b9312f'));
  object.add(at(roof, -0.016, floor + 0.029, 0.006));
  object.add(at(mesh(g.box(0.007, 0.008, 0.001), m.glow('#ffd97a'), false, false), -0.016, floor + 0.009, 0.0175));
  const green = m.matte('#2e7d43', true);
  for (const [r, y] of [[0.018, 0.012], [0.013, 0.026], [0.008, 0.038]] as const) {
    object.add(at(mesh(g.get(`globeTree:${r}`, () => new THREE.ConeGeometry(r, 0.022, 8)), green), 0.021, floor + y, -0.004));
  }
  const flake = sphere(g, 0.0021, 6, 4);
  const flakes = Array.from({ length: 16 }, (_, i) => {
    const mote = mesh(flake, snow, false, false);
    object.add(mote);
    return { mote, angle: i * 2.4, out: 0.012 + ((i * 7) % 16) / 16 * 0.038, from: (i * 5) % 16 / 16, pace: 0.09 + (i % 4) * 0.018 };
  });
  const glass = ctx.own(new THREE.MeshStandardMaterial({ color: '#dff1fb', transparent: true, opacity: 0.24, roughness: 0.05, depthWrite: false }));
  object.add(at(mesh(sphere(g, 0.066, 24, 18), glass, false, false), 0, middle, 0));
  const update = (time: number) => {
    for (const { mote, angle, out, from, pace } of flakes) {
      const fallen = (from + time * pace) % 1;
      const y = middle + 0.05 - fallen * 0.072;
      // Kept inside the glass where it is narrow near the top.
      const room = Math.sqrt(Math.max(0, 0.06 ** 2 - (y - middle) ** 2));
      const r = Math.min(out, room);
      mote.position.set(Math.cos(angle + time * 0.25) * r, y, Math.sin(angle + time * 0.25) * r);
    }
  };
  update(0);
  return { object, update };
}

/** A wooden nutcracker in a red coat and a tall black hat. */
function nutcracker({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const gold = m.shiny('#e2b43c');
  const red = m.matte('#c0302f');
  const black = m.matte('#1d1f24');
  const skin = m.matte('#f0c39c');
  const white = m.matte('#fbf7ef');
  object.add(at(mesh(g.roundBox(0.075, 0.014, 0.06, 0.005), m.matte('#2e7d43')), 0, 0.007, 0));
  for (const side of [-1, 1]) {
    object.add(at(mesh(cylinder(g, 0.011, 0.012, 0.035, 10), black), side * 0.015, 0.031, 0));
    object.add(at(mesh(cylinder(g, 0.01, 0.01, 0.03, 10), white), side * 0.015, 0.062, 0));
    const arm = mesh(cylinder(g, 0.0085, 0.0085, 0.05, 10), red);
    arm.position.set(side * 0.036, 0.106, 0);
    arm.rotation.z = side * 0.12;
    object.add(arm);
    object.add(at(mesh(sphere(g, 0.009, 8, 6), skin), side * 0.04, 0.079, 0));
    object.add(at(mesh(cylinder(g, 0.013, 0.013, 0.006, 10), gold), side * 0.033, 0.132, 0));
    object.add(at(mesh(sphere(g, 0.0032, 6, 4), black), side * 0.008, 0.161, 0.0195));
  }
  object.add(at(mesh(cylinder(g, 0.027, 0.025, 0.058, 14), red), 0, 0.105, 0));
  object.add(at(mesh(cylinder(g, 0.0262, 0.0262, 0.007, 14), black), 0, 0.09, 0));
  for (const y of [0.104, 0.116, 0.127]) object.add(at(mesh(sphere(g, 0.0036, 6, 4), gold), 0, y, 0.026));
  object.add(at(mesh(cylinder(g, 0.021, 0.021, 0.034, 14), skin), 0, 0.152, 0));
  // The beard, the moustache and the big jaw he cracks nuts with.
  object.add(at(mesh(g.roundBox(0.026, 0.022, 0.012, 0.005), white), 0, 0.14, 0.017));
  object.add(at(mesh(g.box(0.012, 0.004, 0.002), m.matte('#a32525'), false), 0, 0.147, 0.0236));
  object.add(at(mesh(g.roundBox(0.024, 0.005, 0.006, 0.002), white), 0, 0.153, 0.021));
  object.add(at(mesh(cylinder(g, 0.0235, 0.022, 0.04, 14), black), 0, 0.189, 0));
  object.add(at(mesh(cylinder(g, 0.0238, 0.0238, 0.007, 14), gold), 0, 0.174, 0));
  object.add(at(mesh(sphere(g, 0.006, 8, 6), gold), 0, 0.19, 0.022));
  return { object };
}

/** A gingerbread house with icing on its roof and sweets along it. */
function gingerHouse({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const dough = m.matte('#b8733a');
  const icing = m.matte('#fffaf2');
  object.add(at(mesh(cylinder(g, 0.11, 0.115, 0.01, 24), icing), 0, 0.005, 0));
  object.add(at(mesh(g.box(0.12, 0.066, 0.09), dough), 0, 0.043, 0));
  // The gables: a prism along x, its front and back closed.
  const gable = mesh(g.get('gingerGable', () => {
    const face = new THREE.Shape([new THREE.Vector2(-0.045, 0), new THREE.Vector2(0.045, 0), new THREE.Vector2(0, 0.05)]);
    return new THREE.ExtrudeGeometry(face, { depth: 0.12, bevelEnabled: false }).translate(0, 0, -0.06).rotateY(Math.PI / 2);
  }), dough);
  object.add(at(gable, 0, 0.076, 0));
  const slope = Math.atan2(0.05, 0.045);
  const sweets = ['#e0445a', '#4c9be8', '#f2c230', '#46b36b'];
  for (const side of [-1, 1]) {
    const roof = at(new THREE.Group(), 0, 0.104, side * 0.026);
    roof.rotation.x = side * slope;
    roof.add(mesh(g.roundBox(0.142, 0.008, 0.08, 0.003), m.matte('#8f5226')));
    roof.add(at(mesh(g.roundBox(0.136, 0.006, 0.05, 0.003), icing), 0, 0.005, side * -0.012));
    for (let i = 0; i < 4; i += 1) roof.add(at(mesh(sphere(g, 0.0065, 8, 6), m.matte(sweets[(i + (side > 0 ? 0 : 2)) % 4])), -0.048 + i * 0.032, 0.01, side * 0.003));
    object.add(roof);
  }
  object.add(at(mesh(g.roundBox(0.146, 0.01, 0.014, 0.004), icing), 0, 0.133, 0));
  object.add(at(mesh(g.box(0.02, 0.036, 0.02), dough), 0.038, 0.128, -0.022));
  object.add(at(mesh(g.roundBox(0.025, 0.008, 0.025, 0.003), icing), 0.038, 0.148, -0.022));
  object.add(at(mesh(g.roundBox(0.024, 0.04, 0.004, 0.002), m.matte('#7a3d1c')), 0, 0.03, 0.046));
  object.add(at(mesh(sphere(g, 0.003, 6, 4), m.matte('#f2c230')), 0.007, 0.03, 0.049));
  for (const x of [-0.037, 0.037]) {
    object.add(at(mesh(g.box(0.024, 0.024, 0.002), icing), x, 0.046, 0.0455));
    object.add(at(mesh(g.box(0.018, 0.018, 0.003), m.glow('#ffd97a'), false, false), x, 0.046, 0.0457));
  }
  for (const [x, z, color] of [[-0.07, 0.062, 0], [0.066, 0.066, 1], [0.088, 0.02, 2], [-0.09, 0.012, 3]] as const) {
    object.add(at(mesh(sphere(g, 0.009, 8, 6), m.matte(sweets[color])), x, 0.017, z));
  }
  return { object };
}

// --- gadgets ------------------------------------------------------------------------------------

function deskClock(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const body = new THREE.Group();
  body.add(at(mesh(g.roundBox(0.13, 0.065, 0.05, 0.012), m.matte('#2b2f36')), 0, 0.0325, 0));
  const canvas = document.createElement('canvas');
  canvas.width = 96;
  canvas.height = 40;
  const context = canvas.getContext('2d');
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  const face = ctx.own(new THREE.MeshBasicMaterial({ map: texture }));
  body.add(at(mesh(g.get('clockDigits', () => new THREE.PlaneGeometry(0.11, 0.045)), face, false, false), 0, 0.034, 0.0255));
  body.rotation.x = -0.12;
  object.add(body);
  let shown = '';
  const draw = () => {
    const now = new Date();
    const text = `${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}`;
    if (text === shown || !context) return;
    shown = text;
    context.fillStyle = '#101317';
    context.fillRect(0, 0, 96, 40);
    context.fillStyle = '#7dffb0';
    context.font = 'bold 30px monospace';
    context.textAlign = 'center';
    context.textBaseline = 'middle';
    context.fillText(text, 48, 21);
    texture.needsUpdate = true;
  };
  draw();
  return { object, update: draw };
}

function phoneStand({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  const dark = m.matte('#545b69');
  object.add(at(mesh(g.roundBox(0.08, 0.012, 0.07, 0.004), dark), 0, 0.006, 0));
  const lean = at(new THREE.Group(), 0, 0.012, 0.01);
  lean.rotation.x = -0.32;
  lean.add(at(mesh(g.roundBox(0.072, 0.145, 0.009, 0.008), m.matte('#1b1d22')), 0, 0.075, 0));
  lean.add(at(mesh(g.get('phoneScreen', () => new THREE.PlaneGeometry(0.062, 0.13)), m.glow('#4a6fe0'), false, false), 0, 0.075, 0.0047));
  object.add(lean);
  object.add(at(mesh(g.box(0.07, 0.016, 0.01), dark), 0, 0.02, 0.03));
  return { object };
}

function handheldConsole({ materials: m, geometries: g }: ItemContext): Part {
  const object = new THREE.Group();
  object.add(at(mesh(g.roundBox(0.19, 0.018, 0.08, 0.02), m.matte('#3b4252')), 0, 0.009, 0));
  const glass = mesh(g.get('consoleScreen', () => new THREE.PlaneGeometry(0.075, 0.048)), m.glow('#9ece6a'), false, false);
  glass.rotation.x = -Math.PI / 2;
  glass.position.y = 0.0185;
  object.add(glass);
  const pad = m.matte('#1b1d22');
  object.add(at(mesh(g.box(0.026, 0.006, 0.008), pad), -0.065, 0.02, 0));
  object.add(at(mesh(g.box(0.008, 0.006, 0.026), pad), -0.065, 0.02, 0));
  const button = cylinder(g, 0.007, 0.007, 0.006, 10);
  object.add(at(mesh(button, m.matte('#e0625c')), 0.07, 0.02, -0.008));
  object.add(at(mesh(button, m.matte('#4c7be8')), 0.058, 0.02, 0.01));
  return { object };
}

function laptop(ctx: ItemContext): Part {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const shell = m.shiny('#c9ccd2');
  object.add(at(mesh(g.roundBox(0.32, 0.016, 0.22, 0.01), shell), 0, 0.008, 0));
  object.add(at(mesh(g.box(0.28, 0.002, 0.09), m.matte('#2b2f36'), false), 0, 0.017, 0.015));
  const lid = at(new THREE.Group(), 0, 0.016, -0.105);
  lid.rotation.x = -0.28;
  lid.add(at(mesh(g.roundBox(0.32, 0.21, 0.012, 0.008), shell), 0, 0.105, 0));
  const unit = screen(ctx, 0.29, 0.18, 3);
  unit.mesh.position.set(0, 0.105, 0.0065);
  lid.add(unit.mesh);
  object.add(lid);
  return { object, screens: [unit] };
}

/** The shop's items by id, as `catalog.json` names them. */
/**
 * The office admin's things, which the office server sells to no one else. They are designed in
 * Blender and baked (see ./models): a golden name plate that reads ADMIN on both sides, the ban
 * hammer in its stand, and a golden goblet.
 */
function namePlate({ materials, geometries }: ItemContext): Part {
  return { object: buildModel('nameplate', materials, geometries) };
}

function banHammer({ materials, geometries }: ItemContext): Part {
  return { object: buildModel('banhammer', materials, geometries) };
}

function goblet({ materials, geometries }: ItemContext): Part {
  return { object: buildModel('goblet', materials, geometries) };
}

export const ITEMS: Readonly<Record<string, Builder>> = {
  'monitor.retro': retroMonitor,
  'monitor.wide': wideMonitor,
  'monitor.vertical': verticalMonitor,
  'monitor.dual': dualMonitor,
  'monitor.triple': tripleMonitor,
  'keyboard.mechanical': mechanicalKeyboard,
  'keyboard.retro': retroKeyboard,
  'keyboard.split': splitKeyboard,
  'keyboard.rgb': rgbKeyboard,
  'mouse.vertical': verticalMouse,
  'mouse.gaming': gamingMouse,
  'mouse.trackball': trackball,
  'mousepad.basic': smallPad,
  'mousepad.leopard': leopardPad,
  'mousepad.deskmat': deskMat,
  'mousepad.rgb': rgbMat,
  'lamp.globe': globeLamp,
  'lamp.arm': armLamp,
  'lamp.lava': lavaLamp,
  'lamp.mushroom': mushroomLamp,
  'lamp.neon': neonSign,
  'lamp.star': starLantern,
  'plant.cactus': cactus,
  'plant.succulents': succulents,
  'plant.flowers': flowers,
  'plant.bonsai': bonsai,
  'plant.minitree': miniTree,
  'drink.coffee': coffeeCup,
  'drink.bottle': waterBottle,
  'drink.tea': teaSet,
  'drink.cocoa': cocoaMug,
  'drink.espresso': espressoMachine,
  'drink.goblet': goblet,
  'audio.radio': radio,
  'audio.headphones': headphoneStand,
  'audio.speakers': speakers,
  'audio.turntable': turntable,
  'deco.duck': duck,
  'deco.photo': photoFrame,
  'deco.cat': cat,
  'deco.robot': robot,
  'deco.globe': deskGlobe,
  'deco.cradle': cradle,
  'deco.trophy': trophy,
  'deco.snowglobe': snowGlobe,
  'deco.nutcracker': nutcracker,
  'deco.gingerhouse': gingerHouse,
  'deco.nameplate': namePlate,
  'gadget.clock': deskClock,
  'gadget.phone': phoneStand,
  'gadget.console': handheldConsole,
  'gadget.laptop': laptop,
  'gadget.banhammer': banHammer,
  ...Object.fromEntries(Object.entries(DESK_GOODS).map(([id, maker]): [string, Builder] => [
    id, ({ materials, geometries }) => make(maker, materials, geometries, id),
  ])),
};

/** The slot an item id goes in, in whatever colour it is, or null for an id this app does not know. */
export function itemSlot(id: string): DeskSlot | null {
  const { item, color } = splitColor(id);
  if (!Object.prototype.hasOwnProperty.call(ITEMS, item)) return null;
  if (color !== null && colorsOf(item).length === 0) return null;
  const slot = id.slice(0, id.indexOf('.'));
  return (DESK_SLOTS as readonly string[]).includes(slot) ? slot as DeskSlot : null;
}

/** Builds one item the app knows, or null. */
export function buildItem(id: string, ctx: ItemContext): Part | null {
  if (!itemSlot(id)) return null;
  const { item, color } = splitColor(id);
  return ITEMS[item]({ ...ctx, color });
}

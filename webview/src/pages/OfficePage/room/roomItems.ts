import * as THREE from 'three';
import { RODS, type Game } from '../foosball/sim';
import { ROOM_GOODS } from './goods';
import { make } from './kit';
import type { Geometries, Materials, RoomPalette } from './materials';
import { buildModel } from './models';
import { buildBookshelf, buildRug, mesh, seeded } from './props';
import { drawNotes, FACE, type BoardNote, type BoardSide } from './whiteboard';

/**
 * What can be bought for the office itself and stood in its lounge (the office server's `catalog.json`
 * items with `"area": "room"`): seats, big plants, furniture, lamps and a few fun things. Each is built
 * with its foot on the floor at the origin, facing +z, in the room's clay look. Everyone sees them;
 * only the one who bought a thing may move it or put it away.
 */

export const ROOM_SLOTS = ['seating', 'greenery', 'furniture', 'lighting', 'fun'] as const;
export type RoomSlot = typeof ROOM_SLOTS[number];

export interface RoomItemContext {
  palette: RoomPalette;
  materials: Materials;
  geometries: Geometries;
  /** A material of this thing only, released when it goes. */
  own<T extends THREE.Material>(material: T): T;
}

export interface RoomPart {
  object: THREE.Object3D;
  /** Moves what moves (fish, lights), `time` in seconds. */
  update?(time: number): void;
  /** The foosball table: the game played on it as it is now, or null for none. */
  show?(game: Game | null): void;
  /** The whiteboard: the notes on one of its faces, or null while nobody can write there. */
  write?(side: BoardSide, notes: readonly BoardNote[] | null): void;
  /** A lamp, the light reindeer or the fire: lit, or turned off ({@link canSwitch}). It is built lit. */
  setOn?(on: boolean): void;
}

type Builder = (ctx: RoomItemContext) => RoomPart;

function at<T extends THREE.Object3D>(object: T, x: number, y: number, z: number): T {
  object.position.set(x, y, z);
  return object;
}

function cylinder(g: Geometries, top: number, bottom: number, height: number, segments = 14): THREE.CylinderGeometry {
  return g.get(`cyl:${top}:${bottom}:${height}:${segments}`, () => new THREE.CylinderGeometry(top, bottom, height, segments));
}

function sphere(g: Geometries, radius: number, w = 16, h = 12): THREE.SphereGeometry {
  return g.get(`sph:${radius}:${w}:${h}`, () => new THREE.SphereGeometry(radius, w, h));
}

/** A lamp shade's material while it is lit, and while it is off. */
function lampLight({ palette, materials }: RoomItemContext, off: string, lit: string): { on: THREE.Material; off: THREE.Material } {
  return { on: materials.glow(palette.night ? lit : '#fff1cf'), off: materials.matte(off) };
}

/**
 * The light a lamp throws, at `y` over the floor: in the evening only, when it shows. Turned off it
 * stays with no strength, since taking a light away would have every material of the room made anew.
 */
function thrownLight({ palette }: RoomItemContext, object: THREE.Group, color: string, strength: number, x: number, y: number, z: number): (share: number) => void {
  if (!palette.night) return () => {};
  const light = at(new THREE.PointLight(color, strength, 5, 1.7), x, y, z);
  object.add(light);
  return share => {
    light.intensity = strength * share;
  };
}

/** A colour that walks around the colour wheel. */
function cycle(material: THREE.MeshBasicMaterial, time: number, offset: number, lightness = 0.6): void {
  material.color.setHSL(((time * 0.15 + offset) % 1 + 1) % 1, 0.8, lightness);
}

/** A floor pot for a big plant. */
function floorPot(ctx: RoomItemContext, radius: number, height: number, color: string): THREE.Group {
  const { materials: m, geometries: g } = ctx;
  const group = new THREE.Group();
  group.add(at(mesh(cylinder(g, radius, radius * 0.78, height, 16), m.matte(color)), 0, height / 2, 0));
  group.add(at(mesh(cylinder(g, radius * 1.04, radius * 1.04, 0.04, 16), m.matte(color)), 0, height - 0.02, 0));
  group.add(at(mesh(cylinder(g, radius * 0.92, radius * 0.92, 0.02, 16), m.matte('#5a4334')), 0, height - 0.01, 0));
  return group;
}

// --- seating ------------------------------------------------------------------------------------

function beanbag({ materials: m, geometries: g }: RoomItemContext): RoomPart {
  const object = new THREE.Group();
  const cloth = m.matte('#e0815c');
  const body = mesh(sphere(g, 0.42, 20, 14), cloth);
  body.scale.set(1.1, 0.62, 1.05);
  body.position.y = 0.26;
  object.add(body);
  // The dent someone left in it.
  const back = mesh(sphere(g, 0.3, 16, 12), cloth);
  back.scale.set(1.1, 0.8, 0.6);
  back.position.set(0, 0.42, -0.2);
  object.add(back);
  return { object };
}

/** One seat of an armchair or a sofa: a cushion `width` wide, `seats` of them side by side. */
function upholstered({ materials: m, geometries: g, palette }: RoomItemContext, width: number, seats: number, color: string): RoomPart {
  const object = new THREE.Group();
  const cloth = m.matte(color);
  const cushion = m.matte(palette.night ? '#6c6a82' : '#f1e6d2');
  const depth = 0.78;
  object.add(at(mesh(g.roundBox(width, 0.24, depth, 0.06), cloth), 0, 0.2, 0));
  object.add(at(mesh(g.roundBox(width, 0.6, 0.18, 0.07), cloth), 0, 0.5, -depth / 2 + 0.09));
  for (const side of [-1, 1]) {
    object.add(at(mesh(g.roundBox(0.16, 0.42, depth, 0.06), cloth), side * (width / 2 - 0.08), 0.37, 0));
  }
  const inner = width - 0.32;
  const each = inner / seats;
  for (let i = 0; i < seats; i += 1) {
    object.add(at(mesh(g.roundBox(each - 0.03, 0.12, depth - 0.24, 0.05), cushion), -inner / 2 + each * (i + 0.5), 0.37, 0.05));
  }
  const leg = cylinder(g, 0.025, 0.02, 0.08, 8);
  for (const x of [-width / 2 + 0.1, width / 2 - 0.1]) {
    for (const z of [-depth / 2 + 0.1, depth / 2 - 0.1]) object.add(at(mesh(leg, m.matte('#3a2c22')), x, 0.04, z));
  }
  return { object };
}

function armchair(ctx: RoomItemContext): RoomPart {
  return upholstered(ctx, 0.9, 1, '#5d8fbf');
}

function sofa(ctx: RoomItemContext): RoomPart {
  return upholstered(ctx, 1.9, 3, '#7a9b74');
}

/** A wooden rocking chair with a cushion and a blanket over its back. */
function rockingChair({ materials: m, geometries: g }: RoomItemContext): RoomPart {
  const object = new THREE.Group();
  const wood = m.matte('#9a6a42');
  // A rocker is a shallow arc: part of a large ring standing in the y-z plane, its lowest point on the floor.
  const radius = 1.1;
  const sweep = 0.9;
  const rocker = g.get('rocker', () => new THREE.TorusGeometry(radius, 0.024, 6, 20, sweep).rotateZ(-Math.PI / 2 - sweep / 2).rotateY(Math.PI / 2));
  for (const x of [-0.27, 0.27]) {
    object.add(at(mesh(rocker, wood), x, radius + 0.024, 0));
    for (const z of [-0.22, 0.24]) {
      const foot = radius + 0.024 - Math.sqrt(radius ** 2 - z ** 2);
      object.add(at(mesh(cylinder(g, 0.02, 0.02, 0.4, 8), wood), x, foot + 0.2, z));
    }
    object.add(at(mesh(cylinder(g, 0.018, 0.018, 0.24, 8), wood), x, 0.56, 0.22));
    object.add(at(mesh(g.roundBox(0.07, 0.035, 0.56, 0.015), wood), x, 0.69, 0.02));
  }
  object.add(at(mesh(g.roundBox(0.62, 0.05, 0.56, 0.02), wood), 0, 0.43, 0));
  object.add(at(mesh(g.roundBox(0.52, 0.07, 0.48, 0.03), m.matte('#c9573f')), 0, 0.48, 0.02));
  const back = at(new THREE.Group(), 0, 0.44, -0.25);
  back.rotation.x = -0.24;
  for (const x of [-0.28, 0.28]) back.add(at(mesh(cylinder(g, 0.022, 0.022, 0.82, 8), wood), x, 0.41, 0));
  for (const x of [-0.17, -0.06, 0.06, 0.17]) back.add(at(mesh(g.box(0.045, 0.62, 0.016), wood), x, 0.38, 0));
  back.add(at(mesh(g.roundBox(0.64, 0.14, 0.04, 0.02), wood), 0, 0.76, 0));
  // The blanket: over the top rail, down in front and behind, in three stripes.
  for (const [x, color] of [[-0.11, '#f1e6d2'], [0, '#3f7f78'], [0.11, '#f1e6d2']] as const) {
    back.add(at(mesh(g.roundBox(0.112, 0.4, 0.016, 0.006), m.matte(color)), x, 0.66, 0.031));
    back.add(at(mesh(g.roundBox(0.112, 0.02, 0.08, 0.008), m.matte(color)), x, 0.842, 0));
    back.add(at(mesh(g.roundBox(0.112, 0.3, 0.016, 0.006), m.matte(color)), x, 0.7, -0.031));
  }
  object.add(back);
  return { object };
}

// --- greenery -----------------------------------------------------------------------------------

function monstera(ctx: RoomItemContext): RoomPart {
  const { materials: m, geometries: g } = ctx;
  const object = floorPot(ctx, 0.2, 0.36, '#f1ece3');
  const random = seeded(41);
  const leaf = sphere(g, 0.2, 14, 8);
  const stem = cylinder(g, 0.012, 0.016, 1, 6);
  const greens = ['#3f8a55', '#4a9a5e', '#2f7a48'];
  for (let i = 0; i < 8; i += 1) {
    const a = (i / 8) * Math.PI * 2 + random() * 0.5;
    const reach = 0.25 + random() * 0.2;
    const height = 0.75 + random() * 0.45;
    const holder = at(new THREE.Group(), 0, 0.34, 0);
    holder.rotation.y = a;
    const s = mesh(stem, m.matte('#4f8a4a'));
    s.scale.y = height;
    s.position.set(0, height / 2, reach / 2);
    s.rotation.x = Math.atan2(reach, height);
    holder.add(s);
    const l = mesh(leaf, m.matte(greens[i % greens.length], true));
    l.scale.set(1, 0.12, 1.35);
    l.position.set(0, height, reach + 0.12);
    l.rotation.x = 0.45 + random() * 0.3;
    holder.add(l);
    object.add(holder);
  }
  return { object };
}

function ficus(ctx: RoomItemContext): RoomPart {
  const { materials: m, geometries: g } = ctx;
  const object = floorPot(ctx, 0.17, 0.32, '#d0805b');
  object.add(at(mesh(cylinder(g, 0.03, 0.045, 1.0, 8), m.matte('#7a5a3e')), 0, 0.8, 0));
  const random = seeded(17);
  const crown = g.get('ficusCrown', () => new THREE.IcosahedronGeometry(0.28, 1));
  for (let i = 0; i < 5; i += 1) {
    const a = (i / 5) * Math.PI * 2;
    const c = mesh(crown, m.matte(i % 2 === 0 ? '#5fae6e' : '#4a9a5e', true));
    c.position.set(Math.cos(a) * 0.17, 1.35 + random() * 0.25, Math.sin(a) * 0.17);
    c.scale.setScalar(0.8 + random() * 0.4);
    object.add(c);
  }
  object.add(at(mesh(crown, m.matte('#78c07f', true)), 0, 1.62, 0));
  return { object };
}

function palm(ctx: RoomItemContext): RoomPart {
  const { materials: m, geometries: g } = ctx;
  const object = floorPot(ctx, 0.2, 0.34, '#8fa7b8');
  const bark = m.matte('#9a7752');
  let y = 0.34;
  for (let i = 0; i < 6; i += 1) {
    const r = 0.06 - i * 0.005;
    object.add(at(mesh(cylinder(g, r - 0.008, r, 0.2, 8), bark), Math.sin(i * 0.4) * 0.02, y + 0.1, 0));
    y += 0.19;
  }
  const frond = g.get('frond', () => new THREE.BoxGeometry(0.16, 0.015, 0.75).translate(0, 0, 0.37));
  for (let i = 0; i < 8; i += 1) {
    const holder = at(new THREE.Group(), 0, y, 0);
    holder.rotation.y = (i / 8) * Math.PI * 2;
    const f = mesh(frond, m.matte(i % 2 === 0 ? '#4a9a5e' : '#5fae6e', true));
    f.rotation.x = 0.55 + (i % 3) * 0.12;
    holder.add(f);
    object.add(holder);
  }
  return { object };
}

// --- furniture ----------------------------------------------------------------------------------

function rug({ materials: m, palette }: RoomItemContext): RoomPart {
  const object = new THREE.Group();
  object.add(buildRug(2.2, 1.5, palette.night ? '#6a4f6e' : '#c97f63', m));
  const inner = buildRug(1.8, 1.1, palette.night ? '#86708a' : '#f1d9b8', m);
  inner.position.y = 0.006;
  object.add(inner);
  return { object };
}

function coffeeTable({ materials: m, geometries: g, palette }: RoomItemContext): RoomPart {
  const object = new THREE.Group();
  const wood = m.matte(palette.wood);
  object.add(at(mesh(g.roundBox(1.1, 0.06, 0.6, 0.02), wood), 0, 0.42, 0));
  object.add(at(mesh(g.roundBox(1.0, 0.03, 0.5, 0.01), wood), 0, 0.12, 0));
  const leg = cylinder(g, 0.025, 0.025, 0.4, 8);
  for (const x of [-0.48, 0.48]) for (const z of [-0.24, 0.24]) object.add(at(mesh(leg, wood), x, 0.2, z));
  object.add(at(mesh(g.roundBox(0.26, 0.04, 0.2, 0.01), m.matte('#4c7be8')), -0.25, 0.47, 0.05));
  object.add(at(mesh(cylinder(g, 0.045, 0.04, 0.09, 12), m.matte('#f4f1ea')), 0.3, 0.495, -0.05));
  return { object };
}

/** What is written on one face of the whiteboard, on a canvas made once someone can write there. */
function writtenFace({ geometries: g, own }: RoomItemContext, object: THREE.Group, side: BoardSide): (notes: readonly BoardNote[] | null) => void {
  let face: { mesh: THREE.Mesh; context: CanvasRenderingContext2D | null; texture: THREE.CanvasTexture } | null = null;
  let drawn: string | null = null;
  return notes => {
    const key = JSON.stringify(notes?.map(({ id, text, pen, name }) => [id, text, pen, name]) ?? null);
    if (key === drawn) return;
    drawn = key;
    if (notes !== null && !face) {
      const canvas = document.createElement('canvas');
      canvas.width = FACE.width;
      canvas.height = FACE.height;
      const texture = new THREE.CanvasTexture(canvas);
      texture.colorSpace = THREE.SRGBColorSpace;
      texture.anisotropy = 8;
      const plane = g.get('whiteboard:face', () => new THREE.PlaneGeometry(1.42, 0.87));
      const sheet = mesh(plane, own(new THREE.MeshStandardMaterial({ map: texture, roughness: 0.55 })), false);
      face = { mesh: at(sheet, 0, 1.3, side === 'front' ? 0.039 : -0.039), context: canvas.getContext('2d'), texture };
      // The back is turned about, so it reads from left to right for who stands behind the board.
      if (side === 'back') sheet.rotation.y = Math.PI;
      object.add(sheet);
    }
    if (!face) return;
    face.mesh.visible = notes !== null;
    if (notes === null || !face.context) return;
    drawNotes(face.context, notes);
    face.texture.needsUpdate = true;
  };
}

function whiteboard(ctx: RoomItemContext): RoomPart {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const frame = m.matte('#c9ccd2');
  object.add(at(mesh(g.roundBox(1.5, 0.95, 0.06, 0.02), frame), 0, 1.3, 0));
  for (const z of [0.032, -0.032]) object.add(at(mesh(g.box(1.42, 0.87, 0.01), m.matte('#fbfbf8'), false), 0, 1.3, z));
  const marks = [['#4c7be8', -0.35, 1.5, 0.5], ['#e0625c', 0.2, 1.38, 0.6], ['#3fb468', -0.2, 1.2, 0.4], ['#2b2f36', 0.3, 1.05, 0.35]] as const;
  // Nobody can write on it: a few lines of its own.
  const lines = new THREE.Group();
  for (const [color, x, y, w] of marks) lines.add(at(mesh(g.box(w, 0.025, 0.006), m.matte(color), false), x, y, 0.04));
  object.add(lines);
  for (const z of [0.05, -0.05]) object.add(at(mesh(g.box(0.9, 0.03, 0.08), frame), 0, 0.81, z));
  for (const side of [-1, 1]) {
    object.add(at(mesh(g.box(0.05, 1.8, 0.05), frame), side * 0.72, 0.9, -0.02));
    object.add(at(mesh(g.roundBox(0.08, 0.05, 0.55, 0.02), frame), side * 0.72, 0.025, -0.02));
  }
  const faces = { front: writtenFace(ctx, object, 'front'), back: writtenFace(ctx, object, 'back') };
  return {
    object,
    write(side, notes) {
      if (side === 'front') lines.visible = notes === null;
      faces[side](notes);
    },
  };
}

function bookcase({ materials: m, geometries: g, palette }: RoomItemContext): RoomPart {
  const shelf = buildBookshelf(1.2, palette, m, g);
  // Its middle at the origin, its back toward -z.
  shelf.position.z = -0.18;
  const object = new THREE.Group();
  object.add(shelf);
  return { object };
}

/** A brick fireplace with a fire that flickers, a garland and three stockings. */
function fireplace(ctx: RoomItemContext): RoomPart {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const brick = m.matte('#a8553f');
  const pale = m.matte('#bd6a50');
  const stone = m.matte('#d9d2c6');
  object.add(at(mesh(g.roundBox(1.5, 0.08, 0.62, 0.02), stone), 0, 0.04, 0.06));
  for (const side of [-1, 1]) object.add(at(mesh(g.box(0.32, 0.86, 0.4), brick), side * 0.5, 0.51, 0));
  object.add(at(mesh(g.box(1.32, 0.24, 0.4), brick), 0, 1.02, 0));
  object.add(at(mesh(g.box(0.7, 0.86, 0.05), m.matte('#2a2422')), 0, 0.5, -0.17));
  object.add(at(mesh(g.box(0.7, 0.02, 0.34), m.matte('#2a2422')), 0, 0.09, 0));
  // Some bricks stand out a little from the wall.
  const one = g.roundBox(0.14, 0.055, 0.02, 0.006);
  for (const [x, y] of [[-0.55, 0.2], [-0.42, 0.33], [-0.57, 0.5], [-0.44, 0.7], [0.43, 0.24], [0.57, 0.38], [0.45, 0.56], [0.56, 0.74], [-0.2, 0.96], [0.12, 0.95], [0.5, 1.06]] as const) {
    object.add(at(mesh(one, pale), x, y, 0.2));
  }
  const mantel = 1.18;
  object.add(at(mesh(g.roundBox(1.56, 0.08, 0.52, 0.02), m.matte('#7a4f31')), 0, mantel, 0.03));
  const log = cylinder(g, 0.05, 0.05, 0.42, 10);
  for (const [y, z, turn] of [[0.15, 0.04, 0.15], [0.15, -0.07, -0.2], [0.23, -0.01, 0.5]] as const) {
    const piece = mesh(log, m.matte('#5a3a26'));
    piece.rotation.set(0, turn, Math.PI / 2, 'YXZ');
    object.add(at(piece, 0, y, z));
  }
  const flame = g.get('flame', () => new THREE.ConeGeometry(0.075, 0.34, 8).translate(0, 0.17, 0));
  const flames = ([[-0.13, 0.75, '#ff7a2e'], [0, 1.1, '#ff9a3a'], [0.13, 0.85, '#ff7a2e'], [-0.05, 0.6, '#ffd45c'], [0.07, 0.65, '#ffd45c']] as const).map(([x, size, color], i) => {
    const piece = mesh(flame, m.glow(color), false, false);
    object.add(at(piece, x, 0.22, i > 2 ? 0.06 : -0.01));
    return { piece, size };
  });
  // The garland along the mantel, with lights, and the stockings under it.
  const needles = g.get('garland', () => new THREE.IcosahedronGeometry(0.055, 0));
  const lights = ['#ffd54a', '#ff6b6b', '#6bb8ff', '#8dff9a'];
  for (let i = 0; i <= 14; i += 1) {
    const x = -0.72 + i * 0.103;
    const y = mantel - 0.03 - Math.abs(Math.sin((i / 14) * Math.PI * 3)) * 0.07;
    object.add(at(mesh(needles, m.matte(i % 2 ? '#2e7d43' : '#3b8c50', true)), x, y, 0.29));
    if (i % 2 === 0) object.add(at(mesh(sphere(g, 0.017, 8, 6), m.glow(lights[(i / 2) % 4]), false, false), x, y - 0.01, 0.345));
  }
  const sock = ['#c0302f', '#f4ede0', '#2e7d43'];
  sock.forEach((color, i) => {
    const hung = at(new THREE.Group(), -0.45 + i * 0.45, 0.86, 0.3);
    hung.add(mesh(g.roundBox(0.1, 0.2, 0.05, 0.02), m.matte(color)));
    hung.add(at(mesh(g.roundBox(0.16, 0.08, 0.05, 0.03), m.matte(color)), 0.035, -0.11, 0));
    hung.add(at(mesh(g.roundBox(0.12, 0.05, 0.065, 0.015), m.matte(i === 1 ? '#c0302f' : '#fffaf2')), 0, 0.1, 0));
    hung.rotation.z = (i - 1) * 0.05;
    object.add(hung);
  });
  for (const [x, h] of [[-0.6, 0.16], [-0.5, 0.11], [0.58, 0.14]] as const) {
    object.add(at(mesh(cylinder(g, 0.028, 0.028, h, 10), m.matte('#f6efe2')), x, mantel + 0.04 + h / 2, 0));
    object.add(at(mesh(g.get('candle', () => new THREE.ConeGeometry(0.012, 0.045, 8)), m.glow('#ffcf6b'), false, false), x, mantel + 0.06 + h, 0));
  }
  let lit = true;
  const glow = thrownLight(ctx, object, '#ff9a4a', 7, 0, 0.45, 0.55);
  const update = (time: number) => {
    if (!lit) return;
    glow(1 + Math.sin(time * 9) * 0.1 + Math.sin(time * 5.3) * 0.08);
    flames.forEach(({ piece, size }, i) => {
      const flicker = Math.sin(time * 7 + i * 2.1) * 0.14 + Math.sin(time * 11.3 + i) * 0.09;
      piece.scale.set(1 - flicker * 0.4, size * (1 + flicker), 1 - flicker * 0.4);
      piece.rotation.z = Math.sin(time * 4.3 + i * 1.7) * 0.09;
    });
  };
  update(0);
  return {
    object,
    update,
    setOn(on) {
      lit = on;
      for (const { piece } of flames) piece.visible = on;
      glow(on ? 1 : 0);
    },
  };
}

// --- lighting -----------------------------------------------------------------------------------

/** A standing reindeer of white wire with warm lights along it, some of them twinkling. */
function lightReindeer(ctx: RoomItemContext): RoomPart {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const shades = lampLight(ctx, '#f4ecdc', '#ffe9bd');
  // By day the wire is white lit or not; its bulbs tell.
  const wire = ctx.palette.night ? shades.on : shades.off;
  const wires: THREE.Mesh[] = [];
  let lit = true;
  const bulbs: THREE.Mesh[] = [];
  const on = m.glow('#ffd062');
  const off = m.matte('#b9ab8c');
  const up = new THREE.Vector3(0, 1, 0);
  /** A bar from `a` to `b`, `thick` at its ends, with `lights` bulbs along it. */
  const bar = (a: readonly [number, number, number], b: readonly [number, number, number], from: number, to: number, lights = 0) => {
    const start = new THREE.Vector3(...a);
    const way = new THREE.Vector3(...b).sub(start);
    const length = Math.round(way.length() * 1000) / 1000;
    const piece = mesh(cylinder(g, to, from, length, 8), wire);
    piece.position.copy(start).addScaledVector(way, 0.5);
    piece.quaternion.setFromUnitVectors(up, way.clone().normalize());
    object.add(piece);
    wires.push(piece);
    for (let i = 0; i < lights; i += 1) {
      const bulb = mesh(sphere(g, 0.02, 8, 6), on, false, false);
      bulb.position.copy(start).addScaledVector(way, (i + 0.5) / lights);
      bulb.position.x += (i % 2 ? 1 : -1) * (from + 0.008);
      object.add(bulb);
      bulbs.push(bulb);
    }
  };
  const body = mesh(g.get('deerBody', () => new THREE.CapsuleGeometry(0.15, 0.42, 6, 14).rotateX(Math.PI / 2)), wire);
  object.add(at(body, 0, 0.82, 0));
  for (const x of [-0.09, 0.09]) {
    bar([x, 0.75, 0.24], [x * 1.1, 0, 0.27], 0.035, 0.02, 4);
    bar([x, 0.75, -0.24], [x * 1.1, 0, -0.27], 0.04, 0.02, 4);
    // An antler: a beam that sweeps back and out, with two points forward.
    bar([x * 0.5, 1.42, 0.44], [x * 2.2, 1.72, 0.36], 0.014, 0.012, 1);
    bar([x * 2.2, 1.72, 0.36], [x * 2.9, 1.93, 0.42], 0.012, 0.008, 1);
    bar([x * 1.4, 1.58, 0.4], [x * 1.9, 1.7, 0.54], 0.01, 0.007);
    bar([x * 2.3, 1.75, 0.37], [x * 3.4, 1.82, 0.32], 0.01, 0.007);
    const ear = mesh(g.get('deerEar', () => new THREE.ConeGeometry(0.03, 0.11, 6)), wire);
    ear.rotation.z = -Math.sign(x) * 1.25;
    wires.push(ear);
    object.add(at(ear, x * 1.35, 1.39, 0.42));
  }
  bar([0, 0.88, 0.28], [0, 1.32, 0.45], 0.085, 0.06, 3);
  const head = mesh(g.get('deerHead', () => new THREE.CapsuleGeometry(0.07, 0.14, 6, 12).rotateX(Math.PI / 2)), wire);
  head.rotation.x = 0.28;
  object.add(at(head, 0, 1.35, 0.53));
  object.add(at(mesh(sphere(g, 0.033, 10, 8), m.glow('#ff4a3d'), false, false), 0, 1.32, 0.68));
  const tail = mesh(sphere(g, 0.05, 8, 6), wire);
  object.add(at(tail, 0, 0.9, -0.36));
  wires.push(body, head, tail);
  for (let i = 0; i < 12; i += 1) {
    const a = (i / 12) * Math.PI * 2;
    const bulb = mesh(sphere(g, 0.02, 8, 6), on, false, false);
    bulb.position.set(Math.cos(a) * 0.155, 0.82 + Math.sin(a) * 0.155, -0.18 + (i % 3) * 0.18);
    object.add(bulb);
    bulbs.push(bulb);
  }
  // A red scarf, so it does not vanish against a pale wall by day.
  const scarf = mesh(g.get('deerScarf', () => new THREE.TorusGeometry(0.085, 0.032, 8, 18).rotateX(Math.PI / 2 - 0.37)), m.matte('#c0302f'));
  object.add(at(scarf, 0, 1.12, 0.37));
  object.add(at(mesh(g.roundBox(0.06, 0.2, 0.025, 0.01), m.matte('#c0302f')), 0.05, 1.01, 0.43));
  return {
    object,
    update(time) {
      if (!lit) return;
      bulbs.forEach((bulb, i) => {
        bulb.material = Math.sin(time * 2.1 + i * 2.7) > -0.55 ? on : off;
      });
    },
    setOn(next) {
      lit = next;
      for (const bulb of bulbs) bulb.material = next ? on : off;
      for (const piece of wires) piece.material = next ? wire : shades.off;
    },
  };
}

function floorLamp(ctx: RoomItemContext): RoomPart {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const metal = m.matte('#2b2f36');
  object.add(at(mesh(cylinder(g, 0.18, 0.2, 0.04, 18), metal), 0, 0.02, 0));
  object.add(at(mesh(cylinder(g, 0.015, 0.015, 1.5, 8), metal), 0, 0.79, 0));
  const light = lampLight(ctx, '#e3d6b8', '#ffe2a8');
  const shade = at(mesh(cylinder(g, 0.16, 0.24, 0.32, 18), light.on), 0, 1.62, 0);
  object.add(shade);
  const glow = thrownLight(ctx, object, '#ffd28a', 7, 0, 1.4, 0);
  return {
    object,
    setOn(on) {
      shade.material = on ? light.on : light.off;
      glow(on ? 1 : 0);
    },
  };
}

function arcLamp(ctx: RoomItemContext): RoomPart {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  object.add(at(mesh(g.roundBox(0.34, 0.1, 0.34, 0.03), m.matte('#eae6df')), 0, 0.05, 0));
  // A pole up to 1.05, then a half circle of 0.8 that bends forward over what stands in front of it:
  // the torus's arc turned into the y-z plane, from the pole's top (angle π) down to angle 0.5.
  const radius = 0.8;
  const from = 0.5;
  const arc = mesh(g.get('lampArc', () => new THREE.TorusGeometry(radius, 0.022, 6, 28, Math.PI - from)), m.shiny('#c9ccd2'));
  arc.rotation.set(0, -Math.PI / 2, from);
  arc.position.set(0, 1.05, radius);
  object.add(at(mesh(cylinder(g, 0.022, 0.022, 1.0, 8), m.shiny('#c9ccd2')), 0, 0.55, 0));
  object.add(arc);
  const light = lampLight(ctx, '#d8dde3', '#ffe2a8');
  const shade = mesh(g.get('lampDome', () => new THREE.SphereGeometry(0.2, 18, 10, 0, Math.PI * 2, 0, Math.PI / 2)), light.on);
  shade.position.set(0, 1.05 + radius * Math.sin(from) - 0.08, radius + radius * Math.cos(from));
  object.add(shade);
  const glow = thrownLight(ctx, object, '#ffd28a', 7, 0, shade.position.y - 0.1, shade.position.z);
  return {
    object,
    setOn(on) {
      shade.material = on ? light.on : light.off;
      glow(on ? 1 : 0);
    },
  };
}

// --- fun ----------------------------------------------------------------------------------------

function aquarium(ctx: RoomItemContext): RoomPart {
  const { materials: m, geometries: g, palette } = ctx;
  const object = new THREE.Group();
  object.add(at(mesh(g.roundBox(1.15, 0.7, 0.46, 0.03), m.matte(palette.night ? '#3a3f4a' : '#2f343c')), 0, 0.35, 0));
  const water = ctx.own(new THREE.MeshStandardMaterial({ color: '#5fb6e8', transparent: true, opacity: 0.45, roughness: 0.1 }));
  object.add(at(mesh(g.box(1.08, 0.52, 0.4), water, false, false), 0, 0.97, 0));
  object.add(at(mesh(g.box(1.06, 0.06, 0.38), m.matte('#e7d3a1')), 0, 0.74, 0));
  object.add(at(mesh(g.roundBox(1.12, 0.05, 0.44, 0.01), m.matte('#2b2f36')), 0, 1.25, 0));
  const weed = cylinder(g, 0.015, 0.03, 0.3, 6);
  for (const x of [-0.38, -0.3, 0.35]) object.add(at(mesh(weed, m.matte('#3f8a55')), x, 0.9, -0.08));
  const fishBody = g.get('fish', () => new THREE.SphereGeometry(0.05, 10, 8));
  const tail = g.get('fishTail', () => new THREE.ConeGeometry(0.035, 0.06, 6).rotateZ(Math.PI / 2));
  const fish: { group: THREE.Group; offset: number; y: number; z: number; speed: number }[] = [];
  const colors = ['#f0a660', '#e0625c', '#f4d36e', '#86b8e8'];
  for (let i = 0; i < 4; i += 1) {
    const group = new THREE.Group();
    const body = mesh(fishBody, m.matte(colors[i]));
    body.scale.set(1.5, 1, 0.7);
    group.add(body);
    group.add(at(mesh(tail, m.matte(colors[i])), -0.09, 0, 0));
    object.add(group);
    fish.push({ group, offset: i * 1.7, y: 0.85 + (i % 3) * 0.1, z: -0.1 + (i % 2) * 0.18, speed: 0.35 + i * 0.07 });
  }
  const update = (time: number) => {
    for (const f of fish) {
      const phase = time * f.speed + f.offset;
      const x = Math.sin(phase) * 0.42;
      f.group.position.set(x, f.y + Math.sin(phase * 2.3) * 0.03, f.z);
      // Facing the way it swims.
      f.group.rotation.y = Math.cos(phase) >= 0 ? 0 : Math.PI;
    }
  };
  update(0);
  return { object, update };
}

function jukebox(ctx: RoomItemContext): RoomPart {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const wood = m.matte('#8a3f3a');
  object.add(at(mesh(g.roundBox(0.72, 1.25, 0.48, 0.05), wood), 0, 0.625, 0));
  const top = mesh(g.get('jukeTop', () => new THREE.CylinderGeometry(0.36, 0.36, 0.48, 24, 1, false, 0, Math.PI)), wood);
  top.rotation.set(Math.PI / 2, Math.PI / 2, 0);
  top.position.y = 1.25;
  object.add(top);
  const lights: THREE.MeshBasicMaterial[] = [];
  for (let i = 0; i < 3; i += 1) {
    const light = ctx.own(new THREE.MeshBasicMaterial({ color: '#ff8a5c' }));
    lights.push(light);
    object.add(at(mesh(g.box(0.05, 1.1, 0.02), light, false), -0.3 + i * 0.3, 0.7, 0.245));
  }
  object.add(at(mesh(g.box(0.42, 0.3, 0.02), m.glow('#f7e7b8'), false), 0, 1.02, 0.245));
  object.add(at(mesh(g.box(0.46, 0.34, 0.02), m.matte('#2b2f36'), false), 0, 0.42, 0.245));
  const update = (time: number) => lights.forEach((light, i) => cycle(light, time, i * 0.22));
  update(0);
  return { object, update };
}

/**
 * The foosball table: eight rods with their men where the game has them (../foosball/sim), so whoever
 * plays on it is seen to play. At rest every rod hangs in its middle and no ball lies on it.
 */
function foosball({ materials: m, geometries: g, palette }: RoomItemContext): RoomPart {
  const object = new THREE.Group();
  const wood = m.matte(palette.wood);
  object.add(at(mesh(g.roundBox(1.3, 0.22, 0.75, 0.03), wood), 0, 0.78, 0));
  object.add(at(mesh(g.box(1.18, 0.01, 0.63), m.matte('#3fb468'), false), 0, 0.895, 0));
  const leg = g.box(0.08, 0.68, 0.08);
  for (const x of [-0.58, 0.58]) for (const z of [-0.31, 0.31]) object.add(at(mesh(leg, wood), x, 0.34, z));
  // The walls round the pitch, low enough to see it over them from the side.
  for (const z of [-0.345, 0.345]) object.add(at(mesh(g.box(1.3, 0.08, 0.06), wood, false), 0, 0.92, z));
  for (const x of [-0.62, 0.62]) object.add(at(mesh(g.box(0.06, 0.08, 0.75), wood, false), x, 0.92, 0));
  const bar = cylinder(g, 0.009, 0.009, 1.05, 6);
  const player = g.box(0.034, 0.1, 0.034);
  const grip = cylinder(g, 0.022, 0.022, 0.1, 8);
  const teams = ['#e0625c', '#4c7be8'];
  const rods = RODS.map(spec => {
    const rod = new THREE.Group();
    rod.position.set(spec.x, 0.965, 0);
    const steel = mesh(bar, m.shiny('#c9ccd2'), false);
    steel.rotation.x = Math.PI / 2;
    rod.add(steel);
    for (const z of spec.men) rod.add(at(mesh(player, m.matte(teams[spec.side]), false), 0, -0.02, z));
    rod.add(at(mesh(grip, m.matte('#2b2f36'), false), 0, 0, spec.side === 0 ? 0.57 : -0.57).rotateX(Math.PI / 2));
    object.add(rod);
    return rod;
  });
  const ball = mesh(sphere(g, 0.022, 12, 8), m.matte('#fbf8ef'), false);
  ball.position.y = 0.922;
  ball.visible = false;
  object.add(ball);
  let game: Game | null = null;
  let last = 0;
  return {
    object,
    show(next) {
      if (next && !game) ball.position.set(next.ball.x, 0.922, next.ball.z);
      game = next;
      ball.visible = next !== null;
    },
    update(time) {
      // Ten pictures a second come in; between them everything glides on.
      const share = 1 - Math.exp(-Math.min(0.1, Math.max(0, time - last)) * 16);
      last = time;
      rods.forEach((rod, i) => {
        const to = game?.rods[i];
        const spec = RODS[i];
        rod.position.z += ((to?.z ?? 0) - rod.position.z) * share;
        rod.rotation.z += ((to?.angle ?? 0) * (spec.side === 0 ? 1 : -1) - rod.rotation.z) * share;
      });
      if (game) {
        ball.position.x += (game.ball.x - ball.position.x) * share;
        ball.position.z += (game.ball.z - ball.position.z) * share;
      }
    },
  };
}

function arcade(ctx: RoomItemContext): RoomPart {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const body = m.matte('#3c3f8f');
  object.add(at(mesh(g.roundBox(0.72, 1.7, 0.7, 0.04), body), 0, 0.85, -0.05));
  const panel = mesh(g.roundBox(0.72, 0.08, 0.32, 0.02), m.matte('#2b2f36'));
  panel.position.set(0, 0.98, 0.34);
  panel.rotation.x = 0.25;
  object.add(panel);
  object.add(at(mesh(cylinder(g, 0.012, 0.012, 0.1, 6), m.matte('#2b2f36')), -0.15, 1.06, 0.36));
  object.add(at(mesh(sphere(g, 0.03, 10, 8), m.matte('#e0625c')), -0.15, 1.11, 0.36));
  for (const [x, color] of [[0.08, '#f4d36e'], [0.16, '#3fb468'], [0.24, '#4c7be8']] as const) {
    object.add(at(mesh(cylinder(g, 0.022, 0.022, 0.03, 10), m.matte(color)), x, 1.04, 0.35));
  }
  const screen = ctx.own(new THREE.MeshBasicMaterial({ color: '#4cd3c2' }));
  const glass = mesh(g.box(0.56, 0.44, 0.01), screen, false);
  glass.position.set(0, 1.32, 0.31);
  glass.rotation.x = -0.12;
  object.add(glass);
  const marquee = ctx.own(new THREE.MeshBasicMaterial({ color: '#ff8a5c' }));
  object.add(at(mesh(g.box(0.62, 0.16, 0.02), marquee, false), 0, 1.62, 0.31));
  const update = (time: number) => {
    cycle(screen, time * 0.6, 0.45, 0.55);
    cycle(marquee, time, 0.05, 0.62);
  };
  update(0);
  return { object, update };
}

/** An upright piano with its stool in front and a sheet of music on it. */
function piano({ materials: m, geometries: g }: RoomItemContext): RoomPart {
  const object = new THREE.Group();
  const body = m.shiny('#26201e');
  const ivory = m.matte('#fbf8f0');
  const black = m.matte('#17181b');
  const z = -0.3;
  object.add(at(mesh(g.roundBox(1.46, 1.16, 0.36, 0.02), body), 0, 0.6, z));
  object.add(at(mesh(g.roundBox(1.52, 0.05, 0.42, 0.015), body), 0, 1.2, z));
  object.add(at(mesh(g.roundBox(1.46, 0.09, 0.3, 0.02), body), 0, 0.7, z + 0.3));
  for (const side of [-1, 1]) {
    object.add(at(mesh(g.roundBox(0.09, 0.14, 0.3, 0.02), body), side * 0.685, 0.79, z + 0.3));
    object.add(at(mesh(g.box(0.07, 0.66, 0.07), body), side * 0.68, 0.33, z + 0.39));
  }
  object.add(at(mesh(g.box(1.27, 0.02, 0.2), ivory), 0, 0.755, z + 0.32));
  // The black keys in their twos and threes over the white ones, and the gaps between those.
  const keys = 28;
  const wide = 1.27 / keys;
  const line = g.box(0.003, 0.004, 0.2);
  const sharp = g.box(wide * 0.55, 0.022, 0.12);
  for (let i = 1; i < keys; i += 1) {
    const x = -0.635 + i * wide;
    object.add(at(mesh(line, m.matte('#b9b3a6'), false, false), x, 0.765, z + 0.32));
    if (![0, 3].includes(i % 7)) object.add(at(mesh(sharp, black), x, 0.774, z + 0.28));
  }
  object.add(at(mesh(g.box(1.27, 0.012, 0.02), m.matte('#a32b2b'), false), 0, 0.77, z + 0.215));
  const sheet = at(new THREE.Group(), 0, 0.97, z + 0.215);
  sheet.rotation.x = -0.14;
  sheet.add(mesh(g.box(0.5, 0.02, 0.05), body).translateY(-0.13));
  for (const side of [-1, 1]) {
    sheet.add(at(mesh(g.box(0.18, 0.25, 0.006), ivory), side * 0.092, 0, 0));
    for (let i = 0; i < 5; i += 1) sheet.add(at(mesh(g.box(0.14, 0.006, 0.002), black, false, false), side * 0.092, 0.08 - i * 0.042, 0.0045));
  }
  object.add(sheet);
  const brass = m.shiny('#d9a93f');
  for (const x of [-0.08, 0, 0.08]) object.add(at(mesh(g.roundBox(0.04, 0.015, 0.1, 0.006), brass), x, 0.06, z + 0.21));
  for (const side of [-1, 1]) {
    object.add(at(mesh(cylinder(g, 0.03, 0.045, 0.02, 12), brass), side * 0.55, 1.235, z));
    object.add(at(mesh(cylinder(g, 0.016, 0.016, 0.16, 8), ivory), side * 0.55, 1.32, z));
  }
  object.add(at(mesh(g.roundBox(0.62, 0.09, 0.32, 0.03), m.matte('#8a2f35')), 0, 0.48, 0.42));
  object.add(at(mesh(g.roundBox(0.62, 0.04, 0.32, 0.01), body), 0, 0.42, 0.42));
  for (const x of [-0.26, 0.26]) for (const dz of [-0.11, 0.11]) object.add(at(mesh(cylinder(g, 0.022, 0.018, 0.4, 8), body), x, 0.2, 0.42 + dz));
  return { object };
}

/** The office's things by id, as `catalog.json` names them. */
/** The status lights of the server rack that blink: their colour and whether they are lit at a time. */
const RACK_LIGHTS: Readonly<Record<string, { color: string; lit: (time: number) => boolean }>> = {
  // Traffic: quick and uneven.
  ledB: { color: '#3ee07a', lit: time => Math.sin(time * 11) + Math.sin(time * 7.3) > 0 },
  // Disks at work: slower.
  ledC: { color: '#ffb23e', lit: time => Math.sin(time * 2.6) > -0.2 },
  ledD: { color: '#4aa8ff', lit: time => Math.sin(time * 5.2 + 1) > 0.3 },
  // The one red light: a short flash now and then.
  ledE: { color: '#ff4d4d', lit: time => time % 2.4 < 0.5 },
};

/**
 * The office admin's server rack, which the office server sells to no one else: designed in Blender
 * and baked (see ./models). Its steady lights are the room's; the blinking groups are its own.
 */
function serverRack(ctx: RoomItemContext): RoomPart {
  const lights = Object.entries(RACK_LIGHTS).map(([name, light]) => ({
    name,
    lit: light.lit,
    on: new THREE.Color(light.color),
    material: ctx.own(new THREE.MeshBasicMaterial({ color: light.color })),
  }));
  const object = buildModel('serverrack', ctx.materials, ctx.geometries, Object.fromEntries(lights.map(light => [light.name, light.material])));
  return {
    object,
    update(time) {
      for (const light of lights) light.material.color.copy(light.on).multiplyScalar(light.lit(time) ? 1 : 0.22);
    },
  };
}

export const ROOM_ITEMS: Readonly<Record<string, Builder>> = {
  'seating.beanbag': beanbag,
  'seating.armchair': armchair,
  'seating.rocking': rockingChair,
  'seating.sofa': sofa,
  'greenery.monstera': monstera,
  'greenery.ficus': ficus,
  'greenery.palm': palm,
  'furniture.rug': rug,
  'furniture.coffeetable': coffeeTable,
  'furniture.whiteboard': whiteboard,
  'furniture.bookcase': bookcase,
  'furniture.fireplace': fireplace,
  'lighting.floorlamp': floorLamp,
  'lighting.arclamp': arcLamp,
  'lighting.reindeer': lightReindeer,
  'fun.aquarium': aquarium,
  'fun.jukebox': jukebox,
  'fun.foosball': foosball,
  'fun.arcade': arcade,
  'fun.piano': piano,
  'fun.serverrack': serverRack,
  ...Object.fromEntries(Object.entries(ROOM_GOODS).map(([id, { make: maker, scale }]): [string, Builder] => [
    id, ({ materials, geometries }) => {
      const thing = make(maker, materials, geometries, id);
      thing.object.scale.setScalar(scale);
      return { object: new THREE.Group().add(thing.object), update: thing.update };
    },
  ])),
};

/** The kind of an office thing's id, or null for an id this app does not know. */
export function roomItemSlot(id: string): RoomSlot | null {
  if (!Object.prototype.hasOwnProperty.call(ROOM_ITEMS, id)) return null;
  const slot = id.slice(0, id.indexOf('.'));
  return (ROOM_SLOTS as readonly string[]).includes(slot) ? slot as RoomSlot : null;
}

/** Builds one office thing the app knows, or null. */
export function buildRoomItem(id: string, ctx: RoomItemContext): RoomPart | null {
  return roomItemSlot(id) ? ROOM_ITEMS[id](ctx) : null;
}

/** Whether a thing is turned on and off: the lamps, the light reindeer and the fire. */
export function canSwitch(id: string): boolean {
  return roomItemSlot(id) === 'lighting' || id === 'furniture.fireplace';
}

/** Whether a thing is a plant someone can water. */
export function canWater(id: string): boolean {
  return roomItemSlot(id) === 'greenery';
}

const RUGS: readonly string[] = ['furniture.rug', 'furniture.roundrug', 'furniture.stripedrug'];

/** A rug lies flat: other things may stand on it. */
export function liesFlat(id: string): boolean {
  return RUGS.includes(id);
}

import * as THREE from 'three';
import { RODS, type Game } from '../foosball/sim';
import type { Geometries, Materials, RoomPalette } from './materials';
import { buildModel } from './models';
import { buildBookshelf, buildRug, mesh, seeded } from './props';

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

/** Matte by day, lit in the evening: lamp shades. */
function lampLight({ palette, materials }: RoomItemContext, day: string, night: string): THREE.Material {
  return palette.night ? materials.glow(night) : materials.matte(day);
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

function whiteboard({ materials: m, geometries: g }: RoomItemContext): RoomPart {
  const object = new THREE.Group();
  const frame = m.matte('#c9ccd2');
  object.add(at(mesh(g.roundBox(1.5, 0.95, 0.06, 0.02), frame), 0, 1.3, 0));
  object.add(at(mesh(g.box(1.42, 0.87, 0.01), m.matte('#fbfbf8'), false), 0, 1.3, 0.032));
  const marks = [['#4c7be8', -0.35, 1.5, 0.5], ['#e0625c', 0.2, 1.38, 0.6], ['#3fb468', -0.2, 1.2, 0.4], ['#2b2f36', 0.3, 1.05, 0.35]] as const;
  for (const [color, x, y, w] of marks) object.add(at(mesh(g.box(w, 0.025, 0.006), m.matte(color), false), x, y, 0.04));
  object.add(at(mesh(g.box(0.9, 0.03, 0.08), frame), 0, 0.81, 0.05));
  for (const side of [-1, 1]) {
    object.add(at(mesh(g.box(0.05, 1.8, 0.05), frame), side * 0.72, 0.9, -0.02));
    object.add(at(mesh(g.roundBox(0.08, 0.05, 0.55, 0.02), frame), side * 0.72, 0.025, -0.02));
  }
  return { object };
}

function bookcase({ materials: m, geometries: g, palette }: RoomItemContext): RoomPart {
  const shelf = buildBookshelf(1.2, palette, m, g);
  // Its middle at the origin, its back toward -z.
  shelf.position.z = -0.18;
  const object = new THREE.Group();
  object.add(shelf);
  return { object };
}

// --- lighting -----------------------------------------------------------------------------------

function floorLamp(ctx: RoomItemContext): RoomPart {
  const { materials: m, geometries: g } = ctx;
  const object = new THREE.Group();
  const metal = m.matte('#2b2f36');
  object.add(at(mesh(cylinder(g, 0.18, 0.2, 0.04, 18), metal), 0, 0.02, 0));
  object.add(at(mesh(cylinder(g, 0.015, 0.015, 1.5, 8), metal), 0, 0.79, 0));
  object.add(at(mesh(cylinder(g, 0.16, 0.24, 0.32, 18), lampLight(ctx, '#f4e7c8', '#ffe2a8')), 0, 1.62, 0));
  return { object };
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
  const shade = mesh(g.get('lampDome', () => new THREE.SphereGeometry(0.2, 18, 10, 0, Math.PI * 2, 0, Math.PI / 2)), lampLight(ctx, '#d8dde3', '#ffe2a8'));
  shade.position.set(0, 1.05 + radius * Math.sin(from) - 0.08, radius + radius * Math.cos(from));
  object.add(shade);
  return { object };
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
  'seating.sofa': sofa,
  'greenery.monstera': monstera,
  'greenery.ficus': ficus,
  'greenery.palm': palm,
  'furniture.rug': rug,
  'furniture.coffeetable': coffeeTable,
  'furniture.whiteboard': whiteboard,
  'furniture.bookcase': bookcase,
  'lighting.floorlamp': floorLamp,
  'lighting.arclamp': arcLamp,
  'fun.aquarium': aquarium,
  'fun.jukebox': jukebox,
  'fun.foosball': foosball,
  'fun.arcade': arcade,
  'fun.serverrack': serverRack,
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

/** Whether a thing is a plant someone can water. */
export function canWater(id: string): boolean {
  return roomItemSlot(id) === 'greenery';
}

/** The rug lies flat: other things may stand on it. */
export function liesFlat(id: string): boolean {
  return id === 'furniture.rug';
}

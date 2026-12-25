import * as THREE from 'three';
import { SEAT_WIDTH, SIDE_DEPTH } from './layout';
import type { Geometries, Materials, RoomPalette } from './materials';
import { SEAT_HEIGHT } from './character';
import { drawFlakes, drawOutlook } from './outlook';

/** Height of a desk's top surface. */
export const DESK_HEIGHT = 0.76;
const TOP = 0.04;

export function mesh(geometry: THREE.BufferGeometry, material: THREE.Material, cast = true, receive = true): THREE.Mesh {
  const m = new THREE.Mesh(geometry, material);
  m.castShadow = cast;
  m.receiveShadow = receive;
  return m;
}

/** A small seeded generator for the room's own furniture (books, leaves). */
export function seeded(seed: number) {
  let state = seed >>> 0 || 7;
  return () => {
    state ^= state << 13; state >>>= 0;
    state ^= state >>> 17;
    state ^= state << 5; state >>>= 0;
    return state / 0x1_0000_0000;
  };
}

/** One seat's part of a desk, built for side +1 (the person sits at +z, faces -z) and turned for -1. */
export function buildDeskTop(color: string, materials: Materials, geometries: Geometries): THREE.Mesh {
  const top = mesh(geometries.roundBox(SEAT_WIDTH - 0.03, TOP, SIDE_DEPTH - 0.02, 0.015), materials.matte(color));
  top.position.y = DESK_HEIGHT - TOP / 2;
  return top;
}

/**
 * What holds up one seat's part of a desk when it is shown on its own (while it is arranged): a leg
 * at each corner and the divider along its back edge, in the seat's own frame (as {@link buildDeskTop}).
 */
export function buildSeatStand(palette: RoomPalette, materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const metal = materials.matte(palette.deskLeg);
  const legHeight = DESK_HEIGHT - TOP;
  for (const x of [-SEAT_WIDTH / 2 + 0.1, SEAT_WIDTH / 2 - 0.1]) {
    for (const z of [-SIDE_DEPTH / 2 + 0.08, SIDE_DEPTH / 2 - 0.1]) {
      const leg = mesh(geometries.roundBox(0.06, legHeight, 0.06, 0.015), metal);
      leg.position.set(x, legHeight / 2, z);
      group.add(leg);
    }
    const foot = mesh(geometries.roundBox(0.07, 0.04, SIDE_DEPTH - 0.06, 0.015), metal);
    foot.position.set(x, 0.02, -0.01);
    group.add(foot);
  }
  const divider = mesh(geometries.roundBox(SEAT_WIDTH - 0.04, 0.16, 0.04, 0.015), materials.matte(palette.night ? '#3b4252' : '#d9d2c5'));
  divider.position.set(0, DESK_HEIGHT + 0.08, -SIDE_DEPTH / 2);
  group.add(divider);
  return group;
}

/** The desk's frame: a pair of legs with a foot bar at its ends and under every second seam, and a low divider down the middle. */
export function buildDeskFrame(pairs: number, palette: RoomPalette, materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const metal = materials.matte(palette.deskLeg);
  const width = pairs * SEAT_WIDTH;
  const legHeight = DESK_HEIGHT - TOP;
  const reach = SIDE_DEPTH - 0.12;
  const places: number[] = [];
  for (let i = 0; i <= pairs; i += 2) places.push(i);
  if (pairs % 2 === 1) places.push(pairs);
  for (const i of places) {
    const x = i * SEAT_WIDTH - width / 2 + (i === 0 ? 0.08 : i === pairs ? -0.08 : 0);
    for (const z of [-reach, reach]) {
      const leg = mesh(geometries.roundBox(0.06, legHeight, 0.06, 0.015), metal);
      leg.position.set(x, legHeight / 2, z);
      group.add(leg);
    }
    const foot = mesh(geometries.roundBox(0.07, 0.04, reach * 2 + 0.12, 0.015), metal);
    foot.position.set(x, 0.02, 0);
    group.add(foot);
    const rail = mesh(geometries.box(0.04, 0.04, reach * 2), metal);
    rail.position.set(x, legHeight - 0.05, 0);
    group.add(rail);
  }
  const divider = mesh(geometries.roundBox(width - 0.04, 0.16, 0.04, 0.015), materials.matte(palette.night ? '#3b4252' : '#d9d2c5'));
  divider.position.set(0, DESK_HEIGHT + 0.08, 0);
  group.add(divider);
  return group;
}

/** A chair built like the character: facing +z, its back at -z, the seat over the origin. */
export function buildChair(color: string, materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const cushion = materials.matte(color);
  const metal = materials.matte('#3a3f48');
  const seat = mesh(geometries.roundBox(0.5, 0.08, 0.48, 0.035), cushion);
  seat.position.set(0, SEAT_HEIGHT - 0.04, 0);
  group.add(seat);
  const back = mesh(geometries.roundBox(0.48, 0.46, 0.07, 0.035), cushion);
  back.position.set(0, SEAT_HEIGHT + 0.28, -0.25);
  back.rotation.x = -0.1;
  group.add(back);
  const post = mesh(geometries.get('chairPost', () => new THREE.CylinderGeometry(0.025, 0.025, SEAT_HEIGHT - 0.12, 8)), metal);
  post.position.y = (SEAT_HEIGHT - 0.12) / 2 + 0.06;
  group.add(post);
  const foot = geometries.box(0.04, 0.03, 0.26);
  for (let i = 0; i < 5; i += 1) {
    const f = mesh(foot, metal);
    f.position.y = 0.05;
    f.rotation.y = (i / 5) * Math.PI * 2;
    f.translateZ(0.13);
    group.add(f);
  }
  return group;
}

/** The screens every monitor shows: lines of code, a calm idle picture, and off. */
export interface Screens {
  code: THREE.CanvasTexture;
  idle: THREE.MeshBasicMaterial;
  off: THREE.MeshStandardMaterial;
  dispose(): void;
}

export function buildScreens(): Screens {
  const canvas = document.createElement('canvas');
  canvas.width = 256;
  canvas.height = 512;
  const context = canvas.getContext('2d');
  const random = seeded(42);
  if (context) {
    context.fillStyle = '#1e2433';
    context.fillRect(0, 0, 256, 512);
    const colors = ['#7aa2f7', '#9ece6a', '#e0af68', '#bb9af7', '#7dcfff', '#c0caf5', '#f7768e'];
    for (let y = 10; y < 512; y += 16) {
      let x = 14 + Math.floor(random() * 4) * 16;
      const words = 1 + Math.floor(random() * 4);
      for (let w = 0; w < words && x < 230; w += 1) {
        const length = 16 + Math.floor(random() * 60);
        context.fillStyle = colors[Math.floor(random() * colors.length)];
        context.globalAlpha = 0.9;
        context.beginPath();
        context.roundRect(x, y, Math.min(length, 240 - x), 7, 3.5);
        context.fill();
        x += length + 8;
      }
    }
  }
  const code = new THREE.CanvasTexture(canvas);
  code.colorSpace = THREE.SRGBColorSpace;
  code.wrapS = THREE.RepeatWrapping;
  code.wrapT = THREE.RepeatWrapping;
  code.repeat.set(1, 0.5);

  const idleCanvas = document.createElement('canvas');
  idleCanvas.width = 128;
  idleCanvas.height = 80;
  const idleContext = idleCanvas.getContext('2d');
  if (idleContext) {
    const gradient = idleContext.createLinearGradient(0, 0, 128, 80);
    gradient.addColorStop(0, '#2b3a67');
    gradient.addColorStop(1, '#6b4f8f');
    idleContext.fillStyle = gradient;
    idleContext.fillRect(0, 0, 128, 80);
    idleContext.fillStyle = 'rgba(255,255,255,0.75)';
    idleContext.beginPath();
    idleContext.arc(64, 40, 10, 0, Math.PI * 2);
    idleContext.fill();
  }
  const idleTexture = new THREE.CanvasTexture(idleCanvas);
  idleTexture.colorSpace = THREE.SRGBColorSpace;
  const idle = new THREE.MeshBasicMaterial({ map: idleTexture, color: '#9aa0b5' });
  const off = new THREE.MeshStandardMaterial({ color: '#15181e', roughness: 0.35, metalness: 0.2 });
  return {
    code,
    idle,
    off,
    dispose() {
      code.dispose();
      idleTexture.dispose();
      idle.dispose();
      off.dispose();
    },
  };
}

/** A pot with a few chunky leaves. `scale` 1 is a desk plant; 3 stands on the floor. */
export function buildPlant(seed: number, scale: number, materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const random = seeded(seed);
  const pot = mesh(geometries.get('pot', () => new THREE.CylinderGeometry(0.07, 0.055, 0.11, 12)), materials.matte(random() > 0.5 ? '#f1ece3' : '#d0805b'));
  pot.position.y = 0.055;
  group.add(pot);
  const soil = mesh(geometries.get('soil', () => new THREE.CylinderGeometry(0.062, 0.062, 0.01, 12)), materials.matte('#5a4334'));
  soil.position.y = 0.108;
  group.add(soil);
  const greens = ['#5fae6e', '#4a9a5e', '#78c07f', '#3f8a55'];
  const leaf = geometries.get('leaf', () => new THREE.IcosahedronGeometry(0.06, 0));
  const count = 5 + Math.floor(random() * 3);
  for (let i = 0; i < count; i += 1) {
    const a = (i / count) * Math.PI * 2 + random();
    const l = mesh(leaf, materials.matte(greens[Math.floor(random() * greens.length)], true));
    l.position.set(Math.cos(a) * 0.045, 0.16 + random() * 0.08, Math.sin(a) * 0.045);
    l.scale.set(0.9 + random() * 0.4, 1.2 + random() * 0.6, 0.9 + random() * 0.4);
    l.rotation.set(random(), random(), random());
    group.add(l);
  }
  group.scale.setScalar(scale);
  return group;
}

/** A tall bookshelf against a wall, its back at z = 0, facing +z. */
export function buildBookshelf(width: number, palette: RoomPalette, materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const wood = materials.matte(palette.wood);
  const height = 2.2;
  const depth = 0.36;
  const shelves = 5;
  const side = geometries.box(0.06, height, depth);
  for (const x of [-width / 2, width / 2]) {
    const s = mesh(side, wood);
    s.position.set(x, height / 2, depth / 2);
    group.add(s);
  }
  const board = geometries.box(width, 0.05, depth);
  for (let i = 0; i <= shelves; i += 1) {
    const b = mesh(board, wood);
    b.position.set(0, 0.04 + (i * (height - 0.08)) / shelves, depth / 2);
    group.add(b);
  }
  const back = mesh(geometries.box(width, height, 0.02), materials.matte(palette.night ? '#3a2a20' : '#6d4630'));
  back.position.set(0, height / 2, 0.01);
  group.add(back);
  const random = seeded(Math.round(width * 1000));
  const bookColors = palette.night
    ? ['#5d6b7a', '#7a6a58', '#4f6b5f', '#7d5f6b', '#8a8070', '#5e5a7a']
    : ['#e8e2d4', '#b9d4c5', '#9cc3b2', '#e7b9a5', '#cfd8dc', '#f1e6c8', '#a8c7d8', '#e3c7a6'];
  const shelfHeight = (height - 0.08) / shelves;
  for (let i = 0; i < shelves; i += 1) {
    let x = -width / 2 + 0.08;
    const y = 0.065 + i * shelfHeight;
    while (x < width / 2 - 0.12) {
      const w = 0.05 + random() * 0.05;
      const h = shelfHeight * (0.55 + random() * 0.3);
      if (random() < 0.08) {
        x += 0.12;
        continue;
      }
      const book = mesh(geometries.box(Math.round(w * 100) / 100, Math.round(h * 100) / 100, 0.24), materials.matte(bookColors[Math.floor(random() * bookColors.length)]));
      book.position.set(x + w / 2, y + h / 2, depth / 2 + 0.02);
      group.add(book);
      x += w + 0.008;
    }
  }
  return group;
}

/** A window in a wall; what moves behind it goes by the seconds of the room's clock. */
export interface RoomWindow {
  object: THREE.Group;
  update(clock: number): void;
}

/**
 * A window in a wall, its glass at z = 0 facing +z: a frame, panes and the hills outside (outlook.ts), at
 * New Year in the snow that keeps falling. `index` is which window it is: each shows its own piece of them.
 */
export function buildWindow(
  width: number, height: number, palette: RoomPalette, materials: Materials, geometries: Geometries, { snowy = false, index = 0 } = {},
): RoomWindow {
  const group = new THREE.Group();
  const drawn = (pixels: number, draw: (context: CanvasRenderingContext2D, w: number, h: number) => void) => {
    const canvas = document.createElement('canvas');
    canvas.width = pixels;
    canvas.height = Math.round((pixels * height) / width);
    const context = canvas.getContext('2d');
    if (context) draw(context, canvas.width, canvas.height);
    const map = new THREE.CanvasTexture(canvas);
    map.colorSpace = THREE.SRGBColorSpace;
    return map;
  };
  const view = drawn(320, (context, w, h) => drawOutlook(context, w, h, palette, snowy, index));
  view.anisotropy = 4;
  const glass = new THREE.Mesh(geometries.get(`pane:${width}:${height}`, () => new THREE.PlaneGeometry(width, height)), materials.own(new THREE.MeshBasicMaterial({ map: view })));
  glass.position.set(0, 0, 0.005);
  group.add(glass);
  let fall: THREE.Texture | null = null;
  if (snowy) {
    fall = drawn(240, drawFlakes);
    fall.wrapS = THREE.RepeatWrapping;
    fall.wrapT = THREE.RepeatWrapping;
    const flakes = new THREE.Mesh(glass.geometry, materials.own(new THREE.MeshBasicMaterial({ map: fall, transparent: true, depthWrite: false })));
    flakes.position.set(0, 0, 0.012);
    group.add(flakes);
  }
  const frame = materials.matte(palette.night ? '#d8d2c6' : '#ffffff');
  const bar = 0.06;
  for (const [w, h, x, y] of [
    [width + bar, bar, 0, height / 2],
    [width + bar, bar, 0, -height / 2],
    [bar, height + bar, -width / 2, 0],
    [bar, height + bar, width / 2, 0],
    [bar * 0.6, height, 0, 0],
    [width, bar * 0.6, 0, height * 0.1],
  ] as const) {
    const piece = mesh(geometries.box(w, h, 0.06), frame, false);
    piece.position.set(x, y, 0.03);
    group.add(piece);
  }
  const sill = mesh(geometries.box(width + 0.2, 0.05, 0.16), frame);
  sill.position.set(0, -height / 2 - 0.03, 0.08);
  group.add(sill);
  return {
    object: group,
    update(clock) {
      fall?.offset.set(Math.sin(clock * 0.4 + index) * 0.03, (clock * 0.07) % 1);
    },
  };
}

export interface Clock {
  group: THREE.Group;
  update(): void;
}

/** A wall clock that shows this computer's time, facing +z. */
export function buildClock(palette: RoomPalette, materials: Materials, geometries: Geometries): Clock {
  const group = new THREE.Group();
  const face = mesh(geometries.get('clockFace', () => new THREE.CylinderGeometry(0.28, 0.28, 0.05, 28)), materials.matte('#fbf8f2'));
  face.rotation.x = Math.PI / 2;
  group.add(face);
  const rim = mesh(geometries.get('clockRim', () => new THREE.TorusGeometry(0.28, 0.03, 8, 28)), materials.matte(palette.night ? '#c9b8a0' : '#2f343c'));
  rim.position.z = 0.02;
  group.add(rim);
  const hand = materials.matte('#2f343c');
  const hour = new THREE.Group();
  const hourBar = mesh(geometries.box(0.035, 0.15, 0.015), hand, false);
  hourBar.position.y = 0.065;
  hour.add(hourBar);
  hour.position.z = 0.035;
  group.add(hour);
  const minute = new THREE.Group();
  const minuteBar = mesh(geometries.box(0.025, 0.22, 0.015), hand, false);
  minuteBar.position.y = 0.1;
  minute.add(minuteBar);
  minute.position.z = 0.045;
  group.add(minute);
  for (let i = 0; i < 12; i += 1) {
    const tick = mesh(geometries.box(0.015, 0.04, 0.01), hand, false);
    const a = (i / 12) * Math.PI * 2;
    tick.position.set(Math.sin(a) * 0.22, Math.cos(a) * 0.22, 0.03);
    tick.rotation.z = -a;
    group.add(tick);
  }
  return {
    group,
    update() {
      const now = new Date();
      const minutes = now.getMinutes() + now.getSeconds() / 60;
      const hours = (now.getHours() % 12) + minutes / 60;
      minute.rotation.z = -(minutes / 60) * Math.PI * 2;
      hour.rotation.z = -(hours / 12) * Math.PI * 2;
    },
  };
}

/** A water cooler, a friendly thing to stand by. */
export function buildCooler(materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const body = mesh(geometries.roundBox(0.36, 0.95, 0.36, 0.05), materials.matte('#f1ece3'));
  body.position.y = 0.475;
  group.add(body);
  const bottle = mesh(geometries.get('bottle', () => new THREE.CylinderGeometry(0.15, 0.15, 0.4, 16)), materials.own(new THREE.MeshStandardMaterial({ color: '#9fd3f5', transparent: true, opacity: 0.75, roughness: 0.2 })));
  bottle.position.y = 1.15;
  group.add(bottle);
  return group;
}

/** A framed picture on a wall, facing +z. */
export function buildPoster(seed: number, materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const random = seeded(seed);
  const frame = mesh(geometries.roundBox(0.7, 0.9, 0.04, 0.01), materials.matte('#2f343c'));
  group.add(frame);
  const paper = mesh(geometries.box(0.6, 0.8, 0.01), materials.matte('#f7f2e8'), false);
  paper.position.z = 0.022;
  group.add(paper);
  const shapes = ['#e0625c', '#f0a660', '#86b8e8', '#93d3b4', '#f4d36e'];
  for (let i = 0; i < 3; i += 1) {
    const circle = mesh(geometries.get('posterDot', () => new THREE.CircleGeometry(0.12, 24)), materials.matte(shapes[Math.floor(random() * shapes.length)]), false);
    circle.position.set((random() - 0.5) * 0.3, (random() - 0.5) * 0.45, 0.03);
    circle.scale.setScalar(0.7 + random() * 0.8);
    group.add(circle);
  }
  return group;
}

/** A floor rug with round corners under a desk. */
export function buildRug(width: number, depth: number, color: string, materials: Materials): THREE.Mesh {
  const r = 0.35;
  const shape = new THREE.Shape();
  const w = width / 2;
  const d = depth / 2;
  shape.moveTo(-w + r, -d);
  shape.lineTo(w - r, -d);
  shape.quadraticCurveTo(w, -d, w, -d + r);
  shape.lineTo(w, d - r);
  shape.quadraticCurveTo(w, d, w - r, d);
  shape.lineTo(-w + r, d);
  shape.quadraticCurveTo(-w, d, -w, d - r);
  shape.lineTo(-w, -d + r);
  shape.quadraticCurveTo(-w, -d, -w + r, -d);
  const geometry = new THREE.ShapeGeometry(shape, 6);
  const rug = new THREE.Mesh(geometry, materials.matte(color));
  rug.rotation.x = -Math.PI / 2;
  rug.position.y = 0.004;
  rug.receiveShadow = true;
  return rug;
}

/** A soft dark spot under something, so it sits on the floor even where shadows are faint. */
export function buildBlob(texture: THREE.Texture, size: number, opacity: number, materials: Materials): THREE.Mesh {
  const blob = new THREE.Mesh(
    new THREE.PlaneGeometry(size, size),
    materials.own(new THREE.MeshBasicMaterial({ map: texture, transparent: true, opacity, depthWrite: false })),
  );
  blob.rotation.x = -Math.PI / 2;
  blob.position.y = 0.006;
  blob.renderOrder = 1;
  return blob;
}

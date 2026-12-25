import * as THREE from 'three';
import { blanketGeometry, edgeOf, gardenOf, groundAt, isIndoors, WALL_THICKNESS, type Garden } from './garden';
import { disc, make, softDot, star, type Kit, type KitThing, type Paint, type Triple } from './kit';
import type { Geometries, Materials } from './materials';
import type { Bounds } from './wander';

/**
 * What the office server's season adds to the room at New Year: a lit fir with a
 * present for everybody under it, garlands with lights and wreaths on the walls, a sign that counts the
 * days, and outside a garden in the snow where it keeps snowing. Everything moves by the server's clock,
 * so every computer shows the same.
 */

/** The seasons this version draws, by the server's `theme`; any other word is no season. */
export type Season = 'newyear';

export const LIGHTS = ['#ffd977', '#ff9fb6', '#cdb0ff', '#a3e6cb'] as const;
export const GOLD = '#e0ac45';
const RED = '#c2456b';
const FIR: Paint = ['#2f6f58', '#5da583'];
const SNOWY: Paint = ['#e7ecfa', '#ffffff'];

/** What the sign says: the days left to the night of 31 December, that it is tonight, or the year that began. */
export type Countdown = { kind: 'days'; days: number } | { kind: 'tonight' } | { kind: 'begun'; year: number };

/** The countdown at a moment, by this computer's calendar: in January the new year has begun, else it is on its way. */
export function countdownAt(date: Date): Countdown {
  if (date.getMonth() === 0) return { kind: 'begun', year: date.getFullYear() };
  const day = Date.UTC(date.getFullYear(), date.getMonth(), date.getDate());
  const days = Math.round((Date.UTC(date.getFullYear(), 11, 31) - day) / 86_400_000);
  return days > 0 ? { kind: 'days', days } : { kind: 'tonight' };
}

// --- the tree -------------------------------------------------------------------------------------

/**
 * A fir of soft skirts with wavy, drooping rims, its foot at `at`; `tall` is without the trunk and
 * `snowy` the share of every skirt that is white. Returns a place on the rim of skirt `i`, `beyond` it a
 * little when asked.
 */
function fir(kit: Kit, { at, tall, wide, tiers, color = FIR, snowy }: { at: Triple; tall: number; wide: number; tiers: number; color?: Paint; snowy: number }) {
  const height = (tall / tiers) * 1.75;
  const radius = (i: number) => wide * (1 - (i / tiers) * 0.8);
  const foot = (i: number) => at[1] + (tall * i) / tiers;
  // How far out and how much lower a skirt is there; `down` goes from 0 at its top to 1 at its rim.
  const bend = (i: number, angle: number, down: number): [number, number] => {
    const wave = Math.cos(angle * 9 + i * 1.7);
    return [1 + down * down * (0.12 * wave + 0.06), down ** 3 * 0.12 * (1 - wave)];
  };
  for (let i = 0; i < tiers; i += 1) {
    for (const [share, lift, colors] of [[1, 0, color], [snowy, height * (1 - snowy) + 0.012, SNOWY]] as const) {
      const h = height * share;
      kit.add(() => {
        const skirt = new THREE.CylinderGeometry(0.004, radius(i) * share, h, 40, 5, true);
        const position = skirt.getAttribute('position');
        for (let k = 0; k < position.count; k += 1) {
          const [x, y, z] = [position.getX(k), position.getY(k), position.getZ(k)];
          const [out, lower] = bend(i, Math.atan2(x, z), 0.5 - y / h);
          position.setXYZ(k, x * out, y - lower * h, z * out);
        }
        skirt.computeVertexNormals();
        return skirt;
      }, colors, [at[0], foot(i) + h / 2 + lift, at[2]]);
    }
  }
  return (i: number, angle: number, beyond: number): Triple => {
    const [out, lower] = bend(i, angle, 1);
    const r = radius(i) * (out + beyond);
    return [at[0] + Math.sin(angle) * r, foot(i) - lower * height, at[2] + Math.cos(angle) * r];
  };
}

const TREE = { foot: 0.3, tall: 1.42, wide: 0.5 } as const;
/** The tree is drawn a little smaller than it is made, so it keeps off the walkways round its corner. */
export const TREE_SCALE = 0.84;
/** How far out from its middle the tree reaches, the ornaments on its lowest branches included. */
export const TREE_REACH = TREE.wide * 1.33 * TREE_SCALE;

function treeShapes(kit: Kit): void {
  kit.lathe(['#a9714a', '#d9a878'], [[0, 0], [0.2, 0], [0.235, 0.05], [0.25, 0.2], [0.262, 0.21], [0.262, 0.235], [0.235, 0.235], [0.225, 0.17], [0, 0.17]], [0, 0, 0]);
  kit.ring(GOLD, 0.246, 0.012, [0, 0.12, 0], { turn: [Math.PI / 2, 0, 0], surface: 'shiny' });
  kit.rod('#7a5238', 0.05, 0.3, [0, 0.27, 0]);
  const { foot, tall, wide } = TREE;
  const rim = fir(kit, { at: [0, foot, 0], tall, wide, tiers: 6, snowy: 0.42 });
  const colors = [GOLD, RED, '#8d6bd1', '#f3e4d2', '#e58aa5'];
  for (let i = 0; i < 27; i += 1) {
    const tier = [0, 0, 1, 2, 1, 3, 0, 2, 4][i % 9];
    const [x, y, z] = rim(tier, i * 2.4 + tier * 0.5, 0.05);
    const size = 0.05 - tier * 0.005;
    kit.ball(colors[(i + tier) % 5], size, [x, y - size * 0.6, z], { surface: 'shiny', detail: 14 });
    kit.rod(GOLD, 0.011, 0.016, [x, y + size * 0.42, z], { sides: 8, surface: 'shiny' });
  }
  // A string of golden beads and the lights wind up the tree side by side.
  const spiral = (turns: number, count: number, offset: number): Triple[] => Array.from({ length: count }, (_, i) => {
    const up = i / (count - 1);
    const angle = up * turns * Math.PI * 2 + offset;
    const radius = wide * (1 - up * 0.92) * 0.93 * (1 + 0.05 * Math.cos(angle * 9)) + 0.02;
    return [Math.sin(angle) * radius, foot + 0.1 + up * tall * 1.02, Math.cos(angle) * radius];
  });
  for (const at of spiral(4.5, 120, 0)) kit.ball('#efc76a', 0.0115, at, { surface: 'shiny', detail: 6 });
  kit.bulbs(spiral(5.5, 78, 2), { colors: LIGHTS, size: 0.021, speed: 0.8 });

  const top = kit.part([0, foot + tall + 0.27, 0]);
  // Two stars through each other, so it is a star from every side.
  for (const turn of [0, Math.PI / 2]) {
    top.flat('#ffd45e', star(0.3), 0.05, [0, 0, 0], { round: 0.02, surface: 'shiny', turn: [0, turn, 0] });
    top.flat('#fff1b8', star(0.17), 0.066, [0, 0, 0], { round: 0.01, surface: 'glow', turn: [0, turn, 0] });
  }
  kit.rod(GOLD, 0.012, 0.16, [0, foot + tall + 0.1, 0], { surface: 'shiny', sides: 10 });
  kit.moves(clock => { top.group.rotation.y = Math.PI * -0.12 + Math.sin(clock * 0.5) * 0.35; });
}

/** The New Year's tree with its lights, standing on the floor at its origin. */
export function buildTree(materials: Materials, geometries: Geometries): KitThing {
  const tree = make(treeShapes, materials, geometries, 'newyear:tree');
  tree.object.scale.setScalar(TREE_SCALE);
  return tree;
}

/** The most presents that lie under the tree. */
export const MOST_PRESENTS = 14;

/** A present for everybody, in the colour of what each of them wears, round the foot of the tree; for as many as there is room for. */
export function buildPresents(colors: readonly string[], materials: Materials, geometries: Geometries): THREE.Group {
  const wrapped = colors.slice(0, MOST_PRESENTS);
  return make(kit => wrapped.forEach((color, i) => {
    // Two rings: the first eight close to the pot, the rest between them a little further out.
    const outer = i >= 8;
    const inRing = outer ? wrapped.length - 8 : Math.min(8, wrapped.length);
    const angle = ((outer ? i - 8 + 0.5 : i) / inRing) * Math.PI * 2 - 0.6;
    const far = outer ? 0.45 : 0.31;
    const size: Triple = [0.17, 0.135 - (i % 3) * 0.022, 0.14];
    const box = kit.part([Math.sin(angle) * far, 0, Math.cos(angle) * far], [0, angle + (i % 2 ? 0.3 : -0.25), 0]);
    wrap(box, color, i % 2 ? '#fff6ea' : GOLD, size, i % 2 ? 'matte' : 'shiny');
  }), materials, geometries).object;
}

/** One box in `paper` with a `ribbon` and a bow, its foot at the kit's origin. */
export function wrap(box: Kit, paper: string, ribbon: string, size: Triple, surface: 'matte' | 'shiny' = 'shiny'): void {
  const lid = new THREE.Color(paper).lerp(new THREE.Color('#ffffff'), 0.14);
  box.box(paper, size, [0, size[1] / 2, 0], { round: 0.012 });
  box.box(lid, [size[0] + 0.012, size[1] * 0.24, size[2] + 0.012], [0, size[1] - 0.01, 0], { round: 0.008 });
  box.box(ribbon, [size[0] * 0.15, size[1] + 0.012, size[2] + 0.018], [0, size[1] / 2 + 0.005, 0], { round: 0.005, surface });
  box.box(ribbon, [size[0] + 0.018, size[1] + 0.012, size[0] * 0.15], [0, size[1] / 2 + 0.005, 0], { round: 0.005, surface });
  bow(box, ribbon, [0, size[1] + 0.024, 0], size[0] * 0.32, surface);
}

export function bow(kit: Kit, color: string, [x, y, z]: Triple, size: number, surface: 'matte' | 'shiny' = 'matte'): void {
  for (const side of [-1, 1]) {
    kit.ball(color, size * 0.62, [x + side * size * 0.62, y + size * 0.12, z], { scale: [1, 0.62, 0.5], turn: [0, 0, side * 0.45], surface, detail: 12 });
  }
  kit.ball(color, size * 0.27, [x, y, z], { surface, detail: 10 });
}

// --- the walls ------------------------------------------------------------------------------------

/** How high the garland hangs on its hooks: over the windows and the clock. */
const GARLAND = 2.42;

/**
 * A garland of fir with lights along a wall `length` metres wide, a bow at every hook, and a wreath at
 * each of `wreaths` (metres along the wall from its middle). The wall lies along x with its front toward
 * +z, its middle at the origin.
 */
export function buildGarland(length: number, wreaths: readonly number[], materials: Materials, geometries: Geometries): KitThing {
  return make(kit => {
    const parts = Math.max(1, Math.round(length / 1.15));
    const points: Triple[] = [];
    const lights: Triple[] = [];
    const hook = (i: number) => ((i / parts) * 0.97 - 0.485) * length;
    for (let i = 0; i < parts; i += 1) {
      for (let k = 0; k < 8; k += 1) {
        const along = k / 8;
        const y = GARLAND - Math.sin(along * Math.PI) * 0.13;
        points.push([hook(i + along), y, 0.045]);
        if (k % 2) lights.push([hook(i + along), y - 0.024, 0.08]);
      }
    }
    points.push([hook(parts), GARLAND, 0.045]);
    kit.tube(FIR, points, 0.03, { steps: points.length * 2 });
    // Its needles: small tufts along the wire, so it is no smooth rope.
    points.forEach(([x, y, z], i) => {
      kit.ball(i % 3 ? '#3f8567' : '#5da583', 0.045, [x, y, z + 0.004], { scale: [1.2, 0.8, 0.7], turn: [0, 0, i * 1.3], detail: 7 });
    });
    kit.bulbs(lights, { colors: LIGHTS, size: 0.028 });
    for (let i = 0; i <= parts; i += 1) {
      bow(kit, RED, [hook(i), GARLAND, 0.09], 0.075);
      for (const side of [-1, 1]) kit.box(RED, [0.022, 0.11, 0.008], [hook(i) + side * 0.022, GARLAND - 0.065, 0.085], { turn: [0, 0, side * 0.3], round: 0.004 });
    }
    for (const x of wreaths) wreathAt(kit, x);
  }, materials, geometries);
}

function wreathAt(kit: Kit, x: number): void {
  const wreath = kit.part([x, 1.6, 0.08]);
  for (let i = 0; i < 26; i += 1) {
    const angle = (i / 26) * Math.PI * 2;
    const r = 0.22 + (i % 2) * 0.025;
    wreath.ball(i % 3 ? '#3f8567' : '#5da583', 0.062, [Math.sin(angle) * r, Math.cos(angle) * r, (i % 3) * 0.012], { scale: [1, 0.55, 0.6], turn: [0, 0, -angle + 0.5], detail: 10 });
  }
  for (let i = 0; i < 9; i += 1) {
    const angle = (i / 9) * Math.PI * 2 + 0.35;
    wreath.ball([RED, GOLD, '#f3e4d2'][i % 3], 0.026, [Math.sin(angle) * 0.235, Math.cos(angle) * 0.235, 0.05], { surface: 'shiny', detail: 10 });
  }
  bow(wreath, RED, [0, -0.23, 0.065], 0.13, 'shiny');
  for (const side of [-1, 1]) wreath.box(RED, [0.045, 0.17, 0.012], [side * 0.045, -0.33, 0.055], { turn: [0, 0, side * 0.28], round: 0.006, surface: 'shiny' });
}

/** The sign that counts the days, its lit rim blinking: hung on a wall that lies along x, its middle at the origin. */
export interface CountdownSign extends KitThing {
  /** A small line and a big one under it. */
  write(words: readonly [string, string]): void;
}

export function buildSign(materials: Materials, geometries: Geometries): CountdownSign {
  let write: CountdownSign['write'] = () => {};
  const thing = make(sign => {
    for (const side of [-1, 1]) sign.tube('#c9a27a', [[side * 0.3, 0.2, 0.03], [0, 0.42, 0.01]], 0.006);
    sign.box(['#a86f49', '#c78d62'], [0.92, 0.46, 0.05], [0, 0, 0.035], { round: 0.022 });
    const board = sign.picture([0.84, 0.38], [0, 0, 0.0615], () => {}, { pixels: 512, glow: true });
    write = ([small, big]) => board.redraw((c, w, h) => {
      c.fillStyle = '#4a3568';
      c.fillRect(0, 0, w, h);
      c.fillStyle = '#ffffff30';
      for (let i = 0; i < 26; i += 1) disc(c, (((i * 97) % 100) / 100) * w, (((i * 61) % 100) / 100) * h, 2 + (i % 3) * 1.4);
      c.textAlign = 'center';
      c.fillStyle = '#ffdf94';
      fitText(c, small, h * 0.24, w * 0.86);
      c.fillText(small, w / 2, h * 0.34);
      c.fillStyle = '#ffffff';
      fitText(c, big, h * 0.46, w * 0.86);
      c.fillText(big, w / 2, h * 0.79);
    });
    const rim = Array.from({ length: 22 }, (_, i): Triple => {
      const along = (i / 22) * 4;
      const side = Math.floor(along);
      const t = along - side;
      const [x, y] = ([[t - 0.5, 0.5], [0.5, 0.5 - t], [0.5 - t, -0.5], [-0.5, t - 0.5]] as const)[side];
      return [x * 0.88, y * 0.42, 0.069];
    });
    sign.bulbs(rim, { colors: ['#ffe2a0'], size: 0.014, speed: 1.3 });
  }, materials, geometries);
  return { ...thing, write };
}

/** Sets the largest font up to `size` pixels `text` fits `width` in. */
export function fitText(c: CanvasRenderingContext2D, text: string, size: number, width: number): void {
  const font = (px: number) => `600 ${px}px Barlow, 'Segoe UI', sans-serif`;
  c.font = font(size);
  const wide = c.measureText(text).width;
  if (wide > width) c.font = font((size * width) / wide);
}

// --- outside --------------------------------------------------------------------------------------

/** The snowy ground the building stands on, with a few firs at its corners. */
export function buildGarden(garden: Garden, materials: Materials, geometries: Geometries): THREE.Group {
  const { object } = make(kit => {
    kit.add(() => blanketGeometry(garden), ['#aebce6', '#ffffff']);
    for (const { x, z, tall } of garden.firs) {
      fir(kit, { at: [x, groundAt(garden, { x, z }) - 0.02, z], tall, wide: tall * 0.36, tiers: 4, color: ['#3f7f70', '#79b39a'], snowy: 0.55 });
    }
  }, materials, geometries);
  object.name = 'garden';
  return object;
}

/** Falling snow, drawn as points; its moment comes from the server's clock. */
export interface Snow {
  object: THREE.Points;
  /** Moves it on to the clock's `t`; seen by `camera`, flakes with the room behind them are left out. */
  update(t: number, camera?: THREE.Camera): void;
  dispose(): void;
}

/** This many flakes over a square metre of garden, and never more than this many in all. */
const FLAKES = 9;
const MOST_FLAKES = 1500;
/** How high the building's walls are, and where a flake that is left out goes. */
const WALLS = 2.6;
const HIDDEN = -1000;
/** Flakes drift this far to a side, and start no nearer to a wall than a little more. */
const DRIFT = 0.08;

/** Snow that falls round the building from `top` metres up, and never into it. */
export function buildSnow(floors: readonly Bounds[], top: number): Snow {
  const garden = gardenOf(floors);
  const { around } = garden;
  const out = 1.8;
  const [wide, deep] = [around.maxX - around.minX + out * 2, around.maxZ - around.minZ + out * 2];
  const indoors = floors.reduce((sum, f) => sum + (f.maxX - f.minX) * (f.maxZ - f.minZ), 0);
  const count = Math.min(MOST_FLAKES, Math.round((wide * deep - indoors) * FLAKES));
  const low = -0.15;
  const flakes: { x: number; z: number; start: number; speed: number }[] = [];
  // Spread evenly over the whole box, those over the building left out: the same flakes on every computer.
  for (let i = 0; flakes.length < count && i < count * 60; i += 1) {
    const at = { x: around.minX - out + ((i * 0.754877666) % 1) * wide, z: around.minZ - out + ((i * 0.569840291) % 1) * deep };
    if (isIndoors(garden, at, DRIFT + 0.06) || edgeOf(garden, at) < 0) continue;
    const n = flakes.length;
    flakes.push({ ...at, start: (n * 0.7549) % 1, speed: 0.09 + ((n * 0.5698) % 1) * 0.07 });
  }
  const positions = new THREE.BufferAttribute(new Float32Array(flakes.length * 3), 3);
  positions.setUsage(THREE.DynamicDrawUsage);
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', positions);
  const map = softDot(32, 0.45);
  const material = new THREE.PointsMaterial({ map, color: '#ffffff', size: 5, sizeAttenuation: false, transparent: true, opacity: 0.95, depthWrite: false });
  const object = new THREE.Points(geometry, material);
  object.name = 'snowfall';
  // They move every frame, and nothing is found by pointing at them.
  object.frustumCulled = false;
  object.raycast = () => {};
  const rooms = floors.map(f => new THREE.Box3(
    new THREE.Vector3(f.minX - WALL_THICKNESS, -0.02, f.minZ - WALL_THICKNESS), new THREE.Vector3(f.maxX + WALL_THICKNESS, WALLS, f.maxZ + WALL_THICKNESS),
  ));
  const sight = new THREE.Ray();
  const hit = new THREE.Vector3();
  const update = (t: number, camera?: THREE.Camera) => {
    camera?.getWorldDirection(sight.direction);
    const near = camera instanceof THREE.PerspectiveCamera ? camera.position : null;
    flakes.forEach(({ x, z, start, speed }, i) => {
      const fallen = (start + t * speed) % 1;
      const at = sight.origin.set(x + Math.sin(t * 0.7 + i) * DRIFT, top - fallen * (top - low), z + Math.cos(t * 0.6 + i) * DRIFT);
      if (near) sight.direction.copy(at).sub(near).normalize();
      // The walls toward the viewer are left out: a flake before the room would seem to fall inside it.
      const before = camera !== undefined && rooms.some(room => sight.intersectBox(room, hit) !== null);
      positions.setXYZ(i, at.x, before ? HIDDEN : at.y, at.z);
    });
    positions.needsUpdate = true;
  };
  update(0);
  return {
    object,
    update,
    dispose() {
      geometry.dispose();
      map.dispose();
      material.dispose();
    },
  };
}

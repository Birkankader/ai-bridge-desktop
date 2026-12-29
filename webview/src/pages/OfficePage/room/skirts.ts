import * as THREE from 'three';
import type { Geometries, Materials } from './materials';
import { seeded } from './props';

/**
 * The cloth of a skirt, one of its own or a dress's: a tube round both legs that hangs from the hips
 * while the figure stands, widens as it strides, and lies over the thighs and falls from the knees while
 * it sits. The poses are morph targets of one geometry, so every figure in the same skirt shares it. The
 * patterns here are drawn in metres of cloth, so a dress has the same dots on its bodice and its skirt.
 */
export interface SkirtSpec {
  color: string;
  /** From the hip joint to the hem along the leg, in metres: the knee is at 0.31, the floor at 0.84. */
  length: number;
  /** Half the width at the hem while standing still. */
  flare: number;
  /** Folds round the skirt, and how deep they are at the hem. */
  pleats?: { count: number; depth: number };
  /** Rows of ruffles, each standing out over the next. */
  tiers?: number;
  gloss?: boolean;
  /** Tights under it; bare legs when absent. */
  tights?: string;
  shoes?: string;
  draw?: Pattern;
}

/** Draws on a piece of cloth `wide` round the figure and `tall`, both in metres; the front is at a quarter of `wide`. */
export type Pattern = (context: CanvasRenderingContext2D, wide: number, tall: number) => void;

/** The hip joints' height over the chair's seat, and how far down the thigh the knee bends, as the figure's legs have them. */
const HIP = 0.03;
const KNEE = 0.31;
/** The skirt starts a little over the hip joints, inside its waist. */
const TOP = -0.04;
/**
 * How far a leg's swing takes a point of it from the upright, a metre down the leg, and a little more: the
 * legs are beside the middle, where the round of the skirt is narrower.
 */
const SWING = 0.49;
/** How far the shins of a figure on a low seat go forward in the pose drawn for it, radians. */
const LOW_SEAT = 0.9;
const ROWS = 18;

interface Ring {
  y: number;
  z: number;
  /** The way the skirt runs here: 0 straight down, a quarter turn forward along the thighs. */
  bend: number;
  rx: number;
  rz: number;
}

/** `x` held to 0..1 and smoothed. */
function ease(x: number): number {
  const s = Math.min(1, Math.max(0, x));
  return s * s * (3 - 2 * s);
}

function widthAt(spec: SkirtSpec, s: number): number {
  const share = (s - TOP) / (spec.length - TOP);
  // Over the hips it is as wide as both legs; from there it opens to the hem.
  return Math.max(0.165 + 0.024 * ease((s - TOP) / 0.09), 0.165 + (spec.flare - 0.165) * share);
}

/** The rings from the waist to the hem while the figure stands, `stride` 1 at a step's widest. */
function standing(spec: SkirtSpec, stride: number): Ring[] {
  return Array.from({ length: ROWS + 1 }, (_, row) => {
    const s = TOP + (row / ROWS) * (spec.length - TOP);
    const rx = widthAt(spec, s);
    const rz = Math.max(0.132, rx * 0.86);
    return { y: HIP - s, z: 0.005, bend: 0, rx: rx + stride * 0.025 * ease(s / 0.1), rz: Math.max(rz, stride * (SWING * Math.max(0, s) + 0.1)) };
  });
}

/** The rings while the figure sits: forward over the thighs, then down from the knees, or forward by `out` on a low seat. */
function seated(spec: SkirtSpec, out: number): Ring[] {
  const bendAt = (s: number) => (Math.PI / 2) * ease((s - TOP) / 0.12) - (Math.PI / 2 - out) * ease((s - KNEE + 0.05) / 0.12);
  const rings: Ring[] = [];
  let y = HIP + 0.075;
  let z = 0.01;
  const step = (spec.length - TOP) / ROWS;
  for (let row = 0; row <= ROWS; row += 1) {
    const s = TOP + row * step;
    const rx = 0.165 + (Math.max(0.2, 0.2 + (widthAt(spec, s) - 0.2) * 0.55) - 0.165) * ease((s - TOP) / 0.1);
    rings.push({ y, z, bend: bendAt(s), rx, rz: 0.132 - 0.028 * ease((s - TOP) / 0.14) });
    // In small steps: a long skirt has few rows to each bend.
    for (let part = 0.5; part < 8; part += 1) {
      const bend = bendAt(s + (part / 8) * step);
      y -= Math.cos(bend) * (step / 8);
      z += Math.sin(bend) * (step / 8);
    }
  }
  return rings;
}

/** The corners of a pose, and their normals, smooth over the seam at the wearer's right side. */
function shape(rings: readonly Ring[], spec: SkirtSpec, segments: number, folds: number): { position: THREE.BufferAttribute; normal: THREE.BufferAttribute } {
  const points: number[] = [];
  rings.forEach((ring, row) => {
    const share = row / ROWS;
    // A ruffle stands out toward its own hem and starts again under it.
    const tier = spec.tiers ? ((share * spec.tiers) % 1 || (row > 0 ? 1 : 0)) * 0.03 : 0;
    for (let i = 0; i <= segments; i += 1) {
      const angle = (i / segments) * Math.PI * 2;
      // Folds only stand out, so the legs stay under them.
      const fold = spec.pleats ? 1 + (1 + Math.cos(angle * spec.pleats.count)) * spec.pleats.depth * folds * ease(share * 1.6) : 1;
      const across = -Math.cos(angle) * (ring.rx + tier) * fold;
      const ahead = Math.sin(angle) * (ring.rz + tier * folds) * fold;
      points.push(across, ring.y + Math.sin(ring.bend) * ahead, ring.z + Math.cos(ring.bend) * ahead);
    }
  });
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', new THREE.Float32BufferAttribute(points, 3));
  geometry.setIndex(triangles(segments));
  geometry.computeVertexNormals();
  const normal = geometry.getAttribute('normal') as THREE.BufferAttribute;
  const [first, last] = [new THREE.Vector3(), new THREE.Vector3()];
  for (let row = 0; row <= ROWS; row += 1) {
    const at = row * (segments + 1);
    first.fromBufferAttribute(normal, at).add(last.fromBufferAttribute(normal, at + segments)).normalize();
    normal.setXYZ(at, first.x, first.y, first.z);
    normal.setXYZ(at + segments, first.x, first.y, first.z);
  }
  return { position: geometry.getAttribute('position') as THREE.BufferAttribute, normal };
}

function triangles(segments: number): number[] {
  const index: number[] = [];
  for (let row = 0; row < ROWS; row += 1) {
    for (let i = 0; i < segments; i += 1) {
      const a = row * (segments + 1) + i;
      const below = a + segments + 1;
      index.push(a, below, a + 1, a + 1, below, below + 1);
    }
  }
  return index;
}

/** The skirt standing, with its other poses as morph targets: a step, sitting, and sitting low. */
function skirtGeometry(spec: SkirtSpec): THREE.BufferGeometry {
  const segments = spec.pleats ? spec.pleats.count * 4 : 32;
  const still = shape(standing(spec, 0), spec, segments, 1);
  const others = [
    shape(standing(spec, 1), spec, segments, 1),
    shape(seated(spec, 0), spec, segments, 0.45),
    shape(seated(spec, LOW_SEAT), spec, segments, 0.45),
  ];
  const uv: number[] = [];
  for (let row = 0; row <= ROWS; row += 1) for (let i = 0; i <= segments; i += 1) uv.push(i / segments, 1 - row / ROWS);
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', still.position);
  geometry.setAttribute('normal', still.normal);
  geometry.setAttribute('uv', new THREE.Float32BufferAttribute(uv, 2));
  geometry.setIndex(triangles(segments));
  geometry.morphAttributes.position = others.map(pose => pose.position);
  geometry.morphAttributes.normal = others.map(pose => pose.normal);
  return geometry;
}

/** The waist, on the body so it leans with it: a shell over the hips that covers the skirt's top edge. */
function waistGeometry(): THREE.BufferGeometry {
  const radius = 0.179;
  const profile = [new THREE.Vector2(radius - 0.006, 0.135), new THREE.Vector2(radius, 0.125)];
  for (let i = 0; i <= 8; i += 1) {
    const angle = (i / 8) * 1.05;
    profile.push(new THREE.Vector2(radius * Math.cos(angle), 0.1 - radius * Math.sin(angle)));
  }
  // Turned so the front of the pattern is where a skirt's is, and drawn with the cloth nearest the waist.
  const geometry = new THREE.LatheGeometry(profile.reverse(), 28, -Math.PI / 2);
  const uv = geometry.getAttribute('uv');
  for (let i = 0; i < uv.count; i += 1) uv.setY(i, 0.86 + uv.getY(i) * 0.14);
  return geometry;
}

/** A skirt on a figure. */
export interface Skirt {
  /** Moves it: `up` 0 sitting to 1 standing, `step` 0 with the legs together to 1 at a step's widest, `forward` how far the shins go forward, radians. */
  move(up: number, step: number, forward: number): void;
}

/** Puts a skirt on a figure: its waist on the `body`, `width` as wide as usual, and its cloth from the `hips`, whose chair seat is at `seat`. */
export function addSkirt(id: string, spec: SkirtSpec, parts: { body: THREE.Group; hips: THREE.Group; seat: number; width: number }, materials: Materials, geometries: Geometries): Skirt {
  const material = skirtMaterial(id, spec, materials);
  const waist = new THREE.Mesh(geometries.get('skirt:waist', waistGeometry), material);
  waist.scale.set(parts.width, 1, 0.8);
  const cloth = new THREE.Mesh(geometries.get(`skirt:${id}`, () => skirtGeometry(spec)), material);
  cloth.position.y = parts.seat;
  for (const mesh of [waist, cloth]) {
    mesh.castShadow = true;
    mesh.receiveShadow = true;
  }
  parts.body.add(waist);
  parts.hips.add(cloth);
  const poses = cloth.morphTargetInfluences ?? [];
  const move = (up: number, step: number, forward: number) => {
    const low = Math.min(1, Math.max(0, forward / LOW_SEAT));
    poses[0] = up * step;
    poses[1] = (1 - up) * (1 - low);
    poses[2] = (1 - up) * low;
  };
  move(0, 0, 0);
  return { move };
}

const PIXELS = 256;

/** The cloth, seen from both sides, drawn once per set of materials; plain where nothing can be drawn. */
function skirtMaterial(id: string, spec: SkirtSpec, materials: Materials): THREE.Material {
  return materials.shared(`skirt:${id}`, () => {
    const finish = { roughness: spec.gloss ? 0.4 : 0.82, metalness: spec.gloss ? 0.08 : 0, side: THREE.DoubleSide };
    const context = spec.draw ? document.createElement('canvas').getContext('2d') : null;
    if (!context || !spec.draw) return new THREE.MeshStandardMaterial({ color: spec.color, ...finish });
    context.canvas.width = PIXELS;
    context.canvas.height = PIXELS;
    const wide = Math.PI * 2 * (0.17 + spec.flare) / 2;
    onCloth(context, PIXELS, wide, spec.length - TOP, spec.draw);
    const map = new THREE.CanvasTexture(context.canvas);
    map.colorSpace = THREE.SRGBColorSpace;
    map.wrapS = THREE.RepeatWrapping;
    map.anisotropy = 4;
    return new THREE.MeshStandardMaterial({ map, ...finish });
  });
}

/** Draws a pattern over a square canvas `size` pixels wide that lies on `wide` by `tall` metres of cloth. */
export function onCloth(context: CanvasRenderingContext2D, size: number, wide: number, tall: number, draw: Pattern): void {
  context.save();
  context.scale(size / wide, size / tall);
  draw(context, wide, tall);
  context.restore();
}

function plain(c: CanvasRenderingContext2D, color: string, wide: number, tall: number) {
  c.fillStyle = color;
  c.fillRect(0, 0, wide, tall);
}

function disc(c: CanvasRenderingContext2D, color: string, x: number, y: number, radius: number) {
  c.fillStyle = color;
  c.beginPath();
  c.arc(x, y, radius, 0, Math.PI * 2);
  c.fill();
}

/** Every place of a staggered grid about `step` apart, a whole number of them round the figure. */
function staggered(wide: number, tall: number, step: number, visit: (x: number, y: number) => void) {
  const across = Math.max(1, Math.round(wide / step));
  const pitch = wide / across;
  for (let row = 0; row * step * 0.8 < tall + step; row += 1) {
    for (let i = 0; i <= across; i += 1) visit((i + (row % 2) / 2) * pitch, row * step * 0.8);
  }
}

export function dots(ground: string, dot: string): Pattern {
  return (c, wide, tall) => {
    plain(c, ground, wide, tall);
    staggered(wide, tall, 0.075, (x, y) => disc(c, dot, x, y, 0.015));
  };
}

/** Small flowers with a leaf each, scattered but the same on every computer. */
export function flowers(ground: string, petals: readonly string[]): Pattern {
  return (c, wide, tall) => {
    plain(c, ground, wide, tall);
    const random = seeded(17);
    let count = 0;
    staggered(wide, tall, 0.095, (x, y) => {
      const [cx, cy, turn] = [x + (random() - 0.5) * 0.03, y + (random() - 0.5) * 0.03, random() * Math.PI];
      disc(c, '#6f9f62', cx + Math.cos(turn) * 0.026, cy + Math.sin(turn) * 0.026, 0.009);
      const color = petals[count % petals.length];
      count += 1;
      for (let i = 0; i < 5; i += 1) {
        const angle = turn + (i / 5) * Math.PI * 2;
        disc(c, color, cx + Math.cos(angle) * 0.013, cy + Math.sin(angle) * 0.013, 0.0095);
      }
      disc(c, '#f2b632', cx, cy, 0.007);
    });
  };
}

/** Rosettes of a leopard: a warm heart in a dark ring that is broken in two places. */
export function leopard(ground: string, heart: string, ring: string): Pattern {
  return (c, wide, tall) => {
    plain(c, ground, wide, tall);
    const random = seeded(23);
    c.lineCap = 'round';
    staggered(wide, tall, 0.066, (x, y) => {
      const [cx, cy, turn, radius] = [x + (random() - 0.5) * 0.018, y + (random() - 0.5) * 0.018, random() * Math.PI, 0.015 + random() * 0.006];
      disc(c, heart, cx, cy, radius);
      c.strokeStyle = ring;
      c.lineWidth = 0.0095;
      for (const from of [turn, turn + Math.PI]) {
        c.beginPath();
        c.arc(cx, cy, radius, from, from + 2.2);
        c.stroke();
      }
      disc(c, ring, cx + 0.033, cy + 0.024, 0.0045);
    });
  };
}

/** A tartan: broad dark bands both ways with thin light lines between them. */
export function tartan(ground: string, band: string, line: string): Pattern {
  return (c, wide, tall) => {
    plain(c, ground, wide, tall);
    const across = Math.max(1, Math.round(wide / 0.13));
    const pitch = wide / across;
    c.globalAlpha = 0.55;
    c.fillStyle = band;
    for (let x = 0; x < wide; x += pitch) c.fillRect(x, 0, pitch * 0.42, tall);
    for (let y = 0; y < tall; y += 0.13) c.fillRect(0, y, wide, 0.055);
    c.globalAlpha = 0.9;
    c.fillStyle = line;
    for (let x = pitch * 0.68; x < wide; x += pitch) c.fillRect(x, 0, 0.007, tall);
    for (let y = 0.09; y < tall; y += 0.13) c.fillRect(0, y, wide, 0.007);
    c.globalAlpha = 1;
  };
}

/** Rows of sequins, some of them catching the light. */
export function sequins(tones: readonly string[]): Pattern {
  return (c, wide, tall) => {
    plain(c, tones[0], wide, tall);
    const random = seeded(31);
    staggered(wide, tall, 0.024, (x, y) => disc(c, tones[Math.floor(random() * tones.length)], x, y, 0.0105));
  };
}

/** Jeans: a seam down the front with buttons, two pockets and a hem, sewn in orange thread. */
export const denim: Pattern = (c, wide, tall) => {
  plain(c, '#4a719e', wide, tall);
  const front = wide / 4;
  c.fillStyle = '#5d86b4';
  for (const x of [front, front * 3]) c.fillRect(x - 0.1, tall * 0.3, 0.2, tall);
  c.fillStyle = '#3f6390';
  c.fillRect(0, tall - 0.02, wide, 0.02);
  c.strokeStyle = '#d9a35c';
  c.lineWidth = 0.004;
  c.beginPath();
  c.moveTo(front, 0);
  c.lineTo(front, tall);
  c.moveTo(0, tall - 0.024);
  c.lineTo(wide, tall - 0.024);
  for (const side of [-1, 1]) {
    c.moveTo(front + side * 0.06, tall * 0.1);
    c.quadraticCurveTo(front + side * 0.075, tall * 0.36, front + side * 0.17, tall * 0.36);
  }
  c.stroke();
  for (let y = tall * 0.2; y < tall - 0.03; y += 0.06) disc(c, '#e0a860', front + 0.014, y, 0.007);
};

/** One colour that deepens toward the hem or the waist. */
export function shaded(from: string, to: string): Pattern {
  return (c, wide, tall) => {
    const fade = c.createLinearGradient(0, 0, 0, tall);
    fade.addColorStop(0, from);
    fade.addColorStop(1, to);
    c.fillStyle = fade;
    c.fillRect(0, 0, wide, tall);
  };
}

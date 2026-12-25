import * as THREE from 'three';
import type { Geometries, Materials } from './materials';

/**
 * The workshop where the shop's softer things, the kitchen and the New Year's decorations are made.
 * A builder puts coloured shapes into its kit; shapes that share a surface become one mesh with a colour per corner, so a desk full of things is cheap to draw. With a `key` the
 * finished meshes are kept, so the same thing on fifty desks is made once.
 */

/** Three numbers, a place in metres or a turn in radians; a plain list, for builders work many of them out. */
export type Triple = readonly number[];
/** Two numbers: a point of an outline or a profile. */
export type Pair = readonly number[];
/** One colour, or the colours of a shape's bottom and its top. */
export type Paint = THREE.ColorRepresentation | readonly THREE.ColorRepresentation[];
/** `clear` is glass one looks into; `glow` gives its colour whatever the light. */
export type Surface = 'matte' | 'shiny' | 'glass' | 'clear' | 'glow';

export interface ShapeOptions {
  turn?: Triple;
  scale?: number | Triple;
  surface?: Surface;
}

interface TubeOptions extends ShapeOptions {
  /** The radius at its end; as at its start when not given. */
  top?: number;
  closed?: boolean;
  steps?: number;
}

export interface PictureOptions {
  turn?: Triple;
  /** The canvas's width; its height follows from the plane's. */
  pixels?: number;
  glow?: boolean;
  clear?: boolean;
}

/** Draws on a canvas `width` by `height`. */
export type Draw = (context: CanvasRenderingContext2D, width: number, height: number) => void;

export interface Picture {
  mesh: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial | THREE.MeshStandardMaterial>;
  /** Draws it again. */
  redraw(draw: Draw): void;
}

/** One group of shapes that keep together: the thing itself, or a part of it that moves. */
export interface Kit {
  /** This kit's own group, to move or hide as a whole. */
  readonly group: THREE.Group;
  /** Any geometry; the helpers below cover most needs. */
  add(shape: () => THREE.BufferGeometry, color: Paint, at?: Triple, options?: ShapeOptions): void;
  ball(color: Paint, radius: number, at: Triple, options?: ShapeOptions & { detail?: number }): void;
  /** A box with soft edges, `round` their radius; `at` is its middle. */
  box(color: Paint, size: Triple, at: Triple, options?: ShapeOptions & { round?: number }): void;
  /** An upright cylinder around its middle; `top` is the radius at the top (0 for a cone). */
  rod(color: Paint, radius: number, height: number, at: Triple, options?: ShapeOptions & { top?: number; sides?: number; open?: boolean }): void;
  /** A ring that faces +z; `arc` is how much of it there is. */
  ring(color: Paint, radius: number, tube: number, at: Triple, options?: ShapeOptions & { arc?: number }): void;
  capsule(color: Paint, radius: number, length: number, at: Triple, options?: ShapeOptions): void;
  /** A profile of [radius, height] points turned around the upright axis: vases, cups, shades. */
  lathe(color: Paint, profile: readonly Pair[], at: Triple, options?: ShapeOptions & { sides?: number }): void;
  /** A round wire along a smooth curve through the points: stems, handles, neon. */
  tube(color: Paint, points: readonly Triple[], radius: number, options?: TubeOptions): void;
  /** A flat shape that faces +z, `depth` thick; its soft edge comes on top, `round` metres on every side. */
  flat(color: Paint, outline: THREE.Shape | readonly Pair[], depth: number, at: Triple, options?: ShapeOptions & { round?: number }): void;
  /** A drawing on a plane that faces +z. */
  picture(size: Pair, at: Triple, draw: Draw, options?: PictureOptions): Picture;
  /** A kit whose shapes move together; `at` is the point they turn around. */
  part(at?: Triple, turn?: Triple): Kit;
  /** `move` runs before every frame with the seconds of the room's clock, which stands still in a still room. */
  moves(move: (clock: number) => void): void;
  /** Small lights that blink in three groups; colours are given out in turn. */
  bulbs(points: readonly Triple[], options: { colors: readonly string[]; size: number; speed?: number }): void;
  /** Steam over something hot: soft puffs that rise, spread and fade within `reach` metres. */
  steam(at: Triple, reach: number): void;
  /** A flame that flickers; `at` is the wick's end and `height` how tall it gets. */
  flame(at: Triple, height: number): void;
}

/** What a builder made: its foot at the origin, facing +z. */
export interface KitThing {
  object: THREE.Group;
  update(clock: number): void;
}

const SURFACES: Record<Surface, () => THREE.Material> = {
  matte: () => new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.85, side: THREE.DoubleSide }),
  shiny: () => new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.28, side: THREE.DoubleSide }),
  glass: () => new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.12, transparent: true, opacity: 0.34, depthWrite: false }),
  clear: () => new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.12, transparent: true, opacity: 0.17, depthWrite: false }),
  glow: () => new THREE.MeshBasicMaterial({ vertexColors: true, side: THREE.DoubleSide }),
};

type Shape = [THREE.BufferGeometry, Float32Array];

const vector = ([x, y, z]: Triple) => new THREE.Vector3(x, y, z);
const euler = ([x, y, z]: Triple) => new THREE.Euler(x, y, z);

interface Bench {
  group: THREE.Group;
  /** The shapes put in, by surface; null for one already made and kept under the key. */
  shapes: Partial<Record<Surface, Shape[] | null>>;
}

/** Builds one thing. With a `key` its meshes are kept by `geometries` and used again for the next one of that key. */
export function make(build: (kit: Kit) => void, materials: Materials, geometries: Geometries, key?: string): KitThing {
  const root = new THREE.Group();
  const moves: ((clock: number) => void)[] = [];
  const benches: Bench[] = [];
  let pictures = 0;
  const nameOf = (bench: number, surface: Surface) => `kit:${key}:${bench}:${surface}`;
  /** A material of this thing alone, or with a key one every thing of the key shares. */
  const ownMaterial = <T extends THREE.Material>(create: () => T): T => {
    pictures += 1;
    return key === undefined ? materials.own(create()) : materials.shared(`kit:${key}:own${pictures}`, create);
  };

  const open = (group: THREE.Group): Kit => {
    const bench: Bench = { group, shapes: {} };
    const index = benches.push(bench) - 1;
    const kit: Kit = {
      group,
      add(shape, color, at = [0, 0, 0], { turn = [0, 0, 0], scale = 1, surface = 'matte' } = {}) {
        if (key !== undefined && geometries.keeps(nameOf(index, surface))) {
          bench.shapes[surface] = null;
          return;
        }
        const geometry = shape();
        const colors = paint(geometry, color);
        const size = typeof scale === 'number' ? new THREE.Vector3(scale, scale, scale) : vector(scale);
        const turned = new THREE.Quaternion().setFromEuler(euler(turn));
        geometry.applyMatrix4(new THREE.Matrix4().compose(vector(at), turned, size));
        (bench.shapes[surface] ??= []).push([geometry, colors]);
      },
      ball: (color, radius, at, options = {}) => {
        const detail = options.detail ?? 18;
        kit.add(() => new THREE.SphereGeometry(radius, detail, Math.ceil(detail * 0.7)), color, at, options);
      },
      box: (color, [w, h, d], at, options = {}) => kit.add(() => softBox(w, h, d, options.round ?? 0.01), color, at, options),
      rod: (color, radius, height, at, options = {}) => kit.add(
        () => new THREE.CylinderGeometry(options.top ?? radius, radius, height, options.sides ?? 20, 1, options.open === true), color, at, options,
      ),
      ring: (color, radius, tube, at, options = {}) => kit.add(() => new THREE.TorusGeometry(radius, tube, 8, 30, options.arc ?? Math.PI * 2), color, at, options),
      capsule: (color, radius, length, at, options = {}) => kit.add(() => new THREE.CapsuleGeometry(radius, length, 5, 14), color, at, options),
      lathe: (color, profile, at, options = {}) => kit.add(
        () => new THREE.LatheGeometry(profile.map(([r, y]) => new THREE.Vector2(r, y)), options.sides ?? 24), color, at, options,
      ),
      tube(color, points, radius, options = {}) {
        const { top = radius, closed = false, steps = points.length * 6 } = options;
        kit.add(() => tubeAlong(points, radius, top, closed, steps), color, [0, 0, 0], options);
        if (closed || points.length === 0) return;
        const [first, last] = Array.isArray(color) ? (color as readonly THREE.ColorRepresentation[]) : [color as THREE.ColorRepresentation, color as THREE.ColorRepresentation];
        kit.ball(first, radius, points[0], { surface: options.surface, detail: 8 });
        if (top > 0.001) kit.ball(last, top, points[points.length - 1], { surface: options.surface, detail: 8 });
      },
      flat(color, outline, depth, at, options = {}) {
        kit.add(() => {
          const shape = outline instanceof THREE.Shape ? outline : new THREE.Shape(outline.map(([x, y]) => new THREE.Vector2(x, y)));
          const edge = Math.min(options.round ?? depth * 0.3, depth * 0.49);
          const geometry = new THREE.ExtrudeGeometry(shape, { depth: depth - edge * 2, bevelThickness: edge, bevelSize: edge, bevelSegments: 2, curveSegments: 10 });
          return geometry.translate(0, 0, edge - depth / 2);
        }, color, at, options);
      },
      picture([w, h], at, draw, { turn = [0, 0, 0], pixels = 256, glow = false, clear = false } = {}) {
        const material = ownMaterial(() => {
          const canvas = document.createElement('canvas');
          canvas.width = pixels;
          canvas.height = Math.max(1, Math.round((pixels * h) / w));
          const map = new THREE.CanvasTexture(canvas);
          map.colorSpace = THREE.SRGBColorSpace;
          map.anisotropy = 4;
          drawOn(canvas, draw);
          return glow
            ? new THREE.MeshBasicMaterial({ map, transparent: clear, depthWrite: !clear })
            : new THREE.MeshStandardMaterial({ map, transparent: clear, roughness: 0.8 });
        });
        const mesh = new THREE.Mesh(new THREE.PlaneGeometry(w, h), material);
        mesh.position.copy(vector(at));
        mesh.rotation.copy(euler(turn));
        mesh.receiveShadow = !glow;
        group.add(mesh);
        return {
          mesh,
          redraw(again) {
            const map = material.map;
            if (!map) return;
            drawOn(map.image as HTMLCanvasElement, again);
            map.needsUpdate = true;
          },
        };
      },
      part(at = [0, 0, 0], turn = [0, 0, 0]) {
        const child = new THREE.Group();
        child.position.copy(vector(at));
        child.rotation.copy(euler(turn));
        group.add(child);
        return open(child);
      },
      moves: move => { moves.push(move); },
      bulbs(points, { colors, size, speed = 1 }) {
        const groups = [0, 1, 2].map(turn => {
          const on = kit.part();
          const off = kit.part();
          points.forEach((at, i) => {
            if ((i + Math.floor(i / 3)) % 3 !== turn) return;
            const color = new THREE.Color(colors[i % colors.length]);
            on.ball(color, size, at, { surface: 'glow', detail: 8 });
            off.ball(color.clone().multiplyScalar(0.6), size * 0.9, at, { detail: 8 });
          });
          return [on.group, off.group] as const;
        });
        kit.moves(clock => groups.forEach(([on, off], i) => {
          on.visible = Math.sin(clock * 1.9 * speed + i * 2.1) > -0.5;
          off.visible = !on.visible;
        }));
      },
      steam(at, reach) {
        const puffs = [0, 1, 2].map(() => {
          const material = ownMaterial(() => new THREE.SpriteMaterial({ map: softDot(64, 0), transparent: true, depthWrite: false }));
          const puff = new THREE.Sprite(material);
          // Nothing one points at.
          puff.raycast = () => {};
          group.add(puff);
          return { puff, material };
        });
        kit.moves(clock => puffs.forEach(({ puff, material }, i) => {
          const rise = (clock * 0.32 + i / 3) % 1;
          puff.position.set(at[0] + Math.sin(clock * 1.3 + i * 2) * reach * 0.14, at[1] + rise * reach, at[2]);
          puff.scale.set(1, 1.5, 1).multiplyScalar(reach * (0.25 + rise * 0.35));
          material.opacity = Math.sin(rise * Math.PI) * 0.6;
        }));
      },
      flame(at, height) {
        const flame = kit.part(at);
        const profile = ([[0, 0], [0.2, 0.12], [0.26, 0.3], [0.17, 0.62], [0.06, 0.88], [0, 1]] as const).map(([r, y]) => [r * height, y * height] as const);
        flame.lathe(['#fff3c4', '#ff8a24'], profile, [0, 0, 0], { surface: 'glow', sides: 10 });
        kit.moves(clock => {
          const wind = Math.sin(clock * 11 + at[0] * 40) * 0.5 + Math.sin(clock * 17.3 + at[2] * 60) * 0.5;
          flame.group.scale.set(1 - wind * 0.07, 1 + wind * 0.13, 1 - wind * 0.07);
          flame.group.rotation.z = Math.sin(clock * 3.1 + at[0] * 30) * 0.09;
        });
      },
    };
    return kit;
  };

  build(open(root));
  benches.forEach((bench, index) => {
    for (const [name, list] of Object.entries(bench.shapes)) {
      const surface = name as Surface;
      const joined = () => join(list ?? []);
      const geometry = key === undefined ? joined() : geometries.get(nameOf(index, surface), joined);
      const mesh = new THREE.Mesh(geometry, materials.shared(`kit:${surface}`, SURFACES[surface]));
      mesh.castShadow = surface === 'matte' || surface === 'shiny';
      mesh.receiveShadow = mesh.castShadow;
      bench.group.add(mesh);
    }
  });
  const update = (clock: number) => {
    for (const move of moves) move(clock);
  };
  update(0);
  return { object: root, update };
}

function drawOn(canvas: HTMLCanvasElement, draw: Draw): void {
  const context = canvas.getContext('2d');
  if (!context) return;
  context.save();
  context.clearRect(0, 0, canvas.width, canvas.height);
  draw(context, canvas.width, canvas.height);
  context.restore();
}

/** Outlines for {@link Kit.flat}, around their middle; `size` is how tall the outline is. */
export function heart(size: number): THREE.Shape {
  const s = size / 2;
  const shape = new THREE.Shape();
  shape.moveTo(0, -s).bezierCurveTo(-s * 0.35, -s * 0.62, -s * 1.12, -s * 0.12, -s * 1.12, s * 0.38);
  shape.bezierCurveTo(-s * 1.12, s * 1.08, -s * 0.24, s * 1.16, 0, s * 0.5).bezierCurveTo(s * 0.24, s * 1.16, s * 1.12, s * 1.08, s * 1.12, s * 0.38);
  shape.bezierCurveTo(s * 1.12, -s * 0.12, s * 0.35, -s * 0.62, 0, -s);
  return shape;
}

export function star(size: number, points = 5, waist = 0.5): THREE.Shape {
  return new THREE.Shape(Array.from({ length: points * 2 }, (_, i) => {
    const r = (size / 2) * (i % 2 ? waist : 1);
    const angle = (i * Math.PI) / points;
    return new THREE.Vector2(Math.sin(angle) * r, Math.cos(angle) * r);
  }));
}

/** The turn of a shape that is rolled first, then tipped forward by `pitch` and then swung round by `yaw`. */
export function aim(yaw: number, pitch = 0, roll = 0): Triple {
  const turned = new THREE.Quaternion().setFromEuler(new THREE.Euler(pitch, yaw, roll, 'YXZ'));
  const { x, y, z } = new THREE.Euler().setFromQuaternion(turned);
  return [x, y, z];
}

/** A filled circle in a drawing. */
export function disc(c: CanvasRenderingContext2D, x: number, y: number, r: number): void {
  c.beginPath();
  c.arc(x, y, r, 0, Math.PI * 2);
  c.fill();
}

/** Clear pixels count as black where a picture is drawn smaller, so white ones get a trace of white first. */
export function clearWhite(c: CanvasRenderingContext2D, width: number, height: number): void {
  c.fillStyle = '#ffffff01';
  c.fillRect(0, 0, width, height);
}

/** A picture of a white dot that fades out from `core`, a share of its radius, to its rim. */
export function softDot(size: number, core: number): THREE.CanvasTexture {
  const canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  drawOn(canvas, c => {
    const r = size / 2;
    clearWhite(c, size, size);
    const soft = c.createRadialGradient(r, r, r * core, r, r, r);
    soft.addColorStop(0, '#ffffff');
    soft.addColorStop(1, '#ffffff00');
    c.fillStyle = soft;
    c.fillRect(0, 0, size, size);
  });
  return new THREE.CanvasTexture(canvas);
}

function tubeAlong(points: readonly Triple[], radius: number, top: number, closed: boolean, steps: number): THREE.BufferGeometry {
  const curve = new THREE.CatmullRomCurve3(points.map(vector), closed);
  const geometry = new THREE.TubeGeometry(curve, steps, radius, 8, closed);
  if (top === radius) return geometry;
  const position = geometry.getAttribute('position');
  const vertex = new THREE.Vector3();
  const middle = new THREE.Vector3();
  for (let i = 0; i < position.count; i += 1) {
    const along = Math.floor(i / 9) / steps;
    curve.getPointAt(along, middle);
    vertex.fromBufferAttribute(position, i).sub(middle).multiplyScalar(1 + (top / radius - 1) * along).add(middle);
    position.setXYZ(i, vertex.x, vertex.y, vertex.z);
  }
  return geometry;
}

/** A box whose edges and corners are rounded: only the outer rows of a finely cut cube become the curve. */
function softBox(w: number, h: number, d: number, round: number): THREE.BufferGeometry {
  const radius = Math.min(round, w / 2, h / 2, d / 2);
  const geometry = new THREE.BoxGeometry(1, 1, 1, 5, 5, 5);
  const position = geometry.getAttribute('position');
  const normal = geometry.getAttribute('normal');
  const flat = [w / 2 - radius, h / 2 - radius, d / 2 - radius] as const;
  for (let i = 0; i < position.count; i += 1) {
    const p = [position.getX(i), position.getY(i), position.getZ(i)] as const;
    const out = p.map(v => v - Math.sign(v) * 0.1);
    const length = Math.hypot(...out);
    const n = out.map(v => v / length);
    normal.setXYZ(i, n[0], n[1], n[2]);
    const at = p.map((v, k) => Math.sign(v) * flat[k] + n[k] * radius);
    position.setXYZ(i, at[0], at[1], at[2]);
  }
  return geometry;
}

/** One colour per corner, from the shape's own bottom to its top when two are given. */
function paint(geometry: THREE.BufferGeometry, color: Paint): Float32Array {
  const position = geometry.getAttribute('position');
  const pair = Array.isArray(color) ? (color as readonly THREE.ColorRepresentation[]) : [color as THREE.ColorRepresentation];
  const from = new THREE.Color(pair[0]);
  const to = pair.length > 1 ? new THREE.Color(pair[1]) : from;
  const colors = new Float32Array(position.count * 3);
  const mix = new THREE.Color();
  geometry.computeBoundingBox();
  const low = geometry.boundingBox?.min.y ?? 0;
  const tall = (geometry.boundingBox?.max.y ?? 0) - low || 1;
  for (let i = 0; i < position.count; i += 1) mix.lerpColors(from, to, (position.getY(i) - low) / tall).toArray(colors, i * 3);
  return colors;
}

function join(shapes: readonly Shape[]): THREE.BufferGeometry {
  const corners = (g: THREE.BufferGeometry) => (g.index ?? g.getAttribute('position')).count;
  const total = shapes.reduce((sum, [g]) => sum + g.getAttribute('position').count, 0);
  const position = new Float32Array(total * 3);
  const normal = new Float32Array(total * 3);
  const color = new Float32Array(total * 3);
  const index = new Uint32Array(shapes.reduce((sum, [g]) => sum + corners(g), 0));
  let first = 0;
  let next = 0;
  for (const [g, colors] of shapes) {
    position.set(g.getAttribute('position').array, first * 3);
    normal.set(g.getAttribute('normal').array, first * 3);
    color.set(colors, first * 3);
    const count = corners(g);
    for (let i = 0; i < count; i += 1) {
      index[next] = first + (g.index ? g.index.getX(i) : i);
      next += 1;
    }
    first += g.getAttribute('position').count;
  }
  const joined = new THREE.BufferGeometry();
  joined.setAttribute('position', new THREE.BufferAttribute(position, 3));
  joined.setAttribute('normal', new THREE.BufferAttribute(normal, 3));
  joined.setAttribute('color', new THREE.BufferAttribute(color, 3));
  joined.setIndex(new THREE.BufferAttribute(index, 1));
  return joined;
}

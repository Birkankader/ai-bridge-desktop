import * as THREE from 'three';
import { seeded } from './props';

/**
 * A leopard's spots as flat shapes: rosettes (a dark ring broken in a few places around a warm heart)
 * in staggered rows, no two alike, with small solid spots between them. Shapes rather than a picture,
 * so the edges stay sharp when the camera comes close to a desk.
 */
export interface LeopardSpots {
  hearts: THREE.BufferGeometry;
  rings: THREE.BufferGeometry;
}

/** The distance between rosettes, and how far the spots stay from the edge. */
const PITCH = 0.044;
const EDGE = 0.004;

type Point = readonly [number, number];

/** Triangles lying flat, facing up; every one given counterclockwise in x and z. */
class Flat {
  private readonly positions: number[] = [];

  triangle(a: Point, b: Point, c: Point): void {
    // x to z turns clockwise seen from above, so the order is turned round to face up.
    for (const [x, z] of [a, c, b]) this.positions.push(x, 0, z);
  }

  /** A closed shape around its middle. */
  blob(middle: Point, rim: readonly Point[]): void {
    rim.forEach((point, i) => this.triangle(middle, point, rim[(i + 1) % rim.length]));
  }

  build(): THREE.BufferGeometry {
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute('position', new THREE.Float32BufferAttribute(this.positions, 3));
    geometry.setAttribute('normal', new THREE.Float32BufferAttribute(this.positions.map((_, i) => (i % 3 === 1 ? 1 : 0)), 3));
    return geometry;
  }
}

/** The spots of a cloth `width` by `depth` around the origin, the same for the same seed. */
export function leopardSpots(width: number, depth: number, seed: number): LeopardSpots {
  const random = seeded(seed);
  const between = (low: number, high: number) => low + random() * (high - low);
  const hearts = new Flat();
  const rings = new Flat();
  // Held inside the cloth, so a spot at the edge is cut straight as printed cloth is.
  const hold = (x: number, z: number): Point => [
    Math.max(-width / 2 + EDGE, Math.min(width / 2 - EDGE, x)),
    Math.max(-depth / 2 + EDGE, Math.min(depth / 2 - EDGE, z)),
  ];

  const rosette = (cx: number, cz: number) => {
    const radius = PITCH * between(0.3, 0.37);
    const stretch = between(0.82, 1.18);
    const lean = between(0, Math.PI);
    const wobble = between(0, Math.PI * 2);
    /** A point at `angle` and `share` of the uneven outline. */
    const at = (angle: number, share: number): Point => {
      const r = radius * share * (1 + 0.1 * Math.sin(angle * 3 + wobble));
      const along = Math.cos(angle) * r * stretch;
      const across = (Math.sin(angle) * r) / stretch;
      return hold(cx + along * Math.cos(lean) - across * Math.sin(lean), cz + along * Math.sin(lean) + across * Math.cos(lean));
    };
    hearts.blob(hold(cx, cz), Array.from({ length: 12 }, (_, i) => at((i / 12) * Math.PI * 2, 0.62)));
    // The ring: two to four strokes, thick in the middle and thin at the ends, with gaps between.
    const strokes = 2 + Math.floor(random() * 3);
    const turn = between(0, Math.PI * 2);
    for (let s = 0; s < strokes; s += 1) {
      const from = turn + ((s + 0.09) / strokes) * Math.PI * 2;
      const to = turn + ((s + between(0.76, 0.93)) / strokes) * Math.PI * 2;
      const thick = between(0.34, 0.5);
      const steps = 8;
      const inner = (i: number) => at(from + ((to - from) * i) / steps, 0.7);
      const outer = (i: number) => at(from + ((to - from) * i) / steps, 0.7 + thick * (0.35 + 0.65 * Math.sin((Math.PI * i) / steps)));
      for (let i = 0; i < steps; i += 1) {
        rings.triangle(inner(i), outer(i), outer(i + 1));
        rings.triangle(inner(i), outer(i + 1), inner(i + 1));
      }
    }
  };

  const rows = Math.ceil(depth / (PITCH * 0.86)) + 1;
  const columns = Math.ceil(width / PITCH) + 1;
  for (let row = 0; row < rows; row += 1) {
    for (let column = 0; column < columns; column += 1) {
      const x = (column - (columns - 1) / 2 + (row % 2 === 0 ? 0.25 : -0.25)) * PITCH + between(-0.05, 0.05) * PITCH;
      const z = (row - (rows - 1) / 2) * PITCH * 0.86 + between(-0.05, 0.05) * PITCH;
      if (Math.abs(x) < width / 2 && Math.abs(z) < depth / 2) rosette(x, z);
      // A small spot in the gap below, between this rosette, the next and the row after.
      const [sx, sz] = [x + PITCH * 0.5, z + PITCH * 0.29];
      const size = PITCH * between(0.05, 0.085);
      if (Math.abs(sx) < width / 2 - size && Math.abs(sz) < depth / 2 - size) {
        const squash = between(0.7, 1.3);
        rings.blob(hold(sx, sz), Array.from({ length: 8 }, (_, i) => hold(sx + Math.cos((i / 8) * Math.PI * 2) * size * squash, sz + (Math.sin((i / 8) * Math.PI * 2) * size) / squash)));
      }
    }
  }
  return { hearts: hearts.build(), rings: rings.build() };
}

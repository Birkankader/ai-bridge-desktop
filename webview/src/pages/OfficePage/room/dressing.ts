import * as THREE from 'three';
import type { Geometries, Materials, RoomPalette } from './materials';
import { seeded } from './props';
import type { Bounds } from './wander';

/** What the room itself is finished with: its boards, the panelling of its walls, the lamps over its desks. */

/** A board is this wide, and this much floor shows between two. */
const BOARD = 0.3;
const SEAM = 0.012;
/** The panelling goes up to here, just under the sills of the windows. */
const PANEL_TOP = 0.8;
const SKIRTING = 0.14;
const BATTEN_EVERY = 0.46;

/**
 * The boards of a wooden floor along x, each a shade of its own and laid with staggered ends: one mesh,
 * its shades in the corners' colours. The same floor on every computer.
 */
export function buildBoards(bounds: Bounds, tones: readonly string[], materials: Materials): THREE.Mesh {
  const random = seeded(41);
  const shades = tones.map(tone => new THREE.Color(tone));
  const positions: number[] = [];
  const colors: number[] = [];
  const index: number[] = [];
  let before = -1;
  for (let z = bounds.minZ; z < bounds.maxZ - 0.01; z += BOARD) {
    const far = Math.min(z + BOARD, bounds.maxZ);
    let x = bounds.minX - random() * 1.6;
    while (x < bounds.maxX) {
      const end = x + 1.3 + random() * 1.3;
      let pick = Math.floor(random() * shades.length);
      if (pick === before) pick = (pick + 1) % shades.length;
      before = pick;
      const from = Math.max(x, bounds.minX);
      const to = Math.min(end - SEAM, bounds.maxX);
      if (to - from > 0.02) {
        const at = positions.length / 3;
        positions.push(from, 0, z, from, 0, far - SEAM, to, 0, far - SEAM, to, 0, z);
        for (let i = 0; i < 4; i += 1) colors.push(shades[pick].r, shades[pick].g, shades[pick].b);
        index.push(at, at + 1, at + 2, at, at + 2, at + 3);
      }
      x = end;
    }
  }
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
  geometry.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
  geometry.setAttribute('normal', new THREE.Float32BufferAttribute(positions.map((_, i) => (i % 3 === 1 ? 1 : 0)), 3));
  geometry.setIndex(index);
  const boards = new THREE.Mesh(geometry, materials.shared('boards', () => new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.7, metalness: 0 })));
  boards.position.y = 0.0025;
  boards.receiveShadow = true;
  return boards;
}

/**
 * The lower half of a wall `along` metres wide, panelled in the room's colour under a rail. It lies along
 * x with its front toward +z, its back on the wall, its middle at the origin.
 */
export function buildPanelling(along: number, palette: RoomPalette, materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const panel = new THREE.Mesh(geometries.box(along, PANEL_TOP - SKIRTING, 0.016), materials.matte(palette.accent));
  panel.position.set(0, (PANEL_TOP + SKIRTING) / 2, 0.008);
  panel.receiveShadow = true;
  group.add(panel);
  const count = Math.max(1, Math.round(along / BATTEN_EVERY));
  const battens = new THREE.InstancedMesh(geometries.box(0.035, PANEL_TOP - SKIRTING, 0.012), materials.matte(palette.accentTrim), count);
  const matrix = new THREE.Matrix4();
  for (let i = 0; i < count; i += 1) {
    battens.setMatrixAt(i, matrix.makeTranslation(((i + 0.5) / count - 0.5) * along, (PANEL_TOP + SKIRTING) / 2, 0.021));
  }
  battens.receiveShadow = true;
  group.add(battens);
  const rail = new THREE.Mesh(geometries.box(along, 0.045, 0.045), materials.matte(palette.accentTrim));
  rail.position.set(0, PANEL_TOP, 0.0225);
  rail.receiveShadow = true;
  group.add(rail);
  return group;
}

/** A lamp on a cord from where a ceiling would be, at `top`: what lights a desk in the evening. */
export function buildPendant(top: number, palette: RoomPalette, materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const metal = materials.matte(palette.night ? '#23262e' : '#3a4048');
  const cord = new THREE.Mesh(geometries.get('pendantCord', () => new THREE.CylinderGeometry(0.008, 0.008, 1, 5)), metal);
  const height = 2.06;
  cord.scale.y = top - height - 0.1;
  cord.position.y = (top + height + 0.1) / 2;
  const rose = new THREE.Mesh(geometries.get('pendantRose', () => new THREE.CylinderGeometry(0.055, 0.055, 0.025, 14)), metal);
  rose.position.y = top;
  const shade = new THREE.Mesh(
    geometries.get('pendantShade', () => new THREE.CylinderGeometry(0.045, 0.2, 0.17, 20, 1, true)),
    materials.shared(`pendant:${palette.accentTrim}`, () => new THREE.MeshStandardMaterial({ color: palette.lamp, roughness: 0.55, side: THREE.DoubleSide })),
  );
  shade.position.y = height + 0.02;
  const cap = new THREE.Mesh(geometries.get('pendantCap', () => new THREE.CylinderGeometry(0.03, 0.05, 0.05, 14)), metal);
  cap.position.y = height + 0.125;
  const bulb = new THREE.Mesh(
    geometries.get('pendantBulb', () => new THREE.SphereGeometry(0.06, 12, 8)),
    palette.night ? materials.glow('#ffe3b0') : materials.matte('#fff6e2'),
  );
  bulb.position.y = height - 0.02;
  group.add(cord, rose, shade, cap, bulb);
  return group;
}

/** A string of small warm bulbs that sags from nail to nail along a wall: along x, `along` metres wide. */
export function buildStringLights(along: number, palette: RoomPalette, materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const spans = Math.max(2, Math.round(along / 2.1));
  const each = along / spans;
  const sag = 0.17;
  /** How far under the nails the string hangs `x` metres along. */
  const under = (x: number) => {
    const s = (((x % each) + each) % each) / each;
    return sag * 4 * s * (1 - s);
  };
  const steps = spans * 10;
  const points = Array.from({ length: steps + 1 }, (_, i) => {
    const x = (i / steps) * along;
    return new THREE.Vector3(x - along / 2, -under(x), 0);
  });
  // A thin tube of few sides: a line would be a pixel wide however near the camera comes.
  const cable = new THREE.Mesh(
    new THREE.TubeGeometry(new THREE.CatmullRomCurve3(points), steps, 0.006, 4),
    materials.matte(palette.night ? '#1d2028' : '#5a5f66'),
  );
  group.add(cable);
  const count = spans * 5;
  const bulbs = new THREE.InstancedMesh(
    geometries.get('stringBulb', () => new THREE.SphereGeometry(0.032, 10, 8)),
    palette.night ? materials.glow('#ffd894') : materials.shared('stringBulb', () => new THREE.MeshStandardMaterial({ color: '#ffe9bd', emissive: '#ffcf78', emissiveIntensity: 0.45, roughness: 0.4 })),
    count,
  );
  const matrix = new THREE.Matrix4();
  for (let i = 0; i < count; i += 1) {
    const x = ((i + 0.5) / count) * along;
    bulbs.setMatrixAt(i, matrix.makeTranslation(x - along / 2, -under(x) - 0.045, 0));
  }
  group.add(bulbs);
  return group;
}

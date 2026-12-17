import * as THREE from 'three';
import type { Geometries, Materials } from './materials';
import { mesh } from './props';
import { BLADE, cellAt, NONE, SNOW_DEEP, type SnowGrid } from './snowfall';

/**
 * The robot that ploughs the snow off the walkways at New Year, and the snow itself as it lies on the
 * floor. The plough is a small orange tractor on two tracks with a wide blade in front, a lit visor and
 * a beacon on its roof that turns while it works; snow heaps up on the blade as it goes. Built facing
 * +z, standing on the origin. Its pad is a striped plate by the back wall.
 */

export interface Plow {
  root: THREE.Group;
  /** Moves it for one frame: `running` while it is out, `time` the server's clock in seconds for the lights. */
  update(time: number, running: boolean): void;
}

export function buildPlow(materials: Materials, geometries: Geometries): Plow {
  const root = new THREE.Group();
  const orange = materials.matte('#f28c1b');
  const dark = materials.matte('#2a2f36');
  const steel = materials.shiny('#9aa3ad');

  for (const side of [-1, 1]) {
    const track = mesh(geometries.roundBox(0.1, 0.14, 0.5, 0.05), dark);
    track.position.set(side * 0.2, 0.07, 0);
    root.add(track);
  }
  const body = mesh(geometries.roundBox(0.36, 0.22, 0.44, 0.06), orange);
  body.position.y = 0.23;
  root.add(body);
  const cab = mesh(geometries.roundBox(0.28, 0.18, 0.24, 0.06), orange);
  cab.position.set(0, 0.42, -0.06);
  root.add(cab);
  const visor = mesh(geometries.roundBox(0.22, 0.08, 0.02, 0.03), dark, false);
  visor.position.set(0, 0.44, 0.065);
  root.add(visor);
  const eyes: THREE.Mesh[] = [];
  for (const side of [-1, 1]) {
    const eye = mesh(geometries.get('plow:eye', () => new THREE.SphereGeometry(0.018, 10, 8)), materials.glow('#ffe58a'), false);
    eye.position.set(side * 0.05, 0.445, 0.078);
    root.add(eye);
    eyes.push(eye);
  }
  const beacon = mesh(geometries.get('plow:beacon', () => new THREE.CylinderGeometry(0.035, 0.04, 0.05, 12)), materials.glow('#ffb020'), false);
  beacon.position.set(0, 0.535, -0.06);
  root.add(beacon);
  const beam = mesh(geometries.roundBox(0.02, 0.03, 0.06, 0.008), materials.glow('#fff3c4'), false);
  beam.position.set(0, 0.535, -0.06);
  root.add(beam);

  // The blade: as wide as the lane it clears, on two arms in front.
  const blade = mesh(geometries.roundBox(BLADE * 2, 0.16, 0.035, 0.012), steel);
  blade.position.set(0, 0.09, 0.36);
  blade.rotation.x = -0.25;
  root.add(blade);
  for (const side of [-1, 1]) {
    const arm = mesh(geometries.box(0.03, 0.03, 0.16), dark, false);
    arm.position.set(side * 0.13, 0.12, 0.27);
    root.add(arm);
  }
  // What it pushes along: a heap on the blade while it works.
  const heap = mesh(geometries.get('plow:heap', () => new THREE.SphereGeometry(1, 12, 8, 0, Math.PI * 2, 0, Math.PI / 2)), materials.matte('#f6f9ff'));
  heap.scale.set(BLADE * 0.9, 0.07, 0.12);
  heap.position.set(0, 0, 0.47);
  root.add(heap);

  return {
    root,
    update(time, running) {
      heap.visible = running;
      beam.visible = running;
      beam.rotation.y = running ? time * 5 : 0;
      const blink = (time % 4.1) < 0.12 ? 0.15 : 1;
      for (const eye of eyes) eye.scale.y = blink;
      // The heap shakes a little as it is pushed along.
      if (running) heap.scale.y = 0.06 + Math.abs(Math.sin(time * 6)) * 0.02;
    },
  };
}

/** The plough's pad: a plate with yellow and black stripes by the back wall. */
export function buildPlowPad(materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const plate = mesh(geometries.roundBox(0.8, 0.02, 0.7, 0.01), materials.matte('#3a4452'), false);
  plate.position.y = 0.01;
  group.add(plate);
  const stripe = geometries.box(0.07, 0.004, 0.7);
  for (let i = 0; i < 5; i += 1) {
    const s = mesh(stripe, materials.matte('#f2c21b'), false);
    s.position.set(-0.32 + i * 0.16, 0.022, 0);
    group.add(s);
  }
  return group;
}

/** The snow on the floor as a surface whose height follows the depth of each cell. */
export interface SnowCover {
  object: THREE.Mesh;
  /** Lays the snow as deep as `depths` says, cell by cell. */
  update(depths: Float32Array): void;
  dispose(): void;
}

/** Thinner than this, snow is not drawn: the floor would flicker through it. */
const THINNEST = 0.004;
/** Where there is none, the surface goes this far under the floor, out of sight. */
const UNDER = -0.03;
/** Thin snow is grey slush, trodden or freshly fallen on a ploughed walkway; deep snow is white. */
const SLUSH = new THREE.Color('#aeb9c6');
const WHITE = new THREE.Color('#f8fbff');

export function buildSnowCover(grid: SnowGrid): SnowCover {
  const { bounds, cols, rows } = grid;
  const width = bounds.maxX - bounds.minX;
  const depth = bounds.maxZ - bounds.minZ;
  const geometry = new THREE.PlaneGeometry(cols * grid.cell, rows * grid.cell, cols, rows);
  geometry.rotateX(-Math.PI / 2);
  // The plane's first row is at -z: move it so it starts at the back wall, then clip what lies past the walls.
  geometry.translate(bounds.minX + (cols * grid.cell) / 2, 0, bounds.minZ + (rows * grid.cell) / 2);
  const positions = geometry.attributes.position as THREE.BufferAttribute;
  for (let i = 0; i < positions.count; i += 1) {
    positions.setX(i, Math.min(bounds.minX + width, positions.getX(i)));
    positions.setZ(i, Math.min(bounds.minZ + depth, positions.getZ(i)));
  }
  const colors = new THREE.BufferAttribute(new Float32Array(positions.count * 3), 3);
  geometry.setAttribute('color', colors);
  const material = new THREE.MeshStandardMaterial({ color: '#ffffff', vertexColors: true, roughness: 0.92, metalness: 0 });
  const shade = new THREE.Color();
  const object = new THREE.Mesh(geometry, material);
  object.receiveShadow = true;
  object.name = 'snowcover';
  const heights = new Float32Array(positions.count);

  return {
    object,
    update(depths) {
      // Each corner of a cell is as deep as the cells around it on average, and under the floor
      // next to a cell without snow, so the snow ends at a desk's foot and dips where it was cleared.
      for (let row = 0; row <= rows; row += 1) {
        for (let col = 0; col <= cols; col += 1) {
          let sum = 0;
          let count = 0;
          let bare = false;
          for (const [dc, dr] of [[-1, -1], [0, -1], [-1, 0], [0, 0]]) {
            const c = col + dc;
            const r = row + dr;
            if (c < 0 || r < 0 || c >= cols || r >= rows) continue;
            const d = depths[r * cols + c];
            if (grid.kinds[r * cols + c] === NONE) bare = true;
            sum += d;
            count += 1;
          }
          const average = count > 0 ? sum / count : 0;
          heights[row * (cols + 1) + col] = bare || average < THINNEST ? UNDER : average;
        }
      }
      for (let i = 0; i < positions.count; i += 1) {
        const height = heights[i];
        positions.setY(i, height);
        const deep = Math.min(1, Math.max(0, (height - THINNEST) / (SNOW_DEEP * 0.7)));
        shade.copy(SLUSH).lerp(WHITE, Math.pow(deep, 0.6));
        colors.setXYZ(i, shade.r, shade.g, shade.b);
      }
      positions.needsUpdate = true;
      colors.needsUpdate = true;
      geometry.computeVertexNormals();
    },
    dispose() {
      geometry.dispose();
      material.dispose();
    },
  };
}

/** Whether a point of the room has snow under it in the cover as last laid. */
export function snowUnder(grid: SnowGrid, depths: Float32Array, point: { x: number; z: number }): boolean {
  const index = cellAt(grid, point);
  return index >= 0 && depths[index] >= THINNEST;
}

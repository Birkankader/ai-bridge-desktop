import * as THREE from 'three';
import type { Geometries, Materials } from './materials';
import type { Bounds } from './wander';

/**
 * What the room wears for a season the office server names. At New Year (`newyear`) snow falls over
 * the room, a tree with lights and a few presents stands in the front corner on the right (the
 * corner officeFloor.ts keeps free), and everyone wears a Santa hat (OfficeScene puts it on). The snow
 * falls by the server's clock like everything else, and stands still with the room in still mode.
 */

export type Season = 'newyear';

/** Snow over the room: flakes that fall from above the walls to the floor and start again. */
export interface Snow {
  object: THREE.Points;
  /** The flakes at `t`, seconds on the server's clock. */
  update(t: number): void;
  dispose(): void;
}

/** Flakes per square metre of floor, and the most there are. */
const FLAKES_PER_SQUARE_METRE = 5;
const MOST_FLAKES = 1600;

function flakeTexture(): THREE.Texture | null {
  const canvas = document.createElement('canvas');
  canvas.width = 32;
  canvas.height = 32;
  const context = canvas.getContext('2d');
  if (!context) return null;
  const gradient = context.createRadialGradient(16, 16, 1, 16, 16, 15);
  gradient.addColorStop(0, 'rgba(255,255,255,1)');
  gradient.addColorStop(0.5, 'rgba(255,255,255,0.85)');
  gradient.addColorStop(1, 'rgba(255,255,255,0)');
  context.fillStyle = gradient;
  context.fillRect(0, 0, 32, 32);
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  return texture;
}

/** A small generator, the same on every computer. */
function random(seed: number) {
  let state = seed >>> 0 || 1;
  return () => {
    state ^= state << 13; state >>>= 0;
    state ^= state >>> 17;
    state ^= state << 5; state >>>= 0;
    return state / 0x1_0000_0000;
  };
}

/** Snow over `bounds`, falling from `top` metres. */
export function buildSnow(bounds: Bounds, top: number): Snow {
  const width = bounds.maxX - bounds.minX;
  const depth = bounds.maxZ - bounds.minZ;
  const count = Math.min(MOST_FLAKES, Math.max(60, Math.round(width * depth * FLAKES_PER_SQUARE_METRE)));
  const next = random(0x5e05);
  const start = new Float32Array(count * 4);
  for (let i = 0; i < count; i += 1) {
    start[i * 4] = bounds.minX + next() * width;
    start[i * 4 + 1] = bounds.minZ + next() * depth;
    // How fast it falls, and where in its fall it starts.
    start[i * 4 + 2] = 0.28 + next() * 0.3;
    start[i * 4 + 3] = next() * top;
  }
  const positions = new Float32Array(count * 3);
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', new THREE.BufferAttribute(positions, 3));
  const map = flakeTexture();
  const material = new THREE.PointsMaterial({
    color: '#ffffff',
    size: 5,
    sizeAttenuation: false,
    map,
    transparent: true,
    opacity: 0.9,
    depthWrite: false,
  });
  const object = new THREE.Points(geometry, material);
  object.frustumCulled = false;
  object.renderOrder = 3;
  const update = (t: number) => {
    for (let i = 0; i < count; i += 1) {
      const fall = start[i * 4 + 2];
      const y = top - ((t * fall + start[i * 4 + 3]) % top);
      const sway = Math.sin(t * 0.7 + i * 1.7) * 0.18;
      positions[i * 3] = start[i * 4] + sway;
      positions[i * 3 + 1] = y;
      positions[i * 3 + 2] = start[i * 4 + 1] + Math.cos(t * 0.5 + i) * 0.1;
    }
    geometry.attributes.position.needsUpdate = true;
  };
  update(0);
  return {
    object,
    update,
    dispose() {
      geometry.dispose();
      map?.dispose();
      material.dispose();
    },
  };
}

/** The New Year's tree with its lights, which blink by the server's clock. */
export interface Tree {
  object: THREE.Group;
  update(t: number): void;
}

const LIGHT_COLORS = ['#ffd54a', '#ff6b6b', '#6bb8ff', '#8dff9a'] as const;

/**
 * The tree, standing on the floor at its origin, at most 0.36 m out from its middle so it keeps off
 * the walkways round the corner: a pot, three tiers, a star, baubles, lights and presents.
 */
export function buildTree(materials: Materials, geometries: Geometries, night: boolean): Tree {
  const tree = new THREE.Group();
  const mesh = (geometry: THREE.BufferGeometry, material: THREE.Material, x: number, y: number, z: number) => {
    const m = new THREE.Mesh(geometry, material);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    tree.add(m);
    return m;
  };
  mesh(geometries.get('tree:pot', () => new THREE.CylinderGeometry(0.16, 0.12, 0.24, 14)), materials.matte('#a8452f'), 0, 0.12, 0);
  mesh(geometries.get('tree:trunk', () => new THREE.CylinderGeometry(0.04, 0.05, 0.2, 8)), materials.matte('#6e4228'), 0, 0.32, 0);
  const green = [materials.matte('#2e7d32', true), materials.matte('#358a3a', true), materials.matte('#3c9a42', true)];
  const tiers = [
    { radius: 0.36, height: 0.55, y: 0.62 },
    { radius: 0.29, height: 0.48, y: 0.95 },
    { radius: 0.2, height: 0.42, y: 1.25 },
  ];
  tiers.forEach((tier, i) => {
    mesh(geometries.get(`tree:tier${i}`, () => new THREE.ConeGeometry(tier.radius, tier.height, 9)), green[i], 0, tier.y, 0);
  });
  const star = mesh(geometries.get('tree:star', () => new THREE.OctahedronGeometry(0.075)), materials.glow('#ffd54a'), 0, 1.5, 0);
  star.castShadow = false;
  // Baubles on the tiers' slopes, and lights between them that blink.
  const bauble = geometries.get('tree:bauble', () => new THREE.SphereGeometry(0.032, 10, 8));
  const bulb = geometries.get('tree:bulb', () => new THREE.SphereGeometry(0.018, 8, 6));
  const baubleColors = [materials.shiny('#d22f3c'), materials.shiny('#e2b43c'), materials.shiny('#3f6fd8')];
  const lights: { mesh: THREE.Mesh; on: THREE.Material; off: THREE.Material; phase: number }[] = [];
  let k = 0;
  tiers.forEach((tier, i) => {
    const around = 7 - i;
    // On the cone's slope: `share` of the way up a tier, its surface is (1 - share) of its radius out.
    const onSlope = (share: number, out: number) => ({ r: tier.radius * (1 - share) + out, y: tier.y - tier.height / 2 + tier.height * share });
    for (let j = 0; j < around; j += 1) {
      const a = (j / around) * Math.PI * 2 + i * 0.6;
      const low = onSlope(0.14, 0.02);
      mesh(bauble, baubleColors[(j + i) % baubleColors.length], Math.cos(a) * low.r, low.y, Math.sin(a) * low.r);
      const high = onSlope(0.45, 0.012);
      const color = LIGHT_COLORS[k % LIGHT_COLORS.length];
      const b = mesh(bulb, materials.glow(color), Math.cos(a + 0.45) * high.r, high.y, Math.sin(a + 0.45) * high.r);
      b.castShadow = false;
      lights.push({ mesh: b, on: materials.glow(color), off: materials.matte(night ? '#3a3f4a' : '#c9ccd2'), phase: k * 0.37 });
      k += 1;
    }
  });
  // Presents round the pot.
  const presents = [
    { w: 0.2, h: 0.14, d: 0.18, x: 0.22, z: 0.12, turn: 0.3, box: '#c62f3a', ribbon: '#f4d35e' },
    { w: 0.16, h: 0.16, d: 0.16, x: -0.08, z: 0.26, turn: -0.2, box: '#2f6fd1', ribbon: '#f4f1ea' },
    { w: 0.14, h: 0.1, d: 0.22, x: 0.26, z: -0.12, turn: 0.8, box: '#3f9a52', ribbon: '#e2504c' },
  ];
  for (const present of presents) {
    const box = mesh(geometries.box(present.w, present.h, present.d), materials.matte(present.box), present.x, present.h / 2, present.z);
    box.rotation.y = present.turn;
    const ribbon = materials.matte(present.ribbon);
    const across = new THREE.Mesh(geometries.box(present.w + 0.004, present.h + 0.004, 0.025), ribbon);
    const along = new THREE.Mesh(geometries.box(0.025, present.h + 0.004, present.d + 0.004), ribbon);
    box.add(across, along);
  }
  return {
    object: tree,
    update(t) {
      for (const light of lights) light.mesh.material = Math.sin(t * 2.2 + light.phase * 3) > -0.35 ? light.on : light.off;
      star.rotation.y = t * 0.6;
    },
  };
}

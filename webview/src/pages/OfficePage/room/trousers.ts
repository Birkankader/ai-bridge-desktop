import * as THREE from 'three';
import type { Geometries, Materials } from './materials';
import { onCloth, tartan, type Pattern } from './skirts';

/**
 * The trousers of the office's shop, on the legs a figure has already (character.ts): the cloth of the
 * thigh and of the shin, the shoes, and the little that is built on them, a turned-up hem or a pocket.
 */
export interface TrouserSpec {
  color: string;
  shoes: string;
  /** Shoes that shine, as polished ones do. */
  polished?: boolean;
  /** Shorts end at the knee: the shin is bare, with a sock over the shoe. */
  short?: boolean;
  /** A stripe down the outside of each leg. */
  stripe?: string;
  /** The turned-up hem, or the ribbed one of joggers. */
  hem?: string;
  /** A pocket with a flap on the outside of each thigh. */
  pocket?: string;
  draw?: Pattern;
}

export const TROUSERS: Record<string, TrouserSpec> = {
  'trousers.jeans': { color: '#3b5f8a', shoes: '#f1efe9', hem: '#8fb0d2', stripe: '#d39a55' },
  'trousers.chinos': { color: '#c9ac7c', shoes: '#7a4a2b', hem: '#b89968' },
  'trousers.shorts': { color: '#4b6b4f', shoes: '#f1efe9', short: true },
  'trousers.joggers': { color: '#595f69', shoes: '#f1efe9', stripe: '#f4f5f7', hem: '#474c55' },
  'trousers.cargo': { color: '#6b6f4a', shoes: '#5a4030', pocket: '#5a5e3d' },
  'trousers.plaid': { color: '#6d7078', shoes: '#4a2f22', polished: true, draw: tartan('#7b7f88', '#3b3f49', '#d9d4c6') },
  'trousers.suit': { color: '#2f3a4f', shoes: '#17171a', polished: true },
};

/** The thread of a jeans' seam is thin; every other stripe is a ribbon. */
const RIBBON = 0.045;
const THREAD = 0.008;
const PIXELS = 128;

/** What the legs wear: the material of the thigh and the shin, and the shoes'. */
export interface Trousers {
  thigh: THREE.Material;
  shin: THREE.Material;
  shoe: THREE.Material;
}

function cloth(id: string, spec: TrouserSpec, materials: Materials): THREE.Material {
  if (!spec.draw && !spec.stripe) return materials.matte(spec.color);
  return materials.shared(`wear:${id}`, () => {
    const context = document.createElement('canvas').getContext('2d');
    if (!context) return new THREE.MeshStandardMaterial({ color: spec.color, roughness: 0.85 });
    context.canvas.width = PIXELS;
    context.canvas.height = PIXELS;
    // Round a leg and down one half of it, in metres. The outside is a quarter turn from the front, on either leg.
    onCloth(context, PIXELS, 0.45, 0.36, (c, wide, tall) => {
      if (spec.draw) spec.draw(c, wide, tall);
      else {
        c.fillStyle = spec.color;
        c.fillRect(0, 0, wide, tall);
      }
      if (!spec.stripe) return;
      const width = id === 'trousers.jeans' ? THREAD : RIBBON;
      c.fillStyle = spec.stripe;
      for (const x of [0, wide / 2, wide]) c.fillRect(x - width / 2, 0, width, tall);
    });
    const map = new THREE.CanvasTexture(context.canvas);
    map.colorSpace = THREE.SRGBColorSpace;
    map.wrapS = THREE.RepeatWrapping;
    map.anisotropy = 4;
    return new THREE.MeshStandardMaterial({ map, roughness: 0.85 });
  });
}

/** The trousers `id` on legs of this `skin`, or null when this version does not draw them. */
export function dressLegs(id: string | undefined, materials: Materials, skin: string): Trousers | null {
  const spec = id ? TROUSERS[id] : undefined;
  if (!id || !spec) return null;
  const thigh = cloth(id, spec, materials);
  return {
    thigh,
    shin: spec.short ? materials.matte(skin) : thigh,
    shoe: spec.polished
      ? materials.shared(`wear:polished:${spec.shoes}`, () => new THREE.MeshStandardMaterial({ color: spec.shoes, roughness: 0.3, metalness: 0.05 }))
      : materials.matte(spec.shoes),
  };
}

/** What is built on one leg besides its cloth: on the thigh under `hip` and on the shin under `knee`; `side` 1 is the wearer's left. */
export function addTrouserParts(id: string | undefined, leg: { hip: THREE.Group; knee: THREE.Group }, side: 1 | -1, materials: Materials, geometries: Geometries): void {
  const spec = id ? TROUSERS[id] : undefined;
  if (!spec) return;
  const add = (parent: THREE.Group, geometry: THREE.BufferGeometry, color: string, x: number, y: number, z: number) => {
    const m = new THREE.Mesh(geometry, materials.matte(color));
    m.castShadow = true;
    m.receiveShadow = true;
    m.position.set(x, y, z);
    parent.add(m);
    return m;
  };
  if (spec.hem) add(leg.knee, geometries.get('wear:hem', () => new THREE.CylinderGeometry(0.069, 0.072, 0.045, 14)), spec.hem, 0, -0.355, 0);
  if (spec.pocket) {
    add(leg.hip, geometries.roundBox(0.03, 0.12, 0.1, 0.012), spec.pocket, side * 0.07, -0.18, 0);
    add(leg.hip, geometries.roundBox(0.036, 0.035, 0.108, 0.012), spec.color, side * 0.071, -0.13, 0);
  }
  if (spec.short) {
    // The leg of the shorts stands off the thigh a little; a white sock shows over the shoe.
    add(leg.hip, geometries.get('wear:shorts', () => new THREE.CylinderGeometry(0.079, 0.09, 0.2, 16)), spec.color, 0, -0.16, 0);
    add(leg.knee, geometries.get('wear:sock', () => new THREE.CylinderGeometry(0.067, 0.064, 0.1, 14)), '#f4f5f7', 0, -0.33, 0);
  }
}

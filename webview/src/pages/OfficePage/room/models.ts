import * as THREE from 'three';
import type { Geometries, Materials } from './materials';
import baked from './models/adminModels.json';

/**
 * The models designed in Blender: the office admin's crown, cape and things. Their source is the
 * script `models/admin_models.py`, which bakes every model into `models/adminModels.json` as plain
 * triangles per material name; this turns one into meshes with the room's own materials. All of it
 * is in the bundle and built at once, like the rest of the room: nothing is fetched or awaited.
 */

/** The baked models, each as the script's header says it stands. */
export const MODEL_NAMES = ['crown', 'cape', 'capeMantle', 'nameplate', 'banhammer', 'goblet', 'serverrack'] as const;
export type ModelName = (typeof MODEL_NAMES)[number];

/** One material's triangles of a model, in the room's axes and metres. */
interface BakedPart {
  positions: number[];
  normals: number[];
  indices: number[];
}

const MODELS = (baked as { models: Record<string, Record<string, BakedPart>> }).models;

/** The look of each material name the script uses. */
const LOOKS: Readonly<Record<string, (materials: Materials) => THREE.Material>> = {
  gold: m => m.shiny('#f2c14e'),
  steel: m => m.shiny('#c9ccd2'),
  velvet: m => m.matte('#b01e2f'),
  ermine: m => m.matte('#f7f2e6'),
  ermineSpot: m => m.matte('#2a2522'),
  pearl: m => m.shiny('#fbf7ee'),
  ruby: m => m.jewel('#e0284a'),
  sapphire: m => m.jewel('#2f7fe8'),
  emerald: m => m.jewel('#2fbf7a'),
  wood: m => m.matte('#5b3a24'),
  ink: m => m.matte('#1c1e23'),
  banRed: m => m.matte('#c8323a'),
  wine: m => m.shiny('#6a1026'),
  darkMetal: m => m.matte('#2c3038'),
  rackFace: m => m.matte('#14171c'),
  unit: m => m.matte('#4a515e'),
  screen: m => m.glow('#3ee0c0'),
  ledA: m => m.glow('#3ee07a'),
  ledB: m => m.glow('#3ee07a'),
  ledC: m => m.glow('#ffb23e'),
  ledD: m => m.glow('#4aa8ff'),
  ledE: m => m.glow('#ff4d4d'),
};

/** The material names of a model, as the script baked them. */
export function modelMaterials(name: ModelName): string[] {
  return Object.keys(MODELS[name] ?? {});
}

function geometryOf(part: BakedPart): THREE.BufferGeometry {
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', new THREE.Float32BufferAttribute(part.positions, 3));
  geometry.setAttribute('normal', new THREE.Float32BufferAttribute(part.normals, 3));
  geometry.setIndex(part.indices);
  return geometry;
}

/**
 * One baked model as a group of meshes, one per material, each named after its material. The
 * geometries are shared through `geometries`; `replace` gives a material name another material,
 * such as one of the caller's own to blink a light.
 */
export function buildModel(
  name: ModelName,
  materials: Materials,
  geometries: Geometries,
  replace?: Readonly<Record<string, THREE.Material>>,
): THREE.Group {
  const group = new THREE.Group();
  for (const [key, part] of Object.entries(MODELS[name] ?? {})) {
    const material = replace?.[key] ?? LOOKS[key]?.(materials) ?? materials.matte('#b8b8b8');
    const mesh = new THREE.Mesh(geometries.get(`model:${name}:${key}`, () => geometryOf(part)), material);
    mesh.name = key;
    // A light casts no shadow and takes none.
    const lit = !(material instanceof THREE.MeshBasicMaterial);
    mesh.castShadow = lit;
    mesh.receiveShadow = lit;
    group.add(mesh);
  }
  return group;
}

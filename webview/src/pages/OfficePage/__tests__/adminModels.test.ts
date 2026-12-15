import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { buildCharacter } from '../room/character';
import { buildItem, type ItemContext } from '../room/items';
import { CAPE, choiceOf, CROWN, HAIR_STYLES, lookKey, lookOf, readChoice } from '../room/look';
import { DAY, Geometries, Materials } from '../room/materials';
import { buildModel, MODEL_NAMES, modelMaterials, type ModelName } from '../room/models';
import baked from '../room/models/adminModels.json';
import type { Screens } from '../room/props';
import { buildRoomItem } from '../room/roomItems';

/** The size each model is designed at, in metres: [least, most] of its width, height and depth. */
const SIZES: Record<ModelName, { x: [number, number]; y: [number, number]; z: [number, number] }> = {
  crown: { x: [0.3, 0.45], y: [0.12, 0.25], z: [0.3, 0.45] },
  cape: { x: [0.45, 0.65], y: [0.08, 0.2], z: [0.3, 0.5] },
  capeMantle: { x: [0.5, 0.7], y: [0.25, 0.45], z: [0.15, 0.3] },
  nameplate: { x: [0.2, 0.36], y: [0.05, 0.12], z: [0.05, 0.12] },
  banhammer: { x: [0.12, 0.25], y: [0.2, 0.35], z: [0.08, 0.16] },
  goblet: { x: [0.08, 0.14], y: [0.13, 0.22], z: [0.08, 0.14] },
  serverrack: { x: [0.5, 0.75], y: [1.6, 2.1], z: [0.5, 0.8] },
};

let materials: Materials;
let geometries: Geometries;

beforeEach(() => {
  // jsdom draws no canvas: the sleeping "z" is then a blank picture, as on a computer without one.
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
  materials = new Materials();
  geometries = new Geometries();
});

afterEach(() => {
  materials.dispose();
  geometries.dispose();
  vi.restoreAllMocks();
});

function meshesOf(object: THREE.Object3D): THREE.Mesh[] {
  const meshes: THREE.Mesh[] = [];
  object.traverse(child => {
    if ((child as THREE.Mesh).isMesh) meshes.push(child as THREE.Mesh);
  });
  return meshes;
}

describe('the models baked from Blender', () => {
  it('holds exactly the models the room builds, each a sound triangle mesh', () => {
    const models = (baked as { models: Record<string, Record<string, { positions: number[]; normals: number[]; indices: number[] }>> }).models;
    expect(Object.keys(models).sort()).toEqual([...MODEL_NAMES].sort());
    for (const [name, parts] of Object.entries(models)) {
      expect(Object.keys(parts).length, name).toBeGreaterThan(0);
      for (const [material, part] of Object.entries(parts)) {
        const vertices = part.positions.length / 3;
        expect(Number.isInteger(vertices) && vertices > 0, `${name}/${material}`).toBe(true);
        expect(part.normals.length, `${name}/${material}`).toBe(part.positions.length);
        expect(part.indices.length % 3, `${name}/${material}`).toBe(0);
        expect(Math.max(...part.indices), `${name}/${material}`).toBeLessThan(vertices);
        expect(Math.min(...part.indices), `${name}/${material}`).toBeGreaterThanOrEqual(0);
        expect([...part.positions, ...part.normals].every(Number.isFinite), `${name}/${material}`).toBe(true);
      }
    }
  });

  it('builds each model at the size it was designed, standing on its foot', () => {
    for (const name of MODEL_NAMES) {
      const group = buildModel(name, materials, geometries);
      expect(group.children.length, name).toBe(modelMaterials(name).length);
      const box = new THREE.Box3().setFromObject(group, true);
      const size = box.getSize(new THREE.Vector3());
      for (const axis of ['x', 'y', 'z'] as const) {
        expect(size[axis], `${name} ${axis}`).toBeGreaterThan(SIZES[name][axis][0]);
        expect(size[axis], `${name} ${axis}`).toBeLessThan(SIZES[name][axis][1]);
      }
      // Symmetric about its middle from left to right.
      expect(Math.abs(box.min.x + box.max.x), name).toBeLessThan(0.01);
      // The mantle hangs down from the origin, the collar lies on the shoulders; the rest stand on the origin.
      if (name === 'capeMantle') expect(box.max.y, name).toBeLessThan(0.01);
      else if (name === 'cape') expect(box.min.y, name).toBeGreaterThan(0.25);
      else expect(Math.abs(box.min.y), name).toBeLessThan(0.002);
    }
  });

  it('gives every material name of the script a look of its own, and lights no shadow', () => {
    const fallback = materials.matte('#b8b8b8');
    for (const name of MODEL_NAMES) {
      for (const mesh of meshesOf(buildModel(name, materials, geometries))) {
        expect(mesh.material, `${name}/${mesh.name}`).not.toBe(fallback);
        const light = mesh.material instanceof THREE.MeshBasicMaterial;
        expect(mesh.name.startsWith('led') || mesh.name === 'screen', `${name}/${mesh.name}`).toBe(light);
        expect(mesh.castShadow, `${name}/${mesh.name}`).toBe(!light);
      }
    }
    const crown = buildModel('crown', materials, geometries);
    const gold = crown.getObjectByName('gold') as THREE.Mesh;
    expect((gold.material as THREE.MeshStandardMaterial).metalness).toBeGreaterThan(0.4);
    const ruby = crown.getObjectByName('ruby') as THREE.Mesh;
    expect((ruby.material as THREE.MeshStandardMaterial).emissiveIntensity).toBeGreaterThan(0);
  });

  it('shares one geometry per part between two of the same model, and takes a material in place of one', () => {
    const first = buildModel('goblet', materials, geometries);
    const own = new THREE.MeshBasicMaterial();
    const second = buildModel('goblet', materials, geometries, { wine: own });
    const geometryOf = (group: THREE.Group, name: string) => (group.getObjectByName(name) as THREE.Mesh).geometry;
    for (const name of modelMaterials('goblet')) expect(geometryOf(second, name)).toBe(geometryOf(first, name));
    expect(geometries.has(geometryOf(first, 'gold'))).toBe(true);
    expect((second.getObjectByName('wine') as THREE.Mesh).material).toBe(own);
    expect((first.getObjectByName('wine') as THREE.Mesh).material).not.toBe(own);
    own.dispose();
  });
});

describe("the admin's things in the room", () => {
  const screens: Screens = {
    code: new THREE.CanvasTexture(document.createElement('canvas')),
    idle: new THREE.MeshBasicMaterial(),
    off: new THREE.MeshStandardMaterial(),
    dispose() {},
  };

  function context(): ItemContext {
    return { palette: DAY, materials, geometries, screens, look: lookOf('someone'), seed: 7, own: material => materials.own(material) };
  }

  it('builds the name plate, the ban hammer and the goblet from their models', () => {
    for (const [id, model] of [['deco.nameplate', 'nameplate'], ['gadget.banhammer', 'banhammer'], ['drink.goblet', 'goblet']] as const) {
      const part = buildItem(id, context());
      expect(part, id).not.toBeNull();
      expect(meshesOf(part!.object).map(mesh => mesh.name).sort(), id).toEqual(modelMaterials(model).sort());
      // The goblet is no mug the figure picks up while around.
      expect(part!.mug, id).toBeUndefined();
    }
  });

  it("blinks the server rack's lights with its own materials, and leaves the steady ones lit", () => {
    const owned: THREE.Material[] = [];
    const part = buildRoomItem('fun.serverrack', {
      palette: DAY, materials, geometries, own: material => {
        owned.push(material);
        return materials.own(material);
      },
    });
    expect(part).not.toBeNull();
    const light = (name: string) => (part!.object.getObjectByName(name) as THREE.Mesh).material as THREE.MeshBasicMaterial;
    // Four groups blink; the steady green and the screen are the room's shared materials.
    expect(owned.length).toBe(4);
    for (const name of ['ledB', 'ledC', 'ledD', 'ledE']) expect(owned, name).toContain(light(name));
    expect(owned).not.toContain(light('ledA'));
    const seen = new Set<string>();
    for (let time = 0; time < 6; time += 0.05) {
      part!.update?.(time);
      seen.add(light('ledB').color.getHexString());
    }
    expect(seen.size).toBe(2);
    expect(light('ledA').color.getHexString()).toBe(new THREE.Color('#3ee07a').getHexString());
  });
});

describe('the crown and the cape', () => {
  it('are worn only by a look that says exactly so, and written out only while worn', () => {
    const plain = lookOf('boss');
    expect([plain.crown, plain.cape]).toEqual([false, false]);
    expect(choiceOf(plain)).not.toHaveProperty('crown');
    expect(choiceOf(plain)).not.toHaveProperty('cape');

    const royal = lookOf('boss', { crown: 'gold', cape: 'royal' });
    expect([royal.crown, royal.cape]).toEqual([true, true]);
    expect(choiceOf(royal)).toMatchObject({ [CROWN.key]: CROWN.value, [CAPE.key]: CAPE.value });
    expect(lookOf('boss', choiceOf(royal))).toEqual(royal);

    // A value this version does not know is no crown.
    const odd = lookOf('boss', { crown: 'silver', cape: 'on' });
    expect([odd.crown, odd.cape]).toEqual([false, false]);
    expect(lookOf('boss', { crown: 'gold' }).cape).toBe(false);
  });

  it('come through from the server as the rest of a look does, and change its key', () => {
    expect(readChoice({ crown: 'gold', cape: 'royal', hairStyle: 'bob', extra: 3 })).toEqual({ crown: 'gold', cape: 'royal', hairStyle: 'bob' });
    expect(lookKey({ hairStyle: 'bob', crown: 'gold' })).not.toBe(lookKey({ hairStyle: 'bob' }));
    expect(lookKey({ crown: 'gold', cape: 'royal' })).toBe(lookKey({ cape: 'royal', crown: 'gold' }));
  });

  function figure(choice: Record<string, string>) {
    const character = buildCharacter(lookOf('boss', choice), materials, geometries, 3);
    character.setState('idle');
    character.update(1, 10);
    character.root.updateMatrixWorld(true);
    return character;
  }

  it('sit on the figure: the crown on its head under its name, the cape on its shoulders', () => {
    const plain = figure({ hairStyle: 'short', headphones: 'off' });
    const crowned = figure({ hairStyle: 'short', headphones: 'off', crown: 'gold' });
    const top = (character: typeof plain) => new THREE.Box3().setFromObject(character.root, true).max.y;
    expect(top(crowned)).toBeGreaterThan(top(plain) + 0.03);
    // The name hangs higher over a crown, and clear of it.
    expect(crowned.labelAnchor.position.y).toBeGreaterThan(plain.labelAnchor.position.y);
    expect(crowned.labelAnchor.getWorldPosition(new THREE.Vector3()).y).toBeGreaterThan(top(crowned) - 0.02);
    expect(meshesOf(crowned.root).length).toBe(meshesOf(plain.root).length + modelMaterials('crown').length);

    const caped = figure({ hairStyle: 'short', headphones: 'off', cape: 'royal' });
    expect(meshesOf(caped.root).length).toBe(meshesOf(plain.root).length + modelMaterials('cape').length + modelMaterials('capeMantle').length);
    // The cloth hangs behind the figure, not in front of it.
    const velvet = meshesOf(caped.root).find(mesh => mesh.name === 'velvet')!;
    const cloth = new THREE.Box3().setFromObject(velvet, true);
    expect(cloth.max.z).toBeLessThan(0.1);
    expect(cloth.min.z).toBeLessThan(-0.15);
    for (const character of [plain, crowned, caped]) character.dispose();
  });

  it('wears the crown over every kind of hair, in every pose, and lets the cape hang longer while standing', () => {
    for (const hairStyle of HAIR_STYLES) {
      const character = buildCharacter(lookOf('boss', { hairStyle, headphones: 'on', crown: 'gold', cape: 'royal' }), materials, geometries, 3);
      for (const state of ['working', 'idle', 'offline'] as const) {
        character.setState(state);
        character.update(2, 10);
        character.root.updateMatrixWorld(true);
        const box = new THREE.Box3().setFromObject(character.root, true);
        const size = box.getSize(new THREE.Vector3());
        expect(Number.isFinite(size.x + size.y + size.z), `${hairStyle} ${state}`).toBe(true);
        // Asleep, the zs rise over the figure.
        expect(size.y, `${hairStyle} ${state}`).toBeLessThan(state === 'offline' ? 2.1 : 1.75);
        expect(size.x, `${hairStyle} ${state}`).toBeLessThan(1.2);
      }
      character.dispose();
    }

    const character = buildCharacter(lookOf('boss', { cape: 'royal' }), materials, geometries, 3);
    const hem = () => {
      character.update(1, 10);
      character.root.updateMatrixWorld(true);
      const velvet = meshesOf(character.root).find(mesh => mesh.name === 'velvet')!;
      const box = new THREE.Box3().setFromObject(velvet, true);
      return box.max.y - box.min.y;
    };
    const seated = hem();
    character.motion.stand = 1;
    expect(hem()).toBeGreaterThan(seated * 1.2);
    character.dispose();
  });
});

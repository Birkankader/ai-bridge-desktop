import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { buildCharacter, type Character } from '../room/character';
import { dressed, lookOf } from '../room/look';
import { Geometries, Materials } from '../room/materials';
import {
  dressTop,
  hairUnderHat,
  hatRoom,
  isDress,
  legwear,
  newYearWear,
  putOn,
  readWear,
  SANTA_HAT,
  SANTA_SUIT,
  WEAR_SLOTS,
  wearKey,
  wearSlot,
} from '../room/wear';
import { dressLegs } from '../room/trousers';
import { groupClothes, inCut, WEAR_GROUPS, wearGroup, type Cut } from '../wearGroups';
import catalogText from '../../../../../desktop/crates/ai-bridge-office-server/src/catalog.json?raw';

const catalog = JSON.parse(catalogText) as { items: { id: string; slot: string; area?: string; covers?: string[] }[] };
const clothes = catalog.items.filter(item => item.area === 'wear');

let materials: Materials;
let geometries: Geometries;

beforeEach(() => {
  // jsdom draws no canvas: a patterned top is then plain, as on a computer without one.
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
  materials = new Materials();
  geometries = new Geometries();
});

afterEach(() => {
  materials.dispose();
  geometries.dispose();
  vi.restoreAllMocks();
});

function labelHeight(character: Character): number {
  character.root.updateMatrixWorld(true);
  return character.labelAnchor.getWorldPosition(new THREE.Vector3()).y;
}

function meshCount(character: Character): number {
  let count = 0;
  character.root.traverse(object => {
    if ((object as THREE.Mesh).isMesh) count += 1;
  });
  return count;
}

describe('clothes', () => {
  it('knows the slot of every piece the shop sells and of the season’s own', () => {
    for (const item of clothes) expect(wearSlot(item.id), item.id).toBe(item.slot);
    expect(wearSlot(SANTA_HAT)).toBe('hat');
    expect(wearSlot(SANTA_SUIT)).toBe('top');
    expect(wearSlot('lamp.arm')).toBeUndefined();
    expect(wearSlot('top.unknown')).toBeUndefined();
  });

  it('reads only pieces it can draw, each in its own slot', () => {
    expect(readWear(null)).toBeUndefined();
    expect(readWear('top.hoodie')).toBeUndefined();
    expect(readWear({})).toBeUndefined();
    expect(readWear({ top: 'top.hoodie', hat: 'scarf.wool', scarf: 7, lamp: 'lamp.arm', shoes: 'top.suit' }))
      .toEqual({ top: 'top.hoodie' });
    expect(readWear({ top: 'top.fenerbahce', scarf: 'scarf.galatasaray', hat: 'hat.fedora' }))
      .toEqual({ top: 'top.fenerbahce', scarf: 'scarf.galatasaray', hat: 'hat.fedora' });
  });

  it('keys the same clothes alike, whatever their order', () => {
    expect(wearKey(undefined)).toBe(wearKey({}));
    expect(wearKey({ top: 'top.suit', hat: 'hat.tophat' })).toBe(wearKey({ hat: 'hat.tophat', top: 'top.suit' }));
    expect(wearKey({ top: 'top.suit' })).not.toBe(wearKey({ top: 'top.tuxedo' }));
  });

  it('keeps hair that would poke through a hat under it, and makes room for a hat over the name', () => {
    expect(hairUnderHat('beanie')).toBe('short');
    expect(hairUnderHat('spiky')).toBe('short');
    expect(hairUnderHat('long')).toBe('long');
    expect(hatRoom(undefined)).toBe(0);
    expect(hatRoom('hat.tophat')).toBeGreaterThan(hatRoom('hat.cap'));
  });

  it('puts the Santa hat over what is worn at New Year, but not over a hat made for it', () => {
    expect(newYearWear(undefined)).toEqual({ hat: SANTA_HAT });
    expect(newYearWear({ top: 'top.suit', hat: 'hat.cap' })).toEqual({ top: 'top.suit', hat: SANTA_HAT });
    for (const hat of ['hat.elf', 'hat.antlers']) expect(newYearWear({ hat })).toEqual({ hat });
  });

  it('dresses a top on the body and both arms', () => {
    expect(dressTop(undefined, materials, '#c98')).toBeNull();
    expect(dressTop('hat.cap', materials, '#c98')).toBeNull();
    for (const id of [...clothes.filter(item => item.slot === 'top').map(item => item.id), SANTA_SUIT]) {
      const top = dressTop(id, materials, '#c98');
      expect(top, id).not.toBeNull();
      expect(top!.body, id).toBeInstanceOf(THREE.Material);
      for (const side of [1, -1] as const) {
        // A dress may leave the whole arm bare.
        const sleeve = top!.sleeve(side);
        expect(sleeve instanceof THREE.Material || (sleeve === null && isDress(id)), id).toBe(true);
        // A short sleeve leaves the forearm bare.
        const cuff = top!.cuff(side);
        expect(cuff === null || cuff instanceof THREE.Material, id).toBe(true);
      }
    }
  });

  it('builds a figure in every piece, sitting and standing, with something more to see', () => {
    const bare = buildCharacter(lookOf('ada'), materials, geometries, 3);
    const plain = meshCount(bare);
    const plainLabel = labelHeight(bare);
    for (const item of clothes) {
      const character = buildCharacter(dressed(lookOf('ada'), { [item.slot]: item.id }), materials, geometries, 3);
      character.setState('working');
      character.update(1, 10);
      character.motion.stand = 1;
      character.update(2, 10);
      if (!['top', 'trousers'].includes(item.slot) || isDress(item.id)) expect(meshCount(character), item.id).toBeGreaterThan(plain);
      character.motion.stand = 0;
      character.update(3, 10);
      if (item.slot === 'hat') expect(labelHeight(character), item.id).toBeGreaterThan(plainLabel);
      else expect(labelHeight(character), item.id).toBeCloseTo(plainLabel, 5);
      character.dispose();
    }
    bare.dispose();
  });

  it('wears a dress in place of a top and a skirt, as the office server does', () => {
    for (const item of clothes) expect(item.covers ?? [], item.id).toEqual(isDress(item.id) ? ['trousers', 'skirt'] : item.slot === 'trousers' ? ['skirt'] : []);
    expect(putOn({ top: 'top.hoodie', hat: 'hat.cap' }, 'skirt', 'skirt.denim')).toEqual({ top: 'top.hoodie', hat: 'hat.cap', skirt: 'skirt.denim' });
    expect(putOn({ top: 'top.hoodie', skirt: 'skirt.denim' }, 'top', 'top.gown')).toEqual({ top: 'top.gown' });
    expect(putOn({ top: 'top.gown', hat: 'hat.cap' }, 'skirt', 'skirt.denim')).toEqual({ hat: 'hat.cap', skirt: 'skirt.denim' });
    expect(putOn({ skirt: 'skirt.denim', hat: 'hat.cap' }, 'trousers', 'trousers.jeans')).toEqual({ hat: 'hat.cap', trousers: 'trousers.jeans' });
    expect(putOn({ trousers: 'trousers.jeans' }, 'skirt', 'skirt.denim')).toEqual({ skirt: 'skirt.denim' });
    expect(putOn({ top: 'top.gown' }, 'trousers', 'trousers.jeans')).toEqual({ trousers: 'trousers.jeans' });
    expect(putOn({ top: 'top.suit', trousers: 'trousers.suit' }, 'top', 'top.gown')).toEqual({ top: 'top.gown' });
    expect(putOn({ top: 'top.suit', trousers: 'trousers.suit' }, 'top', 'top.polo')).toEqual({ top: 'top.polo', trousers: 'trousers.suit' });
    expect(legwear({ top: 'top.hoodie' })).toBeNull();
    expect(legwear({ skirt: 'skirt.plaid' })?.tights).toEqual(expect.any(String));
  });

  it('puts trousers on both legs, and shorts only down to the knee', () => {
    for (const { id } of clothes.filter(item => item.slot === 'trousers')) {
      const legs = dressLegs(id, materials, '#c98');
      expect(legs, id).not.toBeNull();
      expect(legs!.shin === legs!.thigh, id).toBe(id !== 'trousers.shorts');
    }
    expect(dressLegs('skirt.denim', materials, '#c98')).toBeNull();
    expect(dressLegs(undefined, materials, '#c98')).toBeNull();
  });

  it('hangs every piece the shop sells in a group of its own kind, on the side it is cut for', () => {
    for (const { id } of clothes) expect(wearGroup(id), id).not.toBeNull();
    const grouped = groupClothes(clothes);
    expect(grouped.flatMap(entry => entry.items)).toHaveLength(clothes.length);
    expect(grouped.map(entry => entry.group)).toEqual([...WEAR_GROUPS]);
    expect(wearGroup('scarf.besiktas')).toBe('fan');
    expect(wearGroup('scarf.wool')).toBe('scarves');
    const side = (cut: Cut) => clothes.filter(item => inCut(item.id, cut)).map(item => item.id);
    expect(side('all')).toHaveLength(clothes.length);
    expect(side('men')).toEqual(expect.arrayContaining(['top.suit', 'top.hoodie', 'trousers.jeans', 'hat.flatcap']));
    expect(side('men').some(id => wearGroup(id) === 'dresses' || wearGroup(id) === 'skirts')).toBe(false);
    expect(side('women')).toEqual(expect.arrayContaining(['top.gown', 'skirt.plaid', 'top.hoodie', 'trousers.jeans']));
    expect(side('women')).not.toContain('top.suit');
  });

  it('lays a skirt over the legs in every pose: sitting, standing, striding and on a low seat', () => {
    for (const item of clothes.filter(piece => piece.slot === 'skirt' || isDress(piece.id))) {
      const character = buildCharacter(dressed(lookOf('ada'), { [item.slot]: item.id }), materials, geometries, 3);
      const skirts: THREE.Mesh[] = [];
      character.root.traverse(object => {
        if ((object as THREE.Mesh).isMesh && (object as THREE.Mesh).morphTargetInfluences) skirts.push(object as THREE.Mesh);
      });
      expect(skirts, item.id).toHaveLength(1);
      /** The hem's middle, by the poses the skirt is in. */
      const hem = () => {
        const { geometry, morphTargetInfluences: poses } = skirts[0];
        const at = geometry.getAttribute('position').count - 1;
        const base = geometry.getAttribute('position');
        const rest = 1 - poses!.reduce((sum, share) => sum + share, 0);
        const point = (i: number) => (geometry.morphAttributes.position ?? []).reduce(
          (sum, pose, p) => sum.add(new THREE.Vector3().fromBufferAttribute(pose as THREE.BufferAttribute, i).multiplyScalar(poses![p])),
          new THREE.Vector3().fromBufferAttribute(base as THREE.BufferAttribute, i).multiplyScalar(rest),
        );
        return point(at).add(point(at - Math.round((geometry.getAttribute('uv').count / 19 - 1) / 2))).multiplyScalar(0.5);
      };
      character.setState('working');
      character.update(1, 10);
      const sitting = hem();
      expect(sitting.z, item.id).toBeGreaterThan(0.2);
      character.motion.lift = -0.2;
      character.update(2, 10);
      expect(hem().z, item.id).toBeGreaterThan(sitting.z - 1e-6);
      character.motion.lift = 0;
      character.motion.stand = 1;
      character.update(3, 10);
      expect(Math.abs(hem().z), item.id).toBeLessThan(0.02);
      expect(hem().y, item.id).toBeLessThan(sitting.y);
      const box = () => skirts[0].morphTargetInfluences![0];
      expect(box()).toBe(0);
      character.motion.walk = 1;
      character.motion.step = Math.PI / 2;
      character.update(4, 10);
      expect(box(), item.id).toBeCloseTo(1, 5);
      character.dispose();
    }
  });

  it('keeps a crown over any hat', () => {
    const crowned = { ...dressed(lookOf('ada', { crown: 'gold' }), { hat: 'hat.tophat' }) };
    expect(crowned.crown).toBe(true);
    const character = buildCharacter(crowned, materials, geometries, 3);
    const alone = buildCharacter(lookOf('ada', { crown: 'gold' }), materials, geometries, 3);
    expect(meshCount(character)).toBe(meshCount(alone));
    character.dispose();
    alone.dispose();
  });

  it('wears what a look was given over what it had', () => {
    const look = dressed(lookOf('ada'), { top: 'top.suit' });
    expect(look.wear).toEqual({ top: 'top.suit' });
    expect(dressed(look, { hat: SANTA_HAT }).wear).toEqual({ top: 'top.suit', hat: SANTA_HAT });
    expect(dressed(look, undefined)).toBe(look);
    expect(WEAR_SLOTS).toEqual(['top', 'trousers', 'skirt', 'scarf', 'hat']);
  });
});

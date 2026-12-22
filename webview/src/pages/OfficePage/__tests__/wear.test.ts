import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { buildCharacter, type Character } from '../room/character';
import { dressed, lookOf } from '../room/look';
import { Geometries, Materials } from '../room/materials';
import {
  dressTop,
  hairUnderHat,
  hatRoom,
  newYearWear,
  readWear,
  SANTA_HAT,
  SANTA_SUIT,
  WEAR_SLOTS,
  wearKey,
  wearSlot,
} from '../room/wear';
import catalogText from '../../../../../desktop/crates/ai-bridge-office-server/src/catalog.json?raw';

const catalog = JSON.parse(catalogText) as { items: { id: string; slot: string; area?: string }[] };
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
    expect(dressTop(undefined, materials)).toBeNull();
    expect(dressTop('hat.cap', materials)).toBeNull();
    for (const id of [...clothes.filter(item => item.slot === 'top').map(item => item.id), SANTA_SUIT]) {
      const top = dressTop(id, materials);
      expect(top, id).not.toBeNull();
      expect(top!.body, id).toBeInstanceOf(THREE.Material);
      for (const side of [1, -1] as const) {
        expect(top!.sleeve(side), id).toBeInstanceOf(THREE.Material);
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
      if (item.slot !== 'top') expect(meshCount(character), item.id).toBeGreaterThan(plain);
      character.motion.stand = 0;
      character.update(3, 10);
      if (item.slot === 'hat') expect(labelHeight(character), item.id).toBeGreaterThan(plainLabel);
      else expect(labelHeight(character), item.id).toBeCloseTo(plainLabel, 5);
      character.dispose();
    }
    bare.dispose();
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
    expect(WEAR_SLOTS).toEqual(['top', 'scarf', 'hat']);
  });
});

import * as THREE from 'three';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { buildCharacter } from '../room/character';
import {
  BEARDS,
  BODIES,
  choiceOf,
  GLASSES,
  HAIR_STYLES,
  lookKey,
  lookOf,
  randomChoice,
  readChoice,
  type Look,
} from '../room/look';
import { Geometries, Materials } from '../room/materials';

describe('a chosen look', () => {
  it('is the automatic look with the choices laid over it', () => {
    const auto = lookOf('ayse');
    const look = lookOf('ayse', { body: 'woman', hairStyle: 'ponytail', hairColor: '#A8452F', glasses: 'square', headphones: 'on' });
    expect(look.body).toBe('woman');
    expect(look.hairStyle).toBe('ponytail');
    expect(look.hair).toBe('#a8452f');
    expect(look.glasses).toBe('square');
    expect(look.headphones).toBe(true);
    // What was not chosen, and the desk, chair and mug, stay those of the id.
    expect(look.skin).toBe(auto.skin);
    expect(look.shirt).toBe(auto.shirt);
    expect([look.desk, look.chair, look.mug]).toEqual([auto.desk, auto.chair, auto.mug]);
  });

  it('leaves out what it does not know, and keeps the automatic choice instead', () => {
    const auto = lookOf('mehmet');
    const look = lookOf('mehmet', {
      body: 'giant',
      skin: 'red',
      hairColor: '#12345',
      hairStyle: 'mohawk',
      glasses: 'monocle',
      headphones: 'maybe',
    });
    expect(look).toEqual(auto);
  });

  it('has a beard only on a man', () => {
    expect(lookOf('can', { body: 'man', beard: 'full' }).beard).toBe('full');
    expect(lookOf('can', { body: 'woman', beard: 'full' }).beard).toBe('none');
    expect(lookOf('can', { body: 'neutral', beard: 'stubble' }).beard).toBe('none');
    expect(lookOf('can', { beard: 'mustache' }).beard).toBe('none');
    expect(lookOf('can', { body: 'man', beard: 'goatee' }).beard).toBe('none');
  });

  it('writes every choice out and reads back the same look', () => {
    for (const id of ['a', 'b', 'c', 'd', 'e']) {
      const look = lookOf(id, { body: 'man', beard: 'stubble' });
      expect(lookOf(id, choiceOf(look))).toEqual(look);
      expect(lookOf(`other-${id}`, choiceOf(look)).hairStyle).toBe(look.hairStyle);
    }
  });

  it('is read from the server only as an object of text', () => {
    expect(readChoice(null)).toBeNull();
    expect(readChoice('woman')).toBeNull();
    expect(readChoice(['woman'])).toBeNull();
    expect(readChoice({})).toBeNull();
    expect(readChoice({ body: 'woman', glasses: 3, beard: '' })).toEqual({ body: 'woman' });
  });

  it('has a key that does not depend on the order of the choices', () => {
    expect(lookKey({ body: 'man', beard: 'full' })).toBe(lookKey({ beard: 'full', body: 'man' }));
    expect(lookKey({ body: 'man' })).not.toBe(lookKey({ body: 'woman' }));
    expect(lookKey(null)).toBe('');
    expect(lookKey(undefined)).toBe('');
  });

  it('picks something random that every figure can wear, and keeps the build', () => {
    let seed = 1;
    const random = () => {
      seed = (seed * 16807) % 2147483647;
      return (seed - 1) / 2147483646;
    };
    for (let i = 0; i < 200; i += 1) {
      const body = BODIES[i % BODIES.length];
      const choice = randomChoice(body, random);
      expect(choice.body).toBe(body);
      const look = lookOf('x', choice);
      expect(choiceOf(look)).toEqual(choice);
      if (body !== 'man') expect(choice.beard).toBe('none');
    }
  });
});

describe('buildCharacter', () => {
  beforeAll(() => {
    // jsdom draws no 2D canvas: the sleeping "z" is then a blank picture, as on such a computer.
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
  });

  function build(look: Look) {
    const materials = new Materials();
    const geometries = new Geometries();
    const character = buildCharacter(look, materials, geometries, 3);
    character.setState('working');
    character.update(1, 10);
    character.root.updateMatrixWorld(true);
    let meshes = 0;
    character.root.traverse(object => {
      if ((object as THREE.Mesh).isMesh) meshes += 1;
    });
    const box = new THREE.Box3().setFromObject(character.root);
    return { character, meshes, box, materials, geometries };
  }

  it('draws every build, hair, beard and pair of glasses at the size of a seated person', () => {
    for (const body of BODIES) {
      for (const hairStyle of HAIR_STYLES) {
        for (const beard of BEARDS) {
          for (const glasses of GLASSES) {
            const { character, box, materials, geometries } = build(lookOf('p', { body, hairStyle, beard, glasses, headphones: 'on' }));
            const size = box.getSize(new THREE.Vector3());
            expect(size.y).toBeGreaterThan(0.9);
            expect(size.y).toBeLessThan(1.6);
            expect(size.x).toBeLessThan(1.2);
            character.dispose();
            materials.dispose();
            geometries.dispose();
          }
        }
      }
    }
  });

  it('gives a man a broader figure than a woman, and adds what was chosen to the face', () => {
    const woman = build(lookOf('p', { body: 'woman', glasses: 'none', beard: 'none', headphones: 'off' }));
    const man = build(lookOf('p', { body: 'man', glasses: 'none', beard: 'none', headphones: 'off' }));
    const bearded = build(lookOf('p', { body: 'man', glasses: 'none', beard: 'full', headphones: 'off' }));
    const glasses = build(lookOf('p', { body: 'man', glasses: 'square', beard: 'none', headphones: 'off' }));
    const width = (box: THREE.Box3) => box.getSize(new THREE.Vector3()).x;
    expect(width(man.box)).toBeGreaterThan(width(woman.box));
    expect(bearded.meshes).toBeGreaterThan(man.meshes);
    expect(glasses.meshes).toBeGreaterThan(man.meshes);
  });
});

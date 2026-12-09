/**
 * How a person looks in the room, decided by their id alone, so everyone keeps the same face, hair,
 * shirt and desk on every computer. Original low-poly characters: a few soft shapes and colours.
 */

export type HairStyle = 'short' | 'bob' | 'bun' | 'curly' | 'long' | 'beanie' | 'spiky' | 'none';

export interface Look {
  skin: string;
  hair: string;
  hairStyle: HairStyle;
  shirt: string;
  pants: string;
  desk: string;
  chair: string;
  mug: string;
  glasses: boolean;
  headphones: boolean;
  /** A small plant on the desk. */
  plant: boolean;
  /** A second, smaller thing on the desk: a lamp, a stack of books, or nothing. */
  deskThing: 'lamp' | 'books' | 'none';
}

const SKIN = ['#f6d9c4', '#eec4a2', '#dca57f', '#c18a63', '#9a6446', '#f3cfb4', '#e2b08c'] as const;
const HAIR = ['#2b2220', '#4a3020', '#6e4228', '#b07a44', '#e0bd78', '#8b8b8b', '#a8452f', '#1f2a44', '#3a2a40'] as const;
const STYLES: readonly HairStyle[] = ['short', 'bob', 'bun', 'curly', 'long', 'beanie', 'spiky', 'short', 'bob', 'curly', 'none'];
const SHIRT = ['#e8604c', '#4c7be8', '#43a37a', '#f2a33a', '#9b6be0', '#e86ca8', '#3bb3c4', '#f0d04a', '#5a6270', '#f4f1ea', '#2f9e8f', '#d94f6e'] as const;
const PANTS = ['#3b4252', '#2f3a56', '#5b4a3a', '#4a4f57', '#6b6f78', '#2b2f36'] as const;
/** Desk tops, as in an office where everyone brought their own mat. */
const DESK = ['#f1efe9', '#9ea7b2', '#86b8e8', '#e0625c', '#f0a660', '#424a57', '#93d3b4', '#c6aaf0', '#f4d36e', '#f29bb5'] as const;
const CHAIR = ['#7fa8e8', '#b9a3e8', '#ebe5da', '#f2b8c6', '#8fd1c0', '#36425c', '#f2c27a'] as const;
const MUG = ['#ffffff', '#e8604c', '#4c7be8', '#f0d04a', '#43a37a', '#2b2f36'] as const;

/** FNV-1a, 32 bits: small, stable and the same in every browser. */
export function hashId(id: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < id.length; i += 1) {
    hash ^= id.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash >>> 0;
}

/** A small generator seeded by the id, so each choice is independent of the others. */
function picker(id: string) {
  let state = hashId(id) || 1;
  const next = () => {
    // xorshift32
    state ^= state << 13; state >>>= 0;
    state ^= state >>> 17;
    state ^= state << 5; state >>>= 0;
    return state / 0x1_0000_0000;
  };
  return {
    one<T>(items: readonly T[]): T { return items[Math.floor(next() * items.length) % items.length]; },
    chance(p: number) { return next() < p; },
  };
}

export function lookOf(id: string): Look {
  const pick = picker(id);
  const skin = pick.one(SKIN);
  const hair = pick.one(HAIR);
  const hairStyle = pick.one(STYLES);
  const shirt = pick.one(SHIRT);
  const pants = pick.one(PANTS);
  const desk = pick.one(DESK);
  const chair = pick.one(CHAIR);
  const mug = pick.one(MUG);
  const glasses = pick.chance(0.3);
  const headphones = hairStyle !== 'beanie' && pick.chance(0.22);
  const plant = pick.chance(0.35);
  const deskThing = pick.one(['lamp', 'books', 'none', 'none'] as const);
  return { skin, hair, hairStyle, shirt, pants, desk, chair, mug, glasses, headphones, plant, deskThing };
}

/**
 * How a person looks in the room. With no choice of their own it is decided by their id alone, so
 * everyone keeps the same face, hair, shirt and desk on every computer; what a person chose for their
 * figure (the office server keeps it, see `LookChoice`) is laid over that. Original low-poly
 * characters: a few soft shapes and colours.
 */

import type { Wear } from './wear';

export type Body = 'neutral' | 'woman' | 'man';
export type HairStyle = 'short' | 'bob' | 'bun' | 'ponytail' | 'curly' | 'long' | 'beanie' | 'spiky' | 'none';
export type Glasses = 'none' | 'round' | 'square';
export type Beard = 'none' | 'stubble' | 'full' | 'mustache';

export interface Look {
  /** The figure's build: neutral is the one everybody has until they choose. */
  body: Body;
  skin: string;
  hair: string;
  hairStyle: HairStyle;
  shirt: string;
  pants: string;
  desk: string;
  chair: string;
  mug: string;
  glasses: Glasses;
  /** Only on a man's figure. */
  beard: Beard;
  headphones: boolean;
  /** A small plant on the desk. */
  plant: boolean;
  /** A second, smaller thing on the desk: a lamp, a stack of books, or nothing. */
  deskThing: 'lamp' | 'books' | 'none';
  /** The golden crown, which the office server lets only an office admin wear. */
  crown: boolean;
  /** The royal cape with its ermine collar, an office admin's too. */
  cape: boolean;
  /** Whether the season's hat goes on: at New Year everyone wears a Santa hat unless they took it off. */
  seasonHat: boolean;
  /** What the figure wears from the shop, and the season's hat or suit: nothing until it is dressed ({@link dressed}). */
  wear: Wear;
}

/**
 * What a person chose for their figure, as the office server keeps it and shows everyone: choice
 * names and values, every value a string. A name or value this version does not know is left out,
 * so an older app draws a newer one's choice its own way.
 */
export type LookChoice = Record<string, string>;

/** The choice and value of the crown and of the cape: worn while a look has exactly these. */
export const CROWN = { key: 'crown', value: 'gold' } as const;
export const CAPE = { key: 'cape', value: 'royal' } as const;
/**
 * The choice and value of a figure that took the season's hat off: everyone else wears it while the room
 * is dressed for a season. Only a choice, so the office server keeps it without knowing what it means.
 */
export const NO_SEASON_HAT = { key: 'seasonHat', value: 'off' } as const;

export const BODIES: readonly Body[] = ['woman', 'man', 'neutral'];
export const HAIR_STYLES: readonly HairStyle[] = ['short', 'bob', 'bun', 'ponytail', 'curly', 'long', 'spiky', 'beanie', 'none'];
export const GLASSES: readonly Glasses[] = ['none', 'round', 'square'];
export const BEARDS: readonly Beard[] = ['none', 'stubble', 'full', 'mustache'];

export const SKIN_TONES = ['#f6d9c4', '#f3cfb4', '#eec4a2', '#e2b08c', '#dca57f', '#c18a63', '#9a6446', '#6e4630'] as const;
export const HAIR_COLORS = ['#2b2220', '#4a3020', '#6e4228', '#b07a44', '#e0bd78', '#a8452f', '#8b8b8b', '#e9e4da', '#1f2a44', '#3a2a40', '#d16fa0'] as const;
export const SHIRT_COLORS = ['#e8604c', '#d94f6e', '#e86ca8', '#9b6be0', '#4c7be8', '#3bb3c4', '#2f9e8f', '#43a37a', '#f0d04a', '#f2a33a', '#5a6270', '#f4f1ea', '#2b2f36'] as const;
export const PANTS_COLORS = ['#3b4252', '#2f3a56', '#24467a', '#5b4a3a', '#8a6a46', '#4a4f57', '#6b6f78', '#2b2f36', '#7a2f3a', '#3f5a3a'] as const;

/** The automatic look draws from these; a few appear twice so they come up more often. */
const AUTO_SKIN = ['#f6d9c4', '#eec4a2', '#dca57f', '#c18a63', '#9a6446', '#f3cfb4', '#e2b08c'] as const;
const AUTO_HAIR = ['#2b2220', '#4a3020', '#6e4228', '#b07a44', '#e0bd78', '#8b8b8b', '#a8452f', '#1f2a44', '#3a2a40'] as const;
const AUTO_STYLES: readonly HairStyle[] = ['short', 'bob', 'bun', 'curly', 'long', 'beanie', 'spiky', 'short', 'bob', 'curly', 'none'];
const AUTO_SHIRT = ['#e8604c', '#4c7be8', '#43a37a', '#f2a33a', '#9b6be0', '#e86ca8', '#3bb3c4', '#f0d04a', '#5a6270', '#f4f1ea', '#2f9e8f', '#d94f6e'] as const;
const AUTO_PANTS = ['#3b4252', '#2f3a56', '#5b4a3a', '#4a4f57', '#6b6f78', '#2b2f36'] as const;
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

const COLOR = /^#[0-9a-f]{6}$/;

function color(value: string | undefined): string | undefined {
  const lower = value?.toLowerCase();
  return lower && COLOR.test(lower) ? lower : undefined;
}

function oneOf<T extends string>(value: string | undefined, allowed: readonly T[]): T | undefined {
  return allowed.find(item => item === value);
}

/** The look of `id`, with what they chose laid over it. A value this version cannot draw is ignored. */
export function lookOf(id: string, choice?: LookChoice | null): Look {
  const pick = picker(id);
  const skin = pick.one(AUTO_SKIN);
  const hair = pick.one(AUTO_HAIR);
  const hairStyle = pick.one(AUTO_STYLES);
  const shirt = pick.one(AUTO_SHIRT);
  const pants = pick.one(AUTO_PANTS);
  const desk = pick.one(DESK);
  const chair = pick.one(CHAIR);
  const mug = pick.one(MUG);
  const glasses: Glasses = pick.chance(0.3) ? 'round' : 'none';
  const headphones = hairStyle !== 'beanie' && pick.chance(0.22);
  const plant = pick.chance(0.35);
  const deskThing = pick.one(['lamp', 'books', 'none', 'none'] as const);
  const look: Look = {
    body: 'neutral', skin, hair, hairStyle, shirt, pants, desk, chair, mug, glasses, beard: 'none', headphones, plant, deskThing,
    crown: false, cape: false, seasonHat: true, wear: {},
  };
  if (!choice) return look;
  const body = oneOf(choice.body, BODIES) ?? look.body;
  const beard = body === 'man' ? oneOf(choice.beard, BEARDS) ?? 'none' : 'none';
  const headphones2 = choice.headphones === 'on' ? true : choice.headphones === 'off' ? false : look.headphones;
  return {
    ...look,
    body,
    skin: color(choice.skin) ?? look.skin,
    hair: color(choice.hairColor) ?? look.hair,
    hairStyle: oneOf(choice.hairStyle, HAIR_STYLES) ?? look.hairStyle,
    shirt: color(choice.shirt) ?? look.shirt,
    pants: color(choice.pants) ?? look.pants,
    glasses: oneOf(choice.glasses, GLASSES) ?? look.glasses,
    beard,
    headphones: headphones2,
    crown: choice[CROWN.key] === CROWN.value,
    cape: choice[CAPE.key] === CAPE.value,
    seasonHat: choice[NO_SEASON_HAT.key] !== NO_SEASON_HAT.value,
  };
}

/**
 * Every choice of a look, written out: where the figure editor starts from. The crown and the cape
 * are written only while worn, and the season's hat only while taken off, so a look without them says
 * nothing of them.
 */
export function choiceOf(look: Look): LookChoice {
  return {
    body: look.body,
    skin: look.skin,
    hairStyle: look.hairStyle,
    hairColor: look.hair,
    shirt: look.shirt,
    pants: look.pants,
    glasses: look.glasses,
    beard: look.beard,
    headphones: look.headphones ? 'on' : 'off',
    ...(look.crown ? { [CROWN.key]: CROWN.value } : {}),
    ...(look.cape ? { [CAPE.key]: CAPE.value } : {}),
    ...(look.seasonHat ? {} : { [NO_SEASON_HAT.key]: NO_SEASON_HAT.value }),
  };
}

/** A choice from a value as it came: only its string entries; null when it holds none. */
export function readChoice(value: unknown): LookChoice | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const entries = Object.entries(value).filter((entry): entry is [string, string] => typeof entry[1] === 'string' && entry[1] !== '');
  return entries.length > 0 ? Object.fromEntries(entries) : null;
}

/** The same string for the same choice, whatever the order of its entries; '' for none. */
export function lookKey(choice: LookChoice | null | undefined): string {
  if (!choice) return '';
  return Object.keys(choice).sort().map(key => `${key}=${choice[key]}`).join(';');
}

/** `look` wearing `wear` over what it wore (what the person bought, or the season's), the rest as it was. */
export function dressed(look: Look, wear: Wear | undefined): Look {
  return wear && Object.keys(wear).length > 0 ? { ...look, wear: { ...look.wear, ...wear } } : look;
}

/** A look picked at random from everything the editor offers, keeping the build. */
export function randomChoice(body: Body, random: () => number = Math.random): LookChoice {
  const one = <T>(items: readonly T[]): T => items[Math.floor(random() * items.length) % items.length];
  const woman = body === 'woman';
  const styles = woman
    ? (['bob', 'bun', 'ponytail', 'curly', 'long', 'short'] as const)
    : body === 'man' ? (['short', 'curly', 'spiky', 'beanie', 'none', 'short'] as const) : HAIR_STYLES;
  return {
    body,
    skin: one(SKIN_TONES),
    hairStyle: one(styles),
    hairColor: one(HAIR_COLORS),
    shirt: one(SHIRT_COLORS),
    pants: one(PANTS_COLORS),
    glasses: random() < 0.3 ? one(['round', 'square'] as const) : 'none',
    beard: body === 'man' && random() < 0.45 ? one(['stubble', 'full', 'mustache'] as const) : 'none',
    headphones: random() < 0.2 ? 'on' : 'off',
  };
}

import { boxDistance, fromBox, isFree, ROAM_RADIUS, toBox, type Box, type RoamFloor } from './roam';
import type { Footprint } from './places';
import { CAFE } from './goods/lounge';
import { roomItemSlot } from './roomItems';
import type { Point } from './wander';
import type { BoardSide } from './whiteboard';

/**
 * What a figure that walks freely does with everything in the office: sit in the armchairs, play the
 * piano, feed the fish, turn a lamp off, read at the shelf. Each kind of thing has one use, with where
 * to stand (or sit) for it. A use is sent by its kind and target and nothing more, so every computer
 * works out the same seat from its own room. Pure numbers but for the catalog's names.
 */

export const USE_KINDS = [
  'sit', 'rock', 'piano', 'stretch', 'coffee', 'write', 'read', 'warm', 'switch', 'feed', 'dance', 'arcade', 'check',
  'water', 'fill', 'watch', 'drink', 'look', 'pat', 'wave', 'clap', 'cheer',
] as const;
export type UseKind = typeof USE_KINDS[number];

/** What a figure does with no thing at all, where it stands. */
export const EMOTES = ['wave', 'dance', 'clap', 'cheer'] as const satisfies readonly UseKind[];
export type Emote = typeof EMOTES[number];
/** The target of an emote. */
export const SELF = 'self';

/**
 * Something of the page's own that opens there instead: the music box's songs, a match, the gifts for a person, what is written on a whiteboard; at the user's own chair their figure
 * sits down again.
 */
export type UseMenu = 'jukebox' | 'foosball' | 'person' | 'board' | 'home';

/** Where one sits on a thing, in its own space: `y` is the height of the seat. */
export interface SeatSpot extends Point {
  y: number;
  /** Which way one faces there, in the thing's own space. */
  face: number;
}

export interface UseRule {
  /** Null for a thing that only opens something of the page's own ({@link UseRule.menu}). */
  kind: UseKind | null;
  menu?: UseMenu;
  /** Seconds it takes; absent for as long as one stays. */
  seconds?: number;
  /** Where one stands: before the thing's front, before its front or its back, anywhere around it, or on it. */
  from: 'front' | 'sides' | 'around' | 'on';
  /** How far from the thing one stands, past the figure's own radius. */
  off?: number;
  seats?: readonly SeatSpot[];
}

const FRONT = 0;
const BACK = Math.PI;
const SOFA_SEAT = 0.527;

const PLANT: UseRule = { kind: 'water', seconds: 5, from: 'around', off: 0.16 };
const LAMP: UseRule = { kind: 'switch', seconds: 0.9, from: 'around', off: 0.08 };

/** A fire that is out is lit first; then one warms up at it. */
export const LIGHT_IT: UseRule = { kind: 'switch', seconds: 0.9, from: 'front', off: 0.2 };

/** A whiteboard people can write on: the page opens it, and the figure writes at it meanwhile. */
export const WRITE_ON: UseRule = { kind: 'write', menu: 'board', from: 'front', off: 0.02 };
/** One both faces of which are written on. */
export const WRITE_SIDES: UseRule = { ...WRITE_ON, from: 'sides' };

/** What of a thing stands on the floor, when that is less than its outline: one walks under an arc lamp. */
export const ITEM_BASES: Readonly<Record<string, Footprint>> = {
  'lighting.arclamp': { minX: -0.18, maxX: 0.18, minZ: -0.18, maxZ: 0.18 },
};

/** By the catalog's id: what one does with each thing bought for the office. */
export const ITEM_USES: Readonly<Record<string, UseRule>> = {
  'seating.beanbag': { kind: 'sit', from: 'front', seats: [{ x: 0, z: 0.02, y: 0.42, face: FRONT }] },
  'seating.armchair': { kind: 'sit', from: 'front', seats: [{ x: 0, z: 0.05, y: 0.43, face: FRONT }] },
  'seating.rocking': { kind: 'rock', from: 'front', seats: [{ x: 0, z: 0.03, y: 0.515, face: FRONT }] },
  'seating.sofa': { kind: 'sit', from: 'front', seats: [0, -SOFA_SEAT, SOFA_SEAT].map(x => ({ x, z: 0.05, y: 0.43, face: FRONT })) },
  'seating.eggchair': { kind: 'sit', from: 'front', seats: [{ x: 0, z: 0.1, y: 0.56, face: FRONT }] },
  'seating.teddy': { kind: 'pat', seconds: 3, from: 'front', off: 0 },
  'greenery.monstera': PLANT,
  'greenery.ficus': PLANT,
  'greenery.palm': PLANT,
  'furniture.rug': { kind: 'stretch', from: 'on' },
  'furniture.roundrug': { kind: 'stretch', from: 'on' },
  'furniture.stripedrug': { kind: 'stretch', from: 'on' },
  'furniture.cafetable': {
    kind: 'sit', from: 'around',
    seats: [0, 1, 2, 3].map(i => i * (Math.PI / 2)).map(angle => ({
      x: Math.sin(angle) * CAFE.reach, z: Math.cos(angle) * CAFE.reach, y: CAFE.seat, face: angle + Math.PI,
    })),
  },
  'furniture.floormirror': { kind: 'look', from: 'front', off: 0.35 },
  'furniture.vanity': { kind: 'sit', from: 'front', seats: [{ x: 0, z: 0.24, y: 0.5, face: BACK }] },
  'furniture.clothesrail': { kind: 'look', from: 'front', off: 0.12 },
  'furniture.coffeecart': { kind: 'coffee', seconds: 8, from: 'front', off: 0.06 },
  'furniture.coffeetable': { kind: 'coffee', seconds: 8, from: 'around', off: 0.06 },
  'furniture.whiteboard': { kind: 'write', from: 'front', off: 0.02 },
  'furniture.bookcase': { kind: 'read', from: 'front', off: 0.1 },
  'furniture.fireplace': { kind: 'warm', from: 'front', off: 0.3 },
  'lighting.floorlamp': LAMP,
  'lighting.arclamp': LAMP,
  'lighting.reindeer': LAMP,
  'fun.aquarium': { kind: 'feed', seconds: 5, from: 'front', off: 0.06 },
  'fun.jukebox': { kind: 'dance', from: 'front', off: 0.55 },
  'fun.foosball': { kind: null, menu: 'foosball', from: 'around', off: 0.05 },
  'fun.arcade': { kind: 'arcade', from: 'front', off: 0 },
  'fun.piano': { kind: 'piano', from: 'front', off: 0.05, seats: [{ x: 0, z: 0.42, y: 0.52, face: BACK }] },
  'fun.cattree': { kind: 'pat', seconds: 3, from: 'front', off: 0 },
  'fun.yoga': { kind: 'stretch', from: 'front', off: 0.1 },
  'fun.serverrack': { kind: 'check', seconds: 7, from: 'front', off: 0.12 },
};

/** What one does with what belongs to the room itself, by the start of its target. */
export const ROOM_USES: Readonly<Record<string, UseRule>> = {
  window: { kind: 'watch', from: 'front', off: 0.25 },
  cooler: { kind: 'drink', seconds: 6, from: 'around', off: 0.1 },
  shelf: { kind: 'read', from: 'front', off: 0.1 },
  poster: { kind: 'look', from: 'front', off: 0.7 },
  clock: { kind: 'look', from: 'front', off: 0.8 },
  plant: PLANT,
  tree: { kind: 'cheer', seconds: 4, from: 'around', off: 0.35 },
  dock: { kind: 'pat', seconds: 3, from: 'around', off: 0.05 },
  /** A coffee from the kitchen's machine. */
  kitchen: { kind: 'coffee', seconds: 8, from: 'front', off: 0.1 },
  /** The cats' bowls. */
  bowl: { kind: 'fill', seconds: 5, from: 'front', off: 0.12 },
  jukebox: { kind: null, menu: 'jukebox', from: 'front', off: 0.1 },
  person: { kind: null, menu: 'person', from: 'around', off: 0.3 },
  home: { kind: null, menu: 'home', from: 'around' },
};

/** What one does at a target: `item` is the catalog's id of a thing bought for the office. */
export function ruleOf(target: string, item?: string): UseRule | null {
  if (item !== undefined) return roomItemSlot(item) ? ITEM_USES[item] ?? null : null;
  const name = target.split('.')[0];
  return Object.prototype.hasOwnProperty.call(ROOM_USES, name) ? ROOM_USES[name] : null;
}

/** Whether a kind is one this version draws. */
export function isUseKind(kind: string): kind is UseKind {
  return (USE_KINDS as readonly string[]).includes(kind);
}

/** Seconds a kind takes, by its target's rule; null for as long as one stays. */
export function secondsOf(kind: UseKind, rule: UseRule | null): number | null {
  if ((EMOTES as readonly string[]).includes(kind) && rule?.kind !== kind) return kind === 'dance' ? null : 2.6;
  return rule?.seconds ?? null;
}

/** Something in the room to do something with: where it is, how big, and what one does there. */
export interface UsePlace {
  target: string;
  box: Box;
  rule: UseRule;
  /** The thing's own id and the catalog's, for a thing bought for the office. */
  thing?: number;
  item?: string;
}

/** Where to go for a use: where to stand, which way to face, and the seat to sit down in from there. */
export interface UseSpot extends Point {
  heading: number;
  seat?: Point & { y: number; heading: number };
}

/** A seat counts as taken when someone is this near its middle. */
const TAKEN = 0.3;

/** A seat of a thing in the room. */
function seatIn(box: Box, seat: SeatSpot): Point & { y: number; heading: number } {
  return { ...fromBox(box, seat), y: seat.y, heading: box.turn + seat.face };
}

/** The seat of `place` nearest `point`, for drawing someone who sits there; null for a thing without seats. */
export function seatNear(place: UsePlace, point: Point): (Point & { y: number; heading: number }) | null {
  const seats = (place.rule.seats ?? []).map(seat => seatIn(place.box, seat));
  if (seats.length === 0) return null;
  const far = (seat: Point) => Math.hypot(seat.x - point.x, seat.z - point.z);
  return seats.reduce((best, seat) => (far(seat) < far(best) ? seat : best));
}

/** The face of a thing someone at `at` is before. */
export function sideAt(box: Box, at: Point): BoardSide {
  return toBox(box, at).z >= (box.minZ + box.maxZ) / 2 ? 'front' : 'back';
}

/**
 * Where someone at `from` goes to use `place`: the free spot that suits it nearest them. Null when
 * nothing around it is free, or `others` sit in all its seats. Of a thing with two faces it is before
 * `side`, or without one before the face they are at already, else the other.
 */
export function spotOf(place: UsePlace, from: Point, floor: RoamFloor, others: readonly Point[] = [], side?: BoardSide): UseSpot | null {
  const { box, rule } = place;
  const off = ROAM_RADIUS + 0.04 + (rule.off ?? 0);
  if (rule.from === 'on') {
    const middle = fromBox(box, { x: (box.minX + box.maxX) / 2, z: (box.minZ + box.maxZ) / 2 });
    return isFree(floor, middle) ? { ...middle, heading: box.turn } : null;
  }
  const near = toBox(box, from);
  const facing = (at: Point, to: Point) => box.turn + Math.atan2(to.x - at.x, to.z - at.z);
  if (rule.seats) {
    const free = rule.seats.filter(seat => {
      const at = seatIn(box, seat);
      return others.every(other => Math.hypot(other.x - at.x, other.z - at.z) > TAKEN);
    }).sort((a, b) => Math.hypot(a.x - near.x, a.z - near.z) - Math.hypot(b.x - near.x, b.z - near.z));
    for (const seat of free) {
      // Straight before the seat, else beside the thing, else behind it; of a table with chairs all around, the side the chair is on.
      const sides = [
        { x: seat.x, z: box.maxZ + off }, { x: box.maxX + off, z: seat.z }, { x: box.minX - off, z: seat.z }, { x: seat.x, z: box.minZ - off },
      ];
      if (rule.from === 'around') sides.sort((a, b) => Math.hypot(a.x - seat.x, a.z - seat.z) - Math.hypot(b.x - seat.x, b.z - seat.z));
      for (const at of sides) {
        const spot = fromBox(box, at);
        if (isFree(floor, spot)) return { ...spot, heading: box.turn + seat.face, seat: seatIn(box, seat) };
      }
    }
    return null;
  }
  const middle = { x: (box.minX + box.maxX) / 2, z: (box.minZ + box.maxZ) / 2 };
  const faces: BoardSide[] = rule.from === 'front' ? ['front']
    : rule.from !== 'sides' ? []
      : side ? [side] : sideAt(box, from) === 'front' ? ['front', 'back'] : ['back', 'front'];
  for (const face of faces) {
    const spots: Point[] = [];
    const half = Math.max(0, (box.maxX - box.minX) / 2 - 0.25);
    // Where one stands already, then the middle, then along the front; a little further off when that is taken.
    const wanted = Math.min(Math.max(near.x, middle.x - half), middle.x + half);
    for (const more of [0, 0.25, 0.5]) {
      const z = face === 'front' ? box.maxZ + off + more : box.minZ - off - more;
      for (const x of [wanted, middle.x, middle.x - half / 2, middle.x + half / 2, middle.x - half, middle.x + half]) spots.push({ x, z });
    }
    const spot = spots.find(at => isFree(floor, fromBox(box, at)));
    // Facing straight at it, wherever along that face.
    if (spot) return { ...fromBox(box, spot), heading: facing(spot, { x: spot.x, z: middle.z }) };
  }
  // Around it, the side one comes from first.
  const first = Math.atan2(near.x - middle.x, near.z - middle.z);
  for (let i = 0; i < 24; i += 1) {
    const angle = first + (i % 2 === 0 ? i / 2 : -(i + 1) / 2) * (Math.PI / 12);
    const dir = { x: Math.sin(angle), z: Math.cos(angle) };
    // Out from the middle to the thing's edge that way, and off it.
    const edge = Math.min(
      Math.abs(dir.x) > 1e-6 ? (box.maxX - box.minX) / 2 / Math.abs(dir.x) : Infinity,
      Math.abs(dir.z) > 1e-6 ? (box.maxZ - box.minZ) / 2 / Math.abs(dir.z) : Infinity,
    );
    const at = { x: middle.x + dir.x * (edge + off), z: middle.z + dir.z * (edge + off) };
    const spot = fromBox(box, at);
    if (isFree(floor, spot)) return { ...spot, heading: facing(at, middle) };
  }
  return null;
}

/** Where someone goes to take a thing up: before it, facing it, on the side they come from; its seats are not sat in. */
export function carrySpot(place: UsePlace, from: Point, floor: RoamFloor): UseSpot | null {
  return spotOf({ ...place, rule: { kind: null, from: 'around', off: 0.04 } }, from, floor);
}

/** How near a thing is offered to someone who walks by it. */
export const REACH = 0.95;

/**
 * What someone at `at` who faces `heading` would use: the nearest thing in reach, one before them
 * rather than one behind. Null when nothing is near.
 */
export function nearestUse(places: readonly UsePlace[], at: Point, heading: number, reach = REACH): UsePlace | null {
  let best: UsePlace | null = null;
  let least = Infinity;
  for (const place of places) {
    const distance = boxDistance(place.box, at);
    // One hangs on the wall behind what stands before it, so it is reached from further off.
    const far = Math.max(reach, (place.rule.off ?? 0) + ROAM_RADIUS + 0.35);
    if (distance > far) continue;
    const middle = fromBox(place.box, { x: (place.box.minX + place.box.maxX) / 2, z: (place.box.minZ + place.box.maxZ) / 2 });
    const away = Math.atan2(middle.x - at.x, middle.z - at.z) - heading;
    // On a rug everything that stands there comes first.
    const score = distance - Math.cos(away) * 0.35 + (place.rule.from === 'on' ? 0.6 : 0) + (far > reach ? 0.3 : 0);
    if (score < least) {
      least = score;
      best = place;
    }
  }
  return best;
}

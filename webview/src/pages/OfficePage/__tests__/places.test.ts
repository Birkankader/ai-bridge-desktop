import { describe, expect, it } from 'vitest';
import { deskKey, PLACES } from '../room/desk';
import { DESK_SLOTS } from '../room/items';
import { SEAT_WIDTH, SIDE_DEPTH } from '../room/layout';
import {
  arrangementKey,
  clampPlace,
  compactArrangement,
  EDGE,
  HALF_DEPTH,
  HALF_WIDTH,
  normalizeTurn,
  onFootprint,
  readArrangement,
  readPlace,
  roundPlace,
  sameArrangement,
  seatDirection,
  turnedFootprint,
  type Footprint,
} from '../room/places';

const BOX: Footprint = { minX: -0.2, maxX: 0.2, minZ: -0.1, maxZ: 0.1 };

describe('the limits of a desk top', () => {
  it("are the office server's: half of the seat's width and depth", () => {
    expect(SEAT_WIDTH).toBeCloseTo(1.7);
    expect(SIDE_DEPTH).toBeCloseTo(0.8);
    expect(HALF_WIDTH).toBeCloseTo(0.85);
    expect(HALF_DEPTH).toBeCloseTo(0.4);
  });

  it('hold every standard place', () => {
    for (const slot of DESK_SLOTS) {
      const place = PLACES[slot];
      expect(Math.abs(place.x)).toBeLessThanOrEqual(HALF_WIDTH);
      expect(Math.abs(place.z)).toBeLessThanOrEqual(HALF_DEPTH);
      expect(readPlace(place)).toEqual(place);
    }
  });
});

describe('normalizeTurn', () => {
  it('keeps a turn within a half turn either way, as the server takes it', () => {
    expect(normalizeTurn(0)).toBe(0);
    expect(normalizeTurn(Math.PI / 2)).toBeCloseTo(Math.PI / 2);
    expect(normalizeTurn(3 * Math.PI / 2)).toBeCloseTo(-Math.PI / 2);
    expect(normalizeTurn(-3 * Math.PI)).toBeCloseTo(-Math.PI);
    expect(Math.abs(normalizeTurn(100))).toBeLessThanOrEqual(Math.PI);
    expect(normalizeTurn(Number.NaN)).toBe(0);
    expect(Object.is(normalizeTurn(-0), 0)).toBe(true);
  });
});

describe('clampPlace', () => {
  it('leaves a place inside the desk top as it is', () => {
    expect(clampPlace({ x: 0.1, z: -0.1, turn: 0.5 }, BOX)).toEqual({ x: 0.1, z: -0.1, turn: 0.5 });
  });

  it('keeps the whole outline on the desk top with a margin, whichever edge it is pushed over', () => {
    const left = clampPlace({ x: -5, z: 0, turn: 0 }, BOX);
    const right = clampPlace({ x: 5, z: 0, turn: 0 }, BOX);
    const far = clampPlace({ x: 0, z: -5, turn: 0 }, BOX);
    const near = clampPlace({ x: 0, z: 5, turn: 0 }, BOX);
    expect(left.x + BOX.minX).toBeGreaterThanOrEqual(-HALF_WIDTH);
    expect(left.x + BOX.minX).toBeLessThan(-HALF_WIDTH + 0.05);
    expect(right.x + BOX.maxX).toBeLessThanOrEqual(HALF_WIDTH);
    expect(far.z + BOX.minZ).toBeGreaterThanOrEqual(-HALF_DEPTH);
    expect(near.z + BOX.maxZ).toBeLessThanOrEqual(HALF_DEPTH);
  });

  it('counts the turn: a long thing turned a quarter reaches sideways', () => {
    const turned = clampPlace({ x: 0, z: 5, turn: Math.PI / 2 }, BOX);
    const reach = turnedFootprint(BOX, Math.PI / 2);
    expect(reach.maxZ).toBeCloseTo(0.2);
    expect(turned.z + reach.maxZ).toBeLessThanOrEqual(HALF_DEPTH);
    expect(turned.z).toBeLessThan(HALF_DEPTH - 0.1);
  });

  it("never passes the server's limits, a footprint or not", () => {
    for (const footprint of [null, undefined, BOX]) {
      const place = clampPlace({ x: 9, z: -9, turn: 9 }, footprint);
      expect(Math.abs(place.x)).toBeLessThanOrEqual(HALF_WIDTH);
      expect(Math.abs(place.z)).toBeLessThanOrEqual(HALF_DEPTH);
      expect(Math.abs(place.turn)).toBeLessThanOrEqual(Math.PI);
    }
    expect(clampPlace({ x: Number.NaN, z: Number.POSITIVE_INFINITY, turn: Number.NaN })).toEqual({ x: 0, z: HALF_DEPTH - EDGE, turn: 0 });
  });

  it('puts a thing too big for the desk in the middle of where it could be', () => {
    const wide: Footprint = { minX: -1.2, maxX: 1.2, minZ: -0.1, maxZ: 0.1 };
    expect(clampPlace({ x: 0.7, z: 0, turn: 0 }, wide).x).toBeCloseTo(0);
  });
});

describe('what is sent and what is read', () => {
  it('rounds to millimetres and thousandths of a radian, inside the limits', () => {
    expect(roundPlace({ x: 0.123456, z: -0.222222, turn: 1.23456 })).toEqual({ x: 0.123, z: -0.222, turn: 1.235 });
    expect(roundPlace({ x: 1, z: -1, turn: 4 })).toMatchObject({ x: HALF_WIDTH, z: -HALF_DEPTH });
    expect(Object.is(roundPlace({ x: -0.0001, z: 0, turn: 0 }).x, 0)).toBe(true);
  });

  it('reads only places the server could have sent', () => {
    expect(readPlace({ x: 0.85, z: -0.4, turn: -Math.PI })).toEqual({ x: 0.85, z: -0.4, turn: -Math.PI });
    for (const bad of [null, [], 'x', { x: 0, z: 0 }, { x: '0', z: 0, turn: 0 }, { x: 0.9, z: 0, turn: 0 }, { x: 0, z: 0, turn: 4 }]) {
      expect(readPlace(bad)).toBeNull();
    }
  });

  it('reads an arrangement slot by slot, undefined while it holds nothing', () => {
    expect(readArrangement(undefined)).toBeUndefined();
    expect(readArrangement({})).toBeUndefined();
    expect(readArrangement([])).toBeUndefined();
    expect(readArrangement({ mouse: { x: 0, z: 0, turn: 0 }, Mouse: { x: 0, z: 0, turn: 0 }, lamp: { x: 5, z: 0, turn: 0 } }))
      .toEqual({ mouse: { x: 0, z: 0, turn: 0 } });
  });

  it('sends only what stands away from its standard place', () => {
    const places = { ...PLACES, mouse: { x: 0.1, z: 0.1, turn: 0 }, lamp: { ...PLACES.lamp, turn: PLACES.lamp.turn + 0.0001 } };
    expect(compactArrangement(places, PLACES)).toEqual({ mouse: { x: 0.1, z: 0.1, turn: 0 } });
    expect(compactArrangement({ chair: { x: 0, z: 0, turn: 0 } }, PLACES)).toEqual({ chair: { x: 0, z: 0, turn: 0 } });
  });

  it('compares arrangements by where things stand, an empty one equal to none', () => {
    const a = { mouse: { x: 0.1, z: 0.1, turn: 0 } };
    expect(sameArrangement(a, { mouse: { x: 0.1004, z: 0.1, turn: 0 } })).toBe(true);
    expect(sameArrangement(a, { mouse: { x: 0.2, z: 0.1, turn: 0 } })).toBe(false);
    expect(sameArrangement({}, undefined)).toBe(true);
    expect(arrangementKey(undefined)).toBe('');
  });

  it('builds a desk again only when a place changes', () => {
    const items = { monitor: 'monitor.wide' };
    expect(deskKey(items)).toBe('monitor=monitor.wide');
    expect(deskKey(items, undefined)).toBe(deskKey(items));
    const moved = { mouse: { x: 0.1, z: 0.1, turn: 0 } };
    expect(deskKey(items, moved)).not.toBe(deskKey(items));
    expect(deskKey(items, moved)).toBe(deskKey(items, { mouse: { x: 0.1002, z: 0.1, turn: 0 } }));
    expect(deskKey(undefined, moved)).not.toBe('');
  });
});

describe('where a point stands', () => {
  it('is on a footprint turned with its thing', () => {
    const place = { x: 0.3, z: 0.1, turn: Math.PI / 2 };
    // Turned a quarter, the long side runs along z.
    expect(onFootprint({ x: 0.3, z: 0.28 }, place, BOX)).toBe(true);
    expect(onFootprint({ x: 0.45, z: 0.1 }, place, BOX)).toBe(false);
    expect(onFootprint({ x: 0.3, z: 0.1 }, { ...place, turn: 0 }, BOX)).toBe(true);
    expect(onFootprint({ x: 0.55, z: 0.1 }, { ...place, turn: 0 }, BOX)).toBe(false);
  });

  it("turns an arrow of the screen into one of the seat's axes", () => {
    expect(seatDirection({ x: 1, z: 0.2 }, 0)).toEqual({ x: 1, z: 0 });
    expect(seatDirection({ x: 0.2, z: -1 }, 0)).toEqual({ x: 0, z: -1 });
    // A seat on the far side of a desk is turned by π: the world's right is its left.
    expect(seatDirection({ x: 1, z: 0 }, Math.PI)).toEqual({ x: -1, z: 0 });
    expect(seatDirection({ x: 0, z: 0 }, 1)).toEqual({ x: 0, z: 0 });
  });
});

import { describe, expect, it } from 'vitest';
import { layoutFor, PAIRS_PER_DESK, SEAT_WIDTH } from '../room/layout';
import { hashId, lookOf } from '../room/look';

describe('layoutFor', () => {
  it('gives an empty room one desk of two pairs', () => {
    const layout = layoutFor(0);
    expect(layout.seats).toEqual([]);
    expect(layout.desks).toHaveLength(1);
    expect(layout.desks[0].pairs).toBe(2);
  });

  it('seats people in facing pairs along one desk, then starts the next row', () => {
    const perDesk = PAIRS_PER_DESK * 2;
    const layout = layoutFor(perDesk + 3);
    expect(layout.desks).toHaveLength(2);
    expect(layout.desks[0].pairs).toBe(PAIRS_PER_DESK);
    expect(layout.desks[1].pairs).toBe(2);
    // The first two face each other across the desk.
    expect(layout.seats[0].x).toBe(layout.seats[1].x);
    expect(layout.seats[0].side).toBe(1);
    expect(layout.seats[1].side).toBe(-1);
    // The next pair sits one seat further along.
    expect(layout.seats[2].x - layout.seats[0].x).toBeCloseTo(SEAT_WIDTH);
    // The thirteenth person starts the second desk, behind the first.
    const first = layout.seats[perDesk];
    expect(first.desk).toBe(1);
    expect(first.deskZ).toBeGreaterThan(layout.seats[0].deskZ);
    // Every desk starts at the same left end.
    expect(layout.desks[1].minX).toBe(layout.desks[0].minX);
  });

  it('keeps every seat inside the bounds', () => {
    const layout = layoutFor(40);
    for (const seat of layout.seats) {
      expect(seat.x).toBeGreaterThan(layout.bounds.minX);
      expect(seat.x).toBeLessThan(layout.bounds.maxX);
      expect(seat.deskZ).toBeGreaterThan(layout.bounds.minZ);
      expect(seat.deskZ).toBeLessThan(layout.bounds.maxZ);
    }
  });
});

describe('lookOf', () => {
  it('is the same look for the same id, everywhere', () => {
    expect(lookOf('bkader')).toEqual(lookOf('bkader'));
    expect(hashId('bkader')).toBe(hashId('bkader'));
  });

  it('gives different people different looks', () => {
    const looks = new Set(Array.from({ length: 30 }, (_, i) => JSON.stringify(lookOf(`person-${i}`))));
    expect(looks.size).toBeGreaterThan(25);
  });

  it('never puts headphones over a beanie', () => {
    for (let i = 0; i < 500; i += 1) {
      const look = lookOf(`id-${i}`);
      if (look.hairStyle === 'beanie') expect(look.headphones).toBe(false);
    }
  });
});

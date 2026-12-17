import { describe, expect, it } from 'vitest';
import { readGifts } from '../room/gifts';
import { readViewSnowmen, readShop, type OfficeView } from '../officeTypes';
import { BALL_MAX, BALL_MIN } from '../room/snowfall';
import { ballHeights, readSnowmen, snowmanHeight, snowmanKey } from '../room/snowman';

describe('the snowmen the office server keeps', () => {
  it('are read as this version draws them, leaving out what it cannot read', () => {
    const read = readSnowmen([
      { id: 1, x: 2, z: 0.5, balls: [{ r: 0.3, x: 2, z: 0.5 }, { r: 0.2, x: 3, z: 0.5 }], parts: ['hat', 'eyes', 'wings'], by: 'ada', at: 5 },
      { id: 2, x: 1, z: 1, balls: [{ r: 9, x: 1, z: 1 }, { r: 0.01, x: 1, z: 1 }, { r: 0.1, x: 1, z: 1 }, { r: 0.1, x: 1, z: 1 }], by: 7 },
      { id: 3, x: 1, z: 1, balls: [] },
      { id: 0, x: 1, z: 1, balls: [{ r: 0.2, x: 1, z: 1 }] },
      { id: 4, x: '1', z: 1, balls: [{ r: 0.2, x: 1, z: 1 }] },
      null,
    ]);
    expect(read).toEqual([
      { id: 1, x: 2, z: 0.5, balls: [{ r: 0.3, x: 2, z: 0.5 }, { r: 0.2, x: 3, z: 0.5 }], parts: ['eyes', 'hat'], by: 'ada' },
      { id: 2, x: 1, z: 1, balls: [{ r: BALL_MAX, x: 1, z: 1 }, { r: BALL_MIN, x: 1, z: 1 }, { r: 0.1, x: 1, z: 1 }], parts: [], by: '' },
    ]);
  });

  it('are none from a server that keeps none, and an empty list while it keeps none yet', () => {
    expect(readSnowmen(undefined)).toBeNull();
    expect(readSnowmen(null)).toBeNull();
    expect(readViewSnowmen({} as OfficeView)).toBeNull();
    expect(readViewSnowmen({ snowmen: [] } as unknown as OfficeView)).toEqual([]);
  });

  it('stand ball on ball, each one higher', () => {
    const balls = [{ r: 0.3 }, { r: 0.2 }, { r: 0.12 }];
    const heights = ballHeights(balls);
    expect(heights[0]).toBeLessThan(0.3);
    expect(heights[1]).toBeGreaterThan(heights[0]);
    expect(heights[2]).toBeGreaterThan(heights[1]);
    expect(snowmanHeight(balls)).toBeCloseTo(heights[2] + 0.12, 6);
    expect(snowmanHeight([])).toBe(0);
  });

  it('are built again only when their balls or parts change', () => {
    const snowman = { id: 1, x: 2, z: 0.5, balls: [{ r: 0.3, x: 2, z: 0.5 }], parts: [], by: 'ada' };
    expect(snowmanKey({ ...snowman, x: 9 })).toBe(snowmanKey(snowman));
    expect(snowmanKey({ ...snowman, parts: ['nose'] })).not.toBe(snowmanKey(snowman));
    expect(snowmanKey({ ...snowman, balls: [{ r: 0.31, x: 2, z: 0.5 }] })).not.toBe(snowmanKey(snowman));
  });
});

describe('half of a gift for the one it is for', () => {
  it('is read with the gift, from a server that gives it', () => {
    const gift = { id: 1, item: 'gift.tea', from: 'ada', to: 'bea', start: 1, lasts: 180 };
    expect(readGifts([{ ...gift, tokens: 500_000 }])).toEqual([{ ...gift, tokens: 500_000 }]);
    expect(readGifts([{ ...gift, tokens: 0 }])).toEqual([gift]);
    expect(readGifts([{ ...gift, tokens: 1.5 }])).toEqual([gift]);
    expect(readGifts([gift])).toEqual([gift]);
  });

  it('counts in the wallet, from a server that says how much came with gifts', () => {
    const shop = { items: [], wallet: { earned: 10, spent: 4, balance: 11 } };
    expect(readShop({ shop: { ...shop, wallet: { ...shop.wallet, received: 5 } } } as unknown as OfficeView)?.wallet).toEqual({ earned: 10, spent: 4, balance: 11, received: 5 });
    expect(readShop({ shop } as unknown as OfficeView)?.wallet).toEqual({ earned: 10, spent: 4, balance: 11 });
  });
});

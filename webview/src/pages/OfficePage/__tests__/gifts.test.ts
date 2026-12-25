import { describe, expect, it } from 'vitest';
import { giftBlock, giftsForSale, readViewGifts, type OfficePerson, type OfficeShop, type OfficeView } from '../officeTypes';
import {
  DEPART_AFTER,
  GIFT_LEAD,
  GIFT_TAIL,
  HELD_FROM,
  giftEnd,
  giftsKey,
  giftTimes,
  giftWhere,
  levelAt,
  MAX_TRAVEL,
  PIECES,
  readGifts,
  robotAt,
  robotDock,
  robotStand,
  robotWay,
  SIP_SECONDS,
  sipAt,
  sipsOf,
  takenAt,
  wayLength,
  type OfficeGift,
} from '../room/gifts';
import { layoutFor, SIDE_DEPTH, type Layout } from '../room/layout';
import { floorPlan, homeOf, isClear, type Bounds } from '../room/wander';

function floorOf(layout: Layout): Bounds {
  const { minX, maxX, minZ, maxZ } = layout.bounds;
  return { minX: minX - 1.6, maxX: maxX + 1.6, minZ: minZ - 1.7, maxZ: maxZ + 1.1 };
}

const CHAIR = SIDE_DEPTH + 0.34;

function room(people: number) {
  const layout = layoutFor(people);
  const plan = floorPlan(layout, floorOf(layout));
  const homes = layout.seats.map(seat => homeOf(seat, seat.deskZ + seat.side * CHAIR, plan));
  return { plan, homes };
}

/** 10:00 on a Tuesday, in milliseconds. */
const START = 1_797_318_000_000;

function gift(over: Partial<OfficeGift> = {}): OfficeGift {
  return { id: 7, item: 'gift.tea', from: 'acme-a', to: 'acme-b', start: START, lasts: 180, ...over };
}

describe('gifts as the office server sends them', () => {
  it('reads the gifts this version draws and leaves out the rest', () => {
    expect(readGifts(null)).toBeNull();
    expect(readGifts({})).toBeNull();
    expect(readGifts([])).toEqual([]);
    const good = gift();
    expect(readGifts([
      good,
      { ...good, id: 8, item: 'gift.champagne' },
      { ...good, id: 0 },
      { ...good, id: 9, lasts: 0 },
      { ...good, id: 10, to: 3 },
      'tea',
      null,
    ])).toEqual([good]);
  });

  it('ends when the robot is back with the empties, and changes its key only when the gift changes', () => {
    expect(giftEnd(gift())).toBe(START + (GIFT_LEAD + 180 + GIFT_TAIL) * 1000);
    expect(giftsKey([gift()])).toBe(giftsKey([gift()]));
    expect(giftsKey([gift()])).not.toBe(giftsKey([gift({ start: START + 1 })]));
  });
});

describe('the robot’s trip', () => {
  it('leaves the dock by the back wall and stops beside the chair on the person’s right', () => {
    const { plan, homes } = room(6);
    for (const home of homes) {
      const way = robotWay(plan, home);
      expect(way[0]).toEqual(robotDock(plan));
      const stand = robotStand(home);
      expect(way[way.length - 1]).toEqual(stand);
      // The right hand of someone facing `heading`: -x for one facing +z, +x for one facing -z.
      const right = Math.cos(home.heading) > 0 ? -1 : 1;
      expect(Math.sign(stand.x - home.chair.x)).toBe(right);
      expect(stand.z).toBeCloseTo(home.chair.z, 6);
      // Along the walkways, clear of the desks, the shelf, the plants and the walls.
      for (let i = 0; i + 1 < way.length; i += 1) {
        for (let s = 0; s <= 1; s += 0.05) {
          const point = { x: way[i].x + (way[i + 1].x - way[i].x) * s, z: way[i].z + (way[i + 1].z - way[i].z) * s };
          expect(isClear(plan, point, 0.2), `${home.chair.x},${home.chair.z} at ${point.x},${point.z}`).toBe(true);
        }
      }
    }
  });

  it('sets out as soon as the gift is sent, and is back before the office server forgets it', () => {
    for (const people of [1, 6, 14]) {
      const { plan, homes } = room(people);
      for (const home of homes) {
        const g = gift();
        const times = giftTimes(g, wayLength(robotWay(plan, home)));
        expect(times.travel).toBeLessThanOrEqual(MAX_TRAVEL);
        expect(times.depart).toBe(START / 1000 + DEPART_AFTER);
        expect(times.arrive).toBeCloseTo(times.depart + times.travel, 9);
        expect(times.placed).toBeLessThan(times.served);
        expect(times.served).toBeLessThanOrEqual(START / 1000 + GIFT_LEAD);
        expect(times.finished).toBe(times.served + g.lasts);
        expect(times.back * 1000).toBeLessThanOrEqual(giftEnd(g));
      }
    }
  });

  it('rolls smoothly there and back, carrying the gift out and the empties back', () => {
    const { plan, homes } = room(8);
    const home = homes[5];
    const way = robotWay(plan, home);
    const g = gift();
    const times = giftTimes(g, wayLength(way));
    expect(robotAt(way, 0, times, times.ordered - 0.1)).toBeNull();
    expect(robotAt(way, 0, times, times.docked + 0.1)).toBeNull();
    expect(robotAt(way, 0, times, times.fetch - 0.1)).toBeNull();
    expect(robotAt(way, 0, times, times.cleared + 0.1)).toBeNull();
    const there = robotAt(way, 0, times, times.arrive + 0.5)!;
    expect(there.load).toBe('full');
    expect(there.x).toBeCloseTo(robotStand(home).x, 6);
    expect(robotAt(way, 0, times, times.placed + 0.5)!.load).toBeNull();
    expect(robotAt(way, 0, times, times.collected + 0.5)!.load).toBe('empty');
    // The arm goes out over the desk and comes back in.
    expect(robotAt(way, 0, times, times.arrive + 1.1)!.reach).toBeGreaterThan(0.9);
    expect(robotAt(way, 0, times, times.leave - 0.01)!.reach).toBeLessThan(0.1);
    for (const [from, to] of [[times.depart, times.docked], [times.fetch, times.back]]) {
      let last = robotAt(way, 0, times, from)!;
      for (let t = from + 0.05; t < to; t += 0.05) {
        const pose = robotAt(way, 0, times, t)!;
        expect(Math.hypot(pose.x - last.x, pose.z - last.z), `${t - from}`).toBeLessThan(0.2);
        last = pose;
      }
    }
  });

  it('takes the order off the kitchen’s counter and sets the empties down there', () => {
    const { plan, homes } = room(6);
    const way = robotWay(plan, homes[0]);
    const times = giftTimes(gift(), wayLength(way));
    // It waits at the end of the counter, on the floor beside it.
    expect(way[0].x).toBeGreaterThan(plan.kitchen.maxX);
    expect(way[0].x - plan.kitchen.maxX).toBeLessThan(0.6);
    expect(way[0].z).toBeLessThan(plan.kitchen.maxZ + 0.1);
    expect(times.loaded).toBeLessThan(times.depart);
    const before = robotAt(way, 0, times, times.ordered + 0.1)!;
    expect(before).toMatchObject({ kitchen: true, load: null, ...way[0] });
    expect(robotAt(way, 0, times, times.loaded + 0.05)).toMatchObject({ kitchen: true, load: 'full' });
    expect(robotAt(way, 0, times, times.arrive + 0.5)!.kitchen).toBe(false);
    expect(robotAt(way, 0, times, times.back + 0.1)).toMatchObject({ kitchen: true, load: 'empty' });
    expect(robotAt(way, 0, times, times.emptied + 0.1)).toMatchObject({ kitchen: true, load: null });
  });

  it('carries the gift from the counter on its tray, leaves it on the desk, and takes the empties back on the tray', () => {
    const { plan, homes } = room(2);
    const times = giftTimes(gift(), wayLength(robotWay(plan, homes[0])));
    expect(giftWhere(times, times.ordered - 1)).toBeNull();
    expect(giftWhere(times, times.ordered + 0.1)).toBe('counter');
    expect(giftWhere(times, times.depart + 1)).toBe('tray');
    expect(giftWhere(times, times.served + 10)).toBe('desk');
    expect(giftWhere(times, times.finished + 1)).toBe('desk');
    expect(giftWhere(times, times.collected + 0.1)).toBe('tray');
    expect(giftWhere(times, times.emptied + 0.1)).toBe('counter');
    expect(giftWhere(times, times.cleared + 0.1)).toBeNull();
  });
});

describe('drinking it', () => {
  const times = giftTimes(gift(), 12);

  it('takes a few sips, now and then rather than all at once, all while it is on the desk', () => {
    for (const lasts of [60, 120, 180, 240, 600]) {
      const g = gift({ lasts });
      const t = giftTimes(g, 12);
      const sips = sipsOf(g, t);
      expect(sips.length, `${lasts}`).toBeGreaterThanOrEqual(3);
      expect(sips.length, `${lasts}`).toBeLessThanOrEqual(10);
      expect(sips[0]).toBeGreaterThanOrEqual(t.served);
      expect(sips[sips.length - 1] + SIP_SECONDS).toBeLessThanOrEqual(t.finished);
      for (let i = 1; i < sips.length; i += 1) expect(sips[i] - sips[i - 1], `${lasts} ${i}`).toBeGreaterThanOrEqual(SIP_SECONDS + 0.5);
    }
  });

  it('sips at the same moments on every computer, and at other moments for another gift', () => {
    expect(sipsOf(gift(), times)).toEqual(sipsOf(gift(), times));
    expect(sipsOf(gift({ id: 8 }), times)).not.toEqual(sipsOf(gift(), times));
  });

  it('knows which sip is under way and how far into it', () => {
    const sips = sipsOf(gift(), times);
    expect(sipAt(sips, sips[1] - 0.01)).toBeNull();
    expect(sipAt(sips, sips[1])).toEqual({ index: 1, phase: 0 });
    expect(sipAt(sips, sips[1] + SIP_SECONDS / 2)!.phase).toBeCloseTo(0.5, 6);
    expect(sipAt(sips, sips[1] + SIP_SECONDS)).toBeNull();
  });

  it('goes down sip by sip, full until the first and gone at the end', () => {
    const sips = sipsOf(gift(), times);
    expect(levelAt(sips, times, times.served)).toBe(1);
    expect(levelAt(sips, times, sips[0])).toBe(1);
    expect(levelAt(sips, times, times.finished)).toBe(0);
    let last = 1;
    for (let t = times.served; t < times.finished; t += 0.25) {
      const level = levelAt(sips, times, t);
      expect(level).toBeLessThanOrEqual(last + 1e-9);
      // Between sips it holds still.
      if (!sipAt(sips, t)) expect(levelAt(sips, times, t + 0.01)).toBeCloseTo(level, 9);
      last = level;
    }
    expect(levelAt(sips, times, sips[sips.length - 1] + SIP_SECONDS)).toBeCloseTo(0, 9);
  });

  it('eats baklava a piece a bite, each leaving the plate the moment it is picked up', () => {
    const g = gift({ item: 'gift.baklava', lasts: 200 });
    const t = giftTimes(g, 12);
    const sips = sipsOf(g, t);
    expect(sips.length).toBe(PIECES['gift.baklava']);
    expect(takenAt(sips, t, t.served)).toBe(0);
    sips.forEach((sip, i) => {
      expect(takenAt(sips, t, sip + HELD_FROM * SIP_SECONDS - 0.01)).toBe(i);
      expect(takenAt(sips, t, sip + HELD_FROM * SIP_SECONDS)).toBe(i + 1);
    });
    expect(takenAt(sips, t, t.finished)).toBe(sips.length);
  });
});

describe('gifts on the page', () => {
  function person(over: Partial<OfficePerson> = {}): OfficePerson {
    return { id: 'acme-b', name: 'Bea', state: 'working', ...over } as OfficePerson;
  }

  it('reads the view’s gifts, null from a server without them', () => {
    expect(readViewGifts(null)).toBeNull();
    expect(readViewGifts({ gifts: null } as unknown as OfficeView)).toBeNull();
    expect(readViewGifts({ gifts: [gift()] } as unknown as OfficeView)).toEqual([gift()]);
  });

  it('lists the gifts the shop sells that this version draws, drinks first and the cheapest first', () => {
    const shop = {
      items: [
        { id: 'gift.cake', slot: 'food', price: 3, area: 'gift', lasts: 180 },
        { id: 'gift.latte', slot: 'drink', price: 2, area: 'gift', lasts: 240 },
        { id: 'gift.tea', slot: 'drink', price: 1, area: 'gift', lasts: 180 },
        { id: 'gift.caviar', slot: 'food', price: 1, area: 'gift', lasts: 60 },
        { id: 'lamp.desk', slot: 'lamp', price: 1 },
      ],
      wallet: { earned: 0, spent: 0, balance: 0 },
      owned: [],
      equipped: {},
    } as OfficeShop;
    expect(giftsForSale(shop).map(item => item.id)).toEqual(['gift.tea', 'gift.latte', 'gift.cake']);
    expect(giftsForSale(null)).toEqual([]);
  });

  it('says why a gift cannot be sent, as the office server would', () => {
    const now = START + 1000;
    expect(giftBlock('acme-b', person(), [], now)).toBe('self');
    expect(giftBlock('acme-a', person({ state: 'offline' }), [], now)).toBe('notHere');
    expect(giftBlock('acme-a', person({ state: 'idle', away: { since: START } }), [], now)).toBe('notHere');
    // Working while away from the computer still sits at the desk.
    expect(giftBlock('acme-a', person({ state: 'working', away: { since: START } }), [], now)).toBeNull();
    expect(giftBlock('acme-a', person(), [gift()], now)).toBe('pending');
    const others = [gift({ id: 1, from: 'acme-c' }), gift({ id: 2, from: 'acme-d' }), gift({ id: 3, from: 'acme-e' })];
    expect(giftBlock('acme-a', person(), others, now)).toBe('full');
    expect(giftBlock('acme-a', person(), others.slice(0, 2), now)).toBeNull();
    // A gift that is over no longer counts.
    expect(giftBlock('acme-a', person(), [gift()], giftEnd(gift()) + 1)).toBeNull();
  });
});

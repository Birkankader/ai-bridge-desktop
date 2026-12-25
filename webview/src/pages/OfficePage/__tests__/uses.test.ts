import { describe, expect, it } from 'vitest';
import en from '@/i18n/locales/en/office.json';
import tr from '@/i18n/locales/tr/office.json';
import catalogText from '../../../../../desktop/crates/ai-bridge-office-server/src/catalog.json?raw';
import { wordsFor } from '../WalkBar';
import { CAFE } from '../room/goods/lounge';
import { canSwitch } from '../room/roomItems';
import { isFree, type Box, type RoamFloor } from '../room/roam';
import { EMOTES, ITEM_USES, nearestUse, ROOM_USES, ruleOf, seatNear, spotOf, USE_KINDS, type UsePlace } from '../room/uses';

const catalog = JSON.parse(catalogText) as { items: { id: string; area?: string }[] } | { id: string; area?: string }[];
const roomItems = (Array.isArray(catalog) ? catalog : catalog.items).filter(item => item.area === 'room').map(item => item.id);

const box = (x: number, z: number, turn = 0): Box => ({ x, z, turn, minX: -0.45, maxX: 0.45, minZ: -0.4, maxZ: 0.4 });
const floor = (...boxes: Box[]): RoamFloor => ({ rooms: [{ minX: 0, maxX: 8, minZ: 0, maxZ: 6 }], boxes, rounds: [] });
const place = (target: string, at: Box, item?: string): UsePlace => {
  const rule = ruleOf(target, item);
  if (!rule) throw new Error(`nothing to do at ${target}`);
  return { target, box: at, rule, item };
};

describe('what can be done in the office', () => {
  it('has something to do with every thing the shop sells for it', () => {
    expect(roomItems.length).toBeGreaterThan(15);
    for (const id of roomItems) {
      // The music box and the foosball table have menus of their own, the rest a use.
      const rule = ruleOf('item.1', id);
      expect(rule, id).not.toBeNull();
      expect(rule?.kind ?? rule?.menu, id).toBeTruthy();
    }
    expect(Object.keys(ITEM_USES).filter(id => !roomItems.includes(id))).toEqual([]);
  });

  it('switches exactly the things that have an off', () => {
    const switched = roomItems.filter(id => ruleOf('item.1', id)?.kind === 'switch');
    expect(switched.length).toBeGreaterThan(0);
    for (const id of switched) expect(canSwitch(id), id).toBe(true);
  });

  it('has words for all of it in both languages', () => {
    for (const { walk } of [en, tr]) {
      const t = (key: string) => key.split('.').slice(1).reduce<unknown>((node, part) => (node as Record<string, unknown> | undefined)?.[part], walk) as string;
      const rules = [...Object.values(ITEM_USES), ...Object.values(ROOM_USES)];
      for (const rule of rules) {
        expect(wordsFor(rule.kind, rule.menu, false, t), JSON.stringify(rule)).toBeTruthy();
        expect(wordsFor(rule.kind, rule.menu, true, t), JSON.stringify(rule)).toBeTruthy();
      }
      for (const kind of EMOTES) expect(t(`walk.emotes.${kind}`)).toBeTruthy();
    }
    expect(new Set(USE_KINDS).size).toBe(USE_KINDS.length);
  });

  it('knows nothing of a target it has no use for', () => {
    expect(ruleOf('item.1', 'nothing.like.it')).toBeNull();
    expect(ruleOf('ceiling')).toBeNull();
  });
});

describe('spotOf', () => {
  it('stands someone at the front of a chair, facing out of it, whichever way it is turned', () => {
    for (const turn of [0, Math.PI / 2, 2.2]) {
      const chair = place('item.1', box(4, 3, turn), 'seating.armchair');
      const spot = spotOf(chair, { x: 1, z: 1 }, floor(chair.box));
      expect(spot, String(turn)).not.toBeNull();
      if (!spot) continue;
      expect(isFree(floor(chair.box), spot)).toBe(true);
      const out = { x: Math.sin(turn), z: Math.cos(turn) };
      expect((spot.x - 4) * out.x + (spot.z - 3) * out.z).toBeGreaterThan(0.4);
      expect(spot.seat).toBeDefined();
      expect(Math.cos((spot.seat?.heading ?? 0) - turn)).toBeCloseTo(1, 5);
    }
  });

  it('gives each of two people a seat of a sofa, and nobody one that is taken', () => {
    const sofa = place('item.1', { ...box(4, 3), minX: -0.95, maxX: 0.95 }, 'seating.sofa');
    const taken: { x: number; z: number }[] = [];
    for (let i = 0; i < 3; i += 1) {
      const seat = spotOf(sofa, { x: 4, z: 5 }, floor(sofa.box), taken)?.seat;
      expect(seat).toBeDefined();
      if (!seat) return;
      expect(taken.some(at => Math.hypot(at.x - seat.x, at.z - seat.z) < 0.3)).toBe(false);
      taken.push(seat);
      expect(seatNear(sofa, seat)).toMatchObject({ x: seat.x, z: seat.z });
    }
    expect(spotOf(sofa, { x: 4, z: 5 }, floor(sofa.box), taken)).toBeNull();
  });

  it('seats four people round a café table, each facing the middle and coming from the side of their chair', () => {
    const table = place('item.1', { ...box(4, 3), minX: -1, maxX: 1, minZ: -1, maxZ: 1 }, 'furniture.cafetable');
    const taken: { x: number; z: number }[] = [];
    for (let i = 0; i < 4; i += 1) {
      const spot = spotOf(table, { x: 4, z: 5 }, floor(table.box), taken);
      const seat = spot?.seat;
      expect(seat).toBeDefined();
      if (!spot || !seat) return;
      expect(Math.hypot(seat.x - 4, seat.z - 3)).toBeCloseTo(CAFE.reach, 5);
      expect(seat.x + Math.sin(seat.heading) * CAFE.reach).toBeCloseTo(4, 5);
      expect(seat.z + Math.cos(seat.heading) * CAFE.reach).toBeCloseTo(3, 5);
      expect(Math.hypot(spot.x - seat.x, spot.z - seat.z)).toBeLessThan(0.7);
      taken.push(seat);
    }
    expect(spotOf(table, { x: 4, z: 5 }, floor(table.box), taken)).toBeNull();
  });
});

describe('nearestUse', () => {
  const lamp = place('item.1', box(3, 3), 'lighting.floorlamp');
  const plant = place('plant.front', box(5, 3));

  it('is what is in reach, before the figure rather than behind it', () => {
    expect(nearestUse([lamp, plant], { x: 4, z: 3 }, Math.PI / 2)?.target).toBe('plant.front');
    expect(nearestUse([lamp, plant], { x: 4, z: 3 }, -Math.PI / 2)?.target).toBe('item.1');
  });

  it('is nothing in the middle of the floor', () => {
    expect(nearestUse([lamp, plant], { x: 4, z: 5.8 }, 0)).toBeNull();
  });
});

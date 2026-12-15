import { describe, expect, it, vi } from 'vitest';
import { placeKey, PLACE_BIG_STEP, PLACE_STEP } from '../PlacePanel';
import { readRoomThings, type OfficePerson, type OfficeShop, type OfficeView } from '../officeTypes';
import { TURN_STEP } from '../room/places';
import type { RoomPick } from '../room/OfficeScene';
import { roomMenuEntries, type GiftMenu } from '../RoomMenu';
import { ownThings, roomShopItems } from '../RoomShopPanel';
import { drawableItems } from '../ShopPanel';

const shop: OfficeShop = {
  items: [
    { id: 'monitor.wide', slot: 'monitor', price: 10 },
    { id: 'seating.sofa', slot: 'seating', price: 20, area: 'room' },
    { id: 'greenery.palm', slot: 'greenery', price: 5, area: 'room' },
    { id: 'seating.throne', slot: 'seating', price: 99, area: 'room' },
    { id: 'seating.beanbag', slot: 'fun', price: 1, area: 'room' },
  ],
  wallet: { earned: 100, spent: 0, balance: 100 },
  owned: [],
  equipped: {},
};

const t = (key: string, options?: Record<string, unknown>) => (options ? `${key} ${JSON.stringify(options)}` : key);

describe('the two halves of the shop', () => {
  it('sells desk things on the desk side and office things on the office side, only the ones it can draw', () => {
    expect(drawableItems(shop).map(item => item.id)).toEqual(['monitor.wide']);
    // In the lounge's order of groups, and never in a group the model does not belong to.
    expect(roomShopItems(shop).map(item => item.id)).toEqual(['seating.sofa', 'greenery.palm']);
    expect(roomShopItems(null)).toEqual([]);
  });

  it("lists the user's own things, the standing ones first", () => {
    const things = [
      { id: 1, item: 'seating.sofa', owner: 'ada', place: null },
      { id: 2, item: 'greenery.palm', owner: 'ada', place: { x: 1, z: 1, turn: 0 } },
      { id: 3, item: 'greenery.palm', owner: 'bo', place: { x: 2, z: 2, turn: 0 } },
      { id: 4, item: 'seating.throne', owner: 'ada', place: null },
    ];
    expect(ownThings(things, 'ada').map(thing => thing.id)).toEqual([2, 1]);
    expect(ownThings(things, null)).toEqual([]);
    expect(ownThings(null, 'ada')).toEqual([]);
  });

  it('reads the things of the office, leaving out what it cannot read', () => {
    const view = {
      roomItems: [
        { id: 1, item: 'seating.sofa', owner: 'ada', place: { x: 1, z: 2, turn: 0 }, extra: true },
        { id: 2, item: 'greenery.palm', owner: 'ada', place: null },
        { id: 3, item: 'greenery.palm', owner: 'ada', place: { x: 99, z: 1, turn: 0 } },
        { id: 0, item: 'greenery.palm', owner: 'ada', place: null },
        { id: 4.5, item: 'greenery.palm', owner: 'ada', place: null },
        { id: 5, item: 7, owner: 'ada', place: null },
        null,
      ],
    } as unknown as OfficeView;
    expect(readRoomThings(view)).toEqual([
      { id: 1, item: 'seating.sofa', owner: 'ada', place: { x: 1, z: 2, turn: 0 } },
      { id: 2, item: 'greenery.palm', owner: 'ada', place: null },
      { id: 3, item: 'greenery.palm', owner: 'ada', place: null },
    ]);
    expect(readRoomThings({} as OfficeView)).toBeNull();
    expect(readRoomThings(null)).toBeNull();
  });
});

describe('the menu of a click in the room', () => {
  const actions = { onAct: vi.fn(), onMove: vi.fn(), onPutAway: vi.fn() };
  const at = { x: 10, y: 20 };

  it('offers what can be done at a window, the cooler and a plant', () => {
    for (const [target, act] of [['window.1', 'watch'], ['cooler', 'drink'], ['plant.back', 'water']] as const) {
      const pick: RoomPick = { target, act, thing: null, ...at };
      const entries = roomMenuEntries(pick, 'ada', null, null, t, actions);
      expect(entries.map(entry => entry.id)).toEqual([`act.${act}`]);
      const item = entries[0] as { onSelect: () => void; disabled?: boolean };
      expect(item.disabled).toBe(false);
      item.onSelect();
      expect(actions.onAct).toHaveBeenLastCalledWith(act, target);
    }
  });

  it('says why nothing can be done now', () => {
    const pick: RoomPick = { target: 'cooler', act: 'drink', thing: null, ...at };
    const [entry] = roomMenuEntries(pick, 'ada', null, 'not connected', t, actions) as { disabled?: boolean; title?: string }[];
    expect(entry.disabled).toBe(true);
    expect(entry.title).toBe('not connected');
  });

  it("lets only a thing's buyer move it or put it away", () => {
    const thing = { id: 5, item: 'greenery.palm', owner: 'ada', place: { x: 1, z: 1, turn: 0 } };
    const pick: RoomPick = { target: 'item.5', act: 'water', thing, ...at };
    expect(roomMenuEntries(pick, 'ada', 'Ada', null, t, actions).map(entry => entry.id)).toEqual(['thing', 'act.water', 'move', 'putAway']);
    const other = roomMenuEntries(pick, 'bo', 'Ada', null, t, actions);
    expect(other.map(entry => entry.id)).toEqual(['thing', 'act.water']);
    expect((other[0] as { caption: string }).caption).toContain('menu.whose');
    const sofa = { ...thing, item: 'seating.sofa' };
    expect(roomMenuEntries({ ...pick, act: null, thing: sofa }, 'bo', null, null, t, actions).map(entry => entry.id)).toEqual(['thing']);
  });

  describe('on a person', () => {
    const bea = { id: 'bea', name: 'Bea', state: 'working' } as OfficePerson;
    const pick: RoomPick = { target: 'person.bea', act: null, thing: null, person: bea, ...at };
    const items = [
      { id: 'gift.tea', slot: 'drink', price: 1_000_000, area: 'gift' as const, lasts: 180 },
      { id: 'gift.simit', slot: 'food', price: 1_500_000, area: 'gift' as const, lasts: 180 },
    ];
    const onSend = vi.fn();
    function menu(over: Partial<GiftMenu> = {}): GiftMenu {
      return { items, balance: 1_200_000, gifts: [], now: 1_000, locale: 'en', onSend, ...over };
    }

    it('offers a gift to send them, drinks first, each with its price', () => {
      const entries = roomMenuEntries(pick, 'ada', null, null, t, actions, menu());
      expect(entries.map(entry => entry.id)).toEqual(['gifts', 'gift.gift.tea', 'gifts.food', 'gift.gift.simit']);
      const tea = entries[1] as { onSelect: () => void; disabled?: boolean; meta?: string };
      expect(tea.disabled).toBe(false);
      expect(tea.meta).toBe('1M');
      tea.onSelect();
      expect(onSend).toHaveBeenLastCalledWith(bea, 'gift.tea');
      // The simit costs more than the wallet holds.
      const simit = entries[3] as { disabled?: boolean; title?: string };
      expect(simit.disabled).toBe(true);
      expect(simit.title).toContain('gifts.notEnough');
    });

    it('says why no gift can go to them now', () => {
      const away = roomMenuEntries({ ...pick, person: { ...bea, state: 'offline' } }, 'ada', null, null, t, actions, menu());
      expect((away[1] as { title?: string }).title).toContain('gifts.notHere');
      const gift = { id: 1, item: 'gift.tea', from: 'ada', to: 'bea', start: 0, lasts: 180 };
      const pending = roomMenuEntries(pick, 'ada', null, null, t, actions, menu({ gifts: [gift] }));
      expect(pending[1]).toMatchObject({ disabled: true, title: expect.stringContaining('gifts.pending') });
      const blocked = roomMenuEntries(pick, 'ada', null, 'not connected', t, actions, menu());
      expect((blocked[1] as { title?: string }).title).toBe('not connected');
    });

    it("offers nothing on the user's own figure, nor from a server without gifts", () => {
      expect(roomMenuEntries(pick, 'bea', null, null, t, actions, menu())).toEqual([]);
      expect(roomMenuEntries(pick, 'ada', null, null, t, actions, null)).toEqual([]);
      expect(roomMenuEntries(pick, 'ada', null, null, t, actions, menu({ items: [] }))).toEqual([]);
    });
  });
});

describe('the keys while a thing is placed', () => {
  it('move it, turn it and cancel', () => {
    expect(placeKey({ key: 'ArrowLeft', shiftKey: false })).toEqual({ move: [-PLACE_STEP, 0] });
    expect(placeKey({ key: 'ArrowUp', shiftKey: true })).toEqual({ move: [0, PLACE_BIG_STEP] });
    expect(placeKey({ key: 'q', shiftKey: false })).toEqual({ turn: TURN_STEP });
    expect(placeKey({ key: 'E', shiftKey: false })).toEqual({ turn: -TURN_STEP });
    expect(placeKey({ key: 'Escape', shiftKey: false })).toBe('cancel');
    expect(placeKey({ key: 'a', shiftKey: false })).toBeNull();
  });
});

import { describe, expect, it } from 'vitest';
import {
  awayFromDesk,
  clockOffsetOf,
  formatTokens,
  keepsArranging,
  poseOf,
  keepsLooks,
  readShop,
  readTheme,
  readVisitor,
  roomPeople,
  shownState,
  stateCounts,
  staysSeated,
  withArrangement,
  withLook,
  withPreview,
  type OfficeShop,
  type OfficeView,
} from '../officeTypes';

function view(change: Partial<OfficeView> = {}): OfficeView {
  return {
    enabled: true,
    url: 'http://office:7420',
    customUrl: null,
    builtInUrl: 'http://office:7420',
    informed: true,
    notice: null,
    me: { id: 'me', name: 'Me Myself', state: 'working' },
    status: { phase: 'connected', error: null, at: 0 },
    people: [],
    leaderboard: null,
    serverNow: null,
    every: 15,
    today: { date: '2026-12-08', input: 0, output: 0 },
    ...change,
  };
}

describe('roomPeople', () => {
  it('is nobody before the core answers', () => {
    expect(roomPeople(null)).toEqual([]);
  });

  it('seats the user alone while the server has not answered', () => {
    expect(roomPeople(view())).toEqual([{ id: 'me', name: 'Me Myself', state: 'working', you: true }]);
  });

  it("takes the user's own state from this app, and everyone else's from the server", () => {
    const people = roomPeople(view({
      me: { id: 'me', name: 'Me Myself', state: 'idle' },
      people: [
        { id: 'me', name: 'Me Myself', state: 'working', you: true },
        { id: 'ayse', name: 'Ayşe', state: 'offline' },
      ],
    }));
    expect(people).toEqual([
      { id: 'me', name: 'Me Myself', state: 'idle', you: true },
      { id: 'ayse', name: 'Ayşe', state: 'offline' },
    ]);
  });

  it("reads away and the calendar, and never shows the user, who is looking, as away", () => {
    const people = roomPeople(view({
      people: [
        { id: 'me', name: 'Me Myself', state: 'idle', you: true, away: { since: 5 }, calendar: { busy: 'meeting', until: 9 } },
        { id: 'ayse', name: 'Ayşe', state: 'idle', away: { since: 7 } },
        { id: 'can', name: 'Can', state: 'idle', away: { since: 'soon' } as never, calendar: { busy: 'lunch', until: 9 } as never },
        { id: 'ece', name: 'Ece', state: 'idle', calendar: { busy: 'outOfOffice', until: 12 } },
      ],
    }));
    const of = (id: string) => people.find(p => p.id === id)!;
    expect(of('me').away).toBeUndefined();
    expect(of('me').calendar).toEqual({ busy: 'meeting', until: 9 });
    expect(of('ayse').away).toEqual({ since: 7 });
    expect([of('can').away, of('can').calendar]).toEqual([undefined, undefined]);
    expect(of('ece').calendar).toEqual({ busy: 'outOfOffice', until: 12 });
  });

  it('reads who is at their computer, and the user is while they share it', () => {
    const people = [
      { id: 'me', name: 'Me Myself', state: 'idle' as const, you: true },
      { id: 'ayse', name: 'Ayşe', state: 'idle' as const, active: true },
      { id: 'can', name: 'Can', state: 'idle' as const, active: 'yes' as never },
    ];
    const shared = roomPeople(view({ shareStatus: true, people }));
    const of = (list: typeof shared, id: string) => list.find(p => p.id === id)!;
    expect(of(shared, 'me').active).toBe(true);
    expect(of(shared, 'ayse').active).toBe(true);
    expect(of(shared, 'can').active).toBeUndefined();
    // Not shared: the user is drawn as the others see them.
    expect(of(roomPeople(view({ shareStatus: false, people })), 'me').active).toBeUndefined();
    // Alone before the server answers.
    expect(roomPeople(view({ shareStatus: true }))[0].active).toBe(true);
  });

  it('draws an unknown state as asleep and leaves out entries without an id', () => {
    const people = roomPeople(view({
      people: [
        { id: 'x', name: 'X', state: 'dancing' as never },
        { id: '', name: 'Nobody', state: 'working' },
      ],
    }));
    expect(people.map(p => [p.id, p.state])).toEqual([['x', 'offline'], ['me', 'working']]);
  });

  it('shows the user around, not working, while the office is off', () => {
    expect(roomPeople(view({ enabled: false }))[0].state).toBe('idle');
  });

  it("keeps each seat the server sent, and the server's since only for the state it heard", () => {
    const people = roomPeople(view({
      me: { id: 'me', name: 'Me Myself', state: 'idle' },
      people: [
        { id: 'me', name: 'Me Myself', state: 'working', since: 5, you: true, seat: 2 },
        { id: 'ayse', name: 'Ayşe', state: 'idle', since: 7, seat: 0 },
        { id: 'can', name: 'Can', state: 'idle', since: 8, seat: -1 },
        { id: 'deniz', name: 'Deniz', state: 'idle', since: 9, seat: 1.5 },
        { id: 'ece', name: 'Ece', state: 'idle', since: 9, seat: '3' as never },
      ],
    }));
    expect(people.map(p => [p.id, p.seat, p.since])).toEqual([
      ['me', 2, undefined],
      ['ayse', 0, 7],
      ['can', undefined, 8],
      ['deniz', undefined, 9],
      ['ece', undefined, 9],
    ]);
    const same = roomPeople(view({
      me: { id: 'me', name: 'Me Myself', state: 'working' },
      people: [{ id: 'me', name: 'Me Myself', state: 'working', since: 5, you: true, seat: 2 }],
    }));
    expect(same[0]).toMatchObject({ since: 5, seat: 2 });
  });
});

describe('clockOffsetOf', () => {
  it("is the core's measure of the server's clock, and 0 until there is one", () => {
    expect(clockOffsetOf(null)).toBe(0);
    expect(clockOffsetOf(view())).toBe(0);
    expect(clockOffsetOf(view({ clockOffset: null }))).toBe(0);
    expect(clockOffsetOf(view({ clockOffset: -1234 }))).toBe(-1234);
    expect(clockOffsetOf(view({ clockOffset: Number.NaN }))).toBe(0);
  });
});

describe('stateCounts and formatTokens', () => {
  it('counts each state', () => {
    expect(stateCounts([
      { id: 'a', name: 'A', state: 'working' },
      { id: 'b', name: 'B', state: 'offline' },
      { id: 'c', name: 'C', state: 'offline' },
    ])).toEqual({ working: 1, active: 0, idle: 0, away: 0, offline: 2 });
  });

  it('counts an empty chair as away, not at the desk', () => {
    expect(stateCounts([
      { id: 'a', name: 'A', state: 'idle', away: { since: 1 } },
      { id: 'b', name: 'B', state: 'idle', calendar: { busy: 'meeting', until: 9 } },
      { id: 'c', name: 'C', state: 'working', away: { since: 1 } },
    ])).toEqual({ working: 1, active: 0, idle: 1, away: 1, offline: 0 });
  });

  it('counts someone at their computer apart from a working agent', () => {
    expect(stateCounts([
      { id: 'a', name: 'A', state: 'idle', active: true },
      { id: 'b', name: 'B', state: 'idle', active: true, calendar: { busy: 'meeting', until: 9 } },
      { id: 'c', name: 'C', state: 'working', active: true },
      { id: 'd', name: 'D', state: 'idle' },
    ])).toEqual({ working: 1, active: 2, idle: 1, away: 0, offline: 0 });
  });

  it('says a token count as people say it', () => {
    expect(formatTokens(950, 'en')).toBe('950');
    expect(formatTokens(12_400, 'en')).toBe('12.4K');
    expect(formatTokens(3_100_000, 'en')).toBe('3.1M');
    expect(formatTokens(2_000_000_000, 'en')).toBe('2B');
  });
});

function shop(change: Partial<OfficeShop> = {}): OfficeShop {
  return {
    items: [{ id: 'deco.duck', slot: 'deco', price: 4 }, { id: 'monitor.wide', slot: 'monitor', price: 60 }],
    wallet: { earned: 100, spent: 4, balance: 96 },
    owned: ['deco.duck'],
    equipped: { deco: 'deco.duck' },
    creditDays: 31,
    ...change,
  };
}

describe('clothes, the season and the visitor in the view', () => {
  it("dresses the user's figure from their shop and everyone else's from the server", () => {
    const people = roomPeople(view({
      shop: shop({
        items: [...shop().items, { id: 'top.fenerbahce', slot: 'top', area: 'wear', price: 180 }],
        owned: ['deco.duck', 'top.fenerbahce'],
        equipped: { deco: 'deco.duck', top: 'top.fenerbahce' },
      }),
      people: [
        { id: 'me', name: 'Me Myself', state: 'working', you: true },
        { id: 'ayse', name: 'Ayşe', state: 'idle', wear: { scarf: 'scarf.besiktas', hat: 'top.suit' } as never },
      ],
    }));
    // The clothes are worn, never put on the desk.
    expect(people[0].desk).toEqual({ deco: 'deco.duck' });
    expect(people[0].wear).toEqual({ top: 'top.fenerbahce' });
    expect(people[1].wear).toEqual({ scarf: 'scarf.besiktas' });
  });

  it('reads the area of a shop item', () => {
    const read = readShop(view({
      shop: shop({
        items: [
          { id: 'top.suit', slot: 'top', area: 'wear', price: 250 },
          { id: 'seating.sofa', slot: 'seating', area: 'room', price: 5 },
          { id: 'deco.duck', slot: 'deco', area: 'garden' as never, price: 4 },
        ],
      }),
    }));
    expect(read?.items.map(item => item.area)).toEqual(['wear', 'room', undefined]);
  });

  it('tries clothes on the user’s own figure only', () => {
    const people = roomPeople(view({
      shop: shop(),
      people: [
        { id: 'me', name: 'Me Myself', state: 'working', you: true },
        { id: 'ayse', name: 'Ayşe', state: 'idle' },
      ],
    }));
    const tried = withPreview(people, { id: 'hat.tophat', slot: 'hat', area: 'wear', price: 300 });
    expect(tried[0].wear).toEqual({ hat: 'hat.tophat' });
    expect(tried[0].desk).toEqual({ deco: 'deco.duck' });
    expect(tried[1].wear).toBeUndefined();
    const dressed = withPreview(tried, { id: 'skirt.denim', slot: 'skirt', area: 'wear', price: 300 });
    expect(withPreview(dressed, { id: 'top.gown', slot: 'top', area: 'wear', price: 300 })[0].wear).toEqual({ hat: 'hat.tophat', top: 'top.gown' });
  });

  it('reads how many copies the user has, and none from a server that keeps one of each', () => {
    expect(readShop(view({ shop: shop() }))?.copies).toBeUndefined();
    expect(readShop(view({ shop: shop({ copies: {} }) }))?.copies).toEqual({});
    const copies = { 'deco.duck': 2, 'lamp.lava': 0, 'plant.bonsai': 1.5, 'monitor.wide': '3' } as never;
    expect(readShop(view({ shop: shop({ copies }) }))?.copies).toEqual({ 'deco.duck': 2 });
  });

  it('tries a copy at its place on the user’s own desk', () => {
    const people = roomPeople(view({
      shop: shop(),
      people: [
        { id: 'me', name: 'Me Myself', state: 'working', you: true, arrangement: { deco: { x: 0.5, z: 0, turn: 0 } } },
        { id: 'ayse', name: 'Ayşe', state: 'idle' },
      ],
    }));
    const duck = { id: 'deco.duck', slot: 'deco', price: 4 };
    const tried = withPreview(people, duck, { slot: 'deco.2', place: { x: -0.3, z: 0.1, turn: 0 } });
    expect(tried[0].desk).toEqual({ deco: 'deco.duck', 'deco.2': 'deco.duck' });
    expect(tried[0].arrangement).toEqual({ deco: { x: 0.5, z: 0, turn: 0 }, 'deco.2': { x: -0.3, z: 0.1, turn: 0 } });
    expect(tried[1].desk).toBeUndefined();
    // Into its slot, its place left as it was.
    const plain = withPreview(people, { id: 'monitor.wide', slot: 'monitor', price: 60 }, { slot: 'monitor', place: null });
    expect(plain[0].desk).toEqual({ deco: 'deco.duck', monitor: 'monitor.wide' });
    expect(plain[0].arrangement).toBe(people[0].arrangement);
  });

  it('reads the season only when this version draws it', () => {
    expect(readTheme(null)).toBeNull();
    expect(readTheme(view())).toBeNull();
    expect(readTheme(view({ theme: 'newyear' }))).toBe('newyear');
    expect(readTheme(view({ theme: 'halloween' }))).toBeNull();
  });

  it('reads the visitor while one is here with a name', () => {
    expect(readVisitor(view())).toBeNull();
    expect(readVisitor(view({ visitor: { name: '  Hoca ', since: 1000, until: 5000 } }))).toEqual({ name: 'Hoca', since: 1000, until: 5000, talkMinutes: 10 });
    const often = (talkMinutes: unknown) => readVisitor(view({ visitor: { name: 'Hoca', since: 1, until: 2, talkMinutes } }))!.talkMinutes;
    expect([0, 1, 45].map(often)).toEqual([0, 1, 45]);
    expect(['5', -1, null].map(often)).toEqual([10, 10, 10]);
    for (const visitor of [null, 'Hoca', { name: '', since: 1, until: 2 }, { name: 'Hoca', since: 5, until: 5 }, { name: 'Hoca', since: '1', until: 2 }]) {
      expect(readVisitor(view({ visitor })), JSON.stringify(visitor)).toBeNull();
    }
    expect(readVisitor(view({ visitor: { name: 'x'.repeat(60), since: 1, until: 2 } }))!.name).toHaveLength(40);
  });
});

describe('the shop in the view', () => {
  it('is null for a server without a shop, and keeps only what has the right shape', () => {
    expect(readShop(null)).toBeNull();
    expect(readShop(view())).toBeNull();
    expect(readShop(view({ shop: null }))).toBeNull();
    expect(readShop(view({ shop: { items: 'x' } as never }))).toBeNull();
    const read = readShop(view({
      shop: {
        ...shop(),
        items: [...shop().items, { id: 7, slot: 'deco', price: 1 } as never],
        owned: ['deco.duck', 3 as never],
        equipped: { deco: 'deco.duck', lamp: '' },
      },
    }));
    expect(read?.items.map(item => item.id)).toEqual(['deco.duck', 'monitor.wide']);
    expect(read?.owned).toEqual(['deco.duck']);
    expect(read?.equipped).toEqual({ deco: 'deco.duck' });
    expect(read?.wallet.balance).toBe(96);
  });

  it("dresses the user's desk from their shop and everyone else's from the server", () => {
    const people = roomPeople(view({
      shop: shop(),
      people: [
        { id: 'me', name: 'Me Myself', state: 'working', you: true },
        { id: 'ayse', name: 'Ayşe', state: 'idle', desk: { lamp: 'lamp.lava', bad: 4 as never } },
      ],
    }));
    expect(people[0].desk).toEqual({ deco: 'deco.duck' });
    expect(people[1].desk).toEqual({ lamp: 'lamp.lava' });
    // Alone before the server answers, the user's desk is still theirs.
    expect(roomPeople(view({ shop: shop() }))[0].desk).toEqual({ deco: 'deco.duck' });
  });

  it("tries one item on the user's own desk only", () => {
    const people = roomPeople(view({
      shop: shop(),
      people: [
        { id: 'me', name: 'Me Myself', state: 'working', you: true },
        { id: 'ayse', name: 'Ayşe', state: 'idle' },
      ],
    }));
    const tried = withPreview(people, { id: 'monitor.wide', slot: 'monitor', price: 60 });
    expect(tried[0].desk).toEqual({ deco: 'deco.duck', monitor: 'monitor.wide' });
    expect(tried[1].desk).toBeUndefined();
    expect(withPreview(people, null)).toBe(people);
  });
});

describe('looks in the view', () => {
  it('knows a server that keeps looks by its answer, even an empty one', () => {
    expect(keepsLooks(null)).toBe(false);
    expect(keepsLooks(view())).toBe(false);
    expect(keepsLooks(view({ look: null }))).toBe(false);
    expect(keepsLooks(view({ look: {} }))).toBe(true);
    expect(keepsLooks(view({ look: { body: 'woman' } }))).toBe(true);
  });

  it("takes the user's look from the view and everyone else's from the server", () => {
    const people = roomPeople(view({
      look: { body: 'woman', glasses: 7 },
      people: [
        { id: 'me', name: 'Me Myself', state: 'working', you: true, look: { body: 'man' } },
        { id: 'ayse', name: 'Ayşe', state: 'idle', look: { body: 'woman', hairStyle: 'bun', bad: 4 as never } },
        { id: 'can', name: 'Can', state: 'idle', look: 'man' as never },
      ],
    }));
    expect(people[0].look).toEqual({ body: 'woman' });
    expect(people[1].look).toEqual({ body: 'woman', hairStyle: 'bun' });
    expect(people[2].look).toBeUndefined();
    // A look the user took back is no look, even when the room still lists the old one.
    const reset = roomPeople(view({ look: {}, people: [{ id: 'me', name: 'Me Myself', state: 'working', you: true, look: { body: 'man' } }] }));
    expect(reset[0].look).toBeUndefined();
    // An older server keeps no looks: the room's own entry stands.
    const older = roomPeople(view({ people: [{ id: 'me', name: 'Me Myself', state: 'working', you: true, look: { body: 'man' } }] }));
    expect(older[0].look).toEqual({ body: 'man' });
  });

  it("dresses only the user's own figure in the look being edited", () => {
    const people = roomPeople(view({
      look: {},
      people: [
        { id: 'me', name: 'Me Myself', state: 'working', you: true },
        { id: 'ayse', name: 'Ayşe', state: 'idle', look: { body: 'woman' } },
      ],
    }));
    const tried = withLook(people, { body: 'man', beard: 'full' });
    expect(tried[0].look).toEqual({ body: 'man', beard: 'full' });
    expect(tried[1].look).toEqual({ body: 'woman' });
    expect(withLook(people, null)).toBe(people);
  });
});

describe('arrangements in the view', () => {
  const mouse = { x: -0.3, z: 0.16, turn: 0.5 };

  it('knows a server that keeps arrangements by its answer, even an empty one', () => {
    expect(keepsArranging(null)).toBe(false);
    expect(keepsArranging(view())).toBe(false);
    expect(keepsArranging(view({ arrangement: null }))).toBe(false);
    expect(keepsArranging(view({ arrangement: [] as never }))).toBe(false);
    expect(keepsArranging(view({ arrangement: {} }))).toBe(true);
    expect(keepsArranging(view({ arrangement: { mouse } }))).toBe(true);
  });

  it("takes the user's arrangement from the view and everyone else's from the server", () => {
    const people = roomPeople(view({
      arrangement: { mouse, lamp: { x: 2, z: 0, turn: 0 } },
      people: [
        { id: 'me', name: 'Me Myself', state: 'working', you: true, arrangement: { plant: { x: 0, z: 0, turn: 0 } } },
        { id: 'ayse', name: 'Ayşe', state: 'idle', arrangement: { monitor: { x: 0.1, z: -0.2, turn: 0.3 }, deco: 'x' as never } },
        { id: 'can', name: 'Can', state: 'idle', arrangement: {} },
      ],
    }));
    // A place off the desk is not one the app can stand a thing at.
    expect(people[0].arrangement).toEqual({ mouse });
    expect(people[1].arrangement).toEqual({ monitor: { x: 0.1, z: -0.2, turn: 0.3 } });
    expect(people[2].arrangement).toBeUndefined();
    // Back in the standard places, the user's desk follows the view, whatever the room still lists.
    const reset = roomPeople(view({ arrangement: {}, people: [{ id: 'me', name: 'Me Myself', state: 'working', you: true, arrangement: { mouse } }] }));
    expect(reset[0].arrangement).toBeUndefined();
    // An older server keeps no arrangements: the room's own entry stands.
    const older = roomPeople(view({ people: [{ id: 'me', name: 'Me Myself', state: 'working', you: true, arrangement: { mouse } }] }));
    expect(older[0].arrangement).toEqual({ mouse });
    // Alone before the server answers, the user's arrangement is still theirs.
    expect(roomPeople(view({ arrangement: { mouse } }))[0].arrangement).toEqual({ mouse });
  });

  it("arranges only the user's own desk, an empty arrangement being the standard places", () => {
    const people = roomPeople(view({
      arrangement: { mouse },
      people: [
        { id: 'me', name: 'Me Myself', state: 'working', you: true },
        { id: 'ayse', name: 'Ayşe', state: 'idle', arrangement: { mouse } },
      ],
    }));
    const moved = withArrangement(people, { lamp: { x: 0.5, z: 0, turn: 1 } });
    expect(moved[0].arrangement).toEqual({ lamp: { x: 0.5, z: 0, turn: 1 } });
    expect(moved[1].arrangement).toEqual({ mouse });
    expect(withArrangement(people, {})[0].arrangement).toBeUndefined();
    expect(withArrangement(people, null)).toBe(people);
  });
});

describe('shownState and awayFromDesk', () => {
  it('puts work first, then the calendar, then the computer going unused', () => {
    const meeting = { busy: 'meeting', until: 9 } as const;
    expect(shownState({ id: 'a', name: 'A', state: 'working', away: { since: 1 }, calendar: meeting })).toBe('working');
    expect(shownState({ id: 'a', name: 'A', state: 'idle', away: { since: 1 }, calendar: meeting })).toBe('meeting');
    expect(shownState({ id: 'a', name: 'A', state: 'idle', away: { since: 1 } })).toBe('away');
    expect(shownState({ id: 'a', name: 'A', state: 'idle', active: true, calendar: meeting })).toBe('meeting');
    expect(shownState({ id: 'a', name: 'A', state: 'idle', active: true })).toBe('active');
    expect(shownState({ id: 'a', name: 'A', state: 'working', active: true })).toBe('working');
    expect(shownState({ id: 'a', name: 'A', state: 'idle' })).toBe('idle');
    expect(shownState({ id: 'a', name: 'A', state: 'offline', away: { since: 1 } })).toBe('offline');
  });

  it('leaves the chair empty only while nobody uses the computer and no agent works', () => {
    expect(awayFromDesk({ id: 'a', name: 'A', state: 'idle', away: { since: 1 } })).toBe(true);
    expect(awayFromDesk({ id: 'a', name: 'A', state: 'working', away: { since: 1 } })).toBe(false);
    // In a meeting at the desk, on a call: the figure stays.
    expect(awayFromDesk({ id: 'a', name: 'A', state: 'idle', calendar: { busy: 'meeting', until: 9 } })).toBe(false);
    expect(awayFromDesk({ id: 'a', name: 'A', state: 'idle', active: true, away: { since: 1 } })).toBe(false);
  });

  it('types at the keyboard while an agent works or the person uses their computer', () => {
    expect(poseOf({ id: 'a', name: 'A', state: 'working' })).toBe('working');
    expect(poseOf({ id: 'a', name: 'A', state: 'idle', active: true })).toBe('working');
    expect(poseOf({ id: 'a', name: 'A', state: 'idle' })).toBe('idle');
    expect(poseOf({ id: 'a', name: 'A', state: 'offline', active: true })).toBe('offline');
  });

  it('takes walks only while nothing keeps the person in their chair or out of it', () => {
    expect(staysSeated({ id: 'a', name: 'A', state: 'idle' })).toBe(false);
    expect(staysSeated({ id: 'a', name: 'A', state: 'working' })).toBe(true);
    expect(staysSeated({ id: 'a', name: 'A', state: 'offline' })).toBe(true);
    expect(staysSeated({ id: 'a', name: 'A', state: 'idle', active: true })).toBe(true);
    expect(staysSeated({ id: 'a', name: 'A', state: 'idle', calendar: { busy: 'meeting', until: 9 } })).toBe(true);
    expect(staysSeated({ id: 'a', name: 'A', state: 'idle', away: { since: 1 } })).toBe(true);
  });
});

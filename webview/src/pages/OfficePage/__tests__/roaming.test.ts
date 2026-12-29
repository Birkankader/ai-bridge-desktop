import * as THREE from 'three';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { buildCharacter, type Character } from '../room/character';
import { lookOf } from '../room/look';
import { Geometries, Materials } from '../room/materials';
import { Roaming, type RoamFigure, type RoamHost, type RoamState } from '../room/Roaming';
import type { Box, RoamFloor } from '../room/roam';
import { ruleOf, WRITE_ON, WRITE_SIDES, type UsePlace } from '../room/uses';
import type { Home } from '../room/wander';

beforeAll(() => {
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
});

const materials = new Materials();
const geometries = new Geometries();
/** What stands in the room: `id` to a thing and where. */
const CHAIR = 1;
const LAMP = 2;

function homeAt(x: number, z: number): Home {
  return { chair: { x, z }, side: { x: x + 0.5, z }, heading: Math.PI, cos: -1, sin: 0, rung: 0 } as unknown as Home;
}

/** A room of 8 by 6 metres with an armchair and a lamp, two people at their desks, and what the room was told. */
function room() {
  const origin = { x: -4, z: -3 };
  const things = new Map([
    [CHAIR, { item: 'seating.armchair', x: 5, z: 2, turn: 0, half: 0.4 }],
    [LAMP, { item: 'lighting.floorlamp', x: 2, z: 2, turn: 0, half: 0.2 }],
  ]);
  const figures = new Map<string, RoamFigure>(['me', 'can'].map((id, i) => {
    const home = homeAt(-2 + i * 2, 2);
    const character: Character = buildCharacter(lookOf(id), materials, geometries, i);
    return [id, { id, home, character, follower: { shown: null, last: null, slot: null, joined: true, pose: { ...home.chair, heading: home.heading, stand: 0, walk: 0, step: 0 } } }];
  }));
  const told = {
    put: vi.fn(), toggle: vi.fn(), open: vi.fn(), refuse: vi.fn(), ended: vi.fn(), moved: vi.fn(),
  };
  let carryAll = true;
  let freeFrom = 0;
  const extra: UsePlace[] = [];
  let roaming: Roaming;
  const boxes = (): { id: number; box: Box; item: string }[] => [...things].filter(([id]) => !roaming?.carried().has(id))
    .map(([id, { item, x, z, turn, half }]) => ({ id, item, box: { x, z, turn, minX: -half, maxX: half, minZ: -half, maxZ: half } }));
  const host: RoamHost = {
    scene: new THREE.Group(),
    origin: () => origin,
    floor: (): RoamFloor => ({ rooms: [{ minX: 0, maxX: 8, minZ: 0, maxZ: 6 }], boxes: boxes().map(({ box }) => box), rounds: [] }),
    places: () => [...extra, ...boxes().flatMap(({ id, box, item }): UsePlace[] => {
      const rule = ruleOf(`item.${id}`, item);
      return rule ? [{ target: `item.${id}`, box, rule, thing: id, item }] : [];
    })],
    figure: id => figures.get(id) ?? null,
    mine: () => 'me',
    outside: () => ({ target: new THREE.Vector3(), azimuth: 0.7, elevation: 0.6, height: 8 }),
    aspect: () => 1.5,
    thing: id => {
      const thing = things.get(id);
      return thing ? { item: thing.item, turn: thing.turn, footprint: { minX: -thing.half, maxX: thing.half, minZ: -thing.half, maxZ: thing.half } } : null;
    },
    mayCarry: () => carryAll,
    moveThing: (id, at) => told.moved(id, at),
    tipThing: () => undefined,
    // Nothing may stand left of `freeFrom`: the nearest spot is there.
    settle: (_id, at, turn, most) => {
      const to = { x: Math.max(freeFrom, at.x), z: at.z };
      if (!(to.x > 0.4 && to.x < 7.6 && to.z > 0.4 && to.z < 5.6) || to.x - at.x > most) return null;
      return { place: { ...to, turn }, at: to };
    },
    redrawThings: () => undefined,
    put: (id, place) => {
      told.put(id, place);
      Object.assign(things.get(id) ?? {}, place);
    },
    toggle: told.toggle,
    open: told.open,
    refuse: told.refuse,
    ended: told.ended,
  };
  roaming = new Roaming(host);
  let state: RoamState | null = null;
  roaming.onChange = next => { state = next; };
  let now = 100;
  roaming.nowOf = () => now;
  /** Draws frames for `seconds`, or until `until` holds. */
  const run = (seconds: number, until?: () => boolean) => {
    for (let t = 0; t < seconds; t += 1 / 30) {
      now += 1 / 30;
      roaming.step(now, 1 / 30);
      for (const figure of figures.values()) roaming.place(figure, now, 1 / 30);
      if (until?.()) return true;
    }
    return until === undefined;
  };
  return {
    roaming, told, things, figures, run, origin, extra,
    get now() { return now; },
    get state() { return state; },
    forbid: () => { carryAll = false; },
    keepFreeLeftOf: (x: number) => { freeFrom = x; },
  };
}

describe('the walk of the user', () => {
  let r: ReturnType<typeof room>;
  beforeEach(() => {
    r = room();
    expect(r.roaming.start(r.now)).toBe(true);
    r.run(1);
  });

  it('gets up beside the chair, walks with the keys and stops when they are let go of', () => {
    const before = r.roaming.sent();
    expect(before).toMatchObject({ x: 2.5, z: 5 });
    r.roaming.key('KeyW', true, r.now);
    r.run(0.8);
    const there = r.roaming.sent();
    expect(Math.hypot((there?.x ?? 0) - 2.5, (there?.z ?? 0) - 5)).toBeGreaterThan(0.8);
    r.roaming.releaseKeys();
    r.run(1);
    const stopped = r.roaming.sent();
    r.run(1);
    expect(r.roaming.sent()).toEqual(stopped);
    expect(r.roaming.moving).toBe(false);
  });

  it('goes to a chair that was clicked, sits down in it, and gets up again', () => {
    expect(r.roaming.use(`item.${CHAIR}`, r.now)).toBe(true);
    expect(r.run(8, () => r.state?.doing === 'sit')).toBe(true);
    r.run(1.5);
    expect(r.roaming.sent()).toMatchObject({ x: 5, doing: { kind: 'sit', target: `item.${CHAIR}` } });
    r.roaming.useNear(r.now);
    r.run(1.5);
    expect(r.roaming.sent()?.doing).toBeUndefined();
    expect(r.state?.near).toMatchObject({ target: `item.${CHAIR}`, kind: 'sit', carry: true });
  });

  it('switches a lamp once', () => {
    r.roaming.use(`item.${LAMP}`, r.now);
    r.run(8, () => r.told.toggle.mock.calls.length > 0);
    r.run(3);
    expect(r.told.toggle.mock.calls).toEqual([[LAMP]]);
  });

  it('carries a thing along and puts it down somewhere else, turned', () => {
    r.roaming.use(`item.${CHAIR}`, r.now, true);
    expect(r.run(8, () => r.roaming.carrying)).toBe(true);
    expect(r.roaming.sent()?.carry).toBe(CHAIR);
    expect(r.roaming.carried()).toEqual(new Set([CHAIR]));
    r.run(0.3);
    expect(r.state?.carrying).toEqual({ item: 'seating.armchair', fits: true, going: false });
    r.roaming.turnCarried(1, r.now);
    r.roaming.walkTo({ x: 4, z: 4 }, r.now);
    r.run(3);
    // In the figure's hands, off the floor.
    expect(r.told.moved.mock.calls[r.told.moved.mock.calls.length - 1][1].y).toBeGreaterThan(0.2);
    expect(r.roaming.putDown()).toBe(true);
    expect(r.told.put).toHaveBeenCalledTimes(1);
    const [id, place] = r.told.put.mock.calls[0];
    expect(id).toBe(CHAIR);
    expect(Math.hypot(place.x - 4, place.z - 4)).toBeLessThan(1.4);
    expect(r.roaming.sent()?.carry).toBeUndefined();
  });

  it('faces a chair it takes up, so the chair stays before it', () => {
    r.roaming.use(`item.${CHAIR}`, r.now, true);
    expect(r.run(8, () => r.roaming.carrying)).toBe(true);
    const at = r.roaming.sent();
    const toChair = Math.atan2(5 - (at?.x ?? 0), 2 - (at?.z ?? 0));
    expect(Math.cos((at?.heading ?? 0) - toChair)).toBeGreaterThan(0.95);
    const [, held] = r.told.moved.mock.calls[r.told.moved.mock.calls.length - 1] ?? [CHAIR, { x: 5, z: 2 }];
    expect(Math.hypot(held.x - 5, held.z - 2)).toBeLessThan(0.35);
  });

  it('steps up to the thing in reach before it takes it', () => {
    r.roaming.walkTo({ x: 5, z: 3.1 }, r.now);
    r.run(6);
    expect(r.state?.near).toMatchObject({ target: `item.${CHAIR}`, carry: true });
    expect(r.roaming.pickUp(r.now)).toBe(true);
    expect(r.run(3, () => r.roaming.carrying)).toBe(true);
  });

  it('takes a thing to the nearest spot with room for it, and puts it down there', () => {
    r.roaming.use(`item.${LAMP}`, r.now, true);
    r.run(8, () => r.roaming.carrying);
    r.keepFreeLeftOf(6);
    r.run(0.3);
    expect(r.state?.carrying).toMatchObject({ fits: false, going: false });
    expect(r.roaming.putDown()).toBe(true);
    expect(r.told.put).not.toHaveBeenCalled();
    r.run(0.1);
    expect(r.state?.carrying).toMatchObject({ going: true });
    expect(r.run(10, () => r.told.put.mock.calls.length > 0)).toBe(true);
    expect(r.told.put.mock.calls[0]).toEqual([LAMP, expect.objectContaining({ x: 6 })]);
    expect(r.roaming.carrying).toBe(false);
  });

  it('keeps what it carries when the user walks on instead, and says so when nothing has room', () => {
    r.roaming.use(`item.${LAMP}`, r.now, true);
    r.run(8, () => r.roaming.carrying);
    r.keepFreeLeftOf(6);
    r.run(0.3);
    r.roaming.putDown();
    r.roaming.key('KeyD', true, r.now);
    r.run(0.3);
    r.roaming.releaseKeys();
    r.run(4);
    expect(r.told.put).not.toHaveBeenCalled();
    r.keepFreeLeftOf(9);
    r.run(0.3);
    expect(r.roaming.putDown()).toBe(false);
    expect(r.told.refuse).toHaveBeenCalledWith('noPlace');
  });

  it('puts a thing back where it stood on Escape, then goes back to the desk', () => {
    r.roaming.use(`item.${CHAIR}`, r.now, true);
    r.run(8, () => r.roaming.carrying);
    r.roaming.back(r.now);
    expect(r.roaming.carrying).toBe(false);
    expect(r.told.put).not.toHaveBeenCalled();
    r.roaming.back(r.now);
    expect(r.told.ended).toHaveBeenCalledTimes(1);
    expect(r.roaming.sent()).toBeNull();
    // It walks home, and then the room has its figure back.
    expect(r.roaming.holds('me')).toBe(true);
    expect(r.run(20, () => !r.roaming.holds('me'))).toBe(true);
  });

  it('opens a whiteboard nobody can get to, and says so of anything else', () => {
    // Shut in by the walls of a corner on three sides and by a shelf on the fourth.
    const box = { x: 40, z: 40, turn: 0, minX: -0.7, maxX: 0.7, minZ: -0.2, maxZ: 0.2 };
    r.extra.push({ target: 'item.8', rule: WRITE_ON, box }, { target: 'item.9', rule: ruleOf('item', 'fun.arcade')!, box });
    expect(r.roaming.use('item.8', r.now)).toBe(true);
    expect(r.told.open).toHaveBeenCalledWith('item.8');
    expect(r.told.refuse).not.toHaveBeenCalled();
    expect(r.roaming.use('item.9', r.now)).toBe(false);
    expect(r.told.refuse).toHaveBeenCalledWith('blocked');
  });

  it('writes at a whiteboard while the page has it open', () => {
    r.extra.push({ target: 'item.7', rule: WRITE_ON, box: { x: 4, z: 3.5, turn: 0, minX: -0.7, maxX: 0.7, minZ: -0.2, maxZ: 0.2 } });
    r.roaming.use('item.7', r.now);
    expect(r.run(8, () => r.told.open.mock.calls.length > 0)).toBe(true);
    r.run(5);
    expect(r.told.open.mock.calls).toEqual([['item.7']]);
    expect(r.roaming.sent()?.doing).toEqual({ kind: 'write', target: 'item.7' });
    r.roaming.useNear(r.now);
    expect(r.roaming.sent()?.doing).toBeUndefined();
  });

  it('writes on the face of a whiteboard it is behind, or on the one asked for', () => {
    const box = { x: 4, z: 3.5, turn: 0, minX: -0.7, maxX: 0.7, minZ: -0.2, maxZ: 0.2 };
    r.extra.push({ target: 'item.7', rule: WRITE_SIDES, box });
    for (const side of ['back', 'front', 'back'] as const) {
      r.told.open.mockClear();
      expect(r.roaming.use('item.7', r.now, false, side)).toBe(true);
      expect(r.run(12, () => r.told.open.mock.calls.length > 0)).toBe(true);
      expect(r.told.open.mock.calls).toEqual([['item.7', side]]);
      r.run(1);
      const at = r.roaming.sent();
      expect(Math.sign((at?.z ?? 0) - box.z)).toBe(side === 'front' ? 1 : -1);
      // It looks at the board: the front from +z, so towards -z, and the back the other way about.
      expect(Math.sign(Math.cos(at?.heading ?? 0))).toBe(side === 'front' ? -1 : 1);
    }
    // With no face asked for, the one it stands before.
    r.roaming.useNear(r.now);
    r.told.open.mockClear();
    r.roaming.useNear(r.now);
    expect(r.run(8, () => r.told.open.mock.calls.length > 0)).toBe(true);
    expect(r.told.open.mock.calls).toEqual([['item.7', 'back']]);
  });

  it('takes up nothing the user may not carry', () => {
    r.forbid();
    expect(r.roaming.pickUp(r.now, CHAIR)).toBe(false);
  });

  it('says so when there is no way', () => {
    r.things.set(9, { item: 'furniture.bookcase', x: 4, z: 1, turn: 0, half: 0 });
    for (let i = 0; i < 4; i += 1) r.things.set(20 + i, { item: 'greenery.ficus', x: 5 + (i % 2 ? 0.75 : -0.75) * (i < 2 ? 1 : 0), z: 2 + (i >= 2 ? (i === 2 ? 0.75 : -0.75) : 0), turn: 0, half: 0.45 });
    expect(r.roaming.use(`item.${CHAIR}`, r.now)).toBe(false);
    expect(r.told.refuse).toHaveBeenCalled();
  });

  it('goes home by itself when the user is long gone', () => {
    r.roaming.step(r.now + 601, 1 / 30);
    expect(r.told.ended).toHaveBeenCalled();
  });
});

describe('the walks of the others', () => {
  it('follow what the server passes on, things in hand included, and end at their desks', () => {
    const r = room();
    const at = (x: number, ms: number, more = {}) => ({ id: 'can', x, z: 4, heading: Math.PI / 2, at: ms, ...more });
    const began = Date.now();
    vi.useFakeTimers({ now: began, toFake: ['Date'] });
    try {
      const tell = (roamers: ReturnType<typeof at>[]) => r.roaming.setRoamers(roamers, Date.now());
      for (let i = 0; i < 30; i += 1) {
        tell([at(2 + i * 0.1, Date.now(), i > 10 ? { carry: LAMP } : {})]);
        vi.setSystemTime(Date.now() + 100);
        r.run(0.1);
      }
      expect(r.roaming.holds('can')).toBe(true);
      const { pose } = (r.figures.get('can') as RoamFigure).follower;
      expect(pose.x - r.origin.x).toBeGreaterThan(4);
      expect(pose.x - r.origin.x).toBeLessThan(4.91);
      expect(r.roaming.carried()).toEqual(new Set([LAMP]));
      expect(r.told.moved).toHaveBeenCalledWith(LAMP, expect.objectContaining({ y: expect.any(Number) }));
      tell([]);
      expect(r.run(20, () => !r.roaming.holds('can'))).toBe(true);
      expect(r.told.put).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it('leave a thing on the floor as soon as they let go of it, when its new place came before', () => {
    const r = room();
    const began = Date.now();
    vi.useFakeTimers({ now: began, toFake: ['Date'] });
    try {
      const go = (seconds: number, carry?: number) => {
        for (let t = 0; t < seconds; t += 0.1) {
          r.roaming.setRoamers([{ id: 'can', x: 2, z: 4, heading: 0, at: Date.now(), ...(carry ? { carry } : {}) }], Date.now());
          vi.setSystemTime(Date.now() + 100);
          r.run(0.1);
        }
      };
      go(1, LAMP);
      expect(r.roaming.carried()).toEqual(new Set([LAMP]));
      // The office server says the place at once, the figure is drawn a moment late.
      r.roaming.thingPlaced(LAMP);
      expect(r.roaming.carried()).toEqual(new Set([LAMP]));
      go(1);
      expect(r.roaming.carried()).toEqual(new Set());
      // Without a word of it yet, it waits where they let go of it.
      go(1, LAMP);
      go(1);
      expect(r.roaming.carried()).toEqual(new Set([LAMP]));
      go(2);
      expect(r.roaming.carried()).toEqual(new Set());
    } finally {
      vi.useRealTimers();
    }
  });
});

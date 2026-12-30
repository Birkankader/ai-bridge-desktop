import { describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';
import { actOf, actSpot, lookOfAct } from '../room/acts';
import { bowlOf, bowlSpot, levelAt, matSpot, readBowls } from '../room/bowls';
import { buildBowls, buildCat } from '../room/catFigure';
import { catBowlSpot, CatPair, catPose, CATS, catSlot, catSpots, catStop, NATURES, PASS_ROOM, REST_ROOM, type CatId, type CatStop, type Filling } from '../room/cats';
import { coverOf, fitsOffice, officeFloorOf } from '../room/officeFloor';
import { layoutFor, SIDE_DEPTH } from '../room/layout';
import { windowsOf } from '../room/lounge';
import { Geometries, Materials } from '../room/materials';
import { floorPlan, homeOf, isClear, type Point } from '../room/wander';
import { roomMenuEntries } from '../RoomMenu';

function room(people: number) {
  const layout = layoutFor(people);
  const { minX, maxX, minZ, maxZ } = layout.bounds;
  const plan = floorPlan(layout, { minX: minX - 1.6, maxX: maxX + 1.6, minZ: minZ - 1.7, maxZ: maxZ + 1.1 });
  const homes = layout.seats.map(seat => homeOf(seat, seat.deskZ + seat.side * (SIDE_DEPTH + 0.34), plan));
  const mat = matSpot(plan);
  const spots = catSpots(plan, homes.map(home => ({ ...home.chair, rung: home.rung })), windowsOf(plan.floor, false).map(pane => pane.x), [], mat);
  const stopsOf = (cat: CatId, empty = false) => {
    const kept = new Map<number, CatStop | null>();
    return (slot: number) => {
      if (!kept.has(slot)) kept.set(slot, catStop(cat, plan, spots, mat, () => empty, slot));
      return kept.get(slot) ?? null;
    };
  };
  const pairOf = (empty = false) => new CatPair({ plan, mat, spots, covers: [] }, () => empty);
  return { plan, homes, spots, mat, stopsOf, pairOf };
}

/** 9:00 on a Tuesday, in seconds. */
const NOW = 1_797_314_400;
const FOOD = { id: 'food', lasts: 14_400, at: NOW * 1000, by: 'ayse' };

describe('the bowls', () => {
  it('are read as the office server sends them, and absent from a server without them', () => {
    expect(readBowls(undefined)).toBeNull();
    expect(readBowls(null)).toBeNull();
    expect(readBowls([FOOD])).toBeNull();
    expect(readBowls([FOOD, { id: 'water', lasts: 18_000 }])).toEqual({ food: FOOD, water: { id: 'water', lasts: 18_000, at: null, by: null } });
  });

  it('empty evenly from the moment they were filled', () => {
    expect(levelAt(null, 100, NOW)).toBe(0);
    expect(levelAt(NOW * 1000, 100, NOW)).toBe(1);
    expect(levelAt(NOW * 1000, 100, NOW + 25)).toBeCloseTo(0.75);
    expect(levelAt(NOW * 1000, 100, NOW + 500)).toBe(0);
  });

  it('stand by the back wall off the walkways, and beside what stood there before them', () => {
    for (const people of [1, 6, 20]) {
      const { plan, mat } = room(people);
      expect(mat.x).toBeGreaterThan(plan.dock.x + 0.5);
      expect(mat.z).toBeLessThan(plan.rungs[0] - 0.5);
      const floor = officeFloorOf(plan);
      const place = { x: mat.x - plan.floor.minX, z: 0.4, turn: 0, floor: 'office' as const };
      expect(fitsOffice(floor, place, { minX: -0.2, maxX: 0.2, minZ: -0.2, maxZ: 0.2 })).toBe(false);
    }
    const { plan, mat } = room(12);
    const cover = coverOf({ x: mat.x, z: plan.floor.minZ + 0.3, turn: 0 }, { minX: -0.4, maxX: 0.4, minZ: -0.2, maxZ: 0.2 });
    expect(matSpot(plan, [cover]).x).toBeGreaterThan(cover.maxX + 0.4);
  });

  it('are filled standing before them, the water from the can', () => {
    const { plan, homes, mat } = room(6);
    expect(actOf('bowl.food')).toBe('fill');
    expect(actOf('bowl.milk')).toBeNull();
    expect(bowlOf('bowl.water')).toBe('water');
    const targets = { windows: [], plants: new Map(), mat };
    const spot = actSpot(plan, homes[3], 'fill', 'bowl.water', targets);
    const stand = spot?.path[spot.path.length - 1];
    expect(stand?.x).toBeCloseTo(bowlSpot(mat, 'water').x - 0.2);
    expect(stand?.z).toBeLessThan(plan.rungs[0]);
    expect(spot?.face).toBe(Math.PI);
    expect(actSpot(plan, homes[3], 'fill', 'bowl.water', { ...targets, mat: null })).toBeNull();
    expect(lookOfAct('fill', 'bowl.water')).toBe('water');
    expect(lookOfAct('fill', 'bowl.food')).toBe('fill');
  });

  it('offer being filled, and say how full they are and who filled them', () => {
    const onAct = vi.fn();
    const t = (key: string, options?: Record<string, unknown>) => (options ? `${key} ${JSON.stringify(options)}` : key);
    const menu = (level: number, blocked: string | null = null) => roomMenuEntries(
      { target: 'bowl.food', act: 'fill', thing: null, x: 0, y: 0 }, 'can', null, blocked, t,
      { onAct, onMove: vi.fn(), onPutAway: vi.fn() }, null, null, null, null, null,
      { levelOf: () => level, filledBy: () => 'Ayşe', locale: 'en' },
    ) as { id: string; caption?: string; disabled?: boolean; title?: string; onSelect?: () => void }[];
    const [caption, fill] = menu(0.4);
    expect(caption.caption).toBe('cats.food · cats.full {"percent":"40%"} · cats.by {"name":"Ayşe"}');
    fill.onSelect?.();
    expect(onAct).toHaveBeenCalledWith('fill', 'bowl.food');
    expect(menu(0)[0].caption).toContain('cats.empty');
    expect(menu(0.99)[1]).toMatchObject({ disabled: true, title: 'cats.enough' });
    expect(menu(0, 'away')[1]).toMatchObject({ disabled: true, title: 'away' });
  });
});

describe('the cats', () => {
  it('settle only where nothing stands', () => {
    for (const people of [1, 6, 20]) {
      const { plan, spots } = room(people);
      expect(spots.length).toBeGreaterThan(3);
      for (const spot of spots) expect(isClear(plan, spot.at, 0.2)).toBe(true);
    }
  });

  it('move without a jump, and the ginger one far more than the black one', () => {
    const { plan, mat, stopsOf } = room(8);
    const walked: Record<string, number> = {};
    for (const cat of CATS) {
      const stops = stopsOf(cat);
      let last: Point | null = null;
      walked[cat] = 0;
      for (let t = NOW; t < NOW + 1200; t += 0.25) {
        const pose = catPose(cat, plan, mat, stops, [], t);
        expect(pose).not.toBeNull();
        if (last && pose) {
          const step = Math.hypot(pose.x - last.x, pose.z - last.z);
          expect(step).toBeLessThan(1.2);
          walked[cat] += step;
        }
        last = pose;
      }
    }
    expect(walked.ginger).toBeGreaterThan(walked.black * 3);
    expect(walked.black).toBeGreaterThan(1);
  });

  it('come to a bowl soon after it is filled, eat, and go on without a jump', () => {
    const { plan, mat, stopsOf } = room(8);
    for (const cat of CATS) for (const shift of [0, 7, 40, 95, 151]) for (const second of [null, 9, 45]) {
      const stops = stopsOf(cat);
      const fillings: Filling[] = [{ bowl: 'food', at: NOW + shift }, ...(second === null ? [] : [{ bowl: 'water' as const, at: NOW + shift + second }])];
      let last: Point | null = null;
      const ate = new Set<string>();
      for (let t = NOW; t < NOW + shift + 1500; t += 0.25) {
        const pose = catPose(cat, plan, mat, stops, fillings.filter(filling => filling.at <= t), t);
        if (last && pose) expect(Math.hypot(pose.x - last.x, pose.z - last.z)).toBeLessThan(1.2);
        last = pose;
        if (t < NOW + shift + 130 && pose?.doing === 'eat' && t > NOW + shift) ate.add(pose.bowl ?? '');
      }
      expect(ate.has('food')).toBe(true);
      if (second !== null) expect(ate.has('water')).toBe(true);
    }
  });

  it('ask at an empty bowl, and sleep or play elsewhere', () => {
    const { plan, mat, stopsOf } = room(6);
    for (const cat of CATS) {
      const seen = new Set<string>();
      const stops = stopsOf(cat, true);
      const { slot } = NATURES[cat];
      for (let t = NOW; t < NOW + slot * 12; t += 1) seen.add(catPose(cat, plan, mat, stops, [], t)?.doing ?? '');
      expect(seen.has('beg')).toBe(true);
      expect(seen.has('eat')).toBe(false);
      expect(seen.has(cat === 'black' ? 'sleep' : 'play')).toBe(true);
      expect(seen.has(cat === 'black' ? 'play' : 'sleep')).toBe(false);
    }
    // Without an office server that keeps bowls there is nothing to ask at.
    const stop = catStop('ginger', plan, [], null, () => true, catSlot('ginger', NOW));
    expect(stop).toBeNull();
  });

  it.each([1, 4, 8, 20])('never sit on each other or walk through each other, in an office of %i', people => {
    for (const bowls of ['full', 'empty', 'filled'] as const) {
      const pair = room(people).pairOf(bowls === 'empty');
      const last = new Map<CatId, Point>();
      let together = 0;
      for (let t = NOW; t < NOW + 7200; t += 0.25) {
        // Both bowls filled one after the other, and again before the cats are done with the last time.
        const round = bowls === 'filled' ? Math.floor((t - NOW) / 613) * 613 + NOW : null;
        const fillings: Filling[] = round === null ? [] : [{ bowl: 'food', at: round }, ...(t >= round + 9 ? [{ bowl: 'water' as const, at: round + 9 }] : [])];
        const ginger = pair.pose('ginger', fillings, t);
        const black = pair.pose('black', fillings, t);
        if (!ginger || !black) throw new Error('a cat has nowhere to be');
        const apart = Math.hypot(ginger.x - black.x, ginger.z - black.z);
        const when = `${bowls}, ${t - NOW} s: ${ginger.doing} and ${black.doing}`;
        const resting = ginger.pace === 0 && black.pace === 0 && !(ginger.bowl && black.bowl);
        if (apart < (resting ? REST_ROOM : PASS_ROOM) - 0.03) expect(apart, when).toBeGreaterThan(REST_ROOM);
        if (ginger.doing === 'eat' && black.doing === 'eat' && ginger.bowl === black.bowl) together += 1;
        for (const [cat, pose] of [['ginger', ginger], ['black', black]] as const) {
          const before = last.get(cat);
          if (before && Math.hypot(pose.x - before.x, pose.z - before.z) > 1.2) expect(when).toBe('without a jump');
          last.set(cat, pose);
        }
      }
      // Neither waits for the other to finish: they eat from one bowl side by side.
      if (bowls === 'filled') expect(together).toBeGreaterThan(40);
    }
  });

  it('leave each other a place of its own at every bowl, and rest away from the bowls', () => {
    const { plan, mat, spots } = room(8);
    const places = CATS.map(cat => (['food', 'water'] as const).map(bowl => catBowlSpot(plan, mat, bowl, NATURES[cat].side).at));
    for (const a of places[0]) for (const b of places[1]) expect(Math.hypot(a.x - b.x, a.z - b.z)).toBeGreaterThanOrEqual(PASS_ROOM);
    for (const place of places.flat()) for (const { at } of spots) expect(Math.hypot(at.x - place.x, at.z - place.z)).toBeGreaterThanOrEqual(REST_ROOM);
  });

  it('are built standing on the floor, and take each of their poses', () => {
    const materials = new Materials();
    const geometries = new Geometries();
    for (const cat of CATS) {
      const figure = buildCat(cat, materials, geometries);
      for (const doing of ['walk', 'sit', 'groom', 'play', 'lie', 'sleep', 'eat', 'beg'] as const) {
        for (let i = 0; i < 60; i += 1) figure.update({ x: 0, z: 0, heading: 0, doing, pace: 1, gone: i * 0.05, since: NOW }, NOW + i / 30, 1 / 30, false);
        figure.root.updateMatrixWorld(true);
        const box = new THREE.Box3().setFromObject(figure.root);
        expect(box.min.y, `${cat} ${doing}`).toBeGreaterThan(-0.045);
        expect(box.min.y, `${cat} ${doing}`).toBeLessThan(0.05);
        expect(box.max.y).toBeLessThan(0.75);
      }
    }
    const bowls = buildBowls(false, materials, geometries);
    bowls.fill('food', 0);
    bowls.fill('water', 0.5);
    const inside = (id: 'food' | 'water') => bowls.parts[id].children[bowls.parts[id].children.length - 1].visible;
    expect([inside('food'), inside('water')]).toEqual([false, true]);
  });
});

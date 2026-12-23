import { describe, expect, it } from 'vitest';
import { layoutFor, SIDE_DEPTH, type Layout } from '../room/layout';
import { windowsOf } from '../room/lounge';
import { visitArrival, VISIT_SLOT, visitorLook, visitorPose, visitSpot, visitSpots, visitStop, visitTalks, visitWay, visitWord } from '../room/visitor';
import { floorPlan, homeOf, isClear, WALK_SPEED, type Bounds } from '../room/wander';
import { SANTA_HAT, SANTA_SUIT } from '../room/wear';

function floorOf(layout: Layout): Bounds {
  const { minX, maxX, minZ, maxZ } = layout.bounds;
  return { minX: minX - 1.6, maxX: maxX + 1.6, minZ: minZ - 1.7, maxZ: maxZ + 1.1 };
}

const CHAIR = SIDE_DEPTH + 0.34;

function room(people: number) {
  const layout = layoutFor(people);
  const plan = floorPlan(layout, floorOf(layout));
  const homes = layout.seats.map(seat => homeOf(seat, seat.deskZ + seat.side * CHAIR, plan));
  const ids = homes.map((_, index) => `p${index}`);
  const spots = visitSpots(plan, homes, windowsOf(plan.floor, false).map(pane => pane.x), ids);
  return { plan, homes, spots, ids };
}

/** 9:00 on a Tuesday, in seconds. */
const SINCE = 1_797_314_400;

describe('the office’s visitor', () => {
  it('stops behind every chair, at the cooler and the shelf, and under the windows', () => {
    const { plan, homes, spots } = room(6);
    for (const home of homes) {
      expect(spots.some(spot => spot.x === home.chair.x && spot.z === plan.rungs[home.rung])).toBe(true);
    }
    for (const sight of plan.sights) expect(spots.some(spot => spot.x === sight.x && spot.z === sight.z)).toBe(true);
    expect(spots.some(spot => spot.face === Math.PI && spot.z === plan.rungs[0])).toBe(true);
  });

  it('never stops at the same spot twice in a row', () => {
    const { spots } = room(4);
    for (let slot = 1; slot < 200; slot += 1) expect(visitSpot(spots, SINCE, slot)).not.toBe(visitSpot(spots, SINCE, slot - 1));
    expect(visitSpot([], SINCE, 3)).toBeNull();
  });

  it('walks only on the walkways, never through a desk or a wall', () => {
    for (const people of [1, 5, 12]) {
      const { plan, spots } = room(people);
      for (let t = SINCE; t < SINCE + 30 * VISIT_SLOT; t += 0.5) {
        const pose = visitorPose(plan, spots, SINCE, t)!;
        expect(isClear(plan, pose, 0.15), `${people} at ${t - SINCE}`).toBe(true);
        const onRung = plan.rungs.some(z => Math.abs(pose.z - z) < 1e-6);
        const onRail = [plan.left, plan.right].some(x => Math.abs(pose.x - x) < 1e-6);
        expect(onRung || onRail, `${people} at ${t - SINCE}: ${pose.x}, ${pose.z}`).toBe(true);
      }
    }
  });

  it('moves smoothly, no faster than a brisk walk, and stands still at a spot', () => {
    const { plan, spots } = room(8);
    let last = visitorPose(plan, spots, SINCE, SINCE)!;
    let stood = 0;
    for (let t = SINCE + 0.1; t < SINCE + 20 * VISIT_SLOT; t += 0.1) {
      const pose = visitorPose(plan, spots, SINCE, t)!;
      const moved = Math.hypot(pose.x - last.x, pose.z - last.z);
      expect(moved, `${t - SINCE}`).toBeLessThan(Math.max(WALK_SPEED, 1.5) * 0.1 + 1e-6);
      if (pose.walk === 0) stood += 1;
      last = pose;
    }
    // At least the linger of every stop is spent standing.
    expect(stood).toBeGreaterThan(20 * 10 * 9);
  });

  it('is at the same place at the same moment on every computer', () => {
    const a = room(6);
    const b = room(6);
    for (const t of [SINCE, SINCE + 17.3, SINCE + 600, SINCE + 3600 * 5]) {
      expect(visitorPose(a.plan, a.spots, SINCE, t)).toEqual(visitorPose(b.plan, b.spots, SINCE, t));
    }
    expect(visitorPose(a.plan, [], SINCE, SINCE + 5)).toBeNull();
  });

  it('stops behind the chairs of the people at their desks two times of three, and talks to them', () => {
    const { spots, ids } = room(6);
    const present = new Set([ids[0], ids[2], ids[3]]);
    let atChair = 0;
    let last = visitStop(spots, present, SINCE, 0);
    for (let slot = 0; slot < 300; slot += 1) {
      const stop = visitStop(spots, present, SINCE, slot);
      expect(stop).not.toBeNull();
      if (slot > 0) expect(stop).not.toBe(last);
      last = stop;
      if (stop?.person !== undefined) {
        expect(present.has(stop.person)).toBe(true);
        atChair += 1;
      }
      expect(visitStop(spots, present, SINCE, slot)).toBe(stop);
    }
    expect(atChair).toBe(200);
    // Nobody at a desk: never behind an empty chair. One person: every other stop, never twice running.
    for (let slot = 0; slot < 50; slot += 1) expect(visitStop(spots, new Set(), SINCE, slot)?.person).toBeUndefined();
    const alone = new Set([ids[1]]);
    for (let slot = 0; slot < 50; slot += 1) expect(visitStop(spots, alone, SINCE, slot)?.person).toBe(slot % 2 === 0 ? ids[1] : undefined);
    expect(visitStop([], present, SINCE, 1)).toBeNull();
  });

  it('says the same words at the same stop on every computer, and reaches the stop when the pose does', () => {
    const words = Array.from({ length: 200 }, (_, slot) => visitWord(SINCE, slot, 12));
    expect(words).toEqual(Array.from({ length: 200 }, (_, slot) => visitWord(SINCE, slot, 12)));
    expect(words.every(word => Number.isInteger(word) && word >= 0 && word < 12)).toBe(true);
    expect(new Set(words).size).toBeGreaterThan(6);
    expect(visitWord(SINCE, 3, 0)).toBe(0);

    const { plan, spots, ids } = room(6);
    const present = new Set(ids);
    const stopOf = (slot: number) => visitStop(spots, present, SINCE, slot);
    for (let slot = 1; slot < 40; slot += 1) {
      const arrival = visitArrival(plan, stopOf, SINCE, slot);
      const spot = stopOf(slot);
      expect(arrival).not.toBeNull();
      expect(arrival!).toBeGreaterThanOrEqual(SINCE + slot * VISIT_SLOT);
      expect(arrival!).toBeLessThan(SINCE + (slot + 1) * VISIT_SLOT);
      const pose = visitorPose(plan, stopOf, SINCE, arrival! + 0.01);
      expect(pose?.x).toBeCloseTo(spot!.x, 6);
      expect(pose?.z).toBeCloseTo(spot!.z, 6);
      expect(pose?.walk).toBe(0);
    }
    expect(visitArrival(plan, [], SINCE, 2)).toBeNull();
  });

  it('speaks as often as the admin set, behind a chair every time, and to everyone in turn', () => {
    const { spots, ids } = room(6);
    for (const people of [ids, ids.slice(0, 2), ids.slice(0, 1)]) {
      const present = new Set(people);
      for (const minutes of [2, 3, 4, 5, 7, 10, 30, 60]) {
        const stops = Math.floor((9 * 3600) / VISIT_SLOT);
        const talks = Array.from({ length: stops }, (_, slot) => slot).filter(slot => visitTalks(slot, minutes, present.size));
        const name = `${people.length} people, ${minutes} minutes`;
        // Once a stretch: nine hours of them, give or take the last one.
        expect(Math.abs(talks.length - (9 * 60) / minutes), name).toBeLessThanOrEqual(1);
        const heard = new Set(talks.map(slot => visitStop(spots, present, SINCE, slot)?.person));
        expect(heard.has(undefined), name).toBe(false);
        if (minutes <= 10) expect(heard.size, name).toBe(people.length);
      }
    }
  });

  it('speaks at every desk at one minute, and never at none or in an empty office', () => {
    const slots = Array.from({ length: 90 }, (_, slot) => slot);
    expect(slots.every(slot => visitTalks(slot, 1, 4))).toBe(true);
    expect(slots.some(slot => visitTalks(slot, 0, 4))).toBe(false);
    expect(slots.some(slot => visitTalks(slot, 5, 0))).toBe(false);
  });

  it('goes from one spot to another along the walkways', () => {
    const { plan, spots } = room(6);
    for (const from of spots) {
      for (const to of spots) {
        const way = visitWay(plan, from, to);
        expect(way[0]).toEqual({ x: from.x, z: from.z });
        expect(way[way.length - 1]).toEqual({ x: to.x, z: to.z });
        // Every leg goes straight along x or along z.
        for (let i = 0; i + 1 < way.length; i += 1) {
          expect(Math.abs(way[i].x - way[i + 1].x) < 1e-9 || Math.abs(way[i].z - way[i + 1].z) < 1e-9).toBe(true);
        }
      }
    }
  });

  it('wears a shirt and trousers, and a Santa Claus suit at New Year', () => {
    const everyday = visitorLook(false);
    expect(everyday.body).toBe('man');
    expect(everyday.wear).toEqual({ top: 'top.dressshirt' });
    const newYear = visitorLook(true);
    expect(newYear.wear).toEqual({ top: SANTA_SUIT, hat: SANTA_HAT });
    expect(newYear.beard).toBe('full');
  });
});

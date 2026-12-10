import { describe, expect, it } from 'vitest';
import {
  ACT_DELAY,
  ACT_GAP,
  ACT_SECONDS,
  actOf,
  actPhase,
  actSpot,
  actStart,
  actWalk,
  followAct,
  isActKind,
  readInteraction,
  type ActKind,
  type ActTargets,
} from '../room/acts';
import { layoutFor, SIDE_DEPTH, type Layout } from '../room/layout';
import { loungeBounds, loungePoint, windowsOf } from '../room/lounge';
import { createFollower, floorPlan, homeOf, isClear, poseAt, type FloorPlan, type Home, type Walk } from '../room/wander';

/** The room inside its walls, as OfficeScene's floorBounds makes it. */
function floorOf(layout: Layout) {
  const { minX, maxX, minZ, maxZ } = layout.bounds;
  return { minX: minX - 1.6, maxX: maxX + 1.6, minZ: minZ - 1.7, maxZ: maxZ + 1.1 };
}

/** Where OfficeScene puts the chair: half the desk to the seat's group, then the sitter's offset. */
const CHAIR = SIDE_DEPTH + 0.34;

function room(people: number): { plan: FloorPlan; homes: Home[] } {
  const layout = layoutFor(people);
  const plan = floorPlan(layout, floorOf(layout));
  const homes = layout.seats.map(seat => homeOf(seat, seat.deskZ + seat.side * CHAIR, plan));
  return { plan, homes };
}

/** The targets of a room, with a plant in the lounge (id 7) when the lounge is drawn. */
function targetsOf(plan: FloorPlan, lounge: boolean): ActTargets {
  const plants = new Map(lounge ? [[7, loungePoint(plan.floor, { x: 3, z: 3 })]] : []);
  return { windows: windowsOf(plan.floor, lounge), plants };
}

function stayOf(walk: Walk) {
  const stay = walk.segments.find(segment => segment.kind === 'stay');
  if (!stay) throw new Error('no stay');
  return stay;
}

function close(a: number, b: number, eps = 1e-6): boolean {
  return Math.abs(a - b) < eps;
}

describe('what is done where', () => {
  it('watches out of windows, drinks at the cooler and waters the plants', () => {
    expect(actOf('window.0')).toBe('watch');
    expect(actOf('window.12')).toBe('watch');
    expect(actOf('cooler')).toBe('drink');
    expect(actOf('plant.back')).toBe('water');
    expect(actOf('plant.front')).toBe('water');
    expect(actOf('item.3')).toBe('water');
    for (const target of ['window', 'window.x', 'door', 'item.', 'plant.side', 'cooler.0', '']) expect(actOf(target), target).toBeNull();
    expect(isActKind('watch')).toBe(true);
    expect(isActKind('dance')).toBe(false);
  });

  it('reads an interaction as the office server sends it, and nothing else', () => {
    const sent = { id: 4, user: 'ada', kind: 'drink', target: 'cooler', at: 1_000 };
    expect(readInteraction(sent)).toEqual(sent);
    expect(readInteraction({ ...sent, text: 'hi', extra: 1 })).toEqual(sent);
    expect(readInteraction({ ...sent, at: Number.NaN })).toBeNull();
    expect(readInteraction({ ...sent, id: '4' })).toBeNull();
    expect(readInteraction({ id: 4, user: 'ada', kind: 'drink', at: 1 })).toBeNull();
    expect(readInteraction(null)).toBeNull();
  });
});

describe('the walk of a thing done', () => {
  const START = 5_000;

  for (const people of [1, 4, 9, 20]) {
    it(`goes from every chair to every target and back, in a room of ${people}`, () => {
      const { plan, homes } = room(people);
      for (const lounge of [false, true]) {
        const targets = targetsOf(plan, lounge);
        const list: [ActKind, string][] = [
          ...targets.windows.map((_, i) => ['watch', `window.${i}`] as [ActKind, string]),
          ['drink', 'cooler'],
          ['water', 'plant.back'],
          ['water', 'plant.front'],
          ...(lounge ? [['water', 'item.7'] as [ActKind, string]] : []),
        ];
        for (const home of homes) {
          for (const [kind, target] of list) {
            const label = `${people} ${lounge} ${target}`;
            const walk = actWalk(plan, home, kind, target, targets, START, 'k');
            if (target === 'cooler' && walk === null) continue;
            expect(walk, label).not.toBeNull();
            const stay = stayOf(walk!);
            expect(stay.t1 - stay.t0, label).toBeCloseTo(ACT_SECONDS[kind], 6);
            expect(walk!.start, label).toBe(START);
            // Up from the chair first and back down into it last.
            expect(walk!.segments[0].kind, label).toBe('rise');
            expect(walk!.segments[walk!.segments.length - 1].kind, label).toBe('sit');
            const seated = poseAt(walk!, home, walk!.end + 1);
            expect(seated.stand, label).toBe(0);
            expect(close(seated.x, home.chair.x) && close(seated.z, home.chair.z), label).toBe(true);
            // Inside the desks' floor every step is clear of desks and furniture.
            const inLounge = loungeBounds(plan.floor);
            for (const point of walk!.path) {
              if (point.x > inLounge.minX + 1e-6) continue;
              expect(isClear(plan, point), `${label} ${point.x},${point.z}`).toBe(true);
            }
          }
        }
      }
    });
  }

  it('looks out of a desk window from the back walkway, in front of it', () => {
    const { plan, homes } = room(4);
    const targets = targetsOf(plan, false);
    const pane = targets.windows[0];
    const walk = actWalk(plan, homes[0], 'watch', 'window.0', targets, 0, 'k')!;
    const stay = stayOf(walk);
    const pose = poseAt(walk, homes[0], (stay.t0 + stay.t1) / 2);
    expect(pose.x).toBeCloseTo(pane.x, 6);
    expect(pose.z).toBeCloseTo(plan.rungs[0], 6);
    expect(Math.abs(pose.heading)).toBeCloseTo(Math.PI, 6);
    expect(pose.stand).toBe(1);
  });

  it('walks into the lounge to its window and to a plant there, facing it', () => {
    const { plan, homes } = room(4);
    const targets = targetsOf(plan, true);
    const lounge = loungeBounds(plan.floor);
    const loungeWindow = targets.windows.length - 1;
    expect(targets.windows[loungeWindow].lounge).toBe(true);
    for (const [kind, target] of [['watch', `window.${loungeWindow}`], ['water', 'item.7']] as [ActKind, string][]) {
      const walk = actWalk(plan, homes[0], kind, target, targets, 0, 'k')!;
      const stay = stayOf(walk);
      const pose = poseAt(walk, homes[0], (stay.t0 + stay.t1) / 2);
      expect(pose.x, target).toBeGreaterThan(lounge.minX);
      expect(pose.x, target).toBeLessThan(lounge.maxX);
      expect(pose.z, target).toBeGreaterThan(lounge.minZ);
      expect(pose.z, target).toBeLessThan(lounge.maxZ);
    }
    const plant = targets.plants.get(7)!;
    const walk = actWalk(plan, homes[0], 'water', 'item.7', targets, 0, 'k')!;
    const stay = stayOf(walk);
    const pose = poseAt(walk, homes[0], (stay.t0 + stay.t1) / 2);
    expect(Math.sin(pose.heading)).toBeCloseTo((plant.x - pose.x) / Math.hypot(plant.x - pose.x, plant.z - pose.z), 6);
  });

  it('builds nothing for a target the room does not have, or the wrong thing to do there', () => {
    const { plan, homes } = room(4);
    const targets = targetsOf(plan, false);
    expect(actSpot(plan, homes[0], 'drink', 'window.0', targets)).toBeNull();
    expect(actSpot(plan, homes[0], 'watch', `window.${targets.windows.length}`, targets)).toBeNull();
    expect(actSpot(plan, homes[0], 'water', 'item.7', targets)).toBeNull();
  });

  it('keeps off the things in the lounge, at a window or a plant and on the way there', () => {
    const { plan, homes } = room(4);
    const base = targetsOf(plan, true);
    const loungeWindow = base.windows.length - 1;
    const pane = base.windows[loungeWindow];
    const plant = base.plants.get(7)!;
    // A sofa right under the lounge's window, a bookcase between the walkway and the plant, and the plant itself.
    const sofa = { minX: pane.x - 1, maxX: pane.x + 1, minZ: plan.floor.minZ + 0.6, maxZ: plan.floor.minZ + 1.5 };
    const shelf = { minX: plant.x - 2, maxX: plant.x - 1.4, minZ: plant.z - 0.5, maxZ: plant.z + 0.5 };
    const own = { minX: plant.x - 0.6, maxX: plant.x + 0.6, minZ: plant.z - 0.6, maxZ: plant.z + 0.6 };
    const targets: ActTargets = { ...base, blocks: new Map([[1, sofa], [2, shelf], [7, own]]) };
    const hits = (block: typeof sofa, a: { x: number; z: number }, b: { x: number; z: number }) =>
      block.minX < Math.max(a.x, b.x) + 0.29 && block.maxX > Math.min(a.x, b.x) - 0.29
      && block.minZ < Math.max(a.z, b.z) + 0.29 && block.maxZ > Math.min(a.z, b.z) - 0.29;
    for (const [kind, target, block] of [['watch', `window.${loungeWindow}`, sofa], ['water', 'item.7', shelf]] as const) {
      const spot = actSpot(plan, homes[0], kind, target, targets)!;
      const stand = spot.path[spot.path.length - 1];
      expect(hits(block, stand, stand), target).toBe(false);
      for (let i = 1; i < spot.path.length; i += 1) {
        expect(hits(block, spot.path[i - 1], spot.path[i]), `${target} leg ${i}`).toBe(false);
      }
    }
    // The window is looked out of from in front of the sofa, still facing it.
    const watching = actSpot(plan, homes[0], 'watch', `window.${loungeWindow}`, targets)!;
    expect(watching.path[watching.path.length - 1].z).toBeGreaterThan(sofa.maxZ);
    expect(watching.face).toBe(Math.PI);
    // With nothing in the way the stands are where they were, and a plant is never in its own way.
    const clear: ActTargets = { ...base, blocks: new Map([[7, own]]) };
    expect(actSpot(plan, homes[0], 'water', 'item.7', clear)).toEqual(actSpot(plan, homes[0], 'water', 'item.7', base));
    expect(actSpot(plan, homes[0], 'watch', `window.${loungeWindow}`, { ...base, blocks: new Map() }))
      .toEqual(actSpot(plan, homes[0], 'watch', `window.${loungeWindow}`, base));
  });

  it('is the same walk on every computer', () => {
    const { plan, homes } = room(9);
    const a = actWalk(plan, homes[3], 'drink', 'cooler', targetsOf(plan, true), 1234.5, 'act:9');
    const b = actWalk(plan, homes[3], 'drink', 'cooler', targetsOf(plan, true), 1234.5, 'act:9');
    expect(a).toEqual(b);
  });
});

describe('when and how far', () => {
  it('gets up a moment after the server took it, after the last thing and after a walk under way', () => {
    expect(actStart(10_000, null, () => null)).toBeCloseTo(10 + ACT_DELAY, 9);
    expect(actStart(10_000, 12, () => null)).toBeCloseTo(12 + ACT_GAP, 9);
    expect(actStart(10_000, 5, () => null)).toBeCloseTo(10 + ACT_DELAY, 9);
    const under = { end: 20 } as Walk;
    expect(actStart(10_000, null, t => (t < 20 ? under : null))).toBeCloseTo(20 + ACT_GAP, 9);
  });

  it('is -1 on the way, 0 to 1 at the target and 2 on the way back', () => {
    const { plan, homes } = room(4);
    const walk = actWalk(plan, homes[0], 'water', 'plant.back', targetsOf(plan, false), 0, 'k')!;
    const stay = stayOf(walk);
    expect(actPhase(walk, stay.t0 - 0.1)).toBe(-1);
    expect(actPhase(walk, stay.t0)).toBe(0);
    expect(actPhase(walk, (stay.t0 + stay.t1) / 2)).toBeCloseTo(0.5, 9);
    expect(actPhase(walk, stay.t1)).toBe(2);
  });

  it('shows the walk on the follower, so the room takes up from where it ends', () => {
    const { plan, homes } = room(4);
    const walk = actWalk(plan, homes[1], 'drink', 'cooler', targetsOf(plan, false), 0, 'k')
      ?? actWalk(plan, homes[1], 'watch', 'window.0', targetsOf(plan, false), 0, 'k')!;
    const follower = createFollower(homes[1]);
    const t = (walk.start + walk.end) / 2;
    const pose = followAct(follower, homes[1], walk, t, 1);
    expect(follower.shown).toBe(walk);
    expect(follower.joined).toBe(true);
    const expected = poseAt(walk, homes[1], t);
    expect([pose.x, pose.z, pose.heading, pose.stand]).toEqual([expected.x, expected.z, expected.heading, expected.stand]);
  });
});

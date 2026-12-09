import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { layoutFor, SIDE_DEPTH, type Layout } from '../room/layout';
import { hashId } from '../room/look';
import { seeded } from '../room/props';
import {
  angleTo,
  createWalker,
  FIGURE_RADIUS,
  floorPlan,
  homeOf,
  isClear,
  LINGER_MAX,
  PAUSE_MAX,
  PAUSE_MIN,
  pickSpot,
  placeFigure,
  routeTo,
  settleWalker,
  stepWalker,
  walkerRandom,
  type FloorPlan,
  type Home,
  type Phase,
  type Point,
  type Walker,
} from '../room/wander';

/** The room inside its walls, as OfficeScene's floorBounds makes it. */
function floorOf(layout: Layout) {
  const { minX, maxX, minZ, maxZ } = layout.bounds;
  return { minX: minX - 1.6, maxX: maxX + 1.6, minZ: minZ - 1.7, maxZ: maxZ + 1.1 };
}

/** Where OfficeScene puts the chair: half the desk to the seat's group, then the sitter's offset. */
const CHAIR = SIDE_DEPTH + 0.34;

interface Room {
  layout: Layout;
  plan: FloorPlan;
  homes: Home[];
}

function room(people: number): Room {
  const layout = layoutFor(people);
  const plan = floorPlan(layout, floorOf(layout));
  const homes = layout.seats.map(seat => homeOf(seat, seat.deskZ + seat.side * CHAIR, plan));
  return { layout, plan, homes };
}

/** Points every 5 cm along a path. */
function along(path: readonly Point[]): Point[] {
  const points: Point[] = [];
  for (let i = 0; i + 1 < path.length; i += 1) {
    const a = path[i];
    const b = path[i + 1];
    const steps = Math.max(1, Math.ceil(Math.hypot(b.x - a.x, b.z - a.z) / 0.05));
    for (let s = 0; s <= steps; s += 1) points.push({ x: a.x + (b.x - a.x) * (s / steps), z: a.z + (b.z - a.z) * (s / steps) });
  }
  return points;
}

/** Whether a walking figure at `point` keeps off every chair (a chair is about 0.25 from its middle to a side). */
function offChairs(homes: readonly Home[], point: Point): boolean {
  return homes.every(home => Math.hypot(point.x - home.chair.x, point.z - home.chair.z) > 0.25 + FIGURE_RADIUS);
}

const SIZES = [1, 2, 5, 12, 13, 26, 40];

describe('floorPlan', () => {
  it('lays a walkway behind every row of chairs and along both ends of the desks', () => {
    for (const people of SIZES) {
      const { layout, plan } = room(people);
      expect(plan.rungs).toHaveLength(layout.desks.length + 1);
      for (let i = 1; i < plan.rungs.length; i += 1) expect(plan.rungs[i]).toBeGreaterThan(plan.rungs[i - 1]);
      for (const desk of layout.desks) {
        expect(plan.left).toBeLessThan(desk.minX);
        expect(plan.right).toBeGreaterThan(desk.maxX);
      }
    }
  });

  it('keeps every walkway off the desks, the chairs, the bookshelf, the cooler and the plants', () => {
    for (const people of SIZES) {
      const { plan, homes } = room(people);
      const first = plan.rungs[0];
      const last = plan.rungs[plan.rungs.length - 1];
      const ways: Point[][] = [
        ...plan.rungs.map(z => [{ x: plan.left, z }, { x: plan.right, z }]),
        [{ x: plan.left, z: first }, { x: plan.left, z: last }],
        [{ x: plan.right, z: first }, { x: plan.right, z: last }],
      ];
      for (const way of ways) {
        for (const point of along(way)) {
          expect(isClear(plan, point), `${people} people at ${point.x},${point.z}`).toBe(true);
          expect(offChairs(homes, point), `${people} people at ${point.x},${point.z}`).toBe(true);
        }
      }
    }
  });

  it('knows the cooler and the bookshelf as places to walk to, facing them', () => {
    const { plan } = room(8);
    expect(plan.sights.length).toBeGreaterThanOrEqual(2);
    for (const sight of plan.sights) {
      expect(sight.rung).toBeNull();
      expect(sight.x).toBe(plan.left);
      // Facing the left wall.
      expect(sight.face).toBeCloseTo(-Math.PI / 2);
      expect(isClear(plan, sight)).toBe(true);
    }
  });
});

describe('homeOf', () => {
  it('stands a person up beside their chair, toward the walkway behind it', () => {
    for (const people of SIZES) {
      const { layout, plan, homes } = room(people);
      layout.seats.forEach((seat, i) => {
        const home = homes[i];
        expect(home.chair).toEqual({ x: seat.x, z: seat.deskZ + seat.side * CHAIR });
        expect(home.side.z).toBe(home.chair.z);
        expect(Math.abs(home.side.x - home.chair.x)).toBeGreaterThan(0.5);
        expect(isClear(plan, home.side)).toBe(true);
        // The rung is behind the chair, on the chair's side of the desk, and the first one there.
        const rung = plan.rungs[home.rung];
        expect(Math.sign(rung - home.chair.z)).toBe(seat.side);
        for (const z of plan.rungs) {
          if (Math.sign(z - home.chair.z) === seat.side) expect(Math.abs(z - home.chair.z)).toBeGreaterThanOrEqual(Math.abs(rung - home.chair.z));
        }
        // Seated, the figure faces the desk.
        expect(Math.cos(home.heading) * -seat.side).toBeCloseTo(1);
      });
    }
  });
});

describe('pickSpot and routeTo', () => {
  it('walk along the aisles only, never through a desk, a chair or the furniture', () => {
    const wrong: string[] = [];
    for (const people of SIZES) {
      const { plan, homes } = room(people);
      homes.forEach((home, i) => {
        const random = seeded(1000 + i * 7 + people);
        for (let trip = 0; trip < 12; trip += 1) {
          const spot = pickSpot(plan, home, random);
          const path = routeTo(plan, home, spot);
          const where = `seat ${i} of ${people}, trip ${trip}`;
          if (!isClear(plan, spot)) wrong.push(`${where}: spot ${spot.x},${spot.z}`);
          if (path[0].x !== home.side.x || path[0].z !== home.side.z) wrong.push(`${where}: starts elsewhere`);
          const end = path[path.length - 1];
          if (end.x !== spot.x || end.z !== spot.z) wrong.push(`${where}: ends elsewhere`);
          for (let p = 0; p + 1 < path.length; p += 1) {
            // Straight along x or along z: the aisles are a ladder.
            if (path[p].x !== path[p + 1].x && path[p].z !== path[p + 1].z) wrong.push(`${where}: a slanted piece`);
          }
          for (const point of along(path)) {
            if (!isClear(plan, point) || !offChairs(homes, point)) wrong.push(`${where}: at ${point.x},${point.z}`);
          }
        }
      });
    }
    expect(wrong).toEqual([]);
  });

  it('goes somewhere, not just behind the chair', () => {
    const { plan, homes } = room(12);
    const random = seeded(5);
    for (let trip = 0; trip < 50; trip += 1) {
      const spot = pickSpot(plan, homes[3], random);
      const entry = { x: homes[3].side.x, z: plan.rungs[homes[3].rung] };
      expect(Math.hypot(spot.x - entry.x, spot.z - entry.z)).toBeGreaterThanOrEqual(1.5);
    }
  });
});

/** Steps a walker at 30 frames a second for `seconds`, calling `each` after every frame. */
function run(w: Walker, home: Home, plan: FloorPlan, seconds: number, free: boolean | ((t: number) => boolean), each?: (t: number) => void) {
  const dt = 1 / 30;
  for (let t = 0; t < seconds; t += dt) {
    stepWalker(w, home, plan, dt, typeof free === 'function' ? free(t) : free);
    each?.(t);
  }
}

describe('stepWalker', () => {
  it('gets up, walks out, lingers, walks back and sits down in its own chair', () => {
    const { plan, homes } = room(12);
    const home = homes[4];
    const w = createWalker(home, seeded(42));
    const phases: Phase[] = [];
    let seatedAgain = false;
    run(w, home, plan, 120, true, () => {
      if (phases[phases.length - 1] !== w.phase) phases.push(w.phase);
      if (w.phase === 'out' || w.phase === 'back' || w.phase === 'linger') {
        expect(w.stand).toBe(1);
        expect(isClear(plan, w)).toBe(true);
        expect(offChairs(homes, w)).toBe(true);
      }
      if (phases.length > 2 && w.phase === 'seated') seatedAgain = true;
    });
    expect(phases.slice(0, 7)).toEqual(['seated', 'rising', 'out', 'linger', 'back', 'sitting', 'seated']);
    expect(seatedAgain).toBe(true);
  });

  it('is back in its chair, facing the desk, after every walk', () => {
    const { plan, homes } = room(13);
    for (const [i, home] of homes.entries()) {
      const w = createWalker(home, seeded(i + 1));
      let walks = 0;
      let last: Phase = w.phase;
      run(w, home, plan, 400, true, () => {
        if (last === 'sitting' && w.phase === 'seated') {
          walks += 1;
          expect(w.x).toBe(home.chair.x);
          expect(w.z).toBe(home.chair.z);
          expect(w.heading).toBe(home.heading);
          expect(w.stand).toBe(0);
        }
        last = w.phase;
      });
      expect(walks).toBeGreaterThanOrEqual(3);
    }
  });

  it('waits 20 to 60 seconds between walks, and first gets up a little after the room opens', () => {
    const { plan, homes } = room(6);
    const firsts: number[] = [];
    for (let i = 0; i < 12; i += 1) {
      const home = homes[i % homes.length];
      // As the room seeds them: from each person's id.
      const w = createWalker(home, walkerRandom(hashId(`person-${i}`)));
      let seatedFor = 0;
      let first: number | null = null;
      const pauses: number[] = [];
      let wasSeated = true;
      run(w, home, plan, 600, true, t => {
        if (w.phase === 'seated') {
          seatedFor += 1 / 30;
        } else if (wasSeated) {
          if (first === null) first = t;
          else pauses.push(seatedFor);
          seatedFor = 0;
        }
        wasSeated = w.phase === 'seated';
      });
      expect(first).not.toBeNull();
      expect(first!).toBeGreaterThanOrEqual(6 - 0.1);
      expect(first!).toBeLessThanOrEqual(40 + 0.1);
      firsts.push(first!);
      expect(pauses.length).toBeGreaterThan(3);
      for (const pause of pauses) {
        expect(pause).toBeGreaterThanOrEqual(PAUSE_MIN - 0.1);
        expect(pause).toBeLessThanOrEqual(PAUSE_MAX + 0.1);
      }
    }
    // Not in step: people get up at different moments, spread over the first half minute.
    expect(Math.max(...firsts) - Math.min(...firsts)).toBeGreaterThan(10);
  });

  it('never gets up while not free', () => {
    const { plan, homes } = room(4);
    const w = createWalker(homes[0], seeded(3));
    run(w, homes[0], plan, 300, false, () => {
      expect(w.phase).toBe('seated');
      expect(w.stand).toBe(0);
    });
  });

  it('heads straight back and sits when called to work in the middle of a walk', () => {
    const { plan, homes } = room(12);
    for (const [i, home] of homes.entries()) {
      for (const callAt of ['rising', 'out', 'linger', 'back'] as const) {
        const w = createWalker(home, seeded(i * 13 + callAt.length));
        let called: number | null = null;
        let seatedAt: number | null = null;
        let lingeredAfter = false;
        run(w, home, plan, 200, t => {
          if (called === null && w.phase === callAt && (callAt !== 'out' || w.leg > 0 || w.along > 0.3)) called = t;
          return called === null;
        }, t => {
          if (called === null || seatedAt !== null) return;
          if (w.phase === 'linger' || w.phase === 'out' || w.phase === 'rising') lingeredAfter = true;
          if (w.phase === 'back') {
            expect(isClear(plan, w)).toBe(true);
            expect(offChairs(homes, w)).toBe(true);
          }
          if (w.phase === 'seated') seatedAt = t;
        });
        expect(called, `seat ${i} called while ${callAt}`).not.toBeNull();
        expect(seatedAt, `seat ${i} called while ${callAt}`).not.toBeNull();
        expect(lingeredAfter).toBe(false);
        // Hurrying, the longest way back takes well under the time a walk out does.
        expect(seatedAt! - called!).toBeLessThan(25);
        expect(w.x).toBe(home.chair.x);
        expect(w.z).toBe(home.chair.z);
      }
    }
  });

  it('keeps one path for a whole way out or back: nothing is made again each frame', () => {
    const { plan, homes } = room(12);
    const w = createWalker(homes[2], seeded(9));
    let path: Point[] | null = null;
    let phase: Phase = w.phase;
    let frames = 0;
    run(w, homes[2], plan, 200, true, () => {
      const walking = w.phase === 'out' || w.phase === 'back';
      if (walking && w.phase === phase) {
        expect(w.path).toBe(path);
        frames += 1;
      }
      path = w.path;
      phase = w.phase;
    });
    expect(frames).toBeGreaterThan(100);
  });

  it('turns to face where it walks', () => {
    const { plan, homes } = room(12);
    const w = createWalker(homes[0], seeded(77));
    let checked = 0;
    run(w, homes[0], plan, 120, true, () => {
      if ((w.phase === 'out' || w.phase === 'back') && w.walk > 0.99 && w.leg + 1 < w.path.length && w.along > 0.5) {
        const a = w.path[w.leg];
        const b = w.path[w.leg + 1];
        expect(Math.abs(angleTo(w.heading, Math.atan2(b.x - a.x, b.z - a.z)))).toBeLessThan(0.05);
        checked += 1;
      }
    });
    expect(checked).toBeGreaterThan(10);
  });

  it('lingers a few seconds at the spot', () => {
    const { plan, homes } = room(12);
    const w = createWalker(homes[6], seeded(21));
    let lingering = 0;
    let lingers = 0;
    let last: Phase = w.phase;
    run(w, homes[6], plan, 300, true, () => {
      if (w.phase === 'linger') lingering += 1 / 30;
      if (last === 'linger' && w.phase !== 'linger') {
        lingers += 1;
        expect(lingering).toBeGreaterThanOrEqual(3 - 0.1);
        expect(lingering).toBeLessThanOrEqual(LINGER_MAX + 0.1);
        lingering = 0;
      }
      last = w.phase;
    });
    expect(lingers).toBeGreaterThan(2);
  });

  it('does not step back in time or jump after a long pause', () => {
    const { plan, homes } = room(12);
    const w = createWalker(homes[1], seeded(8));
    run(w, homes[1], plan, 60, true, () => undefined);
    const before = { x: w.x, z: w.z };
    stepWalker(w, homes[1], plan, -5, true);
    stepWalker(w, homes[1], plan, 3600, true);
    // At most a quarter of a second of walking, hurried.
    expect(Math.hypot(w.x - before.x, w.z - before.z)).toBeLessThan(0.5);
  });
});

describe('settleWalker and placeFigure', () => {
  it('put the figure back in its chair at once', () => {
    const { plan, homes } = room(12);
    const w = createWalker(homes[5], seeded(4));
    run(w, homes[5], plan, 60, true);
    while (w.phase !== 'out') stepWalker(w, homes[5], plan, 1 / 30, true);
    settleWalker(w, homes[5]);
    expect(w.phase).toBe('seated');
    expect({ x: w.x, z: w.z }).toEqual(homes[5].chair);
    expect(w.stand).toBe(0);
    expect(w.walk).toBe(0);
  });

  it('place the figure where the walker is, in the space of its chair', () => {
    const { layout, homes } = room(12);
    for (const [i, home] of homes.entries()) {
      const seat = layout.seats[i];
      // The chair's own space, as OfficeScene builds it: a group per seat turned for side -1, and a sitter in it turned to face the desk.
      const group = new THREE.Group();
      group.position.set(seat.x, 0, seat.deskZ + seat.side * SIDE_DEPTH / 2);
      group.rotation.y = seat.side === 1 ? 0 : Math.PI;
      const sitter = new THREE.Group();
      sitter.position.z = SIDE_DEPTH / 2 + 0.34;
      sitter.rotation.y = Math.PI;
      group.add(sitter);
      const root = new THREE.Group();
      sitter.add(root);
      const figure = { root, motion: { stand: 0, walk: 0, step: 0 } };
      const w = createWalker(home, seeded(i));

      placeFigure(w, home, figure);
      group.updateMatrixWorld(true);
      const world = root.getWorldPosition(new THREE.Vector3());
      expect(world.x).toBeCloseTo(home.chair.x);
      expect(world.z).toBeCloseTo(home.chair.z);
      expect(root.rotation.y).toBeCloseTo(0);

      w.x = home.chair.x + 1.3;
      w.z = home.chair.z - 0.4;
      w.heading = 0.7;
      w.stand = 1;
      w.walk = 0.5;
      w.step = 2;
      placeFigure(w, home, figure);
      group.updateMatrixWorld(true);
      root.getWorldPosition(world);
      expect(world.x).toBeCloseTo(w.x);
      expect(world.z).toBeCloseTo(w.z);
      // The figure faces +z in its own space, so its world facing is the walker's heading.
      const facing = new THREE.Vector3(0, 0, 1).transformDirection(root.matrixWorld);
      expect(Math.atan2(facing.x, facing.z)).toBeCloseTo(0.7);
      expect(figure.motion).toEqual({ stand: 1, walk: 0.5, step: 2 });
    }
  });
});

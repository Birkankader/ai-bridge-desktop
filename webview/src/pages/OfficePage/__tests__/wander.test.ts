import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { layoutFor, SIDE_DEPTH, type Layout } from '../room/layout';
import { hashId } from '../room/look';
import { seeded } from '../room/props';
import {
  angleTo,
  createFollower,
  CYCLE,
  FIGURE_RADIUS,
  FIRST_WALK,
  floorPlan,
  follow,
  homeOf,
  isClear,
  JOIN_GRACE,
  LINGER_MAX,
  LINGER_MIN,
  MAX_TRIP,
  pickSpot,
  placeFigure,
  poseAt,
  recallWalk,
  routeTo,
  settle,
  slotAt,
  SPREAD,
  walkAt,
  walkOf,
  wayLength,
  type FloorPlan,
  type Follower,
  type Home,
  type Point,
  type Pose,
  type Walk,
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

  it('knows the cooler, the bookshelf and the kitchen as places to walk to, facing them', () => {
    const { plan } = room(8);
    expect(plan.sights).toHaveLength(3);
    // Two stand along the left wall, the kitchen along the back one.
    expect(plan.sights.map(sight => sight.face)).toEqual([-Math.PI / 2, -Math.PI / 2, Math.PI]);
    for (const sight of plan.sights) {
      expect(sight.rung).toBeNull();
      expect(sight.x).toBe(plan.left);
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
          if (wayLength(path) > MAX_TRIP + 1e-9) wrong.push(`${where}: ${wayLength(path)} long`);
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

/** When a person became idle, in seconds on the office server's clock: an afternoon in December. */
const SINCE = 1_765_190_000.123;
const FRAME = 1 / 30;

/** Every walk in the first `slots` slots of an idle time. */
function walksOf(plan: FloorPlan, home: Home, seed: number, since = SINCE, slots = 8): Walk[] {
  const out: Walk[] = [];
  for (let slot = 0; slot < slots; slot += 1) {
    const walk = walkOf(plan, home, seed, since, slot);
    if (walk) out.push(walk);
  }
  return out;
}

/** A copy of the pose at `t`. */
function at(walk: Walk | null, home: Home, t: number): Pose {
  return { ...poseAt(walk, home, t) };
}

function apart(a: Point, b: Point): number {
  return Math.hypot(a.x - b.x, a.z - b.z);
}

/** Moments from `from` to `to`, `step` apart, counted so that no error adds up. */
function moments(from: number, to: number, step: number): number[] {
  const out: number[] = [];
  for (let n = 0; from + n * step < to; n += 1) out.push(from + n * step);
  return out;
}

describe('a person\'s walks', () => {
  it('are the same for the same person and idle time on every computer, and nothing is left to chance', () => {
    const { plan, homes } = room(12);
    const seed = hashId('ayse');
    const random = Math.random;
    let drawn = 0;
    Math.random = () => {
      drawn += 1;
      return random();
    };
    try {
      for (let slot = 0; slot < 20; slot += 1) {
        expect(walkOf(plan, homes[3], seed, SINCE, slot)).toEqual(walkOf(plan, homes[3], seed, SINCE, slot));
      }
      const follower = createFollower(homes[3]);
      for (const t of moments(SINCE, SINCE + 300, 0.5)) follow(follower, homes[3], plan, seed, t, SINCE, 0.5);
    } finally {
      Math.random = random;
    }
    expect(drawn).toBe(0);
    // Someone else, or the same person idle from another moment, walks at other times.
    const starts = walksOf(plan, homes[3], seed).map(walk => walk.start - SINCE);
    expect(walksOf(plan, homes[3], hashId('can')).map(walk => walk.start - SINCE)).not.toEqual(starts);
    expect(walksOf(plan, homes[3], seed, SINCE + 60).map(walk => walk.start - SINCE - 60)).not.toEqual(starts);
  });

  it('each stay inside a slot of their own, the first one starting at least FIRST_WALK after the person became idle', () => {
    const wrong: string[] = [];
    let count = 0;
    for (const people of SIZES) {
      const { plan, homes } = room(people);
      homes.forEach((home, i) => {
        for (let slot = 0; slot < 10; slot += 1) {
          const walk = walkOf(plan, home, hashId(`person-${i}`), SINCE, slot);
          if (!walk) continue;
          count += 1;
          const from = SINCE + FIRST_WALK + slot * CYCLE;
          const where = `seat ${i} of ${people}, slot ${slot}`;
          if (walk.start < from || walk.start > from + SPREAD) wrong.push(`${where}: starts at ${walk.start - from}`);
          if (walk.end >= from + CYCLE) wrong.push(`${where}: ends ${walk.end - from - CYCLE} into the next slot`);
          if (slotAt(SINCE, walk.start) !== slot || slotAt(SINCE, walk.end - 0.001) !== slot) wrong.push(`${where}: in another slot`);
        }
      });
    }
    expect(wrong).toEqual([]);
    // Most slots have a walk, not every one.
    const slots = SIZES.reduce((sum, people) => sum + people, 0) * 10;
    expect(count).toBeGreaterThan(slots * 0.7);
    expect(count).toBeLessThan(slots);
    expect(walkAt(room(5).plan, room(5).homes[0], 1, SINCE, SINCE + FIRST_WALK - 0.01)).toBeNull();
  });

  it('go out along the aisles and back the same way, from the chair to the chair', () => {
    const wrong: string[] = [];
    for (const people of [5, 13, 40]) {
      const { plan, homes } = room(people);
      homes.forEach((home, i) => {
        for (const walk of walksOf(plan, home, hashId(`p${i}`), SINCE, 3)) {
          const where = `seat ${i} of ${people}, ${walk.key}`;
          if (apart(at(walk, home, walk.start - 0.01), home.chair) > 1e-9) wrong.push(`${where}: not seated before`);
          if (apart(at(walk, home, walk.end), home.chair) > 1e-9) wrong.push(`${where}: not seated after`);
          const out = walk.segments.filter(s => s.kind === 'move' && !s.back).map(s => (s.kind === 'move' ? s.a : home.side));
          const back = walk.segments.filter(s => s.kind === 'move' && s.back).map(s => (s.kind === 'move' ? s.b : home.side));
          expect(out.concat(walk.path[walk.path.length - 1])).toEqual(walk.path);
          expect([walk.path[walk.path.length - 1], ...back]).toEqual(walk.path.slice().reverse());
          for (const t of moments(walk.start, walk.end, 0.1)) {
            const pose = at(walk, home, t);
            if (pose.stand < 1) continue;
            if (!isClear(plan, pose) || !offChairs(homes, pose)) wrong.push(`${where}: at ${pose.x},${pose.z}`);
          }
        }
      });
    }
    expect(wrong).toEqual([]);
  });

  it('move smoothly from one frame to the next: up, along, round the corners and down', () => {
    const { plan, homes } = room(26);
    let frames = 0;
    for (const [i, home] of homes.entries()) {
      for (const walk of walksOf(plan, home, hashId(`p${i}`), SINCE, 2)) {
        let last = at(walk, home, walk.start - FRAME);
        for (const t of moments(walk.start, walk.end + FRAME, FRAME)) {
          const pose = at(walk, home, t);
          expect(apart(pose, last)).toBeLessThan(0.06);
          expect(Math.abs(angleTo(last.heading, pose.heading))).toBeLessThan(0.3);
          expect(Math.abs(pose.stand - last.stand)).toBeLessThan(0.06);
          last = pose;
          frames += 1;
        }
      }
    }
    expect(frames).toBeGreaterThan(10_000);
  });

  it('face where they walk, and stay three to seven seconds at the spot', () => {
    const { plan, homes } = room(12);
    for (const [i, home] of homes.entries()) {
      for (const walk of walksOf(plan, home, hashId(`p${i}`))) {
        const stays = walk.segments.filter(s => s.kind === 'stay');
        expect(stays).toHaveLength(1);
        expect(stays[0].t1 - stays[0].t0).toBeGreaterThanOrEqual(LINGER_MIN);
        expect(stays[0].t1 - stays[0].t0).toBeLessThanOrEqual(LINGER_MAX);
        for (const segment of walk.segments) {
          if (segment.kind !== 'move') continue;
          const pose = at(walk, home, (segment.t0 + segment.t1) / 2);
          expect(Math.abs(angleTo(pose.heading, Math.atan2(segment.b.x - segment.a.x, segment.b.z - segment.a.z)))).toBeLessThan(1e-9);
          expect(pose.walk).toBe(1);
        }
      }
    }
  });
});

describe('recallWalk', () => {
  it('heads straight back from wherever the figure is, hurrying, and sits', () => {
    const wrong: string[] = [];
    let recalls = 0;
    for (const people of [5, 12, 26]) {
      const { plan, homes } = room(people);
      homes.forEach((home, i) => {
        for (const walk of walksOf(plan, home, hashId(`p${i}`), SINCE, 2)) {
          for (const t of moments(walk.start + 0.05, walk.end, 0.4)) {
            const recalled = recallWalk(walk, home, t);
            const where = `seat ${i} of ${people}, ${(t - walk.start).toFixed(2)}s into ${walk.key}`;
            if (!recalled) {
              wrong.push(`${where}: nothing`);
              continue;
            }
            recalls += 1;
            const before = at(walk, home, t);
            const after = at(recalled, home, t);
            if (apart(before, after) > 1e-9 || Math.abs(angleTo(before.heading, after.heading)) > 1e-6 || Math.abs(before.stand - after.stand) > 1e-9) {
              wrong.push(`${where}: jumps`);
            }
            if (!recalled.recalled) wrong.push(`${where}: not marked`);
            if (recalled.end - t > 15) wrong.push(`${where}: ${recalled.end - t}s to get back`);
            if (recalled.segments.some(s => s.t1 > t && (s.kind === 'stay' || s.kind === 'rise'))) wrong.push(`${where}: lingers`);
            if (apart(at(recalled, home, recalled.end), home.chair) > 1e-9) wrong.push(`${where}: not back in the chair`);
            for (const moment of moments(t, recalled.end, 0.2)) {
              const pose = at(recalled, home, moment);
              if (pose.stand >= 1 && (!isClear(plan, pose) || !offChairs(homes, pose))) wrong.push(`${where}: at ${pose.x},${pose.z}`);
            }
            // Called back again, it goes on as it was.
            if (recallWalk(recalled, home, t + 0.1) !== recalled && t + 0.1 < recalled.end) wrong.push(`${where}: recalled twice`);
          }
          expect(recallWalk(walk, home, walk.start - 1)).toBeNull();
          expect(recallWalk(walk, home, walk.end)).toBeNull();
        }
      });
    }
    expect(wrong).toEqual([]);
    expect(recalls).toBeGreaterThan(1_000);
  });
});

/** The first walk under way for this person, and its seat. */
function firstWalk(people: number, seat: number, id: string) {
  const { plan, homes } = room(people);
  const home = homes[seat];
  const seed = hashId(id);
  const walk = walksOf(plan, home, seed)[0];
  return { plan, home, seed, walk };
}

describe('follow', () => {
  it('shows the same figure at the same moment on a computer that opens the room later', () => {
    const { plan, home, seed } = firstWalk(12, 5, 'ayse');
    const early = createFollower(home);
    const late = createFollower(home);
    let walking = 0;
    for (const t of moments(SINCE, SINCE + 600, FRAME)) {
      const seen = follow(early, home, plan, seed, t, SINCE, FRAME);
      // The other computer opens the room ninety seconds in, and once more three minutes later.
      if (t < SINCE + 90) continue;
      if (t >= SINCE + 270 && t < SINCE + 270 + FRAME) late.joined = false;
      const shown = follow(late, home, plan, seed, t, SINCE, FRAME);
      expect(shown.x).toBeCloseTo(seen.x, 9);
      expect(shown.z).toBeCloseTo(seen.z, 9);
      expect(shown.heading).toBeCloseTo(seen.heading, 9);
      expect(shown.stand).toBeCloseTo(seen.stand, 9);
      if (seen.stand > 0) walking += 1;
    }
    expect(walking).toBeGreaterThan(30 * 60);
    expect(early.last).toBe(late.last);
  });

  it('never makes a figure jump on a computer that hears late that its person became idle', () => {
    const { plan, home, seed, walk } = firstWalk(12, 2, 'can');
    const told = walk.start + 3;
    const everyone = createFollower(home);
    const late = createFollower(home);
    let last: Pose | null = null;
    let same = 0;
    for (const t of moments(SINCE, walk.end + 2 * CYCLE, FRAME)) {
      const seen = follow(everyone, home, plan, seed, t, SINCE, FRAME);
      const shown = { ...follow(late, home, plan, seed, t, t < told ? null : SINCE, FRAME) };
      if (last) expect(apart(shown, last)).toBeLessThan(0.06);
      last = shown;
      // That walk had begun when it heard: the figure stays seated through it.
      if (t < walk.end) expect(shown.stand).toBe(0);
      // From the next walk on it shows what everyone shows.
      if (t >= walk.end) {
        expect(apart(shown, seen)).toBeLessThan(1e-9);
        if (seen.stand > 0) same += 1;
      }
    }
    expect(same).toBeGreaterThan(0);
  });

  it('brings a figure that is out walking straight back when its person starts working, and never sends it out again on that walk', () => {
    const { plan, home, seed, walk } = firstWalk(12, 7, 'deniz');
    const follower = createFollower(home);
    const called = walk.start + (walk.end - walk.start) / 3;
    let last: Pose | null = null;
    let seatedAt: number | null = null;
    for (const t of moments(SINCE, walk.end + 1, FRAME)) {
      // Working from `called` on, and idle again (the same idle time) two seconds later.
      const idle = t < called || t > called + 2 ? SINCE : null;
      const pose = { ...follow(follower, home, plan, seed, t, idle, FRAME) };
      if (last) expect(apart(pose, last)).toBeLessThan(0.06);
      last = pose;
      if (t > called && seatedAt === null && pose.stand === 0) seatedAt = t;
      if (seatedAt !== null) expect(pose.stand).toBe(0);
    }
    expect(seatedAt).not.toBeNull();
    expect(seatedAt! - called).toBeLessThan(15);
    expect(follower.last).toBe(walk.key);
  });

  it('takes up a walk that began a moment ago, and leaves one that began earlier for the next', () => {
    const { plan, home, seed, walk } = firstWalk(12, 9, 'ece');
    for (const late of [0, JOIN_GRACE / 2, JOIN_GRACE * 2]) {
      const follower = createFollower(home);
      // Placed, seated, while not idle; idle from `walk.start + late` on, as the server said.
      follow(follower, home, plan, seed, walk.start - 5, null, FRAME);
      follow(follower, home, plan, seed, walk.start + late, SINCE, FRAME);
      expect(follower.shown?.key ?? null).toBe(late <= JOIN_GRACE ? walk.key : null);
    }
  });

  it('settles a figure in its chair at once, and the next frame places it where everyone sees it', () => {
    const { plan, home, seed, walk } = firstWalk(12, 4, 'filiz');
    const follower = createFollower(home);
    const middle = (walk.start + walk.end) / 2;
    follow(follower, home, plan, seed, middle, SINCE, FRAME);
    expect(follower.pose.stand).toBe(1);
    settle(follower, home);
    expect(follower.pose).toEqual({ x: home.chair.x, z: home.chair.z, heading: home.heading, stand: 0, walk: 0, step: 0 });
    const pose = follow(follower, home, plan, seed, middle + 1, SINCE, FRAME);
    expect(apart(pose, at(walk, home, middle + 1))).toBeLessThan(1e-9);
  });
});

describe('placeFigure', () => {
  it('places the figure where the pose is, in the space of its chair', () => {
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
      const follower: Follower = createFollower(home);

      placeFigure(follower.pose, home, figure);
      group.updateMatrixWorld(true);
      const world = root.getWorldPosition(new THREE.Vector3());
      expect(world.x).toBeCloseTo(home.chair.x);
      expect(world.z).toBeCloseTo(home.chair.z);
      expect(root.rotation.y).toBeCloseTo(0);

      const pose: Pose = { x: home.chair.x + 1.3, z: home.chair.z - 0.4, heading: 0.7, stand: 1, walk: 0.5, step: 2 };
      placeFigure(pose, home, figure);
      group.updateMatrixWorld(true);
      root.getWorldPosition(world);
      expect(world.x).toBeCloseTo(pose.x);
      expect(world.z).toBeCloseTo(pose.z);
      // The figure faces +z in its own space, so its world facing is the pose's heading.
      const facing = new THREE.Vector3(0, 0, 1).transformDirection(root.matrixWorld);
      expect(Math.atan2(facing.x, facing.z)).toBeCloseTo(0.7);
      expect(figure.motion).toEqual({ stand: 1, walk: 0.5, step: 2 });
    }
  });
});

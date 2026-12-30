import type { Bounds, FloorPlan, Point } from './wander';

/**
 * The bowls of the office's cats, one of food and one of water, on a mat by the back wall past the
 * kitchen. The office server keeps when each was filled last and by whom; how full one is follows from
 * that and the server's clock, so every computer shows the same. Pure numbers, tested without a renderer.
 */

export const BOWLS = ['food', 'water'] as const;
export type BowlId = typeof BOWLS[number];

/** A bowl as the office server keeps it. */
export interface Bowl {
  id: BowlId;
  /** Seconds a full one lasts. */
  lasts: number;
  /** When it was filled last, in ms on the server's clock; null for one nobody filled yet. */
  at: number | null;
  /** Who filled it, while they are of the office. */
  by: string | null;
}

export type Bowls = Readonly<Record<BowlId, Bowl>>;

/** The mat both bowls stand on, and how far apart their middles are: so far that both cats eat side by side. */
export const BOWL_MAT = { wide: 1.3, deep: 0.42 } as const;
export const BOWL_GAP = 0.88;
/** How far a bowl's middle is from the back wall. */
const OFF_WALL = 0.27;

/** The view's `bowls`, or null from an office server that keeps none. */
export function readBowls(value: unknown): Bowls | null {
  if (!Array.isArray(value)) return null;
  const read = (id: BowlId): Bowl | null => {
    const row = value.find(entry => entry && typeof entry === 'object' && (entry as Record<string, unknown>).id === id) as Record<string, unknown> | undefined;
    if (!row || typeof row.lasts !== 'number' || !(row.lasts > 0)) return null;
    return {
      id,
      lasts: row.lasts,
      at: typeof row.at === 'number' && Number.isFinite(row.at) ? row.at : null,
      by: typeof row.by === 'string' ? row.by : null,
    };
  };
  const [food, water] = BOWLS.map(read);
  return food && water ? { food, water } : null;
}

/** The target of a bowl in the room. */
export function bowlTarget(id: BowlId): string {
  return `bowl.${id}`;
}

/** The bowl a target names, or null. */
export function bowlOf(target: string): BowlId | null {
  return BOWLS.find(id => bowlTarget(id) === target) ?? null;
}

/** How full a bowl filled at `at` (ms) is at `now` (seconds): 1 when just filled, 0 once it is empty. */
export function levelAt(at: number | null, lasts: number, now: number): number {
  if (at === null) return 0;
  return Math.min(1, Math.max(0, 1 - (now - at / 1000) / lasts));
}

/**
 * The middle of the mat: by the back wall past the robot's dock, further right while something bought
 * for the office stands there already (`covers`, in the room's coordinates).
 */
export function matSpot(plan: FloorPlan, covers: readonly Bounds[] = []): Point {
  const { floor, dock } = plan;
  const first = dock.x + 0.36 + BOWL_MAT.wide / 2;
  const z = floor.minZ + OFF_WALL;
  // The big plant stands in the corner on the right.
  for (let x = first; x + BOWL_MAT.wide / 2 < floor.maxX - 0.95; x += 0.1) {
    const free = covers.every(cover => cover.maxX < x - BOWL_MAT.wide / 2 || cover.minX > x + BOWL_MAT.wide / 2 || cover.minZ > floor.minZ + 0.75);
    if (free) return { x, z };
  }
  return { x: first, z };
}

/** Where a bowl stands on a mat whose middle is at `mat`. */
export function bowlSpot(mat: Point, id: BowlId): Point {
  return { x: mat.x + (id === 'food' ? -BOWL_GAP / 2 : BOWL_GAP / 2), z: mat.z };
}

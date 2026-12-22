import type { ActSpot, ActTargets } from './acts';
import { crossesBlocks, loungeWay, nearestWalkway } from './acts';
import { routeTo, type Bounds, type FloorPlan, type Home, type Point } from './wander';

/**
 * Where the players of the office's foosball table stand and how they get there. Pure numbers, as the
 * rest of what figures do in the room.
 */

/** How far from the table's middle a player stands, clear of the handles. */
export const STAND = 0.84;
/** A way round the table keeps this far off its middle along the pitch. */
const ROUND = 1.1;

/** A point of the table's own space (x along the pitch, z toward the starter) in the room. */
export function besideTable(table: Point & { turn: number }, x: number, z: number): Point {
  const cos = Math.cos(table.turn);
  const sin = Math.sin(table.turn);
  return { x: table.x + x * cos + z * sin, z: table.z - x * sin + z * cos };
}

/**
 * The stand of the player of `side` (0 started the match) at the thing `id`, and the way there from the
 * chair: off the nearest walkway straight to it, or round an end of the table when that is in the way.
 */
export function playSpot(
  plan: FloorPlan,
  home: Home,
  side: 0 | 1,
  id: number,
  table: Point & { turn: number },
  targets: ActTargets,
): ActSpot {
  const z = side === 0 ? STAND : -STAND;
  const stand = besideTable(table, 0, z);
  const face = Math.atan2(table.x - stand.x, table.z - stand.z);
  const blocks = [...(targets.blocks ?? new Map<number, Bounds>())].filter(([thing]) => thing !== id).map(([, block]) => block);
  const own = targets.blocks?.get(id);
  // Its own table counts by its body, not by the rods that stick out of it.
  if (own) blocks.push(shrunk(own, 0.3));
  const rounds = [null, besideTable(table, ROUND, z), besideTable(table, -ROUND, z)];
  const inLounge = table.x > plan.floor.maxX;
  const ways = rounds.map(round => {
    const first = round ?? stand;
    const way = inLounge ? loungeWay(plan, home, first) : routeTo(plan, home, nearestWalkway(plan, first)).concat(first);
    const path = round ? way.concat(stand) : way;
    // Only the end of it is new ground: the walkways are clear.
    const tail = path.slice(-(round ? 3 : 2));
    const clear = tail.every((point, i) => i === 0 || !crossesBlocks(blocks, tail[i - 1], point));
    return { path, clear, length: path.reduce((sum, point, i) => (i === 0 ? 0 : sum + Math.hypot(point.x - path[i - 1].x, point.z - path[i - 1].z)), 0) };
  });
  const best = ways.filter(way => way.clear).sort((a, b) => a.length - b.length)[0] ?? ways[0];
  return { path: best.path, face };
}

function shrunk(b: Bounds, by: number): Bounds {
  const x = Math.min(by, (b.maxX - b.minX) / 2 - 0.01);
  const z = Math.min(by, (b.maxZ - b.minZ) / 2 - 0.01);
  return { minX: b.minX + x, maxX: b.maxX - x, minZ: b.minZ + z, maxZ: b.maxZ - z };
}

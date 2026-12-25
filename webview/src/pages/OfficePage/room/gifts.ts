import { seeded } from './props';
import { STEP_ASIDE, walkSeed, type FloorPlan, type Home, type Point } from './wander';

/**
 * Gifts: someone sends someone else a tea, a coffee or a simit from the office's shop, paid with their
 * tokens. The order stands on the kitchen's counter; the office's robot, which waits at the counter's end,
 * takes it, rolls along the walkways to the recipient's chair and puts the gift on their desk; they drink
 * or eat it a little at a time, picking it up and putting it down again, until it is gone; then the robot
 * comes back for the empties and sets them down in the kitchen. The office
 * server keeps when each gift starts and how long it lasts, and everything else follows from that, the
 * room and the moment on the server's clock, so every computer shows the robot and every sip at the same
 * moment. Pure numbers, so it is tested without a renderer.
 */

/** The gifts this version draws, by the catalog's id: drunk or eaten. */
export const GIFTS = {
  'gift.tea': 'drink',
  'gift.ayran': 'drink',
  'gift.turkishcoffee': 'drink',
  'gift.lemonade': 'drink',
  'gift.latte': 'drink',
  'gift.salep': 'drink',
  'gift.cocoa': 'drink',
  'gift.simit': 'eat',
  'gift.gingerbread': 'eat',
  'gift.cake': 'eat',
  'gift.baklava': 'eat',
} as const satisfies Record<string, TreatKind>;

export type GiftItem = keyof typeof GIFTS;
export type TreatKind = 'drink' | 'eat';

/** One gift as the office server keeps it. */
export interface OfficeGift {
  id: number;
  /** The catalog's id. */
  item: string;
  /** The person ids of who sent it and who it is for. */
  from: string;
  to: string;
  /** When it is ready in the kitchen and the robot takes it, in milliseconds on the server's clock. */
  start: number;
  /** Seconds it lasts on the desk while it is drunk or eaten. */
  lasts: number;
  /** The tokens that went to the recipient with it, half its price; absent from a server that gives none. */
  tokens?: number;
}

/**
 * Seconds from `start` the office server allows for the robot's trip to the desk, and from when the gift
 * is finished until the robot is back with the empties at the latest: the server's own numbers, which it
 * queues one person's gifts by. The robot needs less of the first: it sets out {@link DEPART_AFTER} after
 * `start` and the gift is on the desk as soon as it is there.
 */
export const GIFT_LEAD = 30;
export const GIFT_TAIL = 60;
/** The robot's pace along the walkways, metres a second; a longer way is rolled faster, in at most {@link MAX_TRAVEL} seconds. */
export const ROBOT_SPEED = 1.8;
export const MAX_TRAVEL = 14;
/**
 * Seconds at the desk, and at the kitchen's counter: the arm reaches out, the gift changes hands at
 * {@link HAND_OVER}, the arm comes back.
 */
export const REACH = 2.5;
export const HAND_OVER = 1.2;
/** Seconds after `start` the robot leaves the kitchen with the gift: as long as it takes to take it off the counter. */
export const DEPART_AFTER = REACH;
/** Seconds of one sip or bite: reach for it, lift it, drink or eat, put it down, hand back. */
export const SIP_SECONDS = 4.5;
/** Of a sip, the share from which the gift is in the hand and until which it is, and while it is at the mouth. */
export const HELD_FROM = 0.18;
export const HELD_UNTIL = 0.84;
export const MOUTH_FROM = 0.38;
export const MOUTH_UNTIL = 0.66;
/** One gift is drunk in about one sip this many seconds, at least {@link MIN_SIPS} and at most {@link MAX_SIPS}. */
const SIP_EVERY = 24;
const MIN_SIPS = 3;
const MAX_SIPS = 10;
/** The first sip waits this long after the gift is on the desk, and the last ends this long before it is finished. */
const SIP_MARGIN = 2;
/** Seconds between the robot's arrival at the desk and the gift being there to have: the arm reaches out and back, and a moment. */
const SERVE_AFTER = REACH + 1.5;

/**
 * The gifts eaten piece by piece, and how many pieces are on the plate: one bite takes one piece, so it
 * is eaten in as many bites and the plate has one fewer from the moment a piece is picked up.
 */
export const PIECES: Partial<Record<GiftItem, number>> = { 'gift.baklava': 6 };

/** Whether this version draws the gift `item`. */
export function isGiftItem(item: string): item is GiftItem {
  return Object.prototype.hasOwnProperty.call(GIFTS, item);
}

/** Whether a gift is drunk or eaten. */
export function treatOf(item: GiftItem): TreatKind {
  return GIFTS[item];
}

function isNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value);
}

/**
 * The gifts as the office server sent them, leaving out any this version cannot read or draw; null
 * from a server without gifts (or one whose admin turned them off), which sends none.
 */
export function readGifts(value: unknown): OfficeGift[] | null {
  if (!Array.isArray(value)) return null;
  return value.flatMap(entry => {
    if (!entry || typeof entry !== 'object') return [];
    const { id, item, from, to, start, lasts, tokens } = entry as Record<string, unknown>;
    if (!isNumber(id) || !Number.isInteger(id) || id <= 0 || typeof item !== 'string' || !isGiftItem(item)) return [];
    if (typeof from !== 'string' || typeof to !== 'string' || !isNumber(start) || !isNumber(lasts) || lasts <= 0) return [];
    const share = isNumber(tokens) && Number.isInteger(tokens) && tokens > 0 ? { tokens } : {};
    return [{ id, item, from, to, start, lasts, ...share }];
  });
}

/** When the gift is over, robot back at its dock included, in milliseconds on the server's clock. */
export function giftEnd(gift: OfficeGift): number {
  return gift.start + (GIFT_LEAD + gift.lasts + GIFT_TAIL) * 1000;
}

/** A key that changes exactly when the gifts would be drawn differently. */
export function giftsKey(gifts: readonly OfficeGift[]): string {
  return gifts.map(gift => `${gift.id}:${gift.item}:${gift.to}:${gift.start}:${gift.lasts}`).join(';');
}

// --- the robot's way ----------------------------------------------------------------------------

/** Where the robot waits: at the end of the kitchen's counter, where the orders stand. */
export function robotDock(plan: FloorPlan): Point {
  return plan.dock;
}

/** Which way the robot faces to take an order from the counter, on its left as it looks into the room. */
export const COUNTER_FACE = -Math.PI / 2;

/** The side of the person's right hand, as a direction on the floor, for someone facing `heading`. */
function rightOf(heading: number): Point {
  return { x: -Math.cos(heading), z: Math.sin(heading) };
}

/** Where the robot stands to hand the gift over: beside the chair, on the side of the person's right hand. */
export function robotStand(home: Home): Point {
  const right = rightOf(home.heading);
  return { x: home.chair.x + right.x * STEP_ASIDE, z: home.chair.z + right.z * STEP_ASIDE };
}

/**
 * The robot's way from the kitchen to beside the chair: out to the back walkway, along it to the left
 * walkway, down that to the walkway behind the chair, along it, and in beside the chair.
 */
export function robotWay(plan: FloorPlan, home: Home): Point[] {
  const dock = robotDock(plan);
  const stand = robotStand(home);
  const behind = plan.rungs[home.rung] ?? plan.rungs[0];
  const out = { x: dock.x, z: plan.rungs[0] };
  // Behind the first row it stays on the back walkway.
  const path: Point[] = behind === plan.rungs[0]
    ? [dock, out, { x: stand.x, z: behind }, stand]
    : [dock, out, { x: plan.left, z: plan.rungs[0] }, { x: plan.left, z: behind }, { x: stand.x, z: behind }, stand];
  return path.filter((point, i) => i === 0 || Math.hypot(point.x - path[i - 1].x, point.z - path[i - 1].z) > 1e-6);
}

/** How long a way is, in metres. */
export function wayLength(way: readonly Point[]): number {
  let length = 0;
  for (let i = 0; i + 1 < way.length; i += 1) length += Math.hypot(way[i + 1].x - way[i].x, way[i + 1].z - way[i].z);
  return length;
}

/** The moments of one gift, in seconds on the server's clock. */
export interface GiftTimes {
  /** The robot turns to the counter, has the gift on its tray, leaves with it, reaches the desk, puts it down, and is back. */
  ordered: number;
  loaded: number;
  depart: number;
  arrive: number;
  placed: number;
  leave: number;
  docked: number;
  /** On the desk, from {@link served} until it is gone at {@link finished}. */
  served: number;
  finished: number;
  /** The robot leaves for the empties, reaches the desk, takes them, is back, sets them on the counter, and waits again. */
  fetch: number;
  fetchArrive: number;
  collected: number;
  fetchLeave: number;
  back: number;
  emptied: number;
  cleared: number;
  /** Seconds one way takes. */
  travel: number;
}

/** When everything of a gift happens, for a way `length` metres long. */
export function giftTimes(gift: OfficeGift, length: number): GiftTimes {
  const start = gift.start / 1000;
  const travel = Math.min(MAX_TRAVEL, length / ROBOT_SPEED);
  // The robot takes the gift as soon as it is sent and the gift is on the desk as soon as it is there,
  // at the same moments on every computer; the whole trip fits in the office server's GIFT_LEAD.
  const depart = start + DEPART_AFTER;
  const arrive = depart + travel;
  const served = arrive + SERVE_AFTER;
  const finished = served + gift.lasts;
  const fetchArrive = finished + travel;
  const back = fetchArrive + REACH + travel;
  return {
    ordered: start,
    loaded: start + HAND_OVER,
    depart,
    arrive,
    placed: arrive + HAND_OVER,
    leave: arrive + REACH,
    docked: arrive + REACH + travel,
    served,
    finished,
    fetch: finished,
    fetchArrive,
    collected: fetchArrive + HAND_OVER,
    fetchLeave: fetchArrive + REACH,
    back,
    emptied: back + HAND_OVER,
    cleared: back + REACH,
    travel,
  };
}

/** What the robot carries: the gift, the empties, or nothing. */
export type RobotLoad = 'full' | 'empty' | null;

/** Where the robot is and what it does at one moment. */
export interface RobotPose extends Point {
  /** Which way it faces, as a turn about y (0 faces +z). */
  heading: number;
  /** 0 standing still, 1 rolling. */
  moving: number;
  /** 0 the arm in, 1 stretched out over the desk or the counter. */
  reach: number;
  load: RobotLoad;
  /** Going back to the kitchen: the same way reversed. */
  returning: boolean;
  /** In the kitchen, taking the gift off the counter or setting the empties down on it. */
  kitchen: boolean;
}

function smooth(x: number): number {
  const s = Math.min(1, Math.max(0, x));
  return s * s * (3 - 2 * s);
}

function angleTo(from: number, to: number): number {
  const tau = Math.PI * 2;
  return ((((to - from + Math.PI) % tau) + tau) % tau) - Math.PI;
}

/** The point `distance` along `way`, and the heading of the piece it is on. */
function along(way: readonly Point[], distance: number): { point: Point; heading: number } {
  let left = Math.max(0, distance);
  for (let i = 0; i + 1 < way.length; i += 1) {
    const a = way[i];
    const b = way[i + 1];
    const piece = Math.hypot(b.x - a.x, b.z - a.z);
    if (left <= piece || i + 2 === way.length) {
      const share = piece > 0 ? Math.min(1, left / piece) : 1;
      return { point: { x: a.x + (b.x - a.x) * share, z: a.z + (b.z - a.z) * share }, heading: Math.atan2(b.x - a.x, b.z - a.z) };
    }
    left -= piece;
  }
  const last = way[way.length - 1] ?? { x: 0, z: 0 };
  return { point: { ...last }, heading: 0 };
}

/** How far the arm is out, `into` seconds after it began to turn to where a gift changes hands. */
function reachAt(into: number): number {
  return smooth((into - 0.2) / 0.8) * (1 - smooth((into - HAND_OVER - 0.15) / 0.9));
}

/** The robot at its dock, `into` seconds into taking a gift off the counter or setting empties down on it. */
function atCounter(dock: Point, into: number): Omit<RobotPose, 'load'> {
  const turned = smooth(into / 0.45) * (1 - smooth((into - REACH + 0.45) / 0.45));
  return { ...dock, heading: COUNTER_FACE * turned, moving: 0, reach: reachAt(into), returning: false, kitchen: true };
}

/** The robot on one trip: out along `way`, a while at the desk facing `face`, and back. */
function trip(way: readonly Point[], face: number, times: { depart: number; arrive: number; leave: number; docked: number }, t: number): Omit<RobotPose, 'load' | 'kitchen'> {
  const length = wayLength(way);
  const travel = times.arrive - times.depart;
  const speed = travel > 0 ? length / travel : 0;
  const ease = (into: number, total: number) => Math.min(1, into / 0.35, (total - into) / 0.35);
  if (t < times.arrive) {
    const into = t - times.depart;
    const at = along(way, into * speed);
    return { ...at.point, heading: at.heading, moving: Math.max(0, ease(into, travel)), reach: 0, returning: false };
  }
  if (t < times.leave) {
    const last = along(way, length).heading;
    const turn = angleTo(last, face);
    const into = t - times.arrive;
    const stand = way[way.length - 1];
    // Turns to the desk, stretches the arm out over it, and draws it back as the gift changes hands.
    const reach = reachAt(into);
    return { x: stand.x, z: stand.z, heading: last + turn * smooth(into / 0.45), moving: 0, reach, returning: false };
  }
  const back = way.slice().reverse();
  const into = t - times.leave;
  const at = along(back, into * speed);
  return { ...at.point, heading: at.heading, moving: Math.max(0, ease(into, times.docked - times.leave)), reach: 0, returning: true };
}

/**
 * Where the robot of a gift is at `t` (seconds on the server's clock), and what it carries; null while
 * it waits in the kitchen. `face` is which way the person at the desk faces: the robot faces the desk too.
 */
export function robotAt(way: readonly Point[], face: number, times: GiftTimes, t: number): RobotPose | null {
  if (way.length === 0) return null;
  if (t >= times.ordered && t < times.depart) return { ...atCounter(way[0], t - times.ordered), load: t >= times.loaded ? 'full' : null };
  if (t >= times.back && t < times.cleared) return { ...atCounter(way[0], t - times.back), load: t < times.emptied ? 'empty' : null };
  if (t >= times.depart && t < times.docked) {
    const pose = trip(way, face, { depart: times.depart, arrive: times.arrive, leave: times.leave, docked: times.docked }, t);
    return { ...pose, kitchen: false, load: t < times.placed ? 'full' : null };
  }
  if (t >= times.fetch && t < times.back) {
    const pose = trip(way, face, { depart: times.fetch, arrive: times.fetchArrive, leave: times.fetchLeave, docked: times.back }, t);
    return { ...pose, kitchen: false, load: t >= times.collected ? 'empty' : null };
  }
  return null;
}

// --- sips -----------------------------------------------------------------------------------------

/**
 * When each sip or bite of a gift begins, seconds on the server's clock: one in each equal part of its
 * time on the desk, somewhere in that part, so the person picks it up now and then rather than on a
 * beat. The same on every computer.
 */
export function sipsOf(gift: OfficeGift, times: Pick<GiftTimes, 'served' | 'finished'>): number[] {
  const first = times.served + SIP_MARGIN;
  const room = times.finished - SIP_MARGIN - SIP_SECONDS - first;
  if (room <= 0) return [first];
  const pieces = isGiftItem(gift.item) ? PIECES[gift.item] : undefined;
  const count = pieces ?? Math.min(MAX_SIPS, Math.max(MIN_SIPS, Math.round(gift.lasts / SIP_EVERY)));
  const width = room / count;
  const random = seeded(walkSeed(0x6966, gift.start / 1000, gift.id));
  const sips: number[] = [];
  for (let i = 0; i < count; i += 1) {
    const slack = Math.max(0, width - SIP_SECONDS * 0.5);
    sips.push(first + i * width + random() * Math.min(slack, width));
  }
  // Never two at once, whatever the slack: each waits for the one before to be over.
  for (let i = 1; i < sips.length; i += 1) sips[i] = Math.max(sips[i], sips[i - 1] + SIP_SECONDS + 0.5);
  return sips;
}

/** The sip under way at `t`: which, and how far into it (0 to 1); null between sips. */
export function sipAt(sips: readonly number[], t: number): { index: number; phase: number } | null {
  for (let i = 0; i < sips.length; i += 1) {
    if (t >= sips[i] && t < sips[i] + SIP_SECONDS) return { index: i, phase: (t - sips[i]) / SIP_SECONDS };
  }
  return null;
}

/** How much of the gift is left at `t`, 1 full to 0 gone: each sip takes its share while it is at the mouth. */
export function levelAt(sips: readonly number[], times: Pick<GiftTimes, 'finished'>, t: number): number {
  if (sips.length === 0 || t >= times.finished) return t >= times.finished ? 0 : 1;
  let taken = 0;
  for (const sip of sips) {
    const phase = (t - sip) / SIP_SECONDS;
    taken += smooth((phase - MOUTH_FROM) / (MOUTH_UNTIL - MOUTH_FROM));
  }
  return Math.max(0, 1 - taken / sips.length);
}

/**
 * How many bites of a gift eaten piece by piece have taken their piece from the plate at `t`: a piece
 * leaves the plate when the hand picks it up, and every one is gone once the gift is finished.
 */
export function takenAt(sips: readonly number[], times: Pick<GiftTimes, 'finished'>, t: number): number {
  if (t >= times.finished) return sips.length;
  return sips.filter(sip => t >= sip + HELD_FROM * SIP_SECONDS).length;
}

/** Where the gift is at `t`: on the kitchen's counter, the robot's tray, the desk (in the hand while a sip has it), or nowhere. */
export function giftWhere(times: GiftTimes, t: number): 'counter' | 'tray' | 'desk' | null {
  if (t >= times.ordered && t < times.loaded) return 'counter';
  if (t >= times.loaded && t < times.placed) return 'tray';
  if (t >= times.placed && t < times.collected) return 'desk';
  if (t >= times.collected && t < times.emptied) return 'tray';
  // The empties stand there until the robot has turned away.
  if (t >= times.emptied && t < times.cleared) return 'counter';
  return null;
}

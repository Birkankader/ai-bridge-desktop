import * as THREE from 'three';
import { secondsOnTarget } from './acts';
import { Chase, type OutsideView } from './chase';
import { SEAT_HEIGHT, type Character } from './character';
import type { Gesture } from './gestures';
import type { RoomPlace } from './lounge';
import { TURN_STEP, turnedFootprint, type Footprint } from './places';
import { BALL_MAX, gather, HEAP_BALL, paceIn, SNOW_DEEP } from './snowfall';
import {
  addPlace, createBody, DRAWN_LATE, findWay, holdIn, placeOn, pushOut, ROAM_RADIUS, ROAM_SPEED, RUN_SPEED, stepBody, stride,
  type Body, type Doing, type Roamer, type RoamFloor, type RoamPose, type Track,
} from './roam';
import {
  ballOf, ballTarget, EMOTES, isUseKind, nearestUse, seatNear, secondsOf, SELF, sideAt, spotOf, type Emote, type UseKind, type UsePlace, type UseSpot,
} from './uses';
import type { BoardSide } from './whiteboard';
import { angleTo, poseAt, walkHome, type Follower, type Home, type Point, type Pose, type Walk } from './wander';

/**
 * Everyone who walks freely in the room (roam.ts), as this computer shows it. The user's own figure goes
 * where the keys or a click say, uses what stands there (uses.ts), carries the office's things about and
 * at New Year pushes a snowball through the snow, which grows as it goes, and puts it down or on a snowman;
 * everyone else's glides along the places the office server passed on. Whoever stops walking goes back to
 * their chair by themselves. The scene owns the room and asks this class, figure by figure and frame by
 * frame, where someone is; this class asks the scene ({@link RoamHost}) what stands where. Everything here
 * is in the office's own floor coordinates, from the left and the back wall, which stay put as it grows.
 */

/** A person's figure, for moving it. */
export interface RoamFigure {
  id: string;
  home: Home;
  follower: Follower;
  character: Character;
}

/** A thing bought for the office as it is drawn. */
export interface HeldThing {
  item: string;
  footprint: Footprint;
  turn: number;
}

/** Why something the user walks for did not work out. */
export type RoamRefusal = 'blocked' | 'taken' | 'noPlace' | 'noSnowHere' | 'noStand';

/** What walking freely needs of the room. */
export interface RoamHost {
  /** The back left corner of the desks' floor in the room's coordinates. */
  origin(): Point;
  /** What is in the way on the floor, and what there is to use, as drawn now. */
  floor(): RoamFloor;
  places(): readonly UsePlace[];
  figure(id: string): RoamFigure | null;
  /** The id of the user's own figure. */
  mine(): string | null;
  /** What the room shows from outside, and the canvas's width over its height. */
  outside(azimuth?: number): OutsideView;
  aspect(): number;
  thing(id: number): HeldThing | null;
  /** Whether the user may carry the thing to another place. */
  mayCarry(id: number): boolean;
  /** Draws a carried thing `y` above the floor. */
  moveThing(id: number, at: Point & { y: number; turn: number }): void;
  /** Tips a rocking chair. */
  tipThing(id: number, tip: number): void;
  /** Where the thing would stand when put down at `at`, in the room's own terms and on the floor. */
  settle(id: number, at: Point, turn: number): { place: RoomPlace; at: Point } | null;
  /** The things drawn again: one was taken up or put down. */
  redrawThings(): void;
  /** Puts a thing down for everyone. */
  put(id: number, place: RoomPlace): void;
  /** Turns a lamp or the fire on or off for everyone. */
  toggle(id: number): void;
  /** Opens what the page has for a target: the songs, a match, the gifts for a person, one face of a whiteboard. */
  open(target: string, side?: BoardSide): void;
  /** How deep the snow lies at a point, metres; 0 for none. */
  snowAt(at: Point): number;
  /** Whether the user can build with the snow now. */
  mayBuild(): boolean;
  /** Draws the ball someone pushes, turned `rolled` radians, and clears the snow under it; null takes it away. */
  showBall(id: string, ball: (Point & { r: number; heading: number; rolled: number }) | null): void;
  /** Whether a ball there is beside a snowman it would go on: that snowman's id. */
  ballOnto(at: Point, r: number): number | null;
  /** Puts a ball down for everyone; false where it cannot stand. */
  putBall(at: Point, r: number): boolean;
  /** Sends the snow plough out. */
  callPlow(): void;
  /** Something the user walks for did not work out. */
  refuse(why: RoamRefusal): void;
  /** The user's figure stopped walking freely. */
  ended(): void;
  /** What the outline of a carried thing is drawn in. */
  scene: THREE.Object3D;
}

/** What the page shows while the user walks. */
export interface RoamState {
  /** What is in reach, for the prompt. */
  near: {
    target: string;
    /** What one does there; null for what opens something of the page's own. */
    kind: UseKind | null;
    menu: UsePlace['rule']['menu'] | null;
    item: string | null;
    /** Whether it can be carried away. */
    carry: boolean;
  } | null;
  /** What the figure does now. */
  doing: UseKind | null;
  /** The catalog's id of what it carries, and whether that can be put down here. */
  carrying: { item: string; fits: boolean } | null;
  /** The snowball it pushes: how big of the biggest, in tenths, and whether it would go on the snowman beside it. */
  ball: { size: number; onto: boolean } | null;
  /** Whether a snowball can be rolled where it stands. */
  snow: boolean;
  running: boolean;
}

/** What each use looks like. A use that sits only has none; water, a drink and a look out have acts of their own. */
const GESTURE_OF: Readonly<Partial<Record<UseKind, Gesture>>> = {
  piano: 'piano', stretch: 'stretch', write: 'write', read: 'read', warm: 'warm', switch: 'press', feed: 'feed',
  dance: 'dance', arcade: 'arcade', check: 'think', look: 'think', pat: 'pat', wave: 'wave', clap: 'clap', cheer: 'cheer',
  call: 'press', roll: 'push',
};
/** Seconds to sit down in a seat and to get up from it, and to glide into where someone is first seen. */
const SEAT_SECONDS = 0.65;
const JOIN_SECONDS = 0.7;
/** How high a carried thing hangs, and how far its near edge is from the figure's middle. */
const CARRY_HEIGHT = 0.34;
const CARRY_OFF = 0.3;
/** A thing is put down at most this far from where it hangs. */
const PUT_REACH = 1.4;
/** A ball starts this big, and its near edge is this far from the middle of whoever pushes it. */
const BALL_START = 0.1;
const PUSH_OFF = 0.17;
/** Snow thinner than this makes no ball. */
const SNOW_LEAST = SNOW_DEEP * 0.15;
/** Seconds between two looks for where it would stand and for what is in reach. */
const LOOK_EVERY = 0.1;
/** Seconds a thing stays where someone put it down until the server says its new place. */
const LINGER = 2.5;
/** Seconds without a key, a click or a use after which the figure goes back to its desk by itself. */
export const IDLE_END = 600;
/** Metres left of a way past which the figure runs. */
const RUN_FROM = 6;
const TAU = Math.PI * 2;

const KEYS: Readonly<Record<string, Point>> = {
  KeyW: { x: 0, z: 1 }, ArrowUp: { x: 0, z: 1 },
  KeyS: { x: 0, z: -1 }, ArrowDown: { x: 0, z: -1 },
  KeyA: { x: -1, z: 0 }, ArrowLeft: { x: -1, z: 0 },
  KeyD: { x: 1, z: 0 }, ArrowRight: { x: 1, z: 0 },
};

/** Whether a key walks. */
export function isWalkKey(code: string): boolean {
  return Object.prototype.hasOwnProperty.call(KEYS, code);
}

function smooth(x: number): number {
  const c = Math.min(1, Math.max(0, x));
  return c * c * (3 - 2 * c);
}

/** From how a figure stood to how it stands now, over a moment. */
interface Mix {
  from: Pose;
  t: number;
}

/** Draws `pose` part of the way from where the figure was; the mix once it is over is let go of. */
function mixInto(pose: Pose, mix: Mix | null, dt: number): Mix | null {
  if (!mix) return null;
  mix.t += dt / JOIN_SECONDS;
  if (mix.t >= 1) return null;
  const s = smooth(mix.t);
  const { from } = mix;
  pose.x = from.x + (pose.x - from.x) * s;
  pose.z = from.z + (pose.z - from.z) * s;
  pose.heading = from.heading + angleTo(from.heading, pose.heading) * s;
  pose.stand = from.stand + (pose.stand - from.stand) * s;
  return mix;
}

interface Using {
  kind: UseKind;
  target: string;
  started: number;
  /** Null for as long as one stays. */
  seconds: number | null;
  /** What happens once in the middle of it did. */
  fired: boolean;
}

/** The user's own figure while it walks freely. */
interface Mine {
  body: Body;
  keys: Set<string>;
  run: boolean;
  way: Point[];
  /** What it does once it is there. */
  then: { target: string; spot: UseSpot; carry: boolean; side?: BoardSide } | null;
  /** Set once it stands at the spot and turns to the thing. */
  aligning: number;
  using: Using | null;
  /** The seat under it, kept while it gets up, and how far down it is, 0 to 1. */
  seat: (Point & { y: number; heading: number }) | null;
  sitting: number;
  carry: { id: number; item: string; turn: number; footprint: Footprint; to: { place: RoomPlace; at: Point } | null } | null;
  push: { r: number; at: Point; rolled: number; onto: number | null } | null;
  /** Whether there is snow to roll a ball of where it stands, as last looked. */
  snow: boolean;
  mix: Mix | null;
  lastInput: number;
  lastLook: number;
  /** Where it was when it last got on, to give up a way it cannot go. */
  stuck: { x: number; z: number; at: number; tries: number };
}

/** Someone else who walks freely. */
interface Other {
  track: Track;
  /** Its legs, and where it was drawn last. */
  legs: { walk: number; step: number };
  last: Point | null;
  sitting: number;
  lift: number;
  doing: Doing | null;
  carry: number | null;
  /** The ball it pushes, where that was last drawn and how far it has turned. */
  ball: { r: number; at: Point; rolled: number } | null;
  mix: Mix | null;
}

/** Someone on the way back to their chair. */
interface Homing {
  walk: Walk;
  mix: Mix | null;
}

export class Roaming {
  /** Told whenever what the page shows of the walk changed. */
  onChange: ((state: RoamState) => void) | null = null;
  private readonly host: RoamHost;
  private me: Mine | null = null;
  private chase: Chase | null = null;
  private readonly others = new Map<string, Other>();
  private readonly homing = new Map<string, Homing>();
  /** Things someone else just put down, held where they were until the server says where they stand. */
  private readonly lingering = new Map<number, number>();
  /** How far the server's clock is ahead of this one's by its own answers, in ms: the quickest answer knows best. */
  private ahead: number | null = null;
  private stateKey = '';
  private readonly mark: THREE.Mesh;
  private readonly arrow: THREE.Mesh;
  private readonly markMaterial = new THREE.MeshBasicMaterial({ color: '#ffcf4d', transparent: true, opacity: 0.55, depthWrite: false });
  private readonly origin: Point;

  constructor(host: RoamHost) {
    this.host = host;
    this.origin = { ...host.origin() };
    // Where a carried thing would stand: its outline on the floor, an arrow at its front.
    this.mark = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), this.markMaterial);
    this.arrow = new THREE.Mesh(new THREE.CircleGeometry(0.12, 3), this.markMaterial);
    for (const mesh of [this.mark, this.arrow]) {
      mesh.rotation.x = -Math.PI / 2;
      mesh.renderOrder = 2;
    }
    this.arrow.rotation.z = -Math.PI / 2;
    this.markGroup.add(this.mark, this.arrow);
    this.markGroup.visible = false;
    host.scene.add(this.markGroup);
  }

  private readonly markGroup = new THREE.Group();

  // --- what the scene asks ---------------------------------------------------------------------------

  /** Whether the user's own figure walks freely. */
  get active(): boolean {
    return this.me !== null;
  }

  /** The camera behind the user's figure, coming in and going out included; null for the room's own. */
  get camera(): THREE.PerspectiveCamera | null {
    return this.chase?.camera ?? null;
  }

  get view(): Chase | null {
    return this.chase;
  }

  /** Whether anyone moves by this class now, so frames follow quickly. */
  get lively(): boolean {
    return this.me !== null || this.chase !== null;
  }

  /** Whether a person's figure is this class's to place: walking freely, or on its way back from it. */
  holds(id: string): boolean {
    return (this.me !== null && id === this.host.mine()) || this.others.has(id) || this.homing.has(id);
  }

  /** The things in someone's hands, or just put down by someone: they stand nowhere. */
  carried(): Set<number> {
    const ids = new Set(this.lingering.keys());
    if (this.me?.carry) ids.add(this.me.carry.id);
    for (const other of this.others.values()) if (other.carry !== null) ids.add(other.carry);
    return ids;
  }

  /** Whether the user carries something: the whole floor it may be put down on is shown. */
  get carrying(): boolean {
    return this.me?.carry != null;
  }

  /** Whether someone who walks freely is within `box` of the office's floor. */
  anyoneIn(box: { minX: number; maxX: number; minZ: number; maxZ: number }): boolean {
    const inside = (at: Point | null) => at !== null && at.x >= box.minX && at.x <= box.maxX && at.z >= box.minZ && at.z <= box.maxZ;
    if (this.me && inside(this.me.body)) return true;
    const origin = this.host.origin();
    if (this.homing.size > 0) {
      for (const id of this.homing.keys()) {
        const pose = this.host.figure(id)?.follower.pose;
        if (pose && inside({ x: pose.x - origin.x, z: pose.z - origin.z })) return true;
      }
    }
    return [...this.others.values()].some(other => inside(other.last ?? other.track.places[other.track.places.length - 1] ?? null));
  }

  /** The server said a thing's place anew. */
  thingPlaced(id: number): void {
    this.lingering.delete(id);
  }

  // --- the user's own walk ---------------------------------------------------------------------------

  /** The user's figure gets up and walks freely; false when it is not in the room. */
  start(now: number): boolean {
    if (this.me) return true;
    const id = this.host.mine();
    const figure = id === null ? null : this.host.figure(id);
    if (!figure || id === null) return false;
    this.homing.delete(id);
    this.others.delete(id);
    const origin = this.host.origin();
    const { pose } = figure.follower;
    // Up beside the chair, or on from where the figure happens to walk.
    const from = pose.stand > 0.5 ? pose : figure.home.side;
    const at = pushOut(this.host.floor(), { x: from.x - origin.x, z: from.z - origin.z });
    const body = createBody(at, pose.heading);
    this.me = {
      body, keys: new Set(), run: false, way: [], then: null, aligning: 0, using: null, seat: null, sitting: 0, carry: null, push: null, snow: false,
      mix: { from: { ...pose }, t: 0 }, lastInput: now, lastLook: 0, stuck: { x: at.x, z: at.z, at: now, tries: 0 },
    };
    Object.assign(this.origin, origin);
    this.chase = new Chase(this.host.outside(), { x: at.x + origin.x, z: at.z + origin.z });
    this.stateKey = '';
    return true;
  }

  /** The figure goes back to its desk; what it carries goes back where it stood. */
  stop(): void {
    const me = this.me;
    if (!me) return;
    this.cancelCarry();
    this.letBallGo();
    this.me = null;
    this.markGroup.visible = false;
    const id = this.host.mine();
    const figure = id === null ? null : this.host.figure(id);
    if (figure) this.goHome(figure);
    this.chase?.leave(this.host.outside(this.chase.azimuth));
    this.stateKey = '';
    this.host.ended();
  }

  /** Everything at once as the room has it without anyone walking: it is drawn still, or gone. */
  clear(): void {
    if (this.me) {
      this.cancelCarry();
      this.letBallGo();
      this.me = null;
      this.host.ended();
    }
    this.markGroup.visible = false;
    this.chase = null;
    for (const [id, other] of this.others) if (other.ball) this.host.showBall(id, null);
    this.others.clear();
    this.homing.clear();
    this.lingering.clear();
  }

  dispose(): void {
    this.onChange = null;
    this.me = null;
    this.chase = null;
    this.markGroup.removeFromParent();
    this.mark.geometry.dispose();
    this.arrow.geometry.dispose();
    this.markMaterial.dispose();
  }

  /** A walking key goes down or up; Shift runs. */
  key(code: string, down: boolean, now: number): void {
    const me = this.me;
    if (!me) return;
    if (down) {
      me.keys.add(code);
      me.lastInput = now;
    } else {
      me.keys.delete(code);
    }
  }

  setRun(run: boolean): void {
    if (this.me) this.me.run = run;
  }

  /** Every key let go of: the window lost the keyboard. */
  releaseKeys(): void {
    if (!this.me) return;
    this.me.keys.clear();
    this.me.run = false;
  }

  /** Walks to a point of the office's floor. */
  walkTo(point: Point, now: number): void {
    const me = this.me;
    if (!me) return;
    me.lastInput = now;
    this.standUp();
    const way = findWay(this.host.floor(), me.body, point);
    if (!way) {
      this.host.refuse('blocked');
      return;
    }
    this.setWay(way, null, now);
  }

  /**
   * Walks to what is at `target`, if it is not in reach yet, and uses it, or with `carry` takes it up. Of a
   * whiteboard with two faces it is `side`, else the one the figure comes to.
   */
  use(target: string, now: number, carry = false, side?: BoardSide): boolean {
    const me = this.me;
    if (!me) return false;
    const place = this.host.places().find(p => p.target === target);
    if (!place) return false;
    me.lastInput = now;
    if (place.rule.menu === 'home') {
      this.stop();
      return true;
    }
    // A ball is pushed on to a snowman; anything else takes both hands.
    if (me.push && place.rule.menu !== 'snowman') this.letBallGo();
    this.standUp();
    const floor = this.host.floor();
    const spot = spotOf(place, me.body, floor, this.seatsTaken(), side);
    const face = place.rule.from === 'sides' ? side ?? sideAt(place.box, spot ?? me.body) : undefined;
    // What the page opens needs nobody to stand there: a whiteboard in a full corner is still read and written on.
    const opens = place.rule.menu !== undefined && !carry && !me.push;
    if (!spot) {
      if (opens) this.open(target, face);
      else this.host.refuse(place.rule.seats ? 'taken' : 'blocked');
      return opens;
    }
    if (place.rule.menu && !place.rule.kind && !carry && !me.push && Math.hypot(spot.x - me.body.x, spot.z - me.body.z) < 1) {
      this.open(target, face);
      return true;
    }
    const way = findWay(floor, me.body, spot);
    if (!way) {
      if (opens) this.open(target, face);
      else this.host.refuse('blocked');
      return opens;
    }
    this.setWay(way, { target, spot, carry, side: face }, now);
    return true;
  }

  private open(target: string, side?: BoardSide): void {
    if (side) this.host.open(target, side);
    else this.host.open(target);
  }

  /** Uses what is in reach; what the figure does already ends instead. */
  useNear(now: number): void {
    const me = this.me;
    if (!me) return;
    me.lastInput = now;
    if (me.carry) {
      this.putDown();
      return;
    }
    if (me.push) {
      this.putBall();
      return;
    }
    if (me.using) {
      this.standUp();
      return;
    }
    const near = this.near(me);
    if (near) this.use(near.target, now);
  }

  /** Waves, dances, claps or cheers where the figure stands. */
  emote(kind: Emote, now: number): void {
    const me = this.me;
    if (!me || me.carry || me.push || !EMOTES.includes(kind)) return;
    me.lastInput = now;
    const again = me.using?.kind === kind && me.using.target === SELF;
    this.standUp();
    me.way = [];
    me.then = null;
    if (!again) me.using = { kind, target: SELF, started: now, seconds: secondsOf(kind, null), fired: true };
  }

  /** Takes up the thing in reach, or `id`; true when it is in the figure's hands. */
  pickUp(now: number, id?: number): boolean {
    const me = this.me;
    if (!me || me.carry || me.push) return false;
    me.lastInput = now;
    const wanted = id ?? this.near(me)?.thing;
    if (wanted === undefined || !this.host.mayCarry(wanted) || this.carried().has(wanted)) return false;
    const thing = this.host.thing(wanted);
    if (!thing) return false;
    this.standUp();
    me.way = [];
    me.then = null;
    // It keeps the way it is turned as the figure turns with it, to the nearest step.
    const turn = Math.round((thing.turn - me.body.heading) / TURN_STEP) * TURN_STEP;
    me.carry = { id: wanted, item: thing.item, turn, footprint: thing.footprint, to: null };
    me.lastLook = 0;
    this.host.redrawThings();
    return true;
  }

  /** Turns the thing carried a step: 1 anticlockwise seen from above, -1 clockwise. */
  turnCarried(direction: 1 | -1, now: number): void {
    const me = this.me;
    if (!me?.carry) return;
    me.lastInput = now;
    me.carry.turn += direction * TURN_STEP;
    me.lastLook = 0;
  }

  /** Puts the thing carried down where its outline is; false when it has no room there. */
  putDown(): boolean {
    const me = this.me;
    const carry = me?.carry;
    if (!me || !carry) return false;
    if (!carry.to) {
      this.host.refuse('noPlace');
      return false;
    }
    me.carry = null;
    this.markGroup.visible = false;
    this.host.put(carry.id, carry.to.place);
    this.host.redrawThings();
    return true;
  }

  /** The thing carried goes back where it stood. */
  cancelCarry(): boolean {
    const me = this.me;
    if (!me?.carry) return false;
    me.carry = null;
    this.markGroup.visible = false;
    this.host.redrawThings();
    return true;
  }

  /** Whether the user pushes a snowball. */
  get pushing(): boolean {
    return this.me?.push != null;
  }

  /** Starts a snowball before the figure, `r` big, or puts down the one it pushes. */
  rollBall(now: number, r = BALL_START): void {
    const me = this.me;
    if (!me || me.carry || !this.host.mayBuild()) return;
    me.lastInput = now;
    if (me.push) {
      this.putBall();
      return;
    }
    if (r === BALL_START && !this.snowBefore(me)) {
      this.host.refuse('noSnowHere');
      return;
    }
    this.standUp();
    me.way = [];
    me.then = null;
    me.push = { r, at: this.ballPoint(me, r), rolled: 0, onto: null };
  }

  /** Puts the ball pushed down where it is, or on the snowman beside it; false where it cannot stand. */
  putBall(): boolean {
    const push = this.me?.push;
    if (!push) return false;
    if (!this.host.putBall(push.at, push.r)) {
      this.host.refuse('noStand');
      return false;
    }
    this.letBallGo();
    return true;
  }

  /** The ball pushed falls apart. */
  private letBallGo(): boolean {
    const me = this.me;
    if (!me?.push) return false;
    me.push = null;
    const id = this.host.mine();
    if (id !== null) this.host.showBall(id, null);
    return true;
  }

  /** Where a ball of radius `r` is before the figure, off whatever is in its way. */
  private ballPoint(me: Mine, r: number): Point {
    const { body } = me;
    const off = PUSH_OFF + r;
    return ballSpot(this.host.floor(), { x: body.x + Math.sin(body.heading) * off, z: body.z + Math.cos(body.heading) * off }, r);
  }

  private snowBefore(me: Mine): boolean {
    return this.host.snowAt(this.ballPoint(me, BALL_START)) >= SNOW_LEAST || this.host.snowAt(me.body) >= SNOW_LEAST;
  }

  /** Escape: lets go of what is carried or pushed, else gets up, else goes back to the desk. */
  back(now: number): void {
    const me = this.me;
    if (!me) return;
    me.lastInput = now;
    if (this.cancelCarry() || this.letBallGo()) return;
    if (me.using || me.then || me.way.length > 0) {
      this.standUp();
      me.way = [];
      me.then = null;
      return;
    }
    this.stop();
  }

  /** Where the user's figure is, as it is sent; null while it sits at its desk. */
  sent(): RoamPose | null {
    const me = this.me;
    if (!me) return null;
    const { body, using, seat, push } = me;
    const round = (value: number) => Math.round(value * 1000) / 1000 || 0;
    const at = using && seat ? seat : body;
    const heading = using && seat ? seat.heading : body.heading;
    return {
      x: round(at.x), z: round(at.z), heading: round(Math.atan2(Math.sin(heading), Math.cos(heading))),
      doing: push ? { kind: 'roll', target: ballTarget(push.r) } : using ? { kind: using.kind, target: using.target } : undefined,
      carry: me.carry?.id,
    };
  }

  /** Whether the user's figure moves now, so its place is sent often. */
  get moving(): boolean {
    const me = this.me;
    return me !== null && (me.body.walk > 0.02 || me.sitting % 1 !== 0 || me.aligning > 0);
  }

  // --- everyone else ---------------------------------------------------------------------------------

  /**
   * Everyone who walks freely, as an answer of the server lists them, and when it answered (ms on its
   * clock). Whoever is gone from the list goes back to their chair.
   */
  setRoamers(roamers: readonly Roamer[], nowMs?: number): void {
    if (nowMs !== undefined && Number.isFinite(nowMs)) {
      const heard = nowMs - Date.now();
      this.ahead = this.ahead === null || heard > this.ahead || this.ahead - heard > 5000 ? heard : this.ahead + (heard - this.ahead) * 0.01;
    }
    const mine = this.host.mine();
    const there = new Set<string>();
    let redraw = false;
    for (const roamer of roamers) {
      if (roamer.id === mine) {
        // From another window of the user's: this one shows it as anyone's, unless it walks here itself.
        if (this.me) continue;
      }
      there.add(roamer.id);
      let other = this.others.get(roamer.id);
      if (!other) {
        const pose = this.host.figure(roamer.id)?.follower;
        other = {
          track: { places: [] }, legs: { walk: 0, step: 0 }, last: null, sitting: 0, lift: 0, doing: null, carry: null, ball: null,
          mix: pose?.joined ? { from: { ...pose.pose }, t: 0 } : null,
        };
        this.others.set(roamer.id, other);
        this.homing.delete(roamer.id);
      }
      addPlace(other.track, roamer);
    }
    for (const [id, other] of this.others) {
      if (there.has(id)) continue;
      this.others.delete(id);
      if (other.carry !== null) {
        this.lingering.delete(other.carry);
        redraw = true;
      }
      if (other.ball) this.host.showBall(id, null);
      const figure = this.host.figure(id);
      if (figure) this.goHome(figure);
    }
    if (redraw) this.host.redrawThings();
  }

  /** Whether anyone else walked lately, so the server is asked often. */
  othersMove(): boolean {
    const now = this.serverNow();
    return [...this.others.values()].some(({ track }) => {
      const last = track.places[track.places.length - 1];
      return last !== undefined && now - last.at < 4000;
    });
  }

  get othersCount(): number {
    return this.others.size;
  }

  private serverNow(): number {
    return Date.now() + (this.ahead ?? 0);
  }

  // --- frames ----------------------------------------------------------------------------------------

  /** The user's own figure and the camera behind it, before the figures are drawn. */
  step(now: number, dt: number): void {
    const origin = this.host.origin();
    if (origin.x !== this.origin.x || origin.z !== this.origin.z) {
      this.chase?.shift(origin.x - this.origin.x, origin.z - this.origin.z);
      Object.assign(this.origin, origin);
    }
    for (const [id, until] of this.lingering) {
      if (now < until) continue;
      this.lingering.delete(id);
      this.host.redrawThings();
    }
    const me = this.me;
    if (me && now - me.lastInput > IDLE_END) {
      this.stop();
    } else if (me) {
      this.stepMine(me, now, dt);
    }
    if (!this.chase) return;
    const at = this.me ? this.minePose(this.me) : this.myDrawn();
    const speed = this.me ? Math.hypot(this.me.body.vx, this.me.body.vz) : 0;
    this.chase.update(dt, { x: at.x + origin.x, z: at.z + origin.z }, at.heading, speed, this.host.aspect(), this.me?.sitting ?? 0);
    if (this.chase.gone) this.chase = null;
  }

  /** Where the user's figure is drawn once it no longer walks freely, on the office's floor. */
  private myDrawn(): Point & { heading: number } {
    const id = this.host.mine();
    const pose = id === null ? null : this.host.figure(id)?.follower.pose;
    const origin = this.host.origin();
    return pose ? { x: pose.x - origin.x, z: pose.z - origin.z, heading: pose.heading } : { x: 0, z: 0, heading: 0 };
  }

  /**
   * Places the figure of someone who walks freely or comes back from it; false for everyone else, who
   * the scene places. `now` is on the server's clock, in seconds.
   */
  place(figure: RoamFigure, now: number, dt: number): boolean {
    const { id, follower, character } = figure;
    const { motion } = character;
    const origin = this.host.origin();
    const pose = follower.pose;
    const me = this.me;
    if (me && id === this.host.mine()) {
      const mine = this.minePose(me);
      Object.assign(pose, mine, { x: mine.x + origin.x, z: mine.z + origin.z });
      me.mix = mixInto(pose, me.mix, dt);
      motion.lift = me.seat ? me.seat.y - SEAT_HEIGHT : 0;
      this.perform(character, me.push ? PUSHING : me.using, me.carry !== null, me.sitting > 0.7, now);
      this.settled(follower);
      return true;
    }
    const other = this.others.get(id);
    if (other) {
      this.placeOther(other, figure, now, dt);
      this.settled(follower);
      return true;
    }
    const homing = this.homing.get(id);
    if (!homing) return false;
    if (now >= homing.walk.end) {
      this.homing.delete(id);
      follower.shown = null;
      return false;
    }
    poseAt(homing.walk, figure.home, now, pose);
    homing.mix = mixInto(pose, homing.mix, dt);
    this.perform(character, null, false, false, now);
    this.settled(follower);
    return true;
  }

  /** Nothing of the room's own walks goes on under a free one, and none is taken up in the middle after it. */
  private settled(follower: Follower): void {
    follower.shown = null;
    follower.joined = true;
  }

  /** Sends a figure back to its chair from where it is drawn, by itself on every computer. */
  private goHome(figure: RoamFigure): void {
    const origin = this.host.origin();
    const { pose } = figure.follower;
    const side = figure.home.side;
    if (Math.hypot(pose.x - figure.home.chair.x, pose.z - figure.home.chair.z) < 0.05 && pose.stand < 0.5) return;
    const floor = this.host.floor();
    const from = pushOut(floor, { x: pose.x - origin.x, z: pose.z - origin.z });
    const way = findWay(floor, from, { x: side.x - origin.x, z: side.z - origin.z }) ?? [];
    const path = [from, ...way].map(p => ({ x: p.x + origin.x, z: p.z + origin.z }));
    // The very spot beside the chair last, whatever stands near it.
    path.push({ x: side.x, z: side.z });
    const heading = pose.heading;
    const now = this.nowOf?.() ?? Date.now() / 1000;
    this.homing.set(figure.id, {
      walk: walkHome(figure.home, path, heading, now, `home:${figure.id}`),
      mix: { from: { ...pose }, t: 0 },
    });
  }

  /** The scene's clock, for a walk that starts between two frames. */
  nowOf: (() => number) | null = null;

  /** What a figure does with its hands and body while it uses something. */
  private perform(character: Character, using: Using | Doing | null, carries: boolean, seated: boolean, now: number): void {
    const { motion } = character;
    motion.act = null;
    motion.actPhase = -1;
    motion.gesture = carries ? 'carry' : null;
    motion.tip = 0;
    if (!using || !isUseKind(using.kind)) return;
    const { kind } = using;
    const started = 'started' in using ? using.started : (using.since ?? 0) / 1000;
    const gone = Math.max(0, now - started);
    if (kind === 'water' || kind === 'drink' || kind === 'watch' || kind === 'coffee') {
      motion.act = kind === 'coffee' ? 'drink' : kind;
      const seconds = kind === 'watch' ? null : secondsOnTarget(kind === 'water' ? 'water' : 'drink');
      // A look out lasts as long as one stays: eased in, and held in the middle of it.
      motion.actPhase = seconds === null ? Math.min(0.5, gone * 0.25) : Math.min(1, gone / seconds);
      return;
    }
    // The keys of a piano are played once one sits at them.
    if (kind === 'piano' && !seated) return;
    motion.gesture = GESTURE_OF[kind] ?? null;
    if (kind === 'rock') {
      motion.tip = seated ? Math.sin(now * 2.1) * 0.1 : 0;
      const id = Number(/^item\.(\d+)$/.exec(using.target)?.[1] ?? NaN);
      if (Number.isFinite(id)) this.host.tipThing(id, motion.tip);
    }
  }

  // --- the user's own figure, frame by frame -----------------------------------------------------------

  private minePose(me: Mine): Pose {
    const { body, seat } = me;
    const down = seat ? smooth(me.sitting) : 0;
    const at = seat && down > 0 ? seat : body;
    return {
      x: body.x + (at.x - body.x) * down,
      z: body.z + (at.z - body.z) * down,
      heading: body.heading + angleTo(body.heading, seat && down > 0 ? seat.heading : body.heading) * down,
      stand: 1 - down,
      walk: body.walk * (1 - down),
      step: body.step,
    };
  }

  private setWay(way: Point[], then: Mine['then'], now: number): void {
    const me = this.me;
    if (!me) return;
    me.way = way;
    me.then = then;
    me.aligning = 0;
    me.stuck = { x: me.body.x, z: me.body.z, at: now, tries: 0 };
  }

  /** Whatever the figure does ends; from a seat it gets up. */
  private standUp(): void {
    if (!this.me) return;
    this.me.using = null;
    this.me.aligning = 0;
  }

  /** The seats others sit in or go to. */
  private seatsTaken(): Point[] {
    return [...this.others.values()].flatMap(({ track, doing }) => (doing && track.places.length > 0 ? [track.places[track.places.length - 1]] : []));
  }

  private stepMine(me: Mine, now: number, dt: number): void {
    const { body } = me;
    const chase = this.chase;
    let right = 0;
    let ahead = 0;
    for (const code of me.keys) {
      right += KEYS[code]?.x ?? 0;
      ahead += KEYS[code]?.z ?? 0;
    }
    const steered = right !== 0 || ahead !== 0;
    if (steered) {
      me.lastInput = now;
      me.way = [];
      me.then = null;
      this.standUp();
    }
    // Down into a seat and up from it; no step before it is up.
    const down = me.using !== null && me.seat !== null;
    me.sitting = Math.min(1, Math.max(0, me.sitting + (down ? dt : -dt) / SEAT_SECONDS));
    if (!down && me.sitting === 0) me.seat = null;
    const floor = this.host.floor();
    let want: Point = { x: 0, z: 0 };
    // Snow is heavy going, and so is a big ball of it.
    const slow = (me.carry ? carriedSpeed(me.carry.footprint) : me.push ? 1 - me.push.r * 0.8 : 1) * paceIn(this.host.snowAt(body));
    if (me.sitting < 0.1 && !me.using) {
      if (steered && chase) {
        const length = Math.hypot(right, ahead);
        const dir = chase.onFloor(right / length, ahead / length);
        const speed = (me.run ? RUN_SPEED : ROAM_SPEED) * slow;
        want = { x: dir.x * speed, z: dir.z * speed };
      } else if (me.way.length > 0) {
        want = this.along(me, now, slow);
      }
    }
    if (me.aligning > 0 && me.then) {
      this.align(me, now, dt);
    } else if (me.sitting < 0.1) {
      stepBody(body, want, dt, floor);
    } else {
      body.vx = 0;
      body.vz = 0;
      stride(body, 0, dt);
    }
    this.stepUse(me, now);
    this.stepCarry(me, now, dt);
    this.stepBall(me, now);
    if (now - me.lastLook >= LOOK_EVERY) me.snow = !me.push && this.host.mayBuild() && this.snowBefore(me);
    if (now - me.lastLook >= LOOK_EVERY) me.lastLook = now;
    this.tell(me);
  }

  /** The way to go along the points of the way, slower toward its end. */
  private along(me: Mine, now: number, slow: number): Point {
    const { body } = me;
    let next = me.way[0];
    while (next && Math.hypot(next.x - body.x, next.z - body.z) < (me.way.length > 1 ? 0.18 : 0.06)) {
      me.way.shift();
      next = me.way[0];
    }
    if (!next) {
      this.arrive(me);
      return { x: 0, z: 0 };
    }
    let left = Math.hypot(next.x - body.x, next.z - body.z);
    const first = left;
    for (let i = 0; i + 1 < me.way.length; i += 1) left += Math.hypot(me.way[i + 1].x - me.way[i].x, me.way[i + 1].z - me.way[i].z);
    // No nearer for a while: another way, and in the end none.
    if (Math.hypot(body.x - me.stuck.x, body.z - me.stuck.z) > 0.12) {
      me.stuck = { ...me.stuck, x: body.x, z: body.z, at: now };
    } else if (now - me.stuck.at > 0.7) {
      const end = me.way[me.way.length - 1];
      const again = me.stuck.tries < 2 ? findWay(this.host.floor(), body, end) : null;
      me.stuck = { x: body.x, z: body.z, at: now, tries: me.stuck.tries + 1 };
      if (!again) {
        me.way = [];
        // As good as there already.
        if (me.then && left < 0.35) this.arrive(me);
        else me.then = null;
        return { x: 0, z: 0 };
      }
      me.way = again;
    }
    const top = (me.run || left > RUN_FROM ? RUN_SPEED : ROAM_SPEED) * slow;
    const speed = Math.min(top, 0.35 + left * 4);
    return { x: ((next.x - body.x) / first) * speed, z: ((next.z - body.z) / first) * speed };
  }

  /** At the end of the way: turns to what it came for, or stands. */
  private arrive(me: Mine): void {
    if (me.then) me.aligning = 1e-6;
  }

  /** The last few centimetres to the spot and the turn to the thing, then the use of it begins. */
  private align(me: Mine, now: number, dt: number): void {
    const then = me.then;
    if (!then) return;
    const { body } = me;
    me.aligning += dt;
    const share = 1 - Math.exp(-dt * 10);
    const before = { x: body.x, z: body.z };
    body.x += (then.spot.x - body.x) * share;
    body.z += (then.spot.z - body.z) * share;
    body.vx = 0;
    body.vz = 0;
    const place = this.host.places().find(p => p.target === then.target);
    const off = angleTo(body.heading, then.spot.heading);
    body.heading += off * share;
    stride(body, Math.hypot(body.x - before.x, body.z - before.z) + Math.abs(off * share) * 0.12, dt);
    if (Math.abs(off) > 0.12 && me.aligning < 0.8) return;
    me.aligning = 0;
    me.then = null;
    if (!place) return;
    if (then.carry) {
      this.pickUp(now, place.thing);
      return;
    }
    if (me.push) {
      this.putBall();
      return;
    }
    const { rule } = place;
    if (rule.kind === 'roll') {
      this.rollBall(now, HEAP_BALL);
      return;
    }
    if (rule.menu) this.open(place.target, then.side);
    if (!rule.kind) return;
    me.seat = then.spot.seat ?? null;
    me.using = { kind: rule.kind, target: place.target, started: now, seconds: secondsOf(rule.kind, rule), fired: false };
  }

  /** What a use does to the room, and its end. */
  private stepUse(me: Mine, now: number): void {
    const { using } = me;
    if (!using) return;
    // Sitting on a seat someone carries off, one stands again.
    if (using.target !== SELF && !this.host.places().some(place => place.target === using.target)) {
      this.standUp();
      return;
    }
    if (!using.fired && now - using.started > 0.45) {
      using.fired = true;
      const id = Number(/^item\.(\d+)$/.exec(using.target)?.[1] ?? NaN);
      if (using.kind === 'switch' && Number.isFinite(id)) this.host.toggle(id);
      else if (using.kind === 'call') this.host.callPlow();
    }
    if (using.seconds !== null && now - using.started >= using.seconds) this.standUp();
    else me.lastInput = Math.max(me.lastInput, Math.min(now, using.started + 1));
  }

  /** The thing in the figure's hands, and its outline where it would stand. */
  private stepCarry(me: Mine, now: number, dt: number): void {
    const { carry, body } = me;
    if (!carry) return;
    const { at, turn } = heldAt(body, body.heading, carry.turn, carry.footprint);
    this.host.moveThing(carry.id, { ...at, y: CARRY_HEIGHT + Math.abs(Math.sin(body.step)) * 0.03 * body.walk, turn });
    if (now - me.lastLook >= LOOK_EVERY || me.lastLook === 0) {
      const to = this.host.settle(carry.id, at, Math.round(turn / TURN_STEP) * TURN_STEP);
      carry.to = to && Math.hypot(to.at.x - at.x, to.at.z - at.z) <= PUT_REACH ? to : null;
      me.lastLook = now;
    }
    const shown = carry.to;
    const spot = shown ? { ...shown.at, turn: shown.place.turn } : { ...at, turn };
    const origin = this.host.origin();
    const { minX, maxX, minZ, maxZ } = carry.footprint;
    const first = !this.markGroup.visible;
    this.markGroup.visible = true;
    const ease = first ? 1 : 1 - Math.exp(-dt * 16);
    this.markGroup.position.x += (spot.x + origin.x - this.markGroup.position.x) * ease;
    this.markGroup.position.z += (spot.z + origin.z - this.markGroup.position.z) * ease;
    this.markGroup.position.y = 0.02;
    this.markGroup.rotation.y += angleTo(this.markGroup.rotation.y, spot.turn) * ease;
    this.mark.scale.set(maxX - minX + 0.06, maxZ - minZ + 0.06, 1);
    this.mark.position.set((minX + maxX) / 2, 0, (minZ + maxZ) / 2);
    this.arrow.position.set((minX + maxX) / 2, 0, maxZ + 0.17);
    this.markMaterial.color.set(shown ? '#58c26a' : '#e0564a');
  }

  /**
   * The ball before the figure: it grows by the snow it goes over and slides along what is in its way,
   * and what stops it stops whoever pushes it.
   */
  private stepBall(me: Mine, now: number): void {
    const { push, body } = me;
    if (!push) return;
    const at = this.ballPoint(me, push.r);
    const off = PUSH_OFF + push.r;
    const gap = Math.hypot(body.x - at.x, body.z - at.z);
    if (gap < off - 0.01) {
      const dir = gap > 0.01 ? { x: (body.x - at.x) / gap, z: (body.z - at.z) / gap } : { x: -Math.sin(body.heading), z: -Math.cos(body.heading) };
      Object.assign(body, holdIn(this.host.floor(), pushOut(this.host.floor(), { x: at.x + dir.x * off, z: at.z + dir.z * off })));
    }
    const moved = Math.min(0.5, Math.hypot(at.x - push.at.x, at.z - push.at.z));
    push.r = gather(push.r, moved, this.host.snowAt(at));
    push.rolled += moved / push.r;
    push.at = at;
    const id = this.host.mine();
    if (id !== null) this.host.showBall(id, { ...at, r: push.r, heading: body.heading, rolled: push.rolled });
    if (now - me.lastLook >= LOOK_EVERY) push.onto = this.host.ballOnto(at, push.r);
    // Sent to a snowman, it goes on it as soon as it is there.
    if (push.onto !== null && me.then?.target === `snowman.${push.onto}`) {
      me.way = [];
      me.then = null;
      this.putBall();
    }
  }

  /** What is in reach of the user's figure. */
  private near(me: Mine): UsePlace | null {
    return nearestUse(this.host.places(), me.body, me.body.heading);
  }

  /** The place in reach now, for the mark over it. */
  nearPlace(): UsePlace | null {
    const me = this.me;
    return me && !me.carry && !me.push && !me.using && !me.then && me.sitting === 0 ? this.near(me) : null;
  }

  private tell(me: Mine): void {
    if (!this.onChange) return;
    const place = this.nearPlace();
    const state: RoamState = {
      near: place ? {
        target: place.target, kind: place.rule.kind, menu: place.rule.menu ?? null, item: place.item ?? null,
        carry: place.thing !== undefined && this.host.mayCarry(place.thing),
      } : null,
      doing: me.using?.kind ?? null,
      carrying: me.carry ? { item: me.carry.item, fits: me.carry.to !== null } : null,
      ball: me.push ? { size: Math.round((me.push.r / BALL_MAX) * 10) / 10, onto: me.push.onto !== null } : null,
      snow: me.snow && !me.carry && !me.using,
      running: me.run,
    };
    const key = JSON.stringify(state);
    if (key === this.stateKey) return;
    this.stateKey = key;
    this.onChange(state);
  }

  // --- everyone else's figures --------------------------------------------------------------------------

  private placeOther(other: Other, figure: RoamFigure, now: number, dt: number): void {
    const origin = this.host.origin();
    const { id, character, follower } = figure;
    const { motion } = character;
    const at = placeOn(other.track, this.serverNow() - DRAWN_LATE);
    if (!at) return;
    const doing = at.doing ?? null;
    const place = doing ? this.host.places().find(p => p.target === doing.target) ?? null : null;
    const seat = doing && place ? seatNear(place, at) : null;
    if (seat) other.lift = seat.y - SEAT_HEIGHT;
    other.doing = doing;
    other.sitting = Math.min(1, Math.max(0, other.sitting + (seat ? dt : -dt) / SEAT_SECONDS));
    const down = smooth(other.sitting);
    const moved = other.last && dt > 0 ? Math.hypot(at.x - other.last.x, at.z - other.last.z) : 0;
    // A jump (a computer that slept) is not run through.
    stride(other.legs, moved > 1 ? 0 : moved, dt);
    other.last = { x: at.x, z: at.z };
    Object.assign(follower.pose, {
      x: at.x + origin.x, z: at.z + origin.z, heading: at.heading, stand: 1 - down, walk: other.legs.walk * (1 - down), step: other.legs.step,
    });
    other.mix = mixInto(follower.pose, other.mix, dt);
    motion.lift = other.lift;
    const carry = at.carry ?? null;
    if (carry !== other.carry) {
      if (other.carry !== null) this.lingering.set(other.carry, now + LINGER);
      other.carry = carry;
      if (carry !== null) this.lingering.delete(carry);
      this.host.redrawThings();
    }
    const thing = carry === null ? null : this.host.thing(carry);
    if (thing && carry !== null) {
      const held = heldAt(at, at.heading, 0, thing.footprint);
      this.host.moveThing(carry, { ...held.at, y: CARRY_HEIGHT + Math.abs(Math.sin(other.legs.step)) * 0.03 * other.legs.walk, turn: held.turn });
    }
    this.placeBall(other, id, at, doing);
    this.perform(character, doing, thing !== null, other.sitting > 0.7, now);
  }

  /** The ball someone else pushes, before them, as big as they say. */
  private placeBall(other: Other, id: string, at: Point & { heading: number }, doing: Doing | null): void {
    const r = doing?.kind === 'roll' ? ballOf(doing.target) : null;
    if (r === null) {
      if (other.ball) this.host.showBall(id, null);
      other.ball = null;
      return;
    }
    const size = other.ball ? other.ball.r + (r - other.ball.r) * 0.2 : r;
    const off = PUSH_OFF + size;
    const point = ballSpot(this.host.floor(), { x: at.x + Math.sin(at.heading) * off, z: at.z + Math.cos(at.heading) * off }, size);
    const moved = other.ball ? Math.hypot(point.x - other.ball.at.x, point.z - other.ball.at.z) : 0;
    other.ball = { r: size, at: point, rolled: (other.ball?.rolled ?? 0) + moved / size };
    this.host.showBall(id, { ...point, r: size, heading: at.heading, rolled: other.ball.rolled });
  }
}

/** Where a ball of radius `r` meant for `point` is: off the walls and whatever stands there. */
function ballSpot(floor: RoamFloor, point: Point, r: number): Point {
  const inside = holdIn(floor, pushOut(floor, point, r), r);
  return holdIn(floor, pushOut(floor, inside, r), r);
}

/** What whoever pushes a snowball is seen doing. */
const PUSHING: Doing = { kind: 'roll', target: SELF };

/** Where a thing hangs before a figure at `at` that faces `heading`, turned `turn` from the way it faces. */
function heldAt(at: Point, heading: number, turn: number, footprint: Footprint): { at: Point; turn: number } {
  const reach = turnedFootprint(footprint, turn);
  const off = Math.max(CARRY_OFF, ROAM_RADIUS) - reach.minZ;
  const aside = -(reach.minX + reach.maxX) / 2;
  const sin = Math.sin(heading);
  const cos = Math.cos(heading);
  const full = heading + turn;
  return { at: { x: at.x + sin * off + cos * aside, z: at.z + cos * off - sin * aside }, turn: Math.atan2(Math.sin(full), Math.cos(full)) % TAU };
}

/** How much slower a figure goes with a thing this big: a piano is heavy. */
function carriedSpeed(footprint: Footprint): number {
  const area = (footprint.maxX - footprint.minX) * (footprint.maxZ - footprint.minZ);
  return Math.max(0.62, 1 - area * 0.22);
}

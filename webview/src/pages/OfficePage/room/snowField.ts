import * as THREE from 'three';
import type { Geometries, Materials } from './materials';
import { mesh } from './props';
import { buildPlow, buildPlowPad, buildSnowCover, type Plow, type SnowCover } from './plow';
import {
  ballSize, BALL_MIN, canStand, MOST_BALLS, plowAt, plowRoute, snowDepths, snowGrid,
  type Hole, type PlowRoute, type SnowGrid,
} from './snowfall';
import { buildSnowman, snowmanHeading, snowmanKey, type SnowAction, type Snowman } from './snowman';
import type { Bounds, FloorPlan, Point } from './wander';

/**
 * What the snow adds to the room at New Year: the snow on the floor among the desks, the robot that
 * ploughs the walkways and its pad, and the snowmen people built, with the ball being rolled and the
 * snowman being dragged. OfficeScene owns one while the room is dressed for New Year and tells it the
 * plan, the snowmen the server keeps and the pointer; it says what to ask the server.
 */

/** The snow is laid again at most this often, seconds. */
const LAY_EVERY = 0.25;
/** What was done here shows until the server says so too, or this many milliseconds. */
const HOLD_MS = 6000;
/** A snowman dropped this close to another's middle, beyond its bottom ball, goes on top of it. */
const STACK_REACH = 0.18;
/** Keep places a millimetre apart: the server keeps them so. */
const round = (value: number) => Math.round(value * 1000) / 1000;

interface DrawnSnowman {
  key: string;
  object: THREE.Group;
}

export class SnowField {
  readonly group = new THREE.Group();
  private grid: SnowGrid | null = null;
  private route: PlowRoute | null = null;
  private cover: SnowCover | null = null;
  private plow: Plow | null = null;
  private readonly pad: THREE.Group;
  /** The snow of every cell as last laid, holes where balls were rolled, the ball being rolled aside. */
  private depths: Float32Array | null = null;
  private shown: Float32Array | null = null;
  private laidAt = -Infinity;
  private planKey = '';
  /** The desks' floor's back left corner: a snowman's place counts from it. */
  private origin: Point = { x: 0, z: 0 };
  private snowmen: Snowman[] = [];
  private readonly drawn = new Map<number, DrawnSnowman>();
  private readonly snowmenGroup = new THREE.Group();
  /** The ball being rolled, or one rolled and waiting for the server; in the room's coordinates. */
  private ball: { object: THREE.Group; point: Point; r: number; rolling: boolean; until: number } | null = null;
  /** Snowmen moved here, where they stand until the server says so too; those put on another, hidden till then. */
  private readonly moved = new Map<number, Point & { until: number }>();
  private readonly hidden = new Map<number, number>();
  /**
   * The snowman being dragged, where it is now, and how far it stands from the floor under the
   * pointer (it was taken by its body, not its foot), in the room's coordinates.
   */
  private dragged: { id: number; point: Point; offset: Point } | null = null;
  private readonly ring: THREE.Mesh;

  constructor(private readonly materials: Materials, private readonly geometries: Geometries) {
    this.group.name = 'snow';
    this.pad = buildPlowPad(materials, geometries);
    this.plow = buildPlow(materials, geometries);
    this.group.add(this.pad, this.plow.root, this.snowmenGroup);
    this.ring = mesh(geometries.get('snow:ring', () => new THREE.TorusGeometry(1, 0.06, 6, 32)), materials.glow('#7fd0ff'), false);
    this.ring.rotation.x = Math.PI / 2;
    this.ring.position.y = 0.02;
    this.ring.visible = false;
    this.group.add(this.ring);
  }

  /** The snow laid for a plan, `blocks` being what else stands on the floor, in the room's coordinates. */
  lay(plan: FloorPlan, blocks: readonly Bounds[]): void {
    const key = JSON.stringify([plan.floor, plan.desks, plan.rungs, plan.left, plan.right, plan.shelf, plan.rounds, blocks]);
    if (key === this.planKey) return;
    this.planKey = key;
    this.origin = { x: plan.floor.minX, z: plan.floor.minZ };
    this.route = plowRoute(plan);
    this.grid = snowGrid(plan, this.route, blocks);
    this.cover?.object.removeFromParent();
    this.cover?.dispose();
    this.cover = buildSnowCover(this.grid);
    this.group.add(this.cover.object);
    this.depths = new Float32Array(this.grid.cols * this.grid.rows);
    this.shown = new Float32Array(this.grid.cols * this.grid.rows);
    this.pad.position.set(this.route.dock.x, 0, this.route.dock.z);
    this.laidAt = -Infinity;
    this.redraw();
  }

  /** The snowmen as the server keeps them. */
  setSnowmen(snowmen: readonly Snowman[]): void {
    this.snowmen = [...snowmen];
    const now = performance.now();
    // What was done here and the server now shows, or that waited too long, goes by what it says.
    for (const [id, place] of this.moved) {
      const found = snowmen.find(snowman => snowman.id === id);
      if (!found || place.until < now || (Math.abs(found.x - place.x) < 0.01 && Math.abs(found.z - place.z) < 0.01)) this.moved.delete(id);
    }
    for (const [id, until] of this.hidden) {
      if (until < now || !snowmen.some(snowman => snowman.id === id)) this.hidden.delete(id);
    }
    if (this.ball && !this.ball.rolling) {
      const { point } = this.ball;
      const local = this.toFloor(point);
      const taken = snowmen.some(snowman => snowman.balls.some(b => Math.abs(b.x - local.x) < 0.01 && Math.abs(b.z - local.z) < 0.01));
      if (taken || this.ball.until < now) this.dropBall();
    }
    if (this.dragged && !snowmen.some(snowman => snowman.id === this.dragged?.id)) this.dragged = null;
    this.laidAt = -Infinity;
    this.redraw();
  }

  /** What was done here and is waiting for the server goes back: the server refused it. */
  forget(): void {
    this.moved.clear();
    this.hidden.clear();
    if (this.ball && !this.ball.rolling) this.dropBall();
    this.laidAt = -Infinity;
    this.redraw();
  }

  /** Moves the plough and lays the snow as it lies at `now`, seconds of the server's clock. */
  update(now: number, time: number): void {
    this.expire();
    if (this.route && this.plow) {
      const pose = plowAt(this.route, now);
      this.plow.root.position.set(pose.x, 0, pose.z);
      this.plow.root.rotation.y = pose.heading;
      this.plow.update(time, pose.running);
    }
    if (!this.grid || !this.cover || !this.depths || !this.shown) return;
    if (now - this.laidAt < LAY_EVERY && now >= this.laidAt) return;
    this.laidAt = now;
    const holes = this.holes();
    snowDepths(this.grid, now, holes, this.depths);
    const ball = this.ball;
    if (ball) snowDepths(this.grid, now, [...holes, { ...ball.point, r: ball.r }], this.shown);
    else this.shown.set(this.depths);
    this.cover.update(this.shown);
  }

  /** The snowman a ray from the camera meets first, if any. */
  snowmanAt(raycaster: THREE.Raycaster): Snowman | null {
    const objects = [...this.drawn.entries()].filter(([, drawn]) => drawn.object.visible);
    if (objects.length === 0) return null;
    for (const hit of raycaster.intersectObjects(objects.map(([, drawn]) => drawn.object), true)) {
      const found = objects.find(([, drawn]) => isWithin(hit.object, drawn.object));
      if (found) return this.snowmen.find(snowman => snowman.id === found[0]) ?? null;
    }
    return null;
  }

  /** Whether a ball can be rolled at a point of the room: deep snow, off every snowman. */
  canRoll(point: Point): boolean {
    return this.grid !== null && this.depths !== null && this.ball === null
      && canStand(this.grid, this.depths, point, BALL_MIN, this.standing(null), true);
  }

  /** A ball starts at a point of the room, as small as a ball is. */
  startBall(point: Point): void {
    this.dropBall();
    const object = buildSnowman([{ r: 1 }], [], this.materials, this.geometries);
    object.position.set(point.x, 0, point.z);
    object.scale.setScalar(BALL_MIN);
    this.group.add(object);
    this.ball = { object, point, r: BALL_MIN, rolling: true, until: 0 };
    this.laidAt = -Infinity;
  }

  /** The ball as big as `seconds` of rolling make it, as long as the snow around has room for it. */
  growBall(seconds: number): void {
    const ball = this.ball;
    if (!ball?.rolling || !this.grid || !this.depths) return;
    const r = ballSize(seconds);
    if (r <= ball.r || !canStand(this.grid, this.depths, ball.point, r, this.standing(null), true)) return;
    ball.r = r;
    ball.object.scale.setScalar(r);
    // The ball turns as it is rolled.
    ball.object.children[0]?.rotation.set(-seconds * 2.4, 0, 0);
  }

  /** The ball stops growing: what to ask the server for it, in the desks' floor's coordinates. It stays shown until the answer. */
  endBall(): { x: number; z: number; r: number } | null {
    const ball = this.ball;
    if (!ball?.rolling) return null;
    ball.rolling = false;
    ball.until = performance.now() + HOLD_MS;
    const local = this.toFloor(ball.point);
    return { x: round(local.x), z: round(local.z), r: round(ball.r) };
  }

  /** The ball being rolled, or waiting for the server, goes. */
  dropBall(): void {
    if (!this.ball) return;
    this.ball.object.removeFromParent();
    this.disposeOwn(this.ball.object);
    this.ball = null;
    this.laidAt = -Infinity;
  }

  /** A snowman starts being dragged, taken where the floor under the pointer is `grab`. */
  startDrag(id: number, grab: Point): void {
    const snowman = this.snowmen.find(found => found.id === id);
    if (!snowman) return;
    const place = this.placeOf(snowman);
    this.dragged = { id, point: place, offset: { x: place.x - grab.x, z: place.z - grab.z } };
  }

  /** The snowman being dragged follows the floor under the pointer; a ring shows the one it would go on. */
  dragTo(pointer: Point): void {
    if (!this.dragged) return;
    const point = { x: pointer.x + this.dragged.offset.x, z: pointer.z + this.dragged.offset.z };
    this.dragged.point = point;
    const onto = this.stackTarget(point, this.dragged.id);
    this.ring.visible = onto !== null;
    if (onto) {
      const at = this.placeOf(onto);
      this.ring.position.set(at.x, 0.02, at.z);
      this.ring.scale.setScalar(onto.balls[0].r + 0.06);
    }
    this.redraw();
  }

  /**
   * The snowman being dragged is let go: what to ask the server, on another snowman (on top of it) or
   * on free deep snow (it stands there); anywhere else it goes back.
   */
  drop(): SnowAction | null {
    const dragged = this.dragged;
    this.dragged = null;
    this.ring.visible = false;
    const me = dragged ? this.snowmen.find(found => found.id === dragged.id) : undefined;
    let action: SnowAction | null = null;
    if (dragged && me) {
      const onto = this.stackTarget(dragged.point, me.id);
      if (onto) {
        // Too tall, it goes back and the server says why.
        if (onto.balls.length + me.balls.length <= MOST_BALLS) this.hidden.set(me.id, performance.now() + HOLD_MS);
        action = { action: 'stack', id: me.id, onto: onto.id };
      } else if (this.grid && this.depths && canStand(this.grid, this.depths, dragged.point, me.balls[0].r, this.standing(me.id), false)) {
        const local = this.toFloor(dragged.point);
        const place = { x: round(local.x), z: round(local.z) };
        this.moved.set(me.id, { ...place, until: performance.now() + HOLD_MS });
        action = { action: 'move', id: me.id, ...place };
      }
    }
    this.redraw();
    return action;
  }

  /** The drag ends with nothing done: the snowman goes back. */
  cancelDrag(): void {
    this.dragged = null;
    this.ring.visible = false;
    this.redraw();
  }

  get dragging(): boolean {
    return this.dragged !== null;
  }

  dispose(): void {
    this.dropBall();
    for (const drawn of this.drawn.values()) this.disposeOwn(drawn.object);
    this.drawn.clear();
    this.cover?.dispose();
    this.cover = null;
    this.group.clear();
  }

  /** What was done here and waited too long for the server goes by what the server says. */
  private expire(): void {
    const now = performance.now();
    let changed = false;
    for (const [id, place] of this.moved) {
      if (place.until >= now) continue;
      this.moved.delete(id);
      changed = true;
    }
    for (const [id, until] of this.hidden) {
      if (until >= now) continue;
      this.hidden.delete(id);
      changed = true;
    }
    if (this.ball && !this.ball.rolling && this.ball.until < now) {
      this.dropBall();
      changed = true;
    }
    if (changed) this.redraw();
  }

  /** Where a point of the room is on the desks' floor. */
  private toFloor(point: Point): Point {
    return { x: point.x - this.origin.x, z: point.z - this.origin.z };
  }

  /** Where a snowman stands in the room: as dragged, as moved here, or as the server keeps it. */
  private placeOf(snowman: Snowman): Point {
    if (this.dragged?.id === snowman.id) return this.dragged.point;
    const moved = this.moved.get(snowman.id);
    const at = moved ?? snowman;
    return { x: this.origin.x + at.x, z: this.origin.z + at.z };
  }

  /** Every snowman standing, with the radius of its bottom ball, the one `except` left out, and the ball waiting. */
  private standing(except: number | null): Hole[] {
    const standing = this.snowmen
      .filter(snowman => snowman.id !== except && !this.hidden.has(snowman.id))
      .map(snowman => ({ ...this.placeOf(snowman), r: snowman.balls[0].r }));
    if (this.ball && !this.ball.rolling) standing.push({ ...this.ball.point, r: this.ball.r });
    return standing;
  }

  /** The snowman a dragged one let go at `point` goes on top of, if any. */
  private stackTarget(point: Point, id: number): Snowman | null {
    let best: Snowman | null = null;
    let nearest = Infinity;
    for (const snowman of this.snowmen) {
      if (snowman.id === id || this.hidden.has(snowman.id)) continue;
      const at = this.placeOf(snowman);
      const distance = Math.hypot(at.x - point.x, at.z - point.z);
      if (distance <= snowman.balls[0].r + STACK_REACH && distance < nearest) {
        best = snowman;
        nearest = distance;
      }
    }
    return best;
  }

  /** Where the snow is gone: where every ball of every snowman was rolled. */
  private holes(): Hole[] {
    const holes: Hole[] = [];
    for (const snowman of this.snowmen) {
      for (const ball of snowman.balls) holes.push({ x: this.origin.x + ball.x, z: this.origin.z + ball.z, r: ball.r });
    }
    if (this.ball && !this.ball.rolling) holes.push({ ...this.ball.point, r: this.ball.r });
    return holes;
  }

  /** The snowmen drawn as they stand now. */
  private redraw(): void {
    const keep = new Set<number>();
    for (const snowman of this.snowmen) {
      keep.add(snowman.id);
      const key = snowmanKey(snowman);
      let drawn = this.drawn.get(snowman.id);
      if (drawn && drawn.key !== key) {
        drawn.object.removeFromParent();
        this.disposeOwn(drawn.object);
        drawn = undefined;
      }
      if (!drawn) {
        drawn = { key, object: buildSnowman(snowman.balls, snowman.parts, this.materials, this.geometries) };
        drawn.object.rotation.y = snowmanHeading(snowman.id);
        this.drawn.set(snowman.id, drawn);
        this.snowmenGroup.add(drawn.object);
      }
      const at = this.placeOf(snowman);
      // Dragged, it is held a little off the snow.
      drawn.object.position.set(at.x, this.dragged?.id === snowman.id ? 0.05 : 0, at.z);
      drawn.object.visible = !this.hidden.has(snowman.id);
    }
    for (const [id, drawn] of this.drawn) {
      if (keep.has(id)) continue;
      drawn.object.removeFromParent();
      this.disposeOwn(drawn.object);
      this.drawn.delete(id);
    }
  }

  /** Lets go of geometry a snowman made for itself (the cached parts are shared). */
  private disposeOwn(object: THREE.Object3D): void {
    object.traverse(child => {
      const geometry = (child as THREE.Mesh).geometry as THREE.BufferGeometry | undefined;
      if (geometry && !this.geometries.has(geometry)) geometry.dispose();
    });
  }
}

function isWithin(object: THREE.Object3D, root: THREE.Object3D): boolean {
  for (let node: THREE.Object3D | null = object; node; node = node.parent) if (node === root) return true;
  return false;
}

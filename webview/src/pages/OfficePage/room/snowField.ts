import * as THREE from 'three';
import { canStand, gardenSpot, groundAt, type Garden } from './garden';
import type { Geometries, Materials } from './materials';
import { mesh } from './props';
import { ballSize, BALL_MIN, buildSnowman, MOST_BALLS, snowmanHeading, snowmanKey, type SnowAction, type Snowman } from './snowman';
import type { Point, Round } from './wander';

/**
 * The snowmen in the garden round the office at New Year: the ones people built, the ball being rolled by
 * the pointer and the snowman being dragged. OfficeScene owns one while the room is dressed for New Year
 * and tells it the garden, the snowmen the server keeps and the pointer; it says what to ask the server.
 */

/** What was done here shows until the server says so too, or this many milliseconds. */
const HOLD_MS = 6000;
/** A snowman dropped this close to another's middle, beyond its bottom ball, goes on top of it. */
const STACK_REACH = 0.18;
/** Balls and snowmen sink into the snow by this much. */
const SUNK = 0.02;
/** Keep places a millimetre apart: the server keeps them so. */
const round = (value: number) => Math.round(value * 1000) / 1000;

interface DrawnSnowman {
  key: string;
  object: THREE.Group;
}

export class SnowField {
  readonly group = new THREE.Group();
  private garden: Garden | null = null;
  private snowmen: Snowman[] = [];
  /** Where each snowman the server keeps stands in the garden, in the room's coordinates. */
  private readonly spots = new Map<number, Point>();
  private readonly drawn = new Map<number, DrawnSnowman>();
  private readonly snowmenGroup = new THREE.Group();
  /** The ball being rolled, or one rolled and waiting for the server; in the room's coordinates. */
  private ball: { object: THREE.Group; point: Point; r: number; rolling: boolean; until: number } | null = null;
  /** Snowmen moved here, where they stand until the server says so too; those put on another, hidden till then. */
  private readonly moved = new Map<number, Point & { until: number }>();
  private readonly hidden = new Map<number, number>();
  /**
   * The snowman being dragged, where it is now, and how far it stands from the ground under the
   * pointer (it was taken by its body, not its foot), in the room's coordinates.
   */
  private dragged: { id: number; point: Point; offset: Point } | null = null;
  private readonly ring: THREE.Mesh;

  constructor(private readonly materials: Materials, private readonly geometries: Geometries) {
    this.group.name = 'snow';
    this.group.add(this.snowmenGroup);
    this.ring = mesh(geometries.get('snow:ring', () => new THREE.TorusGeometry(1, 0.06, 6, 32)), materials.glow('#7fd0ff'), false);
    this.ring.rotation.x = Math.PI / 2;
    this.ring.visible = false;
    this.group.add(this.ring);
  }

  /** The garden the snowmen stand in, made anew when the office grows. */
  lay(garden: Garden): void {
    this.garden = garden;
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
      const local = this.toFloor(this.ball.point);
      const taken = snowmen.some(snowman => snowman.balls.some(b => Math.abs(b.x - local.x) < 0.01 && Math.abs(b.z - local.z) < 0.01));
      if (taken || this.ball.until < now) this.dropBall();
    }
    if (this.dragged && !snowmen.some(snowman => snowman.id === this.dragged?.id)) this.dragged = null;
    this.redraw();
  }

  /** What was done here and is waiting for the server goes back: the server refused it. */
  forget(): void {
    this.moved.clear();
    this.hidden.clear();
    if (this.ball && !this.ball.rolling) this.dropBall();
    this.redraw();
  }

  /** What was done here and waited too long for the server goes by what the server says. */
  update(): void {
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

  /** The snowman a ray from the camera meets first, if any, and how far off. */
  snowmanAt(raycaster: THREE.Raycaster): { snowman: Snowman; distance: number } | null {
    const objects = [...this.drawn.entries()].filter(([, drawn]) => drawn.object.visible);
    if (objects.length === 0) return null;
    for (const hit of raycaster.intersectObjects(objects.map(([, drawn]) => drawn.object), true)) {
      const found = objects.find(([, drawn]) => isWithin(hit.object, drawn.object));
      const snowman = found && this.snowmen.find(one => one.id === found[0]);
      if (snowman) return { snowman, distance: hit.distance };
    }
    return null;
  }

  /** Whether a ball can be rolled at a point of the room: snow outside, off every snowman. */
  canRoll(point: Point): boolean {
    return this.garden !== null && this.ball === null && canStand(this.garden, point, BALL_MIN, this.standing(null));
  }

  /** A ball starts at a point of the garden, as small as a ball is. */
  startBall(point: Point): void {
    this.dropBall();
    const object = buildSnowman([{ r: 1 }], [], this.materials, this.geometries);
    object.position.set(point.x, this.groundAt(point), point.z);
    object.scale.setScalar(BALL_MIN);
    this.group.add(object);
    this.ball = { object, point, r: BALL_MIN, rolling: true, until: 0 };
  }

  /** The ball as big as `seconds` of rolling make it, as long as the snow around has room for it. */
  growBall(seconds: number): void {
    const ball = this.ball;
    if (!ball?.rolling || !this.garden) return;
    const r = ballSize(seconds);
    if (r <= ball.r || !canStand(this.garden, ball.point, r, this.standing(null))) return;
    ball.r = r;
    ball.object.scale.setScalar(r);
    // The ball turns as it is rolled.
    ball.object.children[0]?.rotation.set(-seconds * 2.4, 0, 0);
  }

  /** The ball stops growing: what to ask the server for it, from the desks' floor's back left corner. It stays shown until the answer. */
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
  }

  /** A snowman starts being dragged, taken where the ground under the pointer is `grab`. */
  startDrag(id: number, grab: Point): void {
    const snowman = this.snowmen.find(found => found.id === id);
    if (!snowman) return;
    const place = this.placeOf(snowman);
    this.dragged = { id, point: place, offset: { x: place.x - grab.x, z: place.z - grab.z } };
  }

  /** The snowman being dragged follows the ground under the pointer; a ring shows the one it would go on. */
  dragTo(pointer: Point): void {
    if (!this.dragged) return;
    const point = { x: pointer.x + this.dragged.offset.x, z: pointer.z + this.dragged.offset.z };
    this.dragged.point = point;
    const onto = this.stackTarget(point, this.dragged.id);
    this.ring.visible = onto !== null;
    if (onto) {
      const at = this.placeOf(onto);
      this.ring.position.set(at.x, this.groundAt(at) + 0.05, at.z);
      this.ring.scale.setScalar(onto.balls[0].r + 0.06);
    }
    this.redraw();
  }

  /**
   * The snowman being dragged is let go: what to ask the server, on another snowman (on top of it) or
   * on free snow (it stands there); anywhere else it goes back.
   */
  drop(): SnowAction | null {
    const dragged = this.dragged;
    this.dragged = null;
    this.ring.visible = false;
    const me = dragged ? this.snowmen.find(found => found.id === dragged.id) : undefined;
    let action: SnowAction | null = null;
    if (dragged && me && this.garden) {
      const onto = this.stackTarget(dragged.point, me.id);
      if (onto) {
        // Too tall, it goes back and the server says why.
        if (onto.balls.length + me.balls.length <= MOST_BALLS) this.hidden.set(me.id, performance.now() + HOLD_MS);
        action = { action: 'stack', id: me.id, onto: onto.id };
      } else if (canStand(this.garden, dragged.point, me.balls[0].r, this.standing(me.id))) {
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
    this.group.clear();
  }

  /** The desks' floor's back left corner: a snowman's place counts from it. */
  private get origin(): Point {
    const desks = this.garden?.floors[0];
    return { x: desks?.minX ?? 0, z: desks?.minZ ?? 0 };
  }

  private toFloor(point: Point): Point {
    return { x: point.x - this.origin.x, z: point.z - this.origin.z };
  }

  private groundAt(point: Point): number {
    return this.garden ? groundAt(this.garden, point) - SUNK : 0;
  }

  /** Where a snowman stands in the room: as dragged, as moved here, or as the server keeps it. */
  private placeOf(snowman: Snowman): Point {
    if (this.dragged?.id === snowman.id) return this.dragged.point;
    const moved = this.moved.get(snowman.id);
    if (moved) return { x: this.origin.x + moved.x, z: this.origin.z + moved.z };
    return this.spots.get(snowman.id) ?? { x: this.origin.x + snowman.x, z: this.origin.z + snowman.z };
  }

  /** Where every snowman of the server's stands: those whose place is indoors, one after another, before the front wall. */
  private settle(): void {
    this.spots.clear();
    const { garden, origin } = this;
    if (!garden) return;
    const placed: Round[] = [];
    const wanted = this.snowmen.map(snowman => ({
      id: snowman.id, r: snowman.balls[0]?.r ?? BALL_MIN, x: origin.x + snowman.x, z: origin.z + snowman.z,
    }));
    const outside = wanted.filter(({ r, ...at }) => canStand(garden, at, r));
    for (const { id, r, x, z } of [...outside, ...wanted.filter(one => !outside.includes(one)).sort((a, b) => a.id - b.id)]) {
      const spot = gardenSpot(garden, { x, z }, r, placed);
      this.spots.set(id, spot);
      placed.push({ ...spot, r });
    }
  }

  /** Every snowman standing, with the radius of its bottom ball, the one `except` left out, and the ball waiting. */
  private standing(except: number | null): Round[] {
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

  /** The snowmen drawn as they stand now. */
  private redraw(): void {
    this.settle();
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
      drawn.object.position.set(at.x, this.groundAt(at) + (this.dragged?.id === snowman.id ? 0.07 : 0), at.z);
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

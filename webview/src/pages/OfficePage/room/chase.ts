import * as THREE from 'three';
import type { Point } from './wander';

/**
 * The camera while the user walks in the office: behind their figure and a little above, turned with a
 * drag, nearer and further with the wheel, easing round to look where the figure goes. The room is seen
 * from outside with no perspective; coming in, this camera starts as good as that (far away through a
 * long lens, showing the same) and comes in as the lens widens, so the room never jumps.
 */

const LENS = THREE.MathUtils.degToRad(46);
/** The long lens it starts with: nothing gets visibly smaller with distance. */
const LONG_LENS = THREE.MathUtils.degToRad(4);
const NEAREST = 2.2;
const FURTHEST = 11;
const LOWEST = THREE.MathUtils.degToRad(7);
const HIGHEST = THREE.MathUtils.degToRad(78);
/** Where it looks: over the figure's head. */
const EYES = 1.12;
/** Seconds it takes to come in from outside. */
const COME_IN = 1.1;
/** How fast it eases round behind a figure that goes to the side, and how long after a drag it waits with that. */
const EASE_ROUND = 1.15;
const WAIT_AFTER_DRAG = 1.6;
/** Radians of turn a pixel of drag makes. */
const DRAG = 0.0055;

/** What the room showed before: where it looked, from which angles, and how many metres high. */
export interface OutsideView {
  target: THREE.Vector3;
  azimuth: number;
  elevation: number;
  height: number;
}

export class Chase {
  readonly camera = new THREE.PerspectiveCamera(46, 1, 0.1, 200);
  /** Which side of the figure it stands on, as a turn about y (0 is toward +z), and how high. */
  azimuth: number;
  private elevation = THREE.MathUtils.degToRad(27);
  private distance = 4.6;
  private wantedDistance = 4.6;
  private readonly target = new THREE.Vector3();
  private from: OutsideView;
  /** 0 outside, 1 behind the figure. */
  private share = 0;
  private leaving = false;
  private sinceDrag = WAIT_AFTER_DRAG;

  constructor(from: OutsideView, figure: Point) {
    this.from = { ...from, target: from.target.clone() };
    // It comes in from the side the room was seen from.
    this.azimuth = from.azimuth;
    this.target.set(figure.x, EYES, figure.z);
  }

  /** The way from what it looks at to the camera. */
  viewDir(): THREE.Vector3 {
    return this.camera.getWorldDirection(new THREE.Vector3()).negate();
  }

  /** Whether it went back out all the way: the room's own camera shows the same now. */
  get gone(): boolean {
    return this.leaving && this.share <= 0;
  }

  /** Goes back out to what the room shows from outside. */
  leave(to: OutsideView): void {
    this.from = { ...to, target: to.target.clone() };
    this.leaving = true;
  }

  /** The room grew: everything in it stands elsewhere by this much. */
  shift(dx: number, dz: number): void {
    this.target.x += dx;
    this.target.z += dz;
  }

  drag(dx: number, dy: number): void {
    this.azimuth -= dx * DRAG;
    this.elevation = THREE.MathUtils.clamp(this.elevation + dy * DRAG, LOWEST, HIGHEST);
    this.sinceDrag = 0;
  }

  /** Turns it a step around the figure. */
  turn(by: number): void {
    this.azimuth += by;
    this.sinceDrag = 0;
  }

  zoom(factor: number): void {
    this.wantedDistance = THREE.MathUtils.clamp(this.wantedDistance * factor, NEAREST, FURTHEST);
  }

  /** Back to where it starts behind a figure that faces `heading`. */
  reset(heading: number): void {
    this.azimuth = heading + Math.PI;
    this.elevation = THREE.MathUtils.degToRad(27);
    this.wantedDistance = 4.6;
    this.sinceDrag = WAIT_AFTER_DRAG;
  }

  /** The way the figure goes for a key: `right` and `ahead` as the screen shows them, on the floor. */
  onFloor(right: number, ahead: number): Point {
    const sin = Math.sin(this.azimuth);
    const cos = Math.cos(this.azimuth);
    return { x: right * cos - ahead * sin, z: -right * sin - ahead * cos };
  }

  /**
   * One frame: `figure` is where it is, `heading` where it goes, `speed` in metres a second, `sitting`
   * how far down in a seat it is, 0 to 1.
   */
  update(dt: number, figure: Point, heading: number, speed: number, aspect: number, sitting = 0): void {
    this.sinceDrag += dt;
    if (!this.leaving && this.sinceDrag > WAIT_AFTER_DRAG && speed > 0.4) {
      // Not when the figure comes toward it: then it would whirl round.
      this.azimuth += Math.sin(heading + Math.PI - this.azimuth) * EASE_ROUND * Math.min(1, speed / 1.9) * dt;
    }
    this.distance += (this.wantedDistance - this.distance) * (1 - Math.exp(-dt * 8));
    this.target.lerp(new THREE.Vector3(figure.x, EYES - 0.25 * sitting, figure.z), 1 - Math.exp(-dt * 12));
    this.share = THREE.MathUtils.clamp(this.share + (this.leaving ? -dt : dt) / COME_IN, 0, 1);
    const s = this.share * this.share * (3 - 2 * this.share);
    const mix = (a: number, b: number) => a + (b - a) * s;
    const lens = mix(LONG_LENS, LENS);
    // As high as the view is where it looks; the camera stands where its lens shows that much.
    const height = Math.exp(mix(Math.log(this.from.height), Math.log(2 * this.distance * Math.tan(LENS / 2))));
    const away = height / 2 / Math.tan(lens / 2);
    const elevation = mix(this.from.elevation, this.elevation);
    const azimuth = this.azimuth;
    const look = this.from.target.clone().lerp(this.target, s);
    this.camera.fov = THREE.MathUtils.radToDeg(lens);
    this.camera.aspect = aspect;
    this.camera.near = Math.max(0.08, away - 60);
    this.camera.far = away + 90;
    this.camera.position.set(
      look.x + Math.sin(azimuth) * Math.cos(elevation) * away,
      look.y + Math.sin(elevation) * away,
      look.z + Math.cos(azimuth) * Math.cos(elevation) * away,
    );
    this.camera.lookAt(look);
    this.camera.updateProjectionMatrix();
    this.camera.updateMatrixWorld();
  }
}

import * as THREE from 'three';
import { BOWL_GAP, BOWL_MAT, BOWLS, bowlTarget, type BowlId } from './bowls';
import type { CatDoing, CatId, CatPose } from './cats';
import { make } from './kit';
import type { Geometries, Materials } from './materials';
import { mesh } from './props';

/**
 * The models of the office's cats and their bowls. A cat is built facing +z with its paws on the floor
 * over the origin: a body the legs, the neck and the tail hang from, posed by a few numbers that ease
 * from one to the next, so it gets up, sits down and curls up rather than jumping between them.
 */

const COATS: Readonly<Record<CatId, { coat: string; mark: string; pale: string; ear: string; eye: string }>> = {
  ginger: { coat: '#e8923c', mark: '#bf6420', pale: '#fbe9d3', ear: '#f0a9a0', eye: '#7fae3a' },
  black: { coat: '#2b2b33', mark: '#2b2b33', pale: '#34343d', ear: '#5a4550', eye: '#f2c53d' },
};
/** A cat is drawn a little larger than life, to be seen from across the room. */
const SCALE = 1.35;
const LEG = 0.15;
/** Where the front and hind legs hang from the body. */
const HIP = { x: 0.042, y: -0.03, z: 0.1 };
const TAIL_PIECES = 5;
/** How fast one pose becomes the next. */
const EASE = 7;

/** The numbers of a pose: the body's height and pitch, the legs' angles, the neck, how much the tail curls round. */
interface Stance {
  height: number;
  pitch: number;
  front: number;
  hind: number;
  neck: number;
  curl: number;
  lift: number;
  shut: number;
}

const STAND: Stance = { height: LEG + 0.03, pitch: 0, front: 0, hind: 0, neck: 0, curl: 0, lift: 0.9, shut: 0 };
const SIT: Stance = { height: 0.126, pitch: -0.6, front: 0, hind: -Math.PI / 2, neck: 0.1, curl: 0.5, lift: -0.5, shut: 0 };
const LIE: Stance = { height: 0.08, pitch: 0, front: -1.5, hind: -1.5, neck: 0, curl: 0.7, lift: -0.4, shut: 0.5 };
const STANCES: Readonly<Record<CatDoing, Stance>> = {
  walk: STAND,
  play: STAND,
  sit: SIT,
  groom: SIT,
  beg: { ...SIT, neck: -0.35, curl: 0.25 },
  lie: LIE,
  sleep: { ...LIE, height: 0.072, neck: 0.55, curl: 1, shut: 1 },
  eat: { height: 0.165, pitch: 0.15, front: -0.64, hind: 0, neck: 1.35, curl: 0.1, lift: -0.2, shut: 0 },
};

export interface CatFigure {
  root: THREE.Group;
  /** Over its head, for what it says. */
  labelAnchor: THREE.Object3D;
  /** Stands it at a pose of its at `now` (seconds on the server's clock); `delta` eases it there, and still it holds quiet. */
  update(pose: CatPose, now: number, delta: number, still: boolean): void;
}

export function buildCat(cat: CatId, materials: Materials, geometries: Geometries): CatFigure {
  const colors = COATS[cat];
  const coat = materials.matte(colors.coat);
  const mark = materials.matte(colors.mark);
  const pale = materials.matte(colors.pale);
  const dark = materials.matte('#1b1b20');
  const root = new THREE.Group();
  root.scale.setScalar(SCALE);
  const body = new THREE.Group();
  root.add(body);
  const at = (part: THREE.Mesh, x: number, y: number, z: number, parent: THREE.Object3D = body) => {
    part.position.set(x, y, z);
    parent.add(part);
    return part;
  };

  const trunk = at(mesh(geometries.get('cat:trunk', () => new THREE.CapsuleGeometry(0.066, 0.19, 6, 14).rotateX(Math.PI / 2)), coat), 0, 0, 0);
  trunk.scale.set(0.95, 1.05, 1);
  at(mesh(geometries.get('cat:haunch', () => new THREE.SphereGeometry(0.07, 14, 10)), coat), 0, -0.004, -0.095).scale.set(1.12, 1, 1);
  at(mesh(geometries.get('cat:chest', () => new THREE.SphereGeometry(0.052, 12, 10)), pale, false), 0, -0.018, 0.118).scale.set(0.9, 1, 1);
  if (cat === 'ginger') {
    const stripe = geometries.get('cat:stripe', () => new THREE.TorusGeometry(0.0665, 0.007, 5, 12, Math.PI * 0.8).rotateZ(Math.PI * 0.1));
    for (const z of [-0.1, -0.055, -0.01, 0.035, 0.08]) {
      const band = at(mesh(stripe, mark, false), 0, 0.002, z);
      band.scale.set(z < -0.08 ? 1.08 : 0.96, 1.06, 1);
    }
  }

  const legs = [[1, 1], [-1, 1], [1, -1], [-1, -1]].map(([side, front]) => {
    const leg = new THREE.Group();
    leg.position.set(side * HIP.x, HIP.y, front * HIP.z);
    body.add(leg);
    at(mesh(geometries.get('cat:leg', () => new THREE.CylinderGeometry(0.02, 0.015, LEG, 8)), coat), 0, -LEG / 2, 0, leg);
    at(mesh(geometries.get('cat:paw', () => new THREE.SphereGeometry(0.02, 10, 6)), pale), 0, -LEG + 0.012, 0.008, leg).scale.set(1, 0.65, 1.25);
    return { leg, side, front: front === 1 };
  });

  const neck = new THREE.Group();
  neck.position.set(0, 0.035, 0.125);
  body.add(neck);
  const head = new THREE.Group();
  head.position.set(0, 0.055, 0.045);
  neck.add(head);
  at(mesh(geometries.get('cat:neck', () => new THREE.SphereGeometry(0.045, 12, 8)), coat), 0, 0.012, 0.008, neck);
  at(mesh(geometries.get('cat:head', () => new THREE.SphereGeometry(0.06, 16, 12)), coat), 0, 0, 0, head).scale.set(1.08, 0.92, 0.95);
  at(mesh(geometries.get('cat:muzzle', () => new THREE.SphereGeometry(0.027, 12, 8)), pale, false), 0, -0.018, 0.045, head).scale.set(1.15, 0.75, 0.8);
  at(mesh(geometries.get('cat:nose', () => new THREE.SphereGeometry(0.0065, 8, 6)), materials.matte(colors.ear), false), 0, -0.008, 0.067, head);
  const earGeometry = geometries.get('cat:ear', () => new THREE.ConeGeometry(0.026, 0.05, 4).rotateY(Math.PI / 4));
  const eyes: THREE.Mesh[] = [];
  for (const side of [-1, 1]) {
    const ear = at(mesh(earGeometry, coat), side * 0.036, 0.058, 0, head);
    ear.rotation.z = -side * 0.22;
    ear.scale.z = 0.55;
    const inner = at(mesh(earGeometry, materials.matte(colors.ear), false), side * 0.036, 0.055, 0.007, head);
    inner.rotation.z = -side * 0.22;
    inner.scale.set(0.6, 0.72, 0.35);
    const eye = at(mesh(geometries.get('cat:eye', () => new THREE.SphereGeometry(0.0125, 10, 8)), materials.shiny(colors.eye), false), side * 0.024, 0.01, 0.048, head);
    eye.scale.z = 0.5;
    at(mesh(geometries.get('cat:pupil', () => new THREE.SphereGeometry(0.007, 8, 6)), dark, false), 0, 0, 0.008, eye).scale.set(0.55, 1.3, 0.8);
    eyes.push(eye);
  }
  if (cat === 'ginger') {
    for (const x of [-0.018, 0, 0.018]) at(mesh(geometries.roundBox(0.007, 0.004, 0.034, 0.002), mark, false), x, 0.05, 0.02, head).rotation.x = 0.55;
  }

  const tail: THREE.Group[] = [];
  let joint: THREE.Object3D = body;
  for (let i = 0; i < TAIL_PIECES; i += 1) {
    const piece = new THREE.Group();
    piece.position.set(0, i === 0 ? 0.02 : 0, i === 0 ? -0.155 : -0.052);
    joint.add(piece);
    const tip = i === TAIL_PIECES - 1;
    at(mesh(geometries.get('cat:tail', () => new THREE.CapsuleGeometry(0.0145, 0.05, 4, 8).rotateX(Math.PI / 2)), tip ? pale : i % 2 === 1 ? mark : coat), 0, 0, -0.026, piece);
    tail.push(piece);
    joint = piece;
  }

  const labelAnchor = new THREE.Object3D();
  labelAnchor.position.set(0, 0.36, 0.08);
  root.add(labelAnchor);

  const shown: Stance = { ...SIT };
  let stride = 0;
  let washing = 0;
  return {
    root,
    labelAnchor,
    update(pose, now, delta, still) {
      // Still, it sits or lies and holds quiet.
      const doing: CatDoing = still && (pose.doing === 'walk' || pose.doing === 'play') ? 'sit' : pose.doing;
      const wanted = STANCES[doing];
      const step = still ? 1 : 1 - Math.exp(-delta * EASE);
      for (const key of Object.keys(shown) as (keyof Stance)[]) shown[key] += (wanted[key] - shown[key]) * step;
      const moving = still ? 0 : doing === 'walk' ? Math.min(1, pose.pace / 1.2) * 0.35 + 0.35 : doing === 'play' ? 0.6 : 0;
      stride += (moving - stride) * step;
      washing += ((doing === 'groom' && !still ? 1 : 0) - washing) * step;
      const clock = still ? 0 : now;
      // Chasing its tail it goes round where it is, in small quick circles.
      const chase = doing === 'play' && !still ? now - pose.since : 0;
      const spin = doing === 'play' && !still ? chase * 4.2 : 0;
      root.position.set(pose.x + Math.sin(spin) * 0.12 * (spin ? 1 : 0), 0, pose.z + (spin ? (Math.cos(spin) - 1) * 0.12 : 0));
      root.rotation.y = pose.heading + (spin ? spin + Math.PI / 2 : 0);

      const phase = doing === 'play' ? now * 14 : (pose.gone / 0.42) * Math.PI * 2;
      const bob = Math.abs(Math.sin(phase)) * 0.012 * stride;
      const breath = Math.sin(clock * (doing === 'sleep' ? 1.3 : 2.4)) * 0.0025;
      body.position.y = shown.height + bob + breath;
      body.rotation.x = shown.pitch;
      for (const { leg, side, front } of legs) {
        const swing = Math.sin(phase + ((side === 1) === front ? 0 : Math.PI)) * 0.75 * stride;
        leg.rotation.x = (front ? shown.front : shown.hind) - shown.pitch + swing;
        // One front paw goes up to be licked.
        if (front && side === 1) leg.rotation.x -= washing * (1.5 + Math.sin(clock * 7) * 0.12);
      }
      neck.rotation.x = shown.neck - shown.pitch * 0.75 + washing * (0.45 + Math.sin(clock * 7) * 0.09)
        + (doing === 'eat' ? Math.sin(clock * 6) * 0.06 : 0);
      neck.rotation.y = doing === 'sit' || doing === 'beg' ? Math.sin(clock * 0.6) * 0.45 : doing === 'play' ? 0.5 : washing * 0.3;
      head.rotation.z = doing === 'beg' ? Math.sin(clock * 0.9) * 0.12 : 0;
      const blink = shown.shut > 0.8 ? 0.1 : clock % 4.7 < 0.13 ? 0.15 : 1 - shown.shut * 0.6;
      for (const eye of eyes) eye.scale.y = blink;
      tail.forEach((piece, i) => {
        const sway = Math.sin(clock * (cat === 'ginger' ? 3.4 : 1.1) - i * 0.7) * (doing === 'sleep' ? 0.02 : cat === 'ginger' ? 0.22 : 0.12);
        // Up and over while it walks, along the floor and round its paws once it sits or lies.
        piece.rotation.x = i === 0 ? shown.lift - shown.pitch : shown.lift > 0 ? shown.lift * 0.22 : 0.09;
        piece.rotation.y = shown.curl * 0.62 + sway;
      });
    },
  };
}

export interface BowlSet {
  object: THREE.Group;
  /** What a click on each bowl hits: the bowl and its half of the mat. */
  parts: Readonly<Record<BowlId, THREE.Group>>;
  /** Shows how full a bowl is, 0 to 1. */
  fill(id: BowlId, level: number): void;
}

/** The two bowls on their mat, its middle over the origin, its back to the wall. */
export function buildBowls(night: boolean, materials: Materials, geometries: Geometries): BowlSet {
  const object = new THREE.Group();
  const levels = {} as Record<BowlId, THREE.Mesh>;
  const parts = {} as Record<BowlId, THREE.Group>;
  for (const id of BOWLS) {
    const side = id === 'food' ? -1 : 1;
    const color = id === 'food' ? '#e2685a' : '#4d93d9';
    const { object: part } = make(kit => {
      kit.box(night ? '#54606f' : '#cfd9e4', [BOWL_MAT.wide / 2, 0.01, BOWL_MAT.deep], [side * BOWL_MAT.wide / 4, 0.007, 0], { round: 0.004 });
      const x = side * BOWL_GAP / 2;
      kit.lathe(color, [[0, 0.012], [0.12, 0.012], [0.128, 0.02], [0.112, 0.075], [0.102, 0.078], [0.094, 0.07], [0.085, 0.03], [0, 0.028]], [x, 0, 0], { sides: 28 });
      // On the front of each: a small fish on one, a drop on the other.
      if (id === 'food') {
        kit.ball('#ffffff', 0.014, [x - 0.006, 0.046, 0.121], { scale: [1.5, 0.75, 0.3] });
        kit.ball('#ffffff', 0.008, [x + 0.018, 0.046, 0.12], { scale: [0.7, 1.2, 0.3] });
      } else {
        kit.ball('#ffffff', 0.012, [x, 0.043, 0.121], { scale: [1, 1.15, 0.3] });
      }
    }, materials, geometries, `cat:bowl:${id}:${night ? 'night' : 'day'}`);
    const inside = id === 'food'
      ? mesh(geometries.get('cat:kibble', () => kibble()), materials.matte('#8a5a34'), false)
      : mesh(geometries.get('cat:drink', () => new THREE.CylinderGeometry(0.092, 0.086, 0.01, 24)), materials.shiny('#9fd6f5'), false);
    inside.position.x = side * BOWL_GAP / 2;
    part.add(inside);
    part.name = bowlTarget(id);
    object.add(part);
    levels[id] = inside;
    parts[id] = part;
  }
  return {
    object,
    parts,
    fill(id, level) {
      const inside = levels[id];
      inside.visible = level > 0.02;
      inside.position.y = 0.03 + level * 0.034;
      const wide = 0.9 + level * 0.1;
      inside.scale.set(wide, id === 'food' ? 0.35 + level * 0.65 : 1, wide);
    },
  };
}

/** A heap of dry food: a low mound of small round pieces. */
function kibble(): THREE.BufferGeometry {
  const points: THREE.Vector2[] = [];
  for (let i = 0; i <= 8; i += 1) points.push(new THREE.Vector2((1 - i / 8) * 0.09, Math.sin((i / 8) * (Math.PI / 2)) * 0.03 + (i % 2) * 0.004));
  const mound = new THREE.LatheGeometry(points, 14);
  const position = mound.getAttribute('position');
  for (let i = 0; i < position.count; i += 1) position.setY(i, position.getY(i) + (Math.sin(i * 12.9) * 0.5 + 0.5) * 0.006);
  mound.computeVertexNormals();
  return mound;
}

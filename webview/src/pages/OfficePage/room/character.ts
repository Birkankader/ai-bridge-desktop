import * as THREE from 'three';
import type { OfficeState } from '../officeTypes';
import type { ActKind } from './acts';
import { gesturePose, type Gesture, type GesturePose } from './gestures';
import { HELD_FROM, HELD_UNTIL, MOUTH_FROM, MOUTH_UNTIL } from './gifts';
import type { Look } from './look';
import type { Geometries, Materials } from './materials';
import { buildModel } from './models';
import { addTrouserParts, dressLegs } from './trousers';
import { addHat, addScarf, addTopExtra, dressSkirt, dressTop, hairUnderHat, hatRoom, legwear } from './wear';

/**
 * One person: a chibi low-poly figure seated on a chair, built facing +z with the hips over the
 * origin. Big round head, small body, soft capsules for limbs. Three poses, eased into each other:
 * typing at the desk, leaning back with a mug, asleep on folded arms. The room can also stand the
 * figure up and walk it ({@link Character.motion}): the hips rise off the seat, the legs swing
 * from hip and knee and the arms swing with them. Standing at a target it can look out of a window
 * with its hands behind its back, drink from a paper cup or water a plant from a can
 * ({@link Motion.act}). Seated with a gift on the desk it now and then takes it in the right hand,
 * brings it to the mouth and puts it back ({@link Motion.treat}). Walking freely it uses what stands in
 * the office ({@link Motion.gesture}) and sits on its seats ({@link Motion.lift}). The build changes a little with the look's
 * `body`: a woman's figure is narrower with lashes, a man's broader with brows.
 */

/** Height of the chair's seat; the hips sit on it. */
export const SEAT_HEIGHT = 0.5;
/** From the hip to the knee, and from the knee to the middle of the foot. */
const THIGH = 0.31;
const SHIN = 0.49;
/** How far the legs and arms swing, and the knee bends, in a stride. */
const LEG_SWING = 0.42;
const KNEE_BEND = 0.75;
const ARM_SWING = 0.5;
/** Where the cape's cloth hangs from, in the body's space: inside its collar, which hides the edge. */
const MANTLE_TOP = 0.35;
/** How much longer the cape's cloth hangs while the figure stands: seated it ends above the chair's seat. */
const MANTLE_STRETCH = 0.35;
/** How much higher the name hangs over a crowned head. */
const CROWN_ROOM = 0.07;

/** How the room moves a figure: set every frame, read by `update`. */
export interface Motion {
  /** 0 seated, 1 standing. */
  stand: number;
  /** 0 standing still, 1 striding. */
  walk: number;
  /** The stride's phase, radians. */
  step: number;
  /**
   * Something the figure does at a target (acts.ts), for the whole walk there and back; absent or null
   * otherwise. The figure carries what it needs on the way.
   */
  act?: ActKind | 'play' | null;
  /** How far into doing it, 0 to 1 at the target; below 0 on the way there, above 1 on the way back. */
  actPhase?: number;
  /** A gift on the desk in front of the seated figure (gifts.ts); absent or null while there is none. */
  treat?: Treat | null;
  /** What the arms and the body do as it uses or carries something (gestures.ts); absent or null while nothing. */
  gesture?: Gesture | null;
  /** How much higher than a desk chair the seat under it is, in metres, down to a low one's below zero. */
  lift?: number;
  /** How far the seat under it is tipped, radians: a rocking chair. */
  tip?: number;
}

/** A gift on the desk, as the figure drinks or eats it. */
export interface Treat {
  /** How far into one sip or bite, 0 to 1; below 0 between them. */
  phase: number;
  /** Where the gift stands on the desk (the middle of its foot), in the figure's own space. */
  at: { x: number; y: number; z: number };
  /** How tall the part the hand lifts is: its rim is brought to the mouth. */
  height: number;
  /** Drunk (the head tips back) or eaten (the jaw works). */
  kind: 'drink' | 'eat';
  /** How far what is in the hand tips toward the mouth there, radians. */
  tilt: number;
}

interface Pose {
  lean: number;
  headX: number;
  headY: number;
  headZ: number;
  /** Upper arms: forward (negative is forward) and out to the side. */
  shoulderLX: number;
  shoulderLZ: number;
  shoulderRX: number;
  shoulderRZ: number;
  /** Forearms: bend (negative bends forward) and turn inward. */
  elbowLX: number;
  elbowLZ: number;
  elbowRX: number;
  elbowRZ: number;
  /** The mug is in the right hand. */
  mug: number;
  /** Eyes open (1) or shut (0). */
  eyes: number;
}

const POSES: Record<OfficeState, Pose> = {
  working: {
    lean: 0.14, headX: 0.1, headY: 0, headZ: 0,
    shoulderLX: -1.05, shoulderLZ: 0.16, shoulderRX: -1.05, shoulderRZ: -0.16,
    elbowLX: -0.62, elbowLZ: -0.22, elbowRX: -0.62, elbowRZ: 0.22,
    mug: 0, eyes: 1,
  },
  idle: {
    lean: -0.2, headX: -0.08, headY: 0, headZ: 0,
    shoulderLX: -0.45, shoulderLZ: 0.1, shoulderRX: -0.38, shoulderRZ: -0.12,
    elbowLX: -0.55, elbowLZ: -0.5, elbowRX: -1.75, elbowRZ: 0.35,
    mug: 1, eyes: 1,
  },
  offline: {
    lean: 0.82, headX: 0.18, headY: 0, headZ: 0.42,
    shoulderLX: -0.8, shoulderLZ: 0.05, shoulderRX: -0.8, shoulderRZ: -0.05,
    elbowLX: -0.25, elbowLZ: -1.45, elbowRX: -0.25, elbowRZ: 1.45,
    mug: 0, eyes: 0,
  },
};

const KEYS = Object.keys(POSES.working) as (keyof Pose)[];

export interface Character {
  root: THREE.Group;
  /** Where a label goes: above the head, in the character's own space. */
  labelAnchor: THREE.Object3D;
  /** Seated (all zero) until the room stands the figure up to walk. */
  motion: Motion;
  /**
   * In the right hand, kept upright: where the room puts what a sip lifts from the desk. Shown only
   * while a sip holds it ({@link Motion.treat}).
   */
  held: THREE.Group;
  setState(state: OfficeState): void;
  update(time: number, delta: number): void;
  /** Releases what only this figure uses, when it is built again with another look. */
  dispose(): void;
}

/** Per build: how wide the torso is and where the shoulders sit. */
const BUILD: Record<Look['body'], { width: number; shoulder: number }> = {
  neutral: { width: 1, shoulder: 0.2 },
  woman: { width: 0.9, shoulder: 0.183 },
  man: { width: 1.1, shoulder: 0.217 },
};

/** `a` moved `share` of the way to `b`. */
function lerp(a: number, b: number, share: number): number {
  return a + (b - a) * share;
}

const GESTURE_KEYS = Object.keys(gesturePose('read', 0)) as (keyof GesturePose)[];

/** Of the time at a target, the share at each end over which the figure eases into and out of the act. */
const ACT_EASE = 0.1;

/** From the shoulder to the elbow, and from the elbow to the middle of the hand. */
const UPPER_ARM = 0.23;
const FOREARM = 0.2;
/** Where what the hand holds stands from the middle of the hand: in toward the body and a little lower. */
const HELD_OFFSET = { x: 0.075, y: -0.04, z: 0.02 };
/** The lips, in the body's space, while the head is straight. */
const LIPS = { y: 0.525, z: 0.188 };
/** Where the hand comes to the mouth, beside it on the right, in front of the lips. */
const TO_MOUTH = { x: -0.09, z: 0.19 };
/** How much higher than the lips' place in a straight head the rim comes: the head tips back to drink. */
const MOUTH_RISE = 0.03;
/** How far forward the body leans to reach the desk. */
const REACH_LEAN = 0.3;
/** The right arm resting on the desk while a gift is there and the figure is not working. */
const REST_ARM = { sx: -1.0, sz: -0.2, ex: -0.6, ez: 0.22 };

/** The turns of the right shoulder and elbow that put the hand at a point, both in the body's space. */
interface Reach {
  sx: number;
  sz: number;
  ex: number;
}

/** `angle` in (-pi, pi]. */
function wrap(angle: number): number {
  const tau = Math.PI * 2;
  let a = angle % tau;
  if (a > Math.PI) a -= tau;
  if (a <= -Math.PI) a += tau;
  return a;
}

/**
 * The shoulder's turn forward (`sx`) and out (`sz`) and the elbow's bend (`ex`) that put the middle of the
 * hand at `target`, both in the body's space, the elbow bending forward only; a point out of reach is
 * reached toward. The upper arm hangs along -y turned by x then z, as `rotation.set(sx, 0, sz)` turns it,
 * and the forearm bends about the elbow's x.
 */
export function reachFor(target: { x: number; y: number; z: number }, shoulder: { x: number; y: number; z: number }, out: Reach): Reach {
  const most = UPPER_ARM + FOREARM - 1e-3;
  const least = Math.abs(UPPER_ARM - FOREARM) + 1e-3;
  let x = target.x - shoulder.x;
  let y = target.y - shoulder.y;
  let z = target.z - shoulder.z;
  const length = Math.hypot(x, y, z);
  const d = Math.min(most, Math.max(least, length));
  if (length > 1e-9 && d !== length) {
    x *= d / length;
    y *= d / length;
    z *= d / length;
  }
  const bend = Math.acos(Math.min(1, Math.max(-1, (d * d - UPPER_ARM * UPPER_ARM - FOREARM * FOREARM) / (2 * UPPER_ARM * FOREARM))));
  // The hand in the shoulder's own space before it turns: down the upper arm, then the forearm bent forward.
  const vy = -UPPER_ARM - FOREARM * Math.cos(bend);
  const vz = FOREARM * Math.sin(bend);
  const sz = Math.asin(Math.min(1, Math.max(-1, -x / vy)));
  const sx = Math.atan2(z, y) - Math.atan2(vz, vy * Math.cos(sz));
  out.sx = wrap(sx);
  out.sz = sz;
  out.ex = -bend;
  return out;
}

/** `x` held to 0..1 and smoothed. */
function ease01(x: number): number {
  const s = Math.min(1, Math.max(0, x));
  return s * s * (3 - 2 * s);
}

/** `a` moved `share` of the way to `b`, both `#rrggbb`. */
function mix(a: string, b: string, share: number): string {
  const channel = (hex: string, at: number) => parseInt(hex.slice(at, at + 2), 16) || 0;
  let out = '#';
  for (const at of [1, 3, 5]) {
    const value = Math.round(channel(a, at) + (channel(b, at) - channel(a, at)) * share);
    out += Math.max(0, Math.min(255, value)).toString(16).padStart(2, '0');
  }
  return out;
}

function mesh(geometry: THREE.BufferGeometry, material: THREE.Material, shadow = true): THREE.Mesh {
  const m = new THREE.Mesh(geometry, material);
  m.castShadow = shadow;
  m.receiveShadow = shadow;
  return m;
}

/** How many pieces of dry food are in the air at once while a bowl is filled. */
const PELLETS = 14;

export function buildCharacter(look: Look, materials: Materials, geometries: Geometries, seed: number): Character {
  const root = new THREE.Group();
  // Turned first, then tipped the way it faces (a rocking chair).
  root.rotation.order = 'YXZ';
  const skin = materials.matte(look.skin);
  const hair = materials.matte(look.hair);
  // A top from the shop covers the shirt: its pattern on the body, its sleeves on the arms.
  const top = dressTop(look.wear.top, materials, look.skin);
  const shirt = top?.body ?? materials.matte(look.shirt);
  // Under a skirt or a dress the legs are bare or in tights.
  const under = legwear(look.wear);
  const bought = under ? null : dressLegs(look.wear.trousers, materials, look.skin);
  const plain = under ? materials.matte(under.tights ?? look.skin) : materials.matte(look.pants);
  const shoe = bought?.shoe ?? materials.matte(under?.shoes ?? '#2a2d33');
  const dark = materials.matte('#24262b');
  const blush = materials.matte('#f19a9a');
  const build = BUILD[look.body] ?? BUILD.neutral;

  // Everything but the zs rises with the hips when the figure stands.
  const hips = new THREE.Group();
  root.add(hips);

  // Legs hang from a hip and a knee: seated the thigh points forward and the shin down; standing
  // both hang straight.
  const thigh = geometries.get('thigh', () => new THREE.CapsuleGeometry(0.075, 0.2, 4, 10));
  const shin = geometries.get('shin', () => new THREE.CapsuleGeometry(0.065, 0.28, 4, 10));
  const foot = geometries.roundBox(0.12, 0.08, 0.2, 0.035);
  const legs: { hip: THREE.Group; knee: THREE.Group; foot: THREE.Object3D }[] = [];
  for (const side of [1, -1] as const) {
    const hip = new THREE.Group();
    hip.position.set(side * 0.095, SEAT_HEIGHT + 0.03, 0.01);
    hip.rotation.x = -Math.PI / 2;
    hips.add(hip);
    const t = mesh(thigh, bought?.thigh ?? plain);
    t.position.y = -THIGH / 2;
    hip.add(t);
    const knee = new THREE.Group();
    knee.position.y = -THIGH;
    knee.rotation.x = Math.PI / 2;
    hip.add(knee);
    const s = mesh(shin, bought?.shin ?? plain);
    s.position.y = -0.2;
    knee.add(s);
    const f = mesh(foot, shoe);
    f.position.set(0, -SHIN, 0.06);
    knee.add(f);
    if (bought) addTrouserParts(look.wear.trousers, { hip, knee }, side, materials, geometries);
    legs.push({ hip, knee, foot: f });
  }
  const [leftLeg, rightLeg] = legs;

  // The body leans from the hips.
  const body = new THREE.Group();
  body.position.set(0, SEAT_HEIGHT + 0.04, 0);
  hips.add(body);
  const torso = mesh(geometries.get('torso', () => new THREE.CapsuleGeometry(0.17, 0.2, 6, 14)), shirt);
  torso.position.y = 0.2;
  torso.scale.set(build.width, 1, 0.8);
  body.add(torso);
  addTopExtra(body, look.wear.top, build.width, materials, geometries);
  const skirt = dressSkirt(look.wear, { body, hips, seat: SEAT_HEIGHT, width: build.width }, materials, geometries);
  addScarf(body, look.wear.scarf, build.width, materials, geometries);

  const head = new THREE.Group();
  head.position.set(0, 0.44, 0);
  body.add(head);
  const skull = mesh(geometries.get('head', () => new THREE.SphereGeometry(0.2, 20, 16)), skin);
  skull.position.y = 0.16;
  head.add(skull);
  // Ears.
  for (const side of [-1, 1]) {
    const ear = mesh(geometries.get('ear', () => new THREE.SphereGeometry(0.045, 10, 8)), skin);
    ear.position.set(side * 0.195, 0.15, 0);
    ear.scale.set(0.6, 1, 0.8);
    head.add(ear);
  }
  // Eyes and cheeks, on the face (+z).
  const eyeGeometry = geometries.get('eye', () => new THREE.SphereGeometry(0.024, 10, 8));
  const eyes: THREE.Mesh[] = [];
  for (const side of [-1, 1]) {
    const eye = mesh(eyeGeometry, dark, false);
    eye.position.set(side * 0.07, 0.17, 0.185);
    eye.scale.set(1, 1.15, 0.6);
    head.add(eye);
    eyes.push(eye);
    const cheek = mesh(geometries.get('cheek', () => new THREE.SphereGeometry(0.03, 10, 8)), blush, false);
    cheek.position.set(side * 0.11, 0.11, 0.17);
    cheek.scale.set(1, 0.6, 0.35);
    head.add(cheek);
  }
  if (look.body === 'woman') {
    // Lashes at the outer corner of each eye, and lips.
    // A short wing from the top of each eye's outer edge, outwards and up.
    const lash = geometries.box(0.028, 0.009, 0.01);
    for (const side of [-1, 1]) {
      const m = mesh(lash, dark, false);
      m.position.set(side * 0.104, 0.184, 0.177);
      m.rotation.set(0, side * 0.45, side * 0.6);
      head.add(m);
    }
    const lips = mesh(geometries.get('lips', () => new THREE.SphereGeometry(0.022, 10, 8)), materials.matte(mix(look.skin, '#c2455a', 0.55)), false);
    lips.position.set(0, 0.085, 0.188);
    lips.scale.set(1.25, 0.5, 0.5);
    head.add(lips);
  } else if (look.body === 'man') {
    // Brows over the eyes.
    const brow = geometries.box(0.06, 0.014, 0.012);
    for (const side of [-1, 1]) {
      const m = mesh(brow, hair, false);
      m.position.set(side * 0.07, 0.218, 0.182);
      m.rotation.set(-0.2, side * 0.3, side * -0.08);
      head.add(m);
    }
  }
  // A hat, unless the crown is worn: what would stick through it is cut short, and the band of a
  // pair of headphones goes under it.
  const hat = look.crown ? undefined : look.wear.hat;
  addHair(head, hat ? { ...look, hairStyle: hairUnderHat(look.hairStyle) } : look, hair, materials, geometries);
  if (look.body === 'man' && look.beard !== 'none') addBeard(head, look, materials, geometries);
  if (look.glasses !== 'none') addGlasses(head, look.glasses, materials, geometries);
  if (look.headphones) addHeadphones(head, look, materials, geometries, !hat);
  if (look.crown) addCrown(head, look, materials, geometries);
  addHat(head, hat, materials, geometries);

  // Arms: a shoulder pivot with the upper arm hanging down, an elbow pivot with the forearm and hand.
  const upper = geometries.get('upperArm', () => new THREE.CapsuleGeometry(0.058, 0.16, 4, 10));
  const lower = geometries.get('foreArm', () => new THREE.CapsuleGeometry(0.052, 0.13, 4, 10));
  const handGeometry = geometries.get('hand', () => new THREE.SphereGeometry(0.06, 12, 10));
  const arms: { shoulder: THREE.Group; elbow: THREE.Group; hand: THREE.Object3D }[] = [];
  for (const side of [1, -1] as const) {
    const shoulder = new THREE.Group();
    shoulder.position.set(side * build.shoulder, 0.34, 0);
    body.add(shoulder);
    const u = mesh(upper, top ? top.sleeve(side) ?? skin : shirt);
    u.position.y = -0.11;
    shoulder.add(u);
    const elbow = new THREE.Group();
    elbow.position.y = -0.23;
    shoulder.add(elbow);
    const l = mesh(lower, top?.cuff(side) ?? skin);
    l.position.y = -0.09;
    elbow.add(l);
    const hand = mesh(handGeometry, skin);
    hand.position.y = -0.2;
    elbow.add(hand);
    arms.push({ shoulder, elbow, hand });
  }
  const [left, right] = arms;

  // The royal cape: the ermine collar lies on the shoulders, and the cloth hangs down the back
  // between the figure and its chair. Both lean with the body, so they follow every pose.
  let mantle: THREE.Object3D | null = null;
  if (look.cape) {
    const cape = new THREE.Group();
    cape.scale.x = build.width;
    cape.add(buildModel('cape', materials, geometries));
    mantle = buildModel('capeMantle', materials, geometries);
    mantle.position.y = MANTLE_TOP;
    cape.add(mantle);
    body.add(cape);
  }

  // A mug in the right hand while leaning back.
  const mug = new THREE.Group();
  const cup = mesh(geometries.get('mug', () => new THREE.CylinderGeometry(0.055, 0.05, 0.11, 14)), materials.matte(look.mug));
  mug.add(cup);
  const handle = mesh(geometries.get('mugHandle', () => new THREE.TorusGeometry(0.03, 0.01, 6, 12)), materials.matte(look.mug));
  handle.position.x = 0.06;
  mug.add(handle);
  mug.position.set(0, -0.2, 0.05);
  mug.rotation.x = Math.PI / 2;
  right.elbow.add(mug);

  // What a sip lifts from the desk: in the middle of the hand, turned upright every frame.
  const hand = new THREE.Group();
  hand.position.set(0, -0.2, 0);
  right.elbow.add(hand);
  const held = new THREE.Group();
  held.position.set(HELD_OFFSET.x, HELD_OFFSET.y, HELD_OFFSET.z);
  held.visible = false;
  hand.add(held);
  const chain = new THREE.Quaternion();
  const turn = new THREE.Quaternion();
  const tilted = new THREE.Euler();
  const reach: Reach = { sx: 0, sz: 0, ex: 0 };
  const grip = new THREE.Vector3();
  const shoulderAt = new THREE.Vector3(-build.shoulder, 0.34, 0);
  // How much the right arm rests on the desk beside a gift, eased in and out.
  let rest = 0;

  // A paper cup from the water cooler, held as the mug is.
  const paperCup = mesh(geometries.get('paperCup', () => new THREE.CylinderGeometry(0.042, 0.03, 0.09, 12)), materials.matte('#f7f4ee'));
  paperCup.position.set(0, -0.2, 0.05);
  paperCup.rotation.x = Math.PI / 2;
  paperCup.visible = false;
  right.elbow.add(paperCup);

  // A watering can hanging from the right hand by its handle; turned at the wrist to pour, a thin
  // stream falling from its spout.
  const can = new THREE.Group();
  can.position.set(0, -0.2, 0);
  can.visible = false;
  right.elbow.add(can);
  const canColor = materials.matte('#5fae6e');
  const canBody = mesh(geometries.get('canBody', () => new THREE.CylinderGeometry(0.07, 0.075, 0.13, 14)), canColor);
  canBody.position.set(0, -0.12, 0);
  can.add(canBody);
  const canHandle = mesh(geometries.get('canHandle', () => new THREE.TorusGeometry(0.045, 0.01, 6, 12, Math.PI)), canColor);
  canHandle.rotation.y = Math.PI / 2;
  canHandle.position.set(0, -0.06, 0);
  can.add(canHandle);
  const spout = mesh(geometries.get('canSpout', () => new THREE.CylinderGeometry(0.008, 0.014, 0.16, 8)), canColor);
  spout.position.set(0, -0.1, 0.1);
  spout.rotation.x = 0.9;
  can.add(spout);
  const stream = mesh(
    geometries.get('canStream', () => new THREE.CylinderGeometry(0.006, 0.009, 0.4, 6).translate(0, -0.2, 0)),
    materials.own(new THREE.MeshStandardMaterial({ color: '#7cc4f0', transparent: true, opacity: 0.75, roughness: 0.2 })),
    false,
  );
  stream.position.set(0, -0.045, 0.165);
  stream.visible = false;
  can.add(stream);

  // A bag of dry food for the cats, tipped at the wrist as the can is.
  const bag = new THREE.Group();
  bag.position.set(0, -0.2, 0);
  bag.visible = false;
  right.elbow.add(bag);
  const sack = mesh(geometries.roundBox(0.15, 0.22, 0.08, 0.025), materials.matte('#e2685a'));
  sack.position.set(0, -0.1, 0.02);
  const patch = mesh(geometries.roundBox(0.1, 0.09, 0.006, 0.003), materials.matte('#fbf3e4'), false);
  patch.position.set(0, -0.11, 0.061);
  // What falls out of it, piece by piece.
  const pellets = new THREE.Group();
  pellets.position.set(0, 0, 0.06);
  for (let i = 0; i < PELLETS; i += 1) {
    const pellet = mesh(geometries.get('bagPellet', () => new THREE.SphereGeometry(0.013, 6, 5)), materials.matte('#8a5a34'), false);
    pellet.position.x = ((i * 0.37) % 1 - 0.5) * 0.05;
    pellet.position.z = ((i * 0.61) % 1 - 0.5) * 0.05;
    pellets.add(pellet);
  }
  bag.add(sack, patch, pellets);

  // An open book, held in both hands before the chest.
  const book = new THREE.Group();
  book.position.set(0, 0.17, 0.3);
  book.rotation.x = -0.95;
  book.visible = false;
  body.add(book);
  for (const side of [-1, 1]) {
    const cover = mesh(geometries.roundBox(0.13, 0.17, 0.014, 0.005), materials.matte('#4c7be8'), false);
    cover.position.set(side * 0.064, 0, 0);
    cover.rotation.y = side * -0.2;
    const page = mesh(geometries.box(0.115, 0.152, 0.008), materials.matte('#fbf8f0'), false);
    page.position.set(side * 0.062, 0, 0.012);
    page.rotation.y = side * -0.2;
    book.add(cover, page);
  }

  // Zs that rise over a sleeper.
  const zs: THREE.Sprite[] = [];
  const zMaterial = materials.own(new THREE.SpriteMaterial({ map: zTexture(), transparent: true, depthWrite: false }));
  const ownMaterials: THREE.Material[] = [zMaterial, stream.material as THREE.Material];
  for (let i = 0; i < 3; i += 1) {
    const sprite = new THREE.Sprite(zMaterial.clone());
    materials.own(sprite.material);
    ownMaterials.push(sprite.material);
    sprite.scale.setScalar(0.18);
    sprite.visible = false;
    root.add(sprite);
    zs.push(sprite);
  }

  const labelAnchor = new THREE.Object3D();
  labelAnchor.position.set(0, SEAT_HEIGHT + 0.98 + (look.crown ? CROWN_ROOM : hatRoom(hat)), 0);
  hips.add(labelAnchor);

  const pose: Pose = { ...POSES.idle };
  let target: Pose = POSES.idle;
  let state: OfficeState = 'idle';
  const phase = (seed % 1000) / 1000 * Math.PI * 2;
  const motion: Motion = { stand: 0, walk: 0, step: 0 };
  // The gesture as it eases in, over and out.
  let gestureShare = 0;
  let gesture: GesturePose | null = null;

  return {
    root,
    labelAnchor,
    motion,
    held,
    setState(next) {
      state = next;
      target = POSES[next];
    },
    update(time, delta) {
      const ease = 1 - Math.exp(-delta * 4);
      for (const key of KEYS) pose[key] += (target[key] - pose[key]) * ease;
      const t = time + phase;

      let headX = pose.headX;
      let headY = pose.headY;
      let typingL = 0;
      let typingR = 0;
      let breathe = 0;
      let sip = 0;
      if (state === 'working') {
        typingL = Math.sin(t * 15) * 0.07;
        typingR = Math.sin(t * 15 + 1.7) * 0.07;
        headX += Math.sin(t * 1.3) * 0.035;
        headY += Math.sin(t * 0.4) * 0.12;
      } else if (state === 'idle') {
        headY += Math.sin(t * 0.35) * 0.45;
        // A sip now and then.
        sip = Math.max(0, Math.sin(t * 0.55) - 0.75) / 0.25;
        breathe = Math.sin(t * 1.2) * 0.012;
      } else {
        breathe = Math.sin(t * 1.1) * 0.03;
      }

      // Seated values, then moved toward standing by `up` and swung by `stride`.
      const up = Math.min(1, Math.max(0, motion.stand));
      const stride = up * Math.min(1, Math.max(0, motion.walk));
      const swing = Math.sin(motion.step);
      const lift = Math.cos(motion.step);
      // Something done at a target, eased in and out over the time there; on the way the figure
      // carries what it needs and no mug.
      const act = up > 0.5 ? motion.act ?? null : null;
      const actPhase = motion.actPhase ?? -1;
      const doing = act && actPhase >= 0 && actPhase <= 1 ? ease01(Math.min(actPhase, 1 - actPhase) / ACT_EASE) : 0;
      // A gift on the desk, seated: the mug is put down and the right arm rests on the desk; during a sip
      // the hand reaches for the gift (`reaching`), brings it up (`lifted`) and holds it at the mouth (`mouth`).
      const treat = up < 0.5 && !act ? motion.treat ?? null : null;
      rest += ((treat ? 1 : 0) - rest) * (1 - Math.exp(-delta * 3));
      const sipPhase = treat ? treat.phase : -1;
      const sipping = treat !== null && sipPhase >= 0 && sipPhase <= 1;
      const reaching = sipping ? ease01(sipPhase / 0.12) * (1 - ease01((sipPhase - 0.88) / 0.12)) : 0;
      const lifted = sipping
        ? ease01((sipPhase - HELD_FROM) / (MOUTH_FROM - HELD_FROM)) * (1 - ease01((sipPhase - MOUTH_UNTIL) / (HELD_UNTIL - MOUTH_UNTIL)))
        : 0;
      const mouth = sipping ? ease01((sipPhase - MOUTH_FROM) / 0.06) * (1 - ease01((sipPhase - MOUTH_UNTIL + 0.06) / 0.06)) : 0;
      // How much the right hand holds the mug, eased with the pose.
      const hold = act || motion.gesture ? 0 : Math.min(1, Math.max(0, pose.mug)) * (1 - rest);
      // No sipping in mid-stride, nor from the mug with a gift there, and eyes on the way.
      sip *= act || motion.gesture ? 0 : (1 - stride) * (1 - rest);
      headX -= sip * 0.12;
      headY *= 1 - stride;
      if (treat) {
        // Eyes on the gift while reaching for it; at the mouth a drink tips the head back and a bite is chewed.
        headY *= 1 - reaching * 0.8;
        headX += reaching * (1 - lifted) * 0.12;
        if (treat.kind === 'drink') headX -= 0.14 * mouth;
        else headX += 0.05 * lifted + Math.sin(t * 10) * 0.035 * mouth;
      }

      // A leg swung out reaches less far down: the hips sink by that much, so the straight leg
      // stays on the floor and the body bobs, highest as the legs pass each other.
      // Looking out leans a little toward the window; watering bends over the plant; drinking tips the
      // head back.
      let actLean = 0;
      if (act === 'watch') {
        actLean = 0.06 * doing;
        headX -= 0.12 * doing;
        headY += Math.sin(t * 0.5) * 0.4 * doing;
      } else if (act === 'play') {
        // Eyes on the ball, up and down the pitch.
        actLean = (0.12 + Math.sin(t * 2.3) * 0.03) * doing;
        headX += 0.3 * doing;
        headY += Math.sin(t * 1.7) * 0.22 * doing;
      } else if (act === 'water' || act === 'fill') {
        actLean = (act === 'fill' ? 0.24 : 0.14) * doing;
        headX += 0.22 * doing;
      } else if (act === 'drink') {
        const sipping = ease01((actPhase - 0.32) / 0.1);
        headX += lerp(0.14, -0.22 - Math.max(0, Math.sin(t * 2.2)) * 0.06, sipping) * doing;
      }
      hips.position.y = up * (THIGH - (1 - Math.cos(swing * LEG_SWING * stride)) * (THIGH + SHIN));
      const lean = lerp(pose.lean, 0.03, up) + breathe * 0.5 + actLean;
      body.rotation.set(lerp(lean, REACH_LEAN, reaching * (1 - lifted)), swing * 0.07 * stride, 0);
      torso.scale.set(build.width * (1 + breathe * 0.4), 1 + breathe, 0.8 + breathe * 0.4);
      if (mantle) mantle.scale.y = 1 + MANTLE_STRETCH * up;
      head.rotation.set(headX - pose.headX * up, headY, lerp(pose.headZ, 0, up));
      leftLeg.hip.rotation.x = lerp(-Math.PI / 2, -swing * LEG_SWING * stride, up);
      leftLeg.knee.rotation.x = lerp(Math.PI / 2, Math.max(0, lift) * KNEE_BEND * stride, up);
      rightLeg.hip.rotation.x = lerp(-Math.PI / 2, swing * LEG_SWING * stride, up);
      rightLeg.knee.rotation.x = lerp(Math.PI / 2, Math.max(0, -lift) * KNEE_BEND * stride, up);
      // Feet stay level with the floor whatever the leg does.
      for (const leg of legs) leg.foot.rotation.x = -(leg.hip.rotation.x + leg.knee.rotation.x);
      // Each arm swings with the other side's leg; a mug stays in front of the chest.
      const armBend = -0.25 - 0.2 * stride;
      left.shoulder.rotation.set(lerp(pose.shoulderLX + typingL, 0.04 + swing * ARM_SWING * stride, up), 0, lerp(pose.shoulderLZ, 0.1, up));
      left.elbow.rotation.set(lerp(pose.elbowLX, armBend, up), 0, lerp(pose.elbowLZ, -0.05, up));
      const rightArm = lerp(0.04 - swing * ARM_SWING * stride, -0.42 - swing * 0.12 * stride, hold);
      right.shoulder.rotation.set(lerp(pose.shoulderRX + typingR, rightArm, up) - sip * 0.55, 0, lerp(pose.shoulderRZ, lerp(-0.1, -0.15, hold), up));
      right.elbow.rotation.set(lerp(pose.elbowRX, lerp(armBend, -1.45, hold), up) - sip * 0.45, 0, lerp(pose.elbowRZ, lerp(0.05, 0.35, hold), up));
      // On a seat lower than a desk's chair the shins go forward, so the feet stay on the floor; the whole
      // figure tips with a rocking chair, about its foot.
      const seat = (motion.lift ?? 0) * (1 - up);
      hips.position.y += seat;
      root.rotation.x = (motion.tip ?? 0) * (1 - up);
      const forward = seat < 0 ? Math.acos(Math.max(0.2, 1 + seat / SHIN)) : 0;
      skirt?.move(up, Math.abs(swing) * stride, forward);
      if (forward > 0) {
        for (const leg of legs) {
          leg.knee.rotation.x -= forward;
          leg.foot.rotation.x += forward * 0.4;
        }
      }
      // What it does with its hands, laid over the pose.
      const wanted = motion.gesture ? gesturePose(motion.gesture, t) : null;
      const quick = 1 - Math.exp(-delta * 9);
      gestureShare += ((wanted ? 1 : 0) - gestureShare) * quick;
      if (wanted) {
        if (!gesture || gestureShare < 0.05) gesture = wanted;
        else for (const key of GESTURE_KEYS) gesture[key] += (wanted[key] - gesture[key]) * Math.min(1, quick * 2);
      }
      if (gesture && gestureShare > 0.01) {
        const w = gestureShare;
        left.shoulder.rotation.x = lerp(left.shoulder.rotation.x, gesture.leftX, w);
        left.shoulder.rotation.z = lerp(left.shoulder.rotation.z, gesture.leftZ, w);
        left.elbow.rotation.x = lerp(left.elbow.rotation.x, gesture.leftBend, w);
        left.elbow.rotation.z = lerp(left.elbow.rotation.z, gesture.leftIn, w);
        right.shoulder.rotation.x = lerp(right.shoulder.rotation.x, gesture.rightX, w);
        right.shoulder.rotation.z = lerp(right.shoulder.rotation.z, gesture.rightZ, w);
        right.elbow.rotation.x = lerp(right.elbow.rotation.x, gesture.rightBend, w);
        right.elbow.rotation.z = lerp(right.elbow.rotation.z, gesture.rightIn, w);
        body.rotation.x = lerp(body.rotation.x, gesture.lean, w);
        body.rotation.y += gesture.twist * w;
        body.rotation.z = gesture.sway * w;
        head.rotation.set(lerp(head.rotation.x, gesture.headX, w), lerp(head.rotation.y, gesture.headY, w), lerp(head.rotation.z, gesture.headZ, w));
        hips.position.y += gesture.hop * w;
      }
      book.visible = motion.gesture === 'read' && gestureShare > 0.5;
      if (treat) {
        // Not working, the hand comes to rest on the desk beside the gift; working, it is on the mouse already.
        const resting = rest * Math.min(1, Math.max(0, pose.mug));
        right.shoulder.rotation.x = lerp(right.shoulder.rotation.x, REST_ARM.sx, resting);
        right.shoulder.rotation.z = lerp(right.shoulder.rotation.z, REST_ARM.sz, resting);
        right.elbow.rotation.x = lerp(right.elbow.rotation.x, REST_ARM.ex, resting);
        right.elbow.rotation.z = lerp(right.elbow.rotation.z, REST_ARM.ez, resting);
      }
      if (treat && reaching > 0) {
        // The point the hand goes to: beside the gift on the desk, then up to the mouth with its rim at the lips.
        const deskX = treat.at.x - HELD_OFFSET.x;
        const deskY = treat.at.y - HELD_OFFSET.y;
        const deskZ = treat.at.z - HELD_OFFSET.z;
        // From the figure's own space into the body's, which rises from the hips and leans.
        const leanNow = body.rotation.x;
        const ry = deskY - hips.position.y - body.position.y;
        const deskBodyY = ry * Math.cos(leanNow) + deskZ * Math.sin(leanNow);
        const deskBodyZ = -ry * Math.sin(leanNow) + deskZ * Math.cos(leanNow);
        const mouthY = LIPS.y + MOUTH_RISE - HELD_OFFSET.y - treat.height;
        grip.set(lerp(deskX, TO_MOUTH.x, lifted), lerp(deskBodyY, mouthY, lifted), lerp(deskBodyZ, TO_MOUTH.z, lifted));
        shoulderAt.x = -build.shoulder;
        reachFor(grip, shoulderAt, reach);
        right.shoulder.rotation.set(lerp(right.shoulder.rotation.x, reach.sx, reaching), 0, lerp(right.shoulder.rotation.z, reach.sz, reaching));
        right.elbow.rotation.set(lerp(right.elbow.rotation.x, reach.ex, reaching), 0, lerp(right.elbow.rotation.z, 0, reaching));
      }
      held.visible = sipping && sipPhase >= HELD_FROM && sipPhase < HELD_UNTIL;
      if (held.visible && treat) {
        // Upright in the figure's space whatever the arm does, tipped toward the mouth there.
        chain.setFromEuler(body.rotation).multiply(turn.setFromEuler(right.shoulder.rotation)).multiply(turn.setFromEuler(right.elbow.rotation));
        tilted.set(-treat.tilt * mouth, 0, 0);
        hand.quaternion.copy(chain.invert()).multiply(turn.setFromEuler(tilted));
      }
      mug.visible = hold > 0.5;
      paperCup.visible = act === 'drink' && actPhase >= 0.05;
      can.visible = act === 'water';
      bag.visible = act === 'fill';
      stream.visible = false;
      if (act === 'watch') {
        // Hands behind the back.
        left.shoulder.rotation.x = lerp(left.shoulder.rotation.x, 0.45, doing);
        left.elbow.rotation.set(lerp(left.elbow.rotation.x, -0.35, doing), 0, lerp(left.elbow.rotation.z, -0.95, doing));
        right.shoulder.rotation.x = lerp(right.shoulder.rotation.x, 0.45, doing);
        right.elbow.rotation.set(lerp(right.elbow.rotation.x, -0.35, doing), 0, lerp(right.elbow.rotation.z, 0.95, doing));
      } else if (act === 'drink') {
        // Fill at the tap, then sip; carry the cup at the chest on the way back.
        const filled = actPhase > 1 ? 1 : 0;
        const sipping = ease01((actPhase - 0.32) / 0.1);
        const shoulder = lerp(-0.85, -0.55, sipping);
        const elbow = lerp(-0.35, -2.05, sipping);
        right.shoulder.rotation.x = lerp(lerp(right.shoulder.rotation.x, -0.42, filled), shoulder, doing);
        right.shoulder.rotation.z = lerp(right.shoulder.rotation.z, -0.15, Math.max(doing, filled));
        right.elbow.rotation.set(lerp(lerp(right.elbow.rotation.x, -1.45, filled), elbow, doing), 0, lerp(right.elbow.rotation.z, 0.3, Math.max(doing, filled)));
      } else if (act === 'water' || act === 'fill') {
        // The can hangs from a still arm on the way; at the plant the arm comes forward and the wrist
        // tips the can to pour.
        right.shoulder.rotation.x = lerp(0.02, -1.0, doing);
        right.shoulder.rotation.z = -0.12;
        right.elbow.rotation.set(lerp(-0.08, -0.3, doing), 0, 0.05);
        const pour = ease01((actPhase - 0.12) / 0.12) * (1 - ease01((actPhase - 0.8) / 0.12)) * doing;
        const tilt = pour * (0.8 + Math.sin(t * 3) * 0.06);
        can.rotation.x = -(right.shoulder.rotation.x + right.elbow.rotation.x + body.rotation.x) + tilt;
        stream.rotation.x = -tilt;
        stream.visible = tilt > 0.55;
        // The bag is tipped further, its mouth down.
        bag.rotation.x = can.rotation.x + tilt * 1.3;
        pellets.rotation.x = -tilt * 2.3;
        pellets.visible = act === 'fill' && tilt > 0.6;
        if (pellets.visible) pellets.children.forEach((pellet, i) => { pellet.position.y = -(((t * 1.7 + i / PELLETS) % 1) ** 1.6) * 0.46; });
      }
      if (act === 'play') {
        // Hands on the rods: pushing and pulling, a quick turn of one wrist now and then.
        const push = Math.sin(t * 5.1) * 0.13 + Math.sin(t * 3.3) * 0.08;
        const flick = Math.max(0, Math.sin(t * 2.9) - 0.8) * 1.6;
        left.shoulder.rotation.x = lerp(left.shoulder.rotation.x, -0.72 + push, doing);
        left.shoulder.rotation.z = lerp(left.shoulder.rotation.z, 0.1, doing);
        left.elbow.rotation.set(lerp(left.elbow.rotation.x, -0.62 - push * 1.2, doing), 0, lerp(left.elbow.rotation.z, 0, doing));
        right.shoulder.rotation.x = lerp(right.shoulder.rotation.x, -0.72 - push, doing);
        right.shoulder.rotation.z = lerp(right.shoulder.rotation.z, -0.1, doing);
        right.elbow.rotation.set(lerp(right.elbow.rotation.x, -0.62 + push * 1.2 - flick, doing), 0, lerp(right.elbow.rotation.z, 0, doing));
      }
      const open = Math.max(0.08, pose.eyes, up);
      const blink = (state !== 'offline' || up > 0.5) && (t % 4.3) < 0.12 ? 0.1 : 1;
      for (const eye of eyes) eye.scale.y = 1.15 * open * blink;

      const sleeping = state === 'offline' && pose.lean > 0.6 && up < 0.05;
      zs.forEach((sprite, i) => {
        sprite.visible = sleeping;
        if (!sleeping) return;
        const cycle = ((t * 0.35 + i / zs.length) % 1);
        sprite.position.set(0.15 + Math.sin(cycle * 5 + i) * 0.08, SEAT_HEIGHT + 0.75 + cycle * 0.7, 0.35);
        sprite.scale.setScalar(0.1 + cycle * 0.16);
        (sprite.material as THREE.SpriteMaterial).opacity = Math.sin(cycle * Math.PI);
      });
    },
    dispose() {
      // The sprites' clones share the first material's texture; it goes with that one.
      for (const material of ownMaterials) {
        if (material !== zMaterial) (material as THREE.SpriteMaterial).map = null;
        materials.release(material);
      }
      ownMaterials.length = 0;
    },
  };
}

function addHair(head: THREE.Group, look: Look, material: THREE.Material, materials: Materials, geometries: Geometries) {
  const cap = (theta: number) => geometries.get(`hairCap:${theta}`, () => new THREE.SphereGeometry(0.212, 20, 14, 0, Math.PI * 2, 0, theta));
  const add = (geometry: THREE.BufferGeometry, x: number, y: number, z: number, sx = 1, sy = 1, sz = 1, rx = 0) => {
    const m = mesh(geometry, material);
    m.position.set(x, y, z);
    m.scale.set(sx, sy, sz);
    m.rotation.x = rx;
    head.add(m);
    return m;
  };
  switch (look.hairStyle) {
    case 'short':
      add(cap(Math.PI * 0.42), 0, 0.17, -0.01, 1, 1, 1, -0.35);
      break;
    case 'bob':
      add(cap(Math.PI * 0.62), 0, 0.16, -0.015, 1.04, 1.02, 1.02, -0.5);
      break;
    case 'bun':
      add(cap(Math.PI * 0.45), 0, 0.17, -0.01, 1, 1, 1, -0.4);
      add(geometries.get('bun', () => new THREE.SphereGeometry(0.085, 12, 10)), 0, 0.37, -0.1);
      break;
    case 'ponytail': {
      add(cap(Math.PI * 0.47), 0, 0.17, -0.01, 1.01, 1, 1.01, -0.42);
      add(geometries.get('tie', () => new THREE.SphereGeometry(0.045, 10, 8)), 0, 0.27, -0.2);
      const tail = add(geometries.get('tail', () => new THREE.CapsuleGeometry(0.055, 0.17, 4, 10)), 0, 0.15, -0.25);
      tail.rotation.x = 0.35;
      break;
    }
    case 'curly': {
      const puff = geometries.get('puff', () => new THREE.IcosahedronGeometry(0.075, 1));
      for (let i = 0; i < 14; i += 1) {
        const a = (i / 14) * Math.PI * 2;
        const ring = i % 2 === 0 ? 0.16 : 0.12;
        add(puff, Math.cos(a) * ring, 0.31 + (i % 3) * 0.015, Math.sin(a) * ring - 0.03);
      }
      add(cap(Math.PI * 0.4), 0, 0.17, -0.01, 1, 1, 1, -0.3);
      break;
    }
    case 'long':
      add(cap(Math.PI * 0.5), 0, 0.17, -0.01, 1.03, 1, 1.02, -0.45);
      add(geometries.roundBox(0.36, 0.34, 0.1, 0.05), 0, 0.03, -0.14);
      break;
    case 'beanie': {
      const hat = materials.matte(look.shirt === '#e8604c' ? '#4c7be8' : '#e8604c');
      const m = mesh(cap(Math.PI * 0.46), hat);
      m.position.set(0, 0.19, -0.005);
      m.rotation.x = -0.25;
      m.scale.set(1.05, 1.1, 1.05);
      head.add(m);
      // A crown sits where the pom would be.
      if (look.crown) break;
      const pom = mesh(geometries.get('pom', () => new THREE.IcosahedronGeometry(0.05, 1)), materials.matte('#f4f1ea'));
      pom.position.set(0, 0.42, -0.06);
      head.add(pom);
      break;
    }
    case 'spiky': {
      const spike = geometries.get('spike', () => new THREE.ConeGeometry(0.06, 0.13, 6));
      add(cap(Math.PI * 0.4), 0, 0.17, -0.01, 1, 1, 1, -0.3);
      for (let i = 0; i < 7; i += 1) {
        const a = -0.9 + i * 0.3;
        const m = add(spike, Math.sin(a) * 0.12, 0.34, -0.02 + Math.cos(a) * 0.02);
        m.rotation.z = -a * 0.6;
        m.rotation.x = -0.35;
      }
      break;
    }
    case 'none':
      break;
  }
}

function addBeard(head: THREE.Group, look: Look, materials: Materials, geometries: Geometries) {
  // Shells of the head's own sphere over the front of the lower face (+z is phi = pi/2).
  const shell = (key: string, radius: number, from: number, length: number) =>
    geometries.get(`beard:${key}`, () => new THREE.SphereGeometry(radius, 20, 10, Math.PI / 2 - 0.95, 1.9, Math.PI * from, Math.PI * length));
  if (look.beard === 'mustache') {
    const m = mesh(geometries.roundBox(0.1, 0.026, 0.03, 0.012), materials.matte(look.hair), false);
    m.position.set(0, 0.103, 0.19);
    head.add(m);
    return;
  }
  const full = look.beard === 'full';
  const material = full ? materials.matte(look.hair) : materials.matte(mix(look.skin, look.hair, 0.38));
  const beard = mesh(full ? shell('full', 0.212, 0.6, 0.3) : shell('stubble', 0.204, 0.63, 0.24), material, false);
  beard.position.y = 0.16;
  head.add(beard);
  if (full) {
    const chin = mesh(geometries.get('chin', () => new THREE.SphereGeometry(0.075, 12, 10)), material);
    chin.position.set(0, 0.0, 0.15);
    chin.scale.set(1.15, 0.85, 0.8);
    head.add(chin);
  }
}

function addGlasses(head: THREE.Group, shape: 'round' | 'square', materials: Materials, geometries: Geometries) {
  const frame = materials.matte('#222428');
  // Four segments make the ring a square, turned to stand on a side and then widened.
  const ring = shape === 'square'
    ? geometries.get('lensSquare', () => new THREE.TorusGeometry(0.052, 0.009, 6, 4).rotateZ(Math.PI / 4))
    : geometries.get('lens', () => new THREE.TorusGeometry(0.045, 0.009, 6, 16));
  for (const side of [-1, 1]) {
    const lens = mesh(ring, frame, false);
    lens.position.set(side * 0.072, 0.17, 0.2);
    if (shape === 'square') lens.scale.set(1.22, 0.85, 1);
    head.add(lens);
  }
  const bridge = mesh(geometries.box(0.05, 0.01, 0.01), frame, false);
  bridge.position.set(0, 0.175, 0.205);
  head.add(bridge);
}

/**
 * The crown, on top of the head: over the hair, and higher on a beanie or on curls. Its velvet cap
 * covers what hair would poke through, and the band of a pair of headphones.
 */
function addCrown(head: THREE.Group, look: Look, materials: Materials, geometries: Geometries) {
  const crown = buildModel('crown', materials, geometries);
  const lift = look.hairStyle === 'beanie' ? 0.05 : look.hairStyle === 'curly' ? 0.035 : look.hairStyle === 'none' ? -0.005 : 0;
  crown.position.set(0, 0.29 + lift, -0.008);
  // Tipped back a little, as a crown is worn.
  crown.rotation.x = -0.07;
  head.add(crown);
}

function addHeadphones(head: THREE.Group, look: Look, materials: Materials, geometries: Geometries, withBand = true) {
  const color = materials.matte(look.shirt === '#2b2f36' ? '#f4f1ea' : '#2b2f36');
  if (withBand) {
    const band = mesh(geometries.get('band', () => new THREE.TorusGeometry(0.225, 0.018, 6, 20, Math.PI)), color);
    band.position.set(0, 0.16, -0.01);
    head.add(band);
  }
  for (const side of [-1, 1]) {
    const cup = mesh(geometries.get('earCup', () => new THREE.CylinderGeometry(0.06, 0.06, 0.05, 14)), color);
    cup.rotation.z = Math.PI / 2;
    cup.position.set(side * 0.215, 0.15, 0);
    head.add(cup);
  }
}

let zCanvasTexture: THREE.CanvasTexture | null = null;

/** A soft white "z", drawn once. */
function zTexture(): THREE.CanvasTexture {
  if (zCanvasTexture) return zCanvasTexture.clone();
  const canvas = document.createElement('canvas');
  canvas.width = 64;
  canvas.height = 64;
  const context = canvas.getContext('2d');
  if (context) {
    context.font = 'bold 52px "Segoe UI", system-ui, sans-serif';
    context.textAlign = 'center';
    context.textBaseline = 'middle';
    context.lineWidth = 8;
    context.strokeStyle = 'rgba(70, 80, 120, 0.55)';
    context.strokeText('z', 32, 34);
    context.fillStyle = '#ffffff';
    context.fillText('z', 32, 34);
  }
  zCanvasTexture = new THREE.CanvasTexture(canvas);
  zCanvasTexture.colorSpace = THREE.SRGBColorSpace;
  return zCanvasTexture.clone();
}

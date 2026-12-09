import * as THREE from 'three';
import type { OfficeState } from '../officeTypes';
import type { Look } from './look';
import type { Geometries, Materials } from './materials';

/**
 * One person: a chibi low-poly figure seated on a chair, built facing +z with the hips over the
 * origin. Big round head, small body, soft capsules for limbs. Three poses, eased into each other:
 * typing at the desk, leaning back with a mug, asleep on folded arms.
 */

/** Height of the chair's seat; the hips sit on it. */
export const SEAT_HEIGHT = 0.5;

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
  setState(state: OfficeState): void;
  update(time: number, delta: number): void;
}

function mesh(geometry: THREE.BufferGeometry, material: THREE.Material, shadow = true): THREE.Mesh {
  const m = new THREE.Mesh(geometry, material);
  m.castShadow = shadow;
  m.receiveShadow = shadow;
  return m;
}

export function buildCharacter(look: Look, materials: Materials, geometries: Geometries, seed: number): Character {
  const root = new THREE.Group();
  const skin = materials.matte(look.skin);
  const hair = materials.matte(look.hair);
  const shirt = materials.matte(look.shirt);
  const pants = materials.matte(look.pants);
  const shoe = materials.matte('#2a2d33');
  const dark = materials.matte('#24262b');
  const blush = materials.matte('#f19a9a');

  // Legs stay seated whatever the body does.
  const thigh = geometries.get('thigh', () => new THREE.CapsuleGeometry(0.075, 0.2, 4, 10));
  const shin = geometries.get('shin', () => new THREE.CapsuleGeometry(0.065, 0.28, 4, 10));
  const foot = geometries.roundBox(0.12, 0.08, 0.2, 0.035);
  for (const side of [-1, 1]) {
    const t = mesh(thigh, pants);
    t.rotation.x = Math.PI / 2;
    t.position.set(side * 0.095, SEAT_HEIGHT + 0.03, 0.17);
    root.add(t);
    const s = mesh(shin, pants);
    s.position.set(side * 0.095, SEAT_HEIGHT - 0.17, 0.33);
    root.add(s);
    const f = mesh(foot, shoe);
    f.position.set(side * 0.095, 0.04, 0.38);
    root.add(f);
  }

  // The body leans from the hips.
  const body = new THREE.Group();
  body.position.set(0, SEAT_HEIGHT + 0.04, 0);
  root.add(body);
  const torso = mesh(geometries.get('torso', () => new THREE.CapsuleGeometry(0.17, 0.2, 6, 14)), shirt);
  torso.position.y = 0.2;
  torso.scale.set(1, 1, 0.8);
  body.add(torso);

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
  addHair(head, look, hair, materials, geometries);
  if (look.glasses) addGlasses(head, materials, geometries);
  if (look.headphones) addHeadphones(head, look, materials, geometries);

  // Arms: a shoulder pivot with the upper arm hanging down, an elbow pivot with the forearm and hand.
  const upper = geometries.get('upperArm', () => new THREE.CapsuleGeometry(0.058, 0.16, 4, 10));
  const lower = geometries.get('foreArm', () => new THREE.CapsuleGeometry(0.052, 0.13, 4, 10));
  const handGeometry = geometries.get('hand', () => new THREE.SphereGeometry(0.06, 12, 10));
  const arms: { shoulder: THREE.Group; elbow: THREE.Group; hand: THREE.Object3D }[] = [];
  for (const side of [1, -1]) {
    const shoulder = new THREE.Group();
    shoulder.position.set(side * 0.2, 0.34, 0);
    body.add(shoulder);
    const u = mesh(upper, shirt);
    u.position.y = -0.11;
    shoulder.add(u);
    const elbow = new THREE.Group();
    elbow.position.y = -0.23;
    shoulder.add(elbow);
    const l = mesh(lower, skin);
    l.position.y = -0.09;
    elbow.add(l);
    const hand = mesh(handGeometry, skin);
    hand.position.y = -0.2;
    elbow.add(hand);
    arms.push({ shoulder, elbow, hand });
  }
  const [left, right] = arms;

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

  // Zs that rise over a sleeper.
  const zs: THREE.Sprite[] = [];
  const zMaterial = materials.own(new THREE.SpriteMaterial({ map: zTexture(), transparent: true, depthWrite: false }));
  for (let i = 0; i < 3; i += 1) {
    const sprite = new THREE.Sprite(zMaterial.clone());
    materials.own(sprite.material);
    sprite.scale.setScalar(0.18);
    sprite.visible = false;
    root.add(sprite);
    zs.push(sprite);
  }

  const labelAnchor = new THREE.Object3D();
  labelAnchor.position.set(0, SEAT_HEIGHT + 0.98, 0);
  root.add(labelAnchor);

  const pose: Pose = { ...POSES.idle };
  let target: Pose = POSES.idle;
  let state: OfficeState = 'idle';
  const phase = (seed % 1000) / 1000 * Math.PI * 2;

  return {
    root,
    labelAnchor,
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
      let shoulderRX = pose.shoulderRX;
      let elbowRX = pose.elbowRX;
      let typingL = 0;
      let typingR = 0;
      let breathe = 0;
      if (state === 'working') {
        typingL = Math.sin(t * 15) * 0.07;
        typingR = Math.sin(t * 15 + 1.7) * 0.07;
        headX += Math.sin(t * 1.3) * 0.035;
        headY += Math.sin(t * 0.4) * 0.12;
      } else if (state === 'idle') {
        headY += Math.sin(t * 0.35) * 0.45;
        // A sip now and then.
        const sip = Math.max(0, Math.sin(t * 0.55) - 0.75) / 0.25;
        shoulderRX -= sip * 0.55;
        elbowRX -= sip * 0.45;
        headX -= sip * 0.12;
        breathe = Math.sin(t * 1.2) * 0.012;
      } else {
        breathe = Math.sin(t * 1.1) * 0.03;
      }

      body.rotation.x = pose.lean + breathe * 0.5;
      torso.scale.set(1 + breathe * 0.4, 1 + breathe, 0.8 + breathe * 0.4);
      head.rotation.set(headX, headY, pose.headZ);
      left.shoulder.rotation.set(pose.shoulderLX + typingL, 0, pose.shoulderLZ);
      left.elbow.rotation.set(pose.elbowLX, 0, pose.elbowLZ);
      right.shoulder.rotation.set(shoulderRX + typingR, 0, pose.shoulderRZ);
      right.elbow.rotation.set(elbowRX, 0, pose.elbowRZ);
      mug.visible = pose.mug > 0.5;
      const open = Math.max(0.08, pose.eyes);
      const blink = state !== 'offline' && (t % 4.3) < 0.12 ? 0.1 : 1;
      for (const eye of eyes) eye.scale.y = 1.15 * open * blink;

      const sleeping = state === 'offline' && pose.lean > 0.6;
      zs.forEach((sprite, i) => {
        sprite.visible = sleeping;
        if (!sleeping) return;
        const cycle = ((t * 0.35 + i / zs.length) % 1);
        sprite.position.set(0.15 + Math.sin(cycle * 5 + i) * 0.08, SEAT_HEIGHT + 0.75 + cycle * 0.7, 0.35);
        sprite.scale.setScalar(0.1 + cycle * 0.16);
        (sprite.material as THREE.SpriteMaterial).opacity = Math.sin(cycle * Math.PI);
      });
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

function addGlasses(head: THREE.Group, materials: Materials, geometries: Geometries) {
  const frame = materials.matte('#222428');
  const ring = geometries.get('lens', () => new THREE.TorusGeometry(0.045, 0.009, 6, 16));
  for (const side of [-1, 1]) {
    const lens = mesh(ring, frame, false);
    lens.position.set(side * 0.072, 0.17, 0.2);
    head.add(lens);
  }
  const bridge = mesh(geometries.box(0.05, 0.01, 0.01), frame, false);
  bridge.position.set(0, 0.175, 0.205);
  head.add(bridge);
}

function addHeadphones(head: THREE.Group, look: Look, materials: Materials, geometries: Geometries) {
  const color = materials.matte(look.shirt === '#2b2f36' ? '#f4f1ea' : '#2b2f36');
  const band = mesh(geometries.get('band', () => new THREE.TorusGeometry(0.225, 0.018, 6, 20, Math.PI)), color);
  band.position.set(0, 0.16, -0.01);
  head.add(band);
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

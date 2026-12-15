import * as THREE from 'three';
import type { Geometries, Materials } from './materials';
import { DESK_HEIGHT, mesh } from './props';

/**
 * The office's robot, which brings gifts to desks and takes the empties away: a small white figure on
 * a round base that glides along the walkways, a dark visor with two lit eyes, and on its head a tray
 * on a boom that slides out over a desk and lowers to put a gift down. Built facing +z, its base on
 * the floor over the origin. Its dock is a pad on the floor where it waits.
 */

export interface Robot {
  root: THREE.Group;
  /** Where what it carries stands: on the tray, which rides on the head and slides out over a desk. */
  tray: THREE.Group;
  /**
   * Moves it for one frame: `moving` 0 still to 1 gliding, `reach` 0 the tray in to 1 out by `distance`
   * metres and down on the desk top, `time` the server's clock in seconds for the bob and the lights.
   */
  update(time: number, moving: number, reach: number, distance: number): void;
}

/** How high the tray rides on the head. */
const TRAY_UP = 0.98;
/** The tray's top at full reach: on the desk top, so what it carries is set down there. */
const TRAY_DOWN = DESK_HEIGHT + 0.003;
const TRAY_THICKNESS = 0.016;

export function buildRobot(materials: Materials, geometries: Geometries): Robot {
  const root = new THREE.Group();
  const white = materials.matte('#eef1f5');
  const teal = materials.matte('#2bb3a3');
  const dark = materials.matte('#1d2733');
  const eye = materials.glow('#7ff4ff');

  // A round base that hovers a hand's width off the floor, with a lit band around it.
  const base = mesh(geometries.get('robot:base', () => new THREE.CylinderGeometry(0.2, 0.23, 0.1, 22)), dark);
  base.position.y = 0.07;
  root.add(base);
  const band = mesh(geometries.get('robot:band', () => new THREE.TorusGeometry(0.215, 0.012, 6, 28)), materials.glow('#46d8c8'), false);
  band.rotation.x = Math.PI / 2;
  band.position.y = 0.075;
  root.add(band);

  // Everything above the base bobs and leans as it glides.
  const upper = new THREE.Group();
  root.add(upper);
  const body = mesh(geometries.roundBox(0.32, 0.42, 0.28, 0.1), white);
  body.position.y = 0.36;
  upper.add(body);
  const chest = mesh(geometries.roundBox(0.2, 0.12, 0.02, 0.01), teal, false);
  chest.position.set(0, 0.4, 0.14);
  upper.add(chest);
  for (const side of [-1, 1]) {
    const arm = mesh(geometries.get('robot:arm', () => new THREE.CapsuleGeometry(0.035, 0.16, 4, 8)), white);
    arm.position.set(side * 0.19, 0.38, 0);
    arm.rotation.z = side * 0.18;
    upper.add(arm);
  }

  const head = new THREE.Group();
  head.position.y = 0.7;
  upper.add(head);
  head.add(mesh(geometries.roundBox(0.3, 0.2, 0.24, 0.08), white));
  const visor = mesh(geometries.roundBox(0.24, 0.11, 0.02, 0.04), dark, false);
  visor.position.set(0, 0, 0.115);
  head.add(visor);
  const eyes: THREE.Mesh[] = [];
  for (const side of [-1, 1]) {
    const e = mesh(geometries.get('robot:eye', () => new THREE.SphereGeometry(0.022, 10, 8)), eye, false);
    e.position.set(side * 0.055, 0.005, 0.125);
    e.scale.set(1, 1, 0.4);
    head.add(e);
    eyes.push(e);
  }
  const antenna = mesh(geometries.get('robot:antenna', () => new THREE.CylinderGeometry(0.006, 0.006, 0.07, 6)), dark, false);
  antenna.position.set(0.09, 0.13, -0.05);
  head.add(antenna);
  const tip = mesh(geometries.get('robot:tip', () => new THREE.SphereGeometry(0.016, 8, 6)), materials.glow('#ff7a59'), false);
  tip.position.set(0.09, 0.17, -0.05);
  head.add(tip);

  // The boom from the top of the head and the tray at its end, both outside the bobbing part, so what
  // is set down on a desk stays where it is put.
  const mount = mesh(geometries.roundBox(0.1, 0.04, 0.1, 0.015), teal);
  mount.position.set(0, TRAY_UP - 0.05, 0);
  root.add(mount);
  // The post that holds the mount up from inside the head, so it never floats as the head bobs.
  const post = mesh(geometries.get('robot:post', () => new THREE.CylinderGeometry(0.022, 0.026, 0.2, 10)), dark);
  post.position.y = TRAY_UP - 0.15;
  root.add(post);
  const boom = mesh(geometries.box(0.035, 0.022, 1), materials.shiny('#b8c0ca'));
  root.add(boom);
  const tray = new THREE.Group();
  root.add(tray);
  const plate = mesh(geometries.get('robot:tray', () => new THREE.CylinderGeometry(0.12, 0.11, TRAY_THICKNESS, 24)), materials.shiny('#d9dee5'));
  plate.position.y = -TRAY_THICKNESS / 2;
  tray.add(plate);
  const rim = mesh(geometries.get('robot:rim', () => new THREE.TorusGeometry(0.12, 0.006, 6, 28)), teal, false);
  rim.rotation.x = Math.PI / 2;
  tray.add(rim);

  return {
    root,
    tray,
    update(time, moving, reach, distance) {
      const go = Math.min(1, Math.max(0, moving));
      const out = Math.min(1, Math.max(0, reach));
      // A gentle hover, a little lean forward while gliding, and the head turned down to the desk at reach.
      upper.position.y = Math.sin(time * 3.1) * 0.012 + 0.01;
      upper.rotation.x = 0.08 * go;
      head.rotation.x = 0.18 * out;
      const blink = (time % 3.7) < 0.12 ? 0.15 : 1;
      for (const e of eyes) e.scale.y = blink;
      tip.visible = (time % 1.4) < 0.7;
      // The tray: on the head, or out over the desk and down on its top.
      const z = THREE.MathUtils.lerp(0, Math.max(0, distance), out);
      const y = THREE.MathUtils.lerp(TRAY_UP, TRAY_DOWN, out);
      tray.position.set(0, y, z);
      // The boom runs from the mount on the head down to the tray.
      const from = TRAY_UP - 0.03;
      const to = y + 0.012;
      const length = Math.max(0.02, Math.hypot(z, to - from));
      boom.scale.z = length;
      boom.position.set(0, (from + to) / 2, z / 2);
      boom.rotation.x = -Math.atan2(to - from, Math.max(1e-6, z));
      boom.visible = out > 0.02;
    },
  };
}

/** The robot's pad on the floor: where it waits between deliveries. */
export function buildDock(materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const pad = mesh(geometries.get('robot:pad', () => new THREE.CylinderGeometry(0.3, 0.32, 0.03, 28)), materials.matte('#3a4452'));
  pad.position.y = 0.015;
  group.add(pad);
  const ring = mesh(geometries.get('robot:padRing', () => new THREE.TorusGeometry(0.26, 0.01, 6, 32)), materials.glow('#46d8c8'), false);
  ring.rotation.x = Math.PI / 2;
  ring.position.y = 0.032;
  group.add(ring);
  return group;
}

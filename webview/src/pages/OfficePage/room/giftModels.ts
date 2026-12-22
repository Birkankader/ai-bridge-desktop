import * as THREE from 'three';
import type { Geometries, Materials } from './materials';
import { mesh } from './props';
import { isGiftItem, PIECES, type GiftItem } from './gifts';

/**
 * The gifts as drawn: a tea in its tulip glass on a saucer, a Turkish coffee with a piece of lokum, an
 * ayran, a lemonade, a latte, a salep, a hot chocolate, a simit on a napkin, a gingerbread man, a slice of
 * cake and a plate of baklava.
 * Each is built standing on y = 0 with its middle over the origin, about the size of the mug on a desk.
 * What is drunk goes down in its glass as it is drunk ({@link GiftModel.setLevel}); what is eaten gets
 * smaller, or fewer.
 */

export interface GiftModel {
  group: THREE.Group;
  /**
   * The part a sip lifts from the desk (the glass or cup, the simit); null when only a bite is taken
   * from what stays on its plate.
   */
  lifted: THREE.Object3D | null;
  /** How much is left, 1 full to 0 gone. */
  setLevel(level: number): void;
  /**
   * Of a gift eaten piece by piece, `left` of its `of` bites still on the plate: drawn in place of
   * {@link setLevel}, so a piece leaves the plate the moment the hand picks it up.
   */
  setLeft?(left: number, of: number): void;
  /** Of what the hand brings to the mouth from a plate, whether this bite is eaten: the hand comes back without it. */
  setBitten?(bitten: boolean): void;
}

/**
 * How much larger what is in the hand is drawn than on the desk: the figures' hands and heads are
 * large, and a tea glass at its own size would vanish in one.
 */
export const HELD_SCALE = 1.3;

/**
 * Of each gift, how tall the part a sip lifts is in the hand (its rim is brought to the lips) and how
 * far it tips toward the mouth there: a glass is tipped to drink, a simit turned up to bite, a forkful
 * not at all. The heights are those of the desk's model; in the hand they are {@link HELD_SCALE} times.
 */
export const HELD: Record<GiftItem, { height: number; tilt: number }> = {
  'gift.tea': { height: 0.094, tilt: 0.9 },
  'gift.ayran': { height: 0.105, tilt: 1 },
  'gift.turkishcoffee': { height: 0.042, tilt: 1.1 },
  'gift.lemonade': { height: 0.14, tilt: 0.25 },
  'gift.latte': { height: 0.115, tilt: 1 },
  'gift.salep': { height: 0.075, tilt: 0.9 },
  'gift.cocoa': { height: 0.075, tilt: 0.9 },
  'gift.simit': { height: 0.06, tilt: 1.2 },
  'gift.gingerbread': { height: 0.06, tilt: 1.2 },
  'gift.cake': { height: 0.02, tilt: 0 },
  'gift.baklava': { height: 0.02, tilt: 0 },
};

/** How many steps the simit's ring is eaten in: each a geometry of its own, shared. */
const SIMIT_STEPS = 8;

function glassMaterial(materials: Materials): THREE.Material {
  return materials.shared('gift:glass', () => new THREE.MeshStandardMaterial({
    color: '#eaf6fb', transparent: true, opacity: 0.38, roughness: 0.08, metalness: 0, depthWrite: false,
  }));
}

/** A lathe of `points` (radius, height), shared by `key`. */
function lathe(geometries: Geometries, key: string, points: [number, number][], segments = 18): THREE.BufferGeometry {
  return geometries.get(`gift:${key}`, () => new THREE.LatheGeometry(points.map(([r, y]) => new THREE.Vector2(r, y)), segments));
}

function cylinder(geometries: Geometries, top: number, bottom: number, height: number, segments = 18, open = false): THREE.BufferGeometry {
  return geometries.get(`gift:cyl:${top}:${bottom}:${height}:${segments}:${open ? 1 : 0}`,
    () => new THREE.CylinderGeometry(top, bottom, height, segments, 1, open).translate(0, height / 2, 0));
}

function saucer(materials: Materials, geometries: Geometries, radius: number, color = '#fbfaf7'): THREE.Mesh {
  const plate = mesh(cylinder(geometries, radius, radius * 0.78, 0.008, 22), materials.matte(color));
  return plate;
}

/** Liquid in a glass: filled from the bottom, its height following the level. */
function liquid(materials: Materials, geometries: Geometries, color: string, radius: number, height: number, bottom: number): { object: THREE.Mesh; setLevel(level: number): void } {
  const object = mesh(cylinder(geometries, radius, radius * 0.92, height, 16), materials.matte(color), false);
  object.position.y = bottom;
  return {
    object,
    setLevel(level) {
      const share = Math.min(1, Math.max(0, level));
      object.visible = share > 0.02;
      object.scale.y = Math.max(0.001, share);
    },
  };
}

/** A tea in its tulip-shaped glass, on a saucer with two lumps of sugar. */
function buildTea(materials: Materials, geometries: Geometries, held: boolean): GiftModel {
  const group = new THREE.Group();
  // Two lumps of sugar on the saucer, gone into the tea with the first sip.
  const sugars: THREE.Mesh[] = [];
  if (!held) {
    group.add(saucer(materials, geometries, 0.055, '#f4f1ea'));
    for (const [x, z] of [[0.036, 0.012], [0.04, -0.01]] as const) {
      const sugar = mesh(geometries.box(0.012, 0.012, 0.012), materials.matte('#ffffff'));
      sugar.position.set(x, 0.014, z);
      sugar.rotation.y = x * 20;
      group.add(sugar);
      sugars.push(sugar);
    }
  }
  const vessel = new THREE.Group();
  vessel.position.y = held ? 0 : 0.008;
  const profile: [number, number][] = [[0, 0], [0.018, 0], [0.024, 0.012], [0.02, 0.035], [0.016, 0.048], [0.021, 0.068], [0.027, 0.088], [0.028, 0.094]];
  const tea = liquid(materials, geometries, '#9b2f17', 0.019, 0.066, 0.006);
  vessel.add(tea.object);
  vessel.add(mesh(lathe(geometries, 'tulip', profile), glassMaterial(materials), false));
  group.add(vessel);
  return {
    group,
    lifted: vessel,
    setLevel(level) {
      tea.setLevel(level);
      for (const sugar of sugars) sugar.visible = level > 0.97;
    },
  };
}

/** A tall glass of something cold: ayran with its foam, or lemonade with a slice of lemon and a straw. */
function buildTall(materials: Materials, geometries: Geometries, held: boolean, kind: 'ayran' | 'lemonade'): GiftModel {
  const group = new THREE.Group();
  if (!held) group.add(saucer(materials, geometries, 0.045, '#e7e2d8'));
  const vessel = new THREE.Group();
  vessel.position.y = held ? 0 : 0.008;
  const color = kind === 'ayran' ? '#f7f6f1' : '#f6dc5a';
  const drink = liquid(materials, geometries, color, 0.027, 0.09, 0.006);
  vessel.add(drink.object);
  vessel.add(mesh(cylinder(geometries, 0.031, 0.027, 0.105, 18, true), glassMaterial(materials), false));
  let topping: THREE.Object3D;
  if (kind === 'ayran') {
    topping = mesh(cylinder(geometries, 0.027, 0.027, 0.008, 16), materials.matte('#ffffff'), false);
  } else {
    topping = new THREE.Group();
    const slice = mesh(cylinder(geometries, 0.022, 0.022, 0.006, 14), materials.matte('#f3d23c'));
    slice.rotation.z = Math.PI / 2;
    slice.position.set(0.028, 0.1, 0);
    const straw = mesh(cylinder(geometries, 0.003, 0.003, 0.13, 6), materials.matte('#e9547a'));
    straw.rotation.z = -0.25;
    straw.position.set(-0.008, 0.01, 0);
    topping.add(slice, straw);
  }
  vessel.add(topping);
  group.add(vessel);
  const foam = kind === 'ayran' ? topping : null;
  return {
    group,
    lifted: vessel,
    setLevel(level) {
      drink.setLevel(level);
      if (foam) {
        foam.visible = level > 0.05;
        foam.position.y = 0.006 + 0.09 * Math.min(1, Math.max(0, level));
      }
    },
  };
}

/**
 * A cup with a handle: a Turkish coffee's small one with a piece of lokum on the saucer, a salep's mug
 * dusted with cinnamon, or a hot chocolate's with marshmallows on it.
 */
function buildCup(materials: Materials, geometries: Geometries, held: boolean, kind: 'coffee' | 'salep' | 'cocoa'): GiftModel {
  const group = new THREE.Group();
  const coffee = kind === 'coffee';
  const radius = coffee ? 0.026 : 0.038;
  const height = coffee ? 0.042 : 0.075;
  if (!held) {
    group.add(saucer(materials, geometries, coffee ? 0.05 : 0.055, coffee ? '#f4efe6' : '#efe6d8'));
    if (coffee) {
      const lokum = mesh(geometries.roundBox(0.018, 0.016, 0.018, 0.004), materials.matte('#f2a7c3'));
      lokum.position.set(0.034, 0.016, 0.014);
      group.add(lokum);
    }
  }
  const vessel = new THREE.Group();
  vessel.position.y = held ? 0 : 0.008;
  const color = { coffee: '#f7f3ec', salep: '#b5473a', cocoa: '#2f7a4a' }[kind];
  vessel.add(mesh(cylinder(geometries, radius, radius * 0.82, height, 18, true), materials.matte(color)));
  const bottom = mesh(cylinder(geometries, radius * 0.82, radius * 0.82, 0.003, 18), materials.matte(color));
  vessel.add(bottom);
  const handle = mesh(geometries.get(`gift:handle:${kind}`, () => new THREE.TorusGeometry(height * 0.28, 0.004, 6, 12)), materials.matte(color));
  handle.position.set(radius + height * 0.18, height * 0.55, 0);
  vessel.add(handle);
  // The surface of what is in the cup, lower as it is drunk.
  const surface = mesh(cylinder(geometries, radius * 0.95, radius * 0.95, 0.003, 18), materials.matte({ coffee: '#3b2416', salep: '#f1e3c8', cocoa: '#5b3522' }[kind]), false);
  vessel.add(surface);
  let dust: THREE.Object3D | null = null;
  if (kind === 'cocoa') {
    dust = new THREE.Group();
    for (const [x, z] of [[-0.013, 0.008], [0.012, 0.013], [0.003, -0.015]] as const) {
      const marshmallow = mesh(geometries.roundBox(0.018, 0.014, 0.018, 0.005), materials.matte('#fffaf3'));
      marshmallow.position.set(x, 0.004, z);
      marshmallow.rotation.y = x * 60;
      dust.add(marshmallow);
    }
    vessel.add(dust);
  } else if (!coffee) {
    dust = mesh(cylinder(geometries, radius * 0.5, radius * 0.5, 0.002, 12), materials.matte('#8a5530'), false);
    vessel.add(dust);
  }
  group.add(vessel);
  return {
    group,
    lifted: vessel,
    setLevel(level) {
      const share = Math.min(1, Math.max(0, level));
      surface.visible = share > 0.03;
      surface.position.y = 0.004 + (height - 0.01) * share;
      if (dust) {
        dust.visible = share > 0.6;
        dust.position.y = surface.position.y + 0.003;
      }
    },
  };
}

/** A latte in a tall glass: coffee under a head of milk foam. */
function buildLatte(materials: Materials, geometries: Geometries, held: boolean): GiftModel {
  const group = new THREE.Group();
  if (!held) group.add(saucer(materials, geometries, 0.05, '#f3efe8'));
  const vessel = new THREE.Group();
  vessel.position.y = held ? 0 : 0.008;
  const coffee = liquid(materials, geometries, '#b07a4f', 0.029, 0.08, 0.006);
  const foam = mesh(cylinder(geometries, 0.029, 0.029, 0.022, 16), materials.matte('#f6efe3'), false);
  vessel.add(coffee.object, foam);
  vessel.add(mesh(cylinder(geometries, 0.033, 0.029, 0.115, 18, true), glassMaterial(materials), false));
  group.add(vessel);
  return {
    group,
    lifted: vessel,
    setLevel(level) {
      const share = Math.min(1, Math.max(0, level));
      coffee.setLevel(share);
      foam.visible = share > 0.08;
      foam.position.y = 0.006 + 0.08 * share;
    },
  };
}

/** A simit on a paper napkin: a ring of bread with sesame, eaten round from one end. */
function buildSimit(materials: Materials, geometries: Geometries, held: boolean): GiftModel {
  const group = new THREE.Group();
  if (!held) {
    const napkin = mesh(geometries.box(0.13, 0.003, 0.13), materials.matte('#f4f1ea'));
    napkin.position.y = 0.0015;
    napkin.rotation.y = 0.4;
    group.add(napkin);
  }
  const ring = new THREE.Group();
  ring.position.y = held ? 0 : 0.016;
  const bread = materials.matte('#c27a35', true);
  const parts: THREE.Mesh[] = [];
  for (let step = 1; step <= SIMIT_STEPS; step += 1) {
    const geometry = geometries.get(`gift:simit:${step}`, () => new THREE.TorusGeometry(0.048, 0.015, 8, 20, (Math.PI * 2 * step) / SIMIT_STEPS).rotateX(Math.PI / 2));
    const part = mesh(geometry, bread);
    part.visible = step === SIMIT_STEPS;
    ring.add(part);
    parts.push(part);
  }
  group.add(ring);
  return {
    group,
    lifted: ring,
    setLevel(level) {
      const left = Math.round(Math.min(1, Math.max(0, level)) * SIMIT_STEPS);
      parts.forEach((part, i) => {
        part.visible = i + 1 === left;
      });
    },
  };
}

/** A gingerbread man on a napkin, eaten a limb at a time: the head first, the body last. */
function buildGingerbread(materials: Materials, geometries: Geometries, held: boolean): GiftModel {
  const group = new THREE.Group();
  if (!held) {
    const napkin = mesh(geometries.box(0.13, 0.003, 0.13), materials.matte('#cfe3d2'));
    napkin.position.y = 0.0015;
    napkin.rotation.y = 0.4;
    group.add(napkin);
  }
  const man = new THREE.Group();
  man.position.y = held ? 0 : 0.01;
  const dough = materials.matte('#b8733a', true);
  const icing = materials.matte('#fffaf2');
  const part = (...made: THREE.Mesh[]) => {
    const limb = new THREE.Group();
    limb.add(...made);
    man.add(limb);
    return limb;
  };
  const piece = (geometry: THREE.BufferGeometry, material: THREE.Material, x: number, y: number, z: number, turn = 0) => {
    const m = mesh(geometry, material);
    m.position.set(x, y, z);
    m.rotation.y = turn;
    return m;
  };
  const limb = geometries.roundBox(0.024, 0.014, 0.044, 0.007);
  const line = geometries.box(0.018, 0.002, 0.004);
  const dot = geometries.get('gift:icingDot', () => new THREE.SphereGeometry(0.0035, 8, 6));
  // He lies on his back, his head away from who eats him.
  const body = part(
    piece(geometries.roundBox(0.04, 0.014, 0.05, 0.007), dough, 0, 0, 0),
    piece(dot, materials.matte('#c8202b'), 0, 0.007, -0.01),
    piece(dot, materials.matte('#2f7a4a'), 0, 0.007, 0.006),
  );
  const arms = [-1, 1].map(side => part(
    piece(limb, dough, side * 0.032, 0, -0.012, side * -1.15),
    piece(line, icing, side * 0.04, 0.007, -0.016, side * 0.42 + Math.PI / 2),
  ));
  const legs = [-1, 1].map(side => part(
    piece(limb, dough, side * 0.016, 0, 0.038, side * 0.3),
    piece(line, icing, side * 0.02, 0.007, 0.05, side * 0.3),
  ));
  const headDisc = geometries.get('gift:gingerHead', () => new THREE.CylinderGeometry(0.023, 0.023, 0.014, 18));
  const head = part(
    piece(headDisc, dough, 0, 0, -0.043),
    piece(dot, icing, -0.008, 0.007, -0.049),
    piece(dot, icing, 0.008, 0.007, -0.049),
    piece(line, icing, 0, 0.007, -0.036),
  );
  // From the last bite to the first.
  const order = [body, legs[0], legs[1], arms[0], arms[1], head];
  group.add(man);
  return {
    group,
    lifted: man,
    setLevel(level) {
      const left = Math.round(Math.min(1, Math.max(0, level)) * order.length);
      order.forEach((bit, i) => {
        bit.visible = i < left;
      });
    },
  };
}

/** A slice of layer cake with a strawberry, on a plate with a fork; it gets smaller as it is eaten. */
function buildCake(materials: Materials, geometries: Geometries): GiftModel {
  const group = new THREE.Group();
  group.add(saucer(materials, geometries, 0.065));
  const slice = new THREE.Group();
  slice.position.y = 0.008;
  const wedge = (height: number, color: string, y: number) => {
    const part = mesh(geometries.get(`gift:wedge:${height}`, () => new THREE.CylinderGeometry(0.055, 0.055, height, 10, 1, false, -0.42, 0.84).translate(0, height / 2, 0)), materials.matte(color));
    part.position.y = y;
    slice.add(part);
  };
  wedge(0.022, '#f3d9a4', 0);
  wedge(0.006, '#f6f1ea', 0.022);
  wedge(0.018, '#e9c88f', 0.028);
  wedge(0.006, '#fdf9f3', 0.046);
  slice.position.z = -0.025;
  const berry = mesh(geometries.get('gift:berry', () => new THREE.SphereGeometry(0.011, 10, 8)), materials.matte('#d8303c'));
  berry.position.set(0, 0.058, 0.03);
  slice.add(berry);
  group.add(slice);
  const fork = mesh(geometries.box(0.006, 0.002, 0.07), materials.shiny('#c9ccd2'));
  fork.position.set(0.04, 0.01, 0.01);
  fork.rotation.y = 0.3;
  group.add(fork);
  return {
    group,
    lifted: null,
    setLevel(level) {
      const share = Math.min(1, Math.max(0, level));
      slice.visible = share > 0.04;
      slice.scale.set(0.35 + 0.65 * share, 1, 0.35 + 0.65 * share);
      berry.visible = share > 0.55;
    },
  };
}

/** The side of one diamond of baklava, on the plate and in the hand. */
const BAKLAVA_SIDE = 0.024;

/** The places of the diamonds on the plate: two rows of three, as many as {@link PIECES} says. */
function baklavaSpots(count: number): Array<[number, number]> {
  const spots: Array<[number, number]> = [];
  for (let i = 0; i < count; i += 1) {
    const row = Math.floor(i / 3);
    const column = i % 3;
    spots.push([(column - 1) * 0.036, row === 0 ? 0.02 : -0.02]);
  }
  return spots;
}

/** Diamonds of baklava with pistachio on a plate; one fewer with each bite, from when it is picked up. */
function buildBaklava(materials: Materials, geometries: Geometries): GiftModel {
  const group = new THREE.Group();
  group.add(saucer(materials, geometries, 0.07, '#f2eee6'));
  const pieces: THREE.Group[] = [];
  for (const [x, z] of baklavaSpots(PIECES['gift.baklava'] ?? 6)) {
    const piece = new THREE.Group();
    const body = mesh(geometries.box(BAKLAVA_SIDE, 0.016, BAKLAVA_SIDE), materials.matte('#d9a24a', true));
    body.position.y = 0.016;
    const nut = mesh(geometries.box(0.012, 0.004, 0.012), materials.matte('#7fae3f'));
    nut.position.y = 0.026;
    piece.add(body, nut);
    piece.position.set(x, 0, z);
    piece.rotation.y = Math.PI / 4;
    group.add(piece);
    pieces.push(piece);
  }
  const show = (share: number) => {
    const left = Math.ceil(Math.min(1, Math.max(0, share)) * pieces.length - 1e-6);
    pieces.forEach((piece, i) => {
      piece.visible = i < left;
    });
  };
  return {
    group,
    lifted: null,
    setLevel: show,
    setLeft(left, of) {
      show(of > 0 ? left / of : 0);
    },
  };
}

/** What the hand brings to the mouth of a gift eaten from its plate: a forkful of cake, a piece of baklava. */
function buildBite(materials: Materials, geometries: Geometries, item: 'gift.cake' | 'gift.baklava'): GiftModel {
  const group = new THREE.Group();
  if (item === 'gift.cake') {
    const fork = mesh(geometries.box(0.006, 0.002, 0.07), materials.shiny('#c9ccd2'));
    fork.position.z = 0.02;
    const bite = mesh(geometries.box(0.016, 0.014, 0.016), materials.matte('#f3d9a4'));
    bite.position.set(0, 0.008, 0.05);
    group.add(fork, bite);
    // The fork comes back empty.
    return { group, lifted: group, setLevel: () => {}, setBitten: bitten => { bite.visible = !bitten; } };
  }
  const piece = new THREE.Group();
  const body = mesh(geometries.box(BAKLAVA_SIDE, 0.016, BAKLAVA_SIDE), materials.matte('#d9a24a', true));
  body.rotation.y = Math.PI / 4;
  const nut = mesh(geometries.box(0.012, 0.004, 0.012), materials.matte('#7fae3f'));
  nut.position.y = 0.01;
  piece.add(body, nut);
  group.add(piece);
  // A piece is eaten whole: the hand comes back with nothing.
  return { group, lifted: group, setLevel: () => {}, setBitten: bitten => { piece.visible = !bitten; } };
}

/** The gift as it stands on a desk or the robot's tray. */
export function buildGiftModel(item: GiftItem, materials: Materials, geometries: Geometries): GiftModel {
  switch (item) {
    case 'gift.tea': return buildTea(materials, geometries, false);
    case 'gift.ayran': return buildTall(materials, geometries, false, 'ayran');
    case 'gift.lemonade': return buildTall(materials, geometries, false, 'lemonade');
    case 'gift.turkishcoffee': return buildCup(materials, geometries, false, 'coffee');
    case 'gift.salep': return buildCup(materials, geometries, false, 'salep');
    case 'gift.cocoa': return buildCup(materials, geometries, false, 'cocoa');
    case 'gift.latte': return buildLatte(materials, geometries, false);
    case 'gift.simit': return buildSimit(materials, geometries, false);
    case 'gift.gingerbread': return buildGingerbread(materials, geometries, false);
    case 'gift.cake': return buildCake(materials, geometries);
    case 'gift.baklava': return buildBaklava(materials, geometries);
  }
}

/** What of the gift is in the hand while a sip or a bite has it: the glass, the cup, the simit or a bite. */
export function buildHeldModel(item: GiftItem, materials: Materials, geometries: Geometries): GiftModel {
  const model = heldModel(item, materials, geometries);
  model.group.scale.setScalar(HELD_SCALE);
  return model;
}

function heldModel(item: GiftItem, materials: Materials, geometries: Geometries): GiftModel {
  switch (item) {
    case 'gift.tea': return buildTea(materials, geometries, true);
    case 'gift.ayran': return buildTall(materials, geometries, true, 'ayran');
    case 'gift.lemonade': return buildTall(materials, geometries, true, 'lemonade');
    case 'gift.turkishcoffee': return buildCup(materials, geometries, true, 'coffee');
    case 'gift.salep': return buildCup(materials, geometries, true, 'salep');
    case 'gift.cocoa': return buildCup(materials, geometries, true, 'cocoa');
    case 'gift.latte': return buildLatte(materials, geometries, true);
    case 'gift.simit': return buildSimit(materials, geometries, true);
    case 'gift.gingerbread': return buildGingerbread(materials, geometries, true);
    case 'gift.cake': return buildBite(materials, geometries, 'gift.cake');
    case 'gift.baklava': return buildBite(materials, geometries, 'gift.baklava');
  }
}

/** Whether `item` is a gift this version can build a model of. */
export function hasGiftModel(item: string): boolean {
  return isGiftItem(item);
}

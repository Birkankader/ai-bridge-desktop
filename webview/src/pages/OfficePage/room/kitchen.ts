import type * as THREE from 'three';
import { heart, make, type Kit, type KitThing, type Triple } from './kit';
import type { Geometries, Materials, RoomPalette } from './materials';
import { fitText } from './season';
import { KITCHEN } from './wander';

/**
 * The office's kitchen: a fridge and a counter with a coffee
 * machine against the back wall, a board with its name and a shelf of cups over them, and a mat before
 * them. The office's robot waits at the counter's end and takes every order from it (gifts.ts). Built with
 * its back to the wall at z = 0 and its left end at x = 0; how big it is and where it stands is
 * {@link KITCHEN}, for the walks to keep off it.
 */

/** Where the robot takes an order from the counter and leaves the empties, from the kitchen's left end. */
export const ORDER_SPOT = { x: KITCHEN.wide - 0.24, z: 0.3 } as const;

/** What stands on the floor. */
export function buildKitchen(palette: RoomPalette, materials: Materials, geometries: Geometries): KitThing {
  return make(kit => {
    fridge(kit.part([KITCHEN.fridge / 2, 0, 0.29]));
    counter(kit.part([(KITCHEN.fridge + KITCHEN.wide) / 2, 0, 0.26]), KITCHEN.wide - KITCHEN.fridge - 0.02);
  }, materials, geometries, `kitchen:${palette.night ? 'night' : 'day'}`);
}

/** A white cup on a saucer, empty; the machine fills the same ones. */
export function cupShape(kit: Kit, [x, y, z]: Triple, blush = '#ffd9c9'): void {
  kit.lathe('#ffffff', [[0, 0], [0.05, 0.002], [0.066, 0.01], [0.064, 0.014], [0.03, 0.008], [0, 0.008]], [x, y, z], { surface: 'shiny' });
  kit.lathe([blush, '#ffffff'], [[0, 0.01], [0.024, 0.01], [0.038, 0.03], [0.042, 0.066], [0.038, 0.066], [0.034, 0.032], [0, 0.02]], [x, y, z], { surface: 'shiny' });
  kit.ring('#ffffff', 0.016, 0.005, [x + 0.05, y + 0.042, z], { surface: 'shiny' });
}

function fridge(kit: Kit): void {
  const [w, h, d] = [KITCHEN.fridge - 0.04, 1.52, 0.5];
  kit.box(['#e9b7a6', '#f6d5c6'], [w, h, d], [0, h / 2 + 0.03, 0], { round: 0.07, surface: 'shiny' });
  kit.box('#4b4550', [w - 0.08, 0.05, d - 0.08], [0, 0.025, 0], { round: 0.01 });
  // The gap between its two doors, and their handles.
  kit.box('#c98f7d', [w + 0.002, 0.012, d * 0.5], [0, 1.03, d / 4 + 0.001], { round: 0.004 });
  for (const [y, tall] of [[1.21, 0.2], [0.8, 0.28]] as const) kit.capsule('#f5f1ea', 0.014, tall, [-w / 2 + 0.08, y, d / 2 + 0.02], { surface: 'shiny' });
  // What people stuck on it: a heart, a star of a magnet and two notes.
  kit.flat('#e2574c', heart(0.06), 0.012, [0.09, 1.34, d / 2 + 0.006], { surface: 'shiny' });
  kit.box('#ffe9a8', [0.11, 0.11, 0.004], [0.1, 0.86, d / 2 + 0.003], { turn: [0, 0, 0.08], round: 0.002 });
  kit.box('#bfe3d4', [0.1, 0.12, 0.004], [0.02, 0.7, d / 2 + 0.003], { turn: [0, 0, -0.1], round: 0.002 });
  kit.ball('#7d8fd0', 0.012, [0.1, 0.905, d / 2 + 0.006], { detail: 8 });
  kit.ball('#e58aa5', 0.012, [0.02, 0.75, d / 2 + 0.006], { detail: 8 });
  // A basket of fruit on top.
  kit.lathe(['#a9714a', '#d9a878'], [[0, 0], [0.09, 0], [0.13, 0.07], [0.12, 0.07], [0.085, 0.012], [0, 0.012]], [0, h + 0.03, 0]);
  for (const [i, color] of ['#e0603f', '#f2b233', '#8fbf5a', '#e0603f', '#f2b233'].entries()) {
    kit.ball(color, 0.042, [Math.sin(i * 2.5) * 0.055, h + 0.09 + (i > 3 ? 0.035 : 0), Math.cos(i * 2.5) * 0.055], { detail: 12 });
  }
}

function counter(kit: Kit, wide: number): void {
  const top = KITCHEN.top;
  const half = wide / 2;
  const cabinet = top - 0.09;
  kit.box(['#54857a', '#74a898'], [wide - 0.04, cabinet, 0.42], [0, 0.05 + cabinet / 2, -0.02], { round: 0.02 });
  kit.box('#37423f', [wide - 0.1, 0.06, 0.36], [0, 0.03, -0.02], { round: 0.01 });
  kit.box(['#d9ab7c', '#f0d2ac'], [wide, 0.045, 0.5], [0, top - 0.0225, 0], { round: 0.018 });
  // Its doors, each with a round knob.
  const doors = 4;
  for (let i = 0; i < doors; i += 1) {
    const each = (wide - 0.12) / doors;
    const x = (i + 0.5 - doors / 2) * each;
    kit.box(['#5f9487', '#80b3a3'], [each - 0.03, cabinet - 0.1, 0.02], [x, 0.05 + cabinet / 2, 0.195], { round: 0.012 });
    kit.ball(GOLDEN, 0.014, [x + (i % 2 ? -1 : 1) * (each / 2 - 0.045), cabinet - 0.06, 0.215], { surface: 'shiny', detail: 10 });
  }

  // The coffee machine, making one.
  const m = -half + 0.27;
  kit.box(['#cf5b45', '#f08a6b'], [0.4, 0.4, 0.3], [m, top + 0.2, -0.05], { round: 0.05, surface: 'shiny' });
  kit.box('#33303a', [0.3, 0.17, 0.05], [m, top + 0.135, 0.09], { round: 0.02 });
  kit.box('#e9e4f2', [0.34, 0.02, 0.2], [m, top + 0.01, 0.1], { round: 0.008, surface: 'shiny' });
  kit.rod('#e9e4f2', 0.02, 0.05, [m, top + 0.205, 0.13], { surface: 'shiny' });
  for (const [i, color] of ['#8ff0c4', '#ffd977', '#ffffff'].entries()) kit.ball(color, 0.014, [m - 0.1 + i * 0.045, top + 0.325, 0.1], { surface: 'glow', detail: 8 });
  kit.flat('#ffffff', heart(0.06), 0.012, [m + 0.09, top + 0.325, 0.104], { surface: 'shiny' });
  cupShape(kit, [m, top + 0.02, 0.11]);
  kit.steam([m, top + 0.075, 0.11], 0.16);
  for (const x of [-0.11, 0, 0.11]) cupShape(kit, [m + x, top + 0.4, -0.05]);

  // A sink with its tap, and a kettle.
  const s = m + 0.47;
  kit.box('#b9c3c8', [0.32, 0.012, 0.28], [s, top + 0.003, 0.02], { round: 0.005, surface: 'shiny' });
  kit.box('#7d888e', [0.26, 0.01, 0.2], [s, top + 0.007, 0.035], { round: 0.004 });
  kit.tube('#dfe5e8', [[s, top, -0.13], [s, top + 0.2, -0.13], [s, top + 0.25, -0.07], [s, top + 0.19, 0.0]], 0.012, { surface: 'shiny' });
  kit.ball('#dfe5e8', 0.018, [s + 0.06, top + 0.02, -0.13], { surface: 'shiny', detail: 10 });

  // A jar of biscuits and a little plant; the end of the counter is the robot's, for the orders.
  const j = s + 0.25;
  kit.rod('#ffffff', 0.065, 0.15, [j, top + 0.075, -0.06], { surface: 'glass' });
  kit.rod('#c4946a', 0.069, 0.025, [j, top + 0.16, -0.06]);
  for (let i = 0; i < 8; i += 1) {
    kit.rod(i % 2 ? '#d9a05f' : '#b9793f', 0.032, 0.013, [j + Math.sin(i * 2.4) * 0.024, top + 0.012 + i * 0.013, -0.06 + Math.cos(i * 2.4) * 0.024], { turn: [0.3, i, 0], sides: 14 });
  }
  // The mat the orders stand on.
  kit.rod('#ffffff', 0.13, 0.006, [half - 0.24, top + 0.003, ORDER_SPOT.z - 0.26], { sides: 32 });
  kit.ring('#e2574c', 0.115, 0.004, [half - 0.24, top + 0.006, ORDER_SPOT.z - 0.26], { turn: [Math.PI / 2, 0, 0] });
}

const GOLDEN = '#e5b95c';

/** What hangs on the wall over the counter: the kitchen's name on a board, and a shelf of cups and jars. */
export function buildKitchenWall(name: string, materials: Materials, geometries: Geometries): THREE.Group {
  const middle = (KITCHEN.fridge + KITCHEN.wide) / 2;
  return make(kit => {
    const shelf = kit.part([middle, 1.46, 0]);
    shelf.box(['#c9966a', '#e4bd92'], [1.3, 0.035, 0.2], [0, 0, 0.1], { round: 0.012 });
    for (const x of [-0.5, 0.5]) shelf.tube('#4b4550', [[x, -0.12, 0.012], [x, -0.03, 0.03], [x, -0.02, 0.15]], 0.009);
    for (let i = 0; i < 3; i += 1) {
      const color = ['#e58aa5', '#7fbfa6', '#e9b465'][i];
      shelf.lathe(color, [[0, 0], [0.036, 0], [0.04, 0.085], [0.035, 0.085], [0.031, 0.01], [0, 0.01]], [-0.54 + i * 0.12, 0.018, 0.1], { surface: 'shiny' });
      shelf.ring(color, 0.022, 0.006, [-0.5 + i * 0.12, 0.062, 0.1], { surface: 'shiny' });
    }
    // Plates on edge, jars of coffee and tea, and a plant that hangs down.
    for (let i = 0; i < 4; i += 1) shelf.rod(i % 2 ? '#fff6ea' : '#dfeae6', 0.085, 0.01, [-0.1 + i * 0.022, 0.105, 0.1], { turn: [0, 0, Math.PI / 2 - 0.12], surface: 'shiny', sides: 28 });
    for (const [i, color] of ['#7a5238', '#8fae5d', '#d98a4a'].entries()) {
      shelf.rod(color, 0.036, 0.075, [0.12 + i * 0.105, 0.056, 0.1]);
      shelf.rod('#ffffff', 0.041, 0.1, [0.12 + i * 0.105, 0.068, 0.1], { surface: 'glass' });
      shelf.rod('#c4946a', 0.042, 0.02, [0.12 + i * 0.105, 0.127, 0.1]);
    }
    shelf.lathe(['#cf7f5d', '#e5a07f'], [[0, 0], [0.045, 0], [0.06, 0.08], [0.052, 0.08], [0, 0.066]], [0.54, 0.018, 0.1]);
    for (let i = 0; i < 7; i += 1) {
      const angle = -0.9 + i * 0.75;
      const [x, z] = [Math.sin(angle) * 0.09, 0.03 + Math.abs(Math.cos(angle)) * 0.06];
      shelf.tube(i % 2 ? '#5d9b77' : '#7db78f', [[0.54, 0.09, 0.1], [0.54 + x * 0.8, 0.12, 0.1 + z * 0.8], [0.54 + x * 1.3, 0.02, 0.1 + z * 1.2], [0.54 + x * 1.4, -0.12 - (i % 3) * 0.05, 0.1 + z * 1.2]], 0.008);
      for (let k = 0; k < 3; k += 1) shelf.ball(i % 2 ? '#5d9b77' : '#7db78f', 0.022, [0.54 + x * (1 + k * 0.18), 0.1 - k * 0.09, 0.1 + z * (1 + k * 0.1)], { scale: [1, 0.6, 1], detail: 8 });
    }

    const board = kit.part([middle, 1.93, 0]);
    for (const side of [-1, 1]) board.tube('#c9a27a', [[side * 0.3, 0.13, 0.03], [side * 0.3, 0.22, 0.01]], 0.006);
    board.box(['#a86f49', '#c78d62'], [0.9, 0.3, 0.04], [0, 0, 0.03], { round: 0.02 });
    board.picture([0.83, 0.23], [0, 0, 0.0515], (c, w, h) => {
      c.fillStyle = '#3f5f57';
      c.fillRect(0, 0, w, h);
      c.strokeStyle = '#ffdf94';
      c.lineWidth = h * 0.03;
      c.strokeRect(h * 0.09, h * 0.09, w - h * 0.18, h * 0.82);
      c.textAlign = 'center';
      c.textBaseline = 'middle';
      c.fillStyle = '#ffffff';
      fitText(c, name, h * 0.56, w * 0.8);
      c.fillText(name, w / 2, h * 0.53);
    }, { pixels: 512 });
  }, materials, geometries).object;
}

/** The mat on the floor before the counter: a runner with stripes, its middle at the origin. */
export function buildKitchenMat(palette: RoomPalette, materials: Materials, geometries: Geometries): THREE.Group {
  const [base, stripe, edge] = palette.night ? ['#8a5a56', '#a97a63', '#6d4546'] : ['#efc3ae', '#f8e3d2', '#dd9a83'];
  const { object } = make(kit => {
    const [w, d] = [1.7, 0.78];
    kit.box(edge, [w, 0.01, d], [0, 0.007, 0], { round: 0.004 });
    kit.box(base, [w - 0.08, 0.01, d - 0.08], [0, 0.0085, 0], { round: 0.004 });
    for (const z of [-0.24, -0.12, 0, 0.12, 0.24]) kit.box(stripe, [w - 0.08, 0.01, 0.045], [0, 0.0095, z], { round: 0.004 });
    // Its fringes.
    for (let i = 0; i < 16; i += 1) for (const side of [-1, 1]) kit.box(stripe, [0.06, 0.008, 0.016], [side * (w / 2 + 0.025), 0.006, (i / 15 - 0.5) * (d - 0.05)], { round: 0.003 });
  }, materials, geometries, `kitchen:mat:${palette.night ? 'night' : 'day'}`);
  object.traverse(child => { child.castShadow = false; });
  return object;
}

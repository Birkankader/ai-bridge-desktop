import { type Kit, type Paint, type Triple } from '../kit';

const TAU = Math.PI * 2, FLAT = [Math.PI / 2, 0, 0], WOOD = ['#d9ab7c', '#f0d2ac'], LEG = '#c4946a';
const CUSHIONS = ['#e58aa5', '#a08be0', '#7fbfa6', '#e9b465'];
const TABLE_TOP = 0.64;

/** From the middle of the café table to the middle of each of its four chairs, and how high one sits there. */
export const CAFE = { reach: 0.74, seat: 0.425 };

/** A round table with a vase of flowers and four soft chairs around it. */
export function cafeTable(kit: Kit): void {
  kit.rod(WOOD, 0.46, 0.045, [0, TABLE_TOP - 0.0225, 0], { sides: 48 });
  kit.ring(LEG, 0.46, 0.012, [0, TABLE_TOP - 0.022, 0], { turn: FLAT });
  kit.lathe(['#54456f', '#7a68a0'], [[0, 0], [0.24, 0], [0.24, 0.02], [0.06, 0.06], [0.04, 0.12], [0.04, 0.52], [0.13, 0.6], [0, 0.6]], [0, 0, 0]);
  kit.rod('#fffaf4', 0.15, 0.004, [0, TABLE_TOP + 0.002, 0], { sides: 32 });
  for (let i = 0; i < 16; i += 1) kit.ball('#fffaf4', 0.02, [Math.sin((i / 16) * TAU) * 0.152, TABLE_TOP + 0.002, Math.cos((i / 16) * TAU) * 0.152], { scale: [1, 0.12, 1], detail: 8 });
  kit.lathe(['#f4a9c4', '#fde3ec'], [[0, 0], [0.04, 0], [0.058, 0.04], [0.05, 0.085], [0.026, 0.115], [0.034, 0.14], [0.026, 0.14], [0.018, 0.115], [0, 0.1]], [0, TABLE_TOP, 0], { surface: 'shiny' });
  const flowers = kit.part([0, TABLE_TOP + 0.13, 0]);
  ['#ff8fb3', '#fff3f7', '#ffd06b', '#c9a7f5', '#ff8fb3'].forEach((color, i, all) => {
    const angle = (i / all.length) * TAU, out = i ? 0.065 : 0, tall = 0.12 + (i % 2) * 0.035;
    const [x, z] = [Math.sin(angle) * out, Math.cos(angle) * out];
    flowers.tube('#5d9b77', [[0, -0.04, 0], [x * 0.5, tall * 0.5, z * 0.5], [x, tall, z]], 0.004);
    for (let k = 0; k < 6; k += 1) flowers.ball(color, 0.017, [x + Math.sin((k * Math.PI) / 3) * 0.02, tall + 0.004, z + Math.cos((k * Math.PI) / 3) * 0.02], { scale: [1, 0.55, 1], detail: 8 });
    flowers.ball('#f2b233', 0.012, [x, tall + 0.012, z], { detail: 8 });
  });
  kit.moves(clock => {
    flowers.group.rotation.z = Math.sin(clock * 0.8) * 0.03;
  });
  CUSHIONS.forEach((color, i) => {
    const angle = (i / CUSHIONS.length) * TAU;
    chair(kit.part([Math.sin(angle) * CAFE.reach, 0, Math.cos(angle) * CAFE.reach], [0, angle + Math.PI, 0]), color);
  });
}

/** Faces +z like the person on it. */
function chair(kit: Kit, color: Paint): void {
  kit.rod(color, 0.225, 0.07, [0, 0.39, 0], { sides: 28 });
  kit.rod(LEG, 0.2, 0.025, [0, 0.345, 0], { sides: 24 });
  for (const x of [-1, 1]) {
    for (const z of [-1, 1]) kit.tube(LEG, [[x * 0.13, 0.34, z * 0.13], [x * 0.18, 0.016, z * 0.18]], 0.016);
    kit.tube(LEG, [[x * 0.15, 0.36, -0.15], [x * 0.17, 0.62, -0.215]], 0.014);
  }
  // The back bends around whoever leans against it.
  for (let i = -3; i <= 3; i += 1) kit.ball(color, 0.085, [Math.sin(i * 0.27) * 0.24, 0.66 - Math.abs(i) * 0.008, -Math.cos(i * 0.27) * 0.24], { scale: [0.8, 1.35, 0.42], turn: [0, i * 0.27, 0], detail: 12 });
}

/** A round rug with a lighter ring near its edge. */
export function roundRug(kit: Kit): void {
  disc(kit, '#b19ddb', 1.3, 0.008);
  disc(kit, '#d2c5ec', 1.18, 0.0105);
  disc(kit, '#f3edfb', 0.98, 0.012);
  disc(kit, '#d2c5ec', 0.93, 0.0135);
}

function disc(kit: Kit, color: Paint, radius: number, height: number): void {
  kit.lathe(color, [[radius, 0], [radius, height - 0.003], [radius - 0.006, height], [0, height]], [0, 0, 0], { sides: 56 });
}

/** A striped runner with fringes at both ends. */
export function stripedRug(kit: Kit): void {
  const [wide, deep] = [2.2, 1.2], stripe = deep / 9;
  for (let i = 0; i < 9; i += 1) kit.box(i % 2 === 0 ? '#e9a08a' : '#fbe9dc', [wide, 0.012, stripe + 0.001], [0, 0.006, (i - 4) * stripe], { round: 0.003 });
  const fringe: Triple[] = Array.from({ length: 24 }, (_, i) => [0, 0.004, ((i + 0.5) / 24 - 0.5) * (deep - 0.03)]);
  for (const side of [-1, 1]) for (const [, y, z] of fringe) kit.box('#fbe9dc', [0.07, 0.005, 0.014], [side * (wide / 2 + 0.033), y, z], { round: 0.002 });
}

import * as THREE from 'three';
import { disc, heart, star, type Kit, type Pair, type Paint, type Triple } from '../kit';

const GOLD = ['#c08a35', '#f0cf83'], LYING = [-Math.PI / 2, 0, 0];

/** A round make-up mirror with warm bulbs around it, on a tray with a lipstick and a powder. */
export function vanityMirror(kit: Kit): void {
  kit.lathe(['#8f74bb', '#cdbaea'], [[0, 0], [0.09, 0], [0.1, 0.006], [0.102, 0.018], [0.096, 0.018], [0.092, 0.011], [0, 0.011]], [0, 0, 0], { sides: 36 });
  kit.ring(GOLD, 0.099, 0.0035, [0, 0.018, 0], { turn: LYING, surface: 'shiny' });
  kit.lathe(GOLD, [[0.03, 0.01], [0.026, 0.018], [0.009, 0.026], [0.008, 0.05], [0.014, 0.058], [0.008, 0.066], [0.008, 0.11]], [0, 0, -0.04], { surface: 'shiny', sides: 16 });
  const mirror = kit.part([0, 0.202, -0.038], [-0.1, 0, 0]), face = [Math.PI / 2, 0, 0];
  mirror.lathe('#e39aab', [[0, -0.014], [0.085, -0.014], [0.1, -0.006], [0.1, 0.006], [0.096, 0.01], [0, 0.01]], [0, 0, 0], { turn: face, sides: 40 });
  mirror.ring(GOLD, 0.1, 0.005, [0, 0, 0], { surface: 'shiny' });
  mirror.ring(GOLD, 0.069, 0.004, [0, 0, 0.011], { surface: 'shiny' });
  mirror.picture([0.19, 0.19], [0, 0, 0.0125], (c, w, h) => {
    disc(c, w / 2, h / 2, w * 0.36);
    c.clip();
    drawMirror(c, w, h);
  }, { clear: true });
  for (let i = 0; i < 12; i += 1) {
    const angle = (i / 12) * Math.PI * 2, [x, y] = [Math.sin(angle) * 0.084, Math.cos(angle) * 0.084];
    mirror.rod('#e2b860', 0.0095, 0.006, [x, y, 0.012], { turn: face, sides: 10, surface: 'shiny' });
    mirror.ball(['#ffd98a', '#fff7dc'], 0.0095, [x, y, 0.019], { surface: 'glow', detail: 10 });
  }
  mirror.ring(GOLD, 0.07, 0.0025, [0, 0, -0.014], { surface: 'shiny' });
  for (let i = 0; i < 6; i += 1) mirror.ball(['#fbe6df', '#fff6ee'], 0.017, [Math.sin(i * 1.047) * 0.022, Math.cos(i * 1.047) * 0.022, -0.016], { scale: [0.8, 1.25, 0.3], turn: [0, 0, -i * 1.047], detail: 10 });
  mirror.ball('#e8b04a', 0.012, [0, 0, -0.018], { scale: [1, 1, 0.6], detail: 10 });
  kit.rod(GOLD, 0.03, 0.012, [-0.042, 0.017, 0.042], { surface: 'shiny' });
  kit.rod('#eeb89f', 0.025, 0.004, [-0.042, 0.023, 0.042]);
  kit.ball(['#f3cfd4', '#fff3ee'], 0.021, [-0.036, 0.032, 0.04], { scale: [1, 0.5, 1], turn: [0.1, 0, 0.3], detail: 14 });
  kit.rod('#6d3b63', 0.012, 0.026, [0.045, 0.024, 0.045], { surface: 'shiny', sides: 14 });
  kit.rod(GOLD, 0.01, 0.014, [0.045, 0.044, 0.045], { surface: 'shiny', sides: 14 });
  kit.capsule(['#b52d4c', '#d84a63'], 0.0078, 0.016, [0.045, 0.058, 0.045], { surface: 'shiny' });
}

/** A golden tree hung with necklaces and earrings, in a dish of rings and pearls. */
export function jewelryTree(kit: Kit): void {
  kit.lathe(['#8d74bd', '#cdb9ec'], [[0, 0], [0.05, 0], [0.056, 0.006], [0.094, 0.026], [0.091, 0.029], [0.052, 0.012], [0, 0.011]], [0, 0, 0], { sides: 36 });
  kit.lathe(GOLD, [[0.0935, 0.0245], [0.0965, 0.028], [0.0935, 0.0315], [0.0895, 0.0285]], [0, 0, 0], { surface: 'shiny', sides: 36 });
  kit.tube(GOLD, [[0, 0.008, 0], [0.006, 0.09, 0.003], [-0.005, 0.18, 0], [0.004, 0.262, 0]], 0.0095, { top: 0.005, surface: 'shiny' });
  kit.lathe(GOLD, [[0.03, 0.011], [0.02, 0.016], [0.008, 0.032]], [0, 0, 0], { surface: 'shiny', sides: 14 });
  const branches = [[0.13, -0.092, 0.222, 0.012], [0.16, 0.094, 0.25, 0.006], [0.2, -0.062, 0.296, -0.008], [0.21, 0.052, 0.31, -0.004], [0.12, 0.036, 0.19, 0.066], [0.15, -0.03, 0.225, -0.07]];
  for (const [i, [from, x, y, z]] of branches.entries()) {
    kit.tube(GOLD, [[0, from, 0], [x * 0.55, from + (y - from) * 0.3, z * 0.55], [x, y, z]], 0.006, { top: 0.004, surface: 'shiny', steps: 8 });
    kit.ball('#f3d995', 0.0075, [x, y + 0.002, z], { surface: 'shiny', detail: 8 });
    for (const k of [0, 1]) {
      const side = (i + k) % 2 ? 1 : -1, along = 0.62 + k * 0.22;
      kit.ball(['#7f9f78', '#b9cfa2'], 0.016, [x * along + side * 0.005, from + (y - from) * (along - 0.12) + 0.013, z * along], { scale: [0.5, 1.1, 0.25], turn: [0, 0, side * -0.6], detail: 7 });
    }
  }
  const hang = ([x, y, z]: Triple, wide: number, drop: number, count: number) => Array.from({ length: count }, (_, i) => {
    const t = i / count;
    return [x + Math.sin(t * Math.PI * 2) * Math.sin(t * Math.PI) * wide, y - drop * (1 - Math.cos(t * Math.PI * 2)) * 0.5, z + 0.008];
  });
  hang([-0.074, 0.19, 0.008], 0.03, 0.13, 20).forEach(at => kit.ball(['#f0d5cf', '#fffaf3'], 0.0078, at, { surface: 'shiny', detail: 7 }));
  kit.tube('#e9bd5c', hang([0.074, 0.214, 0.004], 0.026, 0.112, 14), 0.0022, { closed: true, steps: 26, surface: 'shiny' });
  kit.flat('#c8405f', smallHeart(0.038), 0.012, [0.074, 0.086, 0.013], { surface: 'shiny' });
  for (const x of [0.029, 0.043]) {
    kit.rod('#e9bd5c', 0.0014, 0.036, [x, 0.175, 0.067], { sides: 6 });
    kit.lathe(['#1f8a8a', '#74cfc4'], [[0, 0], [0.007, 0.006], [0.006, 0.014], [0, 0.026]], [x, 0.133, 0.067], { surface: 'shiny', sides: 10 });
  }
  hang([-0.018, 0.196, -0.052], 0.024, 0.1, 16).forEach((at, i) => kit.ball(i % 3 ? '#d98a4e' : '#e9bd5c', 0.007, [at[0], at[1], at[2] - 0.016], { surface: 'shiny', detail: 7 }));
  kit.ball(['#5f9fae', '#a5d3d6'], 0.0165, [0.004, 0.279, 0.002], { scale: [0.8, 0.85, 1.1], turn: [-0.25, 0.4, 0], detail: 14 });
  kit.ball(['#7db6c0', '#b9dfdf'], 0.0115, [0.0095, 0.295, 0.013], { detail: 12 });
  kit.rod('#e8a93c', 0.0032, 0.009, [0.0145, 0.294, 0.0255], { turn: [Math.PI / 2, 0, -0.4], sides: 6, top: 0 });
  kit.ball('#4a8896', 0.012, [-0.0045, 0.277, -0.018], { scale: [0.55, 0.3, 1.2], turn: [0.35, 0.4, 0], detail: 8 });
  for (const [x, z] of [[0.0025, 0.0215], [0.0185, 0.0145]] as const) kit.ball('#2b2236', 0.0022, [x, 0.298, z], { detail: 6 });
  for (const [x, z, color, turn] of [[-0.035, 0.05, '#7a4fc0', 0.5], [0.05, 0.04, '#d8486b', -0.4]] as const) {
    kit.add(() => new THREE.TorusGeometry(0.013, 0.0024, 6, 16), GOLD, [x, 0.028, z], { turn: [-0.35, turn, 0], surface: 'shiny' });
    kit.add(() => facets(new THREE.OctahedronGeometry(0.0095)), [color, '#f3d6ee'], [x, 0.046, z - 0.007], { surface: 'shiny' });
  }
  for (const [x, z] of [[0.006, 0.062], [0.019, 0.066], [-0.062, 0.018], [0.03, -0.054], [-0.045, -0.044]] as const) kit.ball('#fff4ea', 0.0078, [x, 0.022, z], { surface: 'shiny', detail: 8 });
}

/** Three perfume bottles on a small mirrored tray. */
export function perfumes(kit: Kit): void {
  const oval = { scale: [1.24, 1, 0.94], sides: 40 };
  for (const [x, z] of [[-0.07, 0.045], [0.07, 0.045], [-0.07, -0.045], [0.07, -0.045]] as const) kit.ball('#d9a94e', 0.008, [x, 0.008, z], { surface: 'shiny', detail: 10 });
  kit.lathe(GOLD, [[0, 0.01], [0.084, 0.01], [0.088, 0.014], [0.088, 0.026], [0.084, 0.026], [0.083, 0.018], [0, 0.018]], [0, 0, 0], { ...oval, surface: 'shiny' });
  kit.picture([0.206, 0.156], [0, 0.0202, 0], (c, w, h) => {
    c.ellipse(w / 2, h / 2, w / 2, h / 2, 0, 0, Math.PI * 2);
    c.clip();
    drawMirror(c, w, h);
  }, { turn: LYING, clear: true });
  const cut = (profile: readonly Pair[], sides: number) => facets(new THREE.LatheGeometry(profile.map(([r, y]) => new THREE.Vector2(r, y)), sides));
  const rose = [-0.062, 0.022, 0.018];
  kit.add(() => cut([[0, 0.004], [0.025, 0.004], [0.032, 0.034], [0.026, 0.056], [0.01, 0.062], [0, 0.062]], 8), ['#d8587c', '#f3a5b5'], rose, { surface: 'shiny' });
  kit.add(() => cut([[0, 0], [0.028, 0], [0.0355, 0.035], [0.029, 0.062], [0.012, 0.072]], 8), '#ffdfe6', rose, { surface: 'glass' });
  kit.rod(GOLD, 0.0125, 0.012, [-0.062, 0.099, 0.018], { surface: 'shiny', sides: 16 });
  kit.add(() => facets(new THREE.IcosahedronGeometry(0.02)), ['#f0b0bd', '#fff0ee'], [-0.062, 0.121, 0.018], { surface: 'shiny' });
  const slim = [-0.012, 0, -0.036];
  kit.box(['#4f9585', '#a9d3bd'], [0.04, 0.104, 0.03], [slim[0], 0.078, slim[2]], { round: 0.008, surface: 'shiny' });
  kit.box('#e3fbf0', [0.046, 0.114, 0.036], [slim[0], 0.081, slim[2]], { round: 0.011, surface: 'glass' });
  for (const side of [-1, 1]) kit.box('#fff6e6', [0.026, 0.034, 0.003], [slim[0], 0.078, slim[2] + side * 0.0195], { round: 0.0014 });
  for (const side of [-1, 1]) kit.flat('#d9a94e', star(0.014, 5, 0.55), 0.002, [slim[0], 0.078, slim[2] + side * 0.0218], { surface: 'shiny' });
  kit.rod(GOLD, 0.011, 0.014, [slim[0], 0.144, slim[2]], { surface: 'shiny', sides: 16 });
  for (let i = 0; i < 6; i += 1) kit.ball(['#f2b8a0', '#fff1e2'], 0.016, [slim[0] + Math.sin(i * 1.047) * 0.016, 0.159, slim[2] + Math.cos(i * 1.047) * 0.016], { scale: [0.72, 0.36, 1.05], turn: [-0.35, i * 1.047, 0], detail: 10 });
  kit.ball('#e8a93c', 0.0095, [slim[0], 0.164, slim[2]], { detail: 10 });
  const round = [0.036, 0.066, 0.01];
  kit.ball(['#7d5cc4', '#c3a8ee'], 0.037, round, { surface: 'shiny' });
  kit.ball('#efe4ff', 0.0412, round, { surface: 'glass', detail: 22 });
  kit.rod(GOLD, 0.02, 0.008, [round[0], 0.025, round[2]], { surface: 'shiny' });
  kit.lathe(GOLD, [[0.017, 0.104], [0.014, 0.112], [0.012, 0.128], [0.016, 0.132], [0.01, 0.142], [0, 0.145]], [round[0], 0, round[2]], { surface: 'shiny', sides: 16 });
  kit.tube('#d9a94e', [[0.044, 0.124, 0.011], [0.074, 0.132, 0.014], [0.094, 0.118, 0.018], [0.094, 0.1, 0.02]], 0.0032, { surface: 'shiny' });
  kit.ball(['#8a3b63', '#c4688c'], 0.0165, [0.093, 0.084, 0.02], { scale: [1, 1.12, 1], detail: 14 });
  tassel(kit, ['#b9567c', '#e0a0b6'], [0.093, 0.066, 0.02], 0.032);
}

/** A plush rabbit with long floppy ears who holds a heart. */
export function plushBunny(kit: Kit): void {
  const fur = ['#dcbfa6', '#f3e0cc'], inner = '#e8a3a4', thread = '#6b4454', satin = ['#4f8f86', '#8cc7b8'];
  kit.ball(fur, 0.069, [0, 0.074, -0.016], { scale: [1, 1.07, 0.9], detail: 20 });
  kit.ball('#fbf1e4', 0.05, [0, 0.074, 0.008], { scale: [0.95, 1.08, 0.86], detail: 14 });
  kit.ball(fur, 0.07, [0, 0.19, -0.004], { scale: [1.1, 0.95, 0.98], detail: 22 });
  for (const side of [-1, 1]) {
    kit.tube('#ecd7c2', [[0.026, 0.244], [0.066, 0.246], [0.091, 0.2], [0.09, 0.135]].map(([x, y]) => [side * x, y, 0]), 0.016, { top: 0.0245, steps: 12 });
    kit.ball(inner, 0.0165, [side * 0.091, 0.166, 0.0175], { scale: [1, 2.7, 0.55], turn: [0.05, 0, side * 0.04], detail: 14 });
    kit.ball(fur, 0.04, [side * 0.046, 0.036, 0.03], { scale: [0.86, 0.86, 1.1], detail: 14 });
    kit.ball(fur, 0.031, [side * 0.05, 0.034, 0.071], { scale: [0.95, 1.08, 0.72], detail: 16 });
    kit.ball(inner, 0.0145, [side * 0.05, 0.028, 0.0895], { scale: [1, 0.85, 0.35], detail: 12 });
    for (const x of [-1, 0, 1]) kit.ball(inner, 0.0055, [side * 0.05 + x * 0.0125, 0.048 - Math.abs(x) * 0.004, 0.0905], { scale: [1, 1, 0.45], detail: 7 });
    kit.tube(fur, [[side * 0.05, 0.122, 0.006], [side * 0.066, 0.1, 0.044], [side * 0.036, 0.088, 0.071]], 0.0165, { top: 0.0185, steps: 10 });
    kit.ball('#33222e', 0.0092, [side * 0.031, 0.195, 0.057], { surface: 'shiny', scale: [1, 1.15, 0.7], detail: 12 });
    kit.ball('#ffffff', 0.003, [side * 0.031 - 0.003, 0.2, 0.0635], { surface: 'glow', detail: 6 });
    kit.ball('#f0a59d', 0.012, [side * 0.046, 0.173, 0.0475], { scale: [1.1, 0.75, 0.4], turn: [0, side * 0.7, 0], detail: 10 });
    kit.add(() => new THREE.TorusGeometry(0.0062, 0.0014, 5, 8, Math.PI), thread, [side * 0.0062, 0.1685, 0.0755], { turn: [0, side * 0.25, Math.PI] });
  }
  kit.ball('#fff6ea', 0.025, [0, 0.173, 0.056], { scale: [1.2, 0.82, 0.78], detail: 16 });
  kit.ball('#cf6f7c', 0.0078, [0, 0.181, 0.075], { scale: [1.25, 0.85, 0.6], detail: 12 });
  kit.rod(thread, 0.0014, 0.01, [0, 0.173, 0.0766], { sides: 6 });
  kit.flat(['#c23d54', '#e36c76'], heart(0.052), 0.024, [0, 0.092, 0.07], { round: 0.009, turn: [-0.15, 0, 0] });
  kit.ring(satin, 0.045, 0.007, [0, 0.132, -0.01], { turn: LYING, surface: 'shiny' });
  bow(kit, satin, [0, 0.132, -0.066], 0.05);
  bow(kit, satin, [0.05, 0.257, 0.02], 0.036, -0.35);
  kit.ball('#fffaf2', 0.025, [0, 0.042, -0.08], { detail: 14 });
}

/** An open music box where a tiny ballerina turns in front of the mirror. */
export function musicBox(kit: Kit): void {
  const paint = '#85609e', hollow = panel(0.176, 0.112, 0.022), z = 0.016;
  hollow.holes.push(panel(0.156, 0.092, 0.014));
  for (const [x, dz] of [[-0.076, 0.044], [0.076, 0.044], [-0.076, -0.044], [0.076, -0.044]] as const) kit.ball(GOLD, 0.011, [x, 0.0095, z + dz], { scale: [1, 0.86, 1], surface: 'shiny', detail: 8 });
  kit.flat(paint, panel(0.176, 0.112, 0.022), 0.012, [0, 0.02, z], { turn: LYING });
  kit.flat(paint, hollow, 0.06, [0, 0.052, z], { turn: LYING, round: 0.004 });
  kit.flat('#c8577c', panel(0.16, 0.096, 0.014), 0.008, [0, 0.062, z], { turn: LYING });
  for (const y of [0.028, 0.076]) {
    const band = panel(0.186, 0.122, 0.026);
    band.holes.push(panel(0.172, 0.108, 0.02));
    kit.flat('#e2b458', band, 0.005, [0, y, z], { turn: LYING, surface: 'shiny' });
  }
  kit.flat('#e2b458', smallHeart(0.026), 0.008, [0, 0.051, z + 0.061], { surface: 'shiny' });
  for (const side of [-1, 1]) {
    kit.tube('#e2b458', [[side * 0.018, 0.05, z + 0.061], [side * 0.036, 0.06, z + 0.061], [side * 0.052, 0.049, z + 0.061], [side * 0.043, 0.043, z + 0.061]], 0.002, { surface: 'shiny', steps: 10 });
    kit.ball('#f6e3ea', 0.005, [side * 0.062, 0.052, z + 0.06], { detail: 8 });
  }
  const lid = kit.part([0, 0.082, z - 0.062], [-0.24, 0, 0]);
  lid.flat(paint, panel(0.176, 0.112, 0.03), 0.018, [0, 0.06, 0], { round: 0.006 });
  const frame = panel(0.154, 0.092, 0.024);
  frame.holes.push(panel(0.146, 0.084, 0.02));
  for (const side of [-1, 1]) lid.flat('#e2b458', frame, 0.004, [0, 0.06, side * 0.0095], { surface: 'shiny' });
  lid.picture([0.146, 0.084], [0, 0.06, 0.0105], (c, w, h) => {
    c.roundRect(0, 0, w, h, h * 0.22);
    c.clip();
    drawMirror(c, w, h);
  }, { clear: true });
  for (let i = 0; i < 5; i += 1) lid.ball('#f3b9c6', 0.013, [Math.sin(i * 1.257) * 0.015, 0.06 + Math.cos(i * 1.257) * 0.015, -0.011], { scale: [0.85, 1.1, 0.35], turn: [0, 0, -i * 1.257], detail: 7 });
  lid.ball('#e8b04a', 0.009, [0, 0.06, -0.014], { scale: [1, 1, 0.6], detail: 10 });
  for (const side of [-1, 1]) for (const k of [0, 1]) lid.ball('#a9c79a', 0.012, [side * (0.034 + k * 0.016), 0.06 + (k ? 0.005 : -0.004), -0.01], { scale: [1.1, 0.5, 0.3], turn: [0, 0, side * (k ? 0.5 : -0.4)], detail: 7 });
  kit.tube(GOLD, [[0.088, 0.048, z], [0.104, 0.048, z], [0.106, 0.052, z], [0.106, 0.074, z]], 0.0032, { surface: 'shiny', steps: 10 });
  kit.ball('#f6e3ea', 0.0085, [0.108, 0.079, z], { surface: 'shiny', detail: 12 });
  kit.rod(GOLD, 0.024, 0.006, [0, 0.068, z + 0.004], { surface: 'shiny' });
  const dancer = kit.part([0, 0.07, z + 0.004]), skin = '#f3c8a8';
  dancer.rod(skin, 0.0032, 0.05, [0, 0.026, 0], { sides: 8, top: 0.005 });
  dancer.tube(skin, [[0.002, 0.05, 0], [0.018, 0.04, 0.012], [0.003, 0.03, 0.004]], 0.0042, { top: 0.003, steps: 10 });
  for (const [i, wide] of [0.074, 0.062, 0.046].entries()) dancer.flat(i % 2 ? '#ffe3ea' : '#f7bccb', star(wide, 12, 0.86), 0.004, [0, 0.049 + i * 0.0045, 0], { turn: [-Math.PI / 2, 0, i * 0.2] });
  dancer.lathe(['#d9688a', '#f0a0b4'], [[0.012, 0.058], [0.0075, 0.066], [0.0105, 0.078], [0, 0.082]], [0, 0, 0], { sides: 14 });
  dancer.ball(skin, 0.0165, [0, 0.097, 0], { detail: 14 });
  dancer.ball('#6b3f2e', 0.0175, [0, 0.1, -0.003], { detail: 12 });
  dancer.ball('#6b3f2e', 0.0085, [0, 0.118, -0.006], { detail: 10 });
  for (const side of [-1, 1]) {
    dancer.tube(skin, [[side * 0.009, 0.077, 0], [side * 0.03, 0.09, 0], [side * 0.028, 0.117, -0.002], [side * 0.006, 0.136, -0.002]], 0.0034, { steps: 10 });
    dancer.ball('#3a2530', 0.0022, [side * 0.006, 0.095, 0.0155], { detail: 6 });
  }
  dancer.lathe('#f6b9c8', [[0.0105, 0.1125], [0.0098, 0.1165]], [0, 0, -0.005], { sides: 12 });
  kit.moves(clock => (dancer.group.rotation.y = 0.5 + clock * 0.7));
}

/** Four hardcover books with reading glasses and a daisy on top. */
export function novels(kit: Kit): void {
  const books = [
    { size: [0.2, 0.036, 0.142], cover: ['#5d3a5f', '#7b4f7c'], turn: 0.06, motif: smallHeart(0.016) },
    { size: [0.186, 0.028, 0.134], cover: ['#c98a2e', '#e6b04d'], turn: -0.1, motif: star(0.018) },
    { size: [0.192, 0.034, 0.13], cover: ['#3f7f7c', '#62a59c'], turn: 0.12, motif: star(0.018, 8, 0.45) },
    { size: [0.17, 0.026, 0.122], cover: ['#bf5d5d', '#df8a80'], turn: -0.05, motif: smallHeart(0.014) },
  ];
  let y = 0;
  for (const { size: [w, h, d], cover, turn, motif } of books) {
    const at = (dx: number, dy: number, dz: number) => [dx * Math.cos(turn) + dz * Math.sin(turn), y + dy, dz * Math.cos(turn) - dx * Math.sin(turn)], turned = { turn: [0, turn, 0] };
    for (const up of [0.0028, h - 0.0028]) kit.add(() => new THREE.BoxGeometry(w, 0.0054, d), cover[1], at(0, up, 0), turned);
    kit.box(cover, [w, h, 0.016], at(0, h / 2, d / 2 - 0.004), { ...turned, round: 0.0075 });
    kit.add(() => new THREE.BoxGeometry(w - 0.014, h - 0.009, d - 0.016), ['#ecd9b8', '#fff6e2'], at(0, h / 2, -0.002), turned);
    for (const k of [0.32, 0.55, 0.76]) kit.add(() => new THREE.BoxGeometry(w - 0.012, 0.0012, d - 0.014), '#d9c19a', at(0, h * k, -0.002), turned);
    for (const x of [-0.42, -0.36, 0.36, 0.42]) kit.add(() => new THREE.BoxGeometry(0.004, h - 0.008, 0.003), '#f2d28a', at(x * w, h / 2, d / 2 + 0.0035), turned);
    kit.flat('#f7dd9c', motif, 0.004, at(0, h / 2, d / 2 + 0.0045), turned);
    for (const x of [-0.17, 0.17]) kit.add(() => new THREE.BoxGeometry(0.03, 0.004, 0.003), '#f2d28a', at(x * w, h / 2, d / 2 + 0.0035), turned);
    y += h;
  }
  kit.tube('#d9485f', [[0.03, 0.082, -0.05], [0.032, 0.081, -0.069], [0.034, 0.062, -0.078], [0.03, 0.036, -0.08]], 0.003);
  for (const side of [-1, 1]) {
    const x = -0.018 + side * 0.03;
    kit.ring('#6b3b2c', 0.0245, 0.0034, [x, y + 0.0275, 0.03], { surface: 'shiny' });
    kit.rod('#e6f3fb', 0.023, 0.002, [x, y + 0.0275, 0.03], { turn: LYING, surface: 'glass' });
    kit.tube('#6b3b2c', [[x + side * 0.024, y + 0.034, 0.029], [x + side * 0.026, y + 0.033, -0.02], [x + side * 0.024, y + 0.006, -0.046]], 0.0026, { surface: 'shiny' });
  }
  kit.tube('#6b3b2c', [[-0.024, y + 0.032, 0.031], [-0.018, y + 0.036, 0.032], [-0.012, y + 0.032, 0.031]], 0.0026, { surface: 'shiny', steps: 8 });
  const daisy = [0.058, y + 0.006, 0.02];
  kit.tube('#7d9b6a', [[0.052, y + 0.003, -0.048], [0.062, y + 0.004, -0.016], daisy], 0.0022);
  for (let i = 0; i < 9; i += 1) kit.ball('#fffaf0', 0.0095, [daisy[0] + Math.sin(i * 0.698) * 0.0125, y + 0.008, daisy[2] + Math.cos(i * 0.698) * 0.0125], { scale: [0.55, 0.3, 1], turn: [0, i * 0.698, 0], detail: 8 });
  kit.ball('#e8a93c', 0.0072, [daisy[0], y + 0.0105, daisy[2]], { scale: [1, 0.7, 1], detail: 10 });
}

/** A sleepy ceramic cup of pencils with golden scissors, beside a notepad and washi tape. */
export function pencils(kit: Kit): void {
  const [cx, cz] = [-0.042, -0.03], ink = '#5b3a4c';
  kit.lathe(['#f2d9c4', '#fff6ea'], [[0, 0], [0.042, 0], [0.05, 0.008], [0.053, 0.05], [0.051, 0.098], [0.047, 0.1], [0.045, 0.096], [0.046, 0.05], [0, 0.04]], [cx, 0, cz], { sides: 32, surface: 'shiny' });
  kit.ring(GOLD, 0.049, 0.003, [cx, 0.099, cz], { turn: LYING, surface: 'shiny' });
  const onCup = (angle: number, y: number, out = 0) => [cx + Math.sin(angle) * (0.0528 + out), y, cz + Math.cos(angle) * (0.0528 + out)];
  for (const side of [-1, 1]) {
    kit.tube(ink, [-0.2, 0, 0.2].map(k => onCup(0.22 + side * 0.4 + k, 0.058 - (k ? 0 : 0.007))), 0.0021, { steps: 8 });
    kit.ball('#ef9c97', 0.0085, onCup(0.22 + side * 0.66, 0.044, -0.001), { scale: [1, 0.75, 0.35], turn: [0, 0.22 + side * 0.66, 0], detail: 10 });
  }
  kit.tube(ink, [-0.12, 0, 0.12].map(k => onCup(0.22 + k, 0.045 - (k ? 0 : 0.005))), 0.0019, { steps: 8 });
  for (let i = 0; i < 7; i += 1) kit.ball(['#d98a4e', '#8fae86', '#c9688a'][i % 3], 0.0085, onCup(1.75 + i * 0.52, i % 2 ? 0.066 : 0.036, -0.002), { scale: [1, 1, 0.4], turn: [0, 1.75 + i * 0.52, 0], detail: 10 });
  const colors = ['#d9556f', '#e9ae3f', '#4f9a94', '#8a6bc4', '#e58a5b', '#7ba36c', '#5b86c4'];
  for (const [i, color] of colors.entries()) {
    const angle = i * 0.9 + 0.5, stick = leaning([cx + Math.sin(angle) * 0.026, 0.06, cz + Math.cos(angle) * 0.026], Math.sin(angle) * 0.2, Math.cos(angle) * 0.2), tall = 0.112 + (i % 3) * 0.013;
    kit.rod(color, 0.0066, tall, stick.at(tall / 2 - 0.01), { sides: 6, turn: stick.turn });
    kit.rod('#f0cf9f', 0.0066, 0.015, stick.at(tall - 0.0025), { sides: 6, top: 0.0025, turn: stick.turn });
    kit.rod(color, 0.0026, 0.007, stick.at(tall + 0.008), { sides: 6, top: 0.0006, turn: stick.turn });
  }
  const pen = leaning([cx - 0.008, 0.06, cz - 0.008], -0.12, -0.1);
  kit.rod('#5d3a5f', 0.0085, 0.13, pen.at(0.055), { turn: pen.turn, sides: 14, surface: 'shiny' });
  kit.rod(GOLD, 0.0089, 0.006, pen.at(0.085), { turn: pen.turn, sides: 14, surface: 'shiny' });
  kit.ball('#5d3a5f', 0.0085, pen.at(0.12), { detail: 12, surface: 'shiny' });
  for (const side of [-1, 1]) {
    kit.ring(GOLD, 0.016, 0.0036, [cx + 0.02 + side * 0.017, 0.168, cz + 0.016], { scale: [0.85, 1.2, 1], turn: [0, 0, side * -0.3], surface: 'shiny' });
    kit.tube(GOLD, [[cx + 0.02 - side * 0.006, 0.09, cz + 0.016], [cx + 0.02, 0.126, cz + 0.016], [cx + 0.02 + side * 0.01, 0.152, cz + 0.016]], 0.0042, { surface: 'shiny', steps: 10 });
  }
  const pad = [0.052, 0, 0.028], turn = -0.16;
  kit.box('#c9688a', [0.098, 0.006, 0.13], [pad[0], 0.003, pad[2]], { turn: [0, turn, 0], round: 0.003 });
  kit.box('#fffaf0', [0.092, 0.01, 0.124], [pad[0], 0.01, pad[2]], { turn: [0, turn, 0], round: 0.003 });
  kit.picture([0.086, 0.116], [pad[0], 0.0172, pad[2]], drawDoodle, { turn: [-Math.PI / 2, 0, turn], pixels: 300 });
  for (const [i, [x, y, z, color]] of ([[0.066, 0.027, -0.028, '#8fae86'], [0.062, 0.045, -0.026, '#e9ae3f']] as const).entries()) {
    kit.lathe(color, [[0.015, -0.008], [0.026, -0.008], [0.027, -0.007], [0.027, 0.007], [0.026, 0.008], [0.015, 0.008]], [x, y, z], { sides: 28 });
    kit.lathe('#fff3df', [[0.0148, -0.0084], [0.017, -0.0084], [0.017, 0.0084], [0.0148, 0.0084], [0.0148, -0.0084]], [x, y, z], { sides: 20 });
    for (let k = 0; k < 12; k += 1) kit.ball('#fffaf0', 0.0034, [x + Math.sin(k * 0.5236 + i) * 0.0268, y, z + Math.cos(k * 0.5236 + i) * 0.0268], { scale: [1, 1, 0.3], turn: [0, k * 0.5236 + i, 0], detail: 6 });
  }
}

function drawDoodle(c: CanvasRenderingContext2D, w: number, h: number) {
  c.fillStyle = '#fffaf0';
  c.fillRect(0, 0, w, h);
  c.fillStyle = '#dccbe8';
  for (let y = h * 0.1; y < h; y += h * 0.085) for (let x = w * 0.08; x < w; x += w * 0.105) disc(c, x, y, w * 0.007);
  c.strokeStyle = '#5b3a4c';
  c.lineWidth = w * 0.022;
  c.lineCap = c.lineJoin = 'round';
  const [x, y, r] = [w * 0.47, h * 0.62, w * 0.25], line = (...points: Pair[]) => {
    c.beginPath();
    points.forEach(([px, py]) => c.lineTo(x + px * r, y + py * r));
    c.stroke();
  };
  c.fillStyle = '#f6c9a2';
  c.beginPath();
  for (const [px, py] of [[-0.98, -0.2], [-0.86, -1.25], [-0.32, -0.92], [0.32, -0.92], [0.86, -1.25], [0.98, -0.2]] as const) c.lineTo(x + px * r, y + py * r);
  c.bezierCurveTo(x + r * 1.15, y + r * 1.1, x - r * 1.15, y + r * 1.1, x - r * 0.98, y - r * 0.2);
  c.fill();
  c.stroke();
  for (const side of [-1, 1]) {
    c.beginPath();
    c.arc(x + side * r * 0.42, y - r * 0.12, r * 0.17, 0.2, Math.PI - 0.2);
    c.stroke();
    c.beginPath();
    c.arc(x + side * r * 0.13, y + r * 0.24, r * 0.13, 0, Math.PI);
    c.stroke();
    for (const up of [0, 0.2]) line([side * 0.8, 0.12 + up], [side * 1.35, 0.02 + up * 1.7]);
  }
  c.fillStyle = '#d9556f';
  for (const [hx, hy, s] of [[0.78, 0.24, 0.1], [0.22, 0.3, 0.065]] as const) {
    disc(c, w * (hx - s * 0.45), h * hy, w * s * 0.52);
    disc(c, w * (hx + s * 0.45), h * hy, w * s * 0.52);
    c.beginPath();
    c.moveTo(w * (hx - s * 0.93), h * hy + w * s * 0.2);
    c.lineTo(w * hx, h * hy + w * s * 1.25);
    c.lineTo(w * (hx + s * 0.93), h * hy + w * s * 0.2);
    c.fill();
  }
}

/** Two goldfish who swim circles in a round bowl, around a tiny castle. */
export function fishbowl(kit: Kit): void {
  const bowl = [[0, 0], [0.05, 0], [0.071, 0.012], [0.09, 0.034], [0.102, 0.064], [0.104, 0.092], [0.097, 0.12], [0.084, 0.142], [0.073, 0.156], [0.072, 0.164], [0.079, 0.176]];
  kit.lathe(['#58b9d2', '#d4f1f6'], bowl, [0, 0.004, 0], { surface: 'clear', sides: 40 });
  kit.rod('#a9e6ee', 0.091, 0.002, [0, 0.131, 0], { surface: 'glass', sides: 32 });
  kit.ring('#eefaff', 0.08, 0.0038, [0, 0.18, 0], { turn: LYING });
  kit.lathe(['#7a5a9e', '#b79ad6'], [[0, 0], [0.066, 0], [0.071, 0.006], [0.068, 0.015], [0.05, 0.007]], [0, 0, 0], { sides: 32 });
  kit.ball(['#d3a468', '#f3d89c'], 0.078, [0, 0.026, 0], { scale: [1, 0.2, 1] });
  const pebbles = ['#e0607c', '#fff0d8', '#7a5cc0', '#2f9c8c', '#e9a42c'];
  for (let i = 0; i < 24; i += 1) {
    const angle = i * 2.4, r = 0.018 + 0.056 * Math.sqrt(i / 24);
    kit.ball(pebbles[i % 5], 0.0095 + Math.sin(i * 5) * 0.002, [Math.sin(angle) * r, 0.041 - r * 0.09, Math.cos(angle) * r], { scale: [1.15, 0.75, 1], detail: 8 });
  }
  for (const [x, z, tall, color] of [[-0.036, -0.004, 0.07, '#1f7d46'], [-0.024, -0.02, 0.088, '#3f9f4c'], [-0.042, -0.02, 0.058, '#74b548'], [-0.014, -0.036, 0.066, '#1f7d46']] as const)
    kit.tube(color, [0, 0.33, 0.66, 1].map(k => [x + Math.sin(k * 5 + x * 90) * 0.006, 0.034 + tall * k, z]), 0.0062, { top: 0.0015, steps: 12 });
  for (const [x, z, r, tall] of [[0.012, -0.014, 0.0165, 0.05], [0.035, -0.002, 0.011, 0.032]] as const) {
    kit.rod(['#b795d6', '#f1e0f7'], r, tall, [x, 0.03 + tall / 2, z], { sides: 14 });
    kit.rod(['#b8385f', '#ef7f9c'], r * 1.35, r * 1.9, [x, 0.03 + tall + r * 0.95, z], { sides: 14, top: 0 });
    for (const side of [-1, 1]) kit.ball('#54336e', r * 0.38, [x, 0.03 + tall * 0.66, z + side * r * 0.96], { scale: [1, 1.4, 0.3], detail: 8 });
  }
  for (const [i, [y, body, fin]] of ([[0.101, ['#f0560f', '#ff9a1f'], '#ffb52e'], [0.07, ['#ff9468', '#dd3a35'], '#ff9d86']] as const).entries()) {
    const near = 0.073, fish = kit.part(), tail = fish.part([near, 0, -0.019]);
    fish.ball(body, 0.0205, [near, 0, 0], { scale: [0.66, 0.86, 1.15], surface: 'glow' });
    fish.ball(fin, 0.0112, [near, 0.018, -0.002], { scale: [0.2, 0.7, 1.1], detail: 10, surface: 'glow' });
    for (const side of [-1, 1]) {
      fish.ball('#2f2530', 0.0042, [near + side * 0.0102, 0.004, 0.0132], { detail: 8, surface: 'glow' });
      fish.ball(fin, 0.0088, [near + side * 0.014, -0.006, -0.001], { scale: [0.3, 0.6, 1.1], turn: [0.5, side * 0.6, 0], detail: 8, surface: 'glow' });
      tail.ball(fin, 0.0155, [0, side * 0.008, -0.013], { scale: [0.2, 0.55, 1.05], turn: [side * 0.55, 0, 0], detail: 10, surface: 'glow' });
    }
    kit.moves(clock => {
      fish.group.rotation.y = -0.8 - i * 2.4 - clock * 0.3;
      fish.group.position.y = y + Math.sin(clock * 0.9 + i * 2) * 0.005;
      tail.group.rotation.y = Math.sin(clock * 5 + i) * 0.35;
    });
  }
}

/** A blue glass bead against the evil eye, hung with a tassel in a golden hoop. */
export function evilEye(kit: Kit): void {
  kit.lathe(['#dcc3b4', '#fff4e6'], [[0, 0], [0.049, 0], [0.053, 0.005], [0.051, 0.014], [0.03, 0.021], [0, 0.023]], [0, 0, 0], { sides: 32 });
  kit.add(() => new THREE.TorusGeometry(0.106, 0.0048, 8, 48), GOLD, [0, 0.128, 0], { surface: 'shiny' });
  const leaf = (angle: number, side: number, color: Paint) => kit.ball(color, 0.017, [Math.sin(angle) * (0.106 + side * 0.013), 0.128 + Math.cos(angle) * (0.106 + side * 0.013), 0], { scale: [0.42, 1, 0.28], turn: [0, 0, -angle + side * -0.75 + Math.PI / 2], detail: 10 });
  for (let i = 0; i < 7; i += 1) leaf(-2.75 + i * 0.2, i % 2 ? 1 : -1, i % 3 ? ['#5f8a64', '#9dbd8a'] : ['#7ea27a', '#c3d6a6']);
  for (const [i, angle] of [-2.62, -2.3, -2.02].entries()) for (let k = 0; k < 3; k += 1) {
    const spin = k * 2.094 + i;
    for (const z of [-0.008, 0.008]) kit.ball(['#c94f86', '#f09bbd'], 0.0105, [Math.sin(angle) * 0.106 + Math.sin(spin) * 0.0075, 0.128 + Math.cos(angle) * 0.106 + Math.cos(spin) * 0.0075, z], { scale: [0.8, 1.05, 0.5], turn: [0, 0, -spin], detail: 8 });
  }
  const charm = kit.part([0, 0.232, 0]), cord = '#f3e6d2';
  charm.ring(cord, 0.008, 0.0024, [0, 0.0005, 0], { turn: [0, Math.PI / 2, 0] });
  charm.rod(cord, 0.0022, 0.04, [0, -0.026, 0], { sides: 8 });
  for (const [y, r, color] of [[-0.012, 0.0055, '#e9bd5c'], [-0.0215, 0.0072, '#2f8f94'], [-0.031, 0.0055, '#e9bd5c']] as const) charm.ball(color, r, [0, y, 0], { surface: 'shiny', detail: 10 });
    const lying = { turn: [Math.PI / 2, 0, 0], surface: 'shiny', sides: 36 } as const;
  charm.lathe('#2447bd', [[0, -0.013], [0.044, -0.0125], [0.052, -0.009], [0.055, 0], [0.052, 0.009], [0.044, 0.0125], [0, 0.013]], [0, -0.09, 0], lying);
  for (const [r, thick, color] of [[0.037, 0.029, '#fdfbf4'], [0.0245, 0.033, '#64bfea'], [0.0125, 0.037, '#18182c']] as const) charm.rod(color, r, thick, [0, -0.09, 0], lying);
  for (const side of [-1, 1]) charm.ball('#ffffff', 0.0035, [-0.004, -0.085, side * 0.0187], { surface: 'glow', detail: 8, scale: [1, 1, 0.5] });
  charm.ball('#e9bd5c', 0.0065, [0, -0.149, 0], { surface: 'shiny', detail: 10 });
  tassel(charm, ['#1f7f86', '#6cc3bb'], [0, -0.153, 0], 0.042);
  kit.moves(clock => {
    charm.group.rotation.z = Math.sin(clock * 1.1) * 0.07;
    charm.group.rotation.y = Math.sin(clock * 0.7) * 0.16;
  });
}

// A ribbon tied at `at`; size is how far each loop reaches and roll tips it to one side.
function bow(kit: Kit, color: Paint, [x, y, z]: Triple, size: number, roll = 0) {
  for (const side of [-1, 1]) {
    kit.lathe(color, [[0.07, 0], [0.24, 0.4], [0.33, 0.75], [0.27, 0.96], [0, 1]].map(([r, up]) => [r * size, up * size]), [x, y, z], { scale: [1, 1, 0.5], turn: [0, 0, roll + side * -1.3], sides: 14, surface: 'shiny' });
    kit.flat(color, [[-0.08, 0], [0.08, 0], [0.19, -0.9], [0, -0.74], [-0.19, -0.9]].map(p => p.map(v => v * size)), size * 0.09, [x, y, z], { turn: [0, 0, roll + side * 0.42], surface: 'shiny' });
  }
  kit.ball(color, size * 0.17, [x, y, z], { scale: [1, 1.15, 1.25], detail: 10, surface: 'shiny' });
}

// The kit's heart with fewer corners, for tiny ones.
function smallHeart(size: number) {
  return heart(size).getPoints(4).slice(1).map(({ x, y }) => [x, y]);
}

// A tassel that hangs down from `at`.
function tassel(kit: Kit, color: Paint, [x, y, z]: Triple, length: number) {
  kit.lathe(color, [[0, -1], [0.27, -1], [0.22, -0.55], [0.17, -0.3], [0.2, -0.16], [0.13, -0.02], [0, 0]].map(([r, up]) => [r * length, up * length]), [x, y, z], { sides: 14 });
  kit.rod('#e2b458', length * 0.19, length * 0.09, [x, y - length * 0.31, z], { sides: 12, surface: 'shiny' });
}

// Flat faces instead of smooth ones, for cut glass and gems.
function facets(geometry: THREE.BufferGeometry) {
  const cut = geometry.index ? geometry.toNonIndexed() : geometry;
  cut.computeVertexNormals();
  return cut;
}

// A rectangle with round corners, around its middle.
function panel(w: number, h: number, r: number) {
  return new THREE.Shape(Array.from({ length: 24 }, (_, i) => {
    const angle = ((i - Math.floor(i / 6)) * Math.PI) / 10, [x, y] = [i < 6 || i > 17 ? 1 : -1, i < 12 ? 1 : -1];
    return new THREE.Vector2(x * (w / 2 - r) + Math.cos(angle) * r, y * (h / 2 - r) + Math.sin(angle) * r);
  }));
}

// Something straight that stands on `foot` and leans by x and z: the turn for its shapes and the places along it.
function leaning(foot: Triple, x: number, z: number) {
  const up = Math.sqrt(1 - x * x - z * z);
  return { turn: [Math.atan2(z, up), 0, -Math.asin(x)], at: (along: number) => [foot[0] + x * along, foot[1] + up * along, foot[2] + z * along] };
}

// The cool shine of a mirror over the whole canvas.
function drawMirror(c: CanvasRenderingContext2D, w: number, h: number) {
  const sky = c.createLinearGradient(0, 0, w, h);
  for (const [at, color] of [[0, '#eef8fd'], [0.5, '#c3dcec'], [1, '#a4c2de']] as const) sky.addColorStop(at, color);
  c.fillStyle = sky;
  c.fillRect(0, 0, w, h);
  c.fillStyle = '#ffffffa0';
  for (const [from, wide] of [[0.5, 0.16], [0.74, 0.05]] as const) {
    c.beginPath();
    for (const [x, y] of [[from, 0], [from + wide, 0], [from + wide - 0.5, 1], [from - 0.5, 1]] as const) c.lineTo(x * w, y * h);
    c.fill();
  }
}

import * as THREE from 'three';
import { heart, star, type Kit, type Pair, type Paint, type ShapeOptions, type Surface, type Triple } from '../kit';

/** A bouquet of seven tulips in a round vase with a ribbon around its neck. */
export function tulips(kit: Kit): void {
  const vase = [[0, 0], [0.034, 0], [0.042, 0.004], [0.058, 0.03], [0.061, 0.052], [0.052, 0.08], [0.034, 0.1], [0.033, 0.108], [0.042, 0.124], [0.037, 0.124], [0.028, 0.108]];
  kit.lathe(['#cdb6ee', '#f8f1ff'], vase, [0, 0, 0], { surface: 'shiny', sides: 32 });
  for (let i = 0; i < 9; i += 1) kit.ball(i % 2 ? '#e2a43c' : '#c9698f', 0.0065, spin(i * TURN / 9, [0, 0.052, 0.0605]), { scale: [1, 1, 0.35], turn: [0, i * TURN / 9, 0], detail: 8 });
  bow(kit, '#c4577f', [0, 0.104, 0.036], 0.036);
  const colors = [['#d95f86', '#f3a3b6'], ['#f2a071', '#ffd2a8'], ['#8d4676', '#bd7aa8'], ['#f2a071', '#ffd2a8'], ['#d95f86', '#f3a3b6'], ['#8d4676', '#bd7aa8'], ['#f4dfb4', '#fffaea']];
  colors.forEach((color, i) => {
    const angle = i * TURN / 6 + 0.35, reach = i === 6 ? 0.006 : 0.067 + (i % 2) * 0.006, height = i === 6 ? 0.272 : 0.212 + (i % 3) * 0.014;
    const tip = spin(angle, [0, height, reach]), knee = spin(angle, [0, 0.17, reach * 0.55]);
    kit.tube(['#6f9a5c', '#8fb573'], [spin(angle, [0, 0.1, 0.01]), knee, tip], 0.0042, { steps: 6 });
    const turn = lean(tip.map((v, k) => v - knee[k]));
    for (let p = 0; p < 6; p += 1) sheet(kit, color, (u, v) => {
      const side = (p * TURN) / 6 + u * 1.02 * Math.sin(Math.PI * (0.16 + 0.84 * v ** 0.85)) ** 0.7, r = (p % 2 ? 0.031 : 0.029) * Math.sin(Math.PI * (0.1 + 0.8 * v ** 0.85)) ** 0.85;
      return [Math.sin(side) * r, v * (p % 2 ? 0.068 : 0.071) - 0.003, Math.cos(side) * r];
    }, { at: tip, turn });
  });
  for (let i = 0; i < 6; i += 1) blade(kit, ['#4f8257', '#93bd7c'], i * TURN / 6 + 0.85, [[0.012, 0.1], [0.04, 0.17], [0.07 + (i % 2) * 0.016, 0.2 + (i % 3) * 0.012]], 0.017);
}

/** A bushy lavender plant in a little zinc bucket with a heart on its front and back. */
export function lavender(kit: Kit): void {
  kit.lathe(['#8ea5b0', '#cbdbe0'], [[0, 0], [0.044, 0], [0.046, 0.003], [0.062, 0.088], [0.066, 0.09], [0.066, 0.096], [0.058, 0.096], [0.056, 0.084], [0, 0.084]], [0, 0, 0], { surface: 'shiny', sides: 32 });
  for (const [y, r] of [[0.022, 0.0498], [0.072, 0.0592]] as const) kit.ring('#a9bec7', r, 0.0024, [0, y, 0], { turn: [Math.PI / 2, 0, 0], surface: 'shiny' });
  for (const side of [-1, 1]) kit.ring('#7f97a3', 0.017, 0.003, [side * 0.064, 0.076, 0], { turn: [0, 0, side * 0.2], surface: 'shiny' });
  kit.rod('#7a5a48', 0.056, 0.006, [0, 0.084, 0]);
  for (const turn of [0, Math.PI]) kit.flat(turn ? '#c9698f' : '#fff3df', heart(0.036), 0.004, spin(turn, [0, 0.047, 0.0585]), { turn: [turn ? 0.18 : -0.18, turn, 0] });
  const bushes = [0, 1, 2].map(() => kit.part([0, 0.084, 0]));
  for (let i = 0; i < 25; i += 1) {
    const angle = i * 2.4, out = Math.sqrt(i / 25), reach = out * 0.085, height = 0.158 - out * 0.05 + Math.sin(i * 5) * 0.012;
    const foot = spin(angle, [0, 0, out * 0.036]), tip = spin(angle, [0, height, reach]), turn = lean(tip.map((v, k) => v - foot[k])), bush = bushes[i % 3];
    const middle = foot.map((v, k) => (v + tip[k]) / 2);
    bush.rod(['#6d9468', '#93b487'], 0.0021, Math.hypot(...tip.map((v, k) => v - foot[k])), middle, { sides: 5, turn });
    bush.lathe([['#6b4bb4', '#a98be6'], ['#7d5cc4', '#c0a4f2'], ['#8b62b8', '#cda6ea']][i % 3], SPIKE, tip, { sides: 7, turn });
  }
  for (let i = 0; i < 26; i += 1) blade(bushes[i % 3], ['#5f8a62', '#a5c195'], i * 2.4 + 0.5, [[0.012 + (i % 2) * 0.016, 0], [0.036 + (i % 2) * 0.01, 0.036], [0.052 + (i % 3) * 0.014, 0.05 + (i % 4) * 0.008]], 0.0065);
  bushes.forEach(({ group }, i) => kit.moves(clock => group.rotation.set(Math.sin(clock * 0.9 + i * 2) * 0.018, 0, Math.sin(clock * 0.7 + i * 2.3) * 0.025)));
}

/** A white and pink orchid with two arching stems in a striped pot. */
export function orchid(kit: Kit): void {
  kit.lathe(['#e9d9c8', '#fffaf2'], [[0, 0], [0.036, 0], [0.04, 0.004], [0.052, 0.078], [0.056, 0.08], [0.056, 0.09], [0.049, 0.09], [0.047, 0.08], [0, 0.08]], [0, 0, 0], { surface: 'shiny', sides: 32 });
  kit.lathe('#5f9c97', [[0.0445, 0.03], [0.0462, 0.03], [0.0497, 0.054], [0.048, 0.054]], [0, 0, 0], { surface: 'shiny', sides: 32 });
  for (const [y, r] of [[0.026, 0.0438], [0.058, 0.0488]] as const) kit.ring('#d9a441', r, 0.0016, [0, y, 0], { turn: [Math.PI / 2, 0, 0], surface: 'shiny' });
  kit.rod('#8a6248', 0.047, 0.006, [0, 0.081, 0]);
  for (let i = 0; i < 6; i += 1) blade(kit, ['#2f6b4d', '#5f9d68'], i * TURN / 6 + 0.3, [[0.006, 0.082], [0.045, 0.122 - (i % 2) * 0.012], [0.088 + (i % 2) * 0.014, 0.1 - (i % 2) * 0.02]], 0.021, 'shiny');
  const stems = [
    { path: [[-0.006, 0.08, 0], [-0.004, 0.2, -0.004], [-0.026, 0.31, 0], [-0.064, 0.318, 0.02], [-0.086, 0.268, 0.04]], yaw: 0.2, along: [0.53, 0.72, 0.91] },
    { path: [[0.008, 0.08, -0.008], [0.012, 0.18, -0.012], [0.036, 0.25, -0.008], [0.068, 0.246, 0.014], [0.086, 0.196, 0.03]], yaw: 0.5, along: [0.5, 0.71, 0.92] },
  ];
  for (const { path, yaw, along } of stems) {
    kit.tube(['#6f9a5c', '#8d8a5a'], path, 0.0034, { top: 0.002 });
    const curve = new THREE.CatmullRomCurve3(path.map(p => new THREE.Vector3(...p)));
    along.forEach((t, i) => blossom(kit, curve.getPointAt(t).add(new THREE.Vector3(Math.sin(yaw) * 0.01, -0.006, 0.012)).toArray(), yaw + (i % 2 ? 0.16 : -0.16), 0.044 - i * 0.003));
    kit.ball(['#e7a6c4', '#dfe3b4'], 0.0095, path[path.length - 1], { scale: [0.85, 1.15, 0.85], detail: 10 });
  }
}

function blossom(kit: Kit, at: Triple, yaw: number, size: number) {
  const petal = (color: Paint, angle: number, length: number, width: number, lift: number) => sheet(kit, color, (u, v) => [u * width * Math.sin(Math.PI * (0.05 + 0.87 * v ** 0.9)) ** 0.6, v * length, lift + Math.sin(v * 2.6) * length * 0.1 - u * u * width * 0.12], { at, turn: [-0.1, yaw, angle], rows: 5 });
  for (const angle of [0, 2.2, -2.2]) petal(['#ffd3e4', '#fff8fb'], angle, size, size * 0.36, 0);
  for (const side of [-1, 1]) petal(['#f8b4d2', '#fffcfd'], side * 1.3, size * 1.06, size * 0.66, 0.003);
  petal(['#b3326f', '#d9649b'], Math.PI, size * 0.55, size * 0.27, 0.008);
  kit.ball('#f3bd4a', size * 0.12, [at[0] + Math.sin(yaw) * 0.009, at[1] + 0.002, at[2] + Math.cos(yaw) * 0.009], { detail: 8 });
}

/** Scented candles on a wooden tray: one in a glass, one bare, and a sprig of lavender. */
export function candles(kit: Kit): void {
  kit.rod(['#b98556', '#d3a06d'], 0.116, 0.016, [0, 0.008, 0], { sides: 32 });
  kit.rod(['#a988da', '#cbb4ef'], 0.05, 0.072, [-0.032, 0.054, 0.012]);
  kit.lathe('#efe6ff', [[0, 0], [0.057, 0], [0.06, 0.01], [0.06, 0.112], [0.056, 0.112], [0.056, 0.01]], [-0.032, 0.016, 0.012], { surface: 'glass' });
  for (const turn of [0.5, 0.5 + Math.PI]) {
    const label = (out: number) => [-0.032 + Math.sin(turn) * out, 0.056, 0.012 + Math.cos(turn) * out];
    kit.box('#fff8ec', [0.052, 0.034, 0.004], label(0.06), { turn: [0, turn, 0], round: 0.002 });
    kit.flat('#a14f8c', heart(0.019), 0.003, label(0.0625), { turn: [0, turn, 0] });
  }
  kit.rod('#5a4636', 0.0025, 0.014, [-0.032, 0.096, 0.012], { sides: 6 });
  kit.flame([-0.032, 0.1, 0.012], 0.05);
  kit.rod(['#f1dcc0', '#fff3df'], 0.032, 0.052, [0.056, 0.042, -0.022], { top: 0.031 });
  kit.rod('#5a4636', 0.002, 0.012, [0.056, 0.073, -0.022], { sides: 6 });
  kit.flame([0.056, 0.077, -0.022], 0.038);
  for (const [i, tip] of [[0.07, 0.03, 0.06], [0.064, 0.0265, 0.079], [0.046, 0.0265, 0.094]].entries()) {
    const foot = [-0.03 + i * 0.004, 0.0195, 0.096 - i * 0.005];
    kit.tube('#7d9b6a', [foot, tip], 0.002, { steps: 2 });
    kit.lathe(['#7d5cc4', '#c0a4f2'], SPIKE, tip, { sides: 7, turn: lean(tip.map((v, k) => v - foot[k])), scale: 0.85 });
  }
}

/** A glowing full moon in a wooden ring, with a golden star hanging beside it. */
export function moonLamp(kit: Kit): void {
  const wood = ['#8d5a38', '#c08a5a'], middle = [-0.022, 0.112, 0];
  kit.lathe(wood, [[0.036, 0.022], [0.052, 0.022], [0.058, 0.028], [0.058, 0.038], [0.053, 0.043], [0.046, 0.043], [0.036, 0.034], [0.036, 0.022]], [middle[0], 0, 0], { sides: 36 });
  for (let i = 0; i < 3; i += 1) kit.rod(wood, 0.007, 0.03, [middle[0] + Math.sin(i * TURN / 3) * 0.05, 0.0155, Math.cos(i * TURN / 3) * 0.05], { top: 0.01, sides: 10 });
  kit.ball(['#f7d695', '#fffaea'], 0.082, middle, { surface: 'glow', detail: 32 });
  // Seas first, then craters with a light rim, each a little further out than the one below it.
  const patch = (color: Paint, turn: number, rise: number, size: number, out: number, wave: number) => sheet(kit, color, (u, v) => {
    const angle = u * Math.PI, r = v * size * (1 + wave * Math.sin(angle * 3 + turn * 5) + wave * 0.7 * Math.sin(angle * 2)), [x, y, z] = [Math.sin(angle) * Math.sin(r), Math.cos(angle) * Math.sin(r), Math.cos(r)];
    return spin(turn, [x, y * Math.cos(rise) + z * Math.sin(rise), z * Math.cos(rise) - y * Math.sin(rise)]).map(way => way * (0.082 + out));
  }, { at: middle, cols: 20, rows: 3, surface: 'glow' });
  for (const [turn, rise, size] of [[-0.95, 0.5, 0.42], [-0.35, 0.2, 0.3], [0.45, 0.62, 0.34], [2.2, 0.35, 0.45], [3.1, 0.1, 0.34], [4, 0.55, 0.36]] as const) patch(['#f3d59d', '#f9e7c0'], turn, rise, size, 0.0008, 0.16);
  const craters = [
    [-0.7, -0.15, 0.15], [-0.15, 0.7, 0.12], [0.3, 0.05, 0.17], [-0.3, -0.42, 0.1], [-1.5, 0.1, 0.13],
    [1.1, 0.2, 0.14], [1.6, 0.6, 0.12], [2.7, 0.65, 0.15], [2.4, -0.2, 0.13], [3.6, -0.15, 0.17], [3.5, 0.5, 0.09], [0.8, -0.3, 0.1],
  ];
  for (const [turn, rise, size] of craters) {
    patch('#fff7dd', turn, rise, size, 0.0018, 0.03);
    patch(['#f0cd8f', '#f5dcaa'], turn, rise, size * 0.76, 0.0028, 0.03);
  }
  kit.tube('#d9a441', [[0.03, 0.034, -0.022], [0.07, 0.1, -0.048], [0.08, 0.19, -0.044], [0.086, 0.232, -0.008], [0.09, 0.212, 0.028]], 0.003, { surface: 'shiny' });
  const hanging = kit.part([0.09, 0.212, 0.028]);
  hanging.rod('#d9a441', 0.001, 0.034, [0, -0.017, 0], { sides: 5 });
  hanging.flat(['#e9a02e', '#ffdf86'], star(0.046), 0.014, [0, -0.052, 0], { surface: 'glow' });
  kit.moves(clock => hanging.group.rotation.set(0, Math.sin(clock * 0.5) * 0.5 - 0.3, Math.sin(clock * 0.9) * 0.05));
}

/** A neon sign of two hearts, one inside the other, on a clear heart-shaped board with a wooden foot. */
export function neonHeart(kit: Kit): void {
  kit.box(['#7d4f36', '#ab7450'], [0.126, 0.03, 0.062], [0, 0.015, 0], { round: 0.007 });
  for (const side of [-1, 1]) kit.flat('#e2b155', heart(0.016), 0.004, [0, 0.015, side * 0.0315], { turn: [0, side < 0 ? Math.PI : 0, 0], surface: 'shiny' });
  kit.flat('#c9adf5', heart(0.2), 0.006, [0, 0.11, 0], { surface: 'glass' });
  const on = kit.part(), off = kit.part();
  for (const [size, y, lit, haze, dark] of [[0.148, 0.117, '#ff4596', '#ff84ba', '#c08aa6'], [0.076, 0.123, '#ff9850', '#ffc08a', '#c9a48f']] as const) {
    // Without the point of the notch the tube bends there like real glass.
    const line = heart(size).getPoints(8).slice(1).filter((_, i) => i !== 15).map(p => [p.x, p.y + y, 0]);
    on.tube(lit, line, 0.0055, { closed: true, steps: 72, surface: 'glow' });
    on.tube(haze, line, 0.0105, { closed: true, steps: 48, surface: 'glass' });
    off.tube(dark, line, 0.0055, { closed: true, steps: 72 });
  }
  kit.moves(clock => {
    on.group.visible = Math.sin(clock * 0.37) < 0.9995;
    off.group.visible = !on.group.visible;
  });
}

const TURN = Math.PI * 2;

// The profile of a lavender flower.
const SPIKE = [[0.002, -0.022], [0.0085, -0.016], [0.0055, -0.009], [0.0105, -0.003], [0.007, 0.006], [0.0102, 0.012], [0.0062, 0.02], [0.0082, 0.026], [0.0045, 0.033], [0.0055, 0.038], [0, 0.046]];

/** A place turned around the upright axis. */
function spin(angle: number, [x, y, z]: Triple): Triple {
  return [x * Math.cos(angle) + z * Math.sin(angle), y, z * Math.cos(angle) - x * Math.sin(angle)];
}

/** The turn that makes an upright shape point the given way. */
function lean([x, y, z]: Triple): Triple {
  return [Math.atan2(z, y), 0, -Math.asin(x / Math.hypot(x, y, z))];
}

/** A thin curved surface: shape(u, v) gives its points for u from -1 to 1 (across) and v from 0 to 1 (along). */
function sheet(kit: Kit, color: Paint, shape: (u: number, v: number) => Triple, { cols = 4, rows = 6, at, ...options }: ShapeOptions & { at?: Triple; cols?: number; rows?: number } = {}) {
  const geometry = new THREE.PlaneGeometry(2, 1, cols, rows), { position } = geometry.attributes;
  for (let i = 0; i < position.count; i += 1) {
    const [x, y, z] = shape(position.getX(i), position.getY(i) + 0.5);
    position.setXYZ(i, x, y, z);
  }
  geometry.computeVertexNormals();
  kit.add(() => geometry, color, at, options);
}

/** A long folded leaf that grows outwards; path is [distance, height] points. */
function blade(kit: Kit, color: Paint, angle: number, path: readonly Pair[], width: number, surface?: Surface) {
  const curve = new THREE.CatmullRomCurve3(path.map(([out, y]) => new THREE.Vector3(0, y, out)));
  sheet(kit, color, (u, v) => {
    const { y, z } = curve.getPoint(v), half = width * Math.sin(Math.PI * (0.14 + 0.86 * v)) ** 0.8;
    return spin(angle, [u * half, y + Math.abs(u) * half * 0.45, z]);
  }, { cols: 2, rows: 8, surface });
}

/** A ribbon around a neck with a bow in front; at is the knot. */
function bow(kit: Kit, color: Paint, at: Triple, radius: number) {
  kit.ring(color, radius - 0.002, 0.0045, [0, at[1], 0], { turn: [Math.PI / 2, 0, 0], scale: [1, 1, 1.6] });
  for (const side of [-1, 1]) {
    kit.ball(color, 0.02, [side * 0.021, at[1] + 0.006, at[2] + 0.006], { scale: [1.1, 0.72, 0.42], turn: [0, side * 0.3, side * 0.35], detail: 12 });
    kit.box(color, [0.012, 0.046, 0.003], [side * 0.014, at[1] - 0.024, at[2] + 0.017], { turn: [-0.62, 0, side * 0.4], round: 0.0015 });
  }
  kit.ball(color, 0.0075, [0, at[1], at[2] + 0.01], { detail: 10 });
}

import * as THREE from 'three';
import { heart, star, type Draw, type Kit, type Pair, type Paint, type Triple } from '../kit';

/** Turkish coffee on a round tray: a painted cup with foam, a copper cezve and two cubes of lokum. */
export function turkishCoffee(kit: Kit): void {
  kit.lathe(['#b9862f', '#f0cb78'], [[0, 0], [0.096, 0], [0.108, 0.005], [0.112, 0.015], [0.108, 0.016], [0.103, 0.0095], [0, 0.008]], [0, 0, 0], { surface: 'shiny', sides: 36 });
  kit.lathe('#4f8f8c', [[0, 0.0105], [0.094, 0.0115]], [0, 0, 0], { sides: 36 });
  const cup = [-0.04, 0.012, 0.03];
  saucer(kit, cup, 0.055, '#d9a441');
  kit.lathe(['#f3ead9', '#fffdf7'], [[0, 0.008], [0.018, 0.008], [0.019, 0.013], [0.03, 0.024], [0.035, 0.042], [0.0365, 0.066], [0.034, 0.066], [0.032, 0.056], [0, 0.056]], cup, { surface: 'shiny', sides: 28 });
  kit.ring('#d9a441', 0.0354, 0.0018, [cup[0], cup[1] + 0.066, cup[2]], { turn: FACE_UP, surface: 'shiny' });
  for (let i = 0; i < 12; i += 1) {
    const angle = i * TURN / 12, [x, z] = [Math.sin(angle), Math.cos(angle)];
    kit.ball(i % 2 ? '#c4476b' : '#3f8f8d', 0.0068, [cup[0] + x * 0.0355, cup[1] + 0.047, cup[2] + z * 0.0355], { scale: [i % 2 ? 0.8 : 0.65, i % 2 ? 0.8 : 1.5, 0.25], turn: [0, angle, 0], detail: 8 });
  }
  kit.ring('#d9a441', 0.0135, 0.0032, [cup[0] - 0.042, cup[1] + 0.045, cup[2]], { scale: [0.9, 1.1, 1], surface: 'shiny' });
  kit.lathe('#6b3f28', [[0, 0.0585], [0.0325, 0.0585]], cup);
  kit.ring('#b98358', 0.0285, 0.0032, [cup[0], cup[1] + 0.0588, cup[2]], { turn: FACE_UP, scale: [1, 1, 0.5] });
  for (const [x, z, r] of [[-0.012, 0.008, 0.006], [0.01, 0.012, 0.0045], [0.004, -0.013, 0.007]] as const) kit.ball('#a87349', r, [cup[0] + x, cup[1] + 0.0588, cup[2] + z], { scale: [1, 0.25, 1], detail: 8 });
  kit.steam([cup[0], cup[1] + 0.074, cup[2]], 0.09);

  const pot = [0.036, 0.0115, -0.044];
  kit.lathe(['#a65230', '#e79a6b'], [[0, 0], [0.037, 0], [0.042, 0.005], [0.043, 0.018], [0.035, 0.045], [0.028, 0.062], [0.029, 0.072], [0.037, 0.082], [0.035, 0.083], [0.026, 0.072], [0, 0.068]], pot, { surface: 'shiny', sides: 28 });
  kit.lathe('#7a4a30', [[0, 0.0735], [0.0272, 0.0735]], pot);
  kit.ring('#f3c48f', 0.0286, 0.0024, [pot[0], pot[1] + 0.063, pot[2]], { turn: FACE_UP, surface: 'shiny' });
  for (let i = 0; i < 10; i += 1) kit.ball('#f3c48f', 0.0048, [pot[0] + Math.sin(i * TURN / 10) * 0.0405, pot[1] + 0.027, pot[2] + Math.cos(i * TURN / 10) * 0.0405], { scale: [1, 1.5, 1], detail: 6, surface: 'shiny' });
  kit.tube('#e0a94e', [[pot[0] + 0.024, 0.074, pot[2] - 0.004], [pot[0] + 0.046, 0.096, pot[2] - 0.01]], 0.0052, { surface: 'shiny' });
  kit.tube(['#6e412a', '#a9714a'], [[pot[0] + 0.042, 0.092, pot[2] - 0.009], [pot[0] + 0.06, 0.118, pot[2] - 0.014], [pot[0] + 0.068, 0.15, pot[2] - 0.018]], 0.0066, { top: 0.0088 });

  const dish = [0.05, 0.0115, 0.046];
  kit.lathe(['#e3cfe9', '#fff8ff'], [[0, 0], [0.026, 0], [0.036, 0.008], [0.034, 0.009], [0.025, 0.004], [0, 0.004]], dish, { surface: 'shiny' });
  for (const [color, x, z, turn] of [[['#d8628a', '#f7a8bd'], -0.011, 0.006, 0.35], [['#93b26a', '#cbdc9f'], 0.014, -0.006, -0.3]] as const) {
    kit.box(color, [0.023, 0.021, 0.023], [dish[0] + x, dish[1] + 0.0145, dish[2] + z], { turn: [0, turn, 0], round: 0.005 });
    kit.box('#fffaf6', [0.0205, 0.003, 0.0205], [dish[0] + x, dish[1] + 0.0252, dish[2] + z], { turn: [0, turn, 0], round: 0.0015 });
  }
}

/** Tea in a slim tulip-shaped glass beside a plate of iced heart and flower cookies. */
export function teaAndCookies(kit: Kit): void {
  const glass = [-0.064, 0, 0.022], plate = [0.05, 0, -0.012];
  saucer(kit, glass, 0.053, '#c23b52');
  // Below the brim the tea itself is what one sees of the glass.
  const tea = [[0, 0.013], [0.021, 0.013], [0.026, 0.017], [0.029, 0.029], [0.026, 0.048], [0.0215, 0.063], [0.0225, 0.078], [0.0255, 0.09]];
  kit.lathe(['#a3200f', '#f0812e'], [...tea, [0, 0.09]], glass, { surface: 'shiny', sides: 28 });
  kit.lathe('#fff4ea', [[0, 0.007], [0.022, 0.007], [0.0225, 0.0125]], glass, { surface: 'glass', sides: 28 });
  kit.lathe('#fff4ea', [[0.0255, 0.0905], [0.0295, 0.108], [0.028, 0.108], [0.0245, 0.0915]], glass, { surface: 'glass', sides: 28 });
  for (const [y, r] of [[0.108, 0.0288], [0.063, 0.0215]] as const) kit.ring('#e2b155', r, 0.0013, [glass[0], y, glass[2]], { turn: FACE_UP, surface: 'shiny' });
  kit.tube('#d9a441', [[glass[0] + 0.022, 0.015, glass[2] + 0.034], [glass[0] - 0.006, 0.0155, glass[2] + 0.041], [glass[0] - 0.04, 0.02, glass[2] + 0.03]], 0.0024, { surface: 'shiny' });
  kit.ball('#d9a441', 0.01, [glass[0] + 0.029, 0.0145, glass[2] + 0.03], { scale: [1.25, 0.4, 0.85], turn: [0, 0.5, 0], surface: 'shiny', detail: 12 });
  kit.steam([glass[0], 0.11, glass[2]], 0.09);

  kit.lathe(['#a98acb', '#eadcf8'], [[0, 0], [0.036, 0], [0.04, 0.005], [0.064, 0.013], [0.066, 0.016], [0.062, 0.0165], [0.038, 0.009], [0, 0.009]], plate, { surface: 'shiny', sides: 36 });
  cookie(kit, flower, '#fff6e6', '#e9b13e', [0.03, 0.0148, 0.014], 0.3);
  cookie(kit, heart, '#e77f9f', '#fff6e6', [0.074, 0.0148, 0.006], 0.35);
  cookie(kit, flower, '#8fb98a', '#fff6e6', [0.058, 0.0148, -0.038], 0);
  const top = kit.part([0.054, 0.0275, -0.01], [-0.12, 0, 0.1]);
  cookie(top, heart, '#b5527f', '#ffd9e4', [0, 0, 0], -0.35);
}

function cookie(kit: Kit, outline: (size: number) => THREE.Shape | Pair[], icing: string, dot: string, [x, y, z]: Triple, turn: number) {
  const lying = [-Math.PI / 2, 0, turn];
  kit.flat('#d79a55', outline(0.05), 0.011, [x, y, z], { turn: lying, round: 0.004 });
  kit.flat(icing, outline(0.041), 0.004, [x, y + 0.0062, z], { turn: lying });
  kit.ball(dot, 0.0055, [x, y + 0.0085, z], { scale: [1, 0.5, 1], detail: 8 });
}

/** A big latte with a heart in its foam and a cinnamon biscuit on the saucer. */
export function latte(kit: Kit): void {
  const clay = ['#5f9f90', '#c4ead9'], cup = [0.012, 0, -0.016];
  kit.lathe(clay, [[0, 0], [0.05, 0], [0.056, 0.005], [0.108, 0.017], [0.111, 0.021], [0.106, 0.022], [0.056, 0.011], [0, 0.011]], [0, 0, 0], { surface: 'shiny', sides: 44 });
  kit.lathe(clay, [[0, 0.012], [0.032, 0.012], [0.034, 0.018], [0.056, 0.036], [0.069, 0.064], [0.0725, 0.1], [0.0705, 0.103], [0.0675, 0.1]], cup, { surface: 'shiny', sides: 44 });
  kit.lathe('#fff8ec', [[0.0676, 0.1], [0.0655, 0.088]], cup, { surface: 'shiny', sides: 44 });
  kit.ring(clay, 0.022, 0.0068, [cup[0] - 0.076, 0.069, cup[2]], { arc: 4.19, turn: [0, 0, 1.22], surface: 'shiny' });
  for (const side of [-1, 1]) kit.flat('#fff6e6', heart(0.03), 0.004, [cup[0], 0.066, cup[2] + side * 0.0695], { turn: [side * 0.12, side < 0 ? Math.PI : 0, 0] });
  kit.lathe('#9c6238', [[0, 0.092], [0.0664, 0.092]], cup, { sides: 44 });
  kit.lathe('#c68e5d', [[0, 0.0945], [0.055, 0.0945], [0.061, 0.0925]], cup, { sides: 44 });
  for (const [i, color] of ['#fffaf0', '#c68e5d', '#fffaf0'].entries()) kit.flat(color, heart(0.088 - i * 0.025), 0.004, [cup[0], 0.0955 + i * 0.0012, cup[2] + 0.004 - i * 0.003], { turn: [-Math.PI / 2, 0, 0.5], round: 0.0012 });
  const biscuit = kit.part([0.026, 0.03, 0.0655], [-1.05, 0, -0.12]);
  biscuit.box(['#b06f3a', '#cf9054'], [0.062, 0.036, 0.01], [0, 0, 0], { round: 0.004 });
  for (let i = 0; i < 7; i += 1) for (const side of [-1, 1]) biscuit.ball('#c07f46', 0.0055, [(i - 3) * 0.0092, side * 0.0175, 0], { scale: [1, 1, 0.75], detail: 7 });
  biscuit.flat('#8f5529', star(0.024), 0.003, [0, 0, 0.0055]);
  for (const x of [-0.019, 0.019]) biscuit.ball('#8f5529', 0.004, [x, 0, 0.0052], { scale: [1, 1, 0.4], detail: 8 });
  kit.steam([cup[0], 0.112, cup[2]], 0.1);
}

/** A tower of pastel macarons on a small golden cake stand. */
export function macarons(kit: Kit): void {
  stand(kit, 0.098, 0.05, ['#c08d33', '#f3d183']);
  const flavours = [['#b79be0', '#f4e7ff'], ['#a9c987', '#fff6dc'], ['#e79b78', '#8a4b3a'], ['#8dc5bf', '#fff6ec'], ['#f3cf6e', '#fffaf0'], ['#a8587f', '#ffdbe6'], ['#ee9bb1', '#fff1e0']];
  const shell = [[0, 0], [0.017, 0.0006], [0.0245, 0.005], [0.026, 0.0092], [0.0268, 0.0125], [0.0232, 0.0138]];
  for (const [row, [count, reach]] of [[7, 0.0635], [5, 0.047], [3, 0.0315], [1, 0]].entries()) for (let i = 0; i < count; i += 1) {
    const angle = (i / count) * TURN + row * 0.5, [color, cream] = flavours[(i * 3 + row * 2) % 7];
    const at = [Math.sin(angle) * reach, 0.05 + row * 0.0322, Math.cos(angle) * reach], options = { sides: 16 };
    kit.lathe(color, shell, at, options);
    kit.lathe(color, shell.map(([r, y]) => [r, 0.0322 - y]).reverse(), at, options);
    kit.lathe(cream, [[0.0225, 0.0125], [0.0258, 0.0161], [0.0225, 0.0197]], at, options);
  }
  kit.rod('#d9a441', 0.0014, 0.034, [0, 0.19, 0], { sides: 6, surface: 'shiny' });
  kit.flat('#b5527f', heart(0.034), 0.008, [0, 0.219, 0], { surface: 'shiny' });
}

/** A strawberry cream cake on a stand, with one slice already gone. */
export function strawberryCake(kit: Kit): void {
  stand(kit, 0.114, 0.05, ['#8fb8ae', '#e9f6ef']);
  const layer = (color: Paint, outline: Pair[], low: number, high: number, round: number) => kit.flat(color, outline, high - low, [0, (low + high) / 2, 0], { turn: FACE_UP, round });
  layer(CREAM, slice(0.084), 0.05, 0.126, 0.006);
  // The layers stand a little out of the cream where the cake is cut.
  const layers = [
    ['#efbf74', 0.053, 0.069], [CREAM, 0.069, 0.074], ['#e5607f', 0.074, 0.08],
    ['#efbf74', 0.08, 0.095], [CREAM, 0.095, 0.1], ['#e5607f', 0.1, 0.106], ['#efbf74', 0.106, 0.12],
  ] as const;
  for (const [color, low, high] of layers) layer(color, slice(0.082, 0.008, 12), low, high, 0.001);
  layer('#ee94ac', slice(0.085), 0.1245, 0.1325, 0.0035);
  for (let i = 0; i < 17; i += 1) {
    const [x, z] = around(CUT + 0.62 + i * 0.315), long = 0.008 + (Math.sin(i * 2.3) + 1) * 0.007;
    kit.ball('#ee94ac', 0.0068, [x * 0.0875, 0.1275 - long / 2, z * 0.0875], { scale: [1, 1 + long * 85, 1], detail: 8 });
  }
  for (let i = 0; i < 20; i += 1) {
    const [x, z] = around(CUT + 0.62 + i * 0.265);
    kit.ball('#fffaf2', 0.0105, [x * 0.0905, 0.0575, z * 0.0905], { scale: [1, 0.85, 1], detail: 7 });
  }
  for (let i = 0; i < 5; i += 1) {
    const [x, z] = around(CUT + 0.86 + i * 1.14);
    strawberry(kit, [x * 0.06, 0.131, z * 0.06], 1);
  }
  const [x, z] = around(CUT + Math.PI);
  strawberry(kit, [x * 0.016, 0.131, z * 0.016], 1.25);
}

/** A strawberry in a swirl of cream. */
function strawberry(kit: Kit, at: Triple, size: number) {
  const place = (x: number, y: number, z: number) => [at[0] + x * size, at[1] + y * size, at[2] + z * size];
  kit.lathe('#fffaf2', [[0, 0], [0.018, 0], [0.02, 0.004], [0.0165, 0.008], [0.017, 0.011], [0.012, 0.015], [0, 0.016]], at, { scale: size, sides: 11 });
  kit.lathe(['#d3303f', '#ee5a58'], [[0, 0.009], [0.006, 0.011], [0.0125, 0.02], [0.0155, 0.03], [0.013, 0.038], [0, 0.04]], at, { scale: size, sides: 11, surface: 'shiny' });
  for (let i = 0; i < 8; i += 1) {
    const [x, z] = around(i * TURN / 4 + (i > 3 ? 0.8 : 0)), high = i > 3;
    kit.ball('#ffe3a0', 0.0013 * size, place(x * (high ? 0.0157 : 0.0132), high ? 0.03 : 0.021, z * (high ? 0.0157 : 0.0132)), { scale: [1, 1.5, 1], detail: 5 });
  }
  kit.flat('#6ea35c', star(0.028, 5, 0.42), 0.003, place(0, 0.0405, 0), { turn: FACE_UP, scale: size });
}

const CREAM = '#fff3e2', CUT = 0.42, HALF = 0.5;

/** Where a turn around the upright axis points, as [x, z]; 0 is the front. */
function around(angle: number): Pair {
  return [Math.sin(angle), Math.cos(angle)];
}

/** The outline of a round cake without the slice at CUT; out moves the two cut sides outwards. */
function slice(radius: number, out = 0, steps = 32) {
  const from = HALF - out / radius, corner = around(CUT).map(v => (v * out) / Math.sin(HALF));
  const rim = Array.from({ length: steps + 1 }, (_, i) => around(CUT + from + ((TURN - from * 2) * i) / steps).map(v => v * radius));
  return [corner, ...rim].map(([x, z]) => [x, -z]);
}

const TURN = Math.PI * 2, FACE_UP = [-Math.PI / 2, 0, 0];

/** A porcelain saucer with a coloured line around its rim. */
function saucer(kit: Kit, at: Triple, radius: number, line: string) {
  kit.lathe(['#eadfd0', '#fffdf8'], [[0, 0], [radius * 0.5, 0], [radius * 0.56, 0.003], [radius * 0.97, 0.01], [radius, 0.013], [radius * 0.95, 0.0135], [radius * 0.55, 0.0075], [0, 0.007]], at, { surface: 'shiny', sides: 36 });
  kit.ring(line, radius * 0.965, 0.0022, [at[0], at[1] + 0.0132, at[2]], { turn: FACE_UP, surface: 'shiny' });
}

/** A cake stand; height is where the cake goes. */
function stand(kit: Kit, radius: number, height: number, color: Paint) {
  kit.lathe(color, [[0, 0], [radius * 0.55, 0], [radius * 0.57, 0.005], [radius * 0.3, 0.013], [0.011, 0.024], [0.011, height - 0.018], [radius * 0.4, height - 0.008], [radius * 0.96, height - 0.007], [radius, height], [radius * 0.97, height + 0.004], [radius * 0.93, height], [0, height]], [0, 0, 0], { surface: 'shiny', sides: 36 });
}

/** The outline of a flower with five round petals, as tall as size. */
function flower(size: number): Pair[] {
  return Array.from({ length: 40 }, (_, i) => {
    const angle = (i / 40) * TURN, r = size * (0.42 + 0.08 * Math.cos(angle * 5));
    return [Math.sin(angle) * r, Math.cos(angle) * r];
  });
}

/** A cold cola: a glass bottle with a red crown cap, and a can of the same beside it. */
export function cola(kit: Kit): void {
  const bottle = [-0.036, 0, -0.018], can = [0.038, 0, 0.02], steel = ['#9aa1ab', '#e6e9ee'];
  // Up to the neck the cola itself is what one sees of the glass.
  kit.lathe(['#2a0f08', '#5a2413'], [[0, 0.001], [0.027, 0.001], [0.0315, 0.006], [0.0315, 0.104], [0.028, 0.126], [0.0165, 0.156], [0.0142, 0.172], [0, 0.172]], bottle, { surface: 'shiny', sides: 32 });
  kit.lathe('#e8f4ee', [[0.0142, 0.172], [0.0132, 0.2]], bottle, { surface: 'glass', sides: 24 });
  kit.ring('#cfe3da', 0.0135, 0.0018, [bottle[0], 0.196, bottle[2]], { turn: FACE_UP, surface: 'shiny' });
  kit.lathe(['#a3141b', '#e2323a'], [[0.0172, 0.2], [0.0168, 0.206], [0.0145, 0.2115], [0, 0.2125]], bottle, { surface: 'shiny', sides: 24 });
  for (let i = 0; i < 14; i += 1) kit.ball('#c81e27', 0.0021, [bottle[0] + Math.sin(i * TURN / 14) * 0.0172, 0.2015, bottle[2] + Math.cos(i * TURN / 14) * 0.0172], { detail: 6, surface: 'shiny' });
  wrapped(kit, 0.0319, 0.056, [bottle[0], 0.064, bottle[2]], drawColaLabel);

  kit.lathe(steel, [[0, 0.004], [0.022, 0.004], [0.025, 0], [0.027, 0.002], [0.0335, 0.012]], can, { surface: 'shiny', sides: 32 });
  kit.lathe('#d0202a', [[0.0335, 0.012], [0.0335, 0.108]], can, { surface: 'shiny', sides: 32 });
  kit.lathe(steel, [[0.0335, 0.108], [0.0285, 0.117], [0.0292, 0.12], [0.0272, 0.12], [0.026, 0.1165], [0, 0.1165]], can, { surface: 'shiny', sides: 32 });
  kit.ring('#7d8590', 0.0062, 0.0014, [can[0], 0.1182, can[2] - 0.004], { turn: FACE_UP, scale: [0.85, 1.15, 1], surface: 'shiny' });
  kit.ball('#6b727c', 0.0085, [can[0], 0.1166, can[2] + 0.012], { scale: [0.8, 0.08, 1], detail: 12 });
  wrapped(kit, 0.0338, 0.096, [can[0], 0.06, can[2]], drawColaLabel);
}

/** A drawing all the way round an upright cylinder; its middle faces +z. */
export function wrapped(kit: Kit, radius: number, height: number, at: Triple, draw: Draw): void {
  const { mesh } = kit.picture([radius * TURN, height], at, draw, { pixels: 768 });
  mesh.geometry.dispose();
  const paper = new THREE.PlaneGeometry(radius * TURN, height, 32, 1), corners = paper.getAttribute('position'), normals = paper.getAttribute('normal');
  for (let i = 0; i < corners.count; i += 1) {
    const angle = corners.getX(i) / radius, [x, z] = [Math.sin(angle), Math.cos(angle)];
    corners.setXYZ(i, x * radius, corners.getY(i), z * radius);
    normals.setXYZ(i, x, 0, z);
  }
  mesh.geometry = paper;
}

/** Red with a white wave under the word, on the front and again on the back. */
function drawColaLabel(c: CanvasRenderingContext2D, w: number, h: number): void {
  const half = w / 2, size = Math.min(h * 0.46, half * 0.32);
  c.fillStyle = '#d0202a';
  c.fillRect(0, 0, w, h);
  c.lineWidth = h * 0.07;
  c.strokeStyle = '#fff6ec';
  c.beginPath();
  for (let x = -8; x <= w + 8; x += 8) c.lineTo(x, h * 0.79 + Math.sin((x / half) * TURN) * h * 0.07);
  c.stroke();
  c.fillStyle = '#fff6ec';
  c.font = `italic 900 ${size}px "Trebuchet MS", sans-serif`;
  c.textAlign = 'center';
  c.textBaseline = 'middle';
  // The back's word lies over the seam, so half of it stands at each end.
  for (const x of [0, half, w]) c.fillText('Kola', x, h * 0.42);
}

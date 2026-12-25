import * as THREE from 'three';
import { aim, heart, star, type Kit, type Paint, type ShapeOptions, type Surface, type Triple } from '../kit';

const GOLD = ['#d9a23a', '#f8d580'], TAU = Math.PI * 2;

/** A lush poinsettia in a pot wrapped in gold paper. */
export function poinsettia(kit: Kit): void {
  wavy(kit, ['#e2ab45', '#ffe7a6'], [[0, 0], [0.046, 0], [0.05, 0.004], [0.06, 0.06, 0.0015], [0.061, 0.068, 0.001], [0.07, 0.084, 0.004, 0.002], [0.08, 0.098, 0.007, 0.005]], [0, 0, 0], { waves: 14, surface: 'shiny' });
  kit.rod(['#8e2f5b', '#b4497a'], 0.0615, 0.014, [0, 0.064, 0], { open: true, sides: 28, surface: 'shiny' });
  for (const yaw of [0.25, 0.25 + Math.PI]) bow(kit, ['#8e2f5b', '#c25a8a'], [Math.sin(yaw) * 0.065, 0.064, Math.cos(yaw) * 0.065], 0.062, { yaw, surface: 'shiny' });
  kit.ball(['#2d5a44', '#3f7a58'], 0.066, [0, 0.112, 0], { scale: [1, 0.75, 1] });
  for (let i = 0; i < 14; i += 1) petal(kit, i % 2 ? ['#2d6148', '#58996c'] : ['#27563f', '#468a5e'], 0.082 + (i % 3) * 0.004, 0.046, [0, 0.118 + (i % 2) * 0.01, 0], (i / 14) * TAU + 0.2, 1.62 - (i % 2) * 0.2, 0.3);
  const heads = [[0, 0.176, 0, 1.12], ...Array.from({ length: 6 }, (_, i) => [0.056, 0.143 + (i % 2) * 0.01, (i / 6) * TAU + 0.45, 0.86])];
  for (const [n, [away, y, toward, size]] of heads.entries()) {
    const at = [Math.sin(toward) * away, y, Math.cos(toward) * away];
    for (const [layer, [count, long, wide, pitch]] of [[7, 0.066, 0.03, 1.42], [6, 0.052, 0.026, 1.12], [5, 0.034, 0.018, 0.78]].entries())
      for (let i = 0; i < count; i += 1) {
        const yaw = (i / count) * TAU + layer * 0.5 + n, lean = away ? Math.cos(yaw - toward) * 0.42 : 0;
        petal(kit, [['#9c1630', '#cf2a3e'], ['#b01c35', '#e03f4c'], ['#c22a3e', '#f0626a']][layer], long * size, wide * size, [at[0], y + layer * 0.004, at[2]], yaw, pitch + lean, 0.22);
      }
    for (let i = 0; i < 5; i += 1) kit.ball(i ? '#f2c744' : '#b9c95a', 0.0046, [at[0] + (i ? Math.sin(i * 1.57) * 0.0065 : 0), y + 0.016, at[2] + (i ? Math.cos(i * 1.57) * 0.0065 : 0)], { detail: 6 });
  }
}

/** Three wrapped presents, one on top of the other, with satin bows and a tag. */
export function gifts(kit: Kit): void {
  const [low, middle, top] = ([[[0, 0, 0], 0], [[0.004, 0.096, -0.004], 0.42], [[-0.004, 0.172, 0], -0.2]] as const).map(([at, yaw]) => kit.part(at, [0, yaw, 0]));
  const present = (part: Kit, paper: Paint, satin: Paint, wide: number, tall: number, band: number) => {
    part.box(paper, [wide, tall, wide], [0, tall / 2, 0], { round: 0.007 });
    for (const size of [[band, tall + 0.004, wide + 0.005], [wide + 0.005, tall + 0.004, band]]) part.box(satin, size, [0, tall / 2 + (size[0] > size[2] ? 0.004 : 0.002), 0], { round: 0.003, surface: 'shiny' });
  };
  present(low, ['#6b3b6e', '#875090'], ['#d66d8b', '#f2a6b8'], 0.206, 0.096, 0.03);
  present(middle, ['#f4e6d3', '#fff7ea'], ['#2f7f7e', '#55a8a2'], 0.158, 0.076, 0.024);
  present(top, ['#dc9f38', '#f2c361'], ['#b5304c', '#de5c74'], 0.112, 0.07, 0.02);
  for (let face = 0; face < 4; face += 1) {
    const yaw = (face * Math.PI) / 2, on = (x: number, y: number, out: number) => [Math.cos(yaw) * x + Math.sin(yaw) * out, y, Math.cos(yaw) * out - Math.sin(yaw) * x];
    for (let i = 0; i < 10; i += 1) low.add(() => new THREE.ShapeGeometry(star(0.021)), '#f6d78f', on((i < 5 ? -1 : 1) * (0.034 + ((i % 5) % 2) * 0.026 + (i % 5 > 2 ? 0 : 0.013)), 0.02 + (i % 5) * 0.0145, 0.1055), { turn: aim(yaw, 0, i) });
    for (const x of [-0.062, -0.042, -0.022, 0.022, 0.042, 0.062]) middle.add(() => new THREE.PlaneGeometry(0.008, 0.062), ['#2f7f7e', '#6dbab2'], on(x, 0.038, 0.0812), { turn: [0, yaw, 0] });
    for (let i = 0; i < 8; i += 1) top.ball('#fff6e2', 0.0056, on((i < 4 ? -1 : 1) * (i % 2 ? 0.022 : 0.04), 0.012 + (i % 4) * 0.0155, 0.056), { detail: 6 });
  }
  for (let i = 0; i < 8; i += 1) loop(top, ['#b5304c', '#ea6d84'], [0, 0.071, 0], i < 5 ? 0.06 : 0.042, 0.026, i < 5 ? (i / 5) * TAU : (i / 3) * TAU + 0.4, i < 5 ? 0 : 0.55);
  top.ball('#de5c74', 0.0105, [0, 0.09, 0], { detail: 10, surface: 'shiny' });
  for (const yaw of [0, Math.PI]) {
    bow(low, ['#c9587a', '#f2a6b8'], [0, 0.056, Math.cos(yaw) * 0.106], 0.075, { yaw, surface: 'shiny' });
    bow(middle, ['#2f7f7e', '#6dbab2'], [0, 0.046, Math.cos(yaw) * 0.082], 0.058, { yaw, surface: 'shiny' });
  }
  low.flat(['#f3e3c8', '#fffaf0'], [[-0.017, -0.026], [0.017, -0.026], [0.017, 0.012], [0.008, 0.024], [-0.008, 0.024], [-0.017, 0.012]], 0.004, [0.062, 0.038, 0.1075], { turn: [0, 0, 0.28], round: 0.001 });
  low.flat('#cf5470', heart(0.018).getPoints(4).map(p => p.toArray()), 0.003, [0.0635, 0.034, 0.11], { turn: [0, 0, 0.28], round: 0.001 });
  low.tube('#cf5470', [[0.0575, 0.056, 0.1105], [0.036, 0.068, 0.113], [0.008, 0.058, 0.115]], 0.0013);
}

/** A painted bowl of pomegranates, with one cut open to its ruby seeds. */
export function pomegranates(kit: Kit): void {
  const bowl = [0.012, 0, -0.03], teal = '#2f8a8f';
  kit.lathe(['#ece0cf', '#fffaf0'], [[0, 0], [0.036, 0], [0.038, 0.007], [0.036, 0.011], [0.062, 0.03], [0.082, 0.062], [0.085, 0.064], [0.0825, 0.067], [0.058, 0.036], [0, 0.03]], bowl, { surface: 'shiny', sides: 32 });
  hoop(kit, teal, 0.0835, 0.0026, [bowl[0], 0.065, bowl[2]], { surface: 'shiny' });
  hoop(kit, teal, 0.0365, 0.003, [bowl[0], 0.009, bowl[2]], { surface: 'shiny' });
  for (let i = 0; i < 12; i += 1) {
    const yaw = (i / 12) * TAU, on = (r: number, y: number) => [bowl[0] + Math.sin(yaw) * r, y, bowl[2] + Math.cos(yaw) * r];
    for (const side of [-1, 1]) kit.ball(i % 2 ? teal : '#d9674a', 0.011, [on(0.0735, 0.046)[0] + Math.cos(yaw) * side * 0.0045, 0.047, on(0.0735, 0.046)[2] - Math.sin(yaw) * side * 0.0045], { detail: 6, scale: [0.4, 1, 0.14], turn: aim(yaw, 0.55, side * -0.4) });
    kit.ball('#e7b04a', 0.0034, on(0.057, 0.0275), { detail: 6 });
  }
  const skin = [['#a01f35', '#d8474f'], ['#b3283a', '#e2604f'], ['#981c3a', '#cc3a4c']];
  for (const [i, [x, y, z, r, yaw, pitch]] of [[-0.028, 0.073, 0.014, 0.039, -0.6, 0.6], [0.045, 0.074, 0.008, 0.038, 0.9, 0.5], [0.006, 0.076, -0.045, 0.039, 2.8, 0.45], [0.008, 0.118, -0.006, 0.041, 0.4, 0.28]].entries()) {
    const at = [bowl[0] + x, y, bowl[2] + z], turn = aim(yaw, pitch);
    wavy(kit, skin[i % 3], [[0, -r * 0.95], [r * 0.5, -r * 0.84], [r * 0.86, -r * 0.48], [r, -r * 0.02, r * 0.02], [r * 0.9, r * 0.45, r * 0.02], [r * 0.55, r * 0.8], [r * 0.24, r * 0.92], [r * 0.2, r * 1.05], [r * 0.27, r * 1.22, r * 0.06, r * 0.06], [r * 0.36, r * 1.38, r * 0.05, r * 0.12]], at, { waves: 6, turn, surface: 'shiny' });
    kit.ball('#e0a24e', r * 0.17, [at[0] + Math.sin(yaw) * Math.sin(pitch) * r * 1.06, y + Math.cos(pitch) * r * 1.06, at[2] + Math.cos(yaw) * Math.sin(pitch) * r * 1.06], { detail: 8 });
  }
  for (const [yaw, pitch] of [[-1.5, 1.1], [-1.9, 0.8], [1.75, 1.15]] as const) petal(kit, ['#3f7d58', '#7bb283'], 0.05, 0.022, [bowl[0] + Math.sin(yaw) * 0.052, 0.082, bowl[2] + Math.cos(yaw) * 0.04], yaw, pitch, 0.35);
  const r = 0.04, turn = [0.85, -0.12, 0], tipped = new THREE.Euler(...turn);
  const cut = (x: number, y: number, z: number) => new THREE.Vector3(x, y, z).applyEuler(tipped).add(new THREE.Vector3(-0.032, 0.038, 0.076)).toArray();
  kit.lathe(skin[1], [[0, -r * 0.92], [r * 0.5, -r * 0.8], [r * 0.86, -r * 0.46], [r, 0], [r * 0.97, r * 0.05]], cut(0, 0, 0), { turn, surface: 'shiny' });
  kit.lathe(['#f7e3bd', '#fdf0d4'], [[r * 0.98, r * 0.04], [r * 0.86, r * 0.07], [r * 0.8, 0], [0, -r * 0.04]], cut(0, 0, 0), { turn });
  for (let i = 0; i < 6; i += 1) {
    const a = (i / 6) * TAU;
    slab(kit, '#fbe8c6', [0.003, 0.006, r * 0.8], cut(Math.sin(a) * r * 0.42, 0.001, Math.cos(a) * r * 0.42), { turn: [0.85, a - 0.12, 0] });
    for (const [away, side] of [[0.3, 0], [0.52, -0.24], [0.52, 0.24], [0.72, -0.32], [0.74, 0], [0.72, 0.32]] as const) {
      const b = a + TAU / 12 + side;
      kit.ball(['#8f1030', '#d82a4a'], 0.0063, cut(Math.sin(b) * r * away, 0.002, Math.cos(b) * r * away), { detail: 6, surface: 'shiny' });
    }
  }
  for (const [x, z] of [[0.03, 0.082], [0.046, 0.094], [0.056, 0.076], [0.02, 0.1], [0.072, 0.09], [-0.086, 0.09], [-0.092, 0.07]] as const) kit.ball(['#8f1030', '#d82a4a'], 0.0065, [x, 0.0055, z], { detail: 8, scale: [1.2, 0.85, 1], turn: [0, x * 40, 0], surface: 'shiny' });
}

/** Tombala, the New Year's bingo: a velvet bag of numbers and two cards. */
export function tombala(kit: Kit): void {
  const velvet = ['#5c2c5e', '#86498a'], wood = ['#b97c45', '#f3d3a0'], bag = [0.046, 0, -0.044];
  wavy(kit, velvet, [[0, 0], [0.046, 0], [0.062, 0.014, 0.002], [0.068, 0.04, 0.0025], [0.06, 0.07, 0.003], [0.041, 0.092, 0.004], [0.036, 0.1, 0.003], [0.046, 0.112, 0.004], [0.057, 0.124, 0.005, 0.002], [0.054, 0.1245, 0.005, 0.002], [0.038, 0.111, 0.004], [0, 0.104]], bag, { waves: 9, fine: 7 });
  hoop(kit, GOLD, 0.0385, 0.004, [bag[0], 0.099, bag[2]], { surface: 'shiny' });
  for (const yaw of [0.15, 0.15 + Math.PI]) {
    const out = [Math.sin(yaw), Math.cos(yaw)];
    bow(kit, GOLD, [bag[0] + out[0] * 0.043, 0.099, bag[2] + out[1] * 0.043], 0.04, { yaw, tails: false, surface: 'shiny' });
    for (const side of [-1, 1]) {
      const end = [bag[0] + out[0] * 0.071 + side * 0.024, 0.064 + side * 0.006, bag[2] + out[1] * 0.071];
      kit.tube(GOLD, [[bag[0] + out[0] * 0.043, 0.098, bag[2] + out[1] * 0.043], [end[0] - side * 0.002, 0.082, end[2] - out[1] * 0.008], end], 0.0018, { steps: 8, surface: 'shiny' });
      kit.rod(['#d8a240', '#f0c766'], 0.0055, 0.016, [end[0], end[1] - 0.007, end[2]], { top: 0.003, sides: 8 });
    }
    kit.flat('#f0c766', star(0.04), 0.005, [bag[0] + out[0] * 0.071, 0.036, bag[2] + out[1] * 0.071], { turn: [0, yaw, 0], round: 0.0015, surface: 'shiny' });
  }
  const token = (at: Triple, turn: Triple) => {
    kit.lathe(wood, [[0.0115, 0], [0.0138, 0.007], [0.0138, 0.014], [0.0115, 0.021], [0, 0.021]], at, { turn, sides: 14, surface: 'shiny' });
    kit.lathe('#c94a5c', [[0.0102, 0.023], [0.0086, 0.023]], at, { turn, sides: 14 });
  };
  for (const [x, z, tilt, side] of [[-0.018, 0.012, 0.35, 0.2], [0.016, 0.016, -0.2, 0.5], [0.004, -0.018, 0.4, -0.3], [0.024, -0.012, 0.1, -0.5], [0, 0.002, 0.15, 0.1]] as const) token([bag[0] + x, 0.107 + (x ? 0 : 0.009), bag[2] + z], [tilt, 0, side]);
  const stones = [[0.072, 0.056, '22'], [0.1, 0.036, '7'], [0.099, 0.074, '90'], [0.074, 0.093, '31'], [0.045, 0.076, '5']] as const;
  for (const [x, z] of stones) token([x, 0, z], [0, 0, 0]);
  kit.picture([0.24, 0.24], [0, 0.023, 0], (c, w) => {
    c.fillStyle = '#7a2440';
    c.textAlign = 'center';
    c.textBaseline = 'middle';
    c.font = `800 ${w * 0.047}px Barlow, sans-serif`;
    for (const [x, z, number] of stones) c.fillText(number, (x / 0.24 + 0.5) * w, (z / 0.24 + 0.503) * w);
  }, { turn: [-Math.PI / 2, 0, 0], pixels: 768, clear: true });
  const cards = [[[-0.038, 0.0045, 0.062], [-Math.PI / 2, 0, 0.3], '#2f7f86', 3], [[-0.052, 0.0505, -0.012], [-0.32, 0.42, 0], '#c94a5c', 0]] as const;
  for (const [at, turn, color, first] of cards) {
    const card = kit.part(at, turn), size = [0.142, 0.076];
    card.box(color, [size[0] + 0.008, size[1] + 0.008, 0.005], [0, 0, 0], { round: 0.002 });
    card.picture(size, [0, 0, 0.0045], (c, w, h) => drawCard(c, w, h, color, first), { pixels: 512 });
    if (!first) for (const x of [-0.042, 0, 0.042]) card.flat('#f6dfae', star(0.034), 0.003, [x, 0, -0.004], { turn: [0, 0, x * 5], round: 0.001 });
  }
}

function drawCard(c: CanvasRenderingContext2D, w: number, h: number, color: string, first: number) {
  c.fillStyle = '#fff8ea';
  c.fillRect(0, 0, w, h);
  c.textAlign = 'center';
  c.textBaseline = 'middle';
  c.font = `800 ${h * 0.135}px Barlow, sans-serif`;
  const cell = [(w * 0.96) / 9, (h * 0.92) / 3];
  for (let i = 0; i < 27; i += 1) {
    const column = i % 9, row = Math.floor(i / 9), x = w * 0.02 + column * cell[0], y = h * 0.04 + row * cell[1], full = (column * 5 + row * 4 + first) % 9 < 5;
    c.fillStyle = full ? '#fffdf6' : color;
    c.globalAlpha = full ? 1 : 0.55;
    c.fillRect(x + 2, y + 2, cell[0] - 4, cell[1] - 4);
    c.globalAlpha = 1;
    c.strokeStyle = color;
    c.lineWidth = 3;
    c.strokeRect(x + 1, y + 1, cell[0] - 2, cell[1] - 2);
    c.fillStyle = '#4a2540';
    if (full) c.fillText(String(column * 10 + 1 + ((row * 3 + column * 2 + first) % 9)), x + cell[0] / 2, y + cell[1] * 0.54);
  }
}

// A skirt of cloth, snow or leaves: a profile of [radius, height, swell, lift] from the outer edge up, turned
// around the upright axis, where swell and lift say how far each row goes along with the waves.
function wavy(kit: Kit, color: Paint, profile: readonly (readonly number[])[], at: Triple, { waves = 8, fine = 4, ...options }: ShapeOptions & { waves?: number; fine?: number } = {}) {
  const sides = waves * fine, rows = profile.length - 1, geometry = new THREE.PlaneGeometry(1, 1, sides, rows);
  const { position, normal } = geometry.attributes;
  for (let i = 0; i < position.count; i += 1) {
    const [r, y, swell = 0, lift = 0] = profile[rows - Math.floor(i / (sides + 1))];
    const step = i % (sides + 1), angle = (step / sides) * TAU, wave = Math.cos((step / fine) * TAU);
    position.setXYZ(i, Math.sin(angle) * (r + swell * wave), y + lift * wave, Math.cos(angle) * (r + swell * wave));
  }
  geometry.computeVertexNormals();
  // The first and the last column are the same line: they share a normal, so no seam shows.
  for (let row = 0; row <= rows; row += 1) {
    const [a, b] = [row * (sides + 1), row * (sides + 1) + sides];
    const n = new THREE.Vector3().fromBufferAttribute(normal, a).add(new THREE.Vector3().fromBufferAttribute(normal, b)).normalize();
    for (const i of [a, b]) normal.setXYZ(i, n.x, n.y, n.z);
  }
  kit.add(() => geometry, color, at, options);
}

// A thin box for small panels and bars, cheaper than kit.box.
function slab(kit: Kit, color: Paint, [w, h, d]: Triple, at: Triple, options?: ShapeOptions) {
  const edge = Math.min(w, h, d) * 0.3, [x, y] = [w / 2 - edge, h / 2 - edge];
  kit.flat(color, [[-x, -y], [x, -y], [x, y], [-x, y]], d, at, { ...options, round: edge });
}

// A ring that lies flat, or as turn says.
function hoop(kit: Kit, color: Paint, radius: number, thick: number, at: Triple, options?: ShapeOptions) {
  kit.add(() => new THREE.TorusGeometry(radius, thick, 6, 24).rotateX(Math.PI / 2), color, at, options);
}

// A pointed leaf that grows from at, bent down towards its tip; pitch 0 stands up, PI / 2 lies flat.
function petal(kit: Kit, color: Paint, length: number, width: number, at: Triple, yaw: number, pitch: number, droop: number, roll = 0) {
  const geometry = new THREE.PlaneGeometry(1, 1, 2, 4), { position } = geometry.attributes;
  for (let i = 0; i < position.count; i += 1) {
    const side = position.getX(i) * 2, t = position.getY(i) + 0.5, half = (width / 2) * Math.sin(Math.PI * t ** 0.8);
    position.setXYZ(i, side * half, t * length, droop * length * t * t - Math.abs(side) * half * 0.35);
  }
  geometry.computeVertexNormals();
  kit.add(() => geometry, color, at, { turn: aim(yaw, pitch, roll) });
}

// A plump satin bow that faces +z before its yaw; size is about half its width.
function bow(kit: Kit, color: string | readonly string[], at: Triple, size: number, { yaw = 0, tails = true, surface = 'matte' }: { yaw?: number; tails?: boolean; surface?: Surface } = {}) {
  const [dark, light = dark] = [color].flat();
  for (const side of [-1, 1]) {
    const puff = [[0.04, 0], [0.13, 0.14], [0.24, 0.38], [0.28, 0.62], [0.2, 0.85], [0, 0.94]].map(([r, y]) => [r * size, y * size]);
    kit.lathe([dark, light], puff, at, { turn: aim(yaw, 0, side * -1.3), scale: [1, 1, 0.55], sides: 10, surface });
    if (tails) kit.flat([light, dark], [[-0.08, 0], [0.08, 0], [0.14, -0.78], [0, -0.64], [-0.14, -0.78]].map(([x, y]) => [x * size, y * size]), size * 0.06, at, { turn: aim(yaw, 0, side * 0.45), surface });
  }
  kit.ball(light, size * 0.16, at, { scale: [1, 1.1, 0.95], turn: [0, yaw, 0], detail: 8, surface });
}

// One loop of a ribbon rosette lying on a present: it leaves the middle along yaw and comes back.
function loop(kit: Kit, color: Paint, at: Triple, reach: number, width: number, yaw: number, pitch: number) {
  const curve = new THREE.CatmullRomCurve3([[0, 0.02], [0.4, 0.34], [0.82, 0.46], [1, 0.27], [0.76, 0.06], [0, 0.02]].map(([z, y]) => new THREE.Vector3(0, y * reach, z * reach)));
  const geometry = new THREE.PlaneGeometry(1, 1, 1, 16), { position } = geometry.attributes, point = new THREE.Vector3();
  for (let i = 0; i < position.count; i += 1) {
    curve.getPointAt(position.getY(i) + 0.5, point);
    position.setXYZ(i, position.getX(i) * width * (0.35 + (0.65 * point.z) / reach), point.y, point.z);
  }
  geometry.computeVertexNormals();
  kit.add(() => geometry, color, at, { turn: aim(yaw, -pitch), surface: 'shiny' });
}

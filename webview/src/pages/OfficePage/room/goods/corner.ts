import * as THREE from 'three';
import { aim, heart, type Kit, type Paint, type ShapeOptions, type Triple } from '../kit';

const HALF = Math.PI / 2;

// The same shapes on a bench that stands at a place and is turned around the upright axis; they join the kit's own meshes.
/** What a shape can be put into: a kit, or a turned place in one. */
type Bench = Pick<Kit, 'add' | 'ball' | 'rod' | 'flat' | 'tube'>;

function turned(kit: Kit, [x, y, z]: Triple, around: number): Bench {
  const [sin, cos] = [Math.sin(around), Math.cos(around)];
  const place = ([dx, dy, dz]: Triple = [0, 0, 0]): Triple => [x + dx * cos + dz * sin, y + dy, z + dz * cos - dx * sin];
  const turn = <T extends ShapeOptions>(options?: T) => {
    const [tip, , roll] = options?.turn ?? [0, 0, 0];
    return { ...options, turn: aim(around, tip, roll) };
  };
  return {
    add: (shape, color, at, options) => kit.add(shape, color, place(at), turn(options)),
    ball: (color, radius, at, options) => kit.ball(color, radius, place(at), turn(options)),
    rod: (color, radius, height, at, options) => kit.rod(color, radius, height, place(at), turn(options)),
    flat: (color, outline, depth, at, options) => kit.flat(color, outline, depth, place(at), turn(options)),
    tube: (color, points, radius, options) => kit.tube(color, points.map(p => place(p)), radius, options),
  };
}

const hoop = (radius: number, tube: number, steps = 28, arc?: number) => () => new THREE.TorusGeometry(radius, tube, 6, steps, arc);

// The outline of a board for kit.flat: far fewer corners than kit.box.
const board = (w: number, h: number) => [[-w / 2, -h / 2], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2]];

const list = <T,>(count: number, make: (i: number) => T) => Array.from({ length: count }, (_, i) => make(i));

function stalk(kit: Kit, color: Paint, points: THREE.Vector3[], radius: number) {
  kit.add(() => new THREE.TubeGeometry(new THREE.CatmullRomCurve3(points), 10, radius, 6), color);
}

/** A cat tree with a little house, a swinging pom-pom and a calico asleep on top. */
export function catTree(kit: Kit): void {
  const plush = ['#7fa695', '#9dc2b0'], fluff = '#fbf1e2';
  const deck = (r: number, at: Triple, scale: Triple = [1, 1, 1]) => {
    kit.lathe(plush, [[0, 0], [r - 0.02, 0], [r, 0.02], [r, 0.035], [r - 0.02, 0.05], [0, 0.05]], at, { scale, sides: 28 });
    kit.add(hoop(r - 0.006, 0.024, 32), fluff, [at[0], at[1] + 0.052, at[2]], { turn: [HALF, 0, 0], scale: [scale[0], scale[2], 1] });
  };
  const post = (x: number, z: number, from: number, to: number) => kit.lathe(['#cfa670', '#e6c795'], list(Math.round((to - from) / 0.022), i => [i % 2 ? 0.037 : 0.043, from + i * 0.022]), [x, 0, z], { sides: 10 });
  kit.box(plush, [0.72, 0.06, 0.54], [0, 0.03, 0], { round: 0.028 });
  kit.box(['#8fb5a3', '#b3d2c2'], [0.38, 0.3, 0.38], [-0.15, 0.2, -0.02], { round: 0.05 });
  kit.box(fluff, [0.43, 0.055, 0.43], [-0.15, 0.366, -0.02], { round: 0.027 });
  kit.rod('#4d3a52', 0.098, 0.01, [-0.15, 0.195, 0.169], { turn: [HALF, 0, 0], sides: 28 });
  kit.add(hoop(0.102, 0.02), fluff, [-0.15, 0.195, 0.172]);
  paw(kit, '#fbf1e2', 0.075, [-0.15, 0.195, -0.212]);
  post(-0.17, -0.06, 0.39, 0.86);
  post(0.2, -0.06, 0.055, 0.86);
  deck(0.155, [0.2, 0.52, 0.03]);
  deck(0.205, [0.02, 0.85, -0.03], [1.3, 1, 1.05]);

  const toy = kit.part([-0.13, 0.86, 0.13]);
  toy.rod('#c9803f', 0.0035, 0.2, [0, -0.1, 0], { sides: 6 });
  for (const [i, [x, y, z]] of [[0, 0, 0], [1, 0, 0.3], [-1, 0.2, 0], [0, 1, 0], [0, -1, 0.2], [0.2, 0, 1], [0, 0.1, -1]].entries()) toy.ball(i % 2 ? '#e9b44c' : '#dd9f35', 0.036, [x * 0.014, -0.215 + y * 0.014, z * 0.014], { detail: 7 });
  kit.moves(clock => (toy.group.rotation.z = Math.sin(clock * 1.5) * 0.16));

  const white = '#fff8ee', orange = '#e29a55', brown = '#6d5049';
  const flank = kit.part([0.02, 0.9, -0.04]);
  flank.ball(white, 0.17, [0, 0.07, 0], { scale: [1.08, 0.62, 0.88], detail: 20 });
  flank.ball(white, 0.088, [-0.1, 0.05, 0.062], { scale: [1.1, 0.8, 0.8], detail: 14 });
  flank.ball(orange, 0.09, [-0.085, 0.112, 0.012], { scale: [1, 0.72, 1.05], detail: 16 });
  flank.ball(brown, 0.075, [0.055, 0.124, -0.065], { scale: [1.15, 0.72, 0.9], detail: 16 });
  kit.moves(clock => {
    const breath = Math.sin(clock * 1.4);
    flank.group.scale.set(1 + breath * 0.008, 1 + breath * 0.03, 1 + breath * 0.008);
  });
  kit.tube(orange, [[-0.13, 0.94, -0.13], [-0.2, 0.935, -0.02], [-0.15, 0.935, 0.1], [-0.04, 0.935, 0.148], [0.04, 0.937, 0.15]], 0.03, { top: 0.024, steps: 12 });
  kit.ball(white, 0.032, [0.222, 0.93, 0.112], { scale: [1, 0.8, 1.35], turn: [0, 0.5, 0], detail: 12 });
  const head = kit.part([0.12, 0.99, 0.095], [0.12, 0.5, -0.16]);
  head.ball(white, 0.092, [0, 0, 0], { scale: [1.12, 0.9, 0.95], detail: 20 });
  for (const [side, color] of [[-1, orange], [1, brown]] as const) {
    head.ball(color, 0.056, [side * 0.053, 0.044, 0.013], { scale: [0.95, 0.8, 1], detail: 16 });
    head.rod(color, 0.037, 0.07, [side * 0.062, 0.094, -0.006], { top: 0.004, sides: 12, turn: [0, 0, side * -0.32] });
    head.rod('#f2b3ab', 0.027, 0.052, [side * 0.06, 0.088, 0.0065], { top: 0.003, sides: 10, turn: [0, 0, side * -0.32] });
    head.add(hoop(0.016, 0.0034, 10, Math.PI), '#4a3540', [side * 0.039, 0.006, 0.0855], { turn: [0, side * 0.4, Math.PI] });
    head.ball(white, 0.02, [side * 0.014, -0.028, 0.079], { detail: 10 });
  }
  head.ball('#e58a8f', 0.008, [0, -0.013, 0.096], { scale: [1.3, 0.8, 0.8], detail: 8 });
}

function paw(kit: Kit, color: Paint, size: number, [x, y, z]: Triple) {
  kit.ball(color, size * 0.5, [x, y - size * 0.2, z], { scale: [1.15, 0.9, 0.14], detail: 12 });
  for (const [dx, dy] of [[-0.68, 0.22], [-0.26, 0.62], [0.26, 0.62], [0.68, 0.22]] as const) kit.ball(color, size * 0.22, [x + dx * size, y + dy * size, z], { scale: [1, 1.2, 0.3], detail: 8 });
}

/** A golden clothes rail with dresses, a coat, a straw hat, shoes and a handbag. */
export function clothesRail(kit: Kit): void {
  const gold = { surface: 'shiny' } as const, brass = '#d9a94e';
  for (const x of [-0.355, 0.355]) {
    kit.rod(brass, 0.011, 1.2, [x, 0.66, 0], { ...gold, sides: 10 });
    kit.ball(brass, 0.019, [x, 1.265, 0], { ...gold, detail: 8 });
    kit.rod(brass, 0.011, 0.38, [x, 0.07, 0], { ...gold, sides: 10, turn: [HALF, 0, 0] });
    for (const z of [-0.18, 0.18]) {
      kit.rod('#6f5a78', 0.026, 0.02, [x, 0.026, z], { turn: [0, 0, HALF], sides: 14 });
      kit.ball(brass, 0.015, [x, 0.062, z], { ...gold, detail: 8 });
    }
  }
  kit.rod(brass, 0.011, 0.71, [0, 1.18, 0], { ...gold, sides: 10, turn: [0, 0, HALF] });
  kit.flat(['#c08d62', '#d8aa7c'], board(0.68, 0.014), 0.32, [0, 0.092, 0], { round: 0.004 });

  for (const [i, sew] of [coat, dotted, cardigan, slip, blouse, frock].entries()) {
    const hanger = turned(kit, [-0.265 + i * 0.106, 1.18, 0], 0.95);
    hanger.add(hoop(0.017, 0.0035, 6, Math.PI * 1.35), brass, [0, 0.004, 0], { ...gold, turn: [0, 0, -0.5] });
    hanger.rod(brass, 0.0035, 0.05, [0, -0.036, 0], { ...gold, sides: 6 });
    sew(hanger);
  }

  kit.flat('#f8e8ec', board(0.195, 0.085), 0.16, [-0.215, 0.146, 0.03], { round: 0.003 });
  kit.flat('#c0739a', board(0.204, 0.024), 0.174, [-0.215, 0.196, 0.03], { round: 0.005 });
  for (const x of [-0.245, -0.185]) shoe(turned(kit, [x, 0.213, 0.03], 0.15), '#c65f5a');
  for (const x of [-0.035, 0.03]) shoe(turned(kit, [x, 0.103, 0.05], -0.1), '#4d9694');
  kit.flat(['#a8643f', '#c98457'], [[-0.08, -0.05], [0.08, -0.05], [0.066, 0.05], [-0.066, 0.05]], 0.075, [0.21, 0.159, 0.05], { round: 0.01 });
  kit.flat('#b8714a', board(0.136, 0.036), 0.084, [0.21, 0.2, 0.05], { round: 0.01 });
  kit.ball(brass, 0.012, [0.21, 0.176, 0.092], { ...gold, detail: 8 });
  kit.tube('#a8643f', [[0.15, 0.21, 0.05], [0.165, 0.275, 0.05], [0.255, 0.275, 0.05], [0.27, 0.21, 0.05]], 0.007, { steps: 6 });

  const hat = kit.part([-0.225, 1.206, 0], [0.16, 0, 0.1]);
  hat.lathe(['#dcb878', '#f0d8a4'], [[0.158, -0.012], [0.145, -0.002], [0.09, 0.008], [0.078, 0.018], [0.075, 0.07], [0.055, 0.092], [0, 0.098]], [0, 0, 0], { sides: 24 });
  hat.lathe('#8d4c79', [[0.0815, 0.014], [0.0795, 0.046]], [0, 0, 0], { sides: 24 });
  bow(turned(hat, [0, 0.036, 0], 0.7), '#8d4c79', 0.05, [0, 0, 0.088]);
}

// A piece of clothing around its upright middle: rows of [height, half width, half depth, how deep it pleats].
function cloth(rows: readonly (readonly number[])[], pleats: number) {
  const sides = 28, geometry = new THREE.PlaneGeometry(1, 1, sides, rows.length - 1), { position } = geometry.attributes;
  for (let i = 0; i < position.count; i += 1) {
    const [y, w, d, deep = 0] = rows[Math.floor(i / (sides + 1))], angle = -((i % (sides + 1)) / sides) * Math.PI * 2;
    const fold = Math.sin(angle * pleats) * deep;
    position.setXYZ(i, Math.cos(angle) * (w + fold), y, Math.sin(angle) * (d + fold));
  }
  geometry.computeVertexNormals();
  return geometry;
}

const HUNG = [0, 0, 0], TOP = [[-0.066, 0.032, 0.02], [-0.074, 0.06, 0.026], [-0.094, 0.112, 0.03], [-0.125, 0.12, 0.034]];

function sleeves(kit: Bench, color: Paint, long: number, wide: number) {
  for (const side of [-1, 1]) {
    const points = [[0.104, -0.112], [0.134, -0.12 - long * 0.5], [0.141, -0.12 - long]].map(([x, y]) => new THREE.Vector3(side * x, y, 0));
    kit.add(() => new THREE.TubeGeometry(new THREE.CatmullRomCurve3(points), 3, wide, 8), color, HUNG);
    kit.ball(color, wide, [side * 0.104, -0.112, 0], { detail: 8 });
  }
}

const belt = (kit: Bench, color: Paint, y: number, w: number, d: number) => kit.add(() => cloth([[y + 0.011, w, d], [y - 0.011, w, d]], 0), color, HUNG);

function coat(kit: Bench): void {
  kit.add(() => cloth([...TOP, [-0.3, 0.108, 0.036, 0.002], [-0.32, 0.108, 0.036, 0.003], [-0.68, 0.15, 0.042, 0.006]], 7), ['#c08a58', '#d8a872'], HUNG);
  sleeves(kit, '#cd9863', 0.3, 0.025);
  belt(kit, '#8a5a3c', -0.312, 0.114, 0.042);
  for (const side of [-1, 1]) {
    kit.flat('#eac595', board(0.034, 0.125), 0.009, [side * 0.026, -0.145, 0.037], { turn: [-0.1, 0, side * 0.3] });
    for (const y of [-0.38, -0.46]) kit.ball('#8a5a3c', 0.009, [side * 0.028, y, 0.042], { detail: 6 });
  }
}

function dotted(kit: Bench): void {
  kit.add(() => cloth([...TOP, [-0.27, 0.08, 0.03], [-0.36, 0.115, 0.036, 0.003], [-0.78, 0.165, 0.044, 0.005]], 7), ['#87518a', '#a36da3'], HUNG);
  sleeves(kit, '#9b659b', 0.07, 0.028);
  belt(kit, '#eabb5d', -0.27, 0.085, 0.035);
  for (let i = 0; i < 9; i += 1) {
    const row = Math.floor(i / 3), y = -0.47 - row * 0.11, x = ((i % 3) - 1 + (row % 2) * 0.5 - 0.25) * 0.075, wide = 0.115 + ((-0.36 - y) / 0.42) * 0.05;
    for (const side of [-1, 1]) kit.ball('#fbe9bd', 0.012, [x, y, side * 0.042 * Math.sqrt(1 - (x / wide) ** 2)], { detail: 5 });
  }
}

function cardigan(kit: Bench): void {
  kit.add(() => cloth([...TOP, [-0.36, 0.122, 0.04, 0.002], [-0.38, 0.11, 0.036]], 7), ['#dfa53c', '#f2c765'], HUNG);
  sleeves(kit, '#eab850', 0.24, 0.026);
  kit.flat('#fbeac6', board(0.022, 0.27), 0.008, [0, -0.235, 0.04]);
  for (let i = 0; i < 4; i += 1) kit.ball('#a8643f', 0.009, [0, -0.13 - i * 0.065, 0.045], { detail: 6 });
}

function slip(kit: Bench): void {
  kit.tube('#b98a63', [[-0.105, -0.092, 0], [0, -0.056, 0], [0.105, -0.092, 0]], 0.008, { steps: 4 });
  for (const side of [-1, 1]) for (const z of [-0.016, 0.016]) kit.rod('#6fae9f', 0.0035, 0.085, [side * 0.052, -0.108, z], { sides: 5 });
  kit.add(() => cloth([[-0.14, 0.075, 0.026], [-0.18, 0.088, 0.034], [-0.27, 0.076, 0.032], [-0.42, 0.112, 0.036, 0.003], [-0.74, 0.15, 0.042, 0.006]], 7), ['#71b1a3', '#a4d5c8'], HUNG, { surface: 'shiny' });
}

function blouse(kit: Bench): void {
  kit.add(() => cloth([...TOP, [-0.3, 0.115, 0.038, 0.003], [-0.4, 0.13, 0.042, 0.005]], 7), ['#f7e6d8', '#fff9f0'], HUNG);
  sleeves(kit, '#fff1e4', 0.13, 0.034);
  bow(kit, '#c65f5a', 0.055, [0, -0.1, 0.044]);
}

function frock(kit: Bench): void {
  kit.add(() => cloth([...TOP, [-0.26, 0.082, 0.032], [-0.3, 0.1, 0.038, 0.004], [-0.4, 0.135, 0.044, 0.006], [-0.64, 0.17, 0.05, 0.008]], 7), ['#dd7f9b', '#f3adbd'], HUNG);
  sleeves(kit, '#efa3b5', 0.05, 0.036);
  belt(kit, '#fff1e0', -0.262, 0.087, 0.037);
  for (const side of [-1, 1]) kit.ball('#fff1e0', 0.034, [side * 0.03, -0.083, 0.024], { scale: [1, 0.62, 0.4], turn: [0, 0, side * -0.4], detail: 9 });
}

// A ballet flat; it points towards +z.
function shoe(kit: Bench, color: Paint) {
  kit.ball(color, 0.03, [0, 0.018, 0], { scale: [0.8, 0.62, 1.8], detail: 9 });
  kit.ball('#fbe6d6', 0.024, [0, 0.0265, -0.016], { scale: [0.72, 0.5, 1.4], detail: 8 });
  kit.ball('#fff4e4', 0.007, [0, 0.036, 0.024], { detail: 5 });
}

// A ribbon bow that faces +z; size is half its width and lean swings its tails forward.
function bow(kit: Bench, color: Paint, size: number, [x, y, z]: Triple, { lean = 0, ...options }: ShapeOptions & { lean?: number } = {}) {
  for (const side of [-1, 1]) {
    kit.ball(color, size * 0.5, [x + side * size * 0.55, y + size * 0.12, z], { ...options, scale: [1.05, 0.72, 0.42], turn: [0, 0, side * 0.35], detail: 10 });
    const tail = [[-0.1, 0], [0.1, 0], [0.2, -1], [0, -0.82], [-0.2, -1]].map(([dx, dy]) => [dx * size, dy * size]);
    kit.flat(color, tail, size * 0.14, [x + side * size * 0.1, y, z - size * 0.02], { ...options, turn: [-lean, 0, side * 0.4] });
  }
  kit.ball(color, size * 0.22, [x, y + size * 0.06, z + size * 0.12], { ...options, detail: 8 });
}

/** A coffee cart with a striped awning, an espresso machine and everything for a good cup. */
export function coffeeCart(kit: Kit): void {
  const gold = { surface: 'shiny', sides: 10 } as const, brass = '#d9a94e', wood = ['#b07c54', '#cc9a6c'], cream = '#fff4e4', mint = ['#79b5a8', '#a5d4c8'];
  for (const x of [-0.31, 0.31]) for (const z of [-0.19, 0.19]) {
    kit.rod(brass, 0.011, 1.18, [x, 0.68, z], gold);
    kit.rod('#6f5a78', 0.045, 0.026, [x, 0.045, z], { turn: [0, 0, HALF], sides: 16 });
    kit.rod(brass, 0.018, 0.032, [x, 0.045, z], { ...gold, turn: [0, 0, HALF] });
  }
  kit.flat(wood, board(0.67, 0.02), 0.44, [0, 0.17, 0], { round: 0.005 });
  kit.flat(wood, board(0.69, 0.024), 0.46, [0, 0.565, 0], { round: 0.006 });
  for (const side of [-1, 1]) {
    const front = turned(kit, [0, 0, 0], side > 0 ? 0 : Math.PI);
    front.flat(['#d07f98', '#e8a3b5'], board(0.6, 0.1), 0.012, [0, 0.498, 0.2]);
    for (let i = 0; i < 8; i += 1) front.add(() => new THREE.CircleGeometry(0.0375, 10, Math.PI, Math.PI), i % 2 ? cream : '#e393a8', [-0.2625 + i * 0.075, 0.447, 0.2]);
    front.flat(cream, heart(0.055).getPoints(5).map(p => p.toArray()), 0.01, [0, 0.5, 0.21]);
  }
  kit.tube(brass, [[0.31, 0.6, -0.19], [0.37, 0.62, -0.14], [0.384, 0.625, 0], [0.37, 0.62, 0.14], [0.31, 0.6, 0.19]], 0.01, { surface: 'shiny', steps: 9 });

  // The awning: stripes over a barrel, each ending in a scallop at the front and at the back.
  for (let i = 0; i < 8; i += 1) {
    const color = i % 2 ? cream : '#e08aa1', x = -0.329 + i * 0.094, stripe = new THREE.PlaneGeometry(0.094, 1, 1, 12), { position } = stripe.attributes;
    for (let k = 0; k < position.count; k += 1) {
      const angle = position.getY(k) * Math.PI;
      position.setXYZ(k, position.getX(k), 1.25 + Math.cos(angle) * 0.135, -Math.sin(angle) * 0.25);
    }
    stripe.computeVertexNormals();
    kit.add(() => stripe, color, [x, 0, 0]);
    for (const side of [-1, 1]) kit.add(() => new THREE.CircleGeometry(0.047, 10, Math.PI, Math.PI), color, [x, 1.25, side * 0.25], { turn: [0, side > 0 ? 0 : Math.PI, 0] });
  }

  // The machine.
  kit.box(mint, [0.34, 0.07, 0.25], [-0.13, 0.618, -0.02], { round: 0.022 });
  kit.box(mint, [0.34, 0.2, 0.13], [-0.13, 0.73, -0.08], { round: 0.03 });
  kit.box(mint, [0.36, 0.11, 0.27], [-0.13, 0.86, -0.02], { round: 0.04 });
  kit.flat('#5e4b66', board(0.24, 0.008), 0.1, [-0.13, 0.655, 0.045], { round: 0.002 });
  kit.rod(cream, 0.032, 0.012, [-0.21, 0.865, 0.114], { turn: [HALF, 0, 0] });
  kit.rod('#c65f5a', 0.003, 0.026, [-0.205, 0.872, 0.122], { turn: [0, 0, -0.5], sides: 6 });
  for (const x of [-0.12, -0.07]) kit.ball(brass, 0.012, [x, 0.865, 0.115], { surface: 'shiny', detail: 10 });
  kit.rod(brass, 0.034, 0.03, [-0.13, 0.796, 0.05], gold);
  kit.rod(brass, 0.007, 0.024, [-0.13, 0.773, 0.05], gold);
  kit.rod('#8a5a3c', 0.01, 0.085, [-0.13, 0.79, 0.12], { top: 0.014, turn: [HALF, 0, 0], sides: 10 });
  cup(kit, '#f0c46a', [-0.13, 0.662, 0.05], true);
  kit.steam([-0.115, 0.725, 0.09], 0.1);
  kit.tube(brass, [[0.02, 0.81, 0.08], [0.028, 0.74, 0.1], [0.032, 0.68, 0.11]], 0.005, { surface: 'shiny', steps: 4 });
  kit.flat(cream, heart(0.1).getPoints(5).map(p => p.toArray()), 0.012, [-0.13, 0.75, -0.149]);
  for (const [i, color] of ['#e59aac', '#fff4e4', '#b9a0d6', '#f0c46a', '#fff4e4'].entries()) cup(kit, color, [-0.21 + (i % 3) * 0.08 + Math.floor(i / 3) * 0.04, 0.914 + Math.floor(i / 3) * 0.045, 0.01]);

  // Beside it.
  kit.rod(['#74492f', '#96643f'], 0.042, 0.08, [0.115, 0.626, 0.09]);
  kit.lathe('#f4ecff', [[0, 0], [0.047, 0], [0.05, 0.01], [0.05, 0.1], [0.042, 0.115]], [0.115, 0.584, 0.09], { surface: 'glass', sides: 20 });
  kit.rod('#b98556', 0.044, 0.018, [0.115, 0.706, 0.09]);
  kit.lathe(['#cf6a58', '#f0a878'], [[0, 0], [0.03, 0], [0.032, 0.01], [0.032, 0.08], [0.012, 0.115], [0.012, 0.135]], [0.22, 0.583, 0.08], { surface: 'shiny', sides: 18 });
  kit.rod(brass, 0.015, 0.02, [0.22, 0.726, 0.08], gold);
  kit.lathe(['#8f76bd', '#b8a2dc'], [[0, 0], [0.034, 0], [0.045, 0.035], [0.03, 0.075], [0.034, 0.09]], [0.2, 0.583, -0.09]);
  for (let i = 0; i < 7; i += 1) {
    const out = i ? 0.055 : 0, tip = [0.2 + Math.sin(i * 1.05) * out, 0.79 - (i ? 0.02 : 0) + Math.sin(i * 2.2) * 0.012, -0.09 + Math.cos(i * 1.05) * out];
    stalk(kit, '#6f9f69', [new THREE.Vector3(0.2, 0.65, -0.09), new THREE.Vector3(...tip)], 0.003);
    kit.ball(['#f3b13f', '#fff4e4', '#dd7f97'][i % 3], 0.028, tip, { scale: [1, 0.8, 1], detail: 8 });
  }

  // On the lower shelf: a sack of beans and a cake box.
  kit.lathe(['#cda878', '#ead0a4'], [[0, 0], [0.085, 0], [0.1, 0.03], [0.098, 0.11], [0.06, 0.155], [0.045, 0.165], [0.07, 0.19]], [-0.16, 0.185, 0], { sides: 16 });
  kit.add(hoop(0.047, 0.008, 20), '#8d4c79', [-0.16, 0.35, 0], { turn: [HALF, 0, 0] });
  for (const side of [-1, 1]) kit.flat('#8a5a3c', heart(0.06).getPoints(4).map(p => p.toArray()), 0.012, [-0.16, 0.255, side * 0.1]);
  kit.flat('#fff4e4', board(0.19, 0.1), 0.19, [0.13, 0.236, 0.02], { round: 0.004 });
  kit.flat('#b9a0d6', board(0.03, 0.104), 0.196, [0.13, 0.236, 0.02], { round: 0.003 });
  bow(turned(kit, [0.13, 0.31, 0.02], 0.3), '#a98bcd', 0.055, [0, 0, 0]);
}

function cup(kit: Kit, color: Paint, [x, y, z]: Triple, full = false) {
  kit.lathe(color, [[0, 0], [0.02, 0], [0.032, 0.022], [0.035, 0.045], [0.031, 0.044], [0.03, 0.036]], [x, y, z], { sides: 12 });
  if (full) kit.add(() => new THREE.CircleGeometry(0.03, 14), '#6b4331', [x, y + 0.037, z], { turn: [-HALF, 0, 0] });
  kit.add(hoop(0.013, 0.0045, 7), color, [x + 0.038, y + 0.025, z]);
}

/** A yoga corner on a round rug: an exercise ball, a rolled mat, dumbbells, a bottle, a cork block and a towel. */
export function yogaSet(kit: Kit): void {
  kit.lathe('#f3e6d3', [[0.35, 0], [0.33, 0.012], [0, 0.012]], [0, 0, 0], { scale: [1.12, 1, 1], sides: 40 });
  for (const [r, color] of [[0.335, '#d597ab'], [0.3, '#eec06e']] as const) kit.add(hoop(r, 0.006, 40), color, [0, 0.012, 0], { turn: [HALF, 0, 0], scale: [1.12, 1, 0.8] });
  // The ball is a dark core under light bands, so its grooves show.
  const ball = { turn: [0.12, 0, -0.2] }, core = [-0.11, 0.262, -0.07];
  kit.ball('#7fb3a8', 0.2255, core, { detail: 24 });
  for (let band = 0; band < 9; band += 1) {
    const [from, to] = [band ? band / 9 + 0.008 : 0, band < 8 ? (band + 1) / 9 - 0.008 : 1].map(part => part * Math.PI);
    const profile = list(5, i => {
      const angle = from + ((to - from) * i) / 4, r = i % 4 === 0 && Math.sin(angle) > 0.01 ? 0.229 : 0.237;
      return [Math.sin(angle) * r, -Math.cos(angle) * r];
    });
    kit.lathe('#a9d6c8', profile, core, { ...ball, sides: 30 });
  }
  kit.add(hoop(0.15, 0.026), '#9a78b8', [-0.11, 0.038, -0.07], { turn: [HALF, 0, 0] });

  const mat = kit.part([0.24, 0.014, -0.13], [-0.05, 0, -0.07]);
  mat.rod(['#8c72c4', '#b7a0e2'], 0.078, 0.6, [0, 0.3, 0], { sides: 24 });
  mat.tube('#7259a8', list(16, i => [Math.sin(i * 0.95) * (0.012 + i * 0.0038), 0.601, Math.cos(i * 0.95) * (0.012 + i * 0.0038)]), 0.004, { steps: 44 });
  for (const y of [0.15, 0.45]) mat.lathe('#fbeedd', [[0.0785, y - 0.018], [0.083, y - 0.014], [0.083, y + 0.014], [0.0785, y + 0.018]], [0, 0, 0], { sides: 28 });
  mat.tube('#fbeedd', [[0.02, 0.45, 0.08], [0.06, 0.36, 0.125], [0.06, 0.24, 0.125], [0.02, 0.15, 0.08]], 0.009, { steps: 12 });
  // A lotus on its back.
  for (const lean of [-1.2, -0.6, 0, 0.6, 1.2]) {
    const x = Math.sin(lean) * 0.034;
    mat.ball('#fbeedd', 0.03, [x, 0.28 + Math.cos(lean) * 0.034, -Math.sqrt(0.079 ** 2 - x * x)], { scale: [0.42, 1, 0.16], turn: [0, x / 0.079, -lean], detail: 10 });
  }

  kit.box(['#b57f50', '#cf9d6b'], [0.2, 0.075, 0.12], [0.2, 0.052, 0.15], { round: 0.012, turn: [0, -0.25, 0] });
  for (const y of [0.108, 0.144]) kit.box(['#e8b04b', '#f3cb78'], [0.175, 0.037, 0.115], [0.2, y, 0.15], { round: 0.017, turn: [0, -0.25, 0] });
  for (const dx of [-0.045, -0.06]) turned(kit, [0.2, 0.126, 0.15], -0.25).flat('#fff4e4', board(0.007, 0.076), 0.12, [dx, 0, 0], { round: 0.001 });
  for (const [x, z, turn] of [[-0.235, 0.18, -0.6], [-0.035, 0.25, -0.1]] as const) dumbbell(kit, [x, 0.05, z], turn);
  kit.lathe(['#c05f62', '#ec9d8c'], [[0, 0], [0.034, 0], [0.037, 0.008], [0.037, 0.13], [0.022, 0.155], [0.022, 0.165]], [0.335, 0.013, 0.05], { surface: 'shiny' });
  kit.rod('#fbeedd', 0.025, 0.03, [0.335, 0.19, 0.05]);
  kit.add(hoop(0.018, 0.005, 14), '#fbeedd', [0.335, 0.212, 0.05]);
}

function dumbbell(kit: Kit, [x, y, z]: Triple, around: number) {
  const turn = aim(around, 0, HALF);
  kit.rod('#e9dcf2', 0.012, 0.1, [x, y, z], { turn, sides: 10, surface: 'shiny' });
  for (const side of [-1, 1]) kit.rod('#8d4c79', 0.037, 0.04, [x + side * Math.cos(around) * 0.055, y, z - side * Math.sin(around) * 0.055], { turn, sides: 6 });
}

/** A huge teddy bear with a satin bow, hugging a heart cushion. */
export function giantTeddy(kit: Kit): void {
  const fur = ['#bd8658', '#dcab7b'], cream = '#fbe8cd', satin = { surface: 'shiny' } as const, ribbon = '#3f918d';
  kit.ball(fur, 0.26, [0, 0.27, -0.1], { scale: [1.02, 1.04, 0.92], detail: 22 });
  kit.ball('#f0cfa4', 0.165, [0, 0.26, 0.083], { scale: [1, 1.05, 0.4], detail: 16 });
  kit.ball(fur, 0.235, [0, 0.67, -0.07], { scale: [1.1, 0.96, 0.98], detail: 22 });
  for (const side of [-1, 1]) {
    kit.ball(fur, 0.088, [side * 0.19, 0.852, -0.08], { scale: [1, 1, 0.62], detail: 12 });
    kit.ball('#f0c7a8', 0.058, [side * 0.188, 0.85, -0.044], { scale: [1, 1, 0.5], detail: 10 });
    const arm = [[0.15, 0.44, -0.08], [0.28, 0.35, 0.02], [0.22, 0.27, 0.17], [0.15, 0.265, 0.22]].map(([x, y, z]) => new THREE.Vector3(side * x, y, z));
    kit.add(() => new THREE.TubeGeometry(new THREE.CatmullRomCurve3(arm), 9, 0.076, 14), '#cf9c6c');
    for (const end of [arm[0], arm[3]]) kit.ball('#cf9c6c', 0.077, end.toArray(), { detail: 13 });
    kit.add(() => new THREE.CapsuleGeometry(0.105, 0.14, 3, 14), fur, [side * 0.21, 0.108, 0.1], { turn: aim(side * 0.35, HALF) });
    const foot = turned(kit, [side * 0.282, 0.125, 0.24], side * 0.35);
    foot.ball(fur, 0.122, [0, 0, -0.01], { scale: [0.98, 1.02, 0.55], detail: 14 });
    foot.ball(cream, 0.09, [0, 0, 0.038], { scale: [1, 1.05, 0.3], detail: 12 });
    foot.ball('#d98a94', 0.036, [0, -0.022, 0.06], { scale: [1.2, 0.95, 0.35], detail: 10 });
    for (const [x, y] of [[-0.042, 0.028], [0, 0.046], [0.042, 0.028]] as const) foot.ball('#d98a94', 0.016, [x, y, 0.058], { scale: [1, 1.1, 0.4], detail: 7 });
    kit.ball('#3b2a33', 0.024, [side * 0.088, 0.695, 0.138], { ...satin, detail: 10 });
    kit.ball('#ffffff', 0.007, [side * 0.088 + 0.008, 0.705, 0.159], { surface: 'glow', detail: 8 });
    kit.ball('#eda18f', 0.034, [side * 0.152, 0.63, 0.105], { scale: [1.1, 0.75, 0.35], turn: [0, side * 0.75, 0], detail: 10 });
  }
  kit.ball(cream, 0.098, [0, 0.625, 0.13], { scale: [1.12, 0.85, 0.72], detail: 16 });
  kit.ball('#4a333b', 0.03, [0, 0.665, 0.193], { ...satin, scale: [1.25, 0.8, 0.7], detail: 12 });
  for (const side of [-1, 1]) kit.add(hoop(0.02, 0.0045, 10, Math.PI), '#4a333b', [side * 0.02, 0.63, 0.199], { turn: [0.1, side * 0.2, Math.PI] });
  kit.add(hoop(0.17, 0.026), ribbon, [0, 0.485, -0.08], { ...satin, turn: [HALF, 0, 0] });
  bow(kit, ribbon, 0.16, [0, 0.47, 0.135], satin);
  bow(turned(kit, [0, 0.47, -0.08], Math.PI), ribbon, 0.13, [0, 0, 0.195], { ...satin, lean: 0.55 });
  kit.add(cushion, ['#c24a68', '#ec8397'], [0, 0.25, 0.245], { scale: [0.135, 0.115, 0.068] });
  kit.ball(cream, 0.07, [0, 0.13, -0.325], { detail: 12 });
  for (const [y, z] of [[0.235, -0.339], [0.268, -0.341], [0.301, -0.339]] as const) kit.rod('#8f5c3a', 0.005, 0.034, [0, y, z], { turn: [0, 0, HALF], sides: 6 });
}

// A plump heart, about two units wide and high: a ball whose top is pulled up beside the middle.
function cushion() {
  const plump = new THREE.SphereGeometry(1, 20, 13).rotateY(HALF), { position } = plump.attributes;
  for (let i = 0; i < position.count; i += 1) position.setY(i, position.getY(i) + Math.sqrt(Math.abs(position.getX(i))) * 0.75 - 0.3);
  plump.computeVertexNormals();
  return plump;
}

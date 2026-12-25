import * as THREE from 'three';
import { heart, type Kit, type Paint, type Surface, type Triple } from '../kit';

/** A rattan egg chair that sways on its stand, with a soft cushion, a small pillow and a macrame fringe. */
export function eggChair(kit: Kit): void {
  const plum = '#6b4a6a', gold = '#d9b062', cane = '#d09f62', top = 1.44;
  kit.lathe(plum, [[0, 0], [0.3, 0], [0.305, 0.01], [0.3, 0.022], [0.06, 0.034], [0, 0.034]], [0, 0, -0.04], { surface: 'shiny', sides: 36 });
  kit.tube(plum, [[0, 0.02, -0.29], [0, 0.4, -0.325], [0, 0.9, -0.325], [0, 1.28, -0.27], [0, 1.45, -0.12], [0, top + 0.02, 0.04]], 0.019, { surface: 'shiny', steps: 36 });

  const egg = kit.part([0, top, 0.04]);
  kit.moves(clock => egg.group.rotation.set(Math.sin(clock * 0.9) * 0.018, Math.sin(clock * 0.5) * 0.07, Math.sin(clock * 0.7) * 0.022));
  // The cage: up goes from its bottom to its top, and round from one side of the opening to the other behind the back.
  const cage = (up: number, round: number, scale = 1) => {
    const r = 0.29 * Math.sin(Math.PI * up ** 0.82) ** 0.66, open = Math.acos(Math.min(1, (0.25 - 0.13 * up) / Math.max(r, 0.001)));
    const angle = open + round * (Math.PI - open) * 2;
    return [Math.sin(angle) * r * 1.2 * scale, up * 0.96 - 1.2, Math.cos(angle) * r * scale];
  };
  const line = (length: number, at: (t: number) => Triple) => Array.from({ length }, (_, i) => at(i / (length - 1)));
  for (let i = 1; i < 13; i += 1) wire(egg, cane, line(14, t => cage(0.02 + t * 0.96, i / 13)), 0.0055);
  for (let i = 1; i < 12; i += 1) wire(egg, i < 5 ? '#b98247' : cane, line(22, t => cage(i / 12, t)), i < 5 ? 0.0085 : 0.006);
  const [low, high] = [0.178, 0.882]; // where the opening begins and ends
  const rim = (turn: number, scale?: number) => cage((low + high - (high - low) * Math.cos(turn)) / 2, turn < Math.PI ? 1 : 0, scale);
  egg.tube('#b07a42', line(37, t => rim(t * Math.PI * 2)).slice(1), 0.014, { closed: true, steps: 54 });
  for (let i = 0; i < 14; i += 1) {
    const [x, y, z] = rim(((i + 0.5) * Math.PI) / 7, 1.03);
    egg.ball('#ffe3a0', 0.0135, [x, y, z + 0.013], { surface: 'glow', detail: 6 });
  }
  for (const [from, to] of [[0.02, low], [high, 0.98]] as const) wire(egg, '#b07a42', line(6, t => cage(from + (to - from) * t, 0)), 0.01);
  egg.ball('#b07a42', 0.04, [0, -0.245, 0], { scale: [1, 0.6, 1], detail: 10 });
  egg.rod(gold, 0.007, 0.24, [0, -0.12, 0], { surface: 'shiny', sides: 8 });
  hoop(egg, gold, 0.022, 0.006, [0, -0.005, 0], [0, 0, 0], 'shiny');

  egg.ball(['#efe0cc', '#fffaf0'], 0.25, [0, -0.93, 0], { scale: [1.08, 0.42, 0.92] });
  egg.ball(['#efe0cc', '#fffaf0'], 0.24, [0, -0.7, -0.14], { scale: [1.05, 1.02, 0.42], turn: [-0.14, 0, 0] });
  pillow(egg, ['#b95f49', '#d98468'], [0.22, 0.19, 0.1], [0.04, -0.765, 0.03], [-0.3, -0.2, -0.14]);
  for (let i = 0; i < 30; i += 1) {
    const [x, y, z] = cage(2 / 12, i / 30), long = 0.075 + 0.045 * Math.abs(Math.sin((i * Math.PI) / 5));
    egg.rod('#fff4e2', 0.006, long, [x * 1.06, y - long / 2, z * 1.06], { top: 0.005, sides: 5, open: true });
  }
}

/** A tall arched mirror in a gold frame with dried flowers over one shoulder; its back is a wooden board. */
export function floorMirror(kit: Kit): void {
  const gold = '#d9b062', wood = '#c08d5e';
  const mirror = kit.part([0, 0.021, 0.11], [-0.12, 0, 0]);
  const arch = (wide: number, tall: number) => new THREE.Shape().moveTo(-wide, 0).lineTo(wide, 0).lineTo(wide, tall - wide).absarc(0, tall - wide, wide, 0, Math.PI).lineTo(-wide, 0);
  const edge = arch(0.27, 1.46).getSpacedPoints(60).slice(0, -1);
  mirror.flat(wood, arch(0.262, 1.45), 0.022, [0, 0.005, -0.012]);
  mirror.flat('#cfe3f0', arch(0.25, 1.43), 0.006, [0, 0.015, 0.003], { round: 0.001 });
  mirror.picture([0.5, 1.43], [0, 0.73, 0.0085], drawMirror, { pixels: 300, clear: true });
  wire(mirror, gold, edge.map(({ x, y }) => [x, y, 0]), 0.018, { closed: true, steps: 110, sides: 8, surface: 'shiny' });
  for (const y of [0.22, 0.98]) mirror.box('#a87748', [0.44, 0.07, 0.016], [0, y, -0.03], { round: 0.006 });
  mirror.flat('#c56b7d', heart(0.13), 0.014, [0, 1.17, -0.03]);
  kit.box('#a87748', [0.07, 1.0, 0.018], [0, 0.495, -0.137], { turn: [0.17, 0, 0], round: 0.007 });

  const shoulder = (t: number) => [Math.cos(t) * 0.27, 1.19 + Math.sin(t) * 0.27, 0.012];
  for (let i = 0; i < 16; i += 1) {
    const t = 1.15 + i * 0.125, [x, y, z] = t < Math.PI ? shoulder(t) : [-0.27, 1.19 - (t - Math.PI) * 0.27, 0.012], side = i % 2 ? 1 : -1;
    mirror.ball(i % 3 ? '#8fa888' : '#b5bf94', 0.034, [x + Math.cos(t) * side * 0.03, y + Math.sin(t) * side * 0.03, z + Math.sin(i * 2) * 0.012], { scale: [1.25, 0.5, 0.35], turn: [0, 0, t + side * 0.7], detail: 8 });
  }
  for (const [i, t] of [1.5, 1.86, 2.22, 2.6, 2.98].entries()) {
    const [x, y, z] = shoulder(t), size = [0.03, 0.042, 0.055, 0.044, 0.032][i];
    blossom(mirror, ['#eab54d', '#d98f9c', '#c9674f', '#f3dcc0', '#b48ac0'][i], ['#a9702c', '#8c4a5e', '#7a3a30', '#c99a5c', '#6f4a80'][i], size, [x, y, z + 0.012]);
  }
}

function drawMirror(c: CanvasRenderingContext2D, w: number, h: number) {
  c.beginPath();
  c.moveTo(0, h);
  c.lineTo(0, w / 2);
  c.arc(w / 2, w / 2, w / 2, Math.PI, 0);
  c.lineTo(w, h);
  c.clip();
  const air = c.createLinearGradient(0, 0, w, h);
  for (const [at, color] of [[0, '#e4f1fa'], [0.5, '#c3dced'], [1, '#d9d3ee']] as const) air.addColorStop(at, color);
  c.fillStyle = air;
  c.fillRect(0, 0, w, h);
  c.fillStyle = '#ffffff';
  for (const [y, thick, strength] of [[0.62, 0.15, 0.6], [0.8, 0.04, 0.6], [1.12, 0.07, 0.4]] as const) {
    c.globalAlpha = strength;
    c.beginPath();
    c.moveTo(0, h * y);
    c.lineTo(w, h * y - w * 1.1);
    c.lineTo(w, h * (y + thick) - w * 1.1);
    c.lineTo(0, h * (y + thick));
    c.fill();
  }
}

/** A make-up table with a round lit mirror, two drawers and a velvet stool. */
export function vanityTable(kit: Kit): void {
  const cream = ['#f0e0d0', '#fff6ea'], gold = '#d9b062', plum = ['#7d4468', '#a8658e'];
  for (const x of [-0.34, 0.34]) for (const z of [-0.31, -0.06]) {
    kit.rod(cream, 0.0135, 0.345, [x, 0.2165, z], { top: 0.022, sides: 12 });
    kit.rod(gold, 0.011, 0.045, [x, 0.0225, z], { top: 0.0145, sides: 12, surface: 'shiny' });
  }
  kit.box(cream, [0.74, 0.13, 0.31], [0, 0.445, -0.185], { round: 0.02 });
  kit.box('#fff9f0', [0.79, 0.028, 0.35], [0, 0.522, -0.183], { round: 0.013 });
  for (const x of [-0.182, 0.182]) {
    kit.box('#e3b6bf', [0.335, 0.092, 0.016], [x, 0.445, -0.03], { round: 0.007 });
    kit.ball(gold, 0.015, [x, 0.445, -0.01], { surface: 'shiny', detail: 12 });
  }

  const [y, z] = [0.83, -0.27];
  kit.rod(gold, 0.075, 0.014, [0, 0.543, z], { surface: 'shiny', sides: 28 });
  kit.rod(gold, 0.013, 0.08, [0, 0.58, z], { surface: 'shiny', sides: 12 });
  kit.rod('#f3dfd2', 0.226, 0.03, [0, y, z], { turn: [Math.PI / 2, 0, 0], sides: 48 });
  kit.ring(gold, 0.226, 0.017, [0, y, z], { surface: 'shiny' });
  kit.picture([0.37, 0.37], [0, y, z + 0.0175], drawRoundMirror, { clear: true });
  for (let i = 0; i < 12; i += 1) kit.ball('#fff0c2', 0.0165, [Math.sin((i * Math.PI) / 6) * 0.206, y + Math.cos((i * Math.PI) / 6) * 0.206, z + 0.022], { surface: 'glow', detail: 8 });
  kit.flat('#c56b7d', heart(0.15), 0.014, [0, y, z - 0.022]);
  for (const side of [-1, 1]) {
    kit.flat('#c56b7d', heart(0.06), 0.008, [side * 0.18, 0.445, -0.343]);
    for (const x of [0.1, 0.13, 0.23, 0.26]) kit.ball('#e3b6bf', 0.009, [side * x, 0.445, -0.34], { detail: 6 });
  }

  perfume(kit);
  kit.lathe(['#8f7cc4', '#b7a6e2'], [[0, 0], [0.03, 0], [0.036, 0.07], [0.031, 0.07], [0.027, 0.01]], [0.29, 0.536, -0.2], { sides: 18 });
  for (const [i, color] of ['#e79aa8', '#5f3a4c', '#eab54d', '#c9674f'].entries()) {
    const turn = i * 1.7, lean = 0.2, x = 0.29 + Math.sin(turn) * 0.012, deep = -0.2 + Math.cos(turn) * 0.012, tip = [x + Math.sin(turn) * lean * 0.12, 0.65 + i * 0.006, deep + Math.cos(turn) * lean * 0.12];
    wire(kit, '#c08d5e', [[x, 0.55, deep], tip], 0.0045);
    kit.ball(color, 0.017, [tip[0], tip[1] + 0.014, tip[2]], { scale: [1, 1.5, 1], detail: 10 });
  }
  kit.rod(gold, 0.012, 0.028, [0.19, 0.55, -0.1], { surface: 'shiny', sides: 14 });
  kit.rod('#c23a55', 0.0085, 0.028, [0.19, 0.576, -0.1], { top: 0.006, sides: 12 });

  kit.lathe(plum, [[0, 0.27], [0.155, 0.27], [0.172, 0.285], [0.176, 0.31], [0.168, 0.338], [0.13, 0.356], [0, 0.362]], [0, 0, 0.17], { sides: 32 });
  kit.ring(gold, 0.166, 0.009, [0, 0.268, 0.17], { turn: [Math.PI / 2, 0, 0], surface: 'shiny' });
  kit.ball('#6b3757', 0.012, [0, 0.362, 0.17], { detail: 10 });
  for (let i = 0; i < 4; i += 1) {
    const turn = Math.PI / 4 + (i * Math.PI) / 2, [sin, cos] = [Math.sin(turn), Math.cos(turn)];
    wire(kit, gold, [[sin * 0.12, 0.27, 0.17 + cos * 0.12], [sin * 0.155, 0.009, 0.17 + cos * 0.155]], 0.009, { sides: 8, surface: 'shiny' });
  }
}

function perfume(kit: Kit): void {
  kit.ball(['#d77f95', '#f3b9bd'], 0.045, [-0.27, 0.574, -0.17], { scale: [1, 0.88, 0.7], surface: 'shiny' });
  kit.rod('#d9b062', 0.012, 0.022, [-0.27, 0.622, -0.17], { surface: 'shiny', sides: 12 });
  kit.ball('#d9b062', 0.017, [-0.27, 0.643, -0.17], { surface: 'shiny', detail: 12 });
  kit.box(['#6fa79f', '#a9d3c8'], [0.05, 0.07, 0.03], [-0.17, 0.571, -0.2], { round: 0.012, surface: 'shiny' });
  kit.rod('#fff6ea', 0.013, 0.026, [-0.17, 0.618, -0.2], { sides: 12 });
}

function drawRoundMirror(c: CanvasRenderingContext2D, w: number) {
  c.arc(w / 2, w / 2, w / 2, 0, Math.PI * 2);
  c.clip();
  const air = c.createLinearGradient(0, 0, w, w);
  for (const [at, color] of [[0, '#eaf5fc'], [0.6, '#c3dced'], [1, '#d9d3ee']] as const) air.addColorStop(at, color);
  c.fillStyle = air;
  c.fillRect(0, 0, w, w);
  c.strokeStyle = '#ffffffb0';
  for (const [x, thick] of [[0.75, 0.13], [1.02, 0.04]] as const) {
    c.lineWidth = w * thick;
    c.beginPath();
    c.moveTo(0, w * x);
    c.lineTo(w * x, 0);
    c.stroke();
  }
}

// A thin wire through many points, lighter than kit.tube: fewer sides and open ends.
function wire(kit: Kit, color: Paint, points: readonly Triple[], radius: number, { closed = false, steps = points.length, sides = 5, surface }: { closed?: boolean; steps?: number; sides?: number; surface?: Surface } = {}) {
  const curve = new THREE.CatmullRomCurve3(points.map(([x, y, z]) => new THREE.Vector3(x, y, z)), closed);
  kit.add(() => new THREE.TubeGeometry(curve, steps, radius, sides, closed), color, [0, 0, 0], { surface });
}

// A ring that faces +z, lighter than kit.ring.
function hoop(kit: Kit, color: Paint, radius: number, thick: number, at: Triple, turn?: Triple, surface?: Surface) {
  kit.add(() => new THREE.TorusGeometry(radius, thick, 4, 16), color, at, { turn, surface });
}

// A stuffed pillow with pointed corners and a button on both sides.
function pillow(kit: Kit, color: Paint, [w, h, d]: Triple, at: Triple, turn: Triple) {
  for (const back of [0, Math.PI]) {
    const geometry = new THREE.PlaneGeometry(2, 2, 8, 8), { position } = geometry.attributes;
    for (let i = 0; i < position.count; i += 1) {
      const x = position.getX(i), y = position.getY(i), full = ((1 - x * x) * (1 - y * y)) ** 0.34 * (1 - 0.3 * Math.exp(-(x * x + y * y) * 18));
      position.setXYZ(i, (x * w * (1 - 0.07 * (1 - y * y))) / 2, (y * h * (1 - 0.07 * (1 - x * x))) / 2, (full * d) / 2);
    }
    geometry.computeVertexNormals();
    kit.add(() => geometry.rotateY(back), color, at, { turn });
    kit.add(() => new THREE.SphereGeometry(0.011, 8, 6).translate(0, 0, d * 0.35).rotateY(back), '#eab54d', at, { turn });
  }
}

// A dried flower that looks along z.
function blossom(kit: Kit, petal: Paint, middle: Paint, size: number, [x, y, z]: Triple) {
  for (let i = 0; i < 6; i += 1) {
    const turn = (i * Math.PI) / 3 + size * 20;
    kit.ball(petal, size * 0.52, [x + Math.cos(turn) * size * 0.55, y + Math.sin(turn) * size * 0.55, z], { scale: [1, 0.72, 0.5], turn: [0, 0, turn], detail: 8 });
  }
  kit.ball(middle, size * 0.36, [x, y, z + size * 0.12], { detail: 8 });
}

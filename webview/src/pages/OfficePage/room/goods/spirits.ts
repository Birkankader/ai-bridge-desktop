import type { Kit, Triple } from '../kit';
import { wrapped } from './treats';

/** The office's drinks that are not for sale: the office's admin gives them. Small bottles. */

const TURN = Math.PI * 2, FACE_UP = [-Math.PI / 2, 0, 0];

/** A small bottle of rakı with a glass of it, white from the water, on ice, and the glass of water beside it. */
export function raki(kit: Kit): void {
  const bottle = [-0.036, 0, -0.026];
  // One looks through the glass at the rakı in it, which is as clear as water.
  kit.lathe('#cfe6ee', [[0, 0.001], [0.026, 0.001], [0.03, 0.005], [0.03, 0.088], [0.027, 0.101], [0.014, 0.118], [0.0118, 0.126], [0.0118, 0.146]], bottle, { surface: 'glass', sides: 32 });
  kit.lathe('#e4f4fa', [[0, 0.005], [0.0265, 0.005], [0.0265, 0.088], [0.0235, 0.1], [0.011, 0.116], [0, 0.116]], bottle, { surface: 'clear', sides: 28 });
  kit.lathe(['#b4c4cc', '#dcebf1'], [[0, 0.001], [0.026, 0.001], [0.03, 0.005], [0.0295, 0.008]], bottle, { surface: 'shiny', sides: 32 });
  kit.lathe(['#1f4f8f', '#3f7cc4'], [[0.0136, 0.14], [0.0136, 0.16], [0.0125, 0.1625], [0, 0.1625]], bottle, { surface: 'shiny', sides: 24 });
  kit.ring('#e3c069', 0.0137, 0.0011, [bottle[0], 0.1415, bottle[2]], { turn: FACE_UP, surface: 'shiny' });
  wrapped(kit, 0.0304, 0.052, [bottle[0], 0.047, bottle[2]], drawRakiLabel);

  const glass = [0.03, 0, 0.026], water = [0.05, 0, -0.03];
  tumbler(kit, glass, 0.0185, 0.088);
  kit.lathe(['#dfe6ea', '#fbfdfd'], [[0, 0.005], [0.0165, 0.005], [0.0172, 0.066], [0, 0.066]], glass, { surface: 'shiny', sides: 24 });
  for (const [x, z, turn] of [[-0.005, 0.003, 0.4], [0.006, -0.004, 1.1]] as const) {
    kit.box('#e9f7fc', [0.0115, 0.0115, 0.0115], [glass[0] + x, 0.068, glass[2] + z], { turn: [0.25, turn, 0.2], round: 0.002, surface: 'shiny' });
  }
  tumbler(kit, water, 0.0185, 0.07);
  kit.lathe('#bfe3f2', [[0, 0.005], [0.0165, 0.005], [0.017, 0.05], [0, 0.05]], water, { surface: 'glass', sides: 24 });
}

/** A small bottle of red wine with a poured glass and its cork. */
export function wine(kit: Kit): void {
  const bottle = [-0.036, 0, -0.022];
  kit.lathe(['#122a1b', '#2b5336'], [[0, 0.001], [0.025, 0.001], [0.029, 0.005], [0.029, 0.094], [0.026, 0.108], [0.0135, 0.124], [0.0112, 0.134], [0.0112, 0.17], [0, 0.17]], bottle, { surface: 'shiny', sides: 32 });
  kit.lathe(['#6d1426', '#a3283f'], [[0.0118, 0.136], [0.0122, 0.168], [0.0132, 0.169], [0.0132, 0.174], [0.0118, 0.176], [0, 0.176]], bottle, { surface: 'shiny', sides: 24 });
  kit.ring('#e3c069', 0.0121, 0.0009, [bottle[0], 0.138, bottle[2]], { turn: FACE_UP, surface: 'shiny' });
  wrapped(kit, 0.0293, 0.05, [bottle[0], 0.05, bottle[2]], drawWineLabel);

  const glass = [0.04, 0, 0.012];
  kit.lathe('#eef5f7', [[0, 0.0015], [0.024, 0.0015], [0.0245, 0.003], [0.006, 0.0055], [0.0024, 0.012], [0.0024, 0.046], [0.006, 0.051]], glass, { surface: 'glass', sides: 28 });
  // The stem is thin: a core of its own keeps it seen from across the room.
  kit.rod('#d5e2e6', 0.0014, 0.042, [glass[0], 0.026, glass[2]], { sides: 8, surface: 'shiny' });
  kit.lathe('#eef5f7', [[0.004, 0.05], [0.02, 0.058], [0.0275, 0.074], [0.0275, 0.088], [0.0225, 0.112]], glass, { surface: 'glass', sides: 28 });
  kit.ring('#f4fafb', 0.0225, 0.0007, [glass[0], 0.112, glass[2]], { turn: FACE_UP, surface: 'shiny' });
  kit.lathe(['#4d0a18', '#8c1a30'], [[0, 0.0515], [0.0185, 0.0592], [0.026, 0.0745], [0.0262, 0.082], [0, 0.082]], glass, { surface: 'shiny', sides: 28 });

  kit.rod(['#c79a66', '#dcb582'], 0.0062, 0.021, [0.004, 0.0063, 0.052], { turn: [Math.PI / 2, 0, 0.7], sides: 14 });
}

/** A small bottle of beer and a Viking's drinking horn full of it, on a wooden stand. */
export function vikingBeer(kit: Kit): void {
  const bottle = [-0.044, 0, -0.018];
  kit.lathe(['#4a2509', '#9a5a1c'], [[0, 0.001], [0.022, 0.001], [0.0255, 0.005], [0.0255, 0.078], [0.022, 0.094], [0.0125, 0.114], [0.0108, 0.124], [0.0108, 0.142], [0, 0.142]], bottle, { surface: 'shiny', sides: 32 });
  kit.lathe(['#b98a2c', '#f0cf74'], [[0.0128, 0.139], [0.0122, 0.146], [0.0095, 0.1485], [0, 0.1485]], bottle, { surface: 'shiny', sides: 21 });
  wrapped(kit, 0.0258, 0.046, [bottle[0], 0.043, bottle[2]], drawBeerLabel);

  const horn = kit.part([0.008, 0, 0.004], [0, -0.35, 0]);
  const brass = ['#a9782a', '#f0cb6c'], wood = ['#4b2f1c', '#7d5433'], iron = '#4a4640';
  horn.box(wood, [0.076, 0.01, 0.042], [0.024, 0.0055, 0], { round: 0.004 });
  // Pale at the brim and dark towards its tip, which turns up again.
  horn.tube(['#4a3321', '#ecd9b0'], [[0, 0.112, 0], [0, 0.092, 0], [0.005, 0.066, 0], [0.02, 0.043, 0], [0.043, 0.036, 0], [0.062, 0.046, 0], [0.07, 0.062, 0]], 0.0235, { top: 0.003, surface: 'shiny', steps: 48 });
  horn.ball(brass, 0.0046, [0.0705, 0.064, 0], { surface: 'shiny' });
  // The stand: one hoop under the belly of the horn, one further along.
  horn.rod(iron, 0.002, 0.038, [-0.007, 0.028, 0], { surface: 'shiny', sides: 10 });
  horn.ring(iron, 0.0194, 0.0017, [0.009, 0.0575, 0], { turn: [Math.PI / 2, 0.58, 0], surface: 'shiny' });
  horn.rod(iron, 0.002, 0.02, [0.044, 0.019, 0], { surface: 'shiny', sides: 10 });
  horn.ring(iron, 0.0105, 0.0015, [0.044, 0.0365, 0], { turn: [0, Math.PI / 2, 0], surface: 'shiny' });

  horn.lathe(brass, [[0.0238, 0.096], [0.0252, 0.097], [0.0256, 0.113], [0.0266, 0.1145], [0.0256, 0.116], [0.0225, 0.116]], [0, 0, 0], { surface: 'shiny', sides: 32 });
  for (let i = 0; i < 10; i += 1) {
    const turn = i / 10 * TURN;
    horn.ball('#fff0b8', 0.0017, [Math.sin(turn) * 0.0258, 0.105, Math.cos(turn) * 0.0258], { surface: 'shiny', detail: 8 });
  }
  // The head of foam stands over the brim, and a little of it runs down.
  horn.ball(['#f3e3bd', '#fffaf0'], 0.0244, [0, 0.114, 0], { scale: [1, 1.02, 1] });
  for (const [x, y, z, r] of [[0.011, 0.128, 0.009, 0.0115], [-0.011, 0.127, 0.008, 0.012], [0.001, 0.129, -0.011, 0.0125], [0.002, 0.134, 0.002, 0.01]] as const) {
    horn.ball('#fffaf0', r, [x, y, z], { detail: 12 });
  }
  horn.capsule('#fff6e4', 0.0042, 0.013, [-0.008, 0.109, 0.0248]);
  horn.capsule('#fff6e4', 0.0034, 0.006, [0.005, 0.113, 0.0256]);
}

/** A straight glass, a little wider at its brim, with a thick foot. */
function tumbler(kit: Kit, at: Triple, radius: number, height: number): void {
  kit.lathe('#eef7fa', [[0, 0.001], [radius * 0.95, 0.001], [radius * 0.95, 0.005], [0, 0.005]], at, { surface: 'glass', sides: 24 });
  kit.lathe('#eef7fa', [[radius * 0.95, 0.001], [radius * 1.05, height]], at, { surface: 'glass', sides: 24 });
  kit.ring('#f4fafb', radius * 1.05, 0.0007, [at[0], height, at[2]], { turn: FACE_UP, surface: 'shiny' });
}

/** The words of a label on the front and, over the seam, again on the back. */
function twice(w: number, write: (x: number) => void): void {
  for (const x of [0, w / 2, w]) write(x);
}

/** White with blue bands and the name between them. */
function drawRakiLabel(c: CanvasRenderingContext2D, w: number, h: number): void {
  c.fillStyle = '#fbfaf5';
  c.fillRect(0, 0, w, h);
  c.fillStyle = '#2a63a8';
  c.fillRect(0, 0, w, h * 0.13);
  c.fillRect(0, h * 0.87, w, h * 0.13);
  c.fillStyle = '#d9b350';
  c.fillRect(0, h * 0.15, w, h * 0.03);
  c.fillRect(0, h * 0.82, w, h * 0.03);
  c.textAlign = 'center';
  c.textBaseline = 'middle';
  twice(w, x => {
    c.fillStyle = '#1f4f8f';
    c.font = `italic 700 ${h * 0.18}px Georgia, serif`;
    c.fillText('Küçük', x, h * 0.275);
    c.font = `900 ${h * 0.29}px Georgia, serif`;
    c.fillText('Efe', x, h * 0.555);
    c.font = `700 ${h * 0.1}px Georgia, serif`;
    c.fillText('RAKI · 35 cl', x, h * 0.755);
  });
}

/** Dark green with a round shield over the word. */
function drawBeerLabel(c: CanvasRenderingContext2D, w: number, h: number): void {
  c.fillStyle = '#1d4634';
  c.fillRect(0, 0, w, h);
  c.fillStyle = '#e2bd5c';
  c.fillRect(0, h * 0.04, w, h * 0.03);
  c.fillRect(0, h * 0.93, w, h * 0.03);
  c.textAlign = 'center';
  c.textBaseline = 'middle';
  const r = h * 0.17, y = h * 0.29;
  twice(w, x => {
    for (let i = 0; i < 4; i += 1) {
      c.fillStyle = i % 2 === 0 ? '#b8332c' : '#f6ecd2';
      c.beginPath();
      c.moveTo(x, y);
      c.arc(x, y, r, i * TURN / 4, (i + 1) * TURN / 4);
      c.fill();
    }
    c.strokeStyle = '#e2bd5c';
    c.lineWidth = h * 0.03;
    c.beginPath();
    c.arc(x, y, r, 0, TURN);
    c.stroke();
    c.fillStyle = '#e2bd5c';
    c.beginPath();
    c.arc(x, y, r * 0.3, 0, TURN);
    c.fill();
    c.font = `900 ${h * 0.25}px Georgia, serif`;
    c.fillText('Bira', x, h * 0.64);
    c.font = `600 ${h * 0.11}px Georgia, serif`;
    c.fillText('33 cl', x, h * 0.835);
  });
}

/** Cream paper with a bunch of grapes over the word. */
function drawWineLabel(c: CanvasRenderingContext2D, w: number, h: number): void {
  c.fillStyle = '#f6eedb';
  c.fillRect(0, 0, w, h);
  c.fillStyle = '#7d1b31';
  c.fillRect(0, h * 0.05, w, h * 0.03);
  c.fillRect(0, h * 0.92, w, h * 0.03);
  c.textAlign = 'center';
  c.textBaseline = 'middle';
  twice(w, x => {
    const r = h * 0.062;
    c.fillStyle = '#7d1b31';
    for (const [row, count] of [3, 2, 1].entries()) for (let i = 0; i < count; i += 1) {
      c.beginPath();
      c.arc(x + (i - (count - 1) / 2) * r * 2.05, h * 0.23 + row * r * 1.75, r, 0, TURN);
      c.fill();
    }
    c.font = `italic 700 ${h * 0.26}px Georgia, serif`;
    c.fillText('Şarap', x, h * 0.64);
    c.font = `600 ${h * 0.11}px Georgia, serif`;
    c.fillText('18,7 cl', x, h * 0.83);
  });
}

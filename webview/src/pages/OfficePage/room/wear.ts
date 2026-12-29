import * as THREE from 'three';
import { coatOf } from './itemColors';
import type { Geometries, Materials } from './materials';
import { addSkirt, denim, dots, flowers, leopard, onCloth, sequins, shaded, tartan, type Pattern, type Skirt, type SkirtSpec } from './skirts';
import { TROUSERS } from './trousers';

/**
 * What a figure wears from the office's shop (`"area": "wear"`): a top over the body, or a dress in its
 * place, trousers or a skirt, a scarf round the neck and a hat. Each is drawn with the room's own shapes and a small picture of its pattern on
 * the body; the club kits are their colours and stripes only, with no badge or name. `top.santa` and
 * `hat.santa` are sold nowhere: the New Year theme puts the hat on everyone and the suit on the
 * office's visitor.
 */

export type WearSlot = 'top' | 'trousers' | 'skirt' | 'scarf' | 'hat';

export const WEAR_SLOTS: readonly WearSlot[] = ['top', 'trousers', 'skirt', 'scarf', 'hat'];

/** Per slot, the id of what is worn. */
export type Wear = Partial<Record<WearSlot, string>>;

/** The New Year's hat and suit, which no shop sells. */
export const SANTA_HAT = 'hat.santa';
export const SANTA_SUIT = 'top.santa';

interface TopSpec {
  /** The colour of the sleeves, the same on both arms or per arm; null for bare arms. */
  sleeve: string | { left: string; right: string } | null;
  /** Long sleeves cover the forearms too. */
  long: boolean;
  /** A little glossier, as leather is. */
  gloss?: boolean;
  /** What is built on the body besides the pattern. */
  extra?: 'collar' | 'hood' | 'bowtie' | 'fur' | 'pearls' | 'rollneck';
  /** The skirt of a dress, which goes on in place of a skirt of its own. */
  skirt?: SkirtSpec;
  /** The pattern, on a canvas `SIZE` square wrapped round the body (see {@link FRONT}); `skin` shows at the neck. */
  draw: (context: CanvasRenderingContext2D, skin: string) => void;
}

/** The pattern's canvas, square. */
const SIZE = 128;
/**
 * Where the pattern meets the body: the front of the body is at x = 32 of the canvas, the wearer's
 * left side at 64, the back at 96 and the right side at 0 and 128. The shoulders are at y = 47 and
 * the waist at y = 81; above 47 the canvas curves over the shoulders to the neck.
 */
const FRONT = 32;
const SHOULDERS = 47;

/** FNV-1a of a string, for patterns that look scattered but are the same on every computer. */
function seeded(text: string) {
  let state = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) state = Math.imul(state ^ text.charCodeAt(i), 0x01000193) >>> 0;
  return () => {
    state ^= state << 13; state >>>= 0;
    state ^= state >>> 17;
    state ^= state << 5; state >>>= 0;
    return state / 0x1_0000_0000;
  };
}

function fill(context: CanvasRenderingContext2D, color: string) {
  context.fillStyle = color;
  context.fillRect(0, 0, SIZE, SIZE);
}

/** Upright stripes all round the body, `width` pixels each, starting with `first` at the front. */
function stripes(context: CanvasRenderingContext2D, first: string, second: string, width: number) {
  for (let x = FRONT - width / 2 - SIZE; x < SIZE; x += width * 2) {
    context.fillStyle = first;
    context.fillRect(x, 0, width, SIZE);
    context.fillStyle = second;
    context.fillRect(x + width, 0, width, SIZE);
  }
}

/** A band round the neck, over the top of the shoulders. */
function neckBand(context: CanvasRenderingContext2D, color: string, to = 30) {
  context.fillStyle = color;
  context.fillRect(0, 0, SIZE, to);
}

/** The open front of a jacket: a shirt in a V from the collar down to `depth`. */
function openFront(context: CanvasRenderingContext2D, shirt: string, depth: number, half = 11) {
  context.fillStyle = shirt;
  context.beginPath();
  context.moveTo(FRONT - half, 30);
  context.lineTo(FRONT + half, 30);
  context.lineTo(FRONT, depth);
  context.closePath();
  context.fill();
}

/** Lapels: the two edges of the V, in `color`, `width` wide. */
function lapels(context: CanvasRenderingContext2D, color: string, depth: number, width: number, half = 11) {
  context.strokeStyle = color;
  context.lineWidth = width;
  context.beginPath();
  context.moveTo(FRONT - half - 1, 32);
  context.lineTo(FRONT, depth + 2);
  context.lineTo(FRONT + half + 1, 32);
  context.stroke();
}

function buttons(context: CanvasRenderingContext2D, color: string, from: number, to: number, every: number, radius = 1.6) {
  context.fillStyle = color;
  for (let y = from; y <= to; y += every) {
    context.beginPath();
    context.arc(FRONT, y, radius, 0, Math.PI * 2);
    context.fill();
  }
}

/** The cloth round the body, and from the neck to under the hips, in metres: a dress's bodice has its skirt's pattern. */
const ROUND = 1;
const TALL = 0.73;

/** A bodice in a skirt's pattern. */
function bodice(context: CanvasRenderingContext2D, pattern: Pattern) {
  onCloth(context, SIZE, ROUND, TALL, pattern);
}

/** Bare shoulders down to `to` with two straps over them, and the neckline dipping by `dip` in front. */
function bareShoulders(context: CanvasRenderingContext2D, skin: string, strap: string, to: number, dip: number) {
  context.fillStyle = skin;
  context.fillRect(0, 0, SIZE, to);
  context.beginPath();
  context.moveTo(FRONT - 14, to - 1);
  context.quadraticCurveTo(FRONT, to + dip * 2, FRONT + 14, to - 1);
  context.fill();
  context.fillStyle = strap;
  for (const middle of [FRONT, FRONT + SIZE / 2]) for (const side of [-1, 1]) context.fillRect(middle + side * 13 - 2.5, 0, 5, to + 1);
}

/** A round neckline: skin above it all round. */
function neckline(context: CanvasRenderingContext2D, skin: string, to: number) {
  context.fillStyle = skin;
  context.fillRect(0, 0, SIZE, to);
  context.beginPath();
  context.ellipse(FRONT, to, 13, 7, 0, 0, Math.PI * 2);
  context.fill();
}

function belt(context: CanvasRenderingContext2D, color: string, buckle?: string) {
  context.fillStyle = color;
  context.fillRect(0, 69, SIZE, 7);
  if (!buckle) return;
  context.fillStyle = buckle;
  context.fillRect(FRONT - 3.5, 68, 7, 8);
}

/** A tie from the collar down to `depth`: the knot and the blade. */
function tie(context: CanvasRenderingContext2D, color: string, depth: number) {
  context.fillStyle = color;
  context.fillRect(FRONT - 2, 31, 4, 5);
  context.beginPath();
  context.moveTo(FRONT - 1.6, 36);
  context.lineTo(FRONT + 1.6, 36);
  context.lineTo(FRONT + 3, depth - 4);
  context.lineTo(FRONT, depth);
  context.lineTo(FRONT - 3, depth - 4);
  context.closePath();
  context.fill();
}

/** The placket of a shirt or a polo, `width` wide from the collar down to `to`. */
function placket(context: CanvasRenderingContext2D, color: string, to: number, width = 5) {
  context.fillStyle = color;
  context.fillRect(FRONT - width / 2, 30, width, to - 30);
}

const LUMBERJACK = tartan('#b3352f', '#1f1d20', '#e8c9a0');
const SUMMER = flowers('#fdf1dc', ['#e8708e', '#f29a52', '#7f8fe0']);
const POLKA = dots('#c9293a', '#fff8f0');
const GOLDEN = sequins(['#c99a3a', '#e6c066', '#fbe7a6', '#a87a26', '#d9ad4c']);
const EMERALD = shaded('#17805f', '#0b4a3a');

const TOPS: Record<string, TopSpec> = {
  'top.dressshirt': {
    sleeve: '#a9c7ea',
    long: true,
    extra: 'collar',
    draw: c => {
      fill(c, '#a9c7ea');
      c.fillStyle = '#9dbbe0';
      c.fillRect(FRONT - 2, SHOULDERS - 10, 4, SIZE);
      buttons(c, '#f4f6fa', SHOULDERS, 100, 11, 1.4);
    },
  },
  'top.hoodie': {
    sleeve: '#7d8590',
    long: true,
    extra: 'hood',
    draw: c => {
      fill(c, '#7d8590');
      // The pocket, and the hood's two strings.
      c.fillStyle = '#6c737e';
      c.fillRect(FRONT - 14, 82, 28, 18);
      c.strokeStyle = '#eef0f3';
      c.lineWidth = 1.6;
      for (const x of [FRONT - 4, FRONT + 4]) {
        c.beginPath();
        c.moveTo(x, 36);
        c.lineTo(x, 60);
        c.stroke();
      }
    },
  },
  'top.hawaiian': {
    sleeve: '#26a69a',
    long: false,
    extra: 'collar',
    draw: c => {
      fill(c, '#26a69a');
      const random = seeded('hawaiian');
      const colors = ['#ff8fb1', '#ffd54a', '#fff6e8', '#ff7043'];
      for (let i = 0; i < 46; i += 1) {
        const x = random() * SIZE;
        const y = random() * SIZE;
        c.fillStyle = colors[i % colors.length];
        for (let petal = 0; petal < 5; petal += 1) {
          const a = (petal / 5) * Math.PI * 2;
          c.beginPath();
          c.arc(x + Math.cos(a) * 2.6, y + Math.sin(a) * 2.6, 2, 0, Math.PI * 2);
          c.fill();
        }
        c.fillStyle = '#5d4037';
        c.beginPath();
        c.arc(x, y, 1.2, 0, Math.PI * 2);
        c.fill();
      }
      c.fillStyle = '#1f8f84';
      c.fillRect(FRONT - 1.5, SHOULDERS - 8, 3, SIZE);
    },
  },
  'top.raincoat': {
    sleeve: '#f4c430',
    long: true,
    gloss: true,
    extra: 'hood',
    draw: c => {
      fill(c, '#f4c430');
      // The flap over the buttons, two pockets and a pale reflecting band round the body.
      c.fillStyle = '#e3b11f';
      c.fillRect(FRONT - 1, 34, 7, SIZE);
      c.fillStyle = '#eef1f2';
      c.fillRect(0, 76, SIZE, 5);
      for (const x of [FRONT - 19, FRONT + 9]) {
        c.fillStyle = '#e3b11f';
        c.fillRect(x, 88, 11, 12);
        c.fillStyle = '#c99a14';
        c.fillRect(x, 88, 11, 2.5);
      }
      buttons(c, '#5b4a1d', 42, 104, 12, 1.7);
    },
  },
  'top.xmassweater': {
    sleeve: '#c0272d',
    long: true,
    draw: c => {
      fill(c, '#c0272d');
      // White zigzags above and below a row of little green trees.
      c.strokeStyle = '#f7f3ea';
      c.lineWidth = 3;
      for (const y of [54, 98]) {
        c.beginPath();
        for (let x = 0; x <= SIZE; x += 8) c.lineTo(x, y + (x % 16 === 0 ? -3 : 3));
        c.stroke();
      }
      for (let x = 8; x < SIZE; x += 16) {
        c.fillStyle = '#2e7d32';
        c.beginPath();
        c.moveTo(x, 64);
        c.lineTo(x - 6, 86);
        c.lineTo(x + 6, 86);
        c.closePath();
        c.fill();
        c.fillStyle = '#f7f3ea';
        c.fillRect(x - 1, 86, 2, 4);
      }
      c.fillStyle = '#f7f3ea';
      for (let x = 0; x < SIZE; x += 8) c.fillRect(x + 3, 108, 2, 2);
      neckBand(c, '#f7f3ea', 26);
    },
  },
  'top.reindeer': {
    sleeve: '#1f5138',
    long: true,
    draw: c => {
      fill(c, '#1f5138');
      // Snow all round, a band of red and white at the hem, and a reindeer's face on the chest.
      const random = seeded('reindeer');
      c.fillStyle = '#e9f1ea';
      for (let i = 0; i < 60; i += 1) {
        const x = random() * SIZE;
        const y = 34 + random() * 64;
        if (Math.abs(x - FRONT) < 17 && y > 42 && y < 90) continue;
        c.fillRect(x, y, 1.6, 1.6);
      }
      c.fillStyle = '#c0272d';
      c.fillRect(0, 98, SIZE, 7);
      c.fillStyle = '#f7f3ea';
      for (let x = 0; x < SIZE; x += 8) c.fillRect(x, 100, 4, 3);
      c.strokeStyle = '#d9b27c';
      c.lineWidth = 2;
      for (const side of [-1, 1]) {
        c.beginPath();
        c.moveTo(FRONT + side * 4, 60);
        c.lineTo(FRONT + side * 11, 46);
        c.moveTo(FRONT + side * 7.5, 53);
        c.lineTo(FRONT + side * 13, 54);
        c.stroke();
        c.fillStyle = '#8a5a34';
        c.beginPath();
        c.ellipse(FRONT + side * 11, 64, 4.5, 2.2, side * 0.4, 0, Math.PI * 2);
        c.fill();
      }
      c.fillStyle = '#a06a3e';
      c.beginPath();
      c.ellipse(FRONT, 70, 8, 11, 0, 0, Math.PI * 2);
      c.fill();
      c.fillStyle = '#1a1411';
      for (const side of [-1, 1]) {
        c.beginPath();
        c.arc(FRONT + side * 3.4, 67, 1.4, 0, Math.PI * 2);
        c.fill();
      }
      c.fillStyle = '#e8262f';
      c.beginPath();
      c.arc(FRONT, 75, 3.4, 0, Math.PI * 2);
      c.fill();
      neckBand(c, '#c0272d', 27);
    },
  },
  'top.denim': {
    sleeve: '#4a719e',
    long: true,
    extra: 'collar',
    draw: c => {
      fill(c, '#4a719e');
      // Seams in orange thread, two chest pockets, copper buttons, and the T-shirt at the neck.
      openFront(c, '#f4f2ec', 56, 9);
      c.fillStyle = '#3f6390';
      c.fillRect(FRONT - 3, 56, 6, SIZE);
      c.fillRect(0, 101, SIZE, 6);
      c.strokeStyle = '#d39a55';
      c.lineWidth = 0.9;
      for (const x of [FRONT - 4, FRONT + 4, FRONT - 22, FRONT + 22, 82, 110]) {
        c.beginPath();
        c.moveTo(x, x === FRONT - 4 || x === FRONT + 4 ? 56 : SHOULDERS);
        c.lineTo(x, 101);
        c.stroke();
      }
      c.beginPath();
      c.moveTo(0, 54);
      c.lineTo(FRONT - 9, 54);
      c.moveTo(FRONT + 9, 54);
      c.lineTo(SIZE, 54);
      c.stroke();
      for (const x of [FRONT - 18, FRONT + 7]) {
        c.fillStyle = '#547dab';
        c.fillRect(x, 60, 11, 12);
        c.strokeRect(x, 60, 11, 12);
        c.beginPath();
        c.moveTo(x, 60);
        c.lineTo(x + 5.5, 65);
        c.lineTo(x + 11, 60);
        c.stroke();
      }
      buttons(c, '#c98544', 62, 98, 9, 1.5);
    },
  },
  'top.leather': {
    sleeve: '#2b211d',
    long: true,
    gloss: true,
    extra: 'collar',
    draw: c => {
      fill(c, '#2b211d');
      // A white T-shirt in the open front, and the zip on each side of it.
      c.fillStyle = '#f2f0eb';
      c.fillRect(FRONT - 6, 26, 12, SIZE);
      c.fillStyle = '#b8bcc4';
      c.fillRect(FRONT - 8, 34, 2, SIZE);
      c.fillRect(FRONT + 6, 34, 2, SIZE);
      c.fillStyle = '#3a2d27';
      c.fillRect(0, 104, SIZE, 6);
    },
  },
  'top.turkiye': {
    sleeve: '#d71f2b',
    long: false,
    draw: c => {
      fill(c, '#d71f2b');
      neckBand(c, '#ffffff', 28);
      // A white crescent and star on the left of the chest.
      const x = FRONT + 9;
      const y = 62;
      c.fillStyle = '#ffffff';
      c.beginPath();
      c.arc(x, y, 6, 0, Math.PI * 2);
      c.fill();
      c.fillStyle = '#d71f2b';
      c.beginPath();
      c.arc(x + 1.6, y, 4.8, 0, Math.PI * 2);
      c.fill();
      c.fillStyle = '#ffffff';
      c.beginPath();
      for (let i = 0; i < 10; i += 1) {
        const a = -Math.PI / 2 + (i / 10) * Math.PI * 2;
        const r = i % 2 === 0 ? 2.6 : 1.1;
        c.lineTo(x + 5.5 + Math.cos(a) * r, y + Math.sin(a) * r);
      }
      c.closePath();
      c.fill();
    },
  },
  'top.fenerbahce': {
    sleeve: '#f6d21e',
    long: false,
    draw: c => {
      stripes(c, '#f6d21e', '#14234b', 8);
      neckBand(c, '#14234b', 26);
    },
  },
  'top.galatasaray': {
    // Halves: the wearer's right side yellow, the left side red, each sleeve as its half.
    sleeve: { left: '#a90432', right: '#fdb913' },
    long: false,
    draw: c => {
      fill(c, '#fdb913');
      c.fillStyle = '#a90432';
      c.fillRect(FRONT, 0, 64, SIZE);
    },
  },
  'top.besiktas': {
    sleeve: '#151515',
    long: false,
    draw: c => {
      stripes(c, '#151515', '#f5f5f5', 8);
      neckBand(c, '#151515', 26);
    },
  },
  'top.suit': {
    sleeve: '#2f3a4f',
    long: true,
    draw: c => {
      fill(c, '#2f3a4f');
      openFront(c, '#f6f7f9', 76);
      // The blade of the tie widens down to the jacket's button.
      tie(c, '#b3262e', 76);
      lapels(c, '#263044', 76, 3);
      buttons(c, '#1c2333', 84, 96, 12, 1.8);
    },
  },
  'top.tuxedo': {
    sleeve: '#141518',
    long: true,
    extra: 'bowtie',
    draw: c => {
      fill(c, '#141518');
      openFront(c, '#fbfbfb', 80, 12);
      buttons(c, '#141518', 44, 74, 10, 1.3);
      // Satin lapels, a little brighter than the cloth.
      lapels(c, '#2c2e34', 80, 4, 12);
      buttons(c, '#2c2e34', 88, 88, 12, 2);
    },
  },
  'top.polo': {
    sleeve: '#1f4e6b',
    long: false,
    extra: 'collar',
    draw: c => {
      fill(c, '#1f4e6b');
      placket(c, '#1a4059', 56, 7);
      buttons(c, '#eef2f4', 39, 53, 7, 1.2);
      c.fillStyle = '#e8b04a';
      c.fillRect(0, 74, SIZE, 3);
      c.fillStyle = '#f4f1ea';
      c.fillRect(0, 77, SIZE, 6);
    },
  },
  'top.breton': {
    sleeve: '#f4f1ea',
    long: true,
    draw: c => {
      fill(c, '#f4f1ea');
      c.fillStyle = '#24365c';
      for (let y = 46; y < SIZE; y += 9) c.fillRect(0, y, SIZE, 3.6);
    },
  },
  'top.linen': {
    sleeve: '#e9e0cd',
    long: false,
    extra: 'collar',
    draw: c => {
      fill(c, '#e9e0cd');
      // Worn open at the neck, with a chest pocket; the weave shows a little.
      c.fillStyle = 'rgba(160, 140, 105, 0.16)';
      for (let y = 0; y < SIZE; y += 4) c.fillRect(0, y, SIZE, 1);
      placket(c, '#dccfb6', SIZE, 6);
      buttons(c, '#8b7350', 58, 106, 11, 1.4);
      c.fillStyle = '#dccfb6';
      c.fillRect(FRONT + 7, 56, 12, 13);
      c.fillStyle = '#cbbb9d';
      c.fillRect(FRONT + 7, 56, 12, 2.5);
    },
  },
  'top.lumberjack': {
    sleeve: '#a5302b',
    long: true,
    extra: 'collar',
    draw: c => {
      bodice(c, LUMBERJACK);
      placket(c, 'rgba(30, 22, 22, 0.45)', SIZE, 5);
      buttons(c, '#f0e6d6', 42, 106, 11, 1.4);
    },
  },
  'top.rollneck': {
    sleeve: '#2c3b35',
    long: true,
    extra: 'rollneck',
    draw: c => {
      fill(c, '#2c3b35');
      // Knitted in upright ribs, with a plain hem.
      c.fillStyle = '#25322d';
      for (let x = 2; x < SIZE; x += 6) c.fillRect(x, 34, 2, 66);
      c.fillStyle = '#33443d';
      c.fillRect(0, 100, SIZE, 8);
    },
  },
  'top.argyle': {
    // A sleeveless pullover over a shirt: the sleeves are the shirt's.
    sleeve: '#dbe6f3',
    long: true,
    extra: 'collar',
    draw: c => {
      fill(c, '#3f4f7a');
      for (let i = 0; i < 8; i += 1) {
        const x = i * 16;
        c.fillStyle = i % 2 === 0 ? '#c9a45c' : '#7d8db8';
        for (const y of [62, 92]) {
          c.beginPath();
          c.moveTo(x, y - 14);
          c.lineTo(x + 8, y);
          c.lineTo(x, y + 14);
          c.lineTo(x - 8, y);
          c.closePath();
          c.fill();
        }
      }
      openFront(c, '#dbe6f3', 58, 9);
      lapels(c, '#2f3c60', 58, 3, 9);
      c.fillStyle = '#2f3c60';
      c.fillRect(0, 105, SIZE, 6);
    },
  },
  'top.tracksuit': {
    sleeve: '#23407a',
    long: true,
    draw: c => {
      fill(c, '#23407a');
      neckBand(c, '#f4f5f7', 30);
      // White over the shoulders, a zip down the front and two stripes round the body.
      c.fillStyle = '#d9dde4';
      c.fillRect(FRONT - 1, 26, 2, SIZE);
      c.fillStyle = '#f4f5f7';
      c.fillRect(0, 58, SIZE, 4);
      c.fillRect(0, 65, SIZE, 2);
    },
  },
  'top.varsity': {
    sleeve: '#efe6d2',
    long: true,
    draw: c => {
      fill(c, '#7a2331');
      // The ribbed collar and hem with their two lines, press studs, and a letter for the office on the chest.
      neckBand(c, '#efe6d2', 32);
      c.fillStyle = '#7a2331';
      c.fillRect(0, 24, SIZE, 3);
      c.fillStyle = '#5f1a26';
      c.fillRect(FRONT - 1, 32, 2, SIZE);
      buttons(c, '#efe6d2', 44, 100, 11, 1.8);
      c.fillStyle = '#efe6d2';
      c.font = '700 17px Georgia, serif';
      c.textAlign = 'center';
      c.fillText('O', FRONT + 13, 68);
      c.fillRect(0, 104, SIZE, 3);
      c.fillRect(0, 109, SIZE, 3);
    },
  },
  'top.bomber': {
    sleeve: '#4e5a3b',
    long: true,
    gloss: true,
    draw: c => {
      fill(c, '#4e5a3b');
      openFront(c, '#f2f0eb', 48, 8);
      neckBand(c, '#39432b', 32);
      // The zip, its orange lining at the neck and the slanting pockets.
      lapels(c, '#d9742f', 46, 2.5, 8);
      c.fillStyle = '#b8bcc4';
      c.fillRect(FRONT - 1, 48, 2, SIZE);
      c.strokeStyle = '#39432b';
      c.lineWidth = 2.5;
      for (const side of [-1, 1]) {
        c.beginPath();
        c.moveTo(FRONT + side * 9, 78);
        c.lineTo(FRONT + side * 17, 92);
        c.stroke();
      }
      c.fillStyle = '#39432b';
      c.fillRect(0, 102, SIZE, 9);
    },
  },
  'top.peacoat': {
    sleeve: '#28304a',
    long: true,
    extra: 'collar',
    draw: c => {
      fill(c, '#28304a');
      openFront(c, '#cfd3da', 50, 9);
      lapels(c, '#1e253b', 52, 6, 10);
      // Double-breasted: two rows of gold buttons, and a pocket flap on each side.
      c.fillStyle = '#e0b04c';
      for (const x of [FRONT - 7, FRONT + 7]) for (const y of [62, 74, 86]) {
        c.beginPath();
        c.arc(x, y, 1.9, 0, Math.PI * 2);
        c.fill();
      }
      c.fillStyle = '#1e253b';
      for (const x of [FRONT - 23, FRONT + 13]) c.fillRect(x, 88, 10, 4);
    },
  },
  'top.waistcoat': {
    // Shirt sleeves under a waistcoat with a tie.
    sleeve: '#f4f5f7',
    long: true,
    extra: 'collar',
    draw: c => {
      fill(c, '#5b6270');
      c.fillStyle = '#4c525f';
      for (let x = 0; x < SIZE; x += 5) c.fillRect(x, 0, 1, SIZE);
      openFront(c, '#f4f5f7', 68, 12);
      tie(c, '#2f6b57', 68);
      lapels(c, '#454b57', 68, 2, 12);
      buttons(c, '#23262d', 74, 102, 9, 1.6);
      c.fillStyle = '#454b57';
      for (const x of [FRONT - 19, FRONT + 9]) c.fillRect(x, 86, 10, 2.5);
    },
  },
  'top.blazer': {
    sleeve: '#b48a5a',
    long: true,
    draw: c => {
      fill(c, '#b48a5a');
      // Over a black T-shirt, with a pocket square on the left.
      openFront(c, '#232326', 82, 13);
      lapels(c, '#9a7347', 82, 5, 13);
      buttons(c, '#5a3f25', 88, 98, 10, 1.9);
      c.fillStyle = '#9a7347';
      c.fillRect(FRONT + 13, 60, 9, 2.5);
      c.fillStyle = '#f7f3ea';
      c.beginPath();
      c.moveTo(FRONT + 14, 60);
      c.lineTo(FRONT + 17, 54);
      c.lineTo(FRONT + 21, 60);
      c.closePath();
      c.fill();
    },
  },
  'top.sundress': {
    sleeve: null,
    long: false,
    skirt: { color: '#fdf1dc', length: 0.4, flare: 0.29, pleats: { count: 10, depth: 0.045 }, shoes: '#d98a5a', draw: SUMMER },
    draw: (c, skin) => {
      bodice(c, SUMMER);
      bareShoulders(c, skin, '#fdf1dc', 46, 4);
      belt(c, '#e8708e');
    },
  },
  'top.polkadress': {
    sleeve: '#c9293a',
    long: false,
    skirt: { color: '#c9293a', length: 0.38, flare: 0.32, pleats: { count: 12, depth: 0.05 }, shoes: '#c9293a', draw: POLKA },
    draw: (c, skin) => {
      bodice(c, POLKA);
      neckline(c, skin, 34);
      belt(c, '#1f1f24', '#e2b43c');
    },
  },
  'top.blackdress': {
    sleeve: null,
    long: false,
    extra: 'pearls',
    skirt: { color: '#1b1b20', length: 0.27, flare: 0.215 },
    draw: (c, skin) => {
      fill(c, '#1b1b20');
      bareShoulders(c, skin, '#1b1b20', 42, 3);
    },
  },
  'top.sequindress': {
    sleeve: '#d9ad4c',
    long: true,
    gloss: true,
    skirt: { color: '#d9ad4c', length: 0.28, flare: 0.225, gloss: true, tights: '#26242b', shoes: '#c99a3a', draw: GOLDEN },
    draw: (c, skin) => {
      bodice(c, GOLDEN);
      neckline(c, skin, 34);
    },
  },
  'top.gown': {
    sleeve: null,
    long: false,
    gloss: true,
    skirt: { color: '#17805f', length: 0.77, flare: 0.31, pleats: { count: 9, depth: 0.05 }, gloss: true, shoes: '#d9b45a', draw: EMERALD },
    draw: (c, skin) => {
      fill(c, '#17805f');
      bareShoulders(c, skin, '#17805f', 46, 6);
      belt(c, '#d9b45a');
    },
  },
  [SANTA_SUIT]: {
    sleeve: '#c8202b',
    long: true,
    extra: 'fur',
    draw: c => {
      fill(c, '#c8202b');
      // White fur down the front and round the hem, a black belt with a gold buckle.
      c.fillStyle = '#f7f4ee';
      c.fillRect(FRONT - 5, 30, 10, SIZE);
      c.fillRect(0, 104, SIZE, SIZE);
      c.fillStyle = '#1d1d1f';
      c.fillRect(0, 86, SIZE, 9);
      c.strokeStyle = '#e2b43c';
      c.lineWidth = 2;
      c.strokeRect(FRONT - 6, 85, 12, 11);
    },
  },
};

const LEOPARD = coatOf('mousepad.leopard', 'brown');

/** The skirts, from the waist down; the legs under them are bare or in tights. */
const SKIRTS: Record<string, SkirtSpec> = {
  'skirt.denim': { color: '#4a719e', length: 0.28, flare: 0.225, shoes: '#f1efe9', draw: denim },
  'skirt.pleated': { color: '#f2a9bd', length: 0.3, flare: 0.28, pleats: { count: 18, depth: 0.06 }, shoes: '#f1efe9' },
  'skirt.plaid': { color: '#b3303a', length: 0.31, flare: 0.26, pleats: { count: 14, depth: 0.045 }, tights: '#2a2a33', draw: tartan('#b3303a', '#1f2f45', '#f3dc9c') },
  'skirt.tulle': { color: '#e9a8cf', length: 0.36, flare: 0.31, pleats: { count: 16, depth: 0.05 }, tiers: 3, shoes: '#e9a8cf', draw: shaded('#dc8fc0', '#fbe3f1') },
  'skirt.leopard': { color: LEOPARD.ground, length: 0.5, flare: 0.25, gloss: true, draw: leopard(LEOPARD.ground, LEOPARD.heart, LEOPARD.ring) },
  'skirt.leather': { color: '#2b211d', length: 0.27, flare: 0.205, gloss: true, tights: '#1d1c21' },
};

/** The scarves: their colours, as bands across the knot and down the ends. */
const SCARVES: Record<string, readonly string[]> = {
  'scarf.wool': ['#b83a32', '#e9dfcc'],
  'scarf.candycane': ['#d3222e', '#fffdf8'],
  'scarf.rainbow': ['#e23b3b', '#f08a2c', '#f5cf3a', '#46b05a', '#3b82d6', '#7a4fc0'],
  'scarf.turkiye': ['#d71f2b', '#d71f2b', '#ffffff'],
  'scarf.fenerbahce': ['#14234b', '#f6d21e'],
  'scarf.galatasaray': ['#fdb913', '#a90432'],
  'scarf.besiktas': ['#151515', '#f5f5f5'],
};

type HatShape = 'cap' | 'beret' | 'fedora' | 'cowboy' | 'tophat' | 'santa' | 'elf' | 'antlers' | 'chef' | 'graduation'
  | 'flatcap' | 'watchcap' | 'bucket' | 'captain';

const HATS: Record<string, { shape: HatShape; color: string; band?: string }> = {
  'hat.cap': { shape: 'cap', color: '#22365e' },
  'hat.elf': { shape: 'elf', color: '#2f8a48', band: '#c8202b' },
  'hat.antlers': { shape: 'antlers', color: '#8a5a34', band: '#c8202b' },
  'hat.chef': { shape: 'chef', color: '#fbfaf6', band: '#eeebe3' },
  'hat.beret': { shape: 'beret', color: '#7a1f2b' },
  'hat.flatcap': { shape: 'flatcap', color: '#6b6153' },
  'hat.watchcap': { shape: 'watchcap', color: '#c76b2f', band: '#b25d26' },
  'hat.bucket': { shape: 'bucket', color: '#c8b78f', band: '#a8966c' },
  'hat.captain': { shape: 'captain', color: '#f7f7f4', band: '#1c2742' },
  'hat.fedora': { shape: 'fedora', color: '#5b4a3c', band: '#2a211b' },
  'hat.graduation': { shape: 'graduation', color: '#1f222b', band: '#e2b43c' },
  'hat.cowboy': { shape: 'cowboy', color: '#b07a44', band: '#5d3b22' },
  'hat.tophat': { shape: 'tophat', color: '#141414', band: '#8a1c24' },
  [SANTA_HAT]: { shape: 'santa', color: '#c8202b' },
};

/** The hats of the shop made for the New Year: whoever wears one keeps it on instead of the Santa hat. */
const NEW_YEAR_HATS: readonly string[] = ['hat.elf', 'hat.antlers'];

/** The clothes at New Year: a Santa hat over them, unless the hat is one made for the New Year itself. */
export function newYearWear(wear: Wear | undefined): Wear {
  return wear?.hat && NEW_YEAR_HATS.includes(wear.hat) ? wear : { ...wear, hat: SANTA_HAT };
}

/** How much higher the name hangs over each hat. */
const HAT_ROOM: Record<HatShape, number> = {
  cap: 0.02, flatcap: 0.02, watchcap: 0.05, bucket: 0.06, captain: 0.06, beret: 0.02, fedora: 0.06, cowboy: 0.08, tophat: 0.2, santa: 0.12, elf: 0.24, antlers: 0.2, chef: 0.16, graduation: 0.05,
};

/** The slot of something this version can draw on a figure, or undefined. */
export function wearSlot(id: string): WearSlot | undefined {
  if (id in TOPS) return 'top';
  if (id in TROUSERS) return 'trousers';
  if (id in SKIRTS) return 'skirt';
  if (id in SCARVES) return 'scarf';
  if (id in HATS) return 'hat';
  return undefined;
}

/** Whether `slot` is a slot of the figure, not of the desk. */
export function isWearSlot(slot: string): slot is WearSlot {
  return (WEAR_SLOTS as readonly string[]).includes(slot);
}

/** What a person wears as it came: only what this version can draw, in its own slot; undefined for nothing. */
export function readWear(value: unknown): Wear | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
  const wear: Wear = {};
  for (const slot of WEAR_SLOTS) {
    const id = (value as Record<string, unknown>)[slot];
    if (typeof id === 'string' && wearSlot(id) === slot) wear[slot] = id;
  }
  return Object.keys(wear).length > 0 ? wear : undefined;
}

/** Whether `id` is a dress: a top with a skirt of its own. */
export function isDress(id: string | undefined): boolean {
  return id !== undefined && TOPS[id]?.skirt !== undefined;
}

/**
 * The clothes with `id` put on in `slot`: a dress, a skirt and trousers each take off the others, as the
 * office server does it (`covers` in its catalog).
 */
export function putOn(wear: Wear | undefined, slot: WearSlot, id: string): Wear {
  const next: Wear = { ...wear, [slot]: id };
  const legs = slot === 'trousers' || slot === 'skirt' || isDress(id);
  if (!legs) return next;
  if (slot !== 'trousers') delete next.trousers;
  if (slot !== 'skirt') delete next.skirt;
  if (slot !== 'top' && isDress(next.top)) delete next.top;
  return next;
}

/** The skirt a figure in these clothes wears, its dress's or one of its own. */
function skirtOf(wear: Wear): { id: string; spec: SkirtSpec } | null {
  const dress = wear.top ? TOPS[wear.top]?.skirt : undefined;
  if (wear.top && dress) return { id: wear.top, spec: dress };
  const spec = wear.skirt ? SKIRTS[wear.skirt] : undefined;
  return wear.skirt && spec ? { id: wear.skirt, spec } : null;
}

/** What a figure's legs wear under a skirt: the colour of its tights, null for bare legs, and of its shoes. Null without a skirt. */
export function legwear(wear: Wear): { tights: string | null; shoes: string | null } | null {
  const skirt = skirtOf(wear);
  return skirt && { tights: skirt.spec.tights ?? null, shoes: skirt.spec.shoes ?? null };
}

/** Puts the skirt of these clothes on a figure ({@link addSkirt}); null without one. */
export function dressSkirt(wear: Wear, parts: { body: THREE.Group; hips: THREE.Group; seat: number; width: number }, materials: Materials, geometries: Geometries): Skirt | null {
  const skirt = skirtOf(wear);
  return skirt && addSkirt(skirt.id, skirt.spec, parts, materials, geometries);
}

/** The same string for the same clothes; '' for none. */
export function wearKey(wear: Wear | undefined): string {
  return wear ? WEAR_SLOTS.map(slot => wear[slot] ?? '').join(';').replace(/^;+$/, '') : '';
}

/** A hair style that fits under a hat: what would stick through the hat is cut short. */
export function hairUnderHat<T extends string>(style: T): T | 'short' {
  return style === 'beanie' || style === 'bun' || style === 'spiky' || style === 'curly' ? 'short' : style;
}

/** How much higher a figure's name hangs over the hat it wears. */
export function hatRoom(id: string | undefined): number {
  const hat = id ? HATS[id] : undefined;
  return hat ? HAT_ROOM[hat.shape] : 0;
}

function mesh(geometry: THREE.BufferGeometry, material: THREE.Material, shadow = true): THREE.Mesh {
  const m = new THREE.Mesh(geometry, material);
  m.castShadow = shadow;
  m.receiveShadow = shadow;
  return m;
}

/** A pattern drawn once per set of materials; plain `fallback` where nothing can be drawn. */
function patterned(key: string, materials: Materials, fallback: string, draw: (context: CanvasRenderingContext2D) => void, gloss = false) {
  return materials.shared(`wear:${key}`, () => {
    const canvas = document.createElement('canvas');
    canvas.width = SIZE;
    canvas.height = SIZE;
    const context = canvas.getContext('2d');
    if (!context) return new THREE.MeshStandardMaterial({ color: fallback, roughness: gloss ? 0.45 : 0.82 });
    draw(context);
    const texture = new THREE.CanvasTexture(canvas);
    texture.colorSpace = THREE.SRGBColorSpace;
    texture.wrapS = THREE.RepeatWrapping;
    texture.anisotropy = 4;
    return new THREE.MeshStandardMaterial({ map: texture, roughness: gloss ? 0.45 : 0.82, metalness: gloss ? 0.08 : 0 });
  });
}

/** The colour of a sleeve, `1` the wearer's left; a plain grey where a top has none. */
function sleeveColor({ sleeve }: TopSpec, side: 1 | -1): string {
  if (sleeve === null) return '#8a8f98';
  if (typeof sleeve === 'string') return sleeve;
  return side === 1 ? sleeve.left : sleeve.right;
}

/** What a top changes on a figure: the body's material, and the sleeves' per arm. */
export interface Dressed {
  body: THREE.Material;
  /** The upper arm of each side, `1` the wearer's left (+x), `-1` the right; null for the skin. */
  sleeve(side: 1 | -1): THREE.Material | null;
  /** The forearm of each side, for long sleeves; null for the skin. */
  cuff(side: 1 | -1): THREE.Material | null;
}

/** The materials of the top `id` over this `skin`, or null when it is not one this version draws. */
export function dressTop(id: string | undefined, materials: Materials, skin: string): Dressed | null {
  const top = id ? TOPS[id] : undefined;
  if (!id || !top) return null;
  // Only a dress shows skin, so only a dress is drawn for each.
  const body = patterned(top.skirt ? `${id}:${skin}` : id, materials, top.skirt?.color ?? sleeveColor(top, 1), c => top.draw(c, skin), top.gloss);
  if (top.sleeve === null) return { body, sleeve: () => null, cuff: () => null };
  const color = (side: 1 | -1) => sleeveColor(top, side);
  const sleeve = (side: 1 | -1) => (top.gloss ? materials.shared(`wear:gloss:${color(side)}`, () => new THREE.MeshStandardMaterial({ color: color(side), roughness: 0.45, metalness: 0.08 })) : materials.matte(color(side)));
  return {
    body,
    sleeve,
    cuff: side => (top.long ? sleeve(side) : null),
  };
}

/**
 * What a top adds to the body besides its pattern (a collar, a hood, a bow tie, a fur collar, pearls), in
 * the body's space: the neck at y 0.4, the chest's front at z 0.14.
 */
export function addTopExtra(body: THREE.Group, id: string | undefined, width: number, materials: Materials, geometries: Geometries): void {
  const top = id ? TOPS[id] : undefined;
  if (!top?.extra) return;
  const color = sleeveColor(top, 1);
  switch (top.extra) {
    case 'collar': {
      // Two points of a shirt collar, folded down on each side of the neck.
      const point = geometries.box(0.075, 0.012, 0.05);
      const material = materials.matte(id === 'top.leather' ? '#3a2d27' : mixLight(color));
      for (const side of [-1, 1]) {
        const m = mesh(point, material, false);
        m.position.set(side * 0.05, 0.405, 0.095);
        m.rotation.set(0.75, side * -0.55, side * -0.35);
        body.add(m);
      }
      break;
    }
    case 'hood': {
      // The hood, lying folded on the back of the neck.
      const hood = mesh(geometries.get('wear:hood', () => new THREE.TorusGeometry(0.11, 0.05, 8, 16, Math.PI * 1.25)), materials.matte(color));
      hood.position.set(0, 0.4, -0.05);
      hood.rotation.set(-Math.PI / 2 - 0.25, 0, Math.PI * 0.875);
      hood.scale.set(width, 1, 1);
      body.add(hood);
      break;
    }
    case 'bowtie': {
      const material = materials.matte('#101114');
      for (const side of [-1, 1]) {
        const wing = mesh(geometries.get('wear:bow', () => new THREE.ConeGeometry(0.026, 0.05, 4)), material, false);
        wing.position.set(side * 0.026, 0.375, 0.128);
        wing.rotation.z = side * Math.PI / 2;
        body.add(wing);
      }
      const knot = mesh(geometries.get('wear:knot', () => new THREE.SphereGeometry(0.012, 8, 6)), material, false);
      knot.position.set(0, 0.375, 0.132);
      body.add(knot);
      break;
    }
    case 'rollneck': {
      // The collar, rolled over once round the neck.
      const roll = mesh(geometries.get('wear:roll', () => new THREE.TorusGeometry(0.092, 0.036, 8, 20)), materials.matte(mixLight(color)));
      roll.position.y = 0.405;
      roll.rotation.x = Math.PI / 2;
      roll.scale.set(width, 0.9, 1.25);
      body.add(roll);
      break;
    }
    case 'pearls': {
      // A string of pearls lying on the chest, lower in front.
      const pearl = geometries.get('wear:pearl', () => new THREE.SphereGeometry(0.0115, 8, 6));
      const material = materials.shiny('#f6f0e6');
      for (let i = 0; i < 17; i += 1) {
        const angle = ((i - 8) / 8) * 1.5;
        const m = mesh(pearl, material, false);
        m.position.set(Math.sin(angle) * 0.118 * width, 0.385 - Math.cos(angle) * 0.05, Math.cos(angle) * 0.128);
        body.add(m);
      }
      break;
    }
    case 'fur': {
      const fur = mesh(geometries.get('wear:fur', () => new THREE.TorusGeometry(0.13, 0.04, 8, 20)), materials.matte('#f7f4ee'));
      fur.position.y = 0.4;
      fur.rotation.x = Math.PI / 2;
      fur.scale.set(width, 0.9, 1);
      body.add(fur);
      break;
    }
  }
}

/** A colour a little lighter, for a collar that catches the light. */
function mixLight(color: string): string {
  const channel = (at: number) => parseInt(color.slice(at, at + 2), 16) || 0;
  return `#${[1, 3, 5].map(at => Math.min(255, Math.round(channel(at) + (255 - channel(at)) * 0.25)).toString(16).padStart(2, '0')).join('')}`;
}

/** A scarf round the neck with its two ends down the chest, in the body's space. */
export function addScarf(body: THREE.Group, id: string | undefined, width: number, materials: Materials, geometries: Geometries): void {
  const colors = id ? SCARVES[id] : undefined;
  if (!id || !colors) return;
  const band = (vertical: boolean) => patterned(`${id}:${vertical ? 'end' : 'knot'}`, materials, colors[0], c => {
    const count = 8;
    for (let i = 0; i < count; i += 1) {
      c.fillStyle = colors[i % colors.length];
      if (vertical) c.fillRect(0, (i * SIZE) / count, SIZE, SIZE / count + 1);
      else c.fillRect((i * SIZE) / count, 0, SIZE / count + 1, SIZE);
    }
  });
  const ring = mesh(geometries.get('wear:scarf', () => new THREE.TorusGeometry(0.13, 0.046, 8, 22)), band(false));
  ring.position.y = 0.405;
  ring.rotation.x = Math.PI / 2;
  ring.scale.set(width, 0.85, 1);
  body.add(ring);
  const end = geometries.roundBox(0.075, 0.2, 0.024, 0.01);
  const ends = band(true);
  for (const side of [-1, 1]) {
    const m = mesh(end, ends);
    m.position.set(side * 0.045 + 0.01, 0.3, 0.15 + (side === 1 ? 0.006 : 0));
    m.rotation.set(-0.12, 0, side * 0.1);
    body.add(m);
  }
}

/**
 * A hat on the head, in the head's space: the skull's middle at y 0.16, its top at 0.36. Each sits
 * on the hair; what would stick through it the figure leaves short ({@link hairUnderHat}).
 */
export function addHat(head: THREE.Group, id: string | undefined, materials: Materials, geometries: Geometries): void {
  const hat = id ? HATS[id] : undefined;
  if (!hat) return;
  const color = materials.matte(hat.color);
  const band = hat.band ? materials.matte(hat.band) : color;
  const add = (geometry: THREE.BufferGeometry, material: THREE.Material, x: number, y: number, z: number) => {
    const m = mesh(geometry, material);
    m.position.set(x, y, z);
    head.add(m);
    return m;
  };
  switch (hat.shape) {
    case 'cap': {
      const crown = add(geometries.get('wear:capCrown', () => new THREE.SphereGeometry(0.222, 20, 12, 0, Math.PI * 2, 0, Math.PI * 0.42)), color, 0, 0.17, -0.005);
      crown.rotation.x = -0.18;
      const brim = add(geometries.get('wear:capBrim', () => new THREE.CylinderGeometry(0.14, 0.14, 0.014, 18, 1, false, -Math.PI / 2, Math.PI)), color, 0, 0.285, 0.12);
      brim.rotation.x = 0.22;
      brim.scale.set(1, 1, 1.15);
      add(geometries.get('wear:capButton', () => new THREE.SphereGeometry(0.018, 8, 6)), color, 0, 0.39, -0.03);
      break;
    }
    case 'flatcap': {
      // Flat and leaning forward over a short stiff peak.
      const crown = add(geometries.get('wear:flatCrown', () => new THREE.SphereGeometry(0.216, 20, 10, 0, Math.PI * 2, 0, Math.PI / 2)), color, 0, 0.275, 0.01);
      crown.scale.set(1.02, 0.52, 1.1);
      crown.rotation.x = 0.14;
      const peak = add(geometries.get('wear:flatPeak', () => new THREE.CylinderGeometry(0.15, 0.15, 0.014, 18, 1, false, -Math.PI / 2, Math.PI)), color, 0, 0.262, 0.115);
      peak.rotation.x = 0.3;
      peak.scale.set(1.05, 1, 0.95);
      add(geometries.get('wear:capButton', () => new THREE.SphereGeometry(0.018, 8, 6)), color, 0, 0.385, 0.005);
      break;
    }
    case 'watchcap': {
      const crown = add(geometries.get('wear:watchCrown', () => new THREE.SphereGeometry(0.218, 20, 12, 0, Math.PI * 2, 0, Math.PI * 0.45)), color, 0, 0.2, -0.01);
      crown.scale.y = 0.98;
      const cuff = add(geometries.get('wear:watchCuff', () => new THREE.CylinderGeometry(0.214, 0.222, 0.07, 24)), band, 0, 0.268, -0.01);
      cuff.rotation.x = -0.08;
      break;
    }
    case 'bucket': {
      add(geometries.get('wear:bucketCrown', () => new THREE.CylinderGeometry(0.165, 0.206, 0.13, 22)), color, 0, 0.35, 0);
      add(geometries.get('wear:bucketBand', () => new THREE.CylinderGeometry(0.203, 0.208, 0.022, 22)), band, 0, 0.296, 0);
      add(geometries.get('wear:bucketBrim', () => new THREE.CylinderGeometry(0.207, 0.285, 0.075, 24, 1, true)), materials.shared(`wear:brim:${hat.color}`, () => new THREE.MeshStandardMaterial({ color: hat.color, roughness: 0.85, side: THREE.DoubleSide })), 0, 0.255, 0);
      break;
    }
    case 'captain': {
      // A navy band under a wide white top, a black peak and a gold badge in front.
      add(geometries.get('wear:captainBand', () => new THREE.CylinderGeometry(0.2, 0.203, 0.07, 24)), band, 0, 0.315, 0);
      const top = add(geometries.get('wear:captainTop', () => new THREE.CylinderGeometry(0.255, 0.205, 0.075, 26)), color, 0, 0.385, 0.005);
      top.rotation.x = -0.12;
      const peak = add(geometries.get('wear:captainPeak', () => new THREE.CylinderGeometry(0.15, 0.15, 0.014, 18, 1, false, -Math.PI / 2, Math.PI)), materials.shiny('#15161a'), 0, 0.283, 0.12);
      peak.rotation.x = 0.35;
      const badge = add(geometries.get('wear:captainBadge', () => new THREE.SphereGeometry(0.026, 12, 8)), materials.shiny('#e0b04c'), 0, 0.335, 0.2);
      badge.scale.set(1, 1.2, 0.5);
      break;
    }
    case 'beret': {
      const beret = add(geometries.get('wear:beret', () => new THREE.SphereGeometry(0.2, 18, 10)), color, 0.02, 0.33, -0.01);
      beret.scale.set(1.15, 0.33, 1.12);
      beret.rotation.z = -0.2;
      add(geometries.get('wear:stalk', () => new THREE.CylinderGeometry(0.008, 0.008, 0.04, 6)), color, 0.03, 0.4, -0.01);
      break;
    }
    case 'fedora': {
      add(geometries.get('wear:fedoraBrim', () => new THREE.CylinderGeometry(0.27, 0.27, 0.012, 24)), color, 0, 0.305, 0);
      const crown = add(geometries.get('wear:fedoraCrown', () => new THREE.CylinderGeometry(0.15, 0.172, 0.13, 18)), color, 0, 0.375, 0);
      crown.scale.set(1, 1, 0.92);
      add(geometries.get('wear:fedoraBand', () => new THREE.CylinderGeometry(0.174, 0.174, 0.03, 18)), band, 0, 0.33, 0).scale.set(1, 1, 0.92);
      break;
    }
    case 'cowboy': {
      const brim = add(geometries.get('wear:cowboyBrim', () => new THREE.TorusGeometry(0.25, 0.035, 6, 24)), color, 0, 0.31, 0);
      brim.rotation.x = Math.PI / 2;
      brim.scale.set(1.08, 0.86, 1);
      const flat = add(geometries.get('wear:cowboyDisc', () => new THREE.CylinderGeometry(0.255, 0.255, 0.012, 24)), color, 0, 0.3, 0);
      flat.scale.set(1.08, 1, 0.86);
      const crown = add(geometries.get('wear:cowboyCrown', () => new THREE.CylinderGeometry(0.13, 0.168, 0.16, 18)), color, 0, 0.385, 0);
      crown.scale.set(1, 1, 0.88);
      add(geometries.get('wear:cowboyBand', () => new THREE.CylinderGeometry(0.17, 0.17, 0.028, 18)), band, 0, 0.325, 0).scale.set(1, 1, 0.88);
      break;
    }
    case 'tophat': {
      add(geometries.get('wear:topBrim', () => new THREE.CylinderGeometry(0.235, 0.235, 0.014, 24)), color, 0, 0.315, 0);
      add(geometries.get('wear:topCrown', () => new THREE.CylinderGeometry(0.15, 0.14, 0.3, 20)), color, 0, 0.47, 0);
      add(geometries.get('wear:topBand', () => new THREE.CylinderGeometry(0.143, 0.143, 0.045, 20)), band, 0, 0.35, 0);
      break;
    }
    case 'santa': {
      // A soft cone tipped over to the back, a white fur rim and a pom on its tip.
      const white = materials.matte('#f7f4ee');
      const cone = new THREE.Group();
      cone.position.set(0, 0.29, -0.01);
      cone.rotation.set(-0.62, 0, 0.12);
      head.add(cone);
      const body = mesh(geometries.get('wear:santaCone', () => new THREE.ConeGeometry(0.19, 0.34, 18, 1, true).translate(0, 0.17, 0)), color);
      cone.add(body);
      const pom = mesh(geometries.get('wear:pom', () => new THREE.IcosahedronGeometry(0.055, 1)), white);
      pom.position.y = 0.34;
      cone.add(pom);
      const rim = add(geometries.get('wear:santaRim', () => new THREE.TorusGeometry(0.2, 0.045, 8, 22)), white, 0, 0.29, -0.01);
      rim.rotation.x = Math.PI / 2 - 0.2;
      break;
    }
    case 'elf': {
      // A tall cone that leans, a red rim of points round it and a gold bell on its tip.
      const cone = new THREE.Group();
      cone.position.set(0, 0.28, -0.01);
      cone.rotation.set(-0.2, 0, -0.16);
      head.add(cone);
      cone.add(mesh(geometries.get('wear:elfCone', () => new THREE.ConeGeometry(0.2, 0.36, 18, 1, true).translate(0, 0.18, 0)), color));
      const bell = mesh(geometries.get('wear:elfBell', () => new THREE.SphereGeometry(0.036, 12, 10)), materials.shiny('#e2b43c'));
      bell.position.y = 0.36;
      cone.add(bell);
      const rim = add(geometries.get('wear:elfRim', () => new THREE.TorusGeometry(0.2, 0.03, 8, 22)), band, 0, 0.285, -0.01);
      rim.rotation.x = Math.PI / 2 - 0.12;
      const point = geometries.get('wear:elfPoint', () => new THREE.ConeGeometry(0.04, 0.08, 4).rotateX(Math.PI));
      for (let i = 0; i < 9; i += 1) {
        const a = (i / 9) * Math.PI * 2;
        const y = 0.255 - Math.sin(a) * 0.024;
        const flap = add(point, band, Math.cos(a) * 0.207, y, Math.sin(a) * 0.207 - 0.01);
        flap.rotation.y = -a;
      }
      break;
    }
    case 'antlers': {
      // A band over the head from ear to ear, two antlers with their points, and the ears under them.
      const hoop = add(geometries.get('wear:antlerBand', () => new THREE.TorusGeometry(0.212, 0.014, 8, 24, Math.PI)), band, 0, 0.17, 0);
      hoop.scale.set(1, 1.02, 1);
      const beam = geometries.get('wear:antlerBeam', () => new THREE.CylinderGeometry(0.013, 0.02, 0.24, 8).translate(0, 0.12, 0));
      const tine = geometries.get('wear:antlerTine', () => new THREE.CylinderGeometry(0.008, 0.013, 0.11, 8).translate(0, 0.055, 0));
      const ear = geometries.get('wear:antlerEar', () => new THREE.SphereGeometry(0.045, 10, 8));
      for (const side of [-1, 1]) {
        const antler = new THREE.Group();
        antler.position.set(side * 0.1, 0.35, 0);
        antler.rotation.set(-0.1, 0, side * -0.4);
        head.add(antler);
        antler.add(mesh(beam, color));
        for (const [y, lean] of [[0.08, -1], [0.14, 0.95], [0.21, -0.75]] as const) {
          const branch = mesh(tine, color);
          branch.position.y = y;
          branch.rotation.set(0.15, 0, side * lean);
          antler.add(branch);
        }
        const lobe = add(ear, materials.matte('#a06a3e'), side * 0.165, 0.33, 0);
        lobe.scale.set(1.25, 0.6, 0.45);
        lobe.rotation.z = side * -0.35;
      }
      break;
    }
    case 'chef': {
      add(geometries.get('wear:chefBand', () => new THREE.CylinderGeometry(0.19, 0.185, 0.11, 22)), band, 0, 0.34, -0.005);
      // The puffed top: a soft crown with folds round it.
      const puff = add(geometries.get('wear:chefPuff', () => new THREE.SphereGeometry(0.2, 20, 14)), color, 0, 0.45, -0.005);
      puff.scale.set(1.1, 0.68, 1.1);
      const fold = geometries.get('wear:chefFold', () => new THREE.SphereGeometry(0.085, 12, 10));
      for (let i = 0; i < 8; i += 1) {
        const a = (i / 8) * Math.PI * 2;
        add(fold, color, Math.cos(a) * 0.155, 0.455, Math.sin(a) * 0.155 - 0.005).scale.y = 0.95;
      }
      break;
    }
    case 'graduation': {
      const skull = add(geometries.get('wear:gradCap', () => new THREE.CylinderGeometry(0.17, 0.2, 0.1, 20)), color, 0, 0.33, -0.005);
      skull.scale.z = 1.02;
      // The square board, a corner to the front, with a button and a tassel over its edge.
      const board = add(geometries.box(0.42, 0.018, 0.42), color, 0, 0.388, -0.005);
      board.rotation.y = Math.PI / 4;
      add(geometries.get('wear:gradButton', () => new THREE.SphereGeometry(0.016, 8, 6)), band, 0, 0.4, -0.005);
      const cord = add(geometries.box(0.21, 0.006, 0.01), band, 0.1, 0.4, 0.03);
      cord.rotation.y = -0.35;
      add(geometries.get('wear:gradTassel', () => new THREE.CylinderGeometry(0.009, 0.02, 0.12, 8)), band, 0.205, 0.34, 0.068);
      break;
    }
  }
}

import { clearWhite, disc } from './kit';
import type { RoomPalette } from './materials';

/**
 * What one sees through the office's windows: hills with firs under
 * the sky, green by day and dark by night; at New Year hills in the snow at dusk. Neighbouring windows
 * show the same hills a little further on.
 */

interface Outlook {
  sky: readonly (readonly [number, string])[];
  /** The hills, back to front. */
  hills: readonly [string, string, string];
  firs: readonly [string, string];
  /** The sun or the moon. */
  light: string;
}

const VIEWS = {
  day: { sky: [], hills: ['#b5d6c4', '#93c49b', '#79b07f'], firs: ['#4f8f6c', '#5a9c77'], light: '#fff6d8' },
  night: { sky: [], hills: ['#2c3a63', '#243054', '#1b2544'], firs: ['#16203c', '#1a2644'], light: '#f6efd0' },
  snowyDay: {
    sky: [[0, '#5a66b0'], [0.45, '#9a8fd0'], [0.72, '#f1b9c4']], hills: ['#b9b4e2', '#dcdcf4', '#f7f8ff'], firs: ['#437370', '#4c7f7c'], light: '#fff3cf',
  },
  snowyNight: {
    sky: [[0, '#131a3c'], [0.45, '#2c2f63'], [0.75, '#5b4f86']], hills: ['#5f64a0', '#8d92c8', '#b9bde6'], firs: ['#26424c', '#2d4d57'], light: '#fff3cf',
  },
} as const satisfies Record<string, Outlook>;

/** Draws the view of the window numbered `index`. */
export function drawOutlook(c: CanvasRenderingContext2D, width: number, height: number, palette: RoomPalette, snowy: boolean, index = 0): void {
  const view: Outlook = VIEWS[snowy ? (palette.night ? 'snowyNight' : 'snowyDay') : palette.night ? 'night' : 'day'];
  const sky = c.createLinearGradient(0, 0, 0, height);
  const stops = view.sky.length > 0 ? view.sky : ([[0, palette.windowSky[0]], [0.8, palette.windowSky[1]]] as const);
  for (const [at, color] of stops) sky.addColorStop(at, color);
  c.fillStyle = sky;
  c.fillRect(0, 0, width, height);
  if (palette.night) {
    c.fillStyle = '#ffffffcc';
    for (let i = 0; i < 26; i += 1) {
      const n = i + index * 31;
      disc(c, (((n * 37) % 101) / 101) * width, (((n * 59) % 103) / 103) * height * 0.6, height * 0.0045 * (1 + (i % 3) * 0.5));
    }
  }
  // One sun or moon over all the hills: in the first window, or the only one.
  if (index === 0) {
    c.fillStyle = view.light;
    disc(c, width * 0.74, height * 0.2, height * 0.07);
  }
  if (!palette.night && !snowy) {
    c.fillStyle = '#ffffffe6';
    const drift = ((index * 29) % 50) / 100;
    for (const [x, y, r] of [[0.2, 0.24, 0.055], [0.28, 0.2, 0.075], [0.37, 0.245, 0.05]] as const) disc(c, (x + drift * 0.6) * width, (y + drift * 0.12) * height, r * height);
  }
  const span = 7;
  ([[0.74, 0.1, 0.4], [0.84, 0.08, 2.1], [0.93, 0.05, 4]] as const).forEach(([y, tall, shift], layer) => {
    c.fillStyle = view.hills[layer];
    c.beginPath();
    c.moveTo(0, height);
    for (let i = 0; i <= 24; i += 1) {
      const along = (i / 24 + index * 1.4) * span + shift;
      c.lineTo((i / 24) * width, height * (y - Math.sin(along) * tall * 0.6));
    }
    c.lineTo(width, height);
    c.fill();
    if (layer !== 1) return;
    const firs = [[0.12, 0.2], [0.2, 0.14], [0.56, 0.17], [0.86, 0.22]] as const;
    firs.forEach(([x, size], i) => drawFir(c, (((x + index * 0.37) % 1) * 0.92 + 0.04) * width, height * 0.88, height * size * (1 - ((index + i) % 3) * 0.12), view.firs));
  });
}

function drawFir(c: CanvasRenderingContext2D, x: number, y: number, size: number, colors: readonly [string, string]): void {
  for (let i = 0; i < 3; i += 1) {
    c.fillStyle = colors[i % 2];
    c.beginPath();
    c.moveTo(x, y - size * (0.55 + i * 0.22));
    c.lineTo(x + size * (0.3 - i * 0.07), y - size * i * 0.24);
    c.lineTo(x - size * (0.3 - i * 0.07), y - size * i * 0.24);
    c.fill();
  }
}

/** Snow on clear ground, drawn before the view and moved down it. */
export function drawFlakes(c: CanvasRenderingContext2D, width: number, height: number): void {
  clearWhite(c, width, height);
  c.fillStyle = '#ffffffe0';
  for (let i = 0; i < 44; i += 1) disc(c, (((i * 37) % 101) / 101) * width, (((i * 59) % 103) / 103) * height, 1.4 + (i % 4) * 0.7);
}

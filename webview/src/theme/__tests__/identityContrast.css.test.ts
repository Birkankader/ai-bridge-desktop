/**
 * The identity colours (index.css `--identity-<name>-bg` / `-fg`) stay readable in both themes.
 *
 * A mark is an icon in `-fg` on a tile of `-bg`, and a colour swatch is `-fg` alone on the card, so
 * both pairs are measured: the icon on its tile, and the swatch on the card it sits on. Every name
 * in `shared/identity.ts` has its pair in both themes, plus the general agent's neutral one. Reads
 * the stylesheet rather than computed styles, which jsdom does not resolve through `var()`.
 */
import { describe, it, expect } from 'vitest';
import css from '../../index.css?raw';
import { IDENTITY_COLORS } from '@/shared';

type Rgb = [number, number, number];

function block(selectorStartsWith: string): string {
  const start = css.indexOf(selectorStartsWith);
  if (start === -1) throw new Error(`selector not found: ${selectorStartsWith}`);
  const open = css.indexOf('{', start);
  const close = css.indexOf('\n}', open);
  return css.slice(open + 1, close);
}

function hex(body: string, name: string): Rgb {
  const match = new RegExp(`--${name}:\\s*#([0-9a-fA-F]{6});`).exec(body);
  if (!match) throw new Error(`--${name} is not a #rrggbb value`);
  const n = parseInt(match[1], 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function channels(body: string, name: string): Rgb {
  const match = new RegExp(`--${name}-rgb:\\s*(\\d+)\\s+(\\d+)\\s+(\\d+);`).exec(body);
  if (!match) throw new Error(`--${name}-rgb not found`);
  return [Number(match[1]), Number(match[2]), Number(match[3])];
}

function luminance([r, g, b]: Rgb): number {
  const f = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
}

function contrast(a: Rgb, b: Rgb): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

const AA = 4.5;
const NAMES = [...IDENTITY_COLORS, 'general'];

describe.each([
  { name: 'light', selector: ':root {' },
  { name: 'dark', selector: '.dark {' },
])('identity colours, $name', ({ selector }) => {
  const body = block(selector);
  const surfaces = ['surface-raised', 'surface-base', 'surface-sunken'].map(surface => channels(body, surface));

  it.each(NAMES)('%s: the icon reads on its tile', (name) => {
    expect(contrast(hex(body, `identity-${name}-fg`), hex(body, `identity-${name}-bg`))).toBeGreaterThanOrEqual(AA);
  });

  it.each(NAMES)('%s: the swatch reads on every surface a mark is drawn on', (name) => {
    for (const surface of surfaces) {
      expect(contrast(hex(body, `identity-${name}-fg`), surface)).toBeGreaterThanOrEqual(AA);
    }
  });

  it('gives every colour its own tile', () => {
    const tiles = NAMES.map(name => hex(body, `identity-${name}-bg`).join(','));
    expect(new Set(tiles).size).toBe(NAMES.length);
  });
});

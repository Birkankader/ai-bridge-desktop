/**
 * The Odak palette (index.css `:root` light, `.dark` dark) keeps WCAG AA.
 *
 * Odak maps its colours onto the semantic tokens the components already use, so
 * nothing in a component says which text sits on which surface; the pairs that
 * matter are the cross product of the text tokens and the surfaces, listed here.
 * Reading the stylesheet itself (rather than computed styles, which jsdom does
 * not resolve through `var()`) is what lets a retuned token fail this suite
 * instead of a reviewer's eye. See ideThemeSync.css.test.ts for why `?raw`.
 */
import { describe, it, expect } from 'vitest';
import css from '../../index.css?raw';

type Rgb = [number, number, number];

function block(selectorStartsWith: string): string {
  const start = css.indexOf(selectorStartsWith);
  if (start === -1) throw new Error(`selector not found: ${selectorStartsWith}`);
  const open = css.indexOf('{', start);
  const close = css.indexOf('\n}', open);
  return css.slice(open + 1, close);
}

/** `--name-rgb: 1 2 3;` as a tuple. */
function channels(body: string, name: string): Rgb {
  const match = new RegExp(`--${name}-rgb:\\s*(\\d+)\\s+(\\d+)\\s+(\\d+);`).exec(body);
  if (!match) throw new Error(`--${name}-rgb not found`);
  return [Number(match[1]), Number(match[2]), Number(match[3])];
}

/** A hex or rgba() value of `--name`, with the first hex found inside a `var(--x, #hex)` fallback allowed. */
function colour(body: string, name: string): { rgb: Rgb; alpha: number } {
  const match = new RegExp(`--${name}:\\s*([^;]+);`).exec(body);
  if (!match) throw new Error(`--${name} not found`);
  const value = match[1];
  const hex = /#([0-9a-fA-F]{6})/.exec(value);
  if (hex) {
    const n = parseInt(hex[1], 16);
    return { rgb: [(n >> 16) & 255, (n >> 8) & 255, n & 255], alpha: 1 };
  }
  const rgba = /rgba\(\s*(\d+),\s*(\d+),\s*(\d+),\s*([\d.]+)\s*\)/.exec(value);
  if (rgba) return { rgb: [Number(rgba[1]), Number(rgba[2]), Number(rgba[3])], alpha: Number(rgba[4]) };
  throw new Error(`--${name}: cannot read ${value}`);
}

function over(fg: { rgb: Rgb; alpha: number }, bg: Rgb): Rgb {
  return fg.rgb.map((c, i) => Math.round(c * fg.alpha + bg[i] * (1 - fg.alpha))) as Rgb;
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
const STATES = ['success', 'warning', 'error', 'info', 'pending'] as const;

describe.each([
  { name: 'light', selector: ':root {' },
  { name: 'dark', selector: '.dark {' },
])('Odak $name palette', ({ selector }) => {
  const body = block(selector);
  const surfaces: Record<string, Rgb> = {
    base: channels(body, 'surface-base'),
    raised: channels(body, 'surface-raised'),
    overlay: channels(body, 'surface-overlay'),
    sunken: channels(body, 'surface-sunken'),
    hover: channels(body, 'surface-hover'),
    pressed: channels(body, 'surface-pressed'),
    selected: colour(body, 'surface-selected').rgb,
  };

  it.each(['primary', 'secondary', 'tertiary', 'link'])('text-%s reads on every surface', (token) => {
    const text = channels(body, `text-${token}`);
    for (const [surface, rgb] of Object.entries(surfaces)) {
      expect(contrast(text, rgb), `text-${token} on surface-${surface}`).toBeGreaterThanOrEqual(AA);
    }
  });

  it('the accent reads as text on the page surfaces, and its own foreground reads on it', () => {
    const accent = channels(body, 'accent-primary');
    for (const surface of ['base', 'raised', 'overlay', 'sunken']) {
      expect(contrast(accent, surfaces[surface]), `accent-primary on surface-${surface}`).toBeGreaterThanOrEqual(AA);
    }
    expect(contrast(channels(body, 'accent-primary-fg'), accent)).toBeGreaterThanOrEqual(AA);
    // Hover is a state of the fill, so its foreground has to read there too.
    expect(contrast(channels(body, 'accent-primary-fg'), channels(body, 'accent-primary-hover'))).toBeGreaterThanOrEqual(AA);
  });

  it('text on the accent tint reads, where the tint sits on the page surfaces and on hover', () => {
    // The changes bar's Review button is `text-link` on `accent-primary-subtle` (and
    // `surface-pressed` on hover); the rail's "New chat" row is `accent-primary-hover` on the same tint.
    // The tint is a translucent colour in the dark palette, so it is laid over the surface it sits on.
    const tint = colour(body, 'accent-primary-subtle');
    for (const surface of ['base', 'raised', 'overlay', 'sunken']) {
      const fill = over(tint, surfaces[surface]);
      expect(contrast(channels(body, 'text-link'), fill), `text-link on accent-primary-subtle over surface-${surface}`).toBeGreaterThanOrEqual(AA);
      expect(contrast(channels(body, 'text-primary'), fill), `text-primary on accent-primary-subtle over surface-${surface}`).toBeGreaterThanOrEqual(AA);
      expect(contrast(channels(body, 'accent-primary-hover'), fill), `accent-primary-hover on accent-primary-subtle over surface-${surface}`).toBeGreaterThanOrEqual(AA);
    }
  });

  it('tooltip text reads on the tooltip', () => {
    expect(contrast(channels(body, 'text-on-tooltip'), channels(body, 'surface-tooltip'))).toBeGreaterThanOrEqual(AA);
  });

  it.each(STATES)('state %s: its text reads on its own tint and on the surfaces', (state) => {
    const fg = channels(body, `state-${state}-fg`);
    const tint = colour(body, `state-${state}-bg`);
    for (const surface of ['base', 'raised']) {
      expect(contrast(fg, over(tint, surfaces[surface])), `${state} on its tint over surface-${surface}`).toBeGreaterThanOrEqual(AA);
      expect(contrast(fg, surfaces[surface]), `${state} on surface-${surface}`).toBeGreaterThanOrEqual(AA);
    }
  });

  it("Claude's terracotta reads as text and on its own badge tint", () => {
    const claude = channels(body, 'accent-claude');
    for (const surface of ['base', 'raised']) {
      expect(contrast(claude, surfaces[surface]), `accent-claude on surface-${surface}`).toBeGreaterThanOrEqual(AA);
      // `bg-accent-claude/20 text-accent-claude`, the settings badge.
      expect(contrast(claude, over({ rgb: claude, alpha: 0.2 }, surfaces[surface])), `badge on surface-${surface}`).toBeGreaterThanOrEqual(AA);
    }
  });

  it('inline code reads on its background', () => {
    const background = over(colour(body, 'md-inline-code-bg'), surfaces.base);
    expect(contrast(colour(body, 'md-inline-code-fg').rgb, background)).toBeGreaterThanOrEqual(AA);
  });

  it('the focus ring stands out from the page (non-text, 3:1)', () => {
    expect(contrast(channels(body, 'border-focus'), surfaces.base)).toBeGreaterThanOrEqual(3);
  });

  it('the edge of a field stands out from the page and a card (non-text, 3:1)', () => {
    for (const surface of ['base', 'raised']) {
      expect(contrast(channels(body, 'border-control'), surfaces[surface]), `on surface-${surface}`).toBeGreaterThanOrEqual(3);
    }
  });
});

describe('Odak light palette', () => {
  it('carries the board values for the colours the boards name', () => {
    const body = block(':root {');
    expect(channels(body, 'surface-base')).toEqual([245, 247, 249]); // --ground
    expect(channels(body, 'surface-raised')).toEqual([255, 255, 255]); // --card
    expect(channels(body, 'surface-sunken')).toEqual([237, 240, 243]); // --chrome
    expect(channels(body, 'text-primary')).toEqual([27, 36, 48]); // --ink
    expect(channels(body, 'text-secondary')).toEqual([70, 80, 95]); // darker than --muted (85 96 112)
    expect(channels(body, 'border-default')).toEqual([220, 225, 231]); // --line
    expect(channels(body, 'accent-primary')).toEqual([31, 107, 87]); // --pine
    expect(channels(body, 'accent-primary-hover')).toEqual([23, 82, 63]); // --pine-dark
    expect(channels(body, 'state-warning-fg')).toEqual([138, 83, 0]); // --wait
  });

  it('white on the accent is the light theme foreground (pine is dark enough)', () => {
    const body = block(':root {');
    expect(channels(body, 'accent-primary-fg')).toEqual([255, 255, 255]);
    expect(contrast([255, 255, 255], channels(body, 'accent-claude'))).toBeGreaterThanOrEqual(AA);
  });
});

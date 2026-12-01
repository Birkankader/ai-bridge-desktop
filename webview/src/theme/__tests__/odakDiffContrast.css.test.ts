/**
 * The Odak diff colours (index.css, the `:root` and `.dark` blocks that define
 * `--diff-*`) keep WCAG AA, and are defined for the whole page.
 *
 * A diff is read for hours and its colours carry meaning (added, removed), so
 * the pairs a reader actually sees are measured: the code text on its row, the
 * line numbers on their gutter, the sign on the row, and the diff's own add and
 * remove text on the card. The switch's off track is held to 3:1 (WCAG 1.4.11,
 * non-text) against the card it sits on. Reads the stylesheet rather than
 * computed styles, which jsdom does not resolve through `var()`; see
 * odakContrast.css.test.ts and ideThemeSync.css.test.ts for why `?raw`.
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

/** The body of the block of [selector] that defines the diff colours; the page has other blocks of the same selector. */
function diffTokens(selector: string): string {
  const bodies = [...css.matchAll(new RegExp(`(^|\\n)${selector.replace(/[.:]/g, '\\$&')} \\{`, 'g'))]
    .map((match) => {
      const open = css.indexOf('{', match.index);
      return css.slice(open + 1, css.indexOf('\n}', open));
    });
  const found = bodies.filter((body) => body.includes('--diff-add-bg:'));
  if (found.length !== 1) throw new Error(`${selector}: ${found.length} blocks define the diff colours`);
  return found[0];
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
const NON_TEXT = 3;

describe.each([
  { name: 'light', diff: ':root', page: ':root {' },
  { name: 'dark', diff: '.dark', page: '.dark {' },
])('Odak $name diff colours', ({ diff, page }) => {
  const d = diffTokens(diff);
  const p = block(page);
  const ink = channels(p, 'text-primary');
  const raised = channels(p, 'surface-raised');

  it('reads the code text on every kind of row', () => {
    for (const row of ['diff-bg', 'diff-add-bg', 'diff-delete-bg', 'diff-add-word-bg', 'diff-delete-word-bg']) {
      const bg = row === 'diff-bg' ? raised : hex(d, row);
      expect(contrast(ink, bg), `code on ${row}`).toBeGreaterThanOrEqual(AA);
    }
  });

  it('reads the line numbers on their gutters', () => {
    expect(contrast(hex(d, 'diff-gutter-text'), hex(d, 'diff-gutter-bg'))).toBeGreaterThanOrEqual(AA);
    expect(contrast(hex(d, 'diff-add-gutter-text'), hex(d, 'diff-add-gutter-bg'))).toBeGreaterThanOrEqual(AA);
    expect(contrast(hex(d, 'diff-delete-gutter-text'), hex(d, 'diff-delete-gutter-bg'))).toBeGreaterThanOrEqual(AA);
  });

  it('reads the context line numbers on the card as well as on their gutter', () => {
    expect(contrast(hex(d, 'diff-gutter-text'), raised)).toBeGreaterThanOrEqual(AA);
  });

  it('reads the + and − signs, and the counts in a header, on their rows and on the card', () => {
    expect(contrast(hex(d, 'diff-add-text'), hex(d, 'diff-add-bg'))).toBeGreaterThanOrEqual(AA);
    expect(contrast(hex(d, 'diff-delete-text'), hex(d, 'diff-delete-bg'))).toBeGreaterThanOrEqual(AA);
    expect(contrast(hex(d, 'diff-add-text'), raised)).toBeGreaterThanOrEqual(AA);
    expect(contrast(hex(d, 'diff-delete-text'), raised)).toBeGreaterThanOrEqual(AA);
  });

  it('tells an added row from a removed one and from plain context', () => {
    // Not by hue alone: the row, its gutter and its sign all differ.
    expect(hex(d, 'diff-add-bg')).not.toEqual(hex(d, 'diff-delete-bg'));
    expect(hex(d, 'diff-add-bg')).not.toEqual(raised);
    expect(hex(d, 'diff-delete-bg')).not.toEqual(raised);
  });

  it('marks the words that changed inside an edited line apart from the rest of its row', () => {
    expect(contrast(hex(d, 'diff-add-word-bg'), hex(d, 'diff-add-bg'))).toBeGreaterThan(1.2);
    expect(contrast(hex(d, 'diff-delete-word-bg'), hex(d, 'diff-delete-bg'))).toBeGreaterThan(1.2);
  });

  it('draws the switch off-track apart from the card, and the knob apart from the track', () => {
    const off = hex(p, 'toggle-off');
    const knob = hex(p, 'toggle-knob');
    expect(contrast(off, raised)).toBeGreaterThanOrEqual(NON_TEXT);
    expect(contrast(knob, off)).toBeGreaterThanOrEqual(NON_TEXT);
  });
});

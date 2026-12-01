/**
 * Every font size of the interface is a step of the type scale in index.css
 * (`--font-*`, `text-<step>` in Tailwind). A number of its own splits the scale
 * again, and a px number also ignores Settings › Appearance › Font size, which
 * moves only rem. ESLint refuses such a size in the components; this does the
 * same for the stylesheets, which ESLint does not read. A size in em (inline
 * code at 0.9em of its line) follows its text and is not a step of its own.
 */
import { describe, expect, it } from 'vitest';
import tailwindConfig from '../../../tailwind.config.js?raw';

// Every stylesheet and component of src/, as text. A stylesheet must be named in
// vitest.config.ts' css.include, or `?raw` reads it as '' (checked below).
const stylesheets = import.meta.glob(['../../**/*.css', '!../../**/__tests__/**'], { query: '?raw', import: 'default', eager: true }) as Record<string, string>;
const components = import.meta.glob(['../../**/*.{ts,tsx}', '!../../**/__tests__/**', '!../../**/*.test.{ts,tsx}'], { query: '?raw', import: 'default', eager: true }) as Record<string, string>;

const indexCss = stylesheets['../../index.css'];
const steps = [...indexCss.matchAll(/--font-([a-z0-9-]+):\s*([0-9.]+rem);/g)].map(([, name, size]) => ({ name, size }));

describe('the type scale', () => {
  it('is defined in rem, smallest first', () => {
    expect(steps.map((step) => step.name)).toEqual([
      '3xs', '2xs', 'caption', 'label', 'body-sm', 'body', 'title', 'heading', 'heading-lg', 'display', 'display-lg', 'hero',
    ]);
    const sizes = steps.map((step) => parseFloat(step.size));
    expect(sizes).toEqual([...sizes].sort((a, b) => a - b));
  });

  it('is what Tailwind calls text-<step>', () => {
    const keys = [...tailwindConfig.matchAll(/^\s*'?([a-z0-9-]+)'?: 'var\(--font-([a-z0-9-]+)\)',/gm)];
    expect(keys.length).toBeGreaterThan(5);
    for (const [, name, token] of keys) {
      expect(name).toBe(token);
      expect(steps.some((step) => step.name === name)).toBe(true);
    }
  });

  it('is what Tailwind\'s own text-xs … text-xl are, each with lines one and a half times apart or close to it', () => {
    // Left to Tailwind they assume a 16px root: text-xs was 9.75px at 13px, under the smallest text step.
    const own = Object.fromEntries([...tailwindConfig.matchAll(/^\s*(xs|sm|base|lg|xl): \['var\(--font-([a-z0-9-]+)\)', \{ lineHeight: '([0-9.]+)' \}\],/gm)]
      .map(([, name, token, lineHeight]) => [name, { token, lineHeight: Number(lineHeight) }]));
    expect(Object.keys(own).sort()).toEqual(['base', 'lg', 'sm', 'xl', 'xs']);
    for (const { token, lineHeight } of Object.values(own)) {
      expect(steps.some((step) => step.name === token)).toBe(true);
      expect(lineHeight).toBeGreaterThanOrEqual(1.4);
    }
    // The secondary text is a step under the body text, never smaller than a label.
    expect(own.xs.token).toBe('label');
    expect(own.sm.token).toBe('body');
  });

  it('is the only source of font sizes in the stylesheets', () => {
    expect(Object.keys(stylesheets).length).toBeGreaterThan(10);
    for (const [path, text] of Object.entries(stylesheets)) expect(text, `${path} was read as empty`).not.toBe('');
    const own = Object.entries(stylesheets).flatMap(([path, text]) =>
      text
        .split(/\r?\n/)
        .map((line, index) => ({ line: line.trim(), at: `${path}:${index + 1}` }))
        .filter(({ line }) => !line.startsWith('/*') && !line.startsWith('--font-'))
        .filter(({ line }) => /font-size:\s*[0-9.]+(px|rem)\b/.test(line))
        .map(({ line, at }) => `${at}: ${line}`),
    );
    expect(own).toEqual([]);
  });

  it('is the only source of font sizes in the components', () => {
    const own = Object.entries(components).flatMap(([path, text]) =>
      [...text.matchAll(/text-\[[0-9.]+(px|rem)\]/g)].map((match) => `${path}: ${match[0]}`),
    );
    expect(own).toEqual([]);
  });
});

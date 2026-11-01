/**
 * theme/fonts.css bundles Literata, Instrument Sans and DM Mono from the
 * @fontsource packages (the desktop CSP allows no remote font origin).
 *
 * The sheet is trimmed from the packages' own CSS (fewer weights, fewer
 * scripts, woff2 only), so what has to stay true is that it names only what the
 * boards use and that every range and file it quotes is the package's. Both
 * sheets are read with `?raw`; vitest.config.ts opts them in (an excluded
 * stylesheet reads as '' and every check below would pass vacuously).
 */
import { describe, it, expect } from 'vitest';
import fonts from '../fonts.css?raw';
import literata400 from '@fontsource/literata/400.css?raw';
import literata500 from '@fontsource/literata/500.css?raw';
import literata600 from '@fontsource/literata/600.css?raw';
import instrument400 from '@fontsource/instrument-sans/400.css?raw';
import instrument500 from '@fontsource/instrument-sans/500.css?raw';
import instrument600 from '@fontsource/instrument-sans/600.css?raw';
import mono400 from '@fontsource/dm-mono/400.css?raw';
import mono500 from '@fontsource/dm-mono/500.css?raw';
import indexCss from '../../index.css?raw';

interface Face {
  family: string;
  weight: number;
  file: string;
  format: string;
  range: string;
}

function faces(sheet: string): Face[] {
  return sheet.split('@font-face').slice(1).map((block) => {
    const family = /font-family:\s*'([^']+)'/.exec(block)?.[1] ?? '';
    const weight = Number(/font-weight:\s*(\d+)/.exec(block)?.[1]);
    const src = /url\('?([^')]+\.woff2)'?\)\s*format\('woff2'\)/.exec(block);
    const range = /unicode-range:\s*([^;]+);/.exec(block)?.[1].trim() ?? '';
    return {
      family,
      weight,
      file: (src?.[1] ?? '').replace(/^.*\/files\//, ''),
      format: src ? 'woff2' : '',
      range,
    };
  });
}

const packageSheets: Record<string, string> = {
  'Literata/400': literata400, 'Literata/500': literata500, 'Literata/600': literata600,
  'Instrument Sans/400': instrument400, 'Instrument Sans/500': instrument500, 'Instrument Sans/600': instrument600,
  'DM Mono/400': mono400, 'DM Mono/500': mono500,
};

const ours = faces(fonts);

describe('theme/fonts.css', () => {
  it('declares the three families at the weights the boards use, and nothing else', () => {
    const declared = new Map<string, Set<number>>();
    for (const face of ours) {
      if (!declared.has(face.family)) declared.set(face.family, new Set());
      declared.get(face.family)!.add(face.weight);
    }
    expect(Object.fromEntries([...declared].map(([family, weights]) => [family, [...weights].sort()]))).toEqual({
      Literata: [400, 500, 600],
      'Instrument Sans': [400, 500, 600],
      'DM Mono': [400, 500],
    });
  });

  it('is woff2 only and uses the @fontsource packages, never a remote origin', () => {
    expect(ours.length).toBeGreaterThan(0);
    for (const face of ours) expect(face.format, face.file).toBe('woff2');
    expect(fonts).not.toMatch(/https?:\/\//);
    expect(fonts.match(/url\('([^']+)'\)/g)!.every((u) => u.startsWith("url('@fontsource/"))).toBe(true);
  });

  it('carries only the scripts the shipped UI languages need', () => {
    const subsets = new Set(ours.map((f) => /-(latin-ext|latin|cyrillic)-\d+-normal\.woff2$/.exec(f.file)?.[1]));
    expect([...subsets].sort()).toEqual(['cyrillic', 'latin', 'latin-ext']);
  });

  it("quotes each face's unicode-range from the package, so a subset is fetched only when a character needs it", () => {
    for (const face of ours) {
      const sheet = packageSheets[`${face.family}/${face.weight}`];
      expect(sheet, `${face.family} ${face.weight}`).toBeTruthy();
      const own = sheet.split('@font-face').slice(1).find((block) => block.includes(`files/${face.file})`));
      expect(own, `${face.file} in the package sheet`).toBeTruthy();
      expect(face.range, face.file).toBe(/unicode-range:\s*([^;]+);/.exec(own!)![1].trim());
    }
  });

  it('is what the theme tokens name first', () => {
    // index.css puts the bundled faces at the head of each stack.
    expect(indexCss).toMatch(/--ide-font-ui:\s*'Instrument Sans'/);
    expect(indexCss).toMatch(/--ide-font-code:\s*'DM Mono'/);
    expect(indexCss).toMatch(/--ide-font-prose:\s*var\(--ide-font-ui\)/);
  });
});

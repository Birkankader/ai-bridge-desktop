/**
 * styles/ledger/fonts.css bundles Mona Sans and Martian Mono for the Ledger view
 * (Settings › Chat & notifications) from the @fontsource-variable packages; the desktop CSP
 * allows no remote font origin.
 *
 * The sheet is trimmed from each package's own standard.css (latin and latin-ext
 * only), so what has to stay true is that it names only those two families, only
 * under `html.ledger`, and that every file and range it quotes is the package's.
 * Every sheet here is read with `?raw`, which vitest.config.ts opts in; an
 * excluded sheet would read as '' and the guards below would fail, not pass.
 */
import { describe, it, expect } from 'vitest';
import fonts from '../../styles/ledger/fonts.css?raw';
import tokens from '../../styles/ledger/tokens.css?raw';
import monaSans from '@fontsource-variable/mona-sans/standard.css?raw';
import martianMono from '@fontsource-variable/martian-mono/standard.css?raw';

interface Face {
  family: string;
  file: string;
  format: string;
  range: string;
}

function faces(sheet: string): Face[] {
  return sheet.split('@font-face').slice(1).map((block) => {
    const src = /url\('?([^')]+\.woff2)'?\)\s*format\('([^']+)'\)/.exec(block);
    return {
      family: /font-family:\s*'([^']+)'/.exec(block)?.[1] ?? '',
      file: (src?.[1] ?? '').replace(/^.*\/files\//, ''),
      format: src?.[2] ?? '',
      range: /unicode-range:\s*([^;]+);/.exec(block)?.[1].trim() ?? '',
    };
  });
}

const packageSheets: Record<string, string> = {
  'Mona Sans Variable': monaSans,
  'Martian Mono Variable': martianMono,
};

const ours = faces(fonts);

describe('styles/ledger/fonts.css', () => {
  it('declares the two Ledger families in latin and latin-ext, and nothing else', () => {
    expect(ours.map((face) => `${face.family} ${face.file}`).sort()).toEqual([
      'Martian Mono Variable martian-mono-latin-ext-standard-normal.woff2',
      'Martian Mono Variable martian-mono-latin-standard-normal.woff2',
      'Mona Sans Variable mona-sans-latin-ext-standard-normal.woff2',
      'Mona Sans Variable mona-sans-latin-standard-normal.woff2',
    ]);
  });

  it('is variable woff2 from the @fontsource-variable packages, never a remote origin', () => {
    for (const face of ours) expect(face.format, face.file).toBe('woff2-variations');
    expect(fonts).not.toMatch(/https?:\/\//);
    expect(fonts.match(/url\('([^']+)'\)/g)!.every((u) => u.startsWith("url('@fontsource-variable/"))).toBe(true);
  });

  it("quotes each face's unicode-range from the package, so a subset is fetched only when a character needs it", () => {
    for (const face of ours) {
      const sheet = packageSheets[face.family];
      expect(sheet, face.family).toBeTruthy();
      const own = sheet.split('@font-face').slice(1).find((block) => block.includes(`files/${face.file})`));
      expect(own, `${face.file} in the package sheet`).toBeTruthy();
      expect(face.range, face.file).toBe(/unicode-range:\s*([^;]+);/.exec(own!)![1].trim());
    }
  });

  it('is named only under html.ledger, ahead of the classic faces as fallbacks', () => {
    // A window in the classic interface never names the families, so it never downloads them.
    expect(tokens).toMatch(/html\.ledger\s*\{[^}]*--ide-font-ui:\s*'Mona Sans Variable',\s*'Instrument Sans'/);
    expect(tokens).toMatch(/html\.ledger\s*\{[^}]*--ide-font-code:\s*'Martian Mono Variable',\s*'DM Mono'/);
  });
});

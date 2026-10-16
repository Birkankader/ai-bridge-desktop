import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, waitFor } from '@testing-library/react';
import { Streamdown } from 'streamdown';
import { math } from '../mathPlugin';
import { code } from '../codePlugin';

/**
 * `$…$` used to be treated as inline math (issue #232). Text that merely
 * mentions a shell variable or a price was swallowed: the dollars disappeared,
 * the span between them was re-rendered as math, and the sentence around it was
 * duplicated on screen — while every non-ASCII character inside (CJK in the
 * original report; Turkish letters such as ğ/ş here) logged a KaTeX
 * `unicodeTextInMathMode` warning.
 */
function renderMarkdown(text: string, plugins: object = { math }) {
  const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
  const { container } = render(
    <Streamdown mode="static" parseIncompleteMarkdown={false} plugins={plugins}>
      {text}
    </Streamdown>,
  );
  return {
    text: container.textContent ?? '',
    katexCount: container.querySelectorAll('[class*="katex"]').length,
    codeBlockCount: container.querySelectorAll('[data-streamdown="code-block-body"]').length,
    warnCount: warn.mock.calls.length,
  };
}

/**
 * Same as [renderMarkdown], but waits for the code highlighter to finish.
 *
 * With `plugins.code` present, Streamdown renders a spinner skeleton in place
 * of the block while the grammar loads, and only then swaps in the real
 * `code-block-body`. Asserting synchronously would read that placeholder — an
 * empty `textContent` — and look like the fence vanished.
 */
async function renderMarkdownWithCode(text: string, plugins: object) {
  const result = renderMarkdown(text, plugins);
  await waitFor(() => {
    expect(document.querySelectorAll('[data-streamdown="code-block-body"]').length)
      .toBeGreaterThan(0);
  });
  const container = document.body;
  return {
    ...result,
    text: container.textContent ?? '',
    katexCount: container.querySelectorAll('[class*="katex"]').length,
    codeBlockCount: container.querySelectorAll('[data-streamdown="code-block-body"]').length,
  };
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe('math plugin — single dollar is not math (issue #232)', () => {
  it('keeps a shell-variable sentence intact instead of duplicating it', () => {
    const source = 'Bakalım $VAR değişken olarak genişletilecek mi (değeri boş). Şablonda $NAME geçiyor.';
    const { text, warnCount } = renderMarkdown(source);

    expect(text).toContain('$VAR');
    expect(text).toContain('$NAME');
    // The clause between the two dollars used to appear three times over.
    expect(text.split('değişken olarak genişletilecek').length - 1).toBe(1);
    expect(warnCount).toBe(0);
  });

  it('does not duplicate text around two dollars on one line', () => {
    const { text, warnCount } = renderMarkdown('Yer tutucu dizgeyi döndürür $a ile bağlanan çift $b özelliğe tek tek uygulanır.');
    expect(text.split('ile bağlanan çift').length - 1).toBe(1);
    expect(warnCount).toBe(0);
  });

  it('leaves a price untouched', () => {
    const { text } = renderMarkdown('Fiyatı $100, indirimden sonra $80.');
    expect(text).toContain('$100');
    expect(text).toContain('$80');
  });

  it('still renders block math written with $$', () => {
    const { katexCount } = renderMarkdown('$$\nE = mc^2\n$$');
    expect(katexCount).toBeGreaterThan(0);
  });

  it('still renders inline math written with \\( \\)', () => {
    const { katexCount } = renderMarkdown('Kütle-enerji denklemi \\(E = mc^2\\) çok ünlüdür.');
    expect(katexCount).toBeGreaterThan(0);
  });
});

/**
 * The cases above render with `plugins={{ math }}` alone, but the chat now
 * passes `{ math, code }` — a syntax highlighter was added for issue #282, and
 * both plugins share one `plugins` object and one markdown pipeline. Re-running
 * the same expectations in that combination is what proves the highlighter did
 * not disturb the `$`-handling those cases were written to protect.
 */
describe('math still behaves once the code highlighter is plugged in (#282)', () => {
  const both = { math, code };

  it('leaves shell variables and prices alone', () => {
    const { text, warnCount } = renderMarkdown(
      'Bakalım $VAR değişken olarak genişletilecek mi (değeri boş). Fiyatı $100.',
      both,
    );

    expect(text).toContain('$VAR');
    expect(text).toContain('$100');
    expect(text.split('değişken olarak genişletilecek').length - 1).toBe(1);
    expect(warnCount).toBe(0);
  });

  it('still renders both math syntaxes', () => {
    expect(renderMarkdown('$$\nE = mc^2\n$$', both).katexCount).toBeGreaterThan(0);
    expect(renderMarkdown('Kütle-enerji denklemi \\(E = mc^2\\) çok ünlüdür.', both).katexCount).toBeGreaterThan(0);
  });

  it('renders math and a fenced code block in one document', async () => {
    // The realistic shape of an answer that explains a formula and then shows
    // code — the two plugins have to coexist within a single parse.
    const source = [
      'Kütle-enerji denklemi \\(E = mc^2\\) çok ünlüdür.',
      '',
      '```python',
      'energy = mass * c ** 2',
      '```',
      '',
      '$$',
      'E = mc^2',
      '$$',
    ].join('\n');

    const { katexCount, codeBlockCount, text } = await renderMarkdownWithCode(source, both);

    expect(katexCount).toBeGreaterThan(0);
    expect(codeBlockCount).toBe(1);
    // The fence must stay code, not get swallowed as math or duplicated.
    expect(text).toContain('energy');
    expect(text.split('energy').length - 1).toBe(1);
  });

  it('does not treat a dollar inside a code fence as math', async () => {
    const source = ['```bash', 'echo "$HOME and $PATH"', '```'].join('\n');
    const { text, katexCount, warnCount } = await renderMarkdownWithCode(source, both);

    expect(text).toContain('$HOME');
    expect(text).toContain('$PATH');
    expect(katexCount).toBe(0);
    expect(warnCount).toBe(0);
  });
});

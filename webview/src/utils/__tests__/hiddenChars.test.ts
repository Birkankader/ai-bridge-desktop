import { describe, expect, it } from 'vitest';
import {
  approvalTexts,
  escapeHiddenChars,
  hasHiddenChars,
  hiddenCharNames,
  splitHiddenChars,
} from '../hiddenChars';

describe('hidden characters', () => {
  it.each([
    0x202a, 0x202b, 0x202c, 0x202d, 0x202e,
    0x2066, 0x2067, 0x2068, 0x2069,
    0x200b, 0x200c, 0x200d,
    0xfeff,
  ])('names U+%s', (code) => {
    const char = String.fromCodePoint(code);
    const name = code.toString(16).toUpperCase().padStart(4, '0');
    expect(hasHiddenChars(`a${char}b`)).toBe(true);
    expect(escapeHiddenChars(`a${char}b`)).toBe(`a\\u${name}b`);
  });

  it('leaves everything else alone', () => {
    const plain = 'rm -rf "./şöñ ذ/日本"    👍';
    expect(hasHiddenChars(plain)).toBe(false);
    expect(escapeHiddenChars(plain)).toBe(plain);
    expect(splitHiddenChars(plain)).toEqual([{ text: plain, hidden: false }]);
    expect(splitHiddenChars('')).toEqual([]);
  });

  it('keeps asking the same question: no state is left between two calls', () => {
    expect(hasHiddenChars('‮')).toBe(true);
    expect(hasHiddenChars('‮')).toBe(true);
  });

  it('cuts a text around its hidden characters and loses nothing', () => {
    expect(splitHiddenChars('‮ab​​c')).toEqual([
      { text: '\\u202E', hidden: true },
      { text: 'ab', hidden: false },
      { text: '\\u200B', hidden: true },
      { text: '\\u200B', hidden: true },
      { text: 'c', hidden: false },
    ]);
  });

  it('lists each one once, in order', () => {
    expect(hiddenCharNames(['a‮b​', '‮', 'plain'])).toEqual(['U+200B', 'U+202E']);
  });

  it('reads the texts that say what runs and not the content of an edit', () => {
    const texts = approvalTexts(
      { command: 'echo a', file_path: 'a.txt', new_string: 'edit ‮' },
      {
        command: 'echo b',
        path: 'b.txt',
        paths: ['c.txt'],
        staged: ['d.txt'],
        files: [{ path: 'e.txt', after: 'edit ‮' }, null],
        arguments: { value: 'mcp' },
        before: 'old ‮',
        after: 'new ‮',
      },
    );
    expect(texts).toEqual(expect.arrayContaining(['echo a', 'a.txt', 'echo b', 'b.txt', 'c.txt', 'd.txt', 'e.txt', '{"value":"mcp"}']));
    expect(hiddenCharNames(texts)).toEqual([]);
  });

  it('tolerates a request whose fields are not the expected shape', () => {
    expect(approvalTexts({ path: ['remote', 'resource'], command: 3 }, null)).toEqual(['remote', 'resource']);
    expect(approvalTexts({}, { files: 'nope' })).toEqual([]);
  });
});

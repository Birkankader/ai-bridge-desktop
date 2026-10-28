import { describe, it, expect } from 'vitest';
import { findMentionAtCaret, formatMention, mentionNeedsQuotes, unquoteMention } from '@/utils/mentionToken';

/**
 * The Claude Code CLI ends an `@` token at whitespace and reads `@"…"` as one token (its quoted
 * form is the regular expression `(^|\s)@"([^"]+)"`), so a path with a space is quoted or the
 * file is never attached.
 */
describe('formatMention', () => {
  it('keeps the plain form for a path without whitespace', () => {
    expect(formatMention('src/App.tsx')).toBe('@src/App.tsx');
    expect(formatMention('D:\\Projects\\postkit\\docs\\notes.md')).toBe('@D:\\Projects\\postkit\\docs\\notes.md');
  });

  it('quotes a path with a space, a tab or a no-break space', () => {
    expect(formatMention('docs/my notes.md')).toBe('@"docs/my notes.md"');
    expect(formatMention('D:\\Projects\\personel website\\docs\\kurulum.md')).toBe(
      '@"D:\\Projects\\personel website\\docs\\kurulum.md"',
    );
    expect(formatMention('a\tb.md')).toBe('@"a\tb.md"');
    expect(formatMention('a\u00a0b.md')).toBe('@"a\u00a0b.md"');
  });

  it('quotes a folder with its trailing separator inside the quotes', () => {
    expect(formatMention('my docs/')).toBe('@"my docs/"');
  });

  it('cannot quote a path that has a quote in it, and leaves it as it is', () => {
    expect(mentionNeedsQuotes('say "hi" now.md')).toBe(false);
    expect(formatMention('say "hi" now.md')).toBe('@say "hi" now.md');
  });
});

describe('unquoteMention', () => {
  it('takes the @ and the quotes off', () => {
    expect(unquoteMention('@src/App.tsx')).toBe('src/App.tsx');
    expect(unquoteMention('@"docs/my notes.md"')).toBe('docs/my notes.md');
    expect(unquoteMention('@"my docs/"')).toBe('my docs/');
  });

  it('is the inverse of formatMention', () => {
    for (const path of ['a.ts', 'my docs/a b.md', 'C:\\Users\\Ada Lovelace\\x.md', 'dir/']) {
      expect(unquoteMention(formatMention(path))).toBe(path);
    }
  });

  it('leaves a lone or unbalanced quote alone', () => {
    expect(unquoteMention('@"')).toBe('"');
    expect(unquoteMention('@"abc')).toBe('"abc');
  });
});

describe('findMentionAtCaret', () => {
  it('reads an unquoted query up to the caret', () => {
    expect(findMentionAtCaret('see @src/Ap', 11)).toEqual({ start: 4, typed: 'src/Ap', query: 'src/Ap', quoted: false });
    expect(findMentionAtCaret('@', 1)).toEqual({ start: 0, typed: '', query: '', quoted: false });
  });

  it('ends an unquoted mention at whitespace, and ignores an email address', () => {
    expect(findMentionAtCaret('@src/App.tsx ', 13)).toBeNull();
    expect(findMentionAtCaret('fred@example.com', 16)).toBeNull();
    expect(findMentionAtCaret('no mention here', 5)).toBeNull();
  });

  it('keeps spaces in the query after @"', () => {
    expect(findMentionAtCaret('@"my do', 7)).toEqual({ start: 0, typed: '"my do', query: 'my do', quoted: true });
    expect(findMentionAtCaret('look at @"Documents/My Pro', 26)).toEqual({
      start: 8,
      typed: '"Documents/My Pro',
      query: 'Documents/My Pro',
      quoted: true,
    });
    expect(findMentionAtCaret('@"', 2)).toEqual({ start: 0, typed: '"', query: '', quoted: true });
  });

  it('ends a quoted mention at the closing quote or the end of the line', () => {
    expect(findMentionAtCaret('@"my docs/a b.md" ', 18)).toBeNull();
    expect(findMentionAtCaret('@"my docs/a b.md"', 17)).toBeNull();
    expect(findMentionAtCaret('@"my\ndocs', 9)).toBeNull();
  });

  it('is in a completed quoted mention only while the caret is before its closing quote', () => {
    expect(findMentionAtCaret('@"my docs/a b.md" more', 9)).toEqual({
      start: 0,
      typed: '"my docs',
      query: 'my docs',
      quoted: true,
    });
  });

  it('does not take an @ inside a quoted path for a new mention', () => {
    expect(findMentionAtCaret('@"C:\\a@b\\c d.md" next', 20)).toBeNull();
  });
});

import { describe, it, expect } from 'vitest';
import { tokenizeMessagePaths, pathFromToken, lineFromToken, isFolderToken, resolveFilePath } from '../tokenizeMessagePaths';

describe('resolveFilePath', () => {
  it('joins a relative path with the working directory into an absolute path', () => {
    expect(resolveFilePath('src/file.ts', '/abs/project')).toBe('/abs/project/src/file.ts');
  });
  it('handles a trailing slash on the working directory without doubling it', () => {
    expect(resolveFilePath('src/file.ts', '/abs/project/')).toBe('/abs/project/src/file.ts');
  });
  it('leaves an already-absolute path unchanged', () => {
    expect(resolveFilePath('/etc/hosts', '/abs/project')).toBe('/etc/hosts');
  });
  it('leaves Windows drive-absolute paths (C:/…, C:\\…) unchanged', () => {
    expect(resolveFilePath('C:/proj/file.ts', '/abs/project')).toBe('C:/proj/file.ts');
    expect(resolveFilePath('C:\\proj\\file.ts', '/abs/project')).toBe('C:\\proj\\file.ts');
  });
  it('returns the relative path unchanged when there is no working directory', () => {
    expect(resolveFilePath('src/file.ts', null)).toBe('src/file.ts');
    expect(resolveFilePath('src/file.ts', undefined)).toBe('src/file.ts');
  });
});

describe('tokenizeMessagePaths', () => {
  it('returns an empty array for an empty string', () => {
    expect(tokenizeMessagePaths('')).toEqual([]);
  });

  it('returns the whole text as a single plain segment when there is no path', () => {
    expect(tokenizeMessagePaths('Hello, world!')).toEqual([
      { text: 'Hello, world!', isPath: false },
    ]);
  });

  it('preserves the plain text around an @path in the middle of a sentence', () => {
    const result = tokenizeMessagePaths('The target is @src/file.ts for this change');
    expect(result).toEqual([
      { text: 'The target is ', isPath: false },
      { text: '@src/file.ts', isPath: true },
      { text: ' for this change', isPath: false },
    ]);
  });

  it('recognizes a line-range token as a single path', () => {
    const result = tokenizeMessagePaths('@src/file.ts#L10-L25 take a look');
    expect(result).toEqual([
      { text: '@src/file.ts#L10-L25', isPath: true },
      { text: ' take a look', isPath: false },
    ]);
  });

  it('recognizes a folder token (trailing slash) as a path', () => {
    const result = tokenizeMessagePaths('@src/utils/ files inside');
    expect(result).toEqual([
      { text: '@src/utils/', isPath: true },
      { text: ' files inside', isPath: false },
    ]);
  });

  it('leaves trailing punctuation out of the token as plain text', () => {
    const result = tokenizeMessagePaths('Look at this file @file.ts.');
    expect(result).toEqual([
      { text: 'Look at this file ', isPath: false },
      { text: '@file.ts', isPath: true },
      { text: '.', isPath: false },
    ]);
  });

  it('excludes several kinds of trailing punctuation', () => {
    const result = tokenizeMessagePaths('(@a.ts), [@b.ts]!');
    expect(result).toEqual([
      { text: '(', isPath: false },
      { text: '@a.ts', isPath: true },
      { text: '), [', isPath: false },
      { text: '@b.ts', isPath: true },
      { text: ']!', isPath: false },
    ]);
  });

  it('returns multiple tokens in order', () => {
    const result = tokenizeMessagePaths('@a.ts and @b.ts');
    expect(result).toEqual([
      { text: '@a.ts', isPath: true },
      { text: ' and ', isPath: false },
      { text: '@b.ts', isPath: true },
    ]);
  });

  it('recognizes a token glued to Hangul text on both sides', () => {
    // Korean "here" + token + "here", with no whitespace around the token.
    const result = tokenizeMessagePaths('\uC5EC\uAE30@src/app.ts\uC5EC\uAE30');
    // '@' matches even without a whitespace boundary. The non-space run may also
    // absorb the trailing Hangul, but Hangul is rare in paths, so the token simply
    // absorbs every non-space character after '@'.
    expect(result[0]).toEqual({ text: '\uC5EC\uAE30', isPath: false });
    expect(result[1].isPath).toBe(true);
    expect(result[1].text.startsWith('@src/app.ts')).toBe(true);
  });

  it('does not treat a bare @ as a token', () => {
    const result = tokenizeMessagePaths('email a@ end');
    expect(result).toEqual([{ text: 'email a@ end', isPath: false }]);
  });

  it('preserves newlines', () => {
    const result = tokenizeMessagePaths('first line @a.ts\nsecond line');
    expect(result).toEqual([
      { text: 'first line ', isPath: false },
      { text: '@a.ts', isPath: true },
      { text: '\nsecond line', isPath: false },
    ]);
  });
});

describe('pathFromToken', () => {
  it('strips the @ prefix', () => {
    expect(pathFromToken('@src/file.ts')).toBe('src/file.ts');
  });

  it('strips a line range (#L..-L..)', () => {
    expect(pathFromToken('@src/file.ts#L10-L25')).toBe('src/file.ts');
  });

  it('strips a single-line anchor (#L..)', () => {
    expect(pathFromToken('@src/file.ts#L10')).toBe('src/file.ts');
  });

  it('strips column anchors (#L..C..) as well', () => {
    expect(pathFromToken('@src/file.ts#L10C5')).toBe('src/file.ts');
    expect(pathFromToken('@src/file.ts#L10C5-L20C15')).toBe('src/file.ts');
  });

  it('keeps the trailing slash of a folder', () => {
    expect(pathFromToken('@src/utils/')).toBe('src/utils/');
  });

  it('handles a token without @', () => {
    expect(pathFromToken('src/file.ts')).toBe('src/file.ts');
  });
});

describe('lineFromToken', () => {
  it('returns the line number from #L10', () => {
    expect(lineFromToken('@src/file.ts#L10')).toBe(10);
  });

  it('returns the start line for a #L10-L25 range', () => {
    expect(lineFromToken('@src/file.ts#L10-L25')).toBe(10);
  });

  it('returns the line number for a #L10C5 column anchor too', () => {
    expect(lineFromToken('@src/file.ts#L10C5')).toBe(10);
  });

  it('returns undefined when there is no line anchor', () => {
    expect(lineFromToken('@src/file.ts')).toBeUndefined();
  });

  it('returns undefined for a folder token', () => {
    expect(lineFromToken('@src/utils/')).toBeUndefined();
  });
});

describe('a quoted mention, @"path with spaces" (the form the composer writes for a path with whitespace)', () => {
  it('is one path token, spaces and all, with the text around it plain', () => {
    expect(tokenizeMessagePaths('read @"D:\\Documents\\My Projects\\site\\docs\\kurulum.md" please')).toEqual([
      { text: 'read ', isPath: false },
      { text: '@"D:\\Documents\\My Projects\\site\\docs\\kurulum.md"', isPath: true },
      { text: ' please', isPath: false },
    ]);
  });

  it('keeps a trailing dot or a folder slash inside the quotes', () => {
    expect(tokenizeMessagePaths('see @"my docs/notes." and @"my docs/"')).toEqual([
      { text: 'see ', isPath: false },
      { text: '@"my docs/notes."', isPath: true },
      { text: ' and ', isPath: false },
      { text: '@"my docs/"', isPath: true },
    ]);
  });

  it('still reads the plain form next to it', () => {
    expect(tokenizeMessagePaths('@a.ts and @"b c.ts"')).toEqual([
      { text: '@a.ts', isPath: true },
      { text: ' and ', isPath: false },
      { text: '@"b c.ts"', isPath: true },
    ]);
  });

  it('gives the path inside the quotes to the chip: no @, no quotes, no line anchor', () => {
    expect(pathFromToken('@"my docs/a b.md"')).toBe('my docs/a b.md');
    expect(pathFromToken('@"my docs/a b.md#L12"')).toBe('my docs/a b.md');
    expect(lineFromToken('@"my docs/a b.md#L12-L20"')).toBe(12);
    expect(lineFromToken('@"my docs/a b.md"')).toBeUndefined();
    expect(isFolderToken('@"my docs/"')).toBe(true);
    expect(isFolderToken('@"my docs/a b.md"')).toBe(false);
  });
});

import { describe, expect, it, vi } from 'vitest';
import type { ILink, Terminal } from '@xterm/xterm';
import { findTerminalLinks, terminalLinkProvider, terminalSelectionForChat } from '../terminalLinks';

const targets = (text: string) => findTerminalLinks(text).map(match => match.target);
const spans = (text: string) => findTerminalLinks(text).map(match => text.slice(match.start, match.end));

describe('findTerminalLinks', () => {
  it('finds web links without what the sentence put around them', () => {
    expect(spans('see https://example.com/a?b=1, then')).toEqual(['https://example.com/a?b=1']);
    expect(spans('(http://localhost:5173/)')).toEqual(['http://localhost:5173/']);
    expect(spans('docs: https://example.com/a_(b).')).toEqual(['https://example.com/a_(b)']);
    expect(targets('https://example.com')).toEqual([{ kind: 'url', url: 'https://example.com' }]);
  });

  it('does not read a path inside a URL', () => {
    expect(targets('https://example.com/src/app.ts:12')).toEqual([{ kind: 'url', url: 'https://example.com/src/app.ts:12' }]);
  });

  it('reads the places compilers and test runners print', () => {
    expect(targets('src/app.ts:12:3 error')).toEqual([{ kind: 'file', path: 'src/app.ts', line: 12, column: 3 }]);
    expect(targets('src/app.ts(12,3): error TS2307')).toEqual([{ kind: 'file', path: 'src/app.ts', line: 12, column: 3 }]);
    expect(targets('at C:\\work\\app.rs:40')).toEqual([{ kind: 'file', path: 'C:\\work\\app.rs', line: 40 }]);
    expect(targets('main.rs:9')).toEqual([{ kind: 'file', path: 'main.rs', line: 9 }]);
  });

  it('reads rooted and relative paths', () => {
    expect(targets('/usr/local/bin/node')).toEqual([{ kind: 'file', path: '/usr/local/bin/node' }]);
    expect(targets('./run')).toEqual([{ kind: 'file', path: './run' }]);
    expect(targets('../a/b.txt')).toEqual([{ kind: 'file', path: '../a/b.txt' }]);
    expect(spans('wrote src/app.ts.')).toEqual(['src/app.ts']);
  });

  it('leaves ordinary words, versions, times and switches alone', () => {
    for (const text of ['node.js is fine', 'and/or', 'version 1.2.3', '12:30:45', 'cmd /c dir', 'a.b.c 3.14', 'origin/main']) {
      expect(targets(text)).toEqual([]);
    }
  });

  it('keeps several links in order', () => {
    expect(spans('src/a.ts:1 and https://example.com and src/b.ts:2')).toEqual(['src/a.ts:1', 'https://example.com', 'src/b.ts:2']);
  });
});

describe('terminalSelectionForChat', () => {
  it('fences the selection without the padding a terminal row carries', () => {
    expect(terminalSelectionForChat('one   \r\ntwo  \n\n')).toBe('```text\none\ntwo\n```');
  });

  it('uses a fence its own backticks cannot close', () => {
    expect(terminalSelectionForChat('a ``` b')).toBe('````text\na ``` b\n````');
  });
});

/** A buffer of one logical line wrapped over rows of `width` cells, starting at row 0. */
function fakeTerminal(text: string, width: number): Terminal {
  const rows: string[] = [];
  for (let at = 0; at < text.length; at += width) rows.push(text.slice(at, at + width));
  const getLine = (y: number) => {
    const row = rows[y];
    if (row === undefined) return undefined;
    return {
      isWrapped: y > 0,
      length: row.length,
      getCell: (x: number) => ({ getChars: () => row[x] ?? '', getWidth: () => 1 }),
    };
  };
  return { buffer: { active: { getLine } } } as unknown as Terminal;
}

function linksOn(term: Terminal, row: number, open = vi.fn(), hover = vi.fn()) {
  let links: ILink[] | undefined;
  terminalLinkProvider(term, { open, hover }).provideLinks(row, (found) => {
    links = found;
  });
  return links ?? [];
}

describe('terminalLinkProvider', () => {
  it('answers with 1-based cells, also for a link wrapped over two rows', () => {
    const term = fakeTerminal('open https://example.com/x now', 12);
    for (const row of [1, 2, 3]) {
      const [link] = linksOn(term, row);
      expect(link.text).toBe('https://example.com/x');
      expect(link.range).toEqual({ start: { x: 6, y: 1 }, end: { x: 2, y: 3 } });
    }
  });

  it('leaves out a link that is not on the row xterm asked about', () => {
    const term = fakeTerminal('https://a.io and more words', 10);
    expect(linksOn(term, 3)).toEqual([]);
  });

  it('follows a link only with Ctrl or Cmd held; a plain click stays the terminal\'s', () => {
    const open = vi.fn();
    const [link] = linksOn(fakeTerminal('https://a.io', 40), 1, open);
    link.activate(new MouseEvent('click'), link.text);
    expect(open).not.toHaveBeenCalled();
    link.activate(new MouseEvent('click', { ctrlKey: true }), link.text);
    link.activate(new MouseEvent('click', { metaKey: true }), link.text);
    expect(open).toHaveBeenCalledTimes(2);
    expect(open).toHaveBeenCalledWith({ kind: 'url', url: 'https://a.io' });
  });
});

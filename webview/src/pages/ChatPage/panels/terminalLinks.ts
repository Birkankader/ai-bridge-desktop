import type { IBufferLine, IBufferRange, ILink, ILinkProvider, Terminal } from '@xterm/xterm';

/** Something in a terminal line a click can follow. */
export type TerminalLinkTarget =
  | { kind: 'url'; url: string }
  | { kind: 'file'; path: string; line?: number; column?: number };

export interface TerminalLinkMatch {
  /** Where it is in the text, end exclusive. */
  start: number;
  end: number;
  target: TerminalLinkTarget;
}

const URL_PATTERN = /\bhttps?:\/\/[^\s<>"'`]+/gi;
/**
 * A path a program printed: drive-rooted, rooted, `./` or `../`, or `a/b`, with what
 * compilers add after it (`:12`, `:12:3`, `(12,3)`). A bare word with a dot is only
 * a path when a line number says so, or `node.js` in a sentence would be a link.
 */
const PATH_PATTERN = /(?<![\w./\\:-])((?:[A-Za-z]:[\\/]|\.{0,2}[\\/])?[\w.@+-]+(?:[\\/][\w.@+-]+)*)(?::(\d+)(?::(\d+))?|\((\d+),(\d+)\))?/g;
/** What a sentence or markup puts after a URL, not part of it. */
const URL_TAIL = /[.,;:!?'"]+$/;

function trimUrl(raw: string): string {
  let url = raw.replace(URL_TAIL, '');
  // A closing bracket belongs to the URL only when it also opened there.
  for (const [open, close] of [['(', ')'], ['[', ']'], ['{', '}']]) {
    while (url.endsWith(close) && url.split(open).length < url.split(close).length) {
      url = url.slice(0, -1).replace(URL_TAIL, '');
    }
  }
  return url;
}

function looksLikeFile(path: string, hasLine: boolean): boolean {
  const separators = path.match(/[\\/]/g)?.length ?? 0;
  // `C:\x`, `./x`, `../x` and `/a/b` say they are paths. `/c` alone is a Windows switch.
  const rooted = /^(?:[A-Za-z]:[\\/]|\.{1,2}[\\/])/.test(path) || (/^[\\/]/.test(path) && separators > 1);
  if (rooted) return true;
  const last = path.split(/[\\/]/).pop() ?? '';
  // Not a version, a date or a dotted number; a real name has a letter in its extension.
  const named = /\.[A-Za-z][\w-]*$/.test(last);
  if (!named) return separators > 0 && hasLine;
  return separators > 0 || hasLine;
}

/** The links in one line of terminal text, in order. Pure, so it can be tested without a terminal. */
export function findTerminalLinks(text: string): TerminalLinkMatch[] {
  const matches: TerminalLinkMatch[] = [];
  // A URL holds slashes and dots of its own: blank it out before looking for paths.
  let rest = text;
  for (const match of text.matchAll(URL_PATTERN)) {
    const url = trimUrl(match[0]);
    matches.push({ start: match.index, end: match.index + url.length, target: { kind: 'url', url } });
    rest = rest.slice(0, match.index) + ' '.repeat(match[0].length) + rest.slice(match.index + match[0].length);
  }
  for (const match of rest.matchAll(PATH_PATTERN)) {
    const [whole, written, line, column, parenLine, parenColumn] = match;
    const lineNumber = line ?? parenLine;
    const columnNumber = column ?? parenColumn;
    // The full stop of a sentence is not part of the name.
    const path = lineNumber === undefined ? written.replace(/\.+$/, '') : written;
    if (!path || !looksLikeFile(path, lineNumber !== undefined)) continue;
    matches.push({
      start: match.index,
      end: match.index + (lineNumber === undefined ? path.length : whole.length),
      target: {
        kind: 'file',
        path,
        ...(lineNumber ? { line: Number(lineNumber) } : {}),
        ...(columnNumber ? { column: Number(columnNumber) } : {}),
      },
    });
  }
  return matches.sort((a, b) => a.start - b.start);
}

/** Selected terminal text as the draft gets it: a fence that its own backticks cannot close. */
export function terminalSelectionForChat(selection: string): string {
  const text = selection.split(/\r?\n/).map(line => line.trimEnd()).join('\n').replace(/^\n+|\n+$/g, '');
  const longest = Math.max(2, ...(text.match(/`+/g) ?? []).map(run => run.length));
  const fence = '`'.repeat(longest + 1);
  return `${fence}text\n${text}\n${fence}`;
}

interface Cell { x: number; y: number }

/**
 * One logical line, however many rows it wrapped over, with the cell each string
 * offset sits in. A wide character takes two cells and a combining one takes two
 * string units, so an offset is not a column.
 */
function logicalLine(term: Terminal, row: number): { text: string; cells: Cell[] } | null {
  const buffer = term.buffer.active;
  let first = row;
  while (first > 0 && buffer.getLine(first)?.isWrapped) first--;
  let last = row;
  while (buffer.getLine(last + 1)?.isWrapped) last++;
  let text = '';
  const cells: Cell[] = [];
  for (let y = first; y <= last; y++) {
    const line: IBufferLine | undefined = buffer.getLine(y);
    if (!line) return null;
    for (let x = 0; x < line.length; x++) {
      const cell = line.getCell(x);
      if (!cell || cell.getWidth() === 0) continue;
      const chars = cell.getChars() || ' ';
      for (let unit = 0; unit < chars.length; unit++) cells.push({ x, y });
      text += chars;
    }
  }
  return { text, cells };
}

function rangeOf(cells: Cell[], start: number, end: number): IBufferRange | null {
  const from = cells[start];
  const to = cells[end - 1];
  if (!from || !to) return null;
  // Both 1-based and inclusive.
  return { start: { x: from.x + 1, y: from.y + 1 }, end: { x: to.x + 1, y: to.y + 1 } };
}

/** xterm's link provider over {@link findTerminalLinks}: Ctrl or Cmd and a click follows a link. */
export function terminalLinkProvider(term: Terminal, handlers: {
  open: (target: TerminalLinkTarget) => void;
  hover: (over: boolean) => void;
}): ILinkProvider {
  return {
    provideLinks(row, callback) {
      // xterm asks with a 1-based row.
      const line = logicalLine(term, row - 1);
      if (!line) return callback(undefined);
      const links: ILink[] = [];
      for (const match of findTerminalLinks(line.text)) {
        const range = rangeOf(line.cells, match.start, match.end);
        if (!range || range.start.y > row || range.end.y < row) continue;
        links.push({
          range,
          text: line.text.slice(match.start, match.end),
          activate(event) {
            if (event.ctrlKey || event.metaKey) handlers.open(match.target);
          },
          hover: () => handlers.hover(true),
          leave: () => handlers.hover(false),
        });
      }
      callback(links.length ? links : undefined);
    },
  };
}

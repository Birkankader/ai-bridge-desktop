/**
 * What people wrote on the office's whiteboards: short notes the office server keeps for everyone, each
 * with who wrote it, drawn on the board in the room as if by hand. A board has two faces, each with notes
 * of its own. The rules against abuse are the server's; a board is read here as this version draws it, and
 * laid out in rows and columns so that every note can be read from in front of it. Pure numbers but for
 * {@link drawNotes}.
 */

/** The catalog's id of the thing people write on. */
export const WHITEBOARD = 'furniture.whiteboard';

export const PENS = ['black', 'blue', 'red', 'green'] as const;
export type Pen = typeof PENS[number];
export const PEN_COLORS: Readonly<Record<Pen, string>> = { black: '#23262d', blue: '#2458c9', red: '#c93a34', green: '#23854a' };

/** The faces of a whiteboard: the front looks the way the thing is turned. */
export const SIDES = ['front', 'back'] as const;
export type BoardSide = typeof SIDES[number];

export interface BoardNote {
  id: number;
  /** The id of the whiteboard it is on, and which of its faces. */
  board: number;
  side: BoardSide;
  /** The person id and the name of whoever wrote it. */
  by: string;
  name: string;
  text: string;
  pen: Pen;
  /** When, in ms on the office server's clock. */
  at: number;
  /** Whether the user may wipe it off. */
  erasable: boolean;
}

/** The whiteboards of the office, and what the server lets on them. */
export interface Board {
  maxChars: number;
  /** The most notes on one face of a whiteboard, and of one person on all of them. */
  maxNotes: number;
  maxEach: number;
  /** Days a note stays. */
  days: number;
  /** Whether both faces are written on; an older server keeps notes on the front alone. */
  sides: boolean;
  notes: BoardNote[];
}

/** What the user does at a whiteboard, as the office server is asked it. */
export type BoardAction =
  | { action: 'write'; board: number; side: BoardSide; text: string; pen: Pen }
  | { action: 'erase' | 'report'; id: number };

function whole(value: unknown, otherwise: number): number {
  return typeof value === 'number' && Number.isInteger(value) && value > 0 ? value : otherwise;
}

/** The view's whiteboards, or null while nobody can write: an older server, or one whose admin turned it off. */
export function readBoard(value: unknown): Board | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const { maxChars, maxNotes, maxEach, days, notes, back } = value as Record<string, unknown>;
  return {
    maxChars: whole(maxChars, 80), maxNotes: whole(maxNotes, 8), maxEach: whole(maxEach, 3), days: whole(days, 7),
    sides: Array.isArray(back), notes: [...readNotes(notes, 'front'), ...readNotes(back, 'back')],
  };
}

function readNotes(value: unknown, side: BoardSide): BoardNote[] {
  return (Array.isArray(value) ? value : []).flatMap((entry: unknown): BoardNote[] => {
    if (!entry || typeof entry !== 'object') return [];
    const { id, board, by, name, text, pen, at, erasable } = entry as Record<string, unknown>;
    if (whole(id, 0) === 0 || whole(board, 0) === 0 || typeof text !== 'string' || text === '') return [];
    const who = typeof by === 'string' ? by : '';
    return [{
      id: id as number, board: board as number, side, by: who, name: typeof name === 'string' && name ? name : who, text,
      pen: PENS.find(known => known === pen) ?? 'black', at: typeof at === 'number' ? at : 0, erasable: erasable === true,
    }];
  });
}

/** The notes on one face of a whiteboard, the oldest first. */
export function notesOn(board: Board, id: number, side: BoardSide): BoardNote[] {
  return board.notes.filter(note => note.board === id && note.side === side).sort((a, b) => a.at - b.at || a.id - b.id);
}

/** The board's face as it is drawn, in pixels: as wide to its height as the panel in the room. */
export const FACE = { width: 1136, height: 696 } as const;
const MARGIN = 34;
const GAP = 26;
const BIGGEST = 84;
const SMALLEST = 22;
/** A line's height and the name's size, as a share of the text's. */
const LINE = 1.28;
const NAME = 0.52;
/** The hand notes are written in, in the room and in the page's own view of the board. */
export const HAND = '"Segoe Print", "Bradley Hand", "Chalkboard SE", "Comic Sans MS", cursive';

/** How wide a text is in letters `size` pixels high. */
export type Measure = (text: string, size: number) => number;

export interface PlacedNote {
  note: BoardNote;
  /** Its cell's left edge and the top of its first line. */
  x: number;
  y: number;
  width: number;
  size: number;
  lines: string[];
  /** A hand never writes quite straight, radians. */
  tilt: number;
}

/** A text in lines at most `width` wide; a word longer than a line is cut. */
export function wrapText(text: string, width: number, size: number, measure: Measure): string[] {
  const lines: string[] = [];
  let line = '';
  for (const word of text.split(' ')) {
    let rest = word;
    const longer = line ? `${line} ${rest}` : rest;
    if (measure(longer, size) <= width) {
      line = longer;
      continue;
    }
    if (line) lines.push(line);
    while (measure(rest, size) > width) {
      const letters = [...rest];
      let fits = 1;
      while (fits < letters.length && measure(letters.slice(0, fits + 1).join(''), size) <= width) fits += 1;
      if (fits === letters.length) break;
      lines.push(letters.slice(0, fits).join(''));
      rest = letters.slice(fits).join('');
    }
    line = rest;
  }
  if (line) lines.push(line);
  return lines;
}

/** Where each note goes and how big it is written: as big as its cell lets it, in one column or two. */
export function layoutNotes(notes: readonly BoardNote[], measure: Measure): PlacedNote[] {
  if (notes.length === 0) return [];
  const cols = notes.length > 2 ? 2 : 1;
  const rows = Math.ceil(notes.length / cols);
  const width = (FACE.width - 2 * MARGIN - (cols - 1) * GAP) / cols;
  const height = (FACE.height - 2 * MARGIN - (rows - 1) * GAP) / rows;
  return notes.map((note, i) => {
    let size = BIGGEST;
    let lines = wrapText(note.text, width, size, measure);
    while (size > SMALLEST && (lines.length * LINE + NAME * LINE) * size > height) {
      size -= 2;
      lines = wrapText(note.text, width, size, measure);
    }
    const used = (lines.length * LINE + NAME * LINE) * size;
    return {
      note, width, size, lines,
      x: MARGIN + (i % cols) * (width + GAP),
      y: MARGIN + Math.floor(i / cols) * (height + GAP) + Math.max(0, height - used) / 2,
      tilt: (((note.id * 37) % 11) - 5) * 0.0032,
    };
  });
}

/** Draws the notes on a whiteboard's face, each with the name of whoever wrote it. */
export function drawNotes(context: CanvasRenderingContext2D, notes: readonly BoardNote[]): void {
  context.fillStyle = '#fbfbf8';
  context.fillRect(0, 0, FACE.width, FACE.height);
  context.textBaseline = 'top';
  const measure: Measure = (text, size) => {
    context.font = `${size}px ${HAND}`;
    return context.measureText(text).width;
  };
  for (const { note, x, y, size, lines, tilt } of layoutNotes(notes, measure)) {
    context.save();
    context.translate(x, y);
    context.rotate(tilt);
    context.fillStyle = PEN_COLORS[note.pen];
    context.font = `${size}px ${HAND}`;
    lines.forEach((line, i) => context.fillText(line, 0, i * size * LINE));
    context.globalAlpha = 0.62;
    context.font = `${size * NAME}px ${HAND}`;
    context.fillText(`— ${note.name}`, size * 0.4, lines.length * size * LINE);
    context.restore();
  }
}

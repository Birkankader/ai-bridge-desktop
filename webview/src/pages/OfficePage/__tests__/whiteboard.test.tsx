import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import '@/i18n';
import { FACE, layoutNotes, notesOn, readBoard, wrapText, type Board, type BoardNote, type BoardSide, type Measure } from '../room/whiteboard';
import { WhiteboardDialog } from '../WhiteboardDialog';

/** Every letter half as wide as it is high. */
const measure: Measure = (text, size) => [...text].length * size * 0.5;

function note(id: number, more: Partial<BoardNote> = {}): BoardNote {
  return { id, board: 12, side: 'front', by: 'can', name: 'Can', text: `note ${id}`, pen: 'blue', at: id * 1000, erasable: false, ...more };
}

function boardOf(...notes: BoardNote[]): Board {
  return { maxChars: 20, maxNotes: 4, maxEach: 2, days: 7, sides: true, notes };
}

describe('the whiteboards of the view', () => {
  it('are none from a server that keeps none', () => {
    for (const value of [undefined, null, [], 'x']) expect(readBoard(value)).toBeNull();
  });

  it('are read as this version draws them, leaving out what it cannot read', () => {
    const read = readBoard({
      maxChars: 80, maxNotes: 8, maxEach: 3, days: 7,
      notes: [
        { id: 2, board: 12, by: 'a', name: 'Ay\u015fe', text: 'Selam', pen: 'red', at: 5, erasable: true },
        { id: 3, board: 12, by: 'b', text: 'Hi', pen: 'gold', at: 4 },
        { id: 0, board: 12, text: 'no id' }, { id: 4, board: 12, text: '' }, null,
      ],
    });
    expect(read?.notes).toEqual([
      { id: 2, board: 12, side: 'front', by: 'a', name: 'Ay\u015fe', text: 'Selam', pen: 'red', at: 5, erasable: true },
      { id: 3, board: 12, side: 'front', by: 'b', name: 'b', text: 'Hi', pen: 'black', at: 4, erasable: false },
    ]);
    expect(read && notesOn(read, 12, 'front').map(({ id }) => id)).toEqual([3, 2]);
    expect(read && notesOn(read, 13, 'front')).toEqual([]);
    expect(read?.sides, 'a server from before the back').toBe(false);
  });

  it('have notes on their back too from a server that keeps them', () => {
    const read = readBoard({ notes: [{ id: 1, board: 12, by: 'a', text: 'here' }], back: [{ id: 2, board: 12, by: 'a', text: 'there' }] });
    expect(read?.sides).toBe(true);
    expect(read && notesOn(read, 12, 'front').map(({ text }) => text)).toEqual(['here']);
    expect(read && notesOn(read, 12, 'back').map(({ text }) => text)).toEqual(['there']);
  });
});

describe('notes on a whiteboard', () => {
  it('wrap at words, and a word longer than a line is cut', () => {
    expect(wrapText('one two three', 40, 10, measure)).toEqual(['one two', 'three']);
    expect(wrapText('abcdefghijkl mn', 25, 10, measure)).toEqual(['abcde', 'fghij', 'kl mn']);
  });

  it('all fit on the board, the longest and the most of them, as big as they can be', () => {
    const long = 'W'.repeat(80);
    for (const count of [1, 2, 3, 8]) {
      const placed = layoutNotes(Array.from({ length: count }, (_, i) => note(i + 1, { text: long })), measure);
      expect(placed).toHaveLength(count);
      for (const { x, y, width, size, lines } of placed) {
        expect(lines.join('')).toBe(long);
        expect(size).toBeGreaterThanOrEqual(22);
        expect(x + width).toBeLessThanOrEqual(FACE.width);
        expect(y + (lines.length + 0.52) * 1.28 * size).toBeLessThanOrEqual(FACE.height);
      }
    }
    expect(layoutNotes([note(1, { text: 'Hi' })], measure)[0].size).toBe(84);
    expect(layoutNotes([], measure)).toEqual([]);
  });
});

describe('WhiteboardDialog', () => {
  const show = (board: Board, onAct = vi.fn(async () => null as string | null), side: BoardSide = 'front') => {
    const onSide = vi.fn();
    render(<WhiteboardDialog board={board} id={12} side={side} me="me" locale="en" blocked={null} onSide={onSide} onAct={onAct} onClose={vi.fn()} />);
    return { onAct, onSide };
  };

  it('shows one face at a time, writes on it and turns to the other', async () => {
    const { onAct, onSide } = show(boardOf(note(1, { text: 'on the front' }), note(2, { text: 'behind', side: 'back' })), undefined, 'back');
    expect(screen.getByText('behind')).toBeInTheDocument();
    expect(screen.queryByText('on the front')).toBeNull();
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'hello' } });
    fireEvent.click(screen.getByRole('button', { name: 'Write' }));
    await waitFor(() => expect(onAct).toHaveBeenCalledWith({ action: 'write', board: 12, side: 'back', text: 'hello', pen: 'black' }));
    fireEvent.click(screen.getByRole('tab', { name: /Front/ }));
    expect(onSide).toHaveBeenCalledWith('front');
  });

  it('has room on one face while the other is full', () => {
    show(boardOf(...[1, 2, 3, 4].map(id => note(id))), undefined, 'back');
    expect(screen.getByRole('textbox')).toBeEnabled();
  });

  it('has no other face with a server that keeps none', () => {
    show({ ...boardOf(note(1)), sides: false });
    expect(screen.queryByRole('tab')).toBeNull();
  });

  it('writes a note in the chosen pen and empties the field', async () => {
    const { onAct } = show(boardOf(note(1)));
    const field = screen.getByRole('textbox');
    fireEvent.click(screen.getByRole('radio', { name: 'Red' }));
    fireEvent.change(field, { target: { value: '  Good morning  ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Write' }));
    await waitFor(() => expect(field).toHaveValue(''));
    expect(onAct).toHaveBeenCalledWith({ action: 'write', board: 12, side: 'front', text: 'Good morning', pen: 'red' });
  });

  it('keeps what was typed and says why when it is refused', async () => {
    show(boardOf(), vi.fn(async () => 'That word does not go on the board.'));
    const field = screen.getByRole('textbox');
    fireEvent.change(field, { target: { value: 'something' } });
    fireEvent.click(screen.getByRole('button', { name: 'Write' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('That word does not go on the board.');
    expect(field).toHaveValue('something');
  });

  it('takes no note that is too long, none on a full board and no more than one may have', () => {
    show(boardOf());
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'x'.repeat(21) } });
    expect(screen.getByRole('button', { name: 'Write' })).toBeDisabled();
    expect(screen.getByText('21/20')).toBeInTheDocument();
  });

  it('says so when the user has as many notes as they may, on whichever board', () => {
    show(boardOf(note(1, { by: 'me', board: 13 }), note(2, { by: 'me', erasable: true })));
    expect(screen.getByRole('textbox')).toBeDisabled();
    expect(screen.getByRole('alert')).toHaveTextContent('2 notes');
  });

  it('wipes off one\u2019s own and reports someone else\u2019s once', async () => {
    const { onAct } = show(boardOf(note(1, { by: 'me', name: 'Me', erasable: true, text: 'mine' }), note(2)));
    expect(screen.getByText('You')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Wipe off: mine' }));
    await waitFor(() => expect(onAct).toHaveBeenCalledWith({ action: 'erase', id: 1 }));
    const report = screen.getByRole('button', { name: 'Report the note of Can' });
    await waitFor(() => expect(report).toBeEnabled());
    fireEvent.click(report);
    expect(await screen.findByRole('button', { name: 'The note of Can is reported' })).toBeDisabled();
    expect(onAct).toHaveBeenLastCalledWith({ action: 'report', id: 2 });
    expect(screen.queryByRole('button', { name: /Report the note of Me/ })).toBeNull();
  });
});

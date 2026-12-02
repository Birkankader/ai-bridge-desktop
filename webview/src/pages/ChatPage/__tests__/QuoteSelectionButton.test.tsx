import { useRef } from 'react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { INSERT_INTO_COMPOSER_EVENT, type InsertIntoComposerDetail } from '../ChatInput/composerEvents';
import { QuoteSelectionButton, quotableSelection } from '../QuoteSelectionButton';
import { ADD_TO_NOTES_EVENT, type AddToNotesDetail } from '../panels/notesStore';

function Transcript() {
  const ref = useRef<HTMLDivElement>(null);
  return (
    <>
      <div ref={ref} data-testid="transcript">
        <div data-message-uuid="one"><p data-testid="first">first line</p></div>
        <div data-message-uuid="two"><p data-testid="second">second line</p></div>
        <p data-testid="between">not a message</p>
      </div>
      <div data-message-uuid="elsewhere"><p data-testid="outside">another transcript</p></div>
      <QuoteSelectionButton transcript={ref} />
    </>
  );
}

function select(from: string, to = from) {
  const range = document.createRange();
  range.setStart(screen.getByTestId(from).firstChild!, 0);
  range.setEnd(screen.getByTestId(to).firstChild!, screen.getByTestId(to).textContent!.length);
  const selection = document.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
  return selection;
}

beforeAll(() => {
  // jsdom lays nothing out.
  Range.prototype.getBoundingClientRect = () => ({ top: 200, bottom: 220, left: 100, width: 40 }) as DOMRect;
});

afterEach(() => {
  document.getSelection()?.removeAllRanges();
});

describe('quoting a selection', () => {
  it('takes a selection inside messages of this transcript, and no other', () => {
    render(<Transcript />);
    const root = screen.getByTestId('transcript');
    expect(quotableSelection(select('first'), root)).toBe('first line');
    expect(quotableSelection(select('first', 'second'), root)).toContain('second line');
    expect(quotableSelection(select('between'), root)).toBeNull();
    expect(quotableSelection(select('first', 'between'), root)).toBeNull();
    expect(quotableSelection(select('outside'), root)).toBeNull();
    document.getSelection()!.removeAllRanges();
    expect(quotableSelection(document.getSelection(), root)).toBeNull();
    expect(quotableSelection(select('first'), null)).toBeNull();
  });

  it('waits for the mouse to come up, then adds the text to the composer as a quote and clears the selection', () => {
    render(<Transcript />);
    const inserted = vi.fn();
    const listener = (event: Event) => inserted((event as CustomEvent<InsertIntoComposerDetail>).detail.text);
    window.addEventListener(INSERT_INTO_COMPOSER_EVENT, listener);

    fireEvent.mouseDown(screen.getByTestId('first'));
    select('first');
    act(() => {
      document.dispatchEvent(new Event('selectionchange'));
    });
    expect(screen.queryByRole('button', { name: 'Quote' })).toBeNull();

    fireEvent.mouseUp(screen.getByTestId('first'));
    const button = screen.getByRole('button', { name: 'Quote' });
    const toolbar = screen.getByRole('toolbar', { name: 'Selected text' });
    expect(toolbar.style.top).toBe('166px');
    expect(toolbar.style.left).toBe('120px');

    // Pressing the button keeps the selection and the button itself.
    expect(fireEvent.mouseDown(button)).toBe(false);
    expect(screen.getByRole('button', { name: 'Quote' })).toBe(button);
    fireEvent.mouseUp(button);
    fireEvent.click(screen.getByRole('button', { name: 'Quote' }));

    expect(inserted).toHaveBeenCalledWith('> first line\n\n');
    expect(document.getSelection()!.isCollapsed).toBe(true);
    expect(screen.queryByRole('button', { name: 'Quote' })).toBeNull();
    window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, listener);
  });

  it('keeps the selection in the notes beside quoting it', () => {
    render(<Transcript />);
    const added = vi.fn();
    const listener = (event: Event) => added((event as CustomEvent<AddToNotesDetail>).detail);
    window.addEventListener(ADD_TO_NOTES_EVENT, listener);
    select('second');
    act(() => {
      document.dispatchEvent(new Event('selectionchange'));
    });
    fireEvent.click(screen.getByRole('button', { name: 'Add to notes' }));
    window.removeEventListener(ADD_TO_NOTES_EVENT, listener);
    expect(added).toHaveBeenCalledWith({ text: 'second line' });
    expect(screen.queryByRole('toolbar')).toBeNull();
  });

  it('follows a selection made from the keyboard and leaves when it is gone', () => {
    render(<Transcript />);
    select('second');
    act(() => {
      document.dispatchEvent(new Event('selectionchange'));
    });
    expect(screen.getByRole('button', { name: 'Quote' })).toBeInTheDocument();
    document.getSelection()!.removeAllRanges();
    act(() => {
      document.dispatchEvent(new Event('selectionchange'));
    });
    expect(screen.queryByRole('button', { name: 'Quote' })).toBeNull();
  });
});

/**
 * Line notes are UI state that becomes the text of "Reject and explain". The
 * protocol has no notes, so what Claude receives is exactly this text.
 */
import { describe, it, expect } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { composeRejection, useLineNotes, type LineNote } from '../lineNotes';

const note = (overrides: Partial<LineNote> = {}): LineNote => ({
  id: 'n1',
  side: 'new',
  line: 370,
  excerpt: 'return { entry, order, score, labelLength: label.length };',
  text: 'Measure the label on screen.',
  ...overrides,
});

describe('composeRejection', () => {
  it('is empty when there is nothing to say, so the rejection is a plain one', () => {
    expect(composeRejection('   ', [], 'catalog.tsx')).toBe('');
  });

  it('is just the explanation when there are no notes', () => {
    expect(composeRejection(' Keep the old order. ', [], 'catalog.tsx')).toBe('Keep the old order.');
  });

  it('puts each note under the explanation with the line it is about', () => {
    const text = composeRejection('Wrong tie-break.', [note()], 'catalog.tsx');

    expect(text).toBe(
      'Wrong tie-break.\n\n' +
        'Notes on specific lines of the rejected change:\n' +
        '- line 370 of the proposed catalog.tsx ("return { entry, order, score, labelLength: label.length };"): Measure the label on screen.',
    );
  });

  it('sends notes alone when no explanation was written', () => {
    const text = composeRejection('', [note()], 'catalog.tsx');

    expect(text.startsWith('Notes on specific lines of the rejected change:')).toBe(true);
  });

  it('says when a note is about a line the proposal removes', () => {
    const text = composeRejection('', [note({ side: 'old', line: 12, excerpt: 'old line' })], 'a.ts');

    expect(text).toContain('line 12 of the current a.ts (removed by the proposal) ("old line")');
  });

  it('quotes a long line cut short, on one line', () => {
    const text = composeRejection('', [note({ excerpt: `${'x'.repeat(150)}\n   tail` })], 'a.ts');

    const quoted = /\("(.*)"\)/.exec(text)?.[1] ?? '';
    expect(quoted.endsWith('...')).toBe(true);
    expect(quoted.length).toBeLessThan(110);
  });
});

describe('useLineNotes', () => {
  const anchor = { side: 'new' as const, line: 7, excerpt: 'const a = 1;' };

  it('saves a note on the line being written and closes the composer', () => {
    const { result } = renderHook(() => useLineNotes());

    act(() => result.current.openComposer(anchor));
    expect(result.current.composer).toEqual(anchor);

    act(() => result.current.saveNote('  Rename this.  '));

    expect(result.current.composer).toBeNull();
    expect(result.current.notes).toHaveLength(1);
    expect(result.current.notes[0]).toMatchObject({ side: 'new', line: 7, text: 'Rename this.', excerpt: 'const a = 1;' });
    expect(result.current.noteAt('new', 7)?.text).toBe('Rename this.');
  });

  it('replaces the note on a line instead of adding a second', () => {
    const { result } = renderHook(() => useLineNotes());

    act(() => result.current.openComposer(anchor));
    act(() => result.current.saveNote('first'));
    act(() => result.current.openComposer(anchor));
    act(() => result.current.saveNote('second'));

    expect(result.current.notes.map((n) => n.text)).toEqual(['second']);
  });

  it('treats empty text as taking the note away', () => {
    const { result } = renderHook(() => useLineNotes());

    act(() => result.current.openComposer(anchor));
    act(() => result.current.saveNote('first'));
    act(() => result.current.openComposer(anchor));
    act(() => result.current.saveNote('   '));

    expect(result.current.notes).toEqual([]);
  });

  it('keeps notes in file order, removed lines first', () => {
    const { result } = renderHook(() => useLineNotes());

    for (const a of [
      { side: 'new' as const, line: 30, excerpt: '' },
      { side: 'old' as const, line: 5, excerpt: '' },
      { side: 'new' as const, line: 2, excerpt: '' },
    ]) {
      act(() => result.current.openComposer(a));
      act(() => result.current.saveNote(`note ${a.side}${a.line}`));
    }

    expect(result.current.notes.map((n) => `${n.side}:${n.line}`)).toEqual(['old:5', 'new:2', 'new:30']);
  });

  it('removes a note and forgets everything on clear', () => {
    const { result } = renderHook(() => useLineNotes());

    act(() => result.current.openComposer(anchor));
    act(() => result.current.saveNote('x'));
    act(() => result.current.removeNote(result.current.notes[0].id));
    expect(result.current.notes).toEqual([]);

    act(() => result.current.openComposer(anchor));
    act(() => result.current.clear());
    expect(result.current.composer).toBeNull();
  });
});

import { describe, expect, it } from 'vitest';
import { ContextMenuAction, ContextMenuTarget, SEPARATOR, contextMenuEntries } from '../contextMenuEntries';

const base: ContextMenuTarget = {
  editable: false, readOnly: false, selectionText: '', inTranscript: false, inTerminal: false,
  codeText: null, messageText: null, onMessage: false, filePath: null,
};

const actions = (target: Partial<ContextMenuTarget>) =>
  contextMenuEntries({ ...base, ...target }).map(entry => (entry === SEPARATOR ? '|' : entry.action));

describe('contextMenuEntries', () => {
  it('offers the editing commands in a text field, disabling what cannot apply', () => {
    const entries = contextMenuEntries({ ...base, editable: true });
    expect(entries).toEqual([
      { action: ContextMenuAction.Cut, disabled: true },
      { action: ContextMenuAction.Copy, disabled: true },
      { action: ContextMenuAction.Paste, disabled: false },
      SEPARATOR,
      { action: ContextMenuAction.SelectAll },
    ]);
    const readOnly = contextMenuEntries({ ...base, editable: true, readOnly: true, selectionText: 'x' });
    expect(readOnly[0]).toEqual({ action: ContextMenuAction.Cut, disabled: true });
    expect(readOnly[1]).toEqual({ action: ContextMenuAction.Copy, disabled: false });
    expect(readOnly[2]).toEqual({ action: ContextMenuAction.Paste, disabled: true });
  });

  it('offers copy, quote, add to notes and select all in the transcript, then the message', () => {
    expect(actions({ selectionText: 'hello', inTranscript: true, onMessage: true, messageText: '**hello** world' })).toEqual([
      ContextMenuAction.Copy, ContextMenuAction.QuoteSelection, ContextMenuAction.AddToNotes, '|',
      ContextMenuAction.CopyMessage, '|',
      ContextMenuAction.SelectAll, '|',
      ContextMenuAction.SelectMessage,
    ]);
  });

  it('offers the code block before the message it sits in', () => {
    expect(actions({ inTranscript: true, onMessage: true, codeText: 'npm test', messageText: 'Run:\n```\nnpm test\n```' })).toEqual([
      ContextMenuAction.CopyCode, ContextMenuAction.CopyMessage, '|',
      ContextMenuAction.SelectAll, '|',
      ContextMenuAction.SelectMessage,
    ]);
  });

  it('does not offer to copy a message that has no text of its own', () => {
    expect(actions({ inTranscript: true, onMessage: true })).toEqual([
      ContextMenuAction.SelectAll, '|', ContextMenuAction.SelectMessage,
    ]);
  });

  it('offers open, reveal and copy path on a file path or a tool row with a file', () => {
    expect(actions({ inTranscript: true, filePath: '/repo/src/a.ts' })).toEqual([
      ContextMenuAction.OpenFile, ContextMenuAction.RevealIn, ContextMenuAction.CopyPath, '|',
      ContextMenuAction.SelectAll,
    ]);
  });

  it('copies without quoting outside the transcript', () => {
    expect(actions({ selectionText: 'setting' })).toEqual([ContextMenuAction.Copy]);
  });

  it('offers paste in the terminal, and copy only when something is selected', () => {
    expect(actions({ inTerminal: true })).toEqual([ContextMenuAction.Paste]);
    expect(actions({ inTerminal: true, selectionText: 'npm test' })).toEqual([
      ContextMenuAction.Copy,
      ContextMenuAction.Paste,
    ]);
    // The terminal is not a text field, even though xterm has a hidden textarea.
    expect(actions({ inTerminal: true, editable: false, selectionText: '' })).toEqual([
      ContextMenuAction.Paste,
    ]);
  });

  it('has nothing to offer on empty space, so no menu is drawn', () => {
    expect(contextMenuEntries(base)).toEqual([]);
  });
});

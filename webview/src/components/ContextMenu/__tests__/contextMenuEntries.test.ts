import { describe, expect, it } from 'vitest';
import { ContextMenuAction, ContextMenuTarget, SEPARATOR, contextMenuEntries } from '../contextMenuEntries';

const base: ContextMenuTarget = {
  editable: false, readOnly: false, selectionText: '', inTranscript: false,
  codeText: null, messageText: null, onMessage: false,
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

  it('offers copy and quote for a selection in the transcript, then the message', () => {
    expect(actions({ selectionText: 'hello', inTranscript: true, onMessage: true, messageText: '**hello** world' })).toEqual([
      ContextMenuAction.Copy, ContextMenuAction.QuoteSelection, '|',
      ContextMenuAction.CopyMessage, '|',
      ContextMenuAction.SelectMessage,
    ]);
  });

  it('offers the code block before the message it sits in', () => {
    expect(actions({ inTranscript: true, onMessage: true, codeText: 'npm test', messageText: 'Run:\n```\nnpm test\n```' })).toEqual([
      ContextMenuAction.CopyCode, ContextMenuAction.CopyMessage, '|', ContextMenuAction.SelectMessage,
    ]);
  });

  it('does not offer to copy a message that has no text of its own', () => {
    expect(actions({ inTranscript: true, onMessage: true })).toEqual([ContextMenuAction.SelectMessage]);
  });

  it('copies without quoting outside the transcript', () => {
    expect(actions({ selectionText: 'setting' })).toEqual([ContextMenuAction.Copy]);
  });

  it('has nothing to offer on empty space, so no menu is drawn', () => {
    expect(contextMenuEntries(base)).toEqual([]);
  });
});

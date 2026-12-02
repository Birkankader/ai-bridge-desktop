export enum ContextMenuAction {
  Cut = 'cut',
  Copy = 'copy',
  Paste = 'paste',
  SelectAll = 'selectAll',
  QuoteSelection = 'quoteSelection',
  AddToNotes = 'addToNotes',
  CopyCode = 'copyCode',
  CopyMessage = 'copyMessage',
  SelectMessage = 'selectMessage',
  OpenFile = 'openFile',
  RevealIn = 'revealIn',
  CopyPath = 'copyPath',
}

export const SEPARATOR = 'separator' as const;

export interface ContextMenuItem {
  action: ContextMenuAction;
  disabled?: boolean;
}

export type ContextMenuEntry = ContextMenuItem | typeof SEPARATOR;

/** What sits under the pointer, reduced to the facts the menu depends on. */
export interface ContextMenuTarget {
  /** An input, textarea or contenteditable. */
  editable: boolean;
  /** An editable that cannot be changed (readonly or disabled). */
  readOnly: boolean;
  selectionText: string;
  /** Inside the chat transcript, where a selection can be quoted back. */
  inTranscript: boolean;
  /** Inside one of the terminal panel's terminal views. */
  inTerminal: boolean;
  /** A code block's text, when the pointer is on one. */
  codeText: string | null;
  /** The message's own text, when the pointer is on a message that has any. */
  messageText: string | null;
  /** On a message, whether or not it has text of its own. */
  onMessage: boolean;
  /** The absolute path under the pointer, when it is a file path or a tool row with a file. */
  filePath: string | null;
}

/**
 * The menu for [target]. Empty when nothing applies, in which case no menu is
 * drawn at all — the browser's own (Back, Reload, View Source…) never is.
 */
export function contextMenuEntries(target: ContextMenuTarget): ContextMenuEntry[] {
  // The terminal has its own two commands; there is no mouse paste anywhere else.
  if (target.inTerminal) {
    return [
      ...(target.selectionText ? [{ action: ContextMenuAction.Copy }] : []),
      { action: ContextMenuAction.Paste },
    ];
  }
  if (target.editable) {
    const selected = target.selectionText.length > 0;
    return [
      { action: ContextMenuAction.Cut, disabled: !selected || target.readOnly },
      { action: ContextMenuAction.Copy, disabled: !selected },
      { action: ContextMenuAction.Paste, disabled: target.readOnly },
      SEPARATOR,
      { action: ContextMenuAction.SelectAll },
    ];
  }

  const groups: ContextMenuAction[][] = [];
  if (target.selectionText) {
    groups.push(target.inTranscript
      ? [ContextMenuAction.Copy, ContextMenuAction.QuoteSelection, ContextMenuAction.AddToNotes]
      : [ContextMenuAction.Copy]);
  }
  const copies: ContextMenuAction[] = [];
  if (target.codeText) copies.push(ContextMenuAction.CopyCode);
  if (target.messageText) copies.push(ContextMenuAction.CopyMessage);
  if (copies.length) groups.push(copies);
  // A path or a tool row with a file: the three things one does with it.
  if (target.filePath) {
    groups.push([ContextMenuAction.OpenFile, ContextMenuAction.RevealIn, ContextMenuAction.CopyPath]);
  }
  if (target.inTranscript) groups.push([ContextMenuAction.SelectAll]);
  if (target.onMessage) groups.push([ContextMenuAction.SelectMessage]);

  return groups.flatMap((group, index) => [
    ...(index > 0 ? [SEPARATOR] : []),
    ...group.map(action => ({ action })),
  ]);
}

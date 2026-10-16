export enum ContextMenuAction {
  Cut = 'cut',
  Copy = 'copy',
  Paste = 'paste',
  SelectAll = 'selectAll',
  QuoteSelection = 'quoteSelection',
  CopyCode = 'copyCode',
  CopyMessage = 'copyMessage',
  SelectMessage = 'selectMessage',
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
  /** A code block's text, when the pointer is on one. */
  codeText: string | null;
  /** The message's own text, when the pointer is on a message that has any. */
  messageText: string | null;
  /** On a message, whether or not it has text of its own. */
  onMessage: boolean;
}

/**
 * The menu for [target]. Empty when nothing applies, in which case no menu is
 * drawn at all — the browser's own (Back, Reload, View Source…) never is.
 */
export function contextMenuEntries(target: ContextMenuTarget): ContextMenuEntry[] {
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
      ? [ContextMenuAction.Copy, ContextMenuAction.QuoteSelection]
      : [ContextMenuAction.Copy]);
  }
  const copies: ContextMenuAction[] = [];
  if (target.codeText) copies.push(ContextMenuAction.CopyCode);
  if (target.messageText) copies.push(ContextMenuAction.CopyMessage);
  if (copies.length) groups.push(copies);
  if (target.onMessage) groups.push([ContextMenuAction.SelectMessage]);

  return groups.flatMap((group, index) => [
    ...(index > 0 ? [SEPARATOR] : []),
    ...group.map(action => ({ action })),
  ]);
}

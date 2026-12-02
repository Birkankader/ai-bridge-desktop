import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import toast from 'react-hot-toast';
import { useTranslation } from '@/i18n';
import { isMac } from '@/config/environment';
import { layerZIndex, topLayerDepth, useDismissableLayer } from '../Dialog';
import { insertIntoComposer, quoteForReply } from '@/pages/ChatPage/ChatInput/composerEvents';
import { addToNotes } from '@/pages/ChatPage/panels/notesStore';
import { ContextMenuAction, ContextMenuEntry, ContextMenuItem, SEPARATOR, contextMenuEntries } from './contextMenuEntries';
import { messageTextFor } from './messageTextSource';import { useWindowChrome } from '@/hooks/useWindowChrome';
import { isDev } from '@/config/environment';
import { getAdapter } from '@/adapters';
import { pasteIntoTerminal, terminalSelection } from '@/pages/ChatPage/panels/terminalSelection';

const TEXT_INPUT_TYPES = new Set(['text', 'search', 'url', 'tel', 'email', 'password', 'number', '']);
const CODE_BLOCK = '[data-streamdown="code-block"], pre';
const EDGE = 4;

interface OpenMenu {
  /** Where the pointer was, in viewport px as the event reports them. */
  x: number;
  y: number;
  entries: ContextMenuEntry[];
  field: HTMLElement | null;
  message: HTMLElement | null;
  transcript: HTMLElement | null;
  /** The absolute path under the pointer, from `data-file-path`. */
  filePath: string | null;
  /** The terminal the pointer is over, from `data-terminal-id`, if any. */
  terminalId: string | null;
  selectionText: string;
  codeText: string | null;
  messageText: string | null;
}

type FormField = HTMLInputElement | HTMLTextAreaElement;

function isFormField(element: HTMLElement): element is FormField {
  return element instanceof HTMLTextAreaElement
    || (element instanceof HTMLInputElement && TEXT_INPUT_TYPES.has(element.type));
}

/** Innermost element on the event's path that [match]es, crossing shadow roots. */
function findInPath(event: Event, match: (element: HTMLElement) => boolean): HTMLElement | null {
  for (const node of event.composedPath()) {
    if (node instanceof HTMLElement && match(node)) return node;
  }
  return null;
}

function fieldSelection(field: HTMLElement): string {
  if (isFormField(field)) {
    const { selectionStart, selectionEnd, value } = field;
    return selectionStart === null || selectionEnd === null ? '' : value.slice(selectionStart, selectionEnd);
  }
  const selection = document.getSelection();
  return selection && field.contains(selection.anchorNode) ? selection.toString() : '';
}

function codeTextOf(block: HTMLElement): string | null {
  const pre = block.matches('pre') ? block : block.querySelector('pre');
  const text = (pre ?? block).textContent ?? '';
  return text.trim() ? text : null;
}

async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const area = document.createElement('textarea');
    area.value = text;
    area.style.cssText = 'position:fixed;opacity:0;pointer-events:none';
    document.body.appendChild(area);
    area.select();
    const copied = document.execCommand('copy');
    area.remove();
    return copied;
  }
}

const SHORTCUT_KEYS: Partial<Record<ContextMenuAction, string>> = {
  [ContextMenuAction.Cut]: 'X',
  [ContextMenuAction.Copy]: 'C',
  [ContextMenuAction.Paste]: 'V',
  [ContextMenuAction.SelectAll]: 'A',
};

/** Keyboard hint drawn beside the editing commands, in the platform's spelling. */
function shortcutFor(action: ContextMenuAction): string | null {
  const key = SHORTCUT_KEYS[action];
  if (!key) return null;
  return isMac() ? `⌘${key}` : `Ctrl+${key}`;
}

/** The editing host itself, not a node inside it: only the host takes focus. */
function isEditingHost(element: HTMLElement): boolean {
  return element.isContentEditable && !element.parentElement?.isContentEditable;
}

/**
 * The app's own right-click menu, in place of the browser's.
 *
 * The webview's own menu is Chromium's page menu — Back, Forward,
 * Reload, Print, View Source — none of which mean anything in a chat panel, and
 * in English whatever the UI language. This draws a short menu for what is under
 * the pointer instead: editing commands in a text field, copy and quote for a
 * selection, and copy for a code block or a whole message.
 *
 * Shift+right-click still opens the browser's menu, for inspecting the page.
 */
export function ContextMenuHost() {
  const { t } = useTranslation('common');
  const chrome = useWindowChrome();
  const fileManager = chrome?.platform === 'macos'
    ? t('contextMenu.fileManager.finder')
    : chrome?.platform === 'linux'
      ? t('contextMenu.fileManager.files')
      : t('contextMenu.fileManager.explorer');
  const [menu, setMenu] = useState<OpenMenu | null>(null);
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  const [active, setActive] = useState(-1);
  const menuRef = useRef<HTMLDivElement>(null);

  const close = useCallback(() => {
    setMenu(null);
    setPosition(null);
    setActive(-1);
  }, []);

  // A layer like any popover, so Escape closes the menu and not the dialog
  // (Settings) it was opened over. Its stacking order is taken before it joins.
  useDismissableLayer({ enabled: menu !== null, root: menuRef, onClose: close });
  const zIndex = useMemo(() => menu && layerZIndex(topLayerDepth() + 1), [menu]);

  useEffect(() => {
    const onContextMenu = (event: MouseEvent) => {
      // Shift+right-click is the browser menu, and only a developer wants it.
      if ((event.shiftKey && isDev()) || event.defaultPrevented) return;
      event.preventDefault();

      const inTerminalPanel = findInPath(event, element => element.closest('[data-terminal-panel]') !== null);
      const terminal = findInPath(event, element => element.hasAttribute('data-terminal-id'));
      const terminalId = terminal?.getAttribute('data-terminal-id') ?? null;
      const field = inTerminalPanel ? null : findInPath(event, element => isFormField(element) || isEditingHost(element));
      const message = findInPath(event, element => element.hasAttribute('data-message-uuid'));
      const transcript = findInPath(event, element => element.hasAttribute('data-chat-scroll'));
      const codeBlock = findInPath(event, element => element.matches(CODE_BLOCK));
      // A terminal's selection lives in xterm, not in the DOM, so it is read from
      // the panel's own store, for the terminal that was clicked.
      const selectionText = inTerminalPanel
        ? terminalSelection(terminalId ?? '')
        : field ? fieldSelection(field) : document.getSelection()?.toString() ?? '';
      const codeText = field || !codeBlock ? null : codeTextOf(codeBlock);
      const messageText = message ? messageTextFor(message.getAttribute('data-message-uuid') ?? '') : null;
      const filePath = field ? null : findInPath(event, element => element.hasAttribute('data-file-path'))?.getAttribute('data-file-path') ?? null;
      const readOnly = !!field && isFormField(field) && (field.readOnly || field.disabled);

      const entries = contextMenuEntries({
        editable: !!field,
        readOnly,
        selectionText,
        inTranscript: !!transcript,
        inTerminal: !!terminalId,
        codeText,
        messageText,
        onMessage: !!message,
        filePath,
      });
      if (!entries.length) {
        close();
        return;
      }
      setPosition(null);
      setActive(-1);
      setMenu({ x: event.clientX, y: event.clientY, entries, field, message, transcript, filePath, terminalId, selectionText, codeText, messageText });
    };
    document.addEventListener('contextmenu', onContextMenu);
    return () => document.removeEventListener('contextmenu', onContextMenu);
  }, [close]);

  // Placed once its size is known: flipped up or left when it would run off the
  // panel. The document can carry CSS zoom (the UI zoom level), and the menu is
  // drawn inside it, so offsets are worked out in viewport px and divided back.
  useLayoutEffect(() => {
    const element = menuRef.current;
    if (!menu || !element) return;
    const zoom = parseFloat(document.documentElement.style.zoom) || 1;
    const width = element.offsetWidth * zoom;
    const height = element.offsetHeight * zoom;
    const left = Math.max(EDGE, Math.min(menu.x, window.innerWidth - width - EDGE));
    const top = menu.y + height > window.innerHeight - EDGE ? Math.max(EDGE, menu.y - height) : menu.y;
    setPosition({ left: left / zoom, top: top / zoom });
  }, [menu]);

  const run = useCallback(async (item: ContextMenuItem) => {
    if (!menu || item.disabled) return;
    close();
    const { field, message, transcript, selectionText, codeText, messageText, filePath, terminalId } = menu;
    switch (item.action) {
      case ContextMenuAction.Copy:
        await copyText(selectionText);
        return;
      case ContextMenuAction.Cut:
        field?.focus();
        document.execCommand('delete');
        await copyText(selectionText);
        return;
      case ContextMenuAction.Paste: {
        // A terminal pastes into itself, through xterm's bracketed-paste handling (the
        // same path as Ctrl+Shift+V), not into a DOM field.
        if (terminalId) {
          try {
            const text = await navigator.clipboard.readText();
            if (text) pasteIntoTerminal(terminalId, text);
          } catch {
            toast(
              t('contextMenu.pasteUnavailable', {
                shortcut: isMac() ? '⌘⇧V' : 'Ctrl+Shift+V',
              }),
            );
          }
          return;
        }
        field?.focus();
        try {
          const text = await navigator.clipboard.readText();
          if (text) document.execCommand('insertText', false, text);
        } catch {
          toast(t('contextMenu.pasteUnavailable', { shortcut: shortcutFor(ContextMenuAction.Paste) }));
        }
        return;
      }
      case ContextMenuAction.SelectAll:
        field?.focus();
        if (field && isFormField(field)) field.select();
        else if (transcript) {
          const range = document.createRange();
          range.selectNodeContents(transcript);
          const selection = document.getSelection();
          selection?.removeAllRanges();
          selection?.addRange(range);
        } else {
          document.execCommand('selectAll');
        }
        return;
      case ContextMenuAction.OpenFile:
        if (filePath) {
          getAdapter().openFile(filePath).catch((error) => {
            console.error('[ContextMenu] Failed to open file:', error);
          });
        }
        return;
      case ContextMenuAction.RevealIn:
        if (filePath) {
          getAdapter().revealPath(filePath).catch((error) => {
            console.error('[ContextMenu] Failed to reveal the file:', error);
          });
        }
        return;
      case ContextMenuAction.CopyPath:
        if (filePath && await copyText(filePath)) toast.success(t('contextMenu.copied'), { duration: 1500 });
        return;
      case ContextMenuAction.QuoteSelection:
        insertIntoComposer(quoteForReply(selectionText));
        return;
      case ContextMenuAction.AddToNotes:
        addToNotes({ text: selectionText });
        return;
      case ContextMenuAction.CopyCode:
        if (codeText && await copyText(codeText)) toast.success(t('contextMenu.copied'), { duration: 1500 });
        return;
      case ContextMenuAction.CopyMessage:
        if (messageText && await copyText(messageText)) toast.success(t('contextMenu.copied'), { duration: 1500 });
        return;
      case ContextMenuAction.SelectMessage: {
        if (!message) return;
        const range = document.createRange();
        range.selectNodeContents(message);
        const selection = document.getSelection();
        selection?.removeAllRanges();
        selection?.addRange(range);
        return;
      }
    }
  }, [menu, close, t]);

  // While open the menu owns the keyboard: arrows move, Enter runs, Escape
  // closes (through the layer above). Caught before the composer, which would
  // otherwise send on Enter.
  useEffect(() => {
    if (!menu) return;
    const items = menu.entries
      .map((entry, index) => ({ entry, index }))
      .filter(({ entry }) => entry !== SEPARATOR && !entry.disabled);
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault();
        event.stopPropagation();
        if (!items.length) return;
        const at = items.findIndex(({ index }) => index === active);
        const step = event.key === 'ArrowDown' ? 1 : -1;
        const next = at === -1 ? (step === 1 ? 0 : items.length - 1) : (at + step + items.length) % items.length;
        setActive(items[next].index);
      } else if (event.key === 'Enter' && active >= 0) {
        event.preventDefault();
        event.stopPropagation();
        void run(menu.entries[active] as ContextMenuItem);
      } else {
        close();
      }
    };
    const onPointerDown = (event: PointerEvent) => {
      if (!menuRef.current?.contains(event.target as Node)) close();
    };
    window.addEventListener('keydown', onKeyDown, true);
    document.addEventListener('pointerdown', onPointerDown, true);
    // The user scrolling closes it, not the page: a streaming reply keeps
    // scrolling the transcript, which would shut the menu as it opened.
    document.addEventListener('wheel', close, { capture: true, passive: true });
    window.addEventListener('blur', close);
    window.addEventListener('resize', close);
    return () => {
      window.removeEventListener('keydown', onKeyDown, true);
      document.removeEventListener('pointerdown', onPointerDown, true);
      document.removeEventListener('wheel', close, { capture: true });
      window.removeEventListener('blur', close);
      window.removeEventListener('resize', close);
    };
  }, [menu, active, run, close]);

  if (!menu) return null;

  return createPortal(
    <div
      ref={menuRef}
      role="menu"
      aria-label={t('contextMenu.label')}
      data-context-menu
      className="fixed min-w-[11rem] max-w-[18rem] py-1 bg-surface-raised border border-border-default rounded-md shadow-xl text-xs text-text-primary"
      // Above whatever layer is open, so a right-click in Settings is not hidden behind it.
      style={{ zIndex: zIndex ?? undefined, ...(position ? { left: position.left, top: position.top } : { left: 0, top: 0, visibility: 'hidden' }) }}
      // Keeps focus and the selection where they were: the commands act on them.
      onMouseDown={event => event.preventDefault()}
      onContextMenu={event => event.preventDefault()}
    >
      {menu.entries.map((entry, index) => {
        if (entry === SEPARATOR) return <div key={`separator-${index}`} role="separator" className="my-1 border-t border-border-default" />;
        // The terminal's copy and paste are Ctrl+Shift+C/V, not the editing pair.
        const terminalShortcut = menu.terminalId
          ? entry.action === ContextMenuAction.Copy
            ? isMac() ? '⌘⇧C' : 'Ctrl+Shift+C'
            : entry.action === ContextMenuAction.Paste
              ? isMac() ? '⌘⇧V' : 'Ctrl+Shift+V'
              : null
          : null;
        const shortcut = terminalShortcut ?? shortcutFor(entry.action);
        const label = entry.action === ContextMenuAction.RevealIn
          ? t('contextMenu.revealIn', { app: fileManager })
          : t(`contextMenu.${entry.action}`);
        return (
          <button
            key={entry.action}
            type="button"
            role="menuitem"
            disabled={entry.disabled}
            onMouseEnter={() => setActive(entry.disabled ? -1 : index)}
            onClick={() => void run(entry)}
            className={`w-full flex items-center gap-6 px-3 py-1.5 text-start ${
              entry.disabled
                ? 'text-text-tertiary cursor-default'
                : `cursor-pointer ${active === index ? 'bg-surface-hover' : ''}`
            }`}
          >
            <span className="flex-1 truncate">{label}</span>
            {shortcut && <span className="text-text-tertiary">{shortcut}</span>}
          </button>
        );
      })}
    </div>,
    document.body,
  );
}

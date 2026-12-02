import { useEffect, useRef, useState, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from '@/i18n';
import { insertIntoComposer, quoteForReply } from './ChatInput/composerEvents';
import { addToNotes } from './panels/notesStore';

/** Clear of the selection above it, and of the window's edges. */
const GAP_PX = 6;
const BUTTON_HEIGHT_PX = 28;
const EDGE_PX = 8;

function inMessage(node: Node | null, transcript: HTMLElement): boolean {
  const element = node instanceof Element ? node : node?.parentElement;
  const message = element?.closest('[data-message-uuid]');
  return !!message && transcript.contains(message);
}

/** The selected text when the selection starts and ends in messages of [transcript]; otherwise null. */
export function quotableSelection(selection: Selection | null, transcript: HTMLElement | null): string | null {
  if (!selection || !transcript || selection.isCollapsed || selection.rangeCount === 0) return null;
  if (!inMessage(selection.anchorNode, transcript) || !inMessage(selection.focusNode, transcript)) return null;
  return selection.toString().trim() || null;
}

interface Shown {
  text: string;
  top: number;
  left: number;
}

function placement(selection: Selection): { top: number; left: number } {
  const box = selection.getRangeAt(0).getBoundingClientRect();
  const above = box.top - GAP_PX - BUTTON_HEIGHT_PX;
  return {
    // A selection at the top edge has its button under its first line rather than off screen.
    top: above >= EDGE_PX ? above : Math.min(box.bottom + GAP_PX, window.innerHeight - BUTTON_HEIGHT_PX - EDGE_PX),
    left: Math.max(EDGE_PX, Math.min(box.left + box.width / 2, window.innerWidth - EDGE_PX)),
  };
}

/**
 * Two small buttons over text selected in a message: one adds the text to the composer as a Markdown
 * quote, the other keeps it in the folder's notes. Hidden while the mouse is still dragging, so they
 * do not jump along with the selection.
 */
export function QuoteSelectionButton({ transcript }: { transcript: RefObject<HTMLElement> }) {
  const { t } = useTranslation('chat');
  const [shown, setShown] = useState<Shown | null>(null);
  const button = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let dragging = false;
    const update = () => {
      const selection = document.getSelection();
      const text = quotableSelection(selection, transcript.current);
      setShown(text && selection ? { text, ...placement(selection) } : null);
    };
    const onMouseDown = (event: MouseEvent) => {
      if (event.target instanceof Node && button.current?.contains(event.target)) return;
      dragging = true;
      setShown(null);
    };
    const onMouseUp = () => {
      dragging = false;
      update();
    };
    // A selection made or cleared from the keyboard, and the end of a double click.
    const onSelectionChange = () => {
      if (!dragging) update();
    };
    window.addEventListener('mousedown', onMouseDown, true);
    window.addEventListener('mouseup', onMouseUp, true);
    document.addEventListener('selectionchange', onSelectionChange);
    // Any scroller may have moved the selected text under the button.
    window.addEventListener('scroll', onSelectionChange, true);
    return () => {
      window.removeEventListener('mousedown', onMouseDown, true);
      window.removeEventListener('mouseup', onMouseUp, true);
      document.removeEventListener('selectionchange', onSelectionChange);
      window.removeEventListener('scroll', onSelectionChange, true);
    };
  }, [transcript]);

  if (!shown) return null;

  const act = (run: (text: string) => void) => () => {
    run(shown.text);
    document.getSelection()?.removeAllRanges();
    setShown(null);
  };
  const item = 'px-2 py-0.5 text-caption text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus';

  return createPortal(
    <div
      ref={button}
      role="toolbar"
      aria-label={t('quoteSelection.toolbar')}
      // Pressing a button would otherwise clear the selection it acts on.
      onMouseDown={event => event.preventDefault()}
      className="fixed z-50 flex -translate-x-1/2 overflow-hidden rounded border border-border-default bg-surface-raised shadow-sm"
      style={{ top: shown.top, left: shown.left }}
    >
      <button type="button" data-quote-selection onClick={act(text => insertIntoComposer(quoteForReply(text)))} className={item}>
        {t('quoteSelection.action')}
      </button>
      <span aria-hidden="true" className="w-px self-stretch bg-border-subtle" />
      <button type="button" data-add-to-notes onClick={act(text => addToNotes({ text }))} className={item}>
        {t('quoteSelection.addToNotes')}
      </button>
    </div>,
    document.body,
  );
}

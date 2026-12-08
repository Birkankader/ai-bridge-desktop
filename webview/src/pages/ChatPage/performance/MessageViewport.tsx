import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { observeMessageViewport } from './observeMessageViewport';
import { useDeferredPageActivity } from './usePageActivity';
import { MessageActivityContext } from './MessageActivityContext';
import { observeMessageLayout } from './observeMessageLayout';
import { isChatFindOpen, subscribeChatFind } from '../find/chatFindState';
import type { LedgerRecordAttributes } from '../ledgerRecord';

const selectionListeners = new Set<() => void>();
function selectionChanged() { selectionListeners.forEach(listener => listener()); }
function subscribeSelection(listener: () => void) {
  if (!selectionListeners.size) document.addEventListener('selectionchange', selectionChanged);
  selectionListeners.add(listener);
  return () => {
    selectionListeners.delete(listener);
    if (!selectionListeners.size) document.removeEventListener('selectionchange', selectionChanged);
  };
}
/**
 * Only the messages the selection reaches into are woken. Waking every message
 * on any selection laid the whole transcript out again when a selection began
 * or ended, and the reading position jumped with it.
 */
function selectionReaches(element: HTMLElement | null): boolean {
  const selection = document.getSelection();
  if (!element || !selection || selection.isCollapsed) return false;
  // Not `containsNode(element, true)`: by the spec that is false for a message
  // holding the whole selection, as it holds both of its ends.
  for (let i = 0; i < selection.rangeCount; i++) {
    if (selection.getRangeAt(i).intersectsNode(element)) return true;
  }
  return false;
}

interface Props {
  children: ReactNode;
  messageUuid?: string;
  /** Low resource mode: also stop reconciling a distant row, and release a stateless one. */
  enabled: boolean;
  /** Skip the layout and paint of this row while it is far away. DOM and state stay as they are. */
  skipDistant?: boolean;
  /** Fold counts must keep reading the current rendered bullets. */
  forceActive?: boolean;
  /** Only completed, stateless rows may release their heavy subtree. */
  reclaim?: boolean;
  /** The row's place in its record, for the Ledger view's margin (`ledgerRecord`). */
  record?: LedgerRecordAttributes;
  onClick?: () => void;
}

/**
 * Two levels of saving for a row far from the viewport.
 *
 * `skipDistant`, on by default in a long chat: CSS skips its layout and paint using
 * the last measured block size. Nothing about the row changes for React, so its
 * state, selection and tool cards are untouched.
 *
 * `enabled`, low resource mode: the same, and the row also stops reconciling its
 * changing props, and a completed stateless one releases its subtree.
 *
 * One initial render establishes real geometry, avoiding estimated-height jumps,
 * lost selections, and reset tool-card state from destructive windowing.
 *
 * That first render has to be a real one. With `content-visibility: auto` on
 * from mount, the browser skips a fresh message that starts off screen and it
 * lays out at 0px until a later frame — an older page, a remount or a
 * reopened chat collapsed the transcript for that long. Anything reading the
 * geometry meanwhile was wrong: the prepend anchor, auto-follow (a collapsed
 * transcript sits "at the bottom") and the scrollbar, so a small scroll landed
 * somewhere else. So skipping starts only once the message has been measured.
 *
 * It also ends before the row can be seen. `content-visibility` brings paint
 * containment with it, which would clip a card's shadow and any menu opened from
 * the row, so the property is only ever set on a row beyond the viewport's margin.
 */
export function MessageViewport({ children, messageUuid, enabled, skipDistant = false, forceActive = false, reclaim = false, record, onClick }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const tracked = enabled || skipDistant;
  const [nearViewport, setNearViewport] = useState(true);
  const [focused, setFocused] = useState(false);
  const [interacted, setInteracted] = useState(false);
  const [height, setHeight] = useState<number>();
  const measured = height !== undefined;
  const pageActive = useDeferredPageActivity();
  // Find reads the text of the whole chat: every row is current and in the document.
  const finding = useSyncExternalStore(subscribeChatFind, isChatFindOpen, () => false);
  const selected = useSyncExternalStore(subscribeSelection, () => selectionReaches(ref.current), () => false);
  // Restore the complete text during range selection so dragging/copying across
  // viewport boundaries does not skip temporarily absent message contents.
  const selectionActive = useSyncExternalStore(subscribeSelection, () => {
    const selection = document.getSelection();
    return !!selection && !selection.isCollapsed;
  }, () => false);
  const frozen = enabled && !finding && !focused && !selected && !forceActive && (!pageActive || !nearViewport);
  const unmounted = reclaim && frozen && measured && !nearViewport && !interacted && !selectionActive;
  const skipped = tracked && measured && !nearViewport && !selected && !focused;
  const snapshot = useRef(children);
  if (!frozen) snapshot.current = children;

  useEffect(() => {
    if (!tracked || !ref.current) return;
    return observeMessageViewport(ref.current, setNearViewport);
  }, [tracked]);

  // A width, zoom or density change rewraps the text, so a remembered height is
  // stale. The row is laid out once more, which is what it would cost without skipping.
  useEffect(() => {
    if (!tracked || !ref.current) return;
    return observeMessageLayout(ref.current, () => setHeight(undefined));
  }, [tracked]);

  useLayoutEffect(() => {
    const element = ref.current;
    // A distant message still gets its first measurement: without one it is
    // never skipped, which costs paint time but cannot move the transcript.
    if (!tracked || !element || !pageActive || (!nearViewport && measured)) return;
    const observer = new ResizeObserver(entries => {
      const size = entries[0]?.borderBoxSize;
      const blockSize = size?.[0]?.blockSize;
      const next = blockSize ?? entries[0]?.contentRect.height;
      // Zero is a row inside a closed step group or a folded section, not its size:
      // remembered, the row would open at 0px until the browser reached it.
      if (next !== undefined && Number.isFinite(next) && next > 0) {
        setHeight(previous => previous === next ? previous : next);
      }
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [tracked, pageActive, nearViewport, measured]);

  return (
    <div
      ref={ref}
      {...record}
      data-message-uuid={messageUuid}
      data-message-suspended={frozen || undefined}
      data-message-windowed={unmounted || undefined}
      tabIndex={-1}
      onClick={onClick}
      // A wrap toggle, annotation dialog or editable child must keep its local
      // state. Once used, a row remains mounted for the rest of this visit.
      onPointerDownCapture={() => setInteracted(true)}
      onKeyDownCapture={() => setInteracted(true)}
      onFocusCapture={() => setFocused(true)}
      onBlurCapture={event => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setFocused(false);
      }}
      style={unmounted ? { height, overflow: 'hidden' } : skipped ? {
        contentVisibility: 'auto',
        containIntrinsicBlockSize: `auto ${height}px`,
      } : undefined}
    >
      {!unmounted && <MessageActivityContext.Provider value={!frozen}>{snapshot.current}</MessageActivityContext.Provider>}
    </div>
  );
}

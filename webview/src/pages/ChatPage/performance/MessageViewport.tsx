import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { observeMessageViewport } from './observeMessageViewport';
import { useDeferredPageActivity } from './usePageActivity';
import { MessageActivityContext } from './MessageActivityContext';
import { observeMessageLayout } from './observeMessageLayout';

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
  enabled: boolean;
  /** Fold counts must keep reading the current rendered bullets. */
  forceActive?: boolean;
  /** Only completed, stateless rows may release their heavy subtree. */
  reclaim?: boolean;
  onClick?: () => void;
}

/**
 * Keep the DOM and component state, but stop reconciling a distant message's
 * changing props. CSS skips its layout/paint using the last measured block
 * size. One initial render establishes real geometry, avoiding estimated-height
 * jumps, lost selections, and reset tool-card state from destructive windowing.
 *
 * That first render has to be a real one. With `content-visibility: auto` on
 * from mount, the browser skips a fresh message that starts off screen and it
 * lays out at 0px until a later frame — an older page, a remount or a
 * reopened chat collapsed the transcript for that long. Anything reading the
 * geometry meanwhile was wrong: the prepend anchor, auto-follow (a collapsed
 * transcript sits "at the bottom") and the scrollbar, so a small scroll landed
 * somewhere else. So skipping starts only once the message has been measured.
 */
export function MessageViewport({ children, messageUuid, enabled, forceActive = false, reclaim = false, onClick }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [nearViewport, setNearViewport] = useState(true);
  const [focused, setFocused] = useState(false);
  const [interacted, setInteracted] = useState(false);
  const [height, setHeight] = useState<number>();
  const measured = height !== undefined;
  const pageActive = useDeferredPageActivity();
  const selected = useSyncExternalStore(subscribeSelection, () => selectionReaches(ref.current), () => false);
  // Restore the complete text during range selection so dragging/copying across
  // viewport boundaries does not skip temporarily absent message contents.
  const selectionActive = useSyncExternalStore(subscribeSelection, () => {
    const selection = document.getSelection();
    return !!selection && !selection.isCollapsed;
  }, () => false);
  const frozen = enabled && !focused && !selected && !forceActive && (!pageActive || !nearViewport);
  const unmounted = reclaim && frozen && measured && !nearViewport && !interacted && !selectionActive;
  const snapshot = useRef(children);
  if (!frozen) snapshot.current = children;

  useEffect(() => {
    if (!enabled || !ref.current) return;
    return observeMessageViewport(ref.current, setNearViewport);
  }, [enabled]);

  useEffect(() => {
    if (!enabled || !reclaim || !ref.current) return;
    return observeMessageLayout(ref.current, () => setHeight(undefined));
  }, [enabled, reclaim]);

  useLayoutEffect(() => {
    const element = ref.current;
    // A distant message still gets its first measurement: without one it is
    // never skipped, which costs paint time but cannot move the transcript.
    if (!enabled || !element || !pageActive || (!nearViewport && measured)) return;
    const observer = new ResizeObserver(entries => {
      const size = entries[0]?.borderBoxSize;
      const blockSize = size?.[0]?.blockSize;
      const next = blockSize ?? entries[0]?.contentRect.height;
      if (next !== undefined && Number.isFinite(next) && next >= 0) {
        setHeight(previous => previous === next ? previous : next);
      }
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [enabled, pageActive, nearViewport, measured]);

  return (
    <div
      ref={ref}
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
      style={unmounted ? { height, overflow: 'hidden' } : enabled && measured && !selected && !focused ? {
        contentVisibility: 'auto',
        containIntrinsicBlockSize: `auto ${height}px`,
      } : undefined}
    >
      {!unmounted && <MessageActivityContext.Provider value={!frozen}>{snapshot.current}</MessageActivityContext.Provider>}
    </div>
  );
}

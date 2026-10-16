import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { observeMessageViewport } from './observeMessageViewport';
import { useDeferredPageActivity } from './usePageActivity';
import { MessageActivityContext } from './MessageActivityContext';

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
  onClick?: () => void;
}

/**
 * Keep the DOM and component state, but stop reconciling a distant message's
 * changing props. CSS skips its layout/paint using the last measured block
 * size. One initial render establishes real geometry, avoiding estimated-height
 * jumps, lost selections, and reset tool-card state from destructive windowing.
 */
export function MessageViewport({ children, messageUuid, enabled, forceActive = false, onClick }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [nearViewport, setNearViewport] = useState(true);
  const [focused, setFocused] = useState(false);
  const [height, setHeight] = useState<number>();
  const pageActive = useDeferredPageActivity();
  const selected = useSyncExternalStore(subscribeSelection, () => selectionReaches(ref.current), () => false);
  const frozen = enabled && !focused && !selected && !forceActive && (!pageActive || !nearViewport);
  const snapshot = useRef(children);
  if (!frozen) snapshot.current = children;

  useEffect(() => {
    if (!enabled || !ref.current) return;
    return observeMessageViewport(ref.current, setNearViewport);
  }, [enabled]);

  useLayoutEffect(() => {
    const element = ref.current;
    if (!enabled || !element || !pageActive || !nearViewport) return;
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
  }, [enabled, pageActive, nearViewport]);

  return (
    <div
      ref={ref}
      data-message-uuid={messageUuid}
      data-message-suspended={frozen || undefined}
      tabIndex={-1}
      onClick={onClick}
      onFocusCapture={() => setFocused(true)}
      onBlurCapture={event => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setFocused(false);
      }}
      style={enabled && !selected && !focused ? {
        contentVisibility: 'auto',
        containIntrinsicBlockSize: height === undefined ? 'auto none' : `auto ${height}px`,
      } : undefined}
    >
      <MessageActivityContext.Provider value={!frozen}>{snapshot.current}</MessageActivityContext.Provider>
    </div>
  );
}

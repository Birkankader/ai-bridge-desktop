import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import { topLayerDepth } from '@/components/Dialog';
import { shortcutMatches } from '@/shortcuts/registry';
import { isTerminalTarget } from '@/utils/browserGuard';
import { setChatFindOpen } from './chatFindState';
import { clearMatches, findInTranscript, firstMatchFrom, paintMatches, revealMatch } from './findInTranscript';

/** A new query waits for typing to pause; a streaming reply is searched at most this often. */
const QUERY_DEBOUNCE_MS = 120;
const REFRESH_THROTTLE_MS = 500;

export interface ChatFind {
  open: boolean;
  /** Bumped on every Ctrl+F, so an open bar takes the focus back and selects its text. */
  focusRequest: number;
  query: string;
  setQuery: (query: string) => void;
  count: number;
  truncated: boolean;
  /** Index of the current match, -1 when there is none. */
  active: number;
  next: () => void;
  previous: () => void;
  close: () => void;
}

/** A dialog over the chat owns the keyboard, its Esc above all. */
function dialogIsOpen(): boolean {
  return topLayerDepth() > 0 || document.querySelector('[role="dialog"], [aria-modal="true"]') !== null;
}

/** What the reader is looking at: the element in the middle of the transcript. */
function readingPlace(root: HTMLElement): Node | null {
  if (typeof document.elementFromPoint !== 'function') return null;
  const box = root.getBoundingClientRect();
  const element = document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2);
  return element && root.contains(element) ? element : null;
}

export function useChatFind(transcript: RefObject<HTMLElement>, sessionId: string | null, onClosed: () => void): ChatFind {
  const [open, setOpen] = useState(false);
  const [focusRequest, setFocusRequest] = useState(0);
  const [query, setQuery] = useState('');
  const [count, setCount] = useState(0);
  const [truncated, setTruncated] = useState(false);
  const [active, setActive] = useState(-1);
  const ranges = useRef<Range[]>([]);
  const activeRef = useRef(-1);
  const stopReveal = useRef<(() => void) | undefined>();

  const apply = useCallback((found: Range[], isTruncated: boolean, nextActive: number) => {
    ranges.current = found;
    activeRef.current = nextActive;
    setCount(found.length);
    setTruncated(isTruncated);
    setActive(nextActive);
    paintMatches(found, nextActive);
  }, []);

  const moveTo = useCallback((index: number) => {
    const list = ranges.current;
    if (list.length === 0) return;
    const nextIndex = (index + list.length) % list.length;
    activeRef.current = nextIndex;
    setActive(nextIndex);
    paintMatches(list, nextIndex);
    stopReveal.current?.();
    stopReveal.current = revealMatch(list[nextIndex]);
  }, []);

  const next = useCallback(() => moveTo(activeRef.current + 1), [moveTo]);
  const previous = useCallback(() => moveTo(activeRef.current - 1), [moveTo]);

  const close = useCallback(() => {
    setOpen(false);
    onClosed();
  }, [onClosed]);

  // A new query starts from where the reader is.
  useEffect(() => {
    if (!open) return;
    const timer = setTimeout(() => {
      const root = transcript.current;
      if (!root) return;
      const found = findInTranscript(root, query);
      const start = found.ranges.length ? firstMatchFrom(found.ranges, readingPlace(root)) : -1;
      apply(found.ranges, found.truncated, start);
      if (start >= 0) {
        stopReveal.current?.();
        stopReveal.current = revealMatch(found.ranges[start]);
      }
    }, QUERY_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [open, query, sessionId, transcript, apply]);

  // The transcript changes under an open bar: a reply streams in, a row wakes, an
  // older page arrives. Search again and stay on the same match without moving the view.
  useEffect(() => {
    const root = transcript.current;
    if (!open || !root || !query || typeof MutationObserver === 'undefined') return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const refresh = () => {
      timer = undefined;
      const found = findInTranscript(root, query);
      apply(found.ranges, found.truncated, found.ranges.length ? Math.min(Math.max(activeRef.current, 0), found.ranges.length - 1) : -1);
    };
    const observer = new MutationObserver(() => {
      timer ??= setTimeout(refresh, REFRESH_THROTTLE_MS);
    });
    observer.observe(root, { subtree: true, childList: true, characterData: true });
    return () => {
      observer.disconnect();
      if (timer !== undefined) clearTimeout(timer);
    };
  }, [open, query, transcript, apply]);

  // Rows read this: while it is set each one is current and in the document.
  useEffect(() => {
    setChatFindOpen(open);
    if (open) return;
    stopReveal.current?.();
    clearMatches();
    ranges.current = [];
    activeRef.current = -1;
    setCount(0);
    setTruncated(false);
    setActive(-1);
  }, [open]);
  useEffect(() => () => {
    setChatFindOpen(false);
    clearMatches();
  }, []);

  // Capture phase: this is the app's meaning of the key, and it must arrive before
  // the browser guard's own handling. The terminal keeps its keys; there Ctrl+F is
  // the shell's. F3 is the browser's find-next, which the guard already cancels.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (isTerminalTarget(event.target) || dialogIsOpen()) return;
      if (shortcutMatches('find-in-chat', event)) {
        event.preventDefault();
        event.stopPropagation();
        setOpen(true);
        setFocusRequest(current => current + 1);
        return;
      }
      if (!open) return;
      if (event.key === 'F3') {
        event.preventDefault();
        event.stopPropagation();
        if (event.shiftKey) previous();
        else next();
        return;
      }
      if (event.key === 'Escape' && !event.defaultPrevented) {
        event.preventDefault();
        event.stopPropagation();
        close();
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [open, next, previous, close]);

  return { open, focusRequest, query, setQuery, count, truncated, active, next, previous, close };
}

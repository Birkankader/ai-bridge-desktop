import { useState, useCallback, useRef, useEffect } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, isQueueOperation, isEngineEventEnvelope } from '@/shared';
import { getTextContent, type LoadedMessageDto } from '@/types';

/**
 * How close to the end of the loaded history the cursor may get before the next
 * page is fetched. Small, because a page is 20: the fetch starts while the user
 * still has entries left to walk through, so the next Up press finds them there.
 */
const PREFETCH_MARGIN = 3;

/**
 * The text of one prompt entry, whichever shape the CLI wrote it in.
 *
 * A prompt typed while a turn was running has no `user` entry to read: the CLI
 * only recorded queue bookkeeping, which carries the text at the top level
 * instead of under `message.content`. Reading just one of the two shapes is what
 * made those prompts skip in the walk.
 */
function promptTextOf(entry: Record<string, unknown>): string {
  if (isEngineEventEnvelope(entry)) return entry.event.type === 'turn_started' ? entry.event.content : '';
  if (isQueueOperation(entry)) return typeof entry.content === 'string' ? entry.content : '';
  return getTextContent(entry as unknown as LoadedMessageDto);
}

/**
 * The prompts sent here followed by the fetched ones, newest first.
 *
 * The first page is fetched on demand, so it can arrive after prompts were sent
 * from this composer, and the CLI writes each prompt to the transcript as it takes
 * it. The newest fetched prompts can therefore repeat the oldest local ones; the
 * longest such run is left out once.
 */
function joinHistory(localSent: string[], fetched: string[]): string[] {
  for (let skip = 0; skip < localSent.length; skip++) {
    const older = localSent.slice(skip);
    if (older.length <= fetched.length && older.every((text, i) => fetched[i] === text)) {
      return [...localSent, ...fetched.slice(older.length)];
    }
  }
  return [...localSent, ...fetched];
}

interface PromptHistoryResponse {
  status: string;
  entries?: Record<string, unknown>[];
  hasMore?: boolean;
  oldestUuid?: string;
  error?: string;
}

interface UseInputHistoryArgs {
  workingDirectory: string | null | undefined;
  sessionId: string | null;
  /**
   * Shows a prompt that arrived after the Up press asking for it: the press that
   * starts the first fetch has nothing to show yet. `draft` is the composer text
   * at that press, which Down returns to. Returns whether it was shown; a composer
   * edited in the meantime should keep its text.
   */
  onRecall?: (text: string, draft: string) => boolean;
}

interface UseInputHistoryReturn {
  /** Record a prompt the user just sent, so Up finds it without a round trip. */
  pushToHistory: (value: string) => void;
  /** The previous prompt, or null when there is none (the key then falls through). */
  navigateUp: (currentValue: string) => string | null;
  /** The next prompt, or the draft that was being written when navigation began. */
  navigateDown: () => string | null;
  /** Abandon navigation and forget the saved draft. */
  resetHistory: () => void;
  isEmpty: boolean;
  isNavigating: boolean;
}

/**
 * The composer's up/down-arrow prompt history, for the current session only.
 *
 * The prompts come from the backend rather than from the loaded transcript. They
 * have to: a transcript page is 50 *entries*, and entries are overwhelmingly
 * tool_result plumbing, so measured over 119 sessions of this repo only 129 of
 * 3,190 typed prompts (4%) fall inside the newest page — and in the largest
 * session, none of its 193 prompts did. Deriving the history from `messages`, the
 * way this hook used to, therefore produced an empty or near-empty list for any
 * resumed session.
 *
 * Nothing is fetched until the first Up press that reaches the history: opening a
 * session costs no request (the backend reads the whole transcript to answer one).
 * Pages then arrive newest-first and are appended as the user walks back, never the
 * whole prompt list (which reaches 21MB for a session whose prompts carry pasted
 * screenshots).
 */
export function useInputHistory({
  workingDirectory,
  sessionId,
  onRecall,
}: UseInputHistoryArgs): UseInputHistoryReturn {
  const { send } = useBridge();
  const onRecallRef = useRef(onRecall);
  onRecallRef.current = onRecall;

  // Prompts fetched from the backend, newest first.
  const [fetched, setFetched] = useState<string[]>([]);
  // Prompts sent from this composer since the session was loaded, newest first.
  // Kept apart from `fetched` because the backend only learns about them once the
  // CLI has written them to the transcript; holding them here means Up finds the
  // prompt just sent immediately, with no round trip and no re-fetch.
  const [localSent, setLocalSent] = useState<string[]>([]);

  const [historyIndex, setHistoryIndex] = useState<number>(-1);
  const [unsavedDraft, setUnsavedDraft] = useState<string>('');

  // Paging state lives in refs: it changes as pages land but must never re-render
  // the composer, and the fetch callback reads the current values directly.
  const cursorRef = useRef<string | undefined>(undefined);
  const hasMoreRef = useRef(false);
  const loadingRef = useRef(false);
  // Guards against a page from a session the user has already left being applied
  // to the session they moved to.
  const loadedSessionRef = useRef<string | null>(null);
  // Whether the newest page was asked for in this session.
  const requestedRef = useRef(false);
  // The composer text of an Up press that found nothing loaded yet, until the
  // first page answers it.
  const pendingRecallRef = useRef<string | null>(null);

  // A first page that failed is asked for again by the next Up press.
  const forgetFirstRequest = useCallback(() => {
    requestedRef.current = false;
    pendingRecallRef.current = null;
  }, []);

  const fetchPage = useCallback(async (targetSessionId: string, beforeUuid?: string) => {
    if (!workingDirectory || loadingRef.current) return;
    loadingRef.current = true;
    try {
      const res = await send<PromptHistoryResponse>(MessageType.LOAD_PROMPT_HISTORY, {
        workingDir: workingDirectory,
        sessionId: targetSessionId,
        beforeUuid,
      });
      if (loadedSessionRef.current !== targetSessionId) return;
      if (res.status !== 'ok') {
        if (!beforeUuid) forgetFirstRequest();
        return;
      }

      // The backend sends the entries untouched, in transcript order. Reverse to
      // newest-first (the order Up walks) and take the text here, where display
      // processing belongs.
      const texts = (res.entries ?? [])
        .map(promptTextOf)
        .filter(text => text.trim().length > 0)
        .reverse();

      hasMoreRef.current = !!res.hasMore;
      cursorRef.current = res.oldestUuid;
      setFetched(prev => (beforeUuid ? [...prev, ...texts] : texts));

      const draft = pendingRecallRef.current;
      pendingRecallRef.current = null;
      if (draft !== null && texts.length > 0 && onRecallRef.current?.(texts[0], draft)) {
        setUnsavedDraft(draft);
        setHistoryIndex(0);
      }
    } catch {
      // A failed page leaves the history at whatever already loaded. Nothing to
      // report to the user: the arrow key simply stops finding older prompts.
      if (!beforeUuid && loadedSessionRef.current === targetSessionId) forgetFirstRequest();
    } finally {
      loadingRef.current = false;
    }
  }, [workingDirectory, send, forgetFirstRequest]);

  // The session this hook last reacted to. `undefined` means "not yet mounted",
  // which is distinct from `null` (mounted on a session that does not exist yet).
  const previousSessionRef = useRef<string | null | undefined>(undefined);

  // Drop everything the previous session had when the session changes. Its
  // history is fetched on the first Up press that needs it.
  useEffect(() => {
    const previous = previousSessionRef.current;
    previousSessionRef.current = sessionId;
    // Kept current in both branches: it is what tells a landing page which
    // session it belongs to, and a session born here still pages later.
    loadedSessionRef.current = sessionId;

    // A null → id change is not a switch to another conversation: it is this
    // composer's own session coming into existence, created by the prompt that
    // was just sent. Everything below would throw that prompt away and then ask
    // the backend for a transcript that either does not have it yet or has it
    // already — a lost entry or a duplicated one. A session born here has no
    // history but what was typed here, so leave it alone.
    if (previous === null && sessionId) {
      requestedRef.current = true;
      return;
    }

    setFetched([]);
    setLocalSent([]);
    setHistoryIndex(-1);
    setUnsavedDraft('');
    cursorRef.current = undefined;
    hasMoreRef.current = false;
    loadingRef.current = false;
    requestedRef.current = false;
    pendingRecallRef.current = null;
  }, [sessionId, workingDirectory]);

  const pushToHistory = useCallback((value: string) => {
    setLocalSent(prev => [value, ...prev]);
    setHistoryIndex(-1);
    setUnsavedDraft('');
    pendingRecallRef.current = null;
  }, []);

  const resetHistory = useCallback(() => {
    setHistoryIndex(-1);
    setUnsavedDraft('');
    pendingRecallRef.current = null;
  }, []);

  const history = joinHistory(localSent, fetched);

  const navigateUp = useCallback((currentValue: string): string | null => {
    const combined = joinHistory(localSent, fetched);
    const newIndex = historyIndex + 1;

    if (!requestedRef.current && sessionId && workingDirectory) {
      requestedRef.current = true;
      // With nothing to show, the page that lands answers this press.
      if (newIndex >= combined.length) pendingRecallRef.current = currentValue;
      void fetchPage(sessionId);
    }
    if (newIndex >= combined.length) return null;

    if (historyIndex === -1) setUnsavedDraft(currentValue);
    setHistoryIndex(newIndex);

    // Start the next page while entries are still left to walk, so it is already
    // there by the time the cursor reaches the end.
    if (
      hasMoreRef.current &&
      sessionId &&
      newIndex >= combined.length - PREFETCH_MARGIN
    ) {
      void fetchPage(sessionId, cursorRef.current);
    }

    return combined[newIndex];
  }, [localSent, fetched, historyIndex, sessionId, workingDirectory, fetchPage]);

  const navigateDown = useCallback((): string | null => {
    if (historyIndex === -1) return null;

    const newIndex = historyIndex - 1;
    setHistoryIndex(newIndex);
    if (newIndex === -1) return unsavedDraft;

    return joinHistory(localSent, fetched)[newIndex];
  }, [localSent, fetched, historyIndex, unsavedDraft]);

  return {
    pushToHistory,
    navigateUp,
    navigateDown,
    resetHistory,
    isEmpty: history.length === 0,
    isNavigating: historyIndex !== -1,
  };
}

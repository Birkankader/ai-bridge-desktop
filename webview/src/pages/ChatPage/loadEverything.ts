import { useCallback, useRef } from 'react';

/** How long a page of older messages gets to arrive before the load stops waiting for it. */
const PAGE_WAIT_POLL_MS = 20;
const PAGE_WAIT_POLLS = 100;

/** Where the chat on screen stands with its older pages, and how to ask for one. */
export interface OlderPages {
  sessionId: string | null;
  hasMoreOlder: boolean;
  oldestLoadedUuid: string | null;
  loadOlder: (sessionId: string, beforeUuid: string) => Promise<void>;
}

/**
 * Loads every older page of the chat on screen, one after another, as "load older messages"
 * would, until none is left. The export uses it so the file is the whole chat, and the changes
 * bar so its count covers the whole conversation.
 *
 * The returned function is stable and reads the latest state at every step. It stops when the
 * chat on screen changes, and throws when a requested page does not arrive.
 */
export function useLoadEverything(pages: OlderPages): () => Promise<void> {
  const latest = useRef(pages);
  latest.current = pages;
  return useCallback(async () => {
    const sessionId = latest.current.sessionId;
    while (latest.current.sessionId === sessionId && latest.current.hasMoreOlder && latest.current.oldestLoadedUuid && sessionId) {
      const cursor = latest.current.oldestLoadedUuid;
      await latest.current.loadOlder(sessionId, cursor);
      // The page reaches the state a moment after the request's answer.
      for (let poll = 0; poll < PAGE_WAIT_POLLS && latest.current.oldestLoadedUuid === cursor && latest.current.hasMoreOlder; poll++) {
        await new Promise(resolve => setTimeout(resolve, PAGE_WAIT_POLL_MS));
      }
      if (latest.current.oldestLoadedUuid === cursor) throw new Error('an older page did not arrive');
    }
  }, []);
}

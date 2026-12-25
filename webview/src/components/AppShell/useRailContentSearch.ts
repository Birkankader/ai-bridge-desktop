import { useCallback, useEffect, useRef, useState } from 'react';
import { useBridgeContextOrNull } from '@/contexts/BridgeContext';
import { MessageType, type ConversationSearchPage, type ConversationSearchResult } from '@/shared';

/** How long the rail waits after a keystroke before asking the backend for chat text. */
const CONTENT_SEARCH_DEBOUNCE_MS = 250;
/** The chats shown at first, and the ones each "Show more" adds. */
const CHATS_AT_A_TIME = 30;

export type RailContentSearchStatus = 'idle' | 'searching' | 'done';

export interface RailContentSearch {
  results: ConversationSearchResult[];
  /** The reading for the first chats; reading on for more is told by `more`. */
  status: RailContentSearchStatus;
  /** Whether another chat is known to wait behind the ones shown, or is being looked for. */
  more: 'none' | 'there' | 'reading';
  showMore: () => void;
}

/**
 * The content half of the rail's search: the title filter stays instant on the client, and this
 * asks the existing conversation search for matches inside the current project, or in every one,
 * after a short debounce. A keystroke cancels the search it replaces through the same search-id
 * mechanism the full panel uses, so a slow answer can never overwrite a newer query.
 *
 * One page of that search is a bounded slice of reading, and an empty one says nothing about the
 * rest: the pages are followed to the end, or until enough chats answered and one more is known to
 * wait, which is what `more` says; `showMore` reads on from there. A chat is one result, by the
 * first place that matched.
 */
export function useRailContentSearch(options: {
  query: string;
  workingDir: string | null;
  allProjects?: boolean;
  enabled: boolean;
}): RailContentSearch {
  const { query, allProjects = false, enabled } = options;
  // The function alone: the bridge around it is a new one after every request that failed.
  const send = useBridgeContextOrNull()?.send;
  // In every project the folder only names where the request comes from: opening a chat of another
  // one moves the window, and what was found stays.
  const folder = useRef(options.workingDir);
  if (!allProjects || !folder.current) folder.current = options.workingDir;
  const workingDir = folder.current;
  const [found, setFound] = useState<ConversationSearchResult[]>([]);
  const [shown, setShown] = useState(CHATS_AT_A_TIME);
  const [status, setStatus] = useState<RailContentSearchStatus>('idle');
  const [readingOn, setReadingOn] = useState(false);
  // Named as long as the core keeps a place for it: while it reads, and while more can be read.
  const searchId = useRef<string | null>(null);
  const readTo = useRef<((chats: number) => Promise<void>) | null>(null);
  const generation = useRef(0);

  const cancel = useCallback(() => {
    const id = searchId.current;
    searchId.current = null;
    if (id) void send?.(MessageType.CANCEL_CONVERSATION_SEARCH, { searchId: id }).catch(() => {});
  }, [send]);

  useEffect(() => {
    const text = query.trim();
    generation.current++;
    const current = generation.current;
    cancel();
    readTo.current = null;
    setFound([]);
    setShown(CHATS_AT_A_TIME);
    setReadingOn(false);
    if (!enabled || !workingDir || text.length < 2 || !send) {
      setStatus('idle');
      return;
    }
    setStatus('searching');
    const timer = window.setTimeout(() => {
      const id = crypto.randomUUID();
      searchId.current = id;
      const replaced = () => generation.current !== current;
      const chats = new Map<string, ConversationSearchResult>();
      let cursor: string | null = null;
      const ask = (from: string | null) => send<ConversationSearchPage>(MessageType.SEARCH_CONVERSATIONS, {
        searchId: id, query: text, workingDir, allProjects, limit: 50, ...(from ? { cursor: from } : {}),
      });
      const read = async (wanted: number) => {
        try {
          // The core keeps a place for some minutes: a search left for longer reads from the start again.
          let page = await ask(cursor).catch((error) => {
            if (!cursor || replaced()) throw error;
            return ask(null);
          });
          for (;;) {
            if (replaced()) return;
            const before = chats.size;
            for (const result of page.results) {
              if (!chats.has(result.sessionId)) chats.set(result.sessionId, result);
            }
            if (chats.size > before) setFound([...chats.values()]);
            cursor = page.nextCursor;
            // One chat over what was asked for says that there is more.
            if (!cursor || chats.size > wanted) break;
            page = await ask(cursor);
          }
        } catch {
          // Cancelled, or it failed: what was found before that stays.
          cursor = null;
        }
        if (!replaced() && !cursor) searchId.current = null;
      };
      readTo.current = async (wanted) => {
        if (cursor && chats.size <= wanted) await read(wanted);
      };
      void read(CHATS_AT_A_TIME).then(() => { if (!replaced()) setStatus('done'); });
    }, CONTENT_SEARCH_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [query, workingDir, allProjects, enabled, send, cancel]);

  useEffect(() => () => {
    generation.current++;
    cancel();
  }, [cancel]);

  const showMore = useCallback(() => {
    if (status !== 'done' || readingOn) return;
    const wanted = shown + CHATS_AT_A_TIME;
    const current = generation.current;
    setShown(wanted);
    setReadingOn(true);
    void readTo.current?.(wanted).then(() => { if (generation.current === current) setReadingOn(false); });
  }, [status, readingOn, shown]);

  return {
    results: found.slice(0, shown),
    status,
    more: readingOn ? 'reading' : found.length > shown ? 'there' : 'none',
    showMore,
  };
}

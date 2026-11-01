import { useCallback, useEffect, useRef, useState } from 'react';
import { useBridgeContextOrNull } from '@/contexts/BridgeContext';
import { MessageType, type ConversationSearchPage, type ConversationSearchResult } from '@/shared';

/** How long the rail waits after a keystroke before asking the backend for chat text. */
const CONTENT_SEARCH_DEBOUNCE_MS = 250;

export type RailContentSearchStatus = 'idle' | 'searching' | 'done';

/**
 * The content half of the rail's search: the title filter stays instant on the client, and this
 * asks the existing conversation search for matches inside the current project after a short
 * debounce. A keystroke cancels the search it replaces through the same search-id mechanism the
 * full panel uses, so a slow answer can never overwrite a newer query.
 */
export function useRailContentSearch(options: {
  query: string;
  workingDir: string | null;
  enabled: boolean;
}): { results: ConversationSearchResult[]; status: RailContentSearchStatus } {
  const { query, workingDir, enabled } = options;
  const bridge = useBridgeContextOrNull();
  const [results, setResults] = useState<ConversationSearchResult[]>([]);
  const [status, setStatus] = useState<RailContentSearchStatus>('idle');
  const searchId = useRef<string | null>(null);
  const generation = useRef(0);

  const cancel = useCallback(() => {
    const id = searchId.current;
    searchId.current = null;
    if (id && bridge) {
      void bridge.send(MessageType.CANCEL_CONVERSATION_SEARCH, { searchId: id }).catch(() => {});
    }
  }, [bridge]);

  useEffect(() => {
    const text = query.trim();
    generation.current++;
    const current = generation.current;
    cancel();
    if (!enabled || !workingDir || text.length < 2 || !bridge) {
      setResults([]);
      setStatus('idle');
      return;
    }
    setResults([]);
    setStatus('searching');
    const timer = window.setTimeout(() => {
      const id = crypto.randomUUID();
      searchId.current = id;
      void bridge
        .send<ConversationSearchPage>(MessageType.SEARCH_CONVERSATIONS, {
          searchId: id,
          query: text,
          workingDir,
          allProjects: false,
          limit: 50,
        })
        .then((page) => {
          if (generation.current !== current || searchId.current !== id) return;
          searchId.current = null;
          setResults(page.results);
          setStatus('done');
        })
        .catch(() => {
          if (generation.current !== current || searchId.current !== id) return;
          searchId.current = null;
          setResults([]);
          setStatus('done');
        });
    }, CONTENT_SEARCH_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [query, workingDir, enabled, bridge, cancel]);

  useEffect(() => () => {
    generation.current++;
    cancel();
  }, [cancel]);

  return { results, status };
}

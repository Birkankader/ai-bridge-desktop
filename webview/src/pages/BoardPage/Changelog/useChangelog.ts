import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import toast from 'react-hot-toast';
import { useBridge } from '@/hooks/useBridge';
import {
  MessageType,
  type ChangelogEntryChange,
  type ChangelogLanguage,
  type ChangelogView,
} from '@/shared';
import { messageOf } from '../useWork';
import { withChanges } from './entries';

const CHANGELOG_QUERY_KEY = [MessageType.GET_CHANGELOG] as const;
/** What the window asks for again when the user comes back to it. */
export const CHANGELOG_QUERY_KEYS = [CHANGELOG_QUERY_KEY];

export interface ChangelogSettingsChange {
  following?: boolean;
  branch?: string;
  language?: ChangelogLanguage;
  releasePattern?: string | null;
  /** The address of a Confluence page, or null for none. */
  parentAddress?: string | null;
}

/** The projects whose changelog the app keeps, asked once before a project is chosen. */
export function useChangelogProjects() {
  const { send, isConnected } = useBridge();
  return useQuery({
    queryKey: [...CHANGELOG_QUERY_KEY, null],
    enabled: isConnected,
    retry: false,
    queryFn: () => send<ChangelogView>(MessageType.GET_CHANGELOG, {}),
  });
}

/**
 * The changelog of one project and one release (null: the one the core finds most useful, the
 * newest release until it is sent, then what is unreleased). The core pushes that something
 * changed and the page asks again. While the user's own changes are on their way it does not: each
 * is shown at once, they go one after another, and the answer of the last is the state they left.
 */
export function useChangelog(folder: string | null, release: string | null) {
  const { send, subscribe, isConnected } = useBridge();
  const client = useQueryClient();
  const queryKey = useMemo(() => [...CHANGELOG_QUERY_KEY, folder, release], [folder, release]);
  // `missed`: something else changed the changelog meanwhile, so the last answer may be older than it.
  const changes = useRef({ last: Promise.resolve(), left: 0, missed: false });
  const [refreshing, setRefreshing] = useState(false);

  const query = useQuery({
    queryKey,
    enabled: isConnected && folder !== null,
    retry: false,
    staleTime: 30_000,
    refetchOnMount: 'always',
    // Another release of the same project keeps the toolbar while its entries are read.
    placeholderData: (previous, before) => (before?.queryKey[1] === folder ? previous : undefined),
    queryFn: () => send<ChangelogView>(MessageType.GET_CHANGELOG, { workingDir: folder, ...(release ? { release } : {}) }),
  });

  useEffect(() => subscribe(MessageType.CHANGELOG_CHANGED, () => {
    if (changes.current.left > 0) changes.current.missed = true;
    else void client.invalidateQueries({ queryKey: CHANGELOG_QUERY_KEY });
  }), [client, subscribe]);

  /** Send a request that answers with the whole view, and show it. */
  const ask = useCallback(async (type: MessageType, payload: Record<string, unknown>) => {
    const shown = client.getQueryData<ChangelogView>(queryKey)?.release;
    const answer = await send<ChangelogView>(type, { workingDir: folder, ...(shown ? { release: shown } : {}), ...payload });
    if (changes.current.left > 0) changes.current.missed = true;
    else client.setQueryData(queryKey, answer);
    return answer;
  }, [client, folder, queryKey, send]);

  const update = useCallback((entries: ChangelogEntryChange[]) => {
    if (entries.length === 0) return;
    void client.cancelQueries({ queryKey });
    client.setQueryData<ChangelogView>(queryKey, view => (view ? withChanges(view, entries) : view));
    const line = changes.current;
    const shown = client.getQueryData<ChangelogView>(queryKey)?.release;
    line.left += 1;
    line.last = line.last.then(async () => {
      let answer: ChangelogView | null = null;
      try {
        answer = await send<ChangelogView>(MessageType.UPDATE_CHANGELOG_ENTRIES, { workingDir: folder, release: shown, entries });
      } catch (error) {
        toast.error(messageOf(error));
      }
      line.left -= 1;
      if (line.left > 0) return;
      if (answer) client.setQueryData(queryKey, answer);
      if (!answer || line.missed) void client.invalidateQueries({ queryKey: CHANGELOG_QUERY_KEY });
      line.missed = false;
    });
  }, [client, folder, queryKey, send]);

  const write = useCallback((commits: string[]) => {
    void ask(MessageType.WRITE_CHANGELOG_ENTRIES, { commits }).catch((error: unknown) => toast.error(messageOf(error)));
  }, [ask]);

  const revise = useCallback((commit: string, instruction: string) => (
    ask(MessageType.REVISE_CHANGELOG_ENTRY, { commit, instruction })
  ), [ask]);

  const updateSettings = useCallback((change: ChangelogSettingsChange) => (
    ask(MessageType.UPDATE_CHANGELOG_SETTINGS, { ...change })
  ), [ask]);

  const sendPage = useCallback((title: string) => ask(MessageType.SEND_CHANGELOG, { title }), [ask]);

  const refresh = useCallback(async () => {
    setRefreshing(true);
    try {
      await ask(MessageType.GET_CHANGELOG, { fetch: true });
    } catch (error) {
      toast.error(messageOf(error));
    } finally {
      setRefreshing(false);
    }
  }, [ask]);

  return { query, refreshing, update, write, revise, updateSettings, sendPage, refresh };
}

export type ChangelogActions = ReturnType<typeof useChangelog>;

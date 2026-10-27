import { createContext, useContext, useCallback, useEffect, useRef, type ReactNode } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import { useWorkingDir } from '@/contexts/WorkingDirContext';
import type { CliConfigControlResponse } from '@/types/slashCommand';
import { MessageType } from '@/shared';

interface CliConfigContextValue {
  controlResponse: CliConfigControlResponse | null;
  isLoading: boolean;
  /** Respawn the CLI for a new catalog (`/reload`, an identity change). */
  refresh: () => Promise<void>;
  /** Re-ask the backend when the catalog is older than {@link CATALOG_FRESH_MS}; never respawns by itself. */
  revalidate: () => Promise<void>;
}

/**
 * How long a loaded catalog counts as current for {@link CliConfigContextValue.revalidate}.
 * Matches the backend's own cache lifetime (`loadCliConfig.ts`), so a revalidation
 * inside the window would only be answered from that cache anyway.
 */
const CATALOG_FRESH_MS = 30_000;

const CliConfigContext = createContext<CliConfigContextValue | null>(null);

interface Props {
  children: ReactNode;
}

/** Only settings that can change the CLI identity/catalog belong here. UI and
 * reasoning preferences must not cause another metadata process on each save. */
function configIdentity(type: string, data: unknown): string | undefined {
  if (!data || typeof data !== 'object') return undefined;
  const value = data as Record<string, unknown>;
  if (type === MessageType.GET_ACCOUNT) {
    const account = (value.account ?? {}) as Record<string, unknown>;
    return JSON.stringify([
      value.loggedIn, account.authMethod, account.email, account.orgId, account.subscriptionType,
    ]);
  }
  const settings = value.settings as Record<string, unknown> | undefined;
  if (!settings) return undefined;
  const env = settings.env as Record<string, unknown> | undefined;
  if (type === MessageType.GET_SETTINGS) {
    // The harness decides which agent answers the catalog (models, commands).
    return JSON.stringify([settings.cliPath ?? null, env?.CLAUDE_CONFIG_DIR ?? null, settings.harness ?? null]);
  }
  return JSON.stringify([
    Object.entries(env ?? {}).sort(([a], [b]) => a.localeCompare(b)),
    settings.apiKeyHelper ?? null,
    settings.forceLoginMethod ?? null,
    settings.forceLoginOrgUUID ?? null,
  ]);
}

export function CliConfigProvider(props: Props) {
  const { children } = props;
  const { isConnected, send } = useBridge();
  // Absent in tests that mock the context: load as before.
  const { workingDirectory, loadsChatData = true } = useWorkingDir();
  const queryClient = useQueryClient();
  const forcedRefresh = useRef<{ workingDirectory: string | null } | null>(null);

  // Key by workingDir so each project's commands/skills are cached separately
  // (the backend is shared across IDE projects). A new webview can reuse the
  // backend's config instead of starting another CLI merely because a tab opened.
  // Only an explicit refresh (/reload, an identity change) bypasses that cache.
  const { data, isPending } = useQuery<CliConfigControlResponse | null>({
    queryKey: [MessageType.GET_CLI_CONFIG, workingDirectory],
    enabled: isConnected && loadsChatData,
    queryFn: async () => {
      const refresh = forcedRefresh.current?.workingDirectory === workingDirectory;
      if (refresh) forcedRefresh.current = null;
      const response = await send(MessageType.GET_CLI_CONFIG, {
        workingDir: workingDirectory ?? undefined,
        refresh,
      });
      const cr = (response as Record<string, unknown>)?.controlResponse as
        | CliConfigControlResponse
        | undefined;
      if (!cr) {
        console.warn('[CliConfigContext] No controlResponse in response');
        return null;
      }
      return cr;
    },
    // Re-check the shared backend cache on remount while retaining the visible
    // list. Focus/network changes must not launch metadata probes; explicit
    // refresh still picks up runtime-added commands and skills immediately.
    staleTime: 0,
    gcTime: 5 * 60 * 1000,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    retry: false,
  });

  const refresh = useCallback(async () => {
    const request = { workingDirectory };
    forcedRefresh.current = request;
    try {
      await queryClient.invalidateQueries(
        { queryKey: [MessageType.GET_CLI_CONFIG, workingDirectory], exact: true },
        // The bridge request cannot be cancelled. Join an in-flight probe so a
        // rapid palette reopen doesn't abandon it and start another initialize.
        { cancelRefetch: false },
      );
    } finally {
      // If a probe was already running, it satisfied this refresh. Do not leave
      // a force flag behind for a later unrelated mount or project navigation.
      if (forcedRefresh.current === request) forcedRefresh.current = null;
    }
  }, [queryClient, workingDirectory]);

  // Opening the palette picks up skills and commands added on disk since the
  // last load (issue #176). Forcing a respawn on every open started a CLI each
  // time; a plain refetch lets the backend answer from its cache instead.
  const revalidate = useCallback(async () => {
    const queryKey = [MessageType.GET_CLI_CONFIG, workingDirectory];
    const loadedAt = queryClient.getQueryState(queryKey)?.dataUpdatedAt ?? 0;
    if (Date.now() - loadedAt < CATALOG_FRESH_MS) return;
    await queryClient.invalidateQueries({ queryKey, exact: true }, { cancelRefetch: false });
  }, [queryClient, workingDirectory]);

  useEffect(() => {
    if (!isConnected) return;
    const identities = new Map<string, string>();
    const keys = [
      [MessageType.GET_ACCOUNT, workingDirectory],
      [MessageType.GET_SETTINGS, 'merged', workingDirectory],
      [MessageType.GET_CLAUDE_SETTINGS, 'merged', workingDirectory],
    ];
    for (const key of keys) {
      const identity = configIdentity(key[0]!, queryClient.getQueryData(key));
      if (identity !== undefined) identities.set(key[0]!, identity);
    }

    let active = true;
    let changed = false;
    let refreshing = false;
    const refreshIdentity = async () => {
      changed = true;
      if (refreshing) return;
      refreshing = true;
      try {
        // An older in-flight probe may still use the previous account. Let it
        // finish, then issue one fresh probe; never cancel an unabortable RPC.
        if (queryClient.isFetching({ queryKey: [MessageType.GET_CLI_CONFIG, workingDirectory], exact: true })) {
          await refresh();
        }
        while (active && changed) {
          changed = false;
          await refresh();
        }
      } finally {
        refreshing = false;
      }
    };

    // Observe the queries already maintained by Auth/Settings providers. Their
    // first successful loads only seed the comparison, avoiding a second CLI
    // initialization during startup. Repeated auth focus checks do nothing
    // until the actual identity changes (including a login outside the GUI).
    const unsubscribe = queryClient.getQueryCache().subscribe(({ query }) => {
      const key = query.queryKey;
      const watched = keys.some((candidate) => candidate.length === key.length
        && candidate.every((part, index) => part === key[index]));
      if (!watched) return;
      const type = key[0] as string;
      const next = configIdentity(type, query.state.data);
      if (next === undefined) return;
      const previous = identities.get(type);
      identities.set(type, next);
      if (previous !== undefined && previous !== next) {
        void refreshIdentity().catch((error) => {
          console.warn('[CliConfigContext] Failed to refresh changed CLI identity:', error);
        });
      }
    });
    return () => {
      active = false;
      unsubscribe();
    };
  }, [isConnected, queryClient, refresh, workingDirectory]);

  return (
    <CliConfigContext.Provider
      value={{ controlResponse: data ?? null, isLoading: isPending, refresh, revalidate }}
    >
      {children}
    </CliConfigContext.Provider>
  );
}

export function useCliConfig(): CliConfigContextValue {
  const context = useContext(CliConfigContext);
  if (!context) {
    throw new Error('useCliConfig must be used within a CliConfigProvider');
  }
  return context;
}

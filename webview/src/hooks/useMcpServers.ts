import { useCallback } from 'react';
import { useQuery, useMutation, useQueryClient } from '@tanstack/react-query';
import { useBridge } from './useBridge';
import { useWorkingDir } from '@/contexts/WorkingDirContext';
import { MessageType, McpServer, McpServerStatus } from '@/shared';

export const MCP_SERVERS_QUERY_KEY = ['mcp-servers'] as const;

interface McpServersData {
  servers: McpServer[];
  configPath?: string;
}

export interface UseMcpServersReturn {
  servers: McpServer[];
  /** Display path of the global config file (~/.claude.json or $CLAUDE_CONFIG_DIR/.claude.json). */
  configPath?: string;
  loading: boolean;
  refreshing: boolean;
  error: string | null;
  /** Read the list again. Every read re-runs each server's health check. */
  fetch: () => Promise<void>;
  /**
   * `reconnect`, `addServer` and `removeServer` leave the list to the caller's
   * {@link fetch}: an edit is a remove and an add, and adding several servers is
   * several adds, so refreshing after each step ran the health checks once per
   * step. The caller reads the list once the whole action is done.
   */
  reconnect: (name: string) => Promise<McpServer | null>;
  /** Shows the toggle at once and reads the list again by itself. */
  setEnabled: (name: string, enabled: boolean) => Promise<void>;
  addServer: (name: string, config: Record<string, unknown>, scope: string) => Promise<void>;
  removeServer: (name: string, scope: string) => Promise<void>;
  /** Sign out via `claude mcp logout`. Rejects with the CLI's own error text. */
  clearAuth: (name: string) => Promise<void>;
}

export function useMcpServers(): UseMcpServersReturn {
  const { send } = useBridge();
  const queryClient = useQueryClient();
  // The CLI's project/local scope (.mcp.json) is cwd-relative, so every MCP
  // command must run in the active workspace root — the same dir chat uses.
  const { workingDirectory } = useWorkingDir();
  const workingDir = workingDirectory ?? undefined;
  // Key by workspace so switching projects refetches instead of showing stale
  // project-scope servers. invalidate() below matches the prefix either way.
  const mcpQueryKey = [...MCP_SERVERS_QUERY_KEY, workingDirectory] as const;

  const { data, isPending: loading, isFetching: refreshing, error: queryError } = useQuery({
    queryKey: mcpQueryKey,
    queryFn: async (): Promise<McpServersData> => {
      const res = await send<{ status: string; servers?: McpServer[]; configPath?: string; error?: string }>(
        MessageType.GET_MCP_SERVERS,
        { workingDir },
        // Explicit panel discovery queues CLI health checks to cap CPU/memory;
        // several slow servers can exceed the ordinary 30-second RPC window.
        { timeout: 300_000 },
      );
      if (res.status === 'ok' && res.servers) {
        return { servers: res.servers, configPath: res.configPath };
      }
      throw new Error(res.error ?? 'Failed to load MCP servers');
    },
    // MCP server status changes at runtime, so stale=0 — within gcTime the cache shows immediately, then refreshes in the background
    staleTime: 0,
    gcTime: 5 * 60 * 1000,
    retry: false,
  });

  const servers = data?.servers ?? [];
  const configPath = data?.configPath;
  const error = queryError instanceof Error ? queryError.message : (queryError != null ? String(queryError) : null);

  const invalidate = useCallback(
    async () => { await queryClient.invalidateQueries({ queryKey: MCP_SERVERS_QUERY_KEY }); },
    [queryClient],
  );

  const reconnectMutation = useMutation({
    mutationFn: async (name: string) => {
      const res = await send<{ status: string; server?: McpServer; error?: string }>(
        MessageType.RECONNECT_MCP_SERVER,
        { name, workingDir },
      );
      return res.server ?? null;
    },
  });

  const setEnabledMutation = useMutation({
    mutationFn: async ({ name, enabled }: { name: string; enabled: boolean }) => {
      await send(MessageType.SET_MCP_SERVER_ENABLED, { name, enabled });
    },
    // Optimistically reflect the toggle: a full refetch re-runs every server's
    // health check (seconds), so without this the list/detail looks stale until
    // it completes. onSettled re-syncs with the backend's real status.
    onMutate: async ({ name, enabled }) => {
      await queryClient.cancelQueries({ queryKey: MCP_SERVERS_QUERY_KEY });
      const previous = queryClient.getQueryData<McpServersData>(mcpQueryKey);
      queryClient.setQueryData<McpServersData>(mcpQueryKey, (old) =>
        old
          ? {
              ...old,
              servers: old.servers.map((s) =>
                s.name === name
                  ? {
                      ...s,
                      status: enabled ? McpServerStatus.PENDING : McpServerStatus.DISABLED,
                      error: enabled ? s.error : null,
                    }
                  : s,
              ),
            }
          : old,
      );
      return { previous };
    },
    onError: (_err, _vars, ctx) => {
      if (ctx?.previous) queryClient.setQueryData(mcpQueryKey, ctx.previous);
    },
    onSettled: () => { void invalidate(); },
  });

  const addServerMutation = useMutation({
    mutationFn: async ({ name, config, scope }: { name: string; config: Record<string, unknown>; scope: string }) => {
      const res = await send<{ status: string; error?: string }>(MessageType.ADD_MCP_SERVER, { name, config, scope, workingDir });
      if (res.status !== 'ok') throw new Error(res.error ?? 'Failed to add MCP server');
    },
  });

  const removeServerMutation = useMutation({
    mutationFn: async ({ name, scope }: { name: string; scope: string }) => {
      const res = await send<{ status: string; error?: string }>(MessageType.REMOVE_MCP_SERVER, { name, scope, workingDir });
      if (res.status !== 'ok') throw new Error(res.error ?? 'Failed to remove MCP server');
    },
  });

  const clearAuthMutation = useMutation({
    mutationFn: async (name: string) => {
      const res = await send<{ status: string; error?: string }>(MessageType.CLEAR_MCP_SERVER_AUTH, { name, workingDir });
      if (res.status !== 'ok') throw new Error(res.error ?? 'Sign-out failed');
    },
    onSuccess: () => { void invalidate(); },
  });

  return {
    servers,
    configPath,
    loading,
    refreshing,
    error,
    fetch: invalidate,
    reconnect: (name) => reconnectMutation.mutateAsync(name),
    setEnabled: (name, enabled) => setEnabledMutation.mutateAsync({ name, enabled }),
    addServer: (name, config, scope) => addServerMutation.mutateAsync({ name, config, scope }),
    removeServer: (name, scope) => removeServerMutation.mutateAsync({ name, scope }),
    clearAuth: (name) => clearAuthMutation.mutateAsync(name),
  };
}

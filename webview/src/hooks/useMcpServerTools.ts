import { useQuery, type UseQueryResult } from '@tanstack/react-query';
import { useBridge } from './useBridge';
import { useWorkingDir } from '@/contexts/WorkingDirContext';
import { MessageType, McpServerConfig, McpServerTool } from '@/shared';

/**
 * The backend could not sign in to this server, because signing in is the Claude
 * CLI's job (`claude mcp login`) and this path has no CLI session to borrow.
 *
 * A separate type rather than a flagged result, so the detail view can tell this
 * apart from a genuine failure with `instanceof` and show an explanation instead
 * of an error message (see McpServerDetail's tools block).
 */
export class McpToolsNeedCliSessionError extends Error {
  constructor() {
    super('MCP tools need a CLI session');
    this.name = 'McpToolsNeedCliSessionError';
  }
}

/**
 * Fetch one MCP server's tool list on demand (used by the server detail view).
 *
 * The backend prefers the tools a running Claude CLI already reported for the
 * workspace; with no such session it connects via the MCP SDK and runs the
 * standard `tools/list` — there is no `claude` CLI command for this. We pass the
 * server's `config` (already known from the list) so the backend doesn't re-run
 * `claude mcp get`. Only enabled for connected, probeable servers.
 *
 * `workingDir` goes along because both sources are workspace-scoped: the backend
 * spawns the server with the workspace's own config files layered in, and it is
 * the key that finds the running CLI to ask. The query key carries it for that
 * reason.
 */
export function useMcpServerTools(
  name: string,
  config: McpServerConfig | null,
  enabled: boolean,
): UseQueryResult<McpServerTool[], Error> {
  const { send } = useBridge();
  const { workingDirectory } = useWorkingDir();
  const workingDir = workingDirectory ?? undefined;

  return useQuery({
    queryKey: ['mcp-tools', name, workingDirectory],
    enabled: enabled && config !== null,
    queryFn: async () => {
      const res = await send<{
        status: string;
        tools?: McpServerTool[];
        error?: string;
      }>(MessageType.GET_MCP_SERVER_TOOLS, { name, config, workingDir });
      if (res.status === 'ok') return res.tools ?? [];
      // Sign-in is stored by the Claude CLI, so this is not a failure to report
      // as one; the caller explains where the tool list comes from instead.
      if (res.status === 'needs-auth') throw new McpToolsNeedCliSessionError();
      throw new Error(res.error ?? 'Failed to load tools');
    },
    // A server's tools rarely change between reconnects, so cache briefly to
    // avoid re-connecting every time the user re-opens the same detail view.
    staleTime: 60_000,
    gcTime: 5 * 60_000,
    retry: false,
  });
}

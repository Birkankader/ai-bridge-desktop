import { useEffect, useRef } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from './useBridge';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { MessageType } from '@/shared';

interface AgentTranscriptData {
  entries: Record<string, unknown>[];
  truncated: boolean;
}

/**
 * The least time between two reads of a running agent's transcript. Stats ticks
 * land several times a second, and each read sends the whole transcript.
 */
const REFRESH_MIN_MS = 2000;

/**
 * Load one workflow agent's full transcript for the Background tasks detail
 * modal (issue #347). `fingerprint` should change whenever the agent's live
 * stats (tokens/tools/durationMs) change, so a running agent's transcript is
 * read again as WORKFLOW_PROGRESS updates arrive — no separate polling needed.
 *
 * The cache key is the agent (and the project it is read for) alone. A key per fingerprint made every tick a new
 * entry: a fresh read each time, with no throttle and the old copies kept for
 * the cache lifetime. A change now re-reads the one entry, at most once per
 * {@link REFRESH_MIN_MS}, and the last change is always followed by a read.
 */
export function useAgentTranscript(
  transcriptDir: string | undefined,
  agentId: string | undefined,
  fingerprint?: string | number,
) {
  const { send } = useBridge();
  const queryClient = useQueryClient();
  // The project this window works in. The transcript lives under that project's Claude config
  // directory, which the backend can only name from the project (each project may set its own
  // CLAUDE_CONFIG_DIR); without it the backend reads the global one.
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? undefined;

  // The agent and stats the cache was last asked to reflect.
  const seen = useRef<{ transcriptDir?: string; agentId?: string; fingerprint?: string | number }>({});
  // Whether stats changed since the last read was started, and the pending read.
  const stale = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  // Bumped when the agent changes or the hook unmounts, so a read that lands
  // afterwards schedules nothing more.
  const generation = useRef(0);

  useEffect(() => {
    const previous = seen.current;
    seen.current = { transcriptDir, agentId, fingerprint };
    // Another agent, or its first stats: the query's own load covers it.
    if (previous.transcriptDir !== transcriptDir || previous.agentId !== agentId) return;
    if (previous.fingerprint === undefined || previous.fingerprint === fingerprint) return;

    stale.current = true;
    if (timer.current) return;
    const filters = { queryKey: ['agent-transcript', transcriptDir, agentId, workingDir], exact: true };
    const current = generation.current;
    const schedule = () => {
      const loadedAt = queryClient.getQueryState(filters.queryKey)?.dataUpdatedAt ?? 0;
      timer.current = setTimeout(() => {
        timer.current = undefined;
        // A read under way began before the change, so its answer may predate
        // it. Count the wait from when it lands, then read once more.
        if (queryClient.isFetching(filters)) {
          void queryClient.refetchQueries(filters, { cancelRefetch: false }).finally(() => {
            if (generation.current === current && !timer.current) schedule();
          });
          return;
        }
        if (!stale.current) return;
        stale.current = false;
        void queryClient.invalidateQueries(filters, { cancelRefetch: false });
      }, Math.max(0, loadedAt + REFRESH_MIN_MS - Date.now()));
    };
    schedule();
  }, [queryClient, transcriptDir, agentId, fingerprint, workingDir]);

  // A pending read belongs to the agent it was scheduled for.
  useEffect(() => () => {
    generation.current++;
    clearTimeout(timer.current);
    timer.current = undefined;
    stale.current = false;
  }, [transcriptDir, agentId]);

  return useQuery({
    queryKey: ['agent-transcript', transcriptDir, agentId, workingDir],
    queryFn: async (): Promise<AgentTranscriptData> => {
      const res = await send<{
        status: string;
        entries?: Record<string, unknown>[];
        truncated?: boolean;
        error?: string;
      }>(MessageType.GET_AGENT_TRANSCRIPT, { transcriptDir, agentId, ...(workingDir ? { workingDir } : {}) });
      if (res.status !== 'ok') throw new Error(res.error ?? 'Failed to load transcript');
      return { entries: res.entries ?? [], truncated: !!res.truncated };
    },
    enabled: !!transcriptDir && !!agentId,
    // Reopening the modal within the window shows the copy already held.
    staleTime: REFRESH_MIN_MS,
  });
}

import { useCallback, useContext, useEffect, useRef } from 'react';
import { QueryClientContext, useQuery } from '@tanstack/react-query';
import { useBridge } from './useBridge';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { queryClient as appQueryClient } from '@/lib/queryClient';
import { HARNESS_IDS, isHarnessId, MessageType, type HarnessId, type HarnessStatus } from '@/shared';

/** `--version` probes start each harness once, which takes a few seconds for a node-based one. */
const STATUS_TIMEOUT_MS = 90_000;

/**
 * A probe starts every optional agent once, so it is not repeated at every visit: an install
 * (`HARNESS_INSTALL_STATUS`) and the Refresh button ask again, and so does a visit after this.
 */
const STATUS_STALE_MS = 5 * 60 * 1000;

/** The agents the last answer found, so the next visit can list them before its own probe answers. */
export const INSTALLED_AGENTS_KEY = 'aibridge:installedAgents';

function readCache(): Set<HarnessId> | null {
  try {
    const raw = window.localStorage.getItem(INSTALLED_AGENTS_KEY);
    if (!raw) return null;
    const value: unknown = JSON.parse(raw);
    return Array.isArray(value) ? new Set(value.filter(isHarnessId)) : null;
  } catch {
    return null;
  }
}

function writeCache(statuses: HarnessStatus[]) {
  try {
    window.localStorage.setItem(INSTALLED_AGENTS_KEY,
      JSON.stringify(statuses.filter((status) => status.installed).map((status) => status.harness)));
  } catch {
    // A window that cannot store it probes again next time, which is all the cache saves.
  }
}

export interface HarnessStatuses {
  /** This window's answer, or `null` while there is none (asking, or the probe failed). */
  statuses: HarnessStatus[] | null;
  /**
   * The agents found on this computer, the built-in one always among them: from this window's
   * answer, else from the last answer any window had, else `null`.
   */
  installed: Set<HarnessId> | null;
  /** A probe is running. */
  checking: boolean;
  /** The last probe failed. */
  error: boolean;
  /** Ask again (the Refresh button, a location saved). */
  refresh: () => Promise<void>;
}

/**
 * Which optional agents are installed, as `GET_HARNESS_STATUS` answers for the folder on screen:
 * one request for every part of the window that asks, kept for a few minutes.
 * `enabled: false` asks nothing and reads only what is already known.
 */
export function useHarnessStatuses({ enabled = true }: { enabled?: boolean } = {}): HarnessStatuses {
  const { send, subscribe } = useBridge();
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  // The app's providers give the client; a row drawn on its own (a test) uses the app's client.
  const client = useContext(QueryClientContext) ?? appQueryClient;
  const queryKey = [MessageType.GET_HARNESS_STATUS, workingDir] as const;

  const query = useQuery({
    queryKey,
    enabled,
    staleTime: STATUS_STALE_MS,
    retry: false,
    queryFn: async (): Promise<HarnessStatus[]> => {
      const res = await send<{ status?: string; harnesses?: HarnessStatus[] }>(
        MessageType.GET_HARNESS_STATUS, { workingDir }, { timeout: STATUS_TIMEOUT_MS },
      );
      if (res?.status === 'error' || !Array.isArray(res?.harnesses)) throw new Error('status');
      writeCache(res.harnesses);
      return res.harnesses;
    },
  }, client);

  // An install changes the answer. Several parts of a window listen; they share one request.
  useEffect(() => {
    if (!enabled) return undefined;
    return subscribe(MessageType.HARNESS_INSTALL_STATUS, () => {
      void client.invalidateQueries({ queryKey: [MessageType.GET_HARNESS_STATUS] }, { cancelRefetch: false });
    });
  }, [client, enabled, subscribe]);

  const { refetch } = query;
  const refresh = useCallback(async () => { await refetch(); }, [refetch]);

  const statuses = query.data ?? null;
  const found = statuses
    ? new Set(statuses.filter((status) => status.installed).map((status) => status.harness))
    : readCache();
  found?.add('native');
  return { statuses, installed: found, checking: query.isFetching, error: query.isError, refresh };
}

/**
 * The agents a settings control lists: the built-in one, the ones found (this window's answer,
 * else the last one), and every agent in `keep` (the configured default, the one on screen).
 * Within one visit an agent is only ever added, so a list never shrinks under the pointer; one
 * uninstalled meanwhile goes at the next visit. With nothing known yet it is the built-in agent
 * and `keep`, so the answer can only add to it.
 */
export function useOfferedAgents(keep: readonly unknown[]): HarnessStatuses & { offered: HarnessId[] } {
  const status = useHarnessStatuses();
  const seen = useRef(new Set<HarnessId>(['native']));
  for (const id of status.installed ?? []) seen.current.add(id);
  for (const id of keep) if (isHarnessId(id)) seen.current.add(id);
  return { ...status, offered: HARNESS_IDS.filter((id) => seen.current.has(id)) };
}

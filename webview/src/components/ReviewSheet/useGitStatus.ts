import { useCallback, useEffect, useRef, useState } from 'react';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import { MessageType, type GitStatusAnswer } from '@/shared';

const treeMovedListeners = new Set<() => void>();

/** The Git panel moved the tree or read it again, so another view of the same status is out of date. */
export function announceGitTreeMoved(): void {
  for (const listener of treeMovedListeners) listener();
}

/** Calls [listener] on every `announceGitTreeMoved`, for as long as the component is on screen. */
export function useGitTreeMoved(listener: () => void): void {
  useEffect(() => {
    treeMovedListeners.add(listener);
    return () => {
      treeMovedListeners.delete(listener);
    };
  }, [listener]);
}

/**
 * What `git status` says of [workingDir], read when [enabled] turns on and when `reload` is called.
 * It never polls: the core's read cannot start a repository's programs, but a panel that nobody is
 * looking at has no reason to run git at all. An answer for a folder no longer asked about is dropped.
 */
export function useGitStatus(workingDir: string | null, enabled: boolean): {
  answer: GitStatusAnswer | null;
  loading: boolean;
  reload: () => Promise<void>;
} {
  const [answer, setAnswer] = useState<GitStatusAnswer | null>(null);
  const [loading, setLoading] = useState(false);
  const generation = useRef(0);

  const reload = useCallback(async () => {
    const asked = ++generation.current;
    if (!workingDir) {
      setAnswer(null);
      setLoading(false);
      return;
    }
    setLoading(true);
    try {
      const next = await getBridgeClient().request<GitStatusAnswer>(MessageType.GET_GIT_STATUS, { workingDir });
      if (asked === generation.current) setAnswer(next);
    } catch (reason) {
      if (asked === generation.current) setAnswer({ status: 'error', error: reason instanceof Error ? reason.message : String(reason) });
    } finally {
      if (asked === generation.current) setLoading(false);
    }
  }, [workingDir]);

  useEffect(() => {
    if (enabled) void reload();
    return () => {
      generation.current += 1;
    };
  }, [enabled, reload]);

  return { answer, loading, reload };
}

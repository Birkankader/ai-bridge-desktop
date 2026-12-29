import { useCallback, useEffect, useRef, useSyncExternalStore } from 'react';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import { useGitTreeMoved } from '@/components/ReviewSheet/useGitStatus';
import { MessageType, type GitSummaryAnswer } from '@/shared';

/**
 * What Git says of the folders of the chat on screen: the branch, how much is not committed and how
 * far the branch is from the main one. One store for the window, because the summary beside the
 * chat, the line under the composer, the top bar's button and the Changes tab all show the same
 * answer and none of them is above the others in the tree.
 *
 * A folder has at most one request on its way. One asked for meanwhile waits for that one and is
 * sent once, so a run of edits does not start a run of `git` processes.
 */
const answers = new Map<string, GitSummaryAnswer>();
const running = new Map<string, { again: boolean }>();
const listeners = new Set<() => void>();

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export async function refreshGitSummary(folder: string): Promise<void> {
  const waiting = running.get(folder);
  if (waiting) {
    waiting.again = true;
    return;
  }
  const run = { again: false };
  running.set(folder, run);
  try {
    do {
      run.again = false;
      const answer = await getBridgeClient()
        .request<GitSummaryAnswer>(MessageType.GET_GIT_SUMMARY, { workingDir: folder })
        .catch((reason): GitSummaryAnswer => ({ status: 'error', error: reason instanceof Error ? reason.message : String(reason) }));
      // A read that failed once (a lock, a slow disk) does not take away what is on screen.
      if (answer?.status === 'ok' || !answers.has(folder)) {
        answers.set(folder, answer ?? { status: 'error' });
        for (const listener of listeners) listener();
      }
    } while (run.again);
  } finally {
    running.delete(folder);
  }
}

/** The last answer for [folder], or null before the first. */
export function gitSummaryOf(folder: string | null): GitSummaryAnswer | null {
  return folder ? answers.get(folder) ?? null : null;
}

/** The last answer for [folder], as it changes. It asks for nothing: `useKeepGitSummaries` does. */
export function useGitSummary(folder: string | null): GitSummaryAnswer | null {
  return useSyncExternalStore(subscribe, () => gitSummaryOf(folder));
}

/** Whether [answer] is of a folder in a Git repository. */
export function isRepository(answer: GitSummaryAnswer | null): boolean {
  return answer?.status === 'ok' && answer.repository !== false && !!answer.root;
}

/** Coming back to the window reads the folders again, but not on every click between two windows. */
const FOCUS_GAP_MS = 5_000;
/** An edit is followed by others: the summary waits for a pause in them. */
const EDIT_PAUSE_MS = 1_500;

/**
 * Keep the answers for [folders] current while the chat is on screen: read when they are first
 * shown, when a turn ends, after an edit of the agent ([edits] is any value that changes with one),
 * when the Git view moved the tree, and when the user comes back to the window, where they may have
 * committed in a terminal of their own. It never polls.
 */
export function useKeepGitSummaries(folders: readonly string[], working: boolean, edits: string): void {
  const named = folders.join('\n');
  const list = useRef<readonly string[]>([]);
  list.current = named ? named.split('\n') : [];
  const read = useCallback(() => {
    for (const folder of list.current) void refreshGitSummary(folder);
  }, []);

  useEffect(read, [read, named]);
  useGitTreeMoved(read);

  const worked = useRef(working);
  useEffect(() => {
    if (worked.current && !working) read();
    worked.current = working;
  }, [read, working]);

  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return undefined;
    }
    const timer = setTimeout(read, EDIT_PAUSE_MS);
    return () => clearTimeout(timer);
  }, [read, edits]);

  useEffect(() => {
    let last = Date.now();
    const back = () => {
      if (document.visibilityState === 'hidden' || Date.now() - last < FOCUS_GAP_MS) return;
      last = Date.now();
      read();
    };
    window.addEventListener('focus', back);
    return () => window.removeEventListener('focus', back);
  }, [read]);
}

/** For tests: nothing was ever read. */
export function resetGitSummaries(): void {
  answers.clear();
  running.clear();
  for (const listener of listeners) listener();
}

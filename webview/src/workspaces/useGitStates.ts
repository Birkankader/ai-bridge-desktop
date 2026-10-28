import { useEffect, useRef, useState } from 'react';
import { useWorkspacesOrNull } from '@/contexts/WorkspacesContext';
import type { GitState } from './types';

/**
 * The git state (branch, changed files) of each of [paths], fetched through
 * GET_GIT_STATE once per path while [enabled].
 *
 * A path with no answer (not a repository, the request failed, a backend without
 * the message) is simply absent from the result: the places that show it draw
 * nothing extra for it. Each path is asked about once per mount, so a list that
 * grows by one project asks for that project only.
 */
export function useGitStates(paths: readonly string[], enabled = true): ReadonlyMap<string, GitState> {
  const workspaces = useWorkspacesOrNull();
  const getGitState = workspaces?.getGitState;
  const [states, setStates] = useState<ReadonlyMap<string, GitState>>(new Map());
  const asked = useRef(new Set<string>());
  const mounted = useRef(true);
  // The paths as one string, so a new array with the same contents is not a change.
  const key = paths.join('\n');

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  useEffect(() => {
    if (!enabled || !getGitState) return;
    for (const path of key.split('\n')) {
      if (!path || asked.current.has(path)) continue;
      asked.current.add(path);
      void getGitState(path).then((state) => {
        if (!mounted.current || !state) return;
        setStates((previous) => new Map(previous).set(path, state));
      });
    }
  }, [enabled, getGitState, key]);

  return states;
}

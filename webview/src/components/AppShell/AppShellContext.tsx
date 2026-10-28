import { createContext, useContext, useEffect } from 'react';
import type { ProjectsList } from '@/hooks/useProjectsList';

export interface AppShellValue {
  /** The rail is on screen: docked beside the conversation, or open as a drawer. */
  railVisible: boolean;
  /** The window is narrow, so the rail is a drawer over the conversation. */
  narrow: boolean;
  toggleRail: () => void;
  showRail: () => void;
  hideRail: () => void;
  /** Id of the rail, for `aria-controls` on whatever toggles it. */
  railId: string;
  /**
   * The project list the selector page shows, loaded once for the rail and the
   * header's project chip to share. It is requested the first time the rail is
   * on screen, so until then it is empty and not loading.
   */
  projects: ProjectsList;
}

export const AppShellContext = createContext<AppShellValue | null>(null);

/**
 * The shell around the chat routes, or null where there is none (a settings
 * window, a diff window, a component under test). Pieces that adapt to the
 * shell — the session header drops what the rail already shows — use this one so
 * they keep working unchanged without it.
 */
export function useAppShellOrNull(): AppShellValue | null {
  return useContext(AppShellContext);
}

export function useAppShell(): AppShellValue {
  const value = useContext(AppShellContext);
  if (!value) throw new Error('useAppShell must be used within an AppShell');
  return value;
}

/**
 * What the rail shows beside the current session: whether it is waiting on the
 * user. The conversation computes that (a permission, a plan approval or a
 * question is open) and publishes it here, so the rail reads the same answer the
 * activity line above the composer does instead of deriving its own.
 */
export interface SessionActivityValue {
  waiting: boolean;
  setWaiting: (waiting: boolean) => void;
}

export const SessionActivityContext = createContext<SessionActivityValue | null>(null);

export function useSessionActivity(): { waiting: boolean } {
  return { waiting: useContext(SessionActivityContext)?.waiting ?? false };
}

/**
 * Publish [waiting] for the rail while the calling component is mounted. Does
 * nothing where there is no shell, and clears itself on unmount so a session
 * that was left does not keep the rail's signal lit.
 */
export function usePublishSessionWaiting(waiting: boolean): void {
  const activity = useContext(SessionActivityContext);
  const setWaiting = activity?.setWaiting;
  useEffect(() => {
    setWaiting?.(waiting);
    return () => setWaiting?.(false);
  }, [setWaiting, waiting]);
}

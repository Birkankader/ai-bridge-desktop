import { createContext, useContext, useState, useCallback, useEffect, type ReactNode } from 'react';
import { useSessionContext } from './SessionContext';

/**
 * Whether a session resumes by itself when its usage limit resets, before the user says otherwise:
 * always yes. There is no setting for it.
 */
export const AUTO_RESUME_DEFAULT = true;

/**
 * Session-local override for the "auto-resume on limit" preference, modeled on
 * how Cursor's Claude Code extension handles thinking/fast mode: the default
 * ({@link AUTO_RESUME_DEFAULT}) seeds each session, but a session
 * can override it on the fly. Unlike model
 * selection there is no CLI source-of-truth for this (it's a pure GUI feature),
 * so it is stored separately from provider settings. A draft choice belongs to
 * this tab and follows its first message into the new session. Session choices
 * survive a webview reload; a fresh draft still inherits the global default.
 */
interface AutoResumeOverrideContextValue {
  /** The session's override (true/false), or undefined when it inherits the global default. */
  getOverride: (sessionId: string | null | undefined) => boolean | undefined;
  /** A null session ID changes this tab's draft, without changing the global default. */
  setOverride: (sessionId: string | null | undefined, value: boolean) => void;
}

const AutoResumeOverrideContext = createContext<AutoResumeOverrideContextValue | null>(null);

interface Props {
  children: ReactNode;
}

function storageKey(workingDirectory: string | null, sessionId: string): string {
  return `aibridge:auto-resume:${JSON.stringify([workingDirectory, sessionId])}`;
}

function readOverride(key: string): boolean | undefined {
  try {
    const value = localStorage.getItem(key);
    return value === 'true' ? true : value === 'false' ? false : undefined;
  } catch {
    return undefined;
  }
}

interface OverrideState {
  sessionId: string | null;
  workingDirectory: string | null;
  draft: boolean | undefined;
  overrides: Record<string, boolean>;
  visited: Set<string>;
}

export function AutoResumeOverrideProvider(props: Props) {
  const { children } = props;
  const { currentSessionId, workingDirectory, isNewlyCreatedSession } = useSessionContext();
  const [state, setState] = useState<OverrideState>(() => {
    const key = currentSessionId ? storageKey(workingDirectory, currentSessionId) : null;
    const saved = key ? readOverride(key) : undefined;
    return {
      sessionId: currentSessionId,
      workingDirectory,
      draft: undefined,
      overrides: key && saved !== undefined ? { [key]: saved } : {},
      visited: new Set(key ? [key] : []),
    };
  });

  // Reconcile before rendering consumers: an effect would briefly expose the
  // global default to the scheduling hook when a disabled draft becomes a session.
  let current = state;
  if (state.sessionId !== currentSessionId || state.workingDirectory !== workingDirectory) {
    const key = currentSessionId ? storageKey(workingDirectory, currentSessionId) : null;
    const adoptDraft = key && currentSessionId
      && state.sessionId === null && state.workingDirectory === workingDirectory
      && isNewlyCreatedSession(currentSessionId) && !state.visited.has(key);
    const saved = key ? (state.overrides[key] ?? readOverride(key)) : undefined;
    const override = adoptDraft ? (state.draft ?? saved) : saved;
    current = {
      sessionId: currentSessionId,
      workingDirectory,
      draft: undefined,
      overrides: key && override !== undefined ? { ...state.overrides, [key]: override } : state.overrides,
      visited: key ? new Set([...state.visited, key]) : state.visited,
    };
    setState(current);
  }

  const activeKey = currentSessionId ? storageKey(workingDirectory, currentSessionId) : null;
  const activeOverride = activeKey ? current.overrides[activeKey] : undefined;
  useEffect(() => {
    if (!activeKey || activeOverride === undefined) return;
    try {
      localStorage.setItem(activeKey, String(activeOverride));
    } catch {
      // The choice still works for this tab when storage is unavailable.
    }
  }, [activeKey, activeOverride]);

  const getOverride = useCallback(
    (sessionId: string | null | undefined): boolean | undefined =>
      sessionId ? current.overrides[storageKey(workingDirectory, sessionId)] : current.draft,
    [current.overrides, current.draft, workingDirectory],
  );

  const setOverride = useCallback((sessionId: string | null | undefined, value: boolean): void => {
    setState((prev) => sessionId
      ? { ...prev, overrides: { ...prev.overrides, [storageKey(workingDirectory, sessionId)]: value } }
      : { ...prev, draft: value });
  }, [workingDirectory]);

  return (
    <AutoResumeOverrideContext.Provider value={{ getOverride, setOverride }}>
      {children}
    </AutoResumeOverrideContext.Provider>
  );
}

export function useAutoResumeOverride(): AutoResumeOverrideContextValue {
  const ctx = useContext(AutoResumeOverrideContext);
  if (!ctx) {
    throw new Error('useAutoResumeOverride must be used within an AutoResumeOverrideProvider');
  }
  return ctx;
}

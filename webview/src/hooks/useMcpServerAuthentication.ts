import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { useBridge } from './useBridge';
import { MCP_SERVERS_QUERY_KEY } from './useMcpServers';
import { useWorkingDir } from '@/contexts/WorkingDirContext';
import {
  MessageType,
  McpAuthenticationState,
  type McpAuthenticateResponse,
  type McpServerAuthenticationStatus,
} from '@/shared';

/** What the sign-in panel shows for one server. */
export type McpAuthView =
  /** The backend is running (or finished) `claude mcp login`; this is its latest pushed status. */
  | { kind: 'state'; status: McpServerAuthenticationStatus }
  /** No PTY here: the user runs `command` in a terminal themselves. */
  | { kind: 'terminal-required'; command: string }
  /** The sign-in could not be started at all. */
  | { kind: 'error'; error: string }
  /** The connection to the backend dropped and came back: the run died with the old connection. */
  | { kind: 'interrupted' };

export interface UseMcpServerAuthenticationReturn {
  auth: McpAuthView | null;
  /** Ask the backend to start the sign-in. Progress arrives as `auth`. */
  start: () => Promise<void>;
  /** Type the redirect URL into the running sign-in. Resolves to an error text, or null when accepted. */
  submit: (callbackUrl: string) => Promise<string | null>;
  cancel: () => void;
  /** Forget the current view (cancelling a run that is still going). */
  reset: () => void;
}

/** A run the CLI is still working on, which has to be cancelled when nobody is looking at it any more. */
export function isMcpAuthRunning(view: McpAuthView | null): boolean {
  if (view?.kind !== 'state') return false;
  const { state } = view.status;
  return (
    state === McpAuthenticationState.STARTING ||
    state === McpAuthenticationState.AWAITING_CALLBACK ||
    state === McpAuthenticationState.VERIFYING
  );
}

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/**
 * GUI side of `claude mcp login --no-browser <name>`.
 *
 * AUTHENTICATE_MCP_SERVER answers at once, because a sign-in takes minutes; what
 * the CLI does afterwards arrives as MCP_SERVER_AUTHENTICATION_STATUS pushes,
 * which this hook filters to its own server. The backend ties a run to the
 * connection, so a panel that goes away has to cancel it or the CLI keeps
 * waiting until its own timeout.
 *
 * The authorization URL and the pasted redirect URL carry `code`/`state`: they
 * are held in state and rendered, never logged.
 */
export function useMcpServerAuthentication(name: string): UseMcpServerAuthenticationReturn {
  const { isConnected, send, subscribe } = useBridge();
  const queryClient = useQueryClient();
  const { workingDirectory } = useWorkingDir();
  const workingDir = workingDirectory ?? undefined;

  const [auth, setAuthState] = useState<McpAuthView | null>(null);
  // The latest view, readable from effect cleanups and async continuations that
  // must not see the value from the render they were created in. A cleanup that
  // read `auth` directly would cancel (or fail to cancel) based on stale state.
  const authRef = useRef<McpAuthView | null>(null);
  const sendRef = useRef(send);
  sendRef.current = send;
  // Bumped when the panel goes away or moves to another server, so an ACK that
  // was in flight at that moment knows it no longer has anyone to report to.
  const generationRef = useRef(0);

  const setAuth = useCallback((view: McpAuthView | null) => {
    authRef.current = view;
    setAuthState(view);
  }, []);

  /** Ask the backend to stop `target`'s run. Resolves to false when it had no such run. */
  const requestCancel = useCallback(
    (target: string): Promise<boolean> =>
      sendRef
        .current<{ status: string; cancelled?: boolean }>(MessageType.CANCEL_MCP_SERVER_AUTHENTICATION, { name: target })
        .then((res) => res.cancelled !== false, () => true),
    [],
  );

  useEffect(() => {
    generationRef.current += 1;
    return () => {
      generationRef.current += 1;
      // StrictMode runs this once right after the first mount, when nothing has
      // started yet: the ref is still null then, so a fresh mount never cancels.
      if (isMcpAuthRunning(authRef.current)) void requestCancel(name);
      authRef.current = null;
      setAuthState(null);
    };
  }, [name, requestCancel]);

  // The backend ties a run to the WebSocket connection and ends it when that closes (a backend
  // restart does the same), so no push will ever follow for a run that was going when the
  // connection dropped. Once the connection is back, show that run as interrupted instead of
  // leaving "Completing sign-in…" up for good. Nothing is cancelled: the new connection has
  // no run to cancel. A run that had already ended keeps its result.
  const wasConnectedRef = useRef(isConnected);
  useEffect(() => {
    const wasConnected = wasConnectedRef.current;
    wasConnectedRef.current = isConnected;
    if (isConnected && !wasConnected && isMcpAuthRunning(authRef.current)) {
      setAuth({ kind: 'interrupted' });
    }
  }, [isConnected, setAuth]);

  useEffect(
    () =>
      subscribe(MessageType.MCP_SERVER_AUTHENTICATION_STATUS, (message) => {
        const status = message.payload as unknown as McpServerAuthenticationStatus | undefined;
        if (!status || status.name !== name) return;
        setAuth({ kind: 'state', status });
        if (status.state === McpAuthenticationState.SUCCEEDED) {
          void queryClient.invalidateQueries({ queryKey: MCP_SERVERS_QUERY_KEY });
        }
      }),
    [subscribe, name, queryClient, setAuth],
  );

  const start = useCallback(async (): Promise<void> => {
    if (isMcpAuthRunning(authRef.current)) return;
    setAuth(null);
    const generation = generationRef.current;
    try {
      const res = await sendRef.current<McpAuthenticateResponse>(MessageType.AUTHENTICATE_MCP_SERVER, { name, workingDir });
      if (generation !== generationRef.current) {
        // Nobody is looking any more, and a run that did start would sit there until its timeout.
        if (res.status === 'started') void requestCancel(name);
        return;
      }
      switch (res.status) {
        case 'started':
          // A push can overtake the ACK; whatever it said is newer than "starting".
          if (authRef.current === null) {
            setAuth({ kind: 'state', status: { name, workingDir, state: McpAuthenticationState.STARTING } });
          }
          break;
        case 'terminal-required':
          setAuth({ kind: 'terminal-required', command: res.command });
          break;
        default:
          setAuth({ kind: 'error', error: res.error });
      }
    } catch (err) {
      if (generation === generationRef.current) setAuth({ kind: 'error', error: errorText(err) });
    }
  }, [name, workingDir, setAuth, requestCancel]);

  const submit = useCallback(
    async (callbackUrl: string): Promise<string | null> => {
      try {
        const res = await sendRef.current<{ status: string; error?: string }>(
          MessageType.SUBMIT_MCP_OAUTH_CALLBACK_URL,
          { name, callbackUrl, workingDir },
        );
        return res.status === 'ok' ? null : (res.error ?? 'The address could not be submitted.');
      } catch (err) {
        return errorText(err);
      }
    },
    [name, workingDir],
  );

  const cancel = useCallback((): void => {
    void requestCancel(name).then((hadRun) => {
      // The backend answers "nothing to cancel" when the connection was replaced
      // under a panel that still shows a run (its sessions die with the socket).
      // No CANCELLED push will ever come then, so say it here.
      if (!hadRun && isMcpAuthRunning(authRef.current)) {
        setAuth({ kind: 'state', status: { name, workingDir, state: McpAuthenticationState.CANCELLED } });
      }
    });
  }, [name, workingDir, setAuth, requestCancel]);

  const reset = useCallback((): void => {
    if (isMcpAuthRunning(authRef.current)) void requestCancel(name);
    setAuth(null);
  }, [name, setAuth, requestCancel]);

  return useMemo(() => ({ auth, start, submit, cancel, reset }), [auth, start, submit, cancel, reset]);
}

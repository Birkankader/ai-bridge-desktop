import { ReactNode, useCallback, useEffect, useLayoutEffect, useRef } from 'react';
import { BrowserRouter } from 'react-router-dom';
import toast from 'react-hot-toast';
import { i18n } from '@/i18n';
import { getBridge } from '@/api/bridge/Bridge';
import { QueryClientProvider } from '@tanstack/react-query';
import { queryClient } from '@/lib/queryClient';
import { BridgeProvider, useBridgeContext } from './BridgeContext';
import { AppUpdateProvider } from './AppUpdateContext';
import { ApiProvider, useApiContext } from './ApiContext';
import { SessionProvider, useSessionContext } from './SessionContext';
import { ChatStreamProvider, useChatStreamContext } from './ChatStreamContext';
import { ThemeProvider } from './ThemeContext';
import { SettingsProvider, useSettings } from './SettingsContext';
import { ZoomProvider } from './ZoomContext';
import { SettingKey, NO_PAGINATION_LIMIT } from '@/types/settings';
import { ClaudeSettingsProvider } from './ClaudeSettingsContext';
import { CliConfigProvider } from './CliConfigContext';
import { FableProbeProvider } from './FableProbeContext';
import { ChatInputFocusProvider } from './ChatInputFocusContext';
import { ChatInputStateProvider } from './ChatInputStateContext';
import { WorkingDirProvider, useWorkingDir, readWorkingDirFromUrl } from './WorkingDirContext';
import { WorkflowStateProvider } from './WorkflowStateContext';
import { NativeTasksProvider } from './NativeTasksContext';
import { WorkspacesProvider } from './WorkspacesContext';
import { ScheduledMessagesProvider } from './ScheduledMessagesContext';
import { AutoResumeOverrideProvider } from './AutoResumeOverrideContext';
import { CommandPaletteProvider } from '../commandPalette/CommandPaletteProvider';
import { useApi } from './ApiContext';
import { SessionState } from '../types';
import type { LoadedMessageDto } from '../types';
import { MessageType, type EngineEventEnvelope, type NativeChatModel } from '@/shared';
import { joinPage, readTranscriptPage, transcriptOf } from '@/hooks/chatStream/transcripts';
import { isValidInputMode } from '@/types/chatInput';
import { markStartup } from '@/performance/startupDiagnostics';

interface AppProvidersProps {
  children: ReactNode;
}

/**
 * SessionLoader - Reactive session management driven by URL (SSOT)
 *
 * currentSessionId is derived from URL pathname in SessionContext.
 * This component reacts to currentSessionId changes and automatically:
 * 1. Clears previous session state (messages, tools, diffs); a chat this window kept shows at once
 * 2. Loads new session messages from backend
 * 3. Guards against stale SESSION_LOADED responses
 *
 * Also handles:
 * - Loading session list on connect
 * - Reconnection recovery (isConnected false→true)
 * - Redirecting invalid session URLs
 */
export function SessionLoader({ children }: { children: ReactNode }) {
  const { isConnected } = useApiContext();
  const { subscribe } = useBridgeContext();
  const api = useApi();
  const {
    loadSessions, currentSessionId, navigateToNewSession,
    isNewlyCreatedSession, setSessionState, syncEffectiveMode,
  } = useSessionContext();
  const { loadMessages, prependOlderMessages, prependNativeEvents, setPaginationState, resetForSessionSwitch, setNativeModel, setHistoryPending } = useChatStreamContext();
  const { settings } = useSettings();
  // Not read directly — it is what makes the session-loading effect re-run when
  // a navigation swaps the working directory alongside the session id.
  const { workingDirectory } = useWorkingDir();

  // Ref to track currentSessionId for SESSION_LOADED validation (avoids stale closure)
  const currentSessionIdRef = useRef<string | null>(currentSessionId);
  currentSessionIdRef.current = currentSessionId;

  // When paging is off, request a huge page so the backend returns the whole active
  // chain in one shot (hasMore=false → no "load older" UI). Default on.
  const chatPagination = settings[SettingKey.CHAT_PAGINATION] ?? true;

  // Track previous values for change detection
  const prevSessionIdRef = useRef<string | null | undefined>(undefined); // undefined = not yet initialized
  const prevConnectedRef = useRef(false);
  // Creation is a one-time handoff from the optimistic send (or fork). The
  // SessionContext marker also supports list/draft bookkeeping and outlives
  // that handoff, so it cannot exempt future visits or reconnects from loading.
  const observedNewSessionsRef = useRef(new Set<string>());
  const initialCreationRef = useRef<string | null>(null);
  // The pagination value the current session was last loaded with. A change must
  // re-load the session (toggle flip, or the setting resolving after a cold
  // deep-link where it briefly read the default before the bridge value arrived).
  const prevPaginationRef = useRef(chatPagination);
  // Identifies the load whose outcome is still worth telling the user about. Every new load takes
  // the next number and a disconnect advances it, so a request that was orphaned by a dropped
  // socket (its ACK went to the dead one) cannot toast when it finally times out.
  const loadSeqRef = useRef(0);

  // 1. Load session list on connect
  useEffect(() => {
    if (isConnected) {
      console.log('[SessionLoader] Bridge connected, loading sessions...');
      loadSessions();
    }
  }, [isConnected, loadSessions]);

  // 2. React to currentSessionId changes OR reconnection
  //    This is the CORE reactive effect — replaces manual orchestration in switchSession/resetToNewSession
  //    Before the paint, so no frame shows one chat's state beside another's transcript.
  useLayoutEffect(() => {
    if (!isConnected) {
      prevConnectedRef.current = false;
      loadSeqRef.current += 1;
      return;
    }

    const sessionChanged = prevSessionIdRef.current !== currentSessionId;
    const reconnected = !prevConnectedRef.current && prevSessionIdRef.current !== undefined;
    const paginationChanged = prevPaginationRef.current !== chatPagination;

    prevSessionIdRef.current = currentSessionId;
    prevConnectedRef.current = true;
    prevPaginationRef.current = chatPagination;

    // Nothing to do if nothing relevant changed
    if (!sessionChanged && !reconnected && !paginationChanged) return;

    const initialCreation = currentSessionId !== null
      && sessionChanged
      && !reconnected
      && isNewlyCreatedSession(currentSessionId)
      && !observedNewSessionsRef.current.has(currentSessionId);
    if (currentSessionId && isNewlyCreatedSession(currentSessionId)) {
      observedNewSessionsRef.current.add(currentSessionId);
    }
    initialCreationRef.current = initialCreation ? currentSessionId : null;

    console.log('[SessionLoader] Session reaction:', {
      currentSessionId,
      sessionChanged,
      reconnected,
    });

    // Clear previous session state (messages, streaming, tools, diffs)
    // Skip reset for:
    // - Initial creation: first user message was just added by sendMessage
    // - Reconnections: loadMessages will overwrite; clearing first causes flicker
    if (!reconnected && !initialCreation) {
      resetForSessionSwitch();
    }
    setSessionState(SessionState.Idle);

    // Revisit/reconnect must also restore the backend's session subscription.
    // Paging off → request a huge page so the entire conversation loads at once.
    if (currentSessionId && !initialCreation) {
      const limit = chatPagination ? undefined : NO_PAGINATION_LIMIT;
      // Read the directory from the URL rather than letting the API fall back
      // to its configured one. Opening a session nested under the directory
      // being browsed changes the session id and the working dir in the same
      // navigation, and the API's copy is refreshed by a separate effect — so
      // the fallback can still hold the previous directory here and the lookup
      // misses, leaving the conversation blank.
      const loadedSessionId = currentSessionId;
      const loadSeq = ++loadSeqRef.current;
      api.sessions.load(loadedSessionId, readWorkingDirFromUrl(), limit).catch((error) => {
        console.error('[SessionLoader] Failed to load session', loadedSessionId, error);
        // A load cut by a disconnect re-runs on reconnect (isConnected is a dep of this effect),
        // and a load for a session the user has left no longer matters. Only the failure of the
        // load that is still current, on a live socket, is worth telling about: the request of a
        // dropped socket can time out long after the reconnect has loaded the session fine.
        if (
          getBridge().isConnected
          && loadSeqRef.current === loadSeq
          && currentSessionIdRef.current === loadedSessionId
        ) {
          toast.error(i18n.t('aibridge:errors.loadSession'), { id: 'session-load-failed' });
          setHistoryPending?.(false);
        }
      });
    }
  }, [currentSessionId, workingDirectory, isConnected, chatPagination, resetForSessionSwitch, setSessionState, api.sessions, isNewlyCreatedSession, setHistoryPending]);

  // 3. Subscribe to SESSION_LOADED — with sessionId guard against stale responses
  useEffect(() => {
    return subscribe(MessageType.SESSION_LOADED, (message) => {
      if (message.payload?.messages) {
        const engineEvents = message.payload.runtimeId === 'native' && Array.isArray(message.payload.engineEvents)
          ? message.payload.engineEvents as EngineEventEnvelope[]
          : null;
        const sid = message.payload?.sessionId as string | undefined;
        const prepend = message.payload?.prepend as boolean | undefined;
        const page = prepend ? null : readTranscriptPage(message.payload);
        const rawMessages = page?.rows ?? (engineEvents ? [] : message.payload.messages as LoadedMessageDto[]);
        const hasMore = message.payload?.hasMore as boolean | undefined;
        const oldestUuid = message.payload?.oldestUuid as string | undefined;
        const lastReportedMode = message.payload?.lastReportedMode as string | null | undefined;

        // Guard: ignore stale responses from previously requested sessions
        if (sid && sid !== currentSessionIdRef.current) {
          console.log('[SessionLoader] Ignoring stale SESSION_LOADED for:', sid, '(current:', currentSessionIdRef.current, ')');
          return;
        }

        // Only a direct lookup can establish absence; the session list is paged.
        if (message.payload.notFound === true && sid && !isNewlyCreatedSession(sid)) {
          navigateToNewSession();
          return;
        }

        // Skip empty loads for newly created sessions — their first user message
        // hasn't been written to JSONL yet, so loading would wipe local state.
        if (sid && initialCreationRef.current === sid && rawMessages.length === 0) {
          console.log('[SessionLoader] Skipping empty SESSION_LOADED for newly created session:', sid);
          return;
        }

        console.log('[SessionLoader] Session loaded:', engineEvents?.length ?? rawMessages.length, engineEvents ? 'records, prepend:' : 'messages, prepend:', !!prepend, 'hasMore:', !!hasMore);
        if (prepend) {
          if (engineEvents && sid) prependNativeEvents(sid, engineEvents);
          else prependOlderMessages(rawMessages);
          setPaginationState(!!hasMore, oldestUuid ?? null);
        } else {
          initialCreationRef.current = null;
          markStartup('history-received');
          // What this window kept of the chat is on the page already: only what differs is drawn.
          const joined = joinPage(sid ?? '', transcriptOf(sid ?? null), page!);
          loadMessages(joined.messages);
          setHistoryPending?.(false);
          setPaginationState(joined.hasMore, joined.oldestUuid);
          // The built-in agent's chat keeps its own profile and model; the chip, the picker and
          // the attachment capability read them from here instead of the active profile. Optional:
          // a provider that predates this setter must not take the session loader down with it.
          setNativeModel?.(message.payload.runtimeId === 'native' && message.payload.nativeModel
            ? message.payload.nativeModel as NativeChatModel
            : null);
        }

        // Restore the permission mode this session was last running under, found
        // within the newest page (backend never returns this on an older/prepend
        // page). Null means the newest page carried no mode within its bounds —
        // "too far back to look" per the backend's page-only search — so the
        // composer falls back to the configured default via syncInitialInputMode,
        // same as a session with no prior mode at all.
        if (!prepend && isValidInputMode(lastReportedMode)) {
          syncEffectiveMode(lastReportedMode);
        }
      }
    });
  }, [subscribe, loadMessages, prependOlderMessages, prependNativeEvents, setPaginationState, isNewlyCreatedSession, syncEffectiveMode, navigateToNewSession, setNativeModel, setHistoryPending]);

  return <>{children}</>;
}

/**
 * Combined provider wrapper for the entire application.
 *
 * Hierarchy:
 * 1. BridgeProvider - Tauri IPC bridge (foundation)
 * 1a. AppUpdateProvider - the newest AI Bridge a check found, and an install in progress (depends on Bridge)
 * 2. BrowserRouter - react-router path-based routing
 * 3. ApiProvider - ClaudeCodeApi initialization (depends on Bridge)
 * 4. WorkingDirProvider - Working directory management (depends on Bridge + Api)
 * 4a. WorkspacesProvider - Workspaces and the chat's projects (depends on Bridge + Api + the URL)
 * 5. CliConfigProvider - CLI config (control_response) cache (depends on Bridge + WorkingDir)
 * 6. SettingsProvider - app settings (terminal, theme, etc.) (depends on Bridge)
 * 6a. ZoomProvider - UI zoom level + on-screen indicator (depends on Settings)
 * 7. ClaudeSettingsProvider - Claude Code settings (~/.claude/settings.json) (depends on Bridge)
 * 8. SessionProvider - Session management (depends on Bridge + WorkingDir + Settings)
 * 9. ChatStreamProvider - Chat state + Streaming + Diffs + Tools (depends on Bridge + Session)
 * 10. CommandPaletteProvider - Slash command manager (depends on ChatStream + Session)
 * 11. ThemeProvider - Theme management (depends on Settings)
 * 12. SessionLoader - Reactive session management (depends on Session + ChatStream + Api)
 */

interface ChatProviderBridgeProps {
  children: ReactNode;
}

/**
 * Bridges ChatInputStateProvider and ChatStreamProvider as siblings.
 *
 * ChatStreamProvider must NOT be nested inside ChatInputStateProvider —
 * otherwise every keystroke (which triggers ChatInputStateProvider re-render)
 * would propagate into ChatStreamProvider and all its consumers
 * (MessageBubble, ChatMessageArea, etc.), causing the keystroke lag described
 * in #31.
 *
 * The shared inputRef + setInputCallbackRef let ChatStreamProvider read/clear
 * input without subscribing to ChatInputStateContext.
 */
function ChatProviderBridge(props: ChatProviderBridgeProps) {
  const { children } = props;
  const inputRef = useRef('');
  const setInputCallbackRef = useRef<(value: string) => void>(() => {});

  const setInput = useCallback((value: string) => {
    setInputCallbackRef.current(value);
  }, []);

  return (
    <ChatStreamProvider
      setInput={setInput}
      inputRef={inputRef}
    >
      <ChatInputStateProvider
        inputRef={inputRef}
        setInputCallbackRef={setInputCallbackRef}
      >
        <CommandPaletteProvider>
          <ThemeProvider>
            <ChatInputFocusProvider>
              <SessionLoader>{children}</SessionLoader>
            </ChatInputFocusProvider>
          </ThemeProvider>
        </CommandPaletteProvider>
      </ChatInputStateProvider>
    </ChatStreamProvider>
  );
}

export function AppProviders({ children }: AppProvidersProps) {
  return (
    <BridgeProvider>
      <QueryClientProvider client={queryClient}>
        <BrowserRouter>
          <AppUpdateProvider>
          <ApiProvider>
            <WorkingDirProvider>
              <WorkspacesProvider>
              <FableProbeProvider>
              <SettingsProvider>
                <ZoomProvider>
                <ClaudeSettingsProvider>
                  <SessionProvider>
                    <CliConfigProvider>
                    <WorkflowStateProvider>
                    <NativeTasksProvider>
                      <ScheduledMessagesProvider>
                        <AutoResumeOverrideProvider>
                          <ChatProviderBridge>{children}</ChatProviderBridge>
                        </AutoResumeOverrideProvider>
                      </ScheduledMessagesProvider>
                    </NativeTasksProvider>
                    </WorkflowStateProvider>
                    </CliConfigProvider>
                  </SessionProvider>
                </ClaudeSettingsProvider>
                </ZoomProvider>
              </SettingsProvider>
              </FableProbeProvider>
              </WorkspacesProvider>
            </WorkingDirProvider>
          </ApiProvider>
          </AppUpdateProvider>
        </BrowserRouter>
      </QueryClientProvider>
    </BridgeProvider>
  );
}

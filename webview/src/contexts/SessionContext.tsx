import { createContext, useContext, useState, useCallback, useEffect, useMemo, useRef, ReactNode } from 'react';
import { useNavigate, useLocation } from 'react-router-dom';
import { SessionState } from '../types';
import { SessionMetaDto } from '../dto';
import type { SessionServiceError } from '../api/modules/SessionsApi';
import { useBridgeContext } from './BridgeContext';
import { useApi } from './ApiContext';
import { useWorkingDir } from './WorkingDirContext';
import { useSettingsOrNull } from './SettingsContext';
import { SettingKey } from '@/types/settings';
import { useClaudeSettings } from './ClaudeSettingsContext';
import { getLogForwarder } from '../api/logging';
import { toTitle } from '../mappers/sessionTransformer';
import { Route, routeToPath, sessionToPath, parseSessionIdFromPath, withWorkingDir, withRootDir, withWorkspace } from '../router/routes';
import { useWorkspacesOrNull } from './WorkspacesContext';
import { InputMode, InputModeValues, getAvailableModes, resolveConfiguredInputMode, defaultInputMode, FALLBACK_INPUT_MODE } from '../types/chatInput';
import { markGettingStarted } from '@/components/GettingStarted/gettingStartedStore';
import { MessageType, isHarnessId, isInsideWorkingDir, isSameWorkingDir, type HarnessId } from '@/shared';
import toast from 'react-hot-toast';
import { i18n } from '@/i18n';
import { forgetTranscript, transcriptOf } from '@/hooks/chatStream/transcripts';
import { requestMessageNavigation } from '@/pages/ChatPage/performance/messageNavigation';


interface SessionContextValue {
  // State (currentSessionId is derived from URL — single source of truth)
  currentSessionId: string | null;
  currentSession: SessionMetaDto | null;
  /** Runtime established by history loading or listing, including sessions outside the rail's current page. */
  currentSessionHarness: HarnessId | null;
  sessions: SessionMetaDto[];
  /** The window has moved to another folder or workspace, and `sessions` still holds the chats of the last one. */
  sessionsOfLastPlace: boolean;
  /** Non-fatal reason the backend couldn't list sessions (e.g. WSL host mismatch on win32). */
  sessionsServiceError: SessionServiceError | null;
  /** The last listing failed: an empty list says nothing about whether there are chats. */
  sessionsFailed: boolean;
  sessionState: SessionState;
  isLoading: boolean;
  workingDirectory: string | null;
  /**
   * The workspace this window works in, or null in a plain project window. A new
   * chat started here is sent with it, so the backend maps the chat to the workspace.
   */
  workspaceId: string | null;

  // Input mode
  inputMode: InputMode;
  /**
   * The mode to ask a spawning CLI for, or null to let the CLI read its own
   * settings. Differs from `inputMode` only while nothing has established a mode
   * yet: the composer must still show something (the app fallback), but asking the
   * CLI for that fallback would override the user's configured default.
   */
  requestedInputMode: InputMode | null;
  setInputMode: (mode: InputMode) => void;
  cycleInputMode: () => void;
  /** Currently available modes (the items the mode select panel shows) */
  availableModes: InputMode[];
  /** Applies the mode the CLI reports as actually in effect (system/init.permissionMode) as this session's mode. */
  syncEffectiveMode: (mode: InputMode) => void;

  // Auto mode availability (decided by the CLI — pushed from ChatStream)
  autoModeAvailable: boolean;
  setAutoModeAvailable: (available: boolean) => void;
  /** Whether to show an input banner when the CLI downgraded an auto request */
  autoFallbackNotice: boolean;
  notifyAutoFallback: () => void;
  dismissAutoFallback: () => void;

  // Actions
  navigateToSession: (sessionId: string, sessionDir?: string, handoff?: SessionHandoff) => void;
  navigateToNewSession: () => void;
  loadSessions: () => Promise<void>;
  /**
   * Append the next page of sessions. No-op while one is already in flight or
   * when the list is complete, so a scroll handler can call it freely.
   */
  loadMoreSessions: () => Promise<void>;
  /**
   * Fetch every remaining session at once. Searching needs this: a title the
   * user is typing towards may sit in a page that was never fetched, and the
   * filter runs on what the client holds.
   */
  loadAllSessions: () => Promise<void>;
  /** Sessions exist beyond the ones loaded. */
  hasMoreSessions: boolean;
  resetToNewSession: () => void;
  switchSession: (sessionId: string) => void;
  deleteSession: (sessionId: string) => Promise<void>;
  renameSession: (sessionId: string, title: string) => Promise<void>;
  addNewSession: (sessionId: string, firstPrompt: string, handoff?: SessionHandoff) => void;
  setSessionState: (state: SessionState) => void;
  setWorkingDirectory: (dir: string | null) => void;
  /** Returns true if the session was just created locally (not restored from URL) */
  isNewlyCreatedSession: (sessionId: string) => boolean;
}

/**
 * Sessions fetched per request.
 *
 * Settling a title means reading a transcript, so this is the number of files
 * opened to draw a screen. Comfortably more than the dropdown shows at once, so
 * scrolling has somewhere to go before the next request lands, and far short of
 * the hundreds a project accumulates.
 */
export const SESSION_PAGE_SIZE = 30;

/**
 * Moving between sessions replaces the history entry instead of adding one.
 *
 * A desktop window has no address bar and no back button of its own, but the engine still
 * answers a back gesture (Alt+Left, a mouse button) by leaving the app's page.
 */
const REPLACE_HISTORY = true;

/**
 * Newest first, with rows the list does not show removed.
 *
 * The backend already filters and orders, but pages arrive separately and are
 * concatenated here, so the merged array has to be put back in order. The
 * sidechain filter is kept as well: it costs nothing and means a backend that
 * has not been updated cannot put a row on screen that does not belong there.
 */
function sortSessions(sessions: SessionMetaDto[]): SessionMetaDto[] {
  return sessions
    .filter(s => !s.isSidechain)
    .sort((a, b) => {
      const aTime = a.updatedAt?.getTime() ?? 0;
      const bTime = b.updatedAt?.getTime() ?? 0;
      return bTime - aTime;
    });
}

/**
 * What the screen being opened is handed, carried as router state.
 *
 * Lives on the navigation rather than in a context field because it describes
 * one arrival and nothing after it: there is no stale value to reset if the user
 * turns back, and no second place that has to be kept in step with the URL.
 */
export interface SessionHandoff {
  /** Search/bookmark arrival: reveal this exact message after the session loads. */
  messageUuid?: string;
  /**
   * Text to put in the composer on arrival. A fork sends the message it branched
   * from, which the branch deliberately excludes — without it the user would
   * have to retype from memory the message they were reworking.
   */
  promptText?: string;
}

const SessionContext = createContext<SessionContextValue | null>(null);

interface SessionProviderProps {
  children: ReactNode;
}

export function SessionProvider({ children }: SessionProviderProps) {
  const { subscribe, isConnected, send } = useBridgeContext();
  // `loadsChatData` is absent in tests that mock the context: list as before.
  const { workingDirectory, setWorkingDirectory, rootDir, loadsChatData = true, workspaceId = null } = useWorkingDir();
  const workspaces = useWorkspacesOrNull();
  // Read by the SESSIONS_UPDATED handler, which should not be rebuilt when the map changes.
  const workspaceSessionsRef = useRef(workspaces?.sessions);
  workspaceSessionsRef.current = workspaces?.sessions;
  const visibleWorkspacesRef = useRef(workspaces?.visible);
  visibleWorkspacesRef.current = workspaces?.visible;
  const windowWorkspaceIdRef = useRef(workspaceId);
  windowWorkspaceIdRef.current = workspaceId;
  // Reading the setting only widens the listing scope; without a provider the
  // default (off) is the correct answer, so this must not hard-require one.
  const settingsContext = useSettingsOrNull();
  const includeNested =
    settingsContext?.settings[SettingKey.INCLUDE_NESTED_SESSIONS] ?? false;
  // This setting decides WHICH directories get listed, so listing before it
  // arrives spends a whole scan on an answer that is thrown away the moment the
  // real value lands. Measured here: the discarded narrow scan cost 2273ms and
  // the widened one that replaced it 3242ms, for one screen. Waiting is not a
  // delay — the narrow result was never going to be shown.
  //
  // Absent provider means nobody will ever send a value, so there is nothing to
  // wait for and the default stands.
  const settingsPending = settingsContext?.isLoading ?? false;
  const { settings: claudeSettings, isLoading: claudeSettingsLoading } = useClaudeSettings();
  const api = useApi();
  // The workspace's chats are asked for by naming it; a project window asks as it always has.
  const workspaceArg = useMemo(() => (workspaceId ? [workspaceId] as const : [] as const), [workspaceId]);
  const navigate = useNavigate();
  const location = useLocation();

  const bypassDisabled = claudeSettings.permissions?.disableBypassPermissionsMode === 'disable';

  // currentSessionId is derived from URL (SSOT)
  const bg = location.state?.backgroundLocation;
  const currentSessionId = parseSessionIdFromPath(bg?.pathname ?? location.pathname);

  const [sessions, setSessions] = useState<SessionMetaDto[]>([]);
  const [loadedSessionHarnesses, setLoadedSessionHarnesses] = useState<Record<string, HarnessId>>({});
  const listedSession = sessions.find(row => row.id === currentSessionId);
  const currentSessionHarness = currentSessionId
    ? loadedSessionHarnesses[currentSessionId] ?? transcriptOf(currentSessionId)?.harness ?? (listedSession ? listedSession.harness ?? 'claude' : null)
    : isHarnessId(settingsContext?.settings.harness) ? settingsContext.settings.harness : 'claude';
  const native = currentSessionHarness === 'native';
  useEffect(() => subscribe(MessageType.SESSION_LOADED, message => {
    const id = message.payload?.sessionId;
    if (typeof id !== 'string' || message.payload?.prepend || message.payload?.notFound) return;
    const reported = message.payload?.harness ?? message.payload?.runtimeId
      ?? sessions.find(row => row.id === id)?.harness ?? 'claude';
    if (!isHarnessId(reported)) return;
    setLoadedSessionHarnesses(previous => previous[id] === reported ? previous : { ...previous, [id]: reported });
  }), [subscribe, sessions]);
  /**
   * Where the next page continues from, or null when the list is complete.
   *
   * One value answers both "is there more" and "where from", so the two cannot
   * drift apart. It is the backend's own walk position rather than a count of
   * rows held here: sessions the list does not show still advance that walk.
   */
  const [nextSessionOffset, setNextSessionOffset] = useState<number | null>(null);
  // Guards against a scroll handler firing a second fetch for the same page
  // before the first lands. A ref, not state, because nothing renders from it
  // and a re-render would defeat the point.
  const loadingMoreRef = useRef(false);
  // The number of the newest listing of the first page, and the folder it was for.
  const listRequestRef = useRef(0);
  const listedRootRef = useRef<string | null>(null);
  // The folder and workspace the rows held here were listed for.
  const place = JSON.stringify([rootDir, workspaceId]);
  const [listedPlace, setListedPlace] = useState<string | null>(null);
  const [sessionsServiceError, setSessionsServiceError] = useState<SessionServiceError | null>(null);
  const [sessionsFailed, setSessionsFailed] = useState(false);
  const [sessionState, setSessionState] = useState<SessionState>(SessionState.Idle);
  const [isLoading, setIsLoading] = useState(false);
  const newlyCreatedSessionIds = useRef(new Set<string>());

  // Holds only modes this session produced itself — one the user picked directly, or the
  // mode the CLI reported as actually in effect. Null while neither exists yet; meanwhile the settings default shows.
  // Why the settings default is not copied into this state: the moment it is copied, the link to the
  // settings context breaks, and a flag is needed to decide when to re-apply settings that arrive late.
  // That flag flipped on before settings loaded, so the settings default was never applied (#264).
  const [sessionInputMode, setSessionInputMode] = useState<InputMode | null>(null);
  // Flag to skip the mode reset caused by the URL change on addNewSession
  const skipNextModeReset = useRef(false);

  // Auto mode availability / downgrade notice state
  const [autoModeAvailable, setAutoModeAvailable] = useState(false);
  const [autoFallbackNotice, setAutoFallbackNotice] = useState(false);

  // The settings default (permissions.defaultMode) is a derived value, not state. Whenever the settings
  // context updates — first load or a user settings change, whenever it arrives — this follows it.
  // Settings that name no default mean the app's default (bypass), but only once they are known to
  // name none. Null while they haven't arrived yet, or when they name a mode this app does not know.
  const defaultModeFlag = claudeSettings.permissions?.defaultMode;
  const configuredInputMode = defaultModeFlag
    ? resolveConfiguredInputMode(defaultModeFlag)
    : claudeSettingsLoading ? null : defaultInputMode(bypassDisabled);

  // The mode shown on screen: the session-produced value if any, otherwise the settings default,
  // otherwise the app's last-resort default.
  // A built-in chat never reads the settings default, so a repository's `permissions.defaultMode` cannot
  // change its approvals: it starts in bypass, the app's default, until the user picks another mode in
  // this chat. Claude Code's `disableBypassPermissionsMode` is that agent's own policy and is not read here.
  const nativeInputMode = sessionInputMode === null
    ? InputModeValues.BYPASS
    : sessionInputMode === InputModeValues.PLAN
      || sessionInputMode === InputModeValues.BYPASS
      ? sessionInputMode
      : InputModeValues.ASK_BEFORE_EDIT;
  const inputMode = native ? nativeInputMode : sessionInputMode ?? configuredInputMode ?? FALLBACK_INPUT_MODE;

  // The mode to request via `--permission-mode` when launching the CLI. Unlike the displayed mode it
  // can be null — when there is neither a session-produced mode nor a default read from settings.
  // The screen then shows the app's last-resort default (ask_before_edit), but that value must not be
  // requested from the CLI: `--permission-mode default` means "require approval", not "follow the settings",
  // so it overrides the settings' defaultMode (verified in practice). Only by omitting the flag entirely
  // does the CLI read its own settings file and run with the same value as the GUI.
  const requestedInputMode = native ? inputMode : sessionInputMode ?? configuredInputMode;

  /**
   * A mode the USER just picked: show it, and tell the running CLI about it.
   *
   * Both halves are needed and they are not the same thing. Setting the state
   * alone changed the label and nothing else, because `--permission-mode` is a
   * spawn-time flag and the mode reached the CLI only when the next message
   * respawned it. So a mode picked while Claude was working did nothing at all
   * for the rest of that turn — the reported "auto-accept keeps asking" (#393).
   *
   * Deliberately NOT used by syncEffectiveMode: that one carries a mode the CLI
   * itself reported, and sending it back would tell the CLI what it just told
   * us. The distinction is the whole point of keeping this separate.
   *
   * Fire-and-forget. A CLI that is not running, or that refuses, leaves the
   * spawn-time path to carry the mode on the next message exactly as before, so
   * a failure here costs nothing that was not already the old behaviour.
   */
  const applyUserPickedMode = useCallback((newMode: InputMode) => {
    setSessionInputMode(newMode);
    // The getting-started list ticks "plan first" the first time the user picks the mode.
    if (newMode === InputModeValues.PLAN) markGettingStarted('plan');
    if (!currentSessionId) return;
    // The chat is named: the connection's own subscription can still be another chat's for a
    // moment after a navigation, and that chat's approvals are not the ones the user changed.
    void send(MessageType.SET_PERMISSION_MODE, { inputMode: newMode, sessionId: currentSessionId }).catch(() => {
      // Nothing to recover: the next message respawns under the new flag.
    });
  }, [currentSessionId, send]);

  const setInputMode = useCallback((newMode: InputMode) => {
    applyUserPickedMode(newMode);
  }, [applyUserPickedMode]);

  // Currently available modes (shared by cycling and the select panel).
  const availableModes = useMemo(
    () => native
      ? [InputModeValues.ASK_BEFORE_EDIT, InputModeValues.PLAN, InputModeValues.BYPASS]
      : getAvailableModes(bypassDisabled, autoModeAvailable),
    [bypassDisabled, autoModeAvailable, native],
  );

  const cycleInputMode = useCallback(() => {
    const currentIndex = availableModes.indexOf(inputMode);
    const nextIndex = (currentIndex + 1) % availableModes.length;
    // Same path as picking from the menu: the user chose this one too.
    applyUserPickedMode(availableModes[nextIndex]);
  }, [availableModes, inputMode, applyUserPickedMode]);

  // Applies the mode the CLI reports as actually in effect (source of truth). This is where cases land
  // in which the CLI entered plan mode on its own without the user asking, or left plan mode on its own.
  // The last mode the backend restores when a session is reopened is of the same nature.
  const syncEffectiveMode = useCallback((mode: InputMode) => {
    setSessionInputMode(mode);
  }, []);

  const notifyAutoFallback = useCallback(() => setAutoFallbackNotice(true), []);
  const dismissAutoFallback = useCallback(() => setAutoFallbackNotice(false), []);

  // Reset input mode when session changes (URL-driven)
  useEffect(() => {
    // The downgrade notice is always reset on a new session, regardless of the session.
    setAutoFallbackNotice(false);
    if (skipNextModeReset.current) {
      skipNextModeReset.current = false;
      return;
    }
    // We moved to another session, so the mode the previous session produced is no longer valid.
    // The new session starts again from the settings default.
    setSessionInputMode(null);
  }, [currentSessionId]);

  // Navigation helpers
  //
  // A session runs in the directory it was recorded under, which is not always
  // the one being browsed — listing nested sessions surfaces rows from below the
  // anchor. [sessionDir] carries that per-session directory; the anchor rides
  // along in `rootDir` so the list keeps its scope after the jump instead of
  // silently narrowing to wherever the opened session happens to live.
  const navigateToSession = useCallback((
    sessionId: string,
    sessionDir?: string,
    handoff?: SessionHandoff,
  ) => {
    if (handoff?.messageUuid) requestMessageNavigation({ sessionId, messageUuid: handoff.messageUuid });
    const dir = sessionDir ?? workingDirectory;
    // The window stays in its workspace: the chat opened from its list is one of its own.
    const path = withWorkspace(withWorkingDir(sessionToPath(sessionId), dir), workspaceId);
    navigate(withRootDir(path, rootDir, dir), { replace: REPLACE_HISTORY, state: handoff });
  }, [navigate, workingDirectory, rootDir, workspaceId]);

  // Clearing the conversation starts a new session in the SAME place the user
  // was working, so the anchor rides along too. Dropping it would silently
  // collapse the view onto the sub-project, which reads as having entered that
  // project directly and loses the wider tree the user was browsing.
  const navigateToNewSession = useCallback(() => {
    const path = withWorkspace(withWorkingDir(routeToPath(Route.NEW_SESSION), workingDirectory), workspaceId);
    navigate(withRootDir(path, rootDir, workingDirectory), { replace: REPLACE_HISTORY });
  }, [navigate, workingDirectory, rootDir, workspaceId]);

  // loadSessions - using new API
  const loadSessions = useCallback(async () => {
    if (!isConnected) {
      console.log('[SessionContext] Not connected, cannot load sessions');
      return;
    }

    // Sessions are listed for where the user is LOOKING FROM, not for where the
    // current session happens to run. The two are the same value until a nested
    // session is opened, at which point the list must keep showing the wider
    // scope instead of narrowing to the session that was just opened.
    if (!rootDir) {
      console.log('[SessionContext] No root directory set, cannot load sessions');
      return;
    }

    // A diff window lists no sessions.
    if (!loadsChatData) return;

    // Scope is not known yet; loading now would list the wrong set of
    // directories and be redone. This effect re-runs when the setting lands.
    if (settingsPending) {
      console.log('[SessionContext] Settings not loaded yet, deferring session load');
      return;
    }

    // Only the newest listing is shown. A window that moves (Chat to Code, one folder to another)
    // asks again while the answer for the folder it left may still be on its way, and that answer
    // arriving last used to replace the list of the folder the window is in.
    const request = ++listRequestRef.current;
    const isNewest = () => request === listRequestRef.current;
    // The rows of the folder the window left are not this folder's chats: they go now, not when
    // the answer arrives, so a listing that fails leaves an empty list and not another place's.
    if (listedRootRef.current !== null && listedRootRef.current !== rootDir) {
      setSessions([]);
      // Nor is a chat started here while the listing fails one of that folder.
      setListedPlace(null);
      setNextSessionOffset(null);
    }
    listedRootRef.current = rootDir;

    try {
      setIsLoading(true);
      console.log('[SessionContext] Loading sessions from:', rootDir, 'nested:', includeNested);

      const result = await api.sessions.index(rootDir, includeNested && !workspaceId, {
        limit: SESSION_PAGE_SIZE,
      }, ...workspaceArg);
      if (!isNewest()) return;
      setSessions(sortSessions(result.sessions));
      setListedPlace(place);
      setNextSessionOffset(result.hasMore ? result.nextOffset : null);
      setSessionsServiceError(result.serviceError ?? null);
      setSessionsFailed(false);
      console.log('[SessionContext] Loaded CLI sessions:', result.sessions.length, 'hasMore:', result.hasMore);
    } catch (error) {
      console.error('[SessionContext] Failed to load sessions:', error);
      // A transient failure must not keep showing a serviceError from a
      // previous, unrelated successful load (e.g. stale WSL host-mismatch
      // guidance after switching to a normal project).
      if (isNewest()) {
        setSessionsServiceError(null);
        setSessionsFailed(true);
      }
    } finally {
      // An older listing ending says nothing about the one still on its way.
      if (isNewest()) setIsLoading(false);
    }
  }, [isConnected, api.sessions, rootDir, includeNested, settingsPending, loadsChatData, workspaceId, workspaceArg, place]);

  /**
   * Fetch a further range and append it.
   *
   * Shared by "scrolled to the bottom" and "started searching"; they differ
   * only in how much they ask for. Both are no-ops once the list is complete.
   */
  const appendSessions = useCallback(async (limit?: number) => {
    if (!isConnected || !rootDir || settingsPending) return;
    if (nextSessionOffset === null || loadingMoreRef.current) return;

    loadingMoreRef.current = true;
    // A further page belongs to the listing it continues: once the list was asked for again (the
    // window moved, or a reload), this page is of a list that is no longer shown.
    const listing = listRequestRef.current;
    const continues = () => listing === listRequestRef.current;
    try {
      setIsLoading(true);
      const result = await api.sessions.index(rootDir, includeNested && !workspaceId, {
        offset: nextSessionOffset,
        limit,
      }, ...workspaceArg);
      if (!continues()) return;
      // Concatenate before sorting: a page is newest-first within itself but
      // the ranges only line up once they are merged.
      setSessions(prev => sortSessions([...prev, ...result.sessions]));
      setNextSessionOffset(result.hasMore ? result.nextOffset : null);
    } catch (error) {
      console.error('[SessionContext] Failed to load more sessions:', error);
    } finally {
      loadingMoreRef.current = false;
      if (continues()) setIsLoading(false);
    }
  }, [isConnected, api.sessions, rootDir, includeNested, settingsPending, nextSessionOffset, workspaceId, workspaceArg]);

  const loadMoreSessions = useCallback(
    () => appendSessions(SESSION_PAGE_SIZE),
    [appendSessions],
  );

  // No limit: ask for everything that is left, in one request.
  const loadAllSessions = useCallback(() => appendSessions(undefined), [appendSessions]);

  // Read by the SESSIONS_UPDATED handler, which decides between patching the
  // list and reloading it before touching state.
  const sessionsRef = useRef(sessions);
  sessionsRef.current = sessions;

  // Subscribe to SESSIONS_UPDATED for cross-tab session list sync
  useEffect(() => {
    // A row keeps its class, so its getters survive the patch.
    const patched = (s: SessionMetaDto, fields: Partial<SessionMetaDto>) =>
      Object.assign(Object.create(Object.getPrototypeOf(s)), s, fields) as SessionMetaDto;
    // Whether a session in [dir] can appear in this list at all.
    const isListed = (dir: string) => rootDir !== null
      && (isSameWorkingDir(dir, rootDir) || (includeNested && !workspaceId && isInsideWorkingDir(dir, rootDir)));
    const isWorkspaceChat = (sessionId: string) => {
      const owner = workspaceSessionsRef.current?.[sessionId];
      return owner !== undefined && (visibleWorkspacesRef.current ?? []).some((workspace) => workspace.id === owner);
    };

    const unsubscribe = subscribe(MessageType.SESSIONS_UPDATED, (message) => {
      const { action, session } = message.payload as {
        action: string;
        session: { sessionId: string; title?: string; sessionDir?: string };
      };
      if (action === 'rename' && session?.sessionId && session.title) {
        setSessions(prev => prev.map(s =>
          s.id === session.sessionId ? patched(s, { title: session.title }) : s
        ));
      } else if (action === 'upsert' && session?.sessionId) {
        // Every turn in every tab ends with an upsert. One from a directory this
        // list does not cover would never show up here, so reloading for it
        // would only repeat the request this tab already made.
        if (session.sessionDir && !isListed(session.sessionDir)) return;
        // A project window does not list the chats of a workspace, so one of them
        // finishing a turn is not news here (the reload would come back without it).
        if (!workspaceId && isWorkspaceChat(session.sessionId)) return;
        if (sessionsRef.current.some(s => s.id === session.sessionId)) {
          const now = new Date();
          setSessions(prev => sortSessions(prev.map(s =>
            s.id === session.sessionId ? patched(s, { updatedAt: now }) : s
          )));
        } else {
          // New here (started or forked in some tab): only a reload has its row.
          void loadSessions();
        }
      } else if (action === 'delete' && session?.sessionId) {
        setSessions(prev => prev.filter(s => s.id !== session.sessionId));
      }
    });
    return unsubscribe;
  }, [subscribe, loadSessions, rootDir, includeNested, workspaceId]);

  // WORKSPACES_UPDATED (and this window's own link, create and delete) changes which chats are
  // listed under a workspace. A project window's list leaves those out, so it follows:
  //  * rows that are now mapped to a listed workspace go at once;
  //  * chats that came back to the project (their mapping left the map, or their workspace was
  //    hidden or deleted) are not in the list, so it is fetched again, when the workspace's main
  //    project is one this list covers.
  // A workspace window lists its own chats; one whose workspace is gone leaves for its project
  // (WorkspacesProvider), and that changes the list scope, which loads it afresh.
  const seenWorkspacesRef = useRef<{ sessions: Record<string, string>; visible: readonly { id: string; mainProject?: string }[] } | null>(null);
  const workspaceSessions = workspaces?.sessions;
  const visibleWorkspaces = workspaces?.visible;
  useEffect(() => {
    if (!workspaceSessions || !visibleWorkspaces) return;
    const before = seenWorkspacesRef.current;
    seenWorkspacesRef.current = { sessions: workspaceSessions, visible: visibleWorkspaces };
    if (workspaceId) return;

    const listedNow = new Set(visibleWorkspaces.map((workspace) => workspace.id));
    const isListedElsewhere = (sessionId: string) => {
      const owner = workspaceSessions[sessionId];
      return owner !== undefined && listedNow.has(owner);
    };
    setSessions(prev => (prev.some(s => isListedElsewhere(s.id)) ? prev.filter(s => !isListedElsewhere(s.id)) : prev));

    if (!before || !rootDir) return;
    const covers = (dir: string | undefined) => dir !== undefined
      && (isSameWorkingDir(dir, rootDir) || (includeNested && isInsideWorkingDir(dir, rootDir)));
    const mainOf = new Map(before.visible.map((workspace) => [workspace.id, workspace.mainProject] as const));
    const returned = [...mainOf].some(([id, main]) => {
      if (!covers(main)) return false;
      // The workspace itself is no longer listed (hidden or deleted)...
      if (!listedNow.has(id)) return true;
      // ...or a chat of it left it.
      return Object.entries(before.sessions).some(([sessionId, owner]) => owner === id && workspaceSessions[sessionId] !== id);
    });
    if (returned) void loadSessions();
  }, [workspaceSessions, visibleWorkspaces, workspaceId, rootDir, includeNested, loadSessions]);

  const resetToNewSession = useCallback(() => {
    // URL change is the SSOT — SessionLoader reacts to clear state + reset
    navigateToNewSession();

    api.sessions.create(workspaceId).catch(error => {
      console.error('[SessionContext] Failed to clear CLI session:', error);
    });
  }, [api.sessions, navigateToNewSession, workspaceId]);

  const switchSession = useCallback((sessionId: string) => {
    console.log('[SessionContext] switchSession called with:', sessionId);

    const target = sessions.find(s => s.id === sessionId);
    if (target) {
      // URL change is the SSOT — SessionLoader reacts to clear state + load messages
      navigateToSession(sessionId, target.sessionDir);
    } else {
      console.warn('[SessionContext] Session not found in list:', sessionId);
    }
  }, [sessions, navigateToSession]);

  const deleteSession = useCallback(async (sessionId: string) => {
    try {
      const targetDir = sessions.find(s => s.id === sessionId)?.sessionDir ?? workingDirectory;
      await api.sessions.destroy(sessionId, targetDir ?? undefined);
      forgetTranscript(sessionId);
      setSessions(prev => prev.filter(s => s.id !== sessionId));
      if (currentSessionId === sessionId) {
        setSessionState(SessionState.Idle);
        navigateToNewSession();
      }
    } catch (error) {
      console.error('[SessionContext] Failed to delete session:', error);
      toast.error(i18n.t('aibridge:errors.deleteSession'));
    }
  }, [currentSessionId, api.sessions, navigateToNewSession, workingDirectory, sessions]);

  const renameSession = useCallback(async (sessionId: string, title: string) => {
    const trimmed = title.trim();
    if (!trimmed) return;

    try {
      const targetDir = sessions.find(s => s.id === sessionId)?.sessionDir ?? workingDirectory;
      await api.sessions.rename(sessionId, trimmed, targetDir ?? undefined);
      setSessions(prev => prev.map(s => s.id === sessionId
        ? Object.assign(Object.create(Object.getPrototypeOf(s)), s, { title: trimmed })
        : s));
    } catch (error) {
      console.error('[SessionContext] Failed to rename session:', error);
      toast.error(i18n.t('aibridge:errors.renameSession'));
    }
  }, [api.sessions, workingDirectory, sessions]);

  const addNewSession = useCallback((
    sessionId: string,
    firstPrompt: string,
    handoff?: SessionHandoff,
  ) => {
    const now = new Date();
    // The backend starts a new session on the configured harness, and the
    // listing marks only third-party harness sessions the same way.
    const harness = settingsContext?.settings[SettingKey.HARNESS];
    const newSession = Object.assign(new SessionMetaDto(), {
      id: sessionId,
      title: toTitle(firstPrompt),
      createdAt: now,
      updatedAt: now,
      messageCount: 0,
      isSidechain: false,
      sessionDir: workingDirectory ?? undefined,
      ...(isHarnessId(harness) && harness !== 'claude' ? { harness } : {}),
    });
    newlyCreatedSessionIds.current.add(sessionId);
    // A chat that belongs to a listed workspace other than this window's own is listed under that
    // workspace; putting it in this list would show it where the user asked not to see it.
    const owner = workspaceSessionsRef.current?.[sessionId];
    const listedElsewhere = owner !== undefined
      && owner !== windowWorkspaceIdRef.current
      && (visibleWorkspacesRef.current ?? []).some((workspace) => workspace.id === owner);
    if (!listedElsewhere) setSessions(prev => [newSession, ...prev]);

    // addNewSession is called right after the user picks a mode, so
    // skip the mode reset caused by the URL change
    skipNextModeReset.current = true;
    // URL change is the SSOT — navigating IS the session creation
    navigateToSession(sessionId, undefined, handoff);
  }, [navigateToSession, settingsContext, workingDirectory]);

  const isNewlyCreatedSession = useCallback((sessionId: string) => {
    return newlyCreatedSessionIds.current.has(sessionId);
  }, []);

  // Sync the current session ID to LogForwarder
  useEffect(() => {
    getLogForwarder()?.setSessionId(currentSessionId);
  }, [currentSessionId]);

  const currentSession = useMemo(() => {
    return sessions.find(s => s.id === currentSessionId) ?? null;
  }, [sessions, currentSessionId]);

  const value: SessionContextValue = {
    currentSessionId,
    currentSession,
    currentSessionHarness,
    sessions,
    sessionsOfLastPlace: sessions.length > 0 && listedPlace !== null && listedPlace !== place,
    sessionsServiceError,
    sessionsFailed,
    sessionState,
    isLoading,
    workingDirectory,
    workspaceId,
    inputMode,
    requestedInputMode,
    setInputMode,
    cycleInputMode,
    availableModes,
    syncEffectiveMode,
    autoModeAvailable,
    setAutoModeAvailable,
    autoFallbackNotice,
    notifyAutoFallback,
    dismissAutoFallback,
    navigateToSession,
    navigateToNewSession,
    loadSessions,
    loadMoreSessions,
    loadAllSessions,
    hasMoreSessions: nextSessionOffset !== null,
    resetToNewSession,
    switchSession,
    deleteSession,
    renameSession,
    addNewSession,
    setSessionState,
    setWorkingDirectory,
    isNewlyCreatedSession,
  };

  return (
    <SessionContext.Provider value={value}>
      {children}
    </SessionContext.Provider>
  );
}

export function useSessionContext() {
  const context = useContext(SessionContext);
  if (!context) {
    throw new Error('useSessionContext must be used within a SessionProvider');
  }
  return context;
}

export function useSessionContextOrNull() {
  return useContext(SessionContext);
}

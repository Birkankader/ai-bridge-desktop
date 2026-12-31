import { useCallback, useEffect, useMemo, useRef, useState, type ComponentProps, type KeyboardEvent, type ReactNode } from 'react';
import { useLocation, useNavigate } from 'react-router-dom';
import { AdjustmentsHorizontalIcon, BuildingOffice2Icon, ClockIcon, EnvelopeIcon, MagnifyingGlassIcon, MicrophoneIcon, PlusIcon, UserGroupIcon, ViewColumnsIcon } from '@heroicons/react/24/outline';
import { GROUP_ORDER, getSessionOriginLabel } from '@/components/SessionList/utils';
import { useSessionList } from '@/components/SessionList/useSessionList';
import { OPEN_SESSION_DROPDOWN_EVENT } from '@/commandPalette/sections/context/items';
import { useSessionContext } from '@/contexts/SessionContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useSettings } from '@/contexts/SettingsContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useWorkspacesOrNull } from '@/contexts/WorkspacesContext';
import { Route, isSettingsRoute, isTeamsRoute, pathToRoute, routeToPath, sessionToPath, withWorkingDir } from '@/router/routes';
import { WORKSPACE_PARAM_KEY } from '@/contexts/workspaceParam';
import { getAdapter } from '@/adapters';
import { APP_NAME } from '@/config/app';
import { SettingKey } from '@/types/settings';
import { isSameWorkingDir, workingDirName, type ConversationSearchResult } from '@/shared';
import { useTranslation } from '@/i18n';
import { otherAgentLabel } from '@/hooks/useChatHarness';
import { requestMessageNavigation } from '@/pages/ChatPage/performance/messageNavigation';
import { chatMentionsOf, chatUnreadOf, mentionLabel, unreadLabel } from '@/pages/OfficePage/officeTypes';
import { useOffice } from '@/pages/OfficePage/useOffice';
import { useMail } from '@/pages/MailPage/useMail';
import { hasVoiceControl, openVoiceControl } from '@/pages/VoiceControlPage/openVoiceControl';
import type { SessionMetaDto } from '@/dto';
import { useAppShell, useSessionActivity } from './AppShellContext';
import { OtherEnvironmentChats } from './OtherEnvironmentChats';
import { RailChatList } from './RailChatList';
import { ArchivedChatsDialog } from './ArchivedChatsDialog';
import { ChildChatDialog } from './ChildChatDialog';
import { useSessionParent } from '@/hooks/useSessionParent';
import type { ChildSessionRow } from '@/shared';
import { RailEnvironment, RailEnvironmentMatches } from './RailEnvironment';
import { RailMenu, type RailMenuEntry } from './RailMenu';
import type { RailSessionStatus } from './RailSessionRow';
import { RailMusic } from './RailMusic';
import { RailSearchAll, type SearchedList } from './RailSearchAll';
import { RailTextMatches } from './RailTextMatches';
import { RailToggleButton } from './RailToggleButton';
import { RailUpdateCard } from './RailUpdateCard';
import { RailUserMenu } from './RailUserMenu';
import { WorkbenchMark } from '@/components/WorkbenchMark';
import { useEnvironmentActions } from './useEnvironmentActions';
import {
  isCustomRailView,
  readRailView,
  writeRailView,
  type RailAgentFilter,
  type RailSort,
  type RailView,
} from './railView';
import { useRailContentSearch } from './useRailContentSearch';
import { shortcutMatches } from '@/shortcuts/registry';
import { letGoOfField } from '@/pages/SettingsPage/common/letGoOfField';
import { isTerminalTarget } from '@/utils/browserGuard';
import { useRunningSessions } from './useRunningSessions';
import { NEXT_WAITING_EVENT, nextWaiting } from './waitingChats';
import { pinPlace, useSessionMarks, type PinPlace } from './useSessionMarks';
import { RailPinnedChats, pinnedRows } from './RailPinnedChats';
import { RailModeSwitch, knownChatDir, lastCodePlace, rememberChatDir, rememberCodePlace } from './RailModeSwitch';
import { resolvePanelId } from '@/api/bridge/resolvePanelId';
import {
  buildEnvironments,
  environmentChatHref,
  environmentHref,
  environmentIsNamed,
  environmentMatches,
  environmentNameHints,
  environmentOfChat,
  findCurrentEnvironment,
  persistExpandedEnvironments,
  readExpandedEnvironments,
  type Environment,
} from './environments';
import {
  NEW_CHAT_EVENT,
  OPEN_FOLDERLESS_CHAT_EVENT,
  OPEN_FOLDER_EVENT,
  RAIL_MAX_PX,
  RAIL_MIN_PX,
  RAIL_WIDTH_PX,
  SETTINGS_NAV_HOST_ID,
  SETTINGS_SEARCH_INPUT_ID,
  clampRailWidth,
  persistRailWidth,
  readRailWidth,
  type NewChatEventDetail,
} from './railState';
import { shortcutAria, useShortcutLabel } from '@/shortcuts/registry';

/** How many environments are listed before "Show all": the ones used last, and the one this window is in. */
const ENVIRONMENTS_SHOWN = 12;
/** What the arrow keys walk: the chats, the chats found by their text, the environments' headings and the row that widens a search. */
const LIST_ROWS = '[data-rail-session],[data-rail-match],[data-rail-environment],[data-rail-search-all]';

/**
 * The left rail of the app shell: "New chat", the search, and every environment one
 * under another, each with its chats.
 *
 * The environment this window is in reads the session context, the same list the
 * session dropdown runs (rename, delete, paging, the title filter); an environment
 * opened elsewhere asks the backend for its own (`OtherEnvironmentChats`). A click on
 * a chat moves the window there, and what the chat it left is doing goes on and stays
 * visible here.
 */
export function SessionRail({ onWidthChange }: { onWidthChange?: (width: number) => void } = {}) {
  const { t } = useTranslation(['shell', 'office', 'voice', 'mail']);
  const { t: ts } = useTranslation('settings');
  const { t: tc } = useTranslation('common');
  // The office chat's lines said while no Office page was in view, on the Office row.
  // Lines that tagged the user stand before them, with an `@`.
  const { view: office } = useOffice();
  const officeUnread = chatUnreadOf(office);
  const officeMentions = chatMentionsOf(office);
  // The mails that wait for the user's answer, on the Mail row, which is there where Outlook can be read.
  const { view: mail } = useMail();
  const shell = useAppShell();
  const { railVisible, narrow, hideRail, showRail, railId, projects: projectsList } = shell;
  const { projects, homeDir, userName, projectMeta, favoritePaths, isLoading: projectsLoading, loadFailed } = projectsList;
  const {
    switchSession, resetToNewSession, isLoading, currentSessionId, sessionsServiceError, sessionsFailed, sessionsOfLastPlace, navigateToSession,
    hasMoreSessions: moreSessionsExist, loadAllSessions,
  } = useSessionContext();
  const [childDialog, setChildDialog] = useState<ChildSessionRow | null>(null);
  const {
    sessions: loadedSessions, groupedSessions, filteredSessions, handleDeleteSession, renameSession, confirmDialog, loadMoreSessions, hasMoreSessions,
    searchQuery, setSearchQuery,
  } = useSessionList();
  const { isStreaming } = useChatStreamContext();
  const { waiting } = useSessionActivity();
  const { settings, updateSettingWithScope, chatWithoutFolder, chatDir: coreChatDir } = useSettings();
  const includeNested = settings[SettingKey.INCLUDE_NESTED_SESSIONS] ?? false;
  const workingDir = useWorkingDirOrNull();
  const workingDirectory = workingDir?.workingDirectory ?? null;
  const rootDir = workingDir?.rootDir ?? null;
  const parentOfOpenChat = useSessionParent(currentSessionId, workingDirectory)?.rootSessionId ?? null;
  // Workspaces exist only where the backend knows them; without any, every environment is one folder.
  const workspaces = useWorkspacesOrNull();
  const workspacesReady = workspaces?.status === 'ready';
  const windowWorkspaceId = workspaces?.windowWorkspace?.workspace.id ?? null;
  const running = useRunningSessions();
  const marks = useSessionMarks();
  const navigate = useNavigate();

  const listRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const addRef = useRef<HTMLButtonElement>(null);
  // Settings pages use this same rail as their navigation (SettingsPage portals
  // its Back to chat, search and page list into the host below), so the chat
  // content is kept mounted but hidden: coming back restores its list and scroll.
  const { pathname, search } = useLocation();
  const here = pathToRoute(pathname);
  const settingsMode = isSettingsRoute(here);
  // The rail is resizable between 240 and 400px; the width is this webview's
  // layout preference, like the collapsed flag, and survives the next window.
  const [width, setWidth] = useState(readRailWidth);
  // The shell publishes the live width (--shell-rail-offset) for the pieces that stay clear of the rail.
  useEffect(() => onWidthChange?.(width), [width, onWidthChange]);
  const drag = useRef<{ pointerId: number; startX: number; startWidth: number; rtl: boolean } | null>(null);
  // The row that is the list's one Tab stop (roving tabindex): a chat's id or an
  // environment's key. Null until the keyboard has moved.
  const [rovingId, setRovingId] = useState<string | null>(null);
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(readExpandedEnvironments);
  const [showAllEnvironments, setShowAllEnvironments] = useState(false);
  // "Search all projects" holds until the search field is empty again.
  const [searchAll, setSearchAll] = useState(false);
  const [currentLimit, setCurrentLimit] = useState<number | undefined>(undefined);
  const [addMenu, setAddMenu] = useState<{ x: number; y: number } | null>(null);
  // The rail's order and agent filter: a per-viewer convenience, like the width.
  const [view, setView] = useState<RailView>(readRailView);
  const [viewMenu, setViewMenu] = useState<{ x: number; y: number; rtl: boolean } | null>(null);
  const viewRef = useRef<HTMLButtonElement>(null);
  const [archiveFor, setArchiveFor] = useState<Environment | null>(null);
  const changeView = (change: Partial<RailView>) => {
    const next = { ...view, ...change };
    setView(next);
    writeRailView(next);
  };
  // An order other than the last activity, or the chats of some agents alone, needs the whole list of
  // this window's environment, as the search does; the other environments ask for theirs themselves.
  const custom = isCustomRailView(view);
  useEffect(() => {
    if (custom && moreSessionsExist) void loadAllSessions();
  }, [custom, moreSessionsExist, loadAllSessions]);

  const currentDir = rootDir ?? workingDirectory;
  const environments = useMemo(() => buildEnvironments({
    projects,
    projectMeta,
    favoritePaths,
    workspaces: workspacesReady ? workspaces.visible : [],
    currentDir,
    currentWorkspaceId: windowWorkspaceId,
  }), [projects, projectMeta, favoritePaths, workspacesReady, workspaces?.visible, currentDir, windowWorkspaceId]);
  const currentEnvironment = useMemo(
    () => findCurrentEnvironment(environments, currentDir, windowWorkspaceId),
    [environments, currentDir, windowWorkspaceId],
  );
  const currentKey = currentEnvironment?.key ?? null;
  const isCurrent = (environment: Environment) => environment.key === currentKey;

  const closeIfDrawer = () => { if (narrow) hideRail(); };
  const actions = useEnvironmentActions({ projectsList, isCurrent, setExpanded, onNavigate: closeIfDrawer });
  const { addProject } = actions;

  // Arriving in an environment opens it; the user can close it again.
  useEffect(() => {
    if (!currentKey) return;
    setExpanded((previous) => (previous.has(currentKey) ? previous : new Set(previous).add(currentKey)));
  }, [currentKey]);
  useEffect(() => persistExpandedEnvironments(expanded), [expanded]);

  // A folder this window works in belongs on the list, wherever the window got it
  // from (the folder picker of the selector page, a restored window): the next
  // window sees it too. A failure stays quiet: this window lists it anyway.
  const addedRef = useRef<string | null>(null);
  const folderIsUnlisted = railVisible && !projectsLoading && !loadFailed && currentDir !== null && windowWorkspaceId === null
    && currentKey !== null && currentEnvironment?.workspace === null
    && !projects.some((project) => isSameWorkingDir(project.path, currentDir));
  useEffect(() => {
    if (!folderIsUnlisted || !currentDir || addedRef.current === currentDir) return;
    addedRef.current = currentDir;
    void addProject(currentDir, false);
  }, [folderIsUnlisted, currentDir, addProject]);

  // `/resume` and the search key used to open the dropdown in the header, whose search
  // finds past conversations. The dropdown is not drawn inside the shell, so the
  // same request brings the rail up and puts the keyboard in its search field,
  // which filters the same list. The focus waits for the rail to be on screen:
  // an element in a hidden rail refuses it.
  const [focusRequested, setFocusRequested] = useState(false);
  useEffect(() => {
    const request = () => {
      showRail();
      setFocusRequested(true);
    };
    window.addEventListener(OPEN_SESSION_DROPDOWN_EVENT, request);
    return () => window.removeEventListener(OPEN_SESSION_DROPDOWN_EVENT, request);
  }, [showRail]);
  useEffect(() => {
    if (!focusRequested || !railVisible) return;
    // In settings mode the same key searches settings, not the hidden chat list.
    if (settingsMode) {
      document.getElementById(SETTINGS_SEARCH_INPUT_ID)?.focus();
    } else {
      searchRef.current?.focus();
      searchRef.current?.select();
    }
    setFocusRequested(false);
  }, [focusRequested, railVisible, settingsMode]);

  const newChatHint = useShortcutLabel('new-chat');
  const searchHint = useShortcutLabel('search-chats');

  const handleSelect = (sessionId: string) => {
    switchSession(sessionId);
    closeIfDrawer();
  };
  // A built-in child is a chat of its own, which no list holds, so it opens by its id. An external
  // agent's subagent has a transcript to read and nothing to load.
  const openChild = (row: ChildSessionRow, dir: string | null | undefined) => {
    if (row.kind !== 'native') {
      setChildDialog(row);
      return;
    }
    navigateToSession(row.id, dir ?? undefined);
    closeIfDrawer();
  };

  // Resizing: a pointer drag on the edge, or the arrow keys while the edge has
  // focus. Persisted on release so a drag does not write localStorage per pixel.
  const resizeTo = (next: number) => setWidth(clampRailWidth(next));
  const onResizePointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
    drag.current = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startWidth: width,
      rtl: getComputedStyle(event.currentTarget.parentElement ?? event.currentTarget).direction === 'rtl',
    };
    event.currentTarget.setPointerCapture(event.pointerId);
    event.preventDefault();
  };
  const onResizePointerMove = (event: React.PointerEvent<HTMLDivElement>) => {
    const state = drag.current;
    if (!state || state.pointerId !== event.pointerId) return;
    const moved = event.clientX - state.startX;
    resizeTo(state.startWidth + (state.rtl ? -moved : moved));
  };
  const onResizePointerUp = (event: React.PointerEvent<HTMLDivElement>) => {
    const state = drag.current;
    if (!state) return;
    const moved = event.clientX - state.startX;
    // Persist the position the pointer actually ended on, not the last rendered width.
    persistRailWidth(clampRailWidth(state.startWidth + (state.rtl ? -moved : moved)));
    drag.current = null;
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };
  const onResizeKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const rtl = getComputedStyle(event.currentTarget.parentElement ?? event.currentTarget).direction === 'rtl';
    const step = event.shiftKey ? 32 : 8;
    if (event.key === 'ArrowRight' || event.key === 'ArrowLeft') {
      const grow = (event.key === 'ArrowRight') !== rtl;
      const next = clampRailWidth(width + (grow ? step : -step));
      setWidth(next);
      persistRailWidth(next);
      event.preventDefault();
    } else if (event.key === 'Home' || event.key === 'End') {
      const next = event.key === 'Home' ? RAIL_MIN_PX : RAIL_MAX_PX;
      setWidth(next);
      persistRailWidth(next);
      event.preventDefault();
    }
  };
  const openInNewWindow = (sessionId: string, sessionDir?: string) => {
    getAdapter().openSession(sessionId, sessionDir).catch((error) => {
      console.error('[SessionRail] Failed to open session in a new window:', error);
    });
  };
  // Chat or Code: where the window is. A window in the folder of the chats without a project is in
  // Chat mode; anywhere else it is in Code mode. Each side remembers where it was.
  const chatMode = chatWithoutFolder === true;
  const onChatRoute = here === Route.NEW_SESSION || here === Route.SESSION;
  // The core names the folder; the one this profile remembers covers the moment before it answers.
  const chatDir = chatMode ? workingDirectory : (coreChatDir ?? knownChatDir());
  const isChatFolder = (dir: string, workspace: unknown) => chatDir !== null && !workspace && isSameWorkingDir(dir, chatDir);
  const isChatPlace = (environment: Environment) => isChatFolder(environment.mainProject, environment.workspace);
  // A window that has just arrived in the chat folder is not known to be in Chat mode until the
  // settings of that folder answer. The folder itself tells: it is never a place of the Code side.
  const standsInChatFolder = workingDirectory !== null && isChatFolder(workingDirectory, windowWorkspaceId);
  useEffect(() => {
    if (!workingDirectory || !onChatRoute) return;
    if (chatMode) rememberChatDir(workingDirectory);
    else if (!standsInChatFolder) rememberCodePlace(resolvePanelId(), pathname + search);
  }, [chatMode, standsInChatFolder, workingDirectory, onChatRoute, pathname, search]);
  // The two sides share nothing on screen: a chat pinned on one is not listed on the other.
  const pinShows = (place: PinPlace) => isChatFolder(place.workingDir, place.workspace) === chatMode;
  const goChat = () => {
    if (!chatMode) void actions.openChat();
  };
  const goCode = () => {
    if (!chatMode) return;
    // A remembered place in the chat folder would lead nowhere (a release before this check stored
    // one): Code then opens the first environment, as with nothing remembered.
    const remembered = lastCodePlace(resolvePanelId());
    const query = new URLSearchParams(remembered?.split('?')[1] ?? '');
    const rememberedDir = query.get('workingDir');
    const back = remembered && rememberedDir && !isChatFolder(rememberedDir, query.get(WORKSPACE_PARAM_KEY)) ? remembered : null;
    const first = environments.find((environment) => !isChatPlace(environment));
    navigate(back ?? (first ? environmentHref(first) : routeToPath(Route.PROJECT_SELECTOR)));
    closeIfDrawer();
  };

  const handleNewChat = () => {
    if (!workingDirectory) {
      void actions.openChat();
      return;
    }
    resetToNewSession();
    closeIfDrawer();
  };
  const newChatIn = (environment: Environment) => {
    if (isCurrent(environment)) {
      handleNewChat();
      return;
    }
    navigate(environmentHref(environment));
    closeIfDrawer();
  };

  // Ctrl/Cmd+N takes the same path as the row.
  const newChatRef = useRef(handleNewChat);
  newChatRef.current = handleNewChat;
  useEffect(() => {
    const onNewChat = (event: Event) => {
      const detail = (event as CustomEvent<NewChatEventDetail>).detail;
      if (detail) detail.handled = true;
      // From a settings page: a field there saves when it is left, and the keys do not leave it.
      letGoOfField();
      newChatRef.current();
    };
    window.addEventListener(NEW_CHAT_EVENT, onNewChat);
    return () => window.removeEventListener(NEW_CHAT_EVENT, onNewChat);
  }, []);

  // "Open a folder" asked for from outside the rail takes the same path as the row under +.
  const openChatRef = useRef(actions.openChat);
  openChatRef.current = actions.openChat;
  useEffect(() => {
    const open = () => { void openChatRef.current(); };
    window.addEventListener(OPEN_FOLDERLESS_CHAT_EVENT, open);
    return () => window.removeEventListener(OPEN_FOLDERLESS_CHAT_EVENT, open);
  }, []);
  const openFolderRef = useRef(actions.openFolder);
  openFolderRef.current = actions.openFolder;
  useEffect(() => {
    const onOpenFolder = () => { void openFolderRef.current(); };
    window.addEventListener(OPEN_FOLDER_EVENT, onOpenFolder);
    return () => window.removeEventListener(OPEN_FOLDER_EVENT, onOpenFolder);
  }, []);

  // Up and Down walk the headings and the chats; Tab still leaves the list. Only one
  // is in the tab order at a time (roving tabindex), so the rail costs one stop for
  // the keyboard rather than one per conversation.
  const handleListKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp' && e.key !== 'Home' && e.key !== 'End') return;
    const rows = Array.from(listRef.current?.querySelectorAll<HTMLElement>(LIST_ROWS) ?? []);
    const at = rows.indexOf(document.activeElement as HTMLElement);
    if (!rows.length || at === -1) return;
    e.preventDefault();
    const next = e.key === 'Home' ? 0
      : e.key === 'End' ? rows.length - 1
      : e.key === 'ArrowDown' ? Math.min(rows.length - 1, at + 1)
      : Math.max(0, at - 1);
    rows[next].focus();
  };

  // The previous and next chat keys open the row above or below the open chat, in the rail's own
  // order (pinned chats first). With no chat open they open the first row, or the last. The
  // terminal panel's shell keeps its keys.
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      const step = shortcutMatches('previous-chat', e) ? -1 : shortcutMatches('next-chat', e) ? 1 : 0;
      if (step === 0 || isTerminalTarget(e.target)) return;
      const rows = Array.from(listRef.current?.querySelectorAll<HTMLElement>('[data-rail-session]') ?? []);
      if (!rows.length) return;
      e.preventDefault();
      e.stopPropagation();
      const at = rows.findIndex((row) => row.getAttribute('aria-current') === 'page');
      const next = at === -1 ? (step > 0 ? 0 : rows.length - 1) : at + step;
      if (next < 0 || next >= rows.length) return;
      rows[next].click();
      rows[next].scrollIntoView?.({ block: 'nearest' });
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, []);

  const currentRows = GROUP_ORDER.flatMap((key) => groupedSessions[key]);
  const searching = searchQuery.trim() !== '';
  const searchesAll = searching && searchAll;
  useEffect(() => {
    if (!searching) setSearchAll(false);
  }, [searching]);
  const openChat = currentRows.find((session) => session.id === currentSessionId) ?? null;

  // The chat on screen has its row wherever it sits in the history: when it lies past
  // the loaded pages (a restored window, a link), the list walks on until it is found.
  // A page that brought nothing (a failed request) is not asked for again.
  const openChatMissing = currentSessionId !== null && openChat === null;
  const walkedRef = useRef<string | null>(null);
  const walkStep = `${currentSessionId}:${currentRows.length}`;
  useEffect(() => {
    if (!openChatMissing || !hasMoreSessions || isLoading || walkedRef.current === walkStep) return;
    walkedRef.current = walkStep;
    void loadMoreSessions();
  }, [openChatMissing, hasMoreSessions, isLoading, walkStep, loadMoreSessions]);

  // The chat on screen is read: when it opens, when news arrives while it is open
  // and when the window leaves it, so what it wrote just before that is not news.
  const openChatUpdated = openChat?.updatedAt?.getTime();
  const { markSeen } = marks;
  useEffect(() => {
    if (currentSessionId) markSeen(currentSessionId);
  }, [currentSessionId, openChatUpdated, markSeen]);
  useEffect(() => {
    if (!currentSessionId) return;
    return () => markSeen(currentSessionId);
  }, [currentSessionId, markSeen]);

  // Directories are merged when a row sits somewhere other than the anchor, the
  // same test the session dropdown uses to decide a row needs its origin line.
  const isMerged = currentRows.some((s) => s.sessionDir && s.sessionDir !== rootDir);

  // Chat mode lists the chats without a project and nothing else; Code mode leaves that place out.
  const ofMode = environments.filter((environment) => (chatMode ? isCurrent(environment) : !isChatPlace(environment)));
  // While searching, an environment stays when it answers by name or is open (its
  // chats are filtered); this window's environment always stays, with its own list
  // and the search inside its conversations.
  const listed = searching
    ? ofMode.filter((environment) => (
        isCurrent(environment) || expanded.has(environment.key) || environmentMatches(environment, searchQuery)
      ))
    : showAllEnvironments || ofMode.length <= ENVIRONMENTS_SHOWN
      ? ofMode
      : ofMode.filter((environment, index) => index < ENVIRONMENTS_SHOWN || isCurrent(environment));
  const nameHints = environmentNameHints(searchesAll ? environments : listed);
  // The rail searches this window's environment and the open ones; the rest are one press away.
  const offersAll = searching && !searchesAll && environments.some((environment) => !isCurrent(environment));
  const focusSearch = () => searchRef.current?.focus();
  const searchAllProjects = () => {
    setSearchAll(true);
    focusSearch();
  };
  const isOpen = (environment: Environment) => expanded.has(environment.key) || (searching && isCurrent(environment));

  const toggle = (key: string) => setExpanded((previous) => {
    const next = new Set(previous);
    if (!next.delete(key)) next.add(key);
    return next;
  });

  const defaultTabStop = currentEnvironment && openChat
    ? currentSessionId
    : (currentKey ?? listed[0]?.key ?? null);
  const tabStopId = rovingId ?? defaultTabStop;
  // The row that held the stop can leave the list (filtered, deleted, its environment closed).
  useEffect(() => {
    if (rovingId && !listRef.current?.querySelector('[data-rail-session][tabindex="0"],[data-rail-environment][tabindex="0"]')) {
      setRovingId(null);
    }
  }, [rovingId, expanded, currentRows, listed]);

  const firstChat = () => listRef.current?.querySelector<HTMLElement>('[data-rail-session]')
    ?? listRef.current?.querySelector<HTMLElement>('[data-rail-match]');
  const handleSearchKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Escape') {
      // The first Escape empties the field, the next leaves it.
      if (searchQuery) {
        e.preventDefault();
        setSearchQuery('');
      } else {
        e.currentTarget.blur();
      }
    } else if (e.key === 'ArrowDown') {
      const first = firstChat() ?? listRef.current?.querySelector<HTMLElement>('[data-rail-environment]');
      if (first) {
        e.preventDefault();
        first.focus();
      }
    } else if (e.key === 'Enter' && searching) {
      const first = firstChat();
      if (first) {
        e.preventDefault();
        first.click();
      } else if (offersAll) {
        searchAllProjects();
      }
    }
  };

  const agentLabelOf = (session: SessionMetaDto) => otherAgentLabel(session, settings.harness);
  const openChatStatus: RailSessionStatus = waiting ? 'waiting' : isStreaming ? 'running' : null;
  const statusOf = (sessionId: string): RailSessionStatus => {
    if (sessionId === currentSessionId && openChatStatus) return openChatStatus;
    return running.get(sessionId)?.status ?? null;
  };

  // What the chats of each environment are doing, so a closed one still tells.
  const mapping = workspaces?.sessions;

  // "Your turn": the next chat that waits for the user, wherever it lives, from the header's button
  // and from its key on every page. The terminal panel's shell keeps its keys.
  const openNextWaiting = () => {
    const id = nextWaiting(running, onChatRoute ? currentSessionId : null);
    const session = id === null ? undefined : running.get(id);
    if (id === null || !session) return;
    const { workingDir: dir } = session;
    const home = environmentOfChat(environments, { workingDir: dir, workspaceId: mapping?.[id] }, includeNested);
    navigate(home ? environmentChatHref(home, id, dir) : withWorkingDir(sessionToPath(id), dir));
    closeIfDrawer();
  };
  const openNextWaitingRef = useRef(openNextWaiting);
  openNextWaitingRef.current = openNextWaiting;
  useEffect(() => {
    const open = () => openNextWaitingRef.current();
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (!shortcutMatches('next-waiting', e) || isTerminalTarget(e.target)) return;
      e.preventDefault();
      e.stopPropagation();
      letGoOfField();
      open();
    };
    window.addEventListener(NEXT_WAITING_EVENT, open);
    window.addEventListener('keydown', onKey, true);
    return () => {
      window.removeEventListener(NEXT_WAITING_EVENT, open);
      window.removeEventListener('keydown', onKey, true);
    };
  }, []);
  const activityByKey = useMemo(() => {
    const activity = new Map<string, Exclude<RailSessionStatus, null>>();
    const note = (key: string, status: Exclude<RailSessionStatus, null>) => {
      if (status === 'waiting' || !activity.has(key)) activity.set(key, status);
    };
    for (const [sessionId, session] of running) {
      const home = environmentOfChat(environments, { workingDir: session.workingDir, workspaceId: mapping?.[sessionId] }, includeNested);
      if (home) note(home.key, session.status);
    }
    if (currentKey && openChatStatus) note(currentKey, openChatStatus);
    return activity;
  }, [running, mapping, environments, includeNested, currentKey, openChatStatus]);

  const menuItemsOf = (environment: Environment) => (startRename: () => void): RailMenuEntry[] => {
    const { workspace } = environment;
    const canHoldFolders = workspacesReady;
    return [
      { id: 'new-chat', label: t('rail.newChat'), onSelect: () => newChatIn(environment) },
      { id: 'rename', label: t('rail.rename'), onSelect: startRename },
      ...(canHoldFolders
        ? [{ id: 'add-folder', label: t('rail.addFolder'), onSelect: () => { void actions.addFolder(environment); } }]
        : []),
      ...(workspace && canHoldFolders
        ? [{ id: 'folders', label: t('rail.manageFolders'), onSelect: () => workspaces.openEditDialog(workspace.id) }]
        : []),
      {
        id: 'copy-path',
        label: t('rail.copyPath'),
        onSelect: () => {
          void navigator.clipboard?.writeText([environment.mainProject, ...environment.linkedProjects].join('\n'));
        },
      },
      ...(workspace
        ? []
        : [{
            id: 'nested',
            label: t('rail.nestedChats'),
            meta: includeNested ? '✓' : undefined,
            onSelect: () => { void updateSettingWithScope(SettingKey.INCLUDE_NESTED_SESSIONS, !includeNested, 'global'); },
          }]),
      { id: 'archived', label: t('rail.archivedChats'), onSelect: () => setArchiveFor(environment) },
      { id: 'separator', separator: true },
      { id: 'remove', label: t('rail.removeFromList'), danger: true, onSelect: () => { void actions.remove(environment); } },
    ];
  };

  // The same button closes the menu it opened.
  const openAddMenu = () => {
    if (addMenu) {
      setAddMenu(null);
      return;
    }
    const box = addRef.current?.getBoundingClientRect();
    setAddMenu({ x: box?.left ?? 0, y: box?.bottom ?? 0 });
  };
  const openViewMenu = () => {
    if (viewMenu) {
      setViewMenu(null);
      return;
    }
    const box = viewRef.current?.getBoundingClientRect();
    // The button is at the inline end of its row: the menu hangs back over the row, whichever way
    // the page reads.
    const rtl = !!viewRef.current && getComputedStyle(viewRef.current).direction === 'rtl';
    setViewMenu({ x: (rtl ? box?.left : box?.right) ?? 0, y: box?.bottom ?? 0, rtl });
  };
  const sortItem = (sort: RailSort, label: string): RailMenuEntry => ({
    id: `sort-${sort}`, label, checked: view.sort === sort, onSelect: () => changeView({ sort }),
  });
  const agentItem = (agent: RailAgentFilter, label: string): RailMenuEntry => ({
    id: `agent-${agent}`, label, checked: view.agent === agent, onSelect: () => changeView({ agent }),
  });
  const viewMenuItems: RailMenuEntry[] = [
    { id: 'sort-caption', caption: t('rail.sortCaption') },
    sortItem('activity', t('rail.sortActivity')),
    sortItem('created', t('rail.sortCreated')),
    sortItem('title', t('rail.sortTitle')),
    { id: 'view-separator', separator: true },
    { id: 'show-caption', caption: t('rail.showCaption') },
    agentItem('all', t('rail.viewAllAgents')),
    agentItem('native', t('rail.viewNative')),
    agentItem('other', t('rail.viewOther')),
    ...(currentEnvironment
      ? [
          { id: 'archived-separator', separator: true as const },
          { id: 'archived', label: t('rail.archivedChats'), onSelect: () => setArchiveFor(currentEnvironment) },
        ]
      : []),
  ];
  const addMenuItems: RailMenuEntry[] = [
    { id: 'folderless-chat', label: tc('chatWithoutFolder'), onSelect: () => { void actions.openChat(); } },
    { id: 'open-folder', label: t('rail.openFolder'), onSelect: () => { void actions.openFolder(); } },
    ...(workspacesReady
      ? [{ id: 'several-folders', label: t('rail.newMultiFolder'), onSelect: () => workspaces.openCreateDialog(null) }]
      : []),
  ];

  const drawer = narrow && railVisible;
  // "New chat" is current only on the new-chat route of a project: a session,
  // settings, the project selector and the diff window are not a new chat.
  const onNewChatRoute = !settingsMode
    && here === Route.NEW_SESSION
    && workingDirectory !== null
    && currentSessionId === null;
  // The title filter stays instant. Inside the current environment, or in every one, the same query
  // also finds text in conversations, shown separately and never duplicating a chat the title already matched.
  const titleSessionIds = useMemo(
    () => new Set(filteredSessions.map((session) => session.id)),
    [filteredSessions],
  );
  const content = useRailContentSearch({
    query: searchQuery,
    // A search of every project needs no project of its own, but the request names one.
    workingDir: workingDirectory ?? (searchesAll ? environments[0]?.mainProject ?? null : null),
    allProjects: searchesAll,
    enabled: !settingsMode,
  });
  const homeOfMatch = (match: ConversationSearchResult) => (
    environmentOfChat(environments, { workingDir: match.workingDir, workspaceId: mapping?.[match.sessionId] }, includeNested)
  );
  // The search reads a folder, and several environments can have the same main folder: a chat of
  // another one is not said to be in this one.
  const isOfAnotherEnvironment = (match: ConversationSearchResult) => {
    const home = homeOfMatch(match);
    return !!home && !!currentEnvironment && home.key !== currentEnvironment.key
      && isSameWorkingDir(home.mainProject, currentEnvironment.mainProject);
  };
  const contentMatches = content.results.filter((result) => (
    !titleSessionIds.has(result.sessionId) && (searchesAll || !isOfAnotherEnvironment(result))
  ));
  const contentSearching = content.status === 'searching';
  const hasCurrentRows = currentRows.length > 0;
  const homeOfPin = (place: PinPlace) => (
    environmentOfChat(environments, { workingDir: place.workingDir, workspaceId: place.workspace }, includeNested)
  );
  /** A pinned chat's place as the rail names it; a chat without a project has none to name. */
  const nameOfPlace = (place: PinPlace) => (isChatFolder(place.workingDir, place.workspace)
    ? undefined
    : homeOfPin(place)?.name ?? workingDirName(place.workingDir));
  /** Whether the list of a pinned chat's place shows every chat, as `searchedChats` and `otherChatList` have it. */
  const foundPlace = (place: PinPlace) => {
    const home = homeOfPin(place);
    return home !== undefined && (searchesAll || !isCurrent(home)) && environmentIsNamed(home, searchQuery);
  };
  const pinnedIds = new Set(searching ? pinnedRows(marks, searchQuery, searchesAll ? undefined : pinShows, foundPlace).map(({ id }) => id) : []);
  /** Opens the chat at the message that says the words. */
  const openMatch = (match: ConversationSearchResult) => {
    const { sessionId, messageUuid, workingDir } = match;
    const home = homeOfMatch(match);
    if (home && isCurrent(home)) {
      // Not by its row: a delegated task's chat has none.
      navigateToSession(sessionId, loadedSessions.find(({ id }) => id === sessionId)?.sessionDir ?? workingDir, { messageUuid });
    } else {
      requestMessageNavigation({ sessionId, messageUuid });
      // A folder the user took off the list still has its chats.
      navigate(home ? environmentChatHref(home, sessionId, workingDir) : withWorkingDir(sessionToPath(sessionId), workingDir));
    }
    closeIfDrawer();
  };

  const currentEmptyText = isLoading
    ? tc('sessionList.loadingSessions')
    : sessionsServiceError
      ? null
      : searching
        ? contentSearching
          // With a chat listed, the section under it says that the search still reads.
          ? hasCurrentRows ? null : t('rail.searching')
          : contentMatches.length > 0 || content.more !== 'none' || currentRows.some(({ id }) => pinnedIds.has(id))
            ? null
            : t('rail.noMatches', { name: currentEnvironment?.name })
        : t(sessionsFailed ? 'rail.chatsFailed' : 'rail.noChats');

  // The chats of this window's environment: the whole list while it is open, the open
  // chat alone while it is closed.
  const currentWorkspaceId = workingDir?.workspaceId ?? null;
  const currentPlaceOf = useCallback((session: SessionMetaDto): PinPlace | null => {
    // Of a chat of the place this window has just left, its new place says nothing.
    return sessionsOfLastPlace ? null : pinPlace(session.sessionDir ?? workingDirectory, session.title, currentWorkspaceId);
  }, [workingDirectory, currentWorkspaceId, sessionsOfLastPlace]);
  const currentChatList = (
    sessions: readonly SessionMetaDto[],
    limit: number | undefined,
    hasMore: boolean,
    over?: Partial<ComponentProps<typeof RailChatList>>,
  ) => (
    <RailChatList
      sessions={sessions}
      limit={limit}
      onLimitChange={setCurrentLimit}
      hasMore={hasMore}
      onLoadMore={loadMoreSessions}
      currentSessionId={currentSessionId}
      tabStopId={tabStopId}
      statusOf={statusOf}
      originLabelOf={isMerged ? (session) => getSessionOriginLabel(session.sessionDir, rootDir) : undefined}
      agentLabelOf={agentLabelOf}
      onFocusRow={setRovingId}
      onSelect={(session) => handleSelect(session.id)}
      onOpenInNewWindow={(session) => openInNewWindow(session.id, session.sessionDir)}
      onRename={(session, title) => { void renameSession(session.id, title); }}
      onDelete={(session) => { void handleDeleteSession(session.id); }}
      marks={marks}
      view={view}
      searching={searching}
      placeOf={currentPlaceOf}
      empty={currentEmptyText}
      children={{
        workingDirOf: (session) => session.sessionDir ?? workingDirectory,
        parentOfOpenChat,
        onOpen: openChild,
      }}
      {...over}
    />
  );
  const otherChatList = (environment: Environment, over?: Partial<ComponentProps<typeof OtherEnvironmentChats>>) => (
    <OtherEnvironmentChats
      environment={environment}
      query={searchQuery}
      found={environmentIsNamed(environment, searchQuery)}
      includeNested={includeNested}
      statusOf={statusOf}
      agentLabelOf={agentLabelOf}
      rovingId={tabStopId}
      onFocusRow={setRovingId}
      onNavigate={closeIfDrawer}
      marks={marks}
      view={view}
      {...over}
    />
  );
  /** One project's chats in a search of every project, under its name. */
  const searchedChats = (environment: Environment, { onListed, firstId }: SearchedList) => {
    const frame = (chats: ReactNode) => (
      <RailEnvironmentMatches environment={environment} current={isCurrent(environment)} nameHint={nameHints.get(environment.key)}>
        {chats}
      </RailEnvironmentMatches>
    );
    if (!isCurrent(environment)) return otherChatList(environment, { frame, rovingId: rovingId ?? firstId, onListed });
    const own = environmentIsNamed(environment, searchQuery) ? loadedSessions : currentRows;
    return currentChatList(own, own.length, false, { frame, empty: null, tabStopId: rovingId ?? firstId, onListed: isLoading ? undefined : onListed });
  };

  // The primary action's row: 36px, written out whole so two heights never share one element.
  const newChatClass = 'flex h-[36px] w-full items-center gap-2.5 rounded-[8px] px-2.5 text-start text-title font-medium text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus';

  return (
    <nav
      id={railId}
      aria-label={settingsMode ? ts('layout.title') : t('rail.label')}
      hidden={!railVisible}
      // A drawer is a modal over the conversation (AppShell traps focus in it and
      // makes the rest inert); docked, it is just the navigation landmark.
      role={drawer ? 'dialog' : undefined}
      aria-modal={drawer ? true : undefined}
      tabIndex={drawer ? -1 : undefined}
      style={{ width }}
      className={[
        // z-[35]: above the chat header (z-30) so a menu of the rail is not cut
        // off by it, below the chat's own panels and dialogs (z-40+).
        'z-[35] shrink-0 flex-col focus:outline-none gap-1.5 border-e border-border-subtle bg-surface-sunken px-3 pb-3 pt-0 text-title text-text-primary',
        railVisible ? 'flex' : 'hidden',
        narrow ? 'fixed inset-y-0 start-0 max-w-[calc(100vw-48px)] shadow-token-lg' : 'relative',
      ].join(' ')}
    >
      <div data-window-drag className="flex h-[44px] shrink-0 items-center gap-2 ps-0.5">
        <RailToggleButton />
        <span className="workbench-rail-brand flex min-w-0 items-center gap-2 text-title font-semibold">
          <WorkbenchMark />
          <span className="truncate">{APP_NAME}</span>
        </span>
      </div>

      {/* Everything chat-specific, in one wrapper: `hidden` hides the whole block
          while settings use this rail, `contents` lets its children be the rail's
          own flex items otherwise. The wrapper stays mounted, so the list, its
          scroll position and a streaming chat survive a visit to settings. It is
          a display class on the wrapper only — never `hidden` beside `flex`/`contents`. */}
      <div data-testid="rail-chat" className={settingsMode ? 'hidden' : 'contents'}>

      <div className="flex shrink-0 flex-col gap-0.5">
        <RailModeSwitch chatMode={chatMode} onChat={goChat} onCode={goCode} />
        <button
          type="button"
          onClick={handleNewChat}
          aria-current={onNewChatRoute ? 'page' : undefined}
          className={`group/new ${newChatClass} disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:bg-transparent ${onNewChatRoute ? 'bg-surface-pressed hover:bg-surface-pressed' : ''}`}
        >
          <span aria-hidden="true" className="grid h-[24px] w-[24px] shrink-0 place-items-center rounded-full bg-accent-primary-subtle text-accent-primary-hover">
            <PlusIcon width={14} height={14} strokeWidth={2} />
          </span>
          <span className="min-w-0 flex-1 truncate">{t('rail.newChat')}</span>
          {newChatHint && (
            <kbd aria-hidden="true" className="shrink-0 font-mono text-caption text-text-tertiary opacity-0 group-hover/new:opacity-100">
              {newChatHint}
            </kbd>
          )}
        </button>

        {/* The pages that belong to no chat, a row each under New chat: the tasks
            that run on a timer, the Jira board, the mail and the Teams area, which opens on
            its Agents tab and whose row stays current on every tab and in its editors.
            Each opens in this window and keeps its project in the query. */}
        {[
          { id: 'scheduled-tasks', route: Route.SCHEDULED_TASKS, label: t('rail.scheduledTasks'), Icon: ClockIcon, current: here === Route.SCHEDULED_TASKS, unread: 0 },
          { id: 'board', route: Route.BOARD, label: t('rail.board'), Icon: ViewColumnsIcon, current: here === Route.BOARD, unread: 0 },
          ...(mail?.supported ? [{ id: 'mail', route: Route.MAIL, label: t('rail.mail'), Icon: EnvelopeIcon, current: here === Route.MAIL, unread: mail.waiting }] : []),
          { id: 'teams', route: Route.AGENTS, label: t('rail.teams'), Icon: UserGroupIcon, current: isTeamsRoute(here), unread: 0 },
          { id: 'office', route: Route.OFFICE, label: t('office:rail'), Icon: BuildingOffice2Icon, current: here === Route.OFFICE, unread: officeUnread },
        ].map(({ id, route, label, Icon, current, unread }) => (
          <button
            key={id}
            type="button"
            data-rail-page={id}
            onClick={() => { navigate(withWorkingDir(routeToPath(route))); closeIfDrawer(); }}
            aria-current={current ? 'page' : undefined}
            className={`flex h-[32px] w-full items-center gap-2.5 rounded-[8px] px-2.5 text-start text-body text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus ${current ? 'bg-surface-pressed text-text-primary' : ''}`}
          >
            <span aria-hidden="true" className="grid w-[24px] shrink-0 place-items-center">
              <Icon width={16} height={16} />
            </span>
            <span className="min-w-0 flex-1 truncate">{label}</span>
            {id === 'office' && officeMentions > 0 ? (
              <span data-rail-mentions className="shrink-0 rounded-full bg-state-error-fg px-[7px] text-caption font-semibold leading-[18px] tabular-nums text-text-inverse">
                <span aria-hidden="true">{mentionLabel(officeMentions)}</span>
                <span className="sr-only">{t('office:railMentions', { count: officeMentions })}</span>
              </span>
            ) : unread > 0 && (
              <span data-rail-unread className="shrink-0 rounded-full bg-accent-primary-subtle px-[7px] text-caption font-semibold leading-[18px] tabular-nums text-accent-primary-hover">
                <span aria-hidden="true">{unreadLabel(unread)}</span>
                <span className="sr-only">{t(id === 'mail' ? 'mail:railWaiting' : 'office:railUnread', { count: unread })}</span>
              </span>
            )}
          </button>
        ))}

        {/* Not a page but a small window over every program, where the user talks and the app works.
            It is a row like theirs, so it has their mark: the Ledger look styles the rows by it. */}
        {hasVoiceControl() && (
          <button
            type="button"
            data-rail-page="voice-control"
            onClick={() => { openVoiceControl(); closeIfDrawer(); }}
            title={t('voice:settings.about')}
            className="flex h-[32px] w-full items-center gap-2.5 rounded-[8px] px-2.5 text-start text-body text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
          >
            <span aria-hidden="true" className="grid w-[24px] shrink-0 place-items-center">
              <MicrophoneIcon width={16} height={16} />
            </span>
            <span className="min-w-0 flex-1 truncate">{t('voice:rail')}</span>
          </button>
        )}

        <div className="group/search flex h-[32px] items-center gap-2.5 rounded-[8px] px-2.5 text-text-secondary hover:bg-surface-hover focus-within:bg-surface-raised focus-within:shadow-token-sm">
          {/* A label holds one control; the view button sits beside it, not inside. */}
          <label className="flex h-full min-w-0 flex-1 items-center gap-2.5">
          <span aria-hidden="true" className="grid w-[24px] shrink-0 place-items-center">
            <MagnifyingGlassIcon width={16} height={16} />
          </span>
          <input
            ref={searchRef}
            type="text"
            role="searchbox"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            onKeyDown={handleSearchKeyDown}
            placeholder={tc('sessionList.searchPlaceholder')}
            aria-label={tc('sessionList.searchPlaceholder')}
            aria-keyshortcuts={shortcutAria('search-chats')}
            className="min-w-0 flex-1 bg-transparent text-title text-text-primary outline-none placeholder:text-text-secondary"
          />
          <kbd aria-hidden="true" className="shrink-0 font-mono text-caption text-text-tertiary opacity-0 group-hover/search:opacity-100 group-focus-within/search:opacity-100">
            {searchHint}
          </kbd>
          </label>
          <button
            ref={viewRef}
            type="button"
            onClick={(event) => { event.preventDefault(); openViewMenu(); }}
            aria-haspopup="menu"
            aria-expanded={viewMenu !== null}
            aria-label={t('rail.viewMenu')}
            title={t('rail.viewMenu')}
            data-rail-view-button
            className="relative -me-1.5 grid h-[26px] w-[26px] shrink-0 place-items-center rounded-[6px] text-text-tertiary hover:bg-surface-pressed hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
          >
            <AdjustmentsHorizontalIcon width={16} height={16} aria-hidden="true" />
            {isCustomRailView(view) && (
              <span data-rail-view-dot aria-hidden="true" className="absolute end-[3px] top-[3px] h-[6px] w-[6px] rounded-full bg-accent-primary" />
            )}
          </button>
        </div>
      </div>

      <div
        ref={listRef}
        onKeyDown={handleListKeyDown}
        className="shell-rail-list -mx-1 flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto px-1"
      >
        <RailPinnedChats
          marks={marks}
          query={searchQuery}
          shows={searchesAll ? undefined : pinShows}
          found={foundPlace}
          known={loadedSessions}
          currentSessionId={currentSessionId}
          tabStopId={tabStopId}
          statusOf={statusOf}
          agentLabelOf={agentLabelOf}
          nameOf={nameOfPlace}
          onFocusRow={setRovingId}
          childChats={{ parentOfOpenChat, onOpen: openChild }}
          onOpenChatDeleted={resetToNewSession}
          onNavigate={closeIfDrawer}
        />
        <div className="mt-2 flex h-[32px] shrink-0 items-center justify-between ps-2.5 pe-1">
          <h2 className="text-label font-medium text-text-tertiary">{chatMode ? t('rail.chats') : t('rail.environments')}</h2>
          {!chatMode && ofMode.length > 0 && (
            // The Ledger view draws this row's buttons as small squares; this one is words.
            <button type="button" className="ms-auto !w-auto truncate rounded px-1.5 py-1 text-xs text-text-link hover:bg-surface-hover" onClick={() => { void actions.openFolder(); }}>
              {t('rail.openFolder')}
            </button>
          )}
          <button
            ref={addRef}
            type="button"
            onClick={openAddMenu}
            aria-haspopup="menu"
            aria-expanded={addMenu !== null}
            aria-label={t('rail.addEnvironment')}
            title={t('rail.addEnvironment')}
            className="grid h-[26px] w-[26px] place-items-center rounded-[6px] text-text-tertiary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
          >
            <PlusIcon width={16} height={16} aria-hidden="true" />
          </button>
        </div>
        {/* A filter that hides chats says so where they are missing. Its button leaves with it, so the
            keyboard goes to the button the filter is set with. */}
        {view.agent !== 'all' && (
          <p data-rail-filter className="flex shrink-0 items-baseline justify-between gap-2 ps-2.5 pe-1 pb-1 text-label text-text-secondary">
            <span className="min-w-0">{t(view.agent === 'native' ? 'rail.onlyNative' : 'rail.onlyOther')}</span>
            <button
              type="button"
              onClick={() => { changeView({ agent: 'all' }); viewRef.current?.focus(); }}
              className="shrink-0 rounded px-1.5 py-0.5 text-text-link hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
            >
              {t('rail.showAllAgents')}
            </button>
          </p>
        )}

        {ofMode.length === 0 && !projectsLoading && (
          <div className="flex flex-col items-start gap-1 px-2.5 py-1.5 text-body text-text-tertiary">
            <p>{t('rail.noEnvironments')}</p>
            <button
              type="button"
              onClick={() => { void actions.openFolder(); }}
              className="rounded-md text-text-secondary underline-offset-2 hover:text-text-primary hover:underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
            >
              {t('rail.openFolder')}
            </button>
          </div>
        )}

        {searchesAll ? (
          <RailSearchAll
            environments={environments}
            renderChats={searchedChats}
            pinnedIds={pinnedIds}
            matches={contentMatches}
            reading={contentSearching}
            more={content.more}
            onMore={content.showMore}
            projectOf={(match) => homeOfMatch(match)?.name ?? workingDirName(match.workingDir)}
            onOpenMatch={openMatch}
            onLost={focusSearch}
          />
        ) : listed.map((environment) => (
          <RailEnvironment
            key={environment.key}
            environment={environment}
            current={isCurrent(environment)}
            expanded={isOpen(environment)}
            activity={activityByKey.get(environment.key) ?? null}
            tabStop={tabStopId === environment.key}
            onFocusRow={() => setRovingId(environment.key)}
            onToggle={() => toggle(environment.key)}
            onNewChat={() => newChatIn(environment)}
            onRename={(name) => { void actions.rename(environment, name); }}
            menuItems={menuItemsOf(environment)}
            pinned={isCurrent(environment) && openChat ? currentChatList([openChat], 1, false, { empty: null }) : undefined}
            nameHint={nameHints.get(environment.key)}
          >
            {isCurrent(environment) ? (
              <>
                {currentChatList(currentRows, searching ? currentRows.length : currentLimit, hasMoreSessions)}
                {searching && !settingsMode && (contentMatches.length > 0 || content.more !== 'none' || (contentSearching && hasCurrentRows)) && (
                  <RailTextMatches matches={contentMatches} reading={contentSearching && hasCurrentRows} more={content.more} onMore={content.showMore} onOpen={openMatch} onLost={focusSearch} />
                )}
              </>
            ) : otherChatList(environment)}
          </RailEnvironment>
        ))}

        {offersAll && (
          <button
            type="button"
            data-rail-search-all
            onClick={searchAllProjects}
            className="mt-1 flex h-[32px] shrink-0 items-center gap-2 rounded-[8px] px-2.5 text-start text-body text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
          >
            <MagnifyingGlassIcon width={14} height={14} aria-hidden="true" className="shrink-0" />
            <span className="truncate">{t('rail.searchAllProjects')}</span>
          </button>
        )}

        {!searching && !showAllEnvironments && ofMode.length > listed.length && (
          <button
            type="button"
            onClick={() => setShowAllEnvironments(true)}
            className="mt-0.5 flex h-[30px] shrink-0 items-center rounded-[8px] px-2.5 text-start text-body text-text-tertiary hover:bg-surface-hover hover:text-text-secondary focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
          >
            {t('rail.showAll', { count: ofMode.length })}
          </button>
        )}
      </div>
      </div>

      {settingsMode && (
        <div id={SETTINGS_NAV_HOST_ID} className="flex min-h-0 flex-1 flex-col gap-3.5" />
      )}

      {/* The Office page has the song in its own side panel. */}
      {here !== Route.OFFICE && (
        <RailMusic onOpenOffice={() => { navigate(withWorkingDir(routeToPath(Route.OFFICE))); closeIfDrawer(); }} />
      )}
      <RailUpdateCard onNavigate={closeIfDrawer} />
      <RailUserMenu userName={userName} homeDir={homeDir} onNavigate={closeIfDrawer} />
      {!narrow && (
        <div
          role="separator"
          aria-orientation="vertical"
          aria-label={t('rail.resize')}
          aria-valuenow={width}
          aria-valuemin={RAIL_MIN_PX}
          aria-valuemax={RAIL_MAX_PX}
          tabIndex={0}
          title={t('rail.resize')}
          onPointerDown={onResizePointerDown}
          onPointerMove={onResizePointerMove}
          onPointerUp={onResizePointerUp}
          onPointerCancel={onResizePointerUp}
          onDoubleClick={() => { setWidth(RAIL_WIDTH_PX); persistRailWidth(RAIL_WIDTH_PX); }}
          onKeyDown={onResizeKeyDown}
          className="absolute inset-y-0 end-[-3px] z-10 w-[6px] cursor-col-resize touch-none hover:bg-border-focus/30 focus-visible:bg-border-focus/40 focus-visible:outline-none"
        />
      )}
      {addMenu && (
        <RailMenu
          x={addMenu.x}
          y={addMenu.y}
          label={t('rail.addEnvironment')}
          items={addMenuItems}
          trigger={addRef}
          onClose={() => setAddMenu(null)}
        />
      )}
      {viewMenu && (
        <RailMenu
          x={viewMenu.x}
          y={viewMenu.y}
          label={t('rail.viewMenu')}
          items={viewMenuItems}
          trigger={viewRef}
          align={viewMenu.rtl ? 'start' : 'end'}
          onClose={() => setViewMenu(null)}
        />
      )}
      {archiveFor && (
        <ArchivedChatsDialog
          environment={archiveFor}
          includeNested={includeNested}
          marks={marks}
          agentLabelOf={agentLabelOf}
          openSessionId={currentSessionId}
          onOpenChatDeleted={resetToNewSession}
          onNavigate={closeIfDrawer}
          onClose={() => setArchiveFor(null)}
        />
      )}
      {confirmDialog}
      {actions.confirmDialog}
      {childDialog && <ChildChatDialog row={childDialog} onClose={() => setChildDialog(null)} />}
    </nav>
  );
}

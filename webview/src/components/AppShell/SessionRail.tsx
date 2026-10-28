import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { Link } from 'react-router-dom';
import { MagnifyingGlassIcon } from '@heroicons/react/24/outline';
import { WorkingDirDropdown } from '@/pages/ChatPage/SessionHeader/WorkingDirDropdown';
import { GROUP_ORDER, getSessionOriginLabel } from '@/components/SessionList/utils';
import { useSessionList } from '@/components/SessionList/useSessionList';
import { OPEN_SESSION_DROPDOWN_EVENT } from '@/commandPalette/sections/context/items';
import { useSessionContext } from '@/contexts/SessionContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useWorkspacesOrNull } from '@/contexts/WorkspacesContext';
import { WorkspaceGlyph } from '@/components/Workspaces/WorkspaceGlyph';
import { workspaceHref } from '@/workspaces/links';
import { displayNameOf } from '@/hooks/useProjectsList';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { getAdapter } from '@/adapters';
import { APP_NAME } from '@/config/app';
import { abbreviateHomeDir, isSameWorkingDir, workingDirName } from '@/shared';
import { useTranslation } from '@/i18n';
import { useAppShell, useSessionActivity } from './AppShellContext';
import { RailSessionRow, type RailSessionStatus } from './RailSessionRow';
import { RailToggleButton } from './RailToggleButton';
import { RailUserMenu } from './RailUserMenu';
import { OdakMark } from './OdakMark';
import {
  NEW_CHAT_EVENT,
  RAIL_WIDTH_PX,
  newChatShortcutHint,
  searchShortcutLabel,
  type NewChatEventDetail,
} from './railState';
import { projectBadgeSoftStyle, projectInitials } from '@/pages/ProjectSelectorPage/projectBadge';

/** Projects listed under "Other projects": the few touched last, not the whole picker. */
const OTHER_PROJECTS_SHOWN = 5;

/** How close to the bottom, in pixels, counts as "about to run out" of loaded sessions. */
const LOAD_MORE_THRESHOLD_PX = 200;

/**
 * The left rail of the app shell (board 2A, 248px).
 *
 * It reuses what the session dropdown and the project selector already run: the
 * dropdown's list hook (grouping, rename, delete, paging), the session context's
 * `switchSession` for a click, the working-directory dropdown as the project
 * switcher, and the selector page's project list for "Other projects" (the
 * user's name for the menu at the foot rides along with it). It adds no request
 * of its own beyond that project list, which waits until the rail has been on
 * screen.
 */
export function SessionRail() {
  const { t } = useTranslation('shell');
  const { t: tc } = useTranslation('common');
  const { t: tw } = useTranslation('workspaces');
  const shell = useAppShell();
  const { railVisible, narrow, hideRail, showRail, railId, projects: projectsList } = shell;
  const { projects, homeDir, userName, projectMeta } = projectsList;
  const {
    switchSession, resetToNewSession, isLoading, currentSessionId, sessionsServiceError,
  } = useSessionContext();
  const {
    groupedSessions, handleDeleteSession, renameSession, confirmDialog, loadMoreSessions, hasMoreSessions,
    searchQuery, setSearchQuery,
  } = useSessionList();
  const { isStreaming } = useChatStreamContext();
  const { waiting } = useSessionActivity();
  const workingDir = useWorkingDirOrNull();
  const workingDirectory = workingDir?.workingDirectory ?? null;
  const rootDir = workingDir?.rootDir ?? null;
  // Workspaces exist only where the backend knows them; without any, the rail is the project's.
  const workspaces = useWorkspacesOrNull();
  const windowWorkspace = workspaces?.windowWorkspace ?? null;
  const listedWorkspaces = workspaces?.status === 'ready' ? workspaces.visible : [];

  const listRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  // The row that is the list's one Tab stop (roving tabindex); null until the
  // keyboard has moved, when it is the current chat or else the first row.
  const [rovingId, setRovingId] = useState<string | null>(null);

  // Directories are merged when a row sits somewhere other than the anchor, the
  // same test the session dropdown uses to decide a row needs its origin line.
  const isMerged = useMemo(
    () => GROUP_ORDER.flatMap((key) => groupedSessions[key]).some((s) => s.sessionDir && s.sessionDir !== rootDir),
    [groupedSessions, rootDir],
  );

  const requestMoreIfNeeded = useCallback(() => {
    const el = listRef.current;
    if (!el || !hasMoreSessions || el.clientHeight === 0) return;
    if (el.scrollHeight - el.scrollTop - el.clientHeight <= LOAD_MORE_THRESHOLD_PX) loadMoreSessions();
  }, [hasMoreSessions, loadMoreSessions]);

  // After every render that changes the rows: a short first page leaves nothing
  // to scroll, and the rest of the list would be unreachable.
  useEffect(() => {
    requestMoreIfNeeded();
  }, [groupedSessions, requestMoreIfNeeded, railVisible]);

  // `/resume` and Ctrl+K used to open the dropdown in the header, whose search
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
    searchRef.current?.focus();
    searchRef.current?.select();
    setFocusRequested(false);
  }, [focusRequested, railVisible]);

  const closeIfDrawer = () => { if (narrow) hideRail(); };
  // Read once: the runtime does not change under a mounted rail, and detecting it is not free.
  const newChatHint = useMemo(newChatShortcutHint, []);

  const handleSelect = (sessionId: string) => {
    switchSession(sessionId);
    closeIfDrawer();
  };
  const openInNewWindow = (sessionId: string) => {
    getAdapter().openSession(sessionId).catch((error) => {
      console.error('[SessionRail] Failed to open session in a new window:', error);
    });
  };
  const handleNewChat = () => {
    resetToNewSession();
    closeIfDrawer();
  };

  // Ctrl/Cmd+N: the same as the row. Answered only when a project is open, so
  // the binding can fall back to a window of its own when this rail cannot.
  const newChatRef = useRef(handleNewChat);
  newChatRef.current = handleNewChat;
  const canStartChat = workingDirectory !== null;
  useEffect(() => {
    if (!canStartChat) return;
    const onNewChat = (event: Event) => {
      const detail = (event as CustomEvent<NewChatEventDetail>).detail;
      if (detail) detail.handled = true;
      newChatRef.current();
    };
    window.addEventListener(NEW_CHAT_EVENT, onNewChat);
    return () => window.removeEventListener(NEW_CHAT_EVENT, onNewChat);
  }, [canStartChat]);

  // Up and Down walk the rows; Tab still leaves the list. Only one row is in the
  // tab order at a time (roving tabindex), so the rail costs one stop for the
  // keyboard rather than one per conversation.
  const handleListKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp' && e.key !== 'Home' && e.key !== 'End') return;
    const rows = Array.from(listRef.current?.querySelectorAll<HTMLElement>('[data-rail-session]') ?? []);
    const at = rows.indexOf(document.activeElement as HTMLElement);
    if (!rows.length || at === -1) return;
    e.preventDefault();
    const next = e.key === 'Home' ? 0
      : e.key === 'End' ? rows.length - 1
      : e.key === 'ArrowDown' ? Math.min(rows.length - 1, at + 1)
      : Math.max(0, at - 1);
    rows[next].focus();
  };

  const rowIds = GROUP_ORDER.flatMap((key) => groupedSessions[key]).map((s) => s.id);
  const tabStopId = rovingId !== null && rowIds.includes(rovingId)
    ? rovingId
    : currentSessionId !== null && rowIds.includes(currentSessionId)
      ? currentSessionId
      : (rowIds[0] ?? null);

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
      const first = listRef.current?.querySelector<HTMLElement>('[data-rail-session]');
      if (first) {
        e.preventDefault();
        first.focus();
      }
    } else if (e.key === 'Enter' && searchQuery.trim() && rowIds[0]) {
      e.preventDefault();
      handleSelect(rowIds[0]);
    }
  };

  const statusOf = (sessionId: string): RailSessionStatus => {
    if (sessionId !== currentSessionId) return null;
    if (waiting) return 'waiting';
    return isStreaming ? 'running' : null;
  };

  const currentProject = workingDirectory
    ? projects.find((p) => isSameWorkingDir(p.path, workingDirectory))
    : undefined;
  const projectName = workingDirectory
    ? (currentProject ? displayNameOf(currentProject, projectMeta) : workingDirName(workingDirectory))
    : null;
  const otherProjects = useMemo(
    () => [...projects]
      // In a workspace the main project is one of the places to go, not "the current one".
      .filter((p) => !workingDirectory || windowWorkspace !== null || !isSameWorkingDir(p.path, workingDirectory))
      .sort((a, b) => new Date(b.lastModified).getTime() - new Date(a.lastModified).getTime())
      .slice(0, OTHER_PROJECTS_SHOWN),
    [projects, workingDirectory, windowWorkspace],
  );

  // With a project open the list is "the others"; with none (or a workspace) it is just the projects.
  const projectsHeading = workingDirectory && !windowWorkspace ? t('rail.otherProjects') : t('rail.projects');
  const drawer = narrow && railVisible;
  const onNewChatRoute = workingDirectory !== null && currentSessionId === null;
  const hasRows = rowIds.length > 0;
  const searching = searchQuery.trim() !== '';

  return (
    <nav
      id={railId}
      aria-label={t('rail.label')}
      hidden={!railVisible}
      // A drawer is a modal over the conversation (AppShell traps focus in it and
      // makes the rest inert); docked, it is just the navigation landmark.
      role={drawer ? 'dialog' : undefined}
      aria-modal={drawer ? true : undefined}
      tabIndex={drawer ? -1 : undefined}
      style={{ width: RAIL_WIDTH_PX }}
      className={[
        // z-[35]: above the chat header (z-30) so the project switcher's menu is
        // not cut off by it, below the chat's own panels and dialogs (z-40+).
        'z-[35] shrink-0 flex-col focus:outline-none gap-3.5 border-e border-border-default bg-surface-sunken px-2.5 pb-3 pt-2.5 text-[1rem] text-text-primary',
        railVisible ? 'flex' : 'hidden',
        narrow ? 'fixed inset-y-0 start-0 shadow-token-lg' : 'relative',
      ].join(' ')}
    >
      <div className="flex items-center gap-2 ps-0.5">
        <RailToggleButton />
        <span className="flex min-w-0 items-center gap-2 text-[1rem] font-semibold">
          <OdakMark />
          <span className="truncate">{APP_NAME}</span>
        </span>
      </div>

      <label className="flex h-[34px] items-center gap-2 rounded-lg border border-border-default bg-surface-raised px-2.5 text-text-secondary focus-within:border-border-focus">
        <MagnifyingGlassIcon width={16} height={16} aria-hidden="true" className="shrink-0" />
        <input
          ref={searchRef}
          type="text"
          role="searchbox"
          value={searchQuery}
          onChange={(e) => setSearchQuery(e.target.value)}
          onKeyDown={handleSearchKeyDown}
          placeholder={tc('sessionList.searchPlaceholder')}
          aria-label={tc('sessionList.searchPlaceholder')}
          aria-keyshortcuts="Control+K Meta+K"
          disabled={!workingDirectory}
          className="min-w-0 flex-1 bg-transparent text-[1rem] text-text-primary outline-none placeholder:text-text-secondary disabled:cursor-not-allowed"
        />
        <kbd aria-hidden="true" className="shrink-0 rounded-[4px] border border-border-default bg-surface-base px-[5px] py-px font-mono text-[11px] text-text-secondary">
          {searchShortcutLabel()}
        </kbd>
      </label>

      {workingDirectory ? (
        <WorkingDirDropdown
          variant="rail"
          label={projectName ?? undefined}
          hint={abbreviateHomeDir(workingDirectory, homeDir)}
          workspace={windowWorkspace}
        />
      ) : (
        <div className="px-2 py-1.5">
          <span className="block text-[1.077rem] font-semibold leading-tight">{t('rail.chooseProject')}</span>
          <span className="mt-0.5 block text-[0.923rem] text-text-secondary">{t('rail.noProject')}</span>
        </div>
      )}

      <button
        type="button"
        onClick={handleNewChat}
        disabled={!workingDirectory}
        aria-current={onNewChatRoute ? 'page' : undefined}
        className={[
          'flex h-[34px] w-full items-center gap-2 rounded-lg px-2.5 text-start text-[1rem] font-semibold text-accent-primary-hover hover:bg-accent-primary-subtle disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:bg-transparent',
          'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus',
          onNewChatRoute ? 'bg-accent-primary-subtle' : '',
        ].join(' ')}
      >
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
          <path d="M8 3v10M3 8h10" />
        </svg>
        {t('rail.newChat')}
        {newChatHint && (
          <kbd aria-hidden="true" className="ms-auto shrink-0 rounded-[4px] border border-border-default bg-surface-raised px-[5px] py-px font-mono text-[11px] font-normal text-text-secondary">
            {newChatHint}
          </kbd>
        )}
      </button>

      <div
        ref={listRef}
        onScroll={requestMoreIfNeeded}
        onKeyDown={handleListKeyDown}
        className="shell-rail-list -mx-1 flex min-h-0 flex-1 flex-col gap-3.5 overflow-y-auto px-1"
      >
        {/* In a workspace window the list is that workspace's chats (board 2G); the date groups keep their place under this. */}
        {workingDirectory && windowWorkspace && hasRows && (
          <h2 data-testid="rail-workspace-chats" className="-mb-2 px-2 text-[0.923rem] font-semibold text-text-primary">
            {tw('rail.workspaceChats')}
          </h2>
        )}
        {workingDirectory && (
          hasRows ? (
            GROUP_ORDER.map((groupKey) => {
              const rows = groupedSessions[groupKey];
              if (rows.length === 0) return null;
              return (
                <section key={groupKey} aria-label={tc(`sessionList.groups.${groupKey}`)}>
                  <h2 className="px-2 pb-1 text-[0.923rem] font-semibold text-text-secondary">
                    {tc(`sessionList.groups.${groupKey}`)}
                  </h2>
                  <ul className="flex flex-col gap-0.5">
                    {rows.map((session) => (
                      <RailSessionRow
                        key={session.id}
                        session={session}
                        current={session.id === currentSessionId}
                        status={statusOf(session.id)}
                        tabStop={session.id === tabStopId}
                        onFocusRow={() => setRovingId(session.id)}
                        originLabel={isMerged ? getSessionOriginLabel(session.sessionDir, rootDir) : undefined}
                        onSelect={() => handleSelect(session.id)}
                        onOpenInNewWindow={() => openInNewWindow(session.id)}
                        onRename={(title) => { void renameSession(session.id, title); }}
                        onDelete={() => { void handleDeleteSession(session.id); }}
                      />
                    ))}
                  </ul>
                </section>
              );
            })
          ) : (
            <p role={searching ? 'status' : undefined} className="px-2 text-[0.923rem] text-text-secondary">
              {isLoading
                ? tc('sessionList.loadingSessions')
                : sessionsServiceError
                  ? ''
                  : searching
                    ? t('rail.noMatches')
                    // A workspace window lists the workspace's chats, so it is the workspace that has none.
                    : windowWorkspace ? tw('rail.noChats') : t('rail.noSessions')}
            </p>
          )
        )}

        {listedWorkspaces.length > 0 && (
          <section aria-label={tw('rail.heading')}>
            <h2 className="px-2 pb-1 text-[0.923rem] font-semibold text-text-secondary">{tw('rail.heading')}</h2>
            <ul className="flex flex-col gap-0.5">
              {listedWorkspaces.map((workspace) => {
                const here = windowWorkspace?.workspace.id === workspace.id;
                return (
                  <li key={workspace.id}>
                    <Link
                      to={workspaceHref(workspace)}
                      onClick={closeIfDrawer}
                      aria-current={here ? 'true' : undefined}
                      title={workspace.mainProject}
                      className={[
                        'flex items-center gap-2 rounded-lg px-2 py-1.5 text-[1rem] text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus',
                        here ? 'bg-surface-raised' : '',
                      ].join(' ')}
                    >
                      <WorkspaceGlyph size={16} projectCount={1 + workspace.linkedProjects.length} />
                      <span className="truncate">{workspace.name}</span>
                    </Link>
                  </li>
                );
              })}
            </ul>
          </section>
        )}

        {otherProjects.length > 0 && (
          <section aria-label={projectsHeading}>
            <h2 className="px-2 pb-1 text-[0.923rem] font-semibold text-text-secondary">{projectsHeading}</h2>
            <ul className="flex flex-col gap-0.5">
              {otherProjects.map((project) => (
                <li key={project.path}>
                  <Link
                    to={withWorkingDir(routeToPath(Route.NEW_SESSION), project.path)}
                    onClick={closeIfDrawer}
                    title={project.path}
                    className="flex items-center gap-2 rounded-lg px-2 py-1.5 text-[1rem] text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
                  >
                    <span
                      aria-hidden="true"
                      style={projectBadgeSoftStyle(project.path)}
                      className="grid h-5 w-5 shrink-0 place-items-center rounded-[6px] text-[10px] font-semibold leading-none"
                    >
                      {projectInitials(displayNameOf(project, projectMeta))}
                    </span>
                    <span className="truncate">{displayNameOf(project, projectMeta)}</span>
                  </Link>
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>

      <RailUserMenu userName={userName} homeDir={homeDir} onNavigate={closeIfDrawer} />
      {confirmDialog}
    </nav>
  );
}

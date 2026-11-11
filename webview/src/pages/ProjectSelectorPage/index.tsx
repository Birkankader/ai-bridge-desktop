import { KeyboardEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ProjectRow } from './ProjectRow';
import { ProjectSortToggle } from './ProjectSortToggle';
import { readDeletionPreview, type ProjectDeletionPreview } from './projectDeletion';
import { type ProjectSortOrder, persistSortOrder, readSortOrder } from './sortOrderStorage';
import { useBridgeContext } from '../../contexts/BridgeContext';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useWorkingDir } from '@/contexts';
import { MessageType, abbreviateHomeDir, isSameWorkingDir } from '@/shared';
import { useTranslation } from '@/i18n';
import { useProjectsList, metaFor, displayNameOf, type Project, type ProjectMeta } from '@/hooks/useProjectsList';
import { useWorkspacesOrNull } from '@/contexts/WorkspacesContext';
import { WorkspacesSection } from '@/components/Workspaces/WorkspacesSection';
import { useStaticDocumentTitle } from '@/hooks/useStaticDocumentTitle';
import { APP_NAME } from '@/config/app';
import { WorkbenchMark } from '@/components/WorkbenchMark';
import { Route } from '@/router/routes';
import { openChatWithoutFolder } from '@/utils/openChatWithoutFolder';
import { openSettingsAt } from '@/utils/openSettingsAt';

/**
 * [projects] ordered by the chosen timestamp, newest first.
 *
 * 'recent' reads lastModified — the newest session's last write, so it answers
 * "what did I touch last". 'created' reads createdAt — the earliest known
 * session, so it answers "what did I start most recently" instead. The two
 * disagree exactly for a project someone opened long ago and is still actively
 * using, which is the case this toggle exists to separate.
 */
export function sortProjects(projects: Project[], order: ProjectSortOrder): Project[] {
  const key: keyof Pick<Project, 'lastModified' | 'createdAt'> =
    order === 'created' ? 'createdAt' : 'lastModified';
  return [...projects].sort((a, b) => new Date(b[key]).getTime() - new Date(a[key]).getTime());
}

/**
 * [projects] with the pinned ones lifted to the top, each group otherwise
 * keeping the order the backend sent.
 *
 * Membership is decided by isSameWorkingDir rather than string equality: a
 * pinned path is stored as it was spelled when pinned, and the same directory
 * can reach the list spelled differently (Windows case, or slash versus
 * backslash). Comparing strings would leave a star that pins but never unpins.
 */
export function sortFavoritesFirst(projects: Project[], favoritePaths: string[]): Project[] {
  const pinned = (project: Project) =>
    favoritePaths.some((favorite) => isSameWorkingDir(favorite, project.path));

  // Array.prototype.sort is stable, so the backend's recency order survives
  // inside each group.
  return [...projects].sort((a, b) => Number(pinned(b)) - Number(pinned(a)));
}

/**
 * Rows whose name, alias, or path contains [query], case-insensitively.
 *
 * The abbreviated path is matched as well as the recorded one, because that is
 * the spelling on screen: someone reading `~/Projects/app` and typing `~/Pro`
 * is searching for what they can see. Same reasoning covers the alias: once a
 * project shows as "My App" in place of its real name, searching "app" has to
 * find it by what is actually on screen, not by a name the row no longer
 * displays.
 */
export function filterProjects(
  projects: Project[],
  query: string,
  homeDir: string | null,
  projectMeta: ProjectMeta[] = [],
): Project[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return projects;

  return projects.filter((project) => {
    const haystacks = [
      project.name,
      displayNameOf(project, projectMeta),
      project.path,
      abbreviateHomeDir(project.path, homeDir),
    ];
    return haystacks.some((value) => value.toLowerCase().includes(needle));
  });
}

export function ProjectSelectorPage() {
  // The native window title follows document.title (the host copies it). A window that comes back here from
  // a chat would otherwise keep that chat's name.
  useStaticDocumentTitle(APP_NAME);
  const {
    projects, setProjects, homeDir, favoritePaths, setFavoritePaths,
    projectMeta, setProjectMeta, isLoading, loadFailed,
  } = useProjectsList();
  // Lazy initializer so localStorage is read once, not on every render.
  const [sortOrder, setSortOrder] = useState<ProjectSortOrder>(() => readSortOrder());
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const { send } = useBridgeContext();
  const { setWorkingDirectory } = useWorkingDir();
  const { t } = useTranslation('projectSelector');
  const { t: tw } = useTranslation('workspaces');
  // Only a backend that knows workspaces gets the entry point; without one this page is as it was.
  const workspaces = useWorkspacesOrNull();
  const canCreateWorkspace = workspaces?.status === 'ready' && projects.length > 0;
  const searchRef = useRef<HTMLInputElement>(null);
  // The built-in agent needs a connection before it can do anything: the first
  // screen offers that as the second step, not as a tutorial. Read straight from
  // the host instead of the settings cache: this page has no query client of its
  // own, and a null answer means "not known yet", never "needs setup".
  const [agentConnected, setAgentConnected] = useState<boolean | null>(null);
  useEffect(() => {
    let alive = true;
    void (async () => {
      try {
        const profile = await send<{ hasApiKey?: boolean; endpoint?: string; model?: string }>(
          MessageType.GET_NATIVE_PROVIDER,
          {},
        );
        if (!alive || !profile || typeof profile !== 'object') return;
        setAgentConnected(profile.hasApiKey === true && !!profile.endpoint && !!profile.model);
      } catch {
        // A host that cannot answer simply keeps the first screen to one step.
      }
    })();
    return () => { alive = false; };
  }, [send]);
  const needsAgentSetup = agentConnected === false;

  // The host's folder dialog answers on the ACK: { path } is the chosen folder, or
  // null when the user cancelled. It waits on the user, so it gets the dialog timeout.
  const handleOpenFolderDialog = async () => {
    try {
      const res = await send<{ path?: string | null }>(MessageType.OPEN_FOLDER_DIALOG, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
      if (typeof res?.path === 'string' && res.path.length > 0) {
        setWorkingDirectory(res.path, { replace: false });
      }
    } catch (error) {
      console.error('[ProjectSelectorPage] Folder dialog failed:', error);
    }
  };

  const visible = useMemo(
    () =>
      filterProjects(
        sortFavoritesFirst(sortProjects(projects, sortOrder), favoritePaths),
        query,
        homeDir,
        projectMeta,
      ),
    [projects, favoritePaths, sortOrder, query, homeDir, projectMeta],
  );

  const handleSortOrderChange = (order: ProjectSortOrder) => {
    setSortOrder(order);
    persistSortOrder(order);
  };

  const isFavorite = useCallback(
    (path: string) => favoritePaths.some((favorite) => isSameWorkingDir(favorite, path)),
    [favoritePaths],
  );

  /**
   * Pin or unpin, showing the change at once and then settling on whatever the
   * backend stored. The optimistic step keeps the star responsive; the reply is
   * what the next load will render, so it wins.
   */
  const toggleFavorite = async (path: string) => {
    const next = !isFavorite(path);
    setFavoritePaths((paths) =>
      next ? [...paths, path] : paths.filter((favorite) => !isSameWorkingDir(favorite, path)),
    );

    try {
      const ack = await send<{ status?: string; favoritePaths?: string[] }>(
        MessageType.SET_PROJECT_FAVORITE,
        { path, favorite: next },
      );
      // The backend answers with the list as stored, on success and on a
      // refused write alike, so taking it either way puts the screen back in
      // step with the file rather than leaving it claiming an unsaved pin.
      if (Array.isArray(ack?.favoritePaths)) setFavoritePaths(ack.favoritePaths);
    } catch {
      setFavoritePaths((paths) =>
        next ? paths.filter((favorite) => !isSameWorkingDir(favorite, path)) : [...paths, path],
      );
    }
  };

  /**
   * Deletes a project's session records. The row's menu already ran the
   * confirmation and shows the success/failure toast; this only talks to the
   * backend and, on success, drops the row so a second visit to the folder
   * (there is nothing left to open) does not remain possible from this list.
   */
  /** What deleting a project would remove, for its confirmation; null when it cannot be counted. */
  const previewDeleteProject = async (path: string): Promise<ProjectDeletionPreview | null> => {
    try {
      return readDeletionPreview(await send(MessageType.PREVIEW_DELETE_PROJECT, { path }));
    } catch {
      return null;
    }
  };

  const deleteProject = async (path: string): Promise<boolean> => {
    try {
      const ack = await send<{ status?: string }>(MessageType.DELETE_PROJECT, { path });
      const ok = ack?.status !== 'error';
      if (ok) setProjects((current) => current.filter((p) => p.path !== path));
      return ok;
    } catch {
      return false;
    }
  };

  /**
   * Sets (or clears) a project's alias/description. Unlike the star, there is
   * no optimistic step here — the edit dialog already committed to a value
   * when it called this, so there is nothing to roll forward to; only the
   * backend's answer (success or the previous overlay on failure) is worth
   * showing.
   */
  const saveProjectMeta = async (
    path: string,
    fields: { name: string; description: string },
  ): Promise<boolean> => {
    try {
      const ack = await send<{ status?: string; projectMeta?: ProjectMeta[] }>(
        MessageType.SET_PROJECT_META,
        { path, ...fields },
      );
      const ok = ack?.status !== 'error';
      if (Array.isArray(ack?.projectMeta)) setProjectMeta(ack.projectMeta);
      return ok;
    } catch {
      return false;
    }
  };

  // A narrowed list can be shorter than where the cursor was standing.
  useEffect(() => {
    setActiveIndex((index) => (index < visible.length ? index : 0));
  }, [visible.length]);

  // Focus starts in the search box so typing filters straight away, with the
  // arrow keys driving the list from there rather than moving focus into it.
  useEffect(() => {
    if (!isLoading && !loadFailed && projects.length > 0) searchRef.current?.focus();
  }, [isLoading, loadFailed, projects.length]);

  const handleSearchKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (visible.length === 0) return;

    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setActiveIndex((index) => (index + 1) % visible.length);
      return;
    }
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      setActiveIndex((index) => (index - 1 + visible.length) % visible.length);
      return;
    }
    if (e.key === 'Enter') {
      e.preventDefault();
      const project = visible[activeIndex];
      if (project) setWorkingDirectory(project.path, { replace: false });
    }
  };

  const chatButton = (
    <button type="button"
      onClick={() => void openChatWithoutFolder(send, path => setWorkingDirectory(path, { replace: false }))}
      className="rounded-lg border border-border-default bg-surface-raised px-4 py-2 text-sm font-medium text-text-primary hover:bg-surface-hover focus-visible:outline-border-focus">
      {t('common:chatWithoutFolder')}
    </button>
  );

  if (isLoading) {
    return (
      <div className="absolute inset-0 flex items-center justify-center bg-surface-base">
        <div className="text-center">
          <div className="animate-spin w-6 h-6 border-2 border-border-strong border-t-text-secondary rounded-full mx-auto mb-3" />
          <p className="text-text-tertiary text-sm">{t('loading')}</p>
        </div>
      </div>
    );
  }

  if (loadFailed) {
    return (
      <div className="absolute inset-0 flex items-center justify-center bg-surface-base">
        <div className="text-center">
          <p className="text-state-error-fg text-sm mb-2">{t('errors.loadFailed')}</p>
          <button
            onClick={() => window.location.reload()}
            className="text-text-secondary text-xs hover:text-text-primary underline"
          >
            {t('retry')}
          </button>
          <div className="mt-3">{chatButton}</div>
        </div>
      </div>
    );
  }

  if (projects.length === 0) {
    return (
      <div className="absolute inset-0 flex items-center justify-center overflow-y-auto bg-surface-base">
        <div className="w-full max-w-md px-6 py-10 text-center">
          <WorkbenchMark className="mx-auto mb-4 h-14 w-14" />
          <h1 className="text-2xl font-semibold text-text-primary">{APP_NAME}</h1>
          <p className="mt-2 text-sm text-text-secondary">{t('firstRun.lead')}</p>
          <button
            type="button"
            onClick={() => void handleOpenFolderDialog()}
            className="mt-6 w-full rounded-lg bg-accent-primary px-5 py-2.5 text-sm font-semibold text-accent-primary-fg transition-colors hover:bg-accent-primary-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
          >
            {t('firstRun.openFolder')}
          </button>
          <div className="mt-2">{chatButton}</div>
          {needsAgentSetup && (
            <div className="mt-6 rounded-lg border border-border-default bg-surface-raised p-4 text-start">
              <p className="m-0 text-sm font-semibold text-text-primary">{t('firstRun.connect.title')}</p>
              <p className="mt-1 text-sm text-text-secondary">{t('firstRun.connect.body')}</p>
              <button
                type="button"
                onClick={() => { void openSettingsAt(Route.SETTINGS_MODEL); }}
                className="mt-3 rounded-md border border-border-default px-3 py-1.5 text-sm font-medium text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
              >
                {t('firstRun.connect.action')}
              </button>
            </div>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="absolute inset-0 flex flex-col bg-surface-base">
      <div className="mx-auto flex w-full max-w-5xl flex-1 flex-col px-6 pt-6 min-h-0">
        <div className="flex flex-wrap items-center gap-3">
          <div className="relative min-w-40 flex-1">
            <svg
              aria-hidden="true"
              className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-text-tertiary"
              fill="none"
              viewBox="0 0 24 24"
              stroke="currentColor"
            >
              <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M21 21l-4.35-4.35M17 11a6 6 0 11-12 0 6 6 0 0112 0z" />
            </svg>
            <input
              ref={searchRef}
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={handleSearchKeyDown}
              placeholder={t('searchPlaceholder')}
              aria-label={t('searchPlaceholder')}
              className="w-full rounded bg-transparent py-2 ps-9 pe-3 text-sm text-text-primary outline-none placeholder:text-text-tertiary"
            />
          </div>
          {chatButton}
          <ProjectSortToggle order={sortOrder} onChange={handleSortOrderChange} />
          <button
            onClick={() => void handleOpenFolderDialog()}
            className="flex-shrink-0 rounded border border-border-default px-4 py-2 text-sm text-text-secondary transition-colors hover:border-border-strong hover:text-text-primary"
          >
            {t('addProject')}
          </button>
          {canCreateWorkspace && (
            <button
              type="button"
              onClick={() => workspaces?.openCreateDialog()}
              className="flex-shrink-0 rounded border border-accent-primary bg-accent-primary px-4 py-2 text-sm font-semibold text-accent-primary-fg transition-colors hover:bg-accent-primary-hover"
            >
              {tw('newWorkspace')}
            </button>
          )}
        </div>

        <div className="mt-3 border-t border-border-default" />

        {/*
          The list takes the window, not a 448px column.

          pe-3 keeps a row's kebab trigger off the scrollbar track: the app's
          one thin scrollbar (index.css) still takes real screen space, so that
          gap is layout, not a rendering quirk. The `project-picker-list` class
          is kept as the list's name.
        */}
        <div className="project-picker-list min-h-0 flex-1 overflow-y-auto py-3 pe-3">
          <WorkspacesSection query={query} />
          {visible.length === 0 ? (
            <p className="py-10 text-center text-sm text-text-tertiary">{t('noMatches')}</p>
          ) : (
            visible.map((project, index) => {
              const meta = metaFor(projectMeta, project.path);
              return (
                <ProjectRow
                  key={project.path}
                  name={project.name}
                  alias={meta?.name}
                  description={meta?.description}
                  path={project.path}
                  sessionCount={project.sessionCount}
                  homeDir={homeDir}
                  isActive={index === activeIndex}
                  isFavorite={isFavorite(project.path)}
                  onSelect={() => setWorkingDirectory(project.path, { replace: false })}
                  onToggleFavorite={() => void toggleFavorite(project.path)}
                  onPreviewDelete={() => previewDeleteProject(project.path)}
                  onDelete={() => deleteProject(project.path)}
                  onSaveMeta={(fields) => saveProjectMeta(project.path, fields)}
                />
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}

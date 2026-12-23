import { createContext, useCallback, useContext, useEffect, ReactNode } from 'react';
import {NavigateOptions, useLocation, useNavigate, useSearchParams} from 'react-router-dom';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useApi } from '@/contexts/ApiContext';
import { Route, isBoardRoute, isSettingsRoute, isSmallWindowPath, isTeamsRoute, pathToRoute, routeToPath, withWorkingDir } from '@/router/routes';
import { WORKING_DIR_PARAM_KEY } from './workingDirParam';
import { ascend, readAscentFromUrl } from './rootUpParam';
import { readWorkspaceFromSearch } from './workspaceParam';

interface WorkingDirContextValue {
  workingDirectory: string | null;
  setWorkingDirectory: (dir: string | null, options?: NavigateOptions) => void;
  /**
   * Where the user is looking FROM: the anchor of the working-directory tree
   * and the scope sessions are listed for. Always present alongside
   * [workingDirectory], which is where the current session actually runs.
   *
   * The two carry the same value whenever the user is working in the directory
   * they are browsing, and diverge when they open a session nested under it.
   * Consumers should not branch on that — read the one that answers their
   * question. Resolution from the URL happens here and nowhere else.
   */
  rootDir: string | null;
  /**
   * The workspace this window works in (the `workspace` URL parameter), or null
   * in a plain project window. When set, [workingDirectory] is the workspace's
   * main project and the session list is the workspace's. Absent in a context
   * built by hand (a test), where it reads as no workspace.
   */
  workspaceId?: string | null;
  /**
   * False on screens that show no conversation, the project selector and a diff
   * window, so the chat's per-project data (CLI catalog, account, Claude
   * settings, session list) is not fetched for them.
   */
  loadsChatData: boolean;
}

const WorkingDirContext = createContext<WorkingDirContextValue | null>(null);

interface Props {
  children: ReactNode;
}

export { WORKING_DIR_PARAM_KEY, readWorkingDirFromUrl } from './workingDirParam';
export { ROOT_UP_PARAM_KEY, ascend, ascentBetween } from './rootUpParam';
export { WORKSPACE_PARAM_KEY, readWorkspaceFromUrl } from './workspaceParam';

export function WorkingDirProvider(props: Props) {
  const { children } = props;
  const { isConnected } = useBridgeContext();
  const api = useApi();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const { pathname } = useLocation();
  const screen = pathToRoute(pathname);
  const smallWindow = isSmallWindowPath(pathname);
  const loadsChatData = !smallWindow && screen !== Route.PROJECT_SELECTOR && screen !== Route.DIFF;
  // Settings belong to the app, not to a project: they open with none (the user
  // menu offers them on the project selector too), so the guard below leaves them be.
  // The Teams page and the Jira board are global too.
  const onSettingsPage = smallWindow || isSettingsRoute(screen) || isTeamsRoute(screen) || isBoardRoute(screen);
  // Strip trailing slashes so a path coming in via the URL (e.g. from the
  // native folder dialog, which on macOS appends "/") matches the
  // sessions-index `projectPath` values (which never have one). Without this,
  // `find(e => e.path === current)` misses, ancestors filter goes off, and
  // the synthesized fallback name becomes the full path.
  const rawWorkingDirectory = searchParams.get(WORKING_DIR_PARAM_KEY) || null;
  const workingDirectory = rawWorkingDirectory
    ? rawWorkingDirectory.replace(/\/+$/, '') || rawWorkingDirectory
    : null;
  // The single place `rootDir` is resolved. The URL carries how far UP the
  // anchor sits rather than a second absolute path, since the anchor is always
  // an ancestor and spelling it out would repeat most of `workingDir`. Zero
  // levels — an absent parameter — means the two coincide, the ordinary case,
  // so consumers never have to remember a `?? workingDir` dance.
  const rootDir = workingDirectory
    ? ascend(workingDirectory, readAscentFromUrl(searchParams.toString()))
    : null;

  const workspaceId = workingDirectory ? readWorkspaceFromSearch(searchParams.toString()) : null;

  const setWorkingDirectory = useCallback((dir: string | null, options: NavigateOptions = {}) => {
    const isOnProjectSelector = window.location.pathname === routeToPath(Route.PROJECT_SELECTOR);

    // "Project Select Page" with workingDir params => redirect new session page.
    if (isOnProjectSelector && dir) {
      navigate(withWorkingDir(routeToPath(Route.NEW_SESSION), dir), options);
    }

    // "Other pages" without workingDir params => redirect "Project Select Page".
    // The settings pages are the exception: they need no project.
    if (!isOnProjectSelector && !dir && !onSettingsPage) {
      navigate(routeToPath(Route.PROJECT_SELECTOR), { replace: true, ...options });
    }
  }, [navigate, onSettingsPage]);

  // Routing guard: ensure workingDir and pathname are consistent
  useEffect(() => {
    if (isConnected) setWorkingDirectory(workingDirectory);
  }, [isConnected, workingDirectory, setWorkingDirectory]);

  // Sync workingDir to API whenever it changes
  useEffect(() => {
    if (workingDirectory) {
      api.setWorkingDir(workingDirectory);
    }
  }, [api, workingDirectory]);

  const value: WorkingDirContextValue = {
    workingDirectory,
    setWorkingDirectory,
    rootDir,
    workspaceId,
    loadsChatData,
  };

  return (
    <WorkingDirContext.Provider value={value}>
      {children}
    </WorkingDirContext.Provider>
  );
}

export function useWorkingDir(): WorkingDirContextValue {
  const context = useContext(WorkingDirContext);
  if (!context) {
    throw new Error('useWorkingDir must be used within a WorkingDirProvider');
  }
  return context;
}

/**
 * Like {@link useWorkingDir} but returns null instead of throwing when there is
 * no provider. For deeply-nested, broadly-reused components (e.g. a tool-card
 * header) that want the working dir when available but must not hard-depend on
 * the provider being mounted.
 */
export function useWorkingDirOrNull(): WorkingDirContextValue | null {
  return useContext(WorkingDirContext);
}

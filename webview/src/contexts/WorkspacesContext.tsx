import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { useLocation, useNavigate, useSearchParams, type Location } from 'react-router-dom';
import { useBridgeContext } from './BridgeContext';
import { useApi } from './ApiContext';
import { ROOT_UP_PARAM_KEY } from './rootUpParam';
import { readKeptPendingSession, readWorkspaceFromSearch, withKeptPendingSession, WORKSPACE_PARAM_KEY } from './workspaceParam';
import { MessageType, isSameWorkingDir } from '@/shared';
import { parseSessionIdFromPath } from '@/router/routes';
import type {
  CreateWorkspaceInput,
  LinkProjectInput,
  UpdateWorkspaceInput,
  WorkspaceDeleteResult,
  WorkspaceMutationResult,
} from '@/api/modules/WorkspacesApi';
import {
  parseSnapshot,
  resolveChatWorkspace,
  toChatWorkspace,
  upsertWorkspace,
  visibleWorkspaces,
  withoutWorkspace,
} from '@/workspaces/workspaceModel';
import type { ChatWorkspace, GitState, Workspace, WorkspaceSessionMap, WorkspacesSnapshot } from '@/workspaces/types';

/**
 * `loading`: the first answer has not arrived. `ready`: the backend knows
 * workspaces and the list below is its own. `unavailable`: it does not (a build
 * without the workspace backend) or could not answer; there are no workspaces,
 * and every workspace entry point stays out of the way.
 */
export type WorkspacesStatus = 'loading' | 'ready' | 'unavailable';

/** What the workspace dialog was opened for. */
export type WorkspaceDialogRequest =
  | { mode: 'create'; /** The project the new workspace starts from (the window's); null where none is open, and the dialog asks for it. */ mainProject: string | null }
  | { mode: 'edit'; workspaceId: string };

export interface LinkProjectOptions {
  /** The chat has no session id yet (it has not sent): remember the link for it until it does. */
  newChat?: boolean;
}

export interface WorkspacesContextValue {
  status: WorkspacesStatus;
  /** Every workspace as stored, hidden ones included: a hidden one still tags its chats. */
  workspaces: readonly Workspace[];
  /** `{ sessionId: workspaceId }`, the whole map. */
  sessions: WorkspaceSessionMap;
  /** The workspaces a user sees in lists (never the hidden ones). */
  visible: readonly Workspace[];
  /** The workspace this window was opened in (its URL), when it is a listed one. */
  windowWorkspace: ChatWorkspace | null;
  /**
   * The workspace the open chat works in, hidden ones included. This is what
   * gives a chat its project tags and `@` groups; null for a chat in one project.
   */
  chatWorkspace: ChatWorkspace | null;

  createWorkspace(input: CreateWorkspaceInput): Promise<WorkspaceMutationResult>;
  updateWorkspace(input: UpdateWorkspaceInput): Promise<WorkspaceMutationResult>;
  deleteWorkspace(id: string): Promise<WorkspaceDeleteResult>;
  linkProject(input: LinkProjectInput, options?: LinkProjectOptions): Promise<WorkspaceMutationResult>;
  getGitState(workingDir: string): Promise<GitState | null>;

  dialog: WorkspaceDialogRequest | null;
  openCreateDialog(mainProject?: string | null): void;
  openEditDialog(workspaceId: string): void;
  closeDialog(): void;
}

const WorkspacesContext = createContext<WorkspacesContextValue | null>(null);

const EMPTY: WorkspacesSnapshot = { workspaces: [], sessions: {} };

/**
 * The workspaces: loaded once, kept current by the backend's push, and changed
 * through the calls below.
 *
 * Nothing here can fail loudly. The backend half may not exist yet, and a
 * window that cannot get workspaces simply has none: single-project behaviour,
 * no error toast, no retry loop (it asks again when the connection comes back).
 */
export function WorkspacesProvider({ children }: { children: ReactNode }) {
  const { subscribe, isConnected } = useBridgeContext();
  const api = useApi();
  const location = useLocation();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();

  const [status, setStatus] = useState<WorkspacesStatus>('loading');
  const [snapshot, setSnapshot] = useState<WorkspacesSnapshot>(EMPTY);
  const [newChatLink, setNewChatLink] = useState<{ workspaceId: string; locationKey: string; sessionId: string } | null>(null);
  const [dialog, setDialog] = useState<WorkspaceDialogRequest | null>(null);

  // Settings opens over a chat: until it is left, a new chat's place is the one behind it.
  const place: Location = location.state?.backgroundLocation ?? location;
  const locationKeyRef = useRef(place.key);
  locationKeyRef.current = place.key;

  // Read when a link finishes, which is long after the render that started it.
  const placeRef = useRef({ pathname: location.pathname, search: location.search, state: location.state });
  placeRef.current = { pathname: location.pathname, search: location.search, state: location.state };
  const navigateRef = useRef(navigate);
  navigateRef.current = navigate;

  // Subscribe before asking, so an update cannot slip between the two. A push is
  // newer than any answer still on its way, so it makes that answer stale.
  useEffect(() => {
    if (!isConnected) return;
    let cancelled = false;
    let pushed = false;

    const unsubscribe = subscribe(MessageType.WORKSPACES_UPDATED, (message) => {
      if (cancelled) return;
      pushed = true;
      setSnapshot(parseSnapshot(message.payload));
      setStatus('ready');
    });

    void api.workspaces.list().then((result) => {
      if (cancelled || pushed) return;
      if (result.status === 'ok') {
        setSnapshot({ workspaces: result.workspaces, sessions: result.sessions });
        setStatus('ready');
      } else {
        if (result.status === 'failed') console.warn('[Workspaces] Could not load the workspaces:', result.error);
        // Keep what an earlier answer gave; with none, there are no workspaces.
        setStatus((previous) => (previous === 'ready' ? previous : 'unavailable'));
      }
    });

    return () => {
      cancelled = true;
      unsubscribe();
    };
  }, [api, isConnected, subscribe]);

  const createWorkspace = useCallback(async (input: CreateWorkspaceInput) => {
    const result = await api.workspaces.create(input);
    if (result.ok) {
      setSnapshot((previous) => ({ ...previous, workspaces: upsertWorkspace(previous.workspaces, result.workspace) }));
    }
    return result;
  }, [api]);

  const updateWorkspace = useCallback(async (input: UpdateWorkspaceInput) => {
    const result = await api.workspaces.update(input);
    if (result.ok) {
      setSnapshot((previous) => ({ ...previous, workspaces: upsertWorkspace(previous.workspaces, result.workspace) }));
    }
    return result;
  }, [api]);

  const deleteWorkspace = useCallback(async (id: string) => {
    const result = await api.workspaces.remove(id);
    if (result.ok) setSnapshot((previous) => withoutWorkspace(previous, id));
    return result;
  }, [api]);

  const linkProject = useCallback(async (input: LinkProjectInput, options?: LinkProjectOptions) => {
    const result = await api.workspaces.linkProject(input);
    if (result.ok) {
      setSnapshot((previous) => ({
        workspaces: upsertWorkspace(previous.workspaces, result.workspace),
        sessions: { ...previous.sessions, [input.sessionId]: result.workspace.id },
      }));
      if (options?.newChat) {
        setNewChatLink({ workspaceId: result.workspace.id, locationKey: locationKeyRef.current, sessionId: input.sessionId });
      }
      // The chat is now listed under a workspace, and a project's list leaves out the chats of a
      // workspace: this window goes on in the workspace, so its chip, rail and list agree with
      // where the chat is. A link that only makes a hidden workspace leaves the chat in its project.
      if (!result.workspace.hidden) {
        const { pathname, search, state } = placeRef.current;
        const next = new URLSearchParams(search);
        if (next.get(WORKSPACE_PARAM_KEY) !== result.workspace.id) {
          next.set(WORKSPACE_PARAM_KEY, result.workspace.id);
          // A new chat keeps the session id it reserved: the move gives the window a new place in
          // the history, and without this the chat would send under another id than the one the
          // link was made for (see KEEP_PENDING_SESSION_KEY).
          navigateRef.current(
            { pathname, search: `?${next.toString()}` },
            { replace: true, state: options?.newChat ? withKeptPendingSession(state, input.sessionId) : state },
          );
        }
      }
    }
    return result;
  }, [api]);

  const getGitState = useCallback((workingDir: string) => api.workspaces.getGitState(workingDir), [api]);

  const openCreateDialog = useCallback((mainProject?: string | null) => {
    setDialog({ mode: 'create', mainProject: mainProject ?? null });
  }, []);
  const openEditDialog = useCallback((workspaceId: string) => setDialog({ mode: 'edit', workspaceId }), []);
  const closeDialog = useCallback(() => setDialog(null), []);

  const visible = useMemo(() => visibleWorkspaces(snapshot.workspaces), [snapshot.workspaces]);

  const sessionId = parseSessionIdFromPath(place.pathname);
  const hasProject = searchParams.has('workingDir');
  const urlWorkspaceId = hasProject ? readWorkspaceFromSearch(searchParams.toString()) : null;

  const windowWorkspace = useMemo(() => {
    const found = urlWorkspaceId ? visible.find((workspace) => workspace.id === urlWorkspaceId) : undefined;
    return found ? toChatWorkspace(found) : null;
  }, [visible, urlWorkspaceId]);

  // The link holds for the place it was made in, and for the place the move into its workspace led to.
  const newChatWorkspaceId = newChatLink
    && (newChatLink.locationKey === place.key || readKeptPendingSession(place.state) === newChatLink.sessionId)
    ? newChatLink.workspaceId
    : null;
  const chatWorkspace = useMemo(() => {
    const found = resolveChatWorkspace({
      workspaces: snapshot.workspaces,
      sessions: snapshot.sessions,
      sessionId,
      windowWorkspaceId: urlWorkspaceId,
      newChatWorkspaceId,
    });
    return found ? toChatWorkspace(found) : null;
  }, [snapshot, sessionId, urlWorkspaceId, newChatWorkspaceId]);

  // A window whose workspace is gone (deleted here or elsewhere) goes on as the
  // project it was opened on, instead of listing the chats of a place that no
  // longer exists. Only once the list is the backend's own.
  useEffect(() => {
    if (status !== 'ready' || !urlWorkspaceId || windowWorkspace) return;
    const next = new URLSearchParams(searchParams);
    next.delete(WORKSPACE_PARAM_KEY);
    const search = next.toString();
    navigate({ pathname: location.pathname, search: search ? `?${search}` : '' }, { replace: true, state: location.state });
  }, [status, urlWorkspaceId, windowWorkspace, searchParams, navigate, location.pathname, location.state]);

  // A folder given a second folder became a workspace that holds its chats, so a window
  // standing in that folder goes on in the workspace: the one it was just added from, a
  // restored window, an old link. A chat another listed workspace holds stays where it is.
  const windowFolder = searchParams.has(ROOT_UP_PARAM_KEY) ? null : searchParams.get('workingDir');
  const heldBy = sessionId ? snapshot.sessions[sessionId] : undefined;
  const absorbingWorkspaceId = useMemo(() => {
    if (status !== 'ready' || urlWorkspaceId || !windowFolder) return null;
    const absorbing = visible.find((workspace) => (
      workspace.includesProjectChats === true && isSameWorkingDir(workspace.mainProject, windowFolder)
    ));
    if (!absorbing) return null;
    const heldElsewhere = heldBy !== undefined && heldBy !== absorbing.id && visible.some((workspace) => workspace.id === heldBy);
    return heldElsewhere ? null : absorbing.id;
  }, [status, urlWorkspaceId, windowFolder, heldBy, visible]);
  useEffect(() => {
    if (!absorbingWorkspaceId) return;
    const next = new URLSearchParams(searchParams);
    next.set(WORKSPACE_PARAM_KEY, absorbingWorkspaceId);
    navigate({ pathname: location.pathname, search: `?${next.toString()}` }, { replace: true, state: location.state });
  }, [absorbingWorkspaceId, searchParams, navigate, location.pathname, location.state]);

  const value = useMemo<WorkspacesContextValue>(() => ({
    status,
    workspaces: snapshot.workspaces,
    sessions: snapshot.sessions,
    visible,
    windowWorkspace,
    chatWorkspace,
    createWorkspace,
    updateWorkspace,
    deleteWorkspace,
    linkProject,
    getGitState,
    dialog,
    openCreateDialog,
    openEditDialog,
    closeDialog,
  }), [
    status, snapshot, visible, windowWorkspace, chatWorkspace, createWorkspace, updateWorkspace,
    deleteWorkspace, linkProject, getGitState, dialog, openCreateDialog, openEditDialog, closeDialog,
  ]);

  return <WorkspacesContext.Provider value={value}>{children}</WorkspacesContext.Provider>;
}

/**
 * The workspaces, or null where there is no provider (a diff window, a component
 * under test). Everything that adapts to workspaces uses this one, so it keeps
 * working unchanged without them.
 */
export function useWorkspacesOrNull(): WorkspacesContextValue | null {
  return useContext(WorkspacesContext);
}

export function useWorkspaces(): WorkspacesContextValue {
  const value = useContext(WorkspacesContext);
  if (!value) throw new Error('useWorkspaces must be used within a WorkspacesProvider');
  return value;
}

/** The workspace the open chat works in (tags, `@` groups, the header chip), or null. */
export function useChatWorkspace(): ChatWorkspace | null {
  return useContext(WorkspacesContext)?.chatWorkspace ?? null;
}

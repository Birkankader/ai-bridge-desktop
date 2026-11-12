import { useCallback, type Dispatch, type SetStateAction } from 'react';
import { useNavigate } from 'react-router-dom';
import toast from 'react-hot-toast';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { useBridgeContextOrNull } from '@/contexts/BridgeContext';
import { useWorkspacesOrNull } from '@/contexts/WorkspacesContext';
import { metaFor, type Project, type ProjectsList } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { MessageType, isSameWorkingDir, workingDirName } from '@/shared';
import { openChatWithoutFolder } from '@/utils/openChatWithoutFolder';
import { environmentHref, type Environment } from './environments';
import { rememberChatDir } from './RailModeSwitch';

interface ProjectsAck {
  status?: string;
  error?: string;
  projects?: Project[];
}

interface Options {
  projectsList: ProjectsList;
  /** The window is in this environment. */
  isCurrent: (environment: Environment) => boolean;
  /** Keeps a just-changed environment open under its new key. */
  setExpanded: Dispatch<SetStateAction<ReadonlySet<string>>>;
  onNavigate: () => void;
}

/**
 * What can be done to an environment from the rail. Each action goes to what is
 * really behind it: a project's alias and the project list, or the workspace.
 */
export function useEnvironmentActions({ projectsList, isCurrent, setExpanded, onNavigate }: Options) {
  const { t } = useTranslation('shell');
  const { t: tc } = useTranslation('common');
  const bridge = useBridgeContextOrNull();
  const send = bridge?.send;
  const workspaces = useWorkspacesOrNull();
  const navigate = useNavigate();
  const { confirm, confirmDialog } = useConfirmDialog();
  const { projectMeta, setProjects, setProjectMeta } = projectsList;

  const pickFolder = useCallback(async (): Promise<string | null> => {
    if (!send) return null;
    try {
      const answer = await send<{ path?: string | null }>(MessageType.OPEN_FOLDER_DIALOG, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
      const picked = answer?.path;
      // macOS folder dialogs end the path with a slash; the session index never does.
      return typeof picked === 'string' && picked.length > 0 ? picked.replace(/\/+$/, '') || picked : null;
    } catch (error) {
      console.error('[useEnvironmentActions] Folder dialog failed:', error);
      return null;
    }
  }, [send]);

  /** Puts a folder on the project list. Quiet when [notify] is off: nobody asked for it by hand. */
  const addProject = useCallback(async (path: string, notify = true): Promise<boolean> => {
    if (!send) return false;
    try {
      const ack = await send<ProjectsAck>(MessageType.ADD_PROJECT, { path });
      if (Array.isArray(ack?.projects)) setProjects(ack.projects);
      if (ack?.status === 'error') throw new Error(ack.error);
      return true;
    } catch (error) {
      if (notify) toast.error(t('rail.addFolderFailed', { error: error instanceof Error ? error.message : String(error) }));
      return false;
    }
  }, [send, setProjects, t]);

  /**
   * "Open a folder": the folder joins the list, and a new chat starts there. A folder
   * that became a workspace by getting a second folder is let go first, or the window
   * would follow it into that workspace: the workspace keeps its folders and the chats
   * sent in it, and the folder opens on its own.
   */
  const openFolder = useCallback(async () => {
    const path = await pickFolder();
    if (!path) return;
    const holding = workspaces?.visible.find((workspace) => (
      workspace.includesProjectChats === true && isSameWorkingDir(workspace.mainProject, path)
    ));
    if (holding && workspaces) {
      const result = await workspaces.updateWorkspace({ id: holding.id, includesProjectChats: false });
      if (!result.ok) {
        toast.error(t('rail.addFolderFailed', { error: result.error }));
        return;
      }
    }
    if (!await addProject(path)) return;
    setExpanded((previous) => new Set(previous).add(`p:${path}`));
    navigate(environmentHref({ key: `p:${path}`, name: workingDirName(path), mainProject: path, linkedProjects: [], workspace: null, lastActive: 0 }));
    onNavigate();
  }, [addProject, navigate, onNavigate, pickFolder, setExpanded, t, workspaces]);

  /**
   * "Add a folder": a workspace gets one more; a project on its own becomes a
   * workspace under the same name, which keeps its chats and takes its place.
   */
  const addFolder = useCallback(async (environment: Environment) => {
    if (!workspaces) return;
    const path = await pickFolder();
    if (!path) return;
    const known = [environment.mainProject, ...environment.linkedProjects];
    if (known.some((folder) => isSameWorkingDir(folder, path))) {
      toast.error(t('rail.folderAlreadyThere', { name: environment.name }));
      return;
    }
    const result = environment.workspace
      ? await workspaces.updateWorkspace({ id: environment.workspace.id, linkedProjects: [...environment.linkedProjects, path] })
      : await workspaces.createWorkspace({
          name: environment.name,
          mainProject: environment.mainProject,
          linkedProjects: [path],
          readLinkedClaudeMd: true,
          includesProjectChats: true,
        });
    if (!result.ok) {
      toast.error(t('rail.addFolderFailed', { error: result.error }));
      return;
    }
    setExpanded((previous) => {
      const next = new Set(previous);
      if (next.delete(environment.key)) next.add(`w:${result.workspace.id}`);
      return next;
    });
    // A window standing in this folder follows on its own (WorkspacesProvider).
  }, [pickFolder, setExpanded, t, workspaces]);

  /** An empty name takes a project back to its folder's name; a workspace must have one. */
  const rename = useCallback(async (environment: Environment, name: string) => {
    if (environment.workspace) {
      if (!name || !workspaces) return;
      const result = await workspaces.updateWorkspace({ id: environment.workspace.id, name });
      if (!result.ok) toast.error(t('rail.renameFailed', { error: result.error }));
      return;
    }
    if (!send) return;
    try {
      const ack = await send<{ status?: string; projectMeta?: ProjectsList['projectMeta'] }>(MessageType.SET_PROJECT_META, {
        path: environment.mainProject,
        name,
        description: metaFor(projectMeta, environment.mainProject)?.description ?? '',
      });
      if (Array.isArray(ack?.projectMeta)) setProjectMeta(ack.projectMeta);
      if (ack?.status === 'error') throw new Error();
    } catch (error) {
      toast.error(t('rail.renameFailed', { error: error instanceof Error ? error.message : '' }));
    }
  }, [projectMeta, send, setProjectMeta, t, workspaces]);

  /** Takes it off the list. No folder and no chat is deleted, and the question says so. */
  const remove = useCallback(async (environment: Environment) => {
    const confirmed = await confirm({
      title: t('rail.removeConfirmTitle', { name: environment.name }),
      message: environment.workspace
        ? t('rail.removeConfirmWorkspace', { project: workingDirName(environment.mainProject) })
        : t('rail.removeConfirmProject'),
      confirmLabel: t('rail.removeConfirm'),
      cancelLabel: tc('confirmDialog.cancel'),
      variant: 'danger',
    });
    if (!confirmed) return;

    if (environment.workspace) {
      const result = await workspaces?.deleteWorkspace(environment.workspace.id);
      if (result && !result.ok) toast.error(result.error);
      return;
    }
    if (!send) return;
    // First out of the folder: a window standing in a folder lists it again.
    if (isCurrent(environment)) navigate(routeToPath(Route.PROJECT_SELECTOR));
    try {
      const ack = await send<ProjectsAck>(MessageType.HIDE_PROJECT, { path: environment.mainProject });
      if (Array.isArray(ack?.projects)) setProjects(ack.projects);
      if (ack?.status === 'error') throw new Error(ack.error);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }, [confirm, isCurrent, navigate, send, setProjects, t, tc, workspaces]);

  const openChat = () => send && openChatWithoutFolder(send, path => {
    // Known before the window stands in it, so the rail never takes that folder for a project
    // while the folder's own settings are still on their way.
    rememberChatDir(path);
    navigate(withWorkingDir(routeToPath(Route.NEW_SESSION), path));
    onNavigate();
  });

  return { openChat, addProject, openFolder, addFolder, rename, remove, confirmDialog };
}

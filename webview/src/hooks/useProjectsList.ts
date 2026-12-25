import { useEffect, useMemo, useState, type Dispatch, type SetStateAction } from 'react';
import { useChatDir } from '@/components/AppShell/RailModeSwitch';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, isSameWorkingDir } from '@/shared';

/** One row of the PROJECTS_LIST the backend sends, as sent. */
export interface Project {
  name: string;
  path: string;
  sessionCount: number;
  lastModified: string;
  createdAt: string;
}

/** A display-only alias/note overlay for one project (never the real name). */
export interface ProjectMeta {
  path: string;
  name?: string;
  description?: string;
}

export interface ProjectsList {
  projects: Project[];
  setProjects: Dispatch<SetStateAction<Project[]>>;
  homeDir: string | null;
  /** The operating system's login name of the user, or null when the backend sent none (or an empty one). */
  userName: string | null;
  favoritePaths: string[];
  setFavoritePaths: Dispatch<SetStateAction<string[]>>;
  projectMeta: ProjectMeta[];
  setProjectMeta: Dispatch<SetStateAction<ProjectMeta[]>>;
  /** The request is in flight and nothing has arrived yet. */
  isLoading: boolean;
  /** The request itself failed; no PROJECTS_LIST will follow it. */
  loadFailed: boolean;
}

/**
 * The project list the project selector shows: GET_PROJECTS answered by a
 * PROJECTS_LIST push, with the home directory, the user's name, the pins and the
 * display aliases that ride along.
 *
 * One hook for every reader of that list — the selector page and the shell's
 * session rail — so the request and its payload are described once. [enabled]
 * lets a reader that is not on screen (a collapsed rail) hold off the request
 * until it is.
 *
 * The folder of the chats without a project is no project of the user's, so it is
 * left out: nobody starts work on an issue or schedules a task there by choice.
 * The rail, which lists that folder's chats too, asks for it with [withChatFolder].
 */
export function useProjectsList(enabled = true, { withChatFolder = false } = {}): ProjectsList {
  const { send, isConnected, subscribe } = useBridgeContext();
  const chatDir = useChatDir();
  const [listed, setProjects] = useState<Project[]>([]);
  const [homeDir, setHomeDir] = useState<string | null>(null);
  const [userName, setUserName] = useState<string | null>(null);
  const [favoritePaths, setFavoritePaths] = useState<string[]>([]);
  const [projectMeta, setProjectMeta] = useState<ProjectMeta[]>([]);
  const [isLoading, setIsLoading] = useState(enabled);
  // A flag rather than the message, so the text follows a language switch.
  const [loadFailed, setLoadFailed] = useState(false);

  useEffect(() => {
    if (!enabled || !isConnected) return;

    let cancelled = false;
    setIsLoading(true);
    setLoadFailed(false);

    // Subscribe before asking, so the answer cannot arrive unheard.
    const unsubscribe = subscribe(MessageType.PROJECTS_LIST, (message) => {
      if (cancelled) return;
      setProjects((message.payload?.projects as Project[] | undefined) ?? []);
      setHomeDir((message.payload?.homeDir as string | undefined) ?? null);
      // An empty name is as good as none: the backend sends "" when the system gave no login name.
      setUserName((message.payload?.userName as string | undefined) || null);
      setFavoritePaths((message.payload?.favoritePaths as string[] | undefined) ?? []);
      setProjectMeta((message.payload?.projectMeta as ProjectMeta[] | undefined) ?? []);
      setIsLoading(false);
      unsubscribe();
    });

    send(MessageType.GET_PROJECTS, {}).catch(() => {
      if (cancelled) return;
      setLoadFailed(true);
      setIsLoading(false);
      unsubscribe();
    });

    return () => {
      cancelled = true;
      unsubscribe();
    };
  }, [enabled, isConnected, send, subscribe]);

  const leftOut = withChatFolder ? null : chatDir;
  const projects = useMemo(
    () => (leftOut ? listed.filter((project) => !isSameWorkingDir(project.path, leftOut)) : listed),
    [listed, leftOut],
  );

  return {
    projects, setProjects, homeDir, userName, favoritePaths, setFavoritePaths,
    projectMeta, setProjectMeta, isLoading, loadFailed,
  };
}

/**
 * The alias set for [path] if any, keyed by working directory rather than by
 * string equality: an alias is stored as the path was spelled when set, and
 * the same directory can arrive spelled differently later (Windows case, or
 * the other separator).
 */
export function metaFor(projectMeta: ProjectMeta[], path: string): ProjectMeta | undefined {
  return projectMeta.find((entry) => isSameWorkingDir(entry.path, path));
}

/** What the picker shows for [project] — the alias when set, else the real folder name. */
export function displayNameOf(project: Pick<Project, 'name' | 'path'>, projectMeta: ProjectMeta[]): string {
  return metaFor(projectMeta, project.path)?.name || project.name;
}

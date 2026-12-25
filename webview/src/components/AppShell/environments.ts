import { displayNameOf, type Project, type ProjectMeta } from '@/hooks/useProjectsList';
import { Route, routeToPath, sessionToPath, withRootDir, withWorkingDir, withWorkspace } from '@/router/routes';
import { isInsideWorkingDir, isSameWorkingDir, workingDirName } from '@/shared';
import { workspaceHref } from '@/workspaces/links';
import type { Workspace } from '@/workspaces/types';
import { foldText } from '@/utils/textSearch';

/**
 * What the rail lists: a place to work, with a name the user can change and one or
 * more folders. It is either a listed workspace or a known project on its own, and
 * nothing is stored under this word: the two keep their own files and their own
 * messages, and this is how the rail draws them side by side.
 */
export interface Environment {
  /** Stable across renders: `w:<workspace id>`, or `p:<folder path>`. */
  key: string;
  name: string;
  /** Where chats live and commands start. */
  mainProject: string;
  linkedProjects: readonly string[];
  /** The workspace behind it, or null for a project on its own. */
  workspace: Workspace | null;
  /** Newest activity in milliseconds, for the order of the list. */
  lastActive: number;
}

const projectKey = (path: string) => `p:${path}`;
const workspaceKey = (id: string) => `w:${id}`;

function timeOf(value: string | undefined): number {
  const time = value ? new Date(value).getTime() : NaN;
  return Number.isNaN(time) ? 0 : time;
}

interface BuildInput {
  projects: readonly Project[];
  projectMeta: ProjectMeta[];
  favoritePaths: readonly string[];
  /** The workspaces the user sees (never the hidden ones). */
  workspaces: readonly Workspace[];
  /** The folder this window is in, listed even before the project list knows it. */
  currentDir: string | null;
  /** The workspace this window is in, when it is in one. */
  currentWorkspaceId: string | null;
}

/**
 * Every environment, pinned folders first and then the most recently used.
 *
 * A project whose folder became an environment by getting a second folder is not
 * listed a second time: that workspace holds its chats too (`includesProjectChats`).
 */
export function buildEnvironments(input: BuildInput): Environment[] {
  const { projects, projectMeta, favoritePaths, workspaces, currentDir, currentWorkspaceId } = input;
  const activityOf = (path: string) => timeOf(projects.find((project) => isSameWorkingDir(project.path, path))?.lastModified);

  const fromWorkspaces = workspaces.map<Environment>((workspace) => ({
    key: workspaceKey(workspace.id),
    name: workspace.name,
    mainProject: workspace.mainProject,
    linkedProjects: workspace.linkedProjects,
    workspace,
    lastActive: Math.max(activityOf(workspace.mainProject), timeOf(workspace.createdAt)),
  }));
  const isAbsorbed = (path: string) => workspaces.some((workspace) => (
    workspace.includesProjectChats === true && isSameWorkingDir(workspace.mainProject, path)
  ));
  const fromProjects = projects
    .filter((project) => !isAbsorbed(project.path))
    .map<Environment>((project) => ({
      key: projectKey(project.path),
      name: displayNameOf(project, projectMeta),
      mainProject: project.path,
      linkedProjects: [],
      workspace: null,
      lastActive: timeOf(project.lastModified),
    }));

  const all = [...fromWorkspaces, ...fromProjects];
  const windowIsListed = currentWorkspaceId !== null
    || currentDir === null
    || isAbsorbed(currentDir)
    || projects.some((project) => isSameWorkingDir(project.path, currentDir));
  if (!windowIsListed) {
    all.push({
      key: projectKey(currentDir),
      name: displayNameOf({ name: workingDirName(currentDir), path: currentDir }, projectMeta),
      mainProject: currentDir,
      linkedProjects: [],
      workspace: null,
      lastActive: Date.now(),
    });
  }

  const pinned = (environment: Environment) => favoritePaths.some((path) => isSameWorkingDir(path, environment.mainProject));
  return all.sort((a, b) => Number(pinned(b)) - Number(pinned(a)) || b.lastActive - a.lastActive);
}

/** The environment this window is in: its workspace, else the one holding its folder. */
export function findCurrentEnvironment(
  environments: readonly Environment[],
  currentDir: string | null,
  currentWorkspaceId: string | null,
): Environment | null {
  if (currentWorkspaceId) return environments.find((environment) => environment.workspace?.id === currentWorkspaceId) ?? null;
  if (!currentDir) return null;
  const holds = (environment: Environment) => isSameWorkingDir(environment.mainProject, currentDir);
  return environments.find((environment) => environment.workspace === null && holds(environment))
    // The folder has become a workspace, and the window is about to follow it.
    ?? environments.find((environment) => environment.workspace?.includesProjectChats === true && holds(environment))
    ?? null;
}

/** Where "new chat" in [environment] leads. */
export function environmentHref(environment: Environment): string {
  return environment.workspace
    ? workspaceHref(environment.workspace)
    : withWorkingDir(routeToPath(Route.NEW_SESSION), environment.mainProject);
}

/** Where a chat of [environment] opens: in the folder it lives in, with the environment's list beside it. */
export function environmentChatHref(environment: Environment, sessionId: string, dir: string): string {
  const path = withWorkspace(withWorkingDir(sessionToPath(sessionId), dir), environment.workspace?.id ?? null);
  return withRootDir(path, environment.mainProject, dir);
}

/**
 * The environment a chat is listed under: the workspace it belongs to, else the one holding its
 * folder (or, with [includeNested], a folder above it).
 */
export function environmentOfChat(
  environments: readonly Environment[],
  chat: { workingDir: string; workspaceId?: string },
  includeNested: boolean,
): Environment | undefined {
  return (chat.workspaceId ? environments.find((environment) => environment.workspace?.id === chat.workspaceId) : undefined)
    ?? environments.find((environment) => isSameWorkingDir(environment.mainProject, chat.workingDir)
      && (environment.workspace === null || environment.workspace.includesProjectChats === true))
    ?? (includeNested
      ? environments.find((environment) => environment.workspace === null && isInsideWorkingDir(chat.workingDir, environment.mainProject))
      : undefined);
}

/**
 * Words that tell apart environments drawn with the same name: the folders above each
 * one's main folder, as few as differ ("work" for D:\work\app beside D:\old\app).
 * An environment whose name is its own has none.
 */
export function environmentNameHints(environments: readonly Environment[]): Map<string, string> {
  const hints = new Map<string, string>();
  const byName = new Map<string, Environment[]>();
  for (const environment of environments) {
    const name = environment.name.trim().toLowerCase();
    byName.set(name, [...(byName.get(name) ?? []), environment]);
  }
  for (const group of byName.values()) {
    if (group.length < 2) continue;
    const parents = group.map((environment) => environment.mainProject.split(/[\\/]+/u).filter(Boolean).slice(0, -1));
    const longest = Math.max(...parents.map((parts) => parts.length));
    for (let depth = 1; depth <= Math.max(longest, 1); depth += 1) {
      const tails = parents.map((parts) => parts.slice(-depth).join('/'));
      if (new Set(tails.map((tail) => tail.toLowerCase())).size === tails.length || depth >= longest) {
        group.forEach((environment, index) => {
          if (tails[index]) hints.set(environment.key, tails[index]);
        });
        break;
      }
    }
  }
  return hints;
}

const foldPath = (path: string) => foldText(path).replace(/\\/g, '/');

/**
 * Whether [query] names [environment] itself, so its list shows every chat: by the name it has on
 * the rail, the name of one of its folders, or a path that leads to one. A word of the path that
 * every project lies under names none of them.
 */
export function environmentIsNamed(environment: Environment, query: string): boolean {
  const needle = foldPath(query.trim());
  if (!needle) return false;
  return foldText(environment.name).includes(needle)
    || [environment.mainProject, ...environment.linkedProjects]
      .some((folder) => foldPath(needle.includes('/') ? folder : workingDirName(folder)).includes(needle));
}

/** Whether [environment] stays on the rail under [query]: by its name or any part of its folders. */
export function environmentMatches(environment: Environment, query: string): boolean {
  const needle = foldText(query.trim());
  if (!needle) return true;
  return [environment.name, environment.mainProject, ...environment.linkedProjects]
    .some((value) => foldText(value).includes(needle));
}

const EXPANDED_STORAGE_KEY = 'aibridge:shell:rail-expanded';

/** The environments the user left open. A layout preference of this webview, like the rail's width. */
export function readExpandedEnvironments(): Set<string> {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(EXPANDED_STORAGE_KEY) ?? '[]');
    return new Set(Array.isArray(stored) ? stored.filter((key): key is string => typeof key === 'string') : []);
  } catch {
    return new Set();
  }
}

export function persistExpandedEnvironments(keys: ReadonlySet<string>): void {
  try {
    localStorage.setItem(EXPANDED_STORAGE_KEY, JSON.stringify([...keys]));
  } catch {
    // ignore (quota exceeded, privacy mode)
  }
}

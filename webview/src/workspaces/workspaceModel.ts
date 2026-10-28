import { isSameWorkingDir } from '@/shared';
import { projectsOfWorkspace, buildProjects } from './projectTags';
import type { ChatWorkspace, Workspace, WorkspaceProject, WorkspaceSessionMap, WorkspacesSnapshot } from './types';

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

/**
 * One workspace as the backend sent it, or null when it cannot be one (no id or
 * no main project). Unknown keys ride along untouched; the known ones are only
 * given a safe shape, never renamed.
 */
export function parseWorkspace(raw: unknown): Workspace | null {
  if (!isRecord(raw)) return null;
  if (typeof raw.id !== 'string' || raw.id === '') return null;
  if (typeof raw.mainProject !== 'string' || raw.mainProject === '') return null;
  return {
    ...raw,
    id: raw.id,
    name: typeof raw.name === 'string' ? raw.name : '',
    mainProject: raw.mainProject,
    linkedProjects: Array.isArray(raw.linkedProjects)
      ? raw.linkedProjects.filter((path): path is string => typeof path === 'string')
      : [],
    readLinkedClaudeMd: raw.readLinkedClaudeMd !== false,
    createdAt: typeof raw.createdAt === 'string' ? raw.createdAt : '',
    hidden: raw.hidden === true,
  };
}

/** The `{ workspaces, sessions }` body of GET_WORKSPACES and WORKSPACES_UPDATED, tolerating anything else. */
export function parseSnapshot(payload: unknown): WorkspacesSnapshot {
  const body = isRecord(payload) ? payload : {};
  const workspaces = (Array.isArray(body.workspaces) ? body.workspaces : [])
    .map(parseWorkspace)
    .filter((workspace): workspace is Workspace => workspace !== null);
  const sessions: WorkspaceSessionMap = {};
  if (isRecord(body.sessions)) {
    for (const [sessionId, workspaceId] of Object.entries(body.sessions)) {
      if (typeof workspaceId === 'string') sessions[sessionId] = workspaceId;
    }
  }
  return { workspaces, sessions };
}

/**
 * The workspaces a user sees in lists: the rail, the picker and the Projects
 * page. A hidden workspace exists only to keep a chat's link to the project it
 * pulled in, and is never offered as a place to work.
 */
export function visibleWorkspaces(workspaces: readonly Workspace[]): Workspace[] {
  return workspaces.filter((workspace) => !workspace.hidden);
}

/** [workspaces] with [updated] put in its place (or added when new). */
export function upsertWorkspace(workspaces: readonly Workspace[], updated: Workspace): Workspace[] {
  const at = workspaces.findIndex((workspace) => workspace.id === updated.id);
  if (at === -1) return [...workspaces, updated];
  return workspaces.map((workspace, index) => (index === at ? updated : workspace));
}

/** The workspaces without [id], and the session map without its entries. */
export function withoutWorkspace(snapshot: WorkspacesSnapshot, id: string): WorkspacesSnapshot {
  const sessions: WorkspaceSessionMap = {};
  for (const [sessionId, workspaceId] of Object.entries(snapshot.sessions)) {
    if (workspaceId !== id) sessions[sessionId] = workspaceId;
  }
  return { workspaces: snapshot.workspaces.filter((workspace) => workspace.id !== id), sessions };
}

/** The visible workspaces that include [projectPath], as main or linked project. */
export function workspacesContaining(workspaces: readonly Workspace[], projectPath: string): Workspace[] {
  return visibleWorkspaces(workspaces).filter(
    (workspace) =>
      isSameWorkingDir(workspace.mainProject, projectPath)
      || workspace.linkedProjects.some((linked) => isSameWorkingDir(linked, projectPath)),
  );
}

/**
 * [workspaces] whose name, or any project's name or path, contains [query],
 * ignoring case. An empty query keeps them all.
 */
export function filterWorkspaces(workspaces: readonly Workspace[], query: string): Workspace[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return [...workspaces];
  return workspaces.filter((workspace) =>
    [workspace.name, workspace.mainProject, ...workspace.linkedProjects, ...projectsOfWorkspace(workspace).map((p) => p.name)]
      .some((value) => value.toLowerCase().includes(needle)));
}

export interface ChatWorkspaceInput {
  workspaces: readonly Workspace[];
  sessions: WorkspaceSessionMap;
  /** The open chat, or null in a new one. */
  sessionId: string | null;
  /** The workspace the window was opened in (its URL), if any. */
  windowWorkspaceId: string | null;
  /** The workspace a project was just linked into for a chat that has no id yet. */
  newChatWorkspaceId?: string | null;
}

/**
 * The workspace a chat works in, hidden ones included: that is what gives a chat
 * its project tags and its `@` groups.
 *
 * The chat's own mapping decides first (it is what `--resume` will pass); a new
 * chat has none until it sends, so the workspace it was just linked into, and
 * then the workspace its window was opened in, stand in for it.
 */
export function resolveChatWorkspace(input: ChatWorkspaceInput): Workspace | null {
  const { workspaces, sessions, sessionId, windowWorkspaceId, newChatWorkspaceId } = input;
  const find = (id: string | null | undefined) => (id ? workspaces.find((workspace) => workspace.id === id) ?? null : null);

  if (sessionId) {
    const mapped = find(sessions[sessionId]);
    if (mapped) return mapped;
  } else {
    const linked = find(newChatWorkspaceId);
    if (linked) return linked;
  }
  return find(windowWorkspaceId);
}

/** [workspace] with the projects it spans, in colour order. */
export function toChatWorkspace(workspace: Workspace): ChatWorkspace {
  return { workspace, projects: projectsOfWorkspace(workspace) };
}

/**
 * The projects a chat can see: its workspace's, or the one project it runs in.
 * Empty only when the chat has no project at all.
 */
export function chatProjects(chatWorkspace: ChatWorkspace | null, workingDirectory: string | null): WorkspaceProject[] {
  if (chatWorkspace) return chatWorkspace.projects;
  return workingDirectory ? buildProjects([workingDirectory]) : [];
}

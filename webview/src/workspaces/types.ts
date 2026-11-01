/**
 * A workspace as `~/.ai-bridge/workspaces.json` stores it (ARCHITECTURE.md §8, §9.4).
 *
 * The keys are the stored ones and are never renamed here. A main project is the
 * CLI's working directory (its chats live there); the linked projects are passed
 * to the CLI as `--add-dir`. `hidden` marks a workspace that exists only so a chat
 * keeps its link: the UI never lists it, but still tags a chat that is mapped to it.
 */
export interface Workspace {
  id: string;
  name: string;
  mainProject: string;
  linkedProjects: string[];
  readLinkedClaudeMd: boolean;
  createdAt: string;
  hidden: boolean;
  /**
   * The workspace also holds the chats of its main project that no other workspace
   * has, and stands in for that folder in the rail's list: it is what a folder
   * becomes when the user adds a second folder to it. Absent on any other workspace.
   */
  includesProjectChats?: boolean;
}

/** `{ sessionId: workspaceId }`, the whole map as the backend sends it. */
export type WorkspaceSessionMap = Record<string, string>;

/** The body of the GET_WORKSPACES ACK and of the WORKSPACES_UPDATED push. */
export interface WorkspacesSnapshot {
  workspaces: Workspace[];
  sessions: WorkspaceSessionMap;
}

/** What GET_GIT_STATE answers for one project's working tree. */
export interface GitState {
  branch: string | null;
  changedFiles: number;
}

/** One project of a workspace (or of a single-project chat) as the tags and menus draw it. */
export interface WorkspaceProject {
  path: string;
  /** The folder's name, with its parent added when two projects of the workspace share a name. */
  name: string;
  isMain: boolean;
  /** Position in the stable colour order: the main project first, then the linked ones as listed. */
  colorIndex: number;
}

/** A workspace together with the projects it spans, in colour order. */
export interface ChatWorkspace {
  workspace: Workspace;
  projects: WorkspaceProject[];
}

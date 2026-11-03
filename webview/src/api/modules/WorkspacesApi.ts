import type { BridgeClient } from '../bridge/BridgeClient';
import { MessageType } from '@/shared';
import { parseSnapshot, parseWorkspace } from '@/workspaces/workspaceModel';
import type { GitState, Workspace, WorkspaceSessionMap } from '@/workspaces/types';

/** What the backend answers to a type it does not know (the router's error ACK). */
const UNKNOWN_TYPE = /unknown message type/i;

/** Whether a failed request failed because the backend has no handler for the type at all. */
export function isUnsupportedError(error: unknown): boolean {
  return error instanceof Error && UNKNOWN_TYPE.test(error.message);
}

/**
 * The outcome of asking for the workspaces.
 *
 * `unsupported`: the backend does not know the message (a build before the
 * workspace backend); there are no workspaces and asking again will not change
 * that. `failed`: it knows the message and could not answer (a timeout, a
 * dropped connection); what the caller already holds stays.
 */
export type WorkspacesListResult =
  | { status: 'ok'; workspaces: Workspace[]; sessions: WorkspaceSessionMap }
  | { status: 'unsupported' }
  | { status: 'failed'; error: string };

/** The outcome of a call that changes a workspace. */
export type WorkspaceMutationResult =
  | { ok: true; workspace: Workspace }
  | { ok: false; error: string; unsupported?: boolean };

export type WorkspaceDeleteResult = { ok: true } | { ok: false; error: string; unsupported?: boolean };

export interface CreateWorkspaceInput {
  name: string;
  mainProject: string;
  linkedProjects: string[];
  readLinkedClaudeMd?: boolean;
  /** The folder itself is becoming this workspace: it keeps the folder's chats. */
  includesProjectChats?: boolean;
}

export interface UpdateWorkspaceInput {
  id: string;
  name?: string;
  linkedProjects?: string[];
  readLinkedClaudeMd?: boolean;
  /** False: the main project is an environment of its own again, and keeps the chats this workspace never sent. */
  includesProjectChats?: boolean;
}

export interface LinkProjectInput {
  sessionId: string;
  workingDir: string;
  project: string;
  saveAsWorkspace?: boolean;
  name?: string;
}

interface AckBody {
  status?: string;
  error?: string;
  workspace?: unknown;
  workspaces?: unknown;
  sessions?: unknown;
  branch?: unknown;
  changedFiles?: unknown;
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Workspaces API module (ARCHITECTURE.md §9.4).
 *
 * Every call answers instead of throwing: this backend may not know the messages
 * yet, and a screen that asks about workspaces must keep working as a
 * single-project app when it does not. A call that the backend refuses ("Unknown
 * message type") or that fails comes back as a value the caller can read.
 */
export class WorkspacesApi {
  constructor(private bridge: BridgeClient) {}

  /** GET_WORKSPACES: every workspace as stored (hidden ones included) and the whole session map. */
  async list(): Promise<WorkspacesListResult> {
    try {
      const body = await this.bridge.request<AckBody>(MessageType.GET_WORKSPACES, {});
      if (body?.status === 'error') return { status: 'failed', error: body.error ?? 'Could not load the workspaces' };
      const snapshot = parseSnapshot(body);
      return { status: 'ok', ...snapshot };
    } catch (error) {
      if (isUnsupportedError(error)) return { status: 'unsupported' };
      return { status: 'failed', error: messageOf(error) };
    }
  }

  /** CREATE_WORKSPACE. Validation errors come back as `{ ok: false, error }` for the dialog to show. */
  async create(input: CreateWorkspaceInput): Promise<WorkspaceMutationResult> {
    return this.mutate(MessageType.CREATE_WORKSPACE, {
      name: input.name,
      mainProject: input.mainProject,
      linkedProjects: input.linkedProjects,
      ...(input.readLinkedClaudeMd !== undefined ? { readLinkedClaudeMd: input.readLinkedClaudeMd } : {}),
      ...(input.includesProjectChats ? { includesProjectChats: true } : {}),
    });
  }

  /** UPDATE_WORKSPACE: only the fields given change. The main project cannot. */
  async update(input: UpdateWorkspaceInput): Promise<WorkspaceMutationResult> {
    const { id, ...fields } = input;
    const changes: Record<string, unknown> = {};
    for (const [key, value] of Object.entries(fields)) {
      if (value !== undefined) changes[key] = value;
    }
    return this.mutate(MessageType.UPDATE_WORKSPACE, { id, ...changes });
  }

  /** DELETE_WORKSPACE: its chats go back under the main project; nothing on disk is deleted. */
  async remove(id: string): Promise<WorkspaceDeleteResult> {
    try {
      const body = await this.bridge.request<AckBody>(MessageType.DELETE_WORKSPACE, { id });
      if (body?.status === 'error') return { ok: false, error: body.error ?? 'Could not delete the workspace' };
      return { ok: true };
    } catch (error) {
      return { ok: false, error: messageOf(error), ...(isUnsupportedError(error) ? { unsupported: true } : {}) };
    }
  }

  /**
   * LINK_PROJECT: add [project] to the chat. `saveAsWorkspace` and `name` are left
   * off the payload unless given, so the backend's own defaults apply.
   */
  async linkProject(input: LinkProjectInput): Promise<WorkspaceMutationResult> {
    return this.mutate(MessageType.LINK_PROJECT, {
      sessionId: input.sessionId,
      workingDir: input.workingDir,
      project: input.project,
      ...(input.saveAsWorkspace !== undefined ? { saveAsWorkspace: input.saveAsWorkspace } : {}),
      ...(input.name !== undefined ? { name: input.name } : {}),
    });
  }

  /**
   * GET_GIT_STATE: the branch and the number of changed files of one project.
   * Null when it cannot be had (an unknown message, a failure); callers show
   * nothing extra then.
   */
  async getGitState(workingDir: string): Promise<GitState | null> {
    try {
      const body = await this.bridge.request<AckBody>(MessageType.GET_GIT_STATE, { workingDir });
      if (!body || body.status === 'error') return null;
      return {
        branch: typeof body.branch === 'string' && body.branch !== '' ? body.branch : null,
        changedFiles: typeof body.changedFiles === 'number' && Number.isFinite(body.changedFiles) ? body.changedFiles : 0,
      };
    } catch {
      return null;
    }
  }

  private async mutate(type: MessageType, payload: Record<string, unknown>): Promise<WorkspaceMutationResult> {
    try {
      const body = await this.bridge.request<AckBody>(type, payload);
      if (body?.status === 'error') return { ok: false, error: body.error ?? 'The request was refused' };
      const workspace = parseWorkspace(body?.workspace);
      if (!workspace) return { ok: false, error: 'The backend did not return the workspace' };
      return { ok: true, workspace };
    } catch (error) {
      return { ok: false, error: messageOf(error), ...(isUnsupportedError(error) ? { unsupported: true } : {}) };
    }
  }
}

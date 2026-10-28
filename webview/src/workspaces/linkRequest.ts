import type { LinkProjectInput } from '@/api/modules/WorkspacesApi';
import { buildProjects } from './projectTags';
import type { WorkspaceProject } from './types';

interface LinkRequestInput {
  /** The chat's id, or the id reserved for its first send. */
  sessionId: string;
  /** The chat's working directory: its main project. */
  workingDirectory: string;
  /** The chat's projects now (its workspace's), or none when it runs in one project. */
  ownProjects: readonly WorkspaceProject[];
  /** The project being linked. */
  project: WorkspaceProject;
  /** Whether the user ticked "save as a workspace". */
  saveAsWorkspace: boolean;
}

/**
 * The LINK_PROJECT request for adding [project] to a chat.
 *
 * A name is sent only with "save as a workspace": it is what the workspace is
 * called when it was not named by the user, the names of its projects joined with
 * " + " (the backend's own default for a chat in one project, "<main> + <project>",
 * is the same text). Without it the request leaves the name off, so a hidden
 * workspace gets whatever the backend calls it.
 */
export function buildLinkProjectInput(input: LinkRequestInput): LinkProjectInput {
  const { sessionId, workingDirectory, ownProjects, project, saveAsWorkspace } = input;
  const own = ownProjects.length > 0 ? ownProjects : buildProjects([workingDirectory]);
  return {
    sessionId,
    workingDir: workingDirectory,
    project: project.path,
    saveAsWorkspace,
    ...(saveAsWorkspace ? { name: [...own.map((item) => item.name), project.name].join(' + ') } : {}),
  };
}

import { isSameWorkingDir, workingDirName } from '@/shared';
import type { Workspace } from './types';

/** Whether any of [texts] holds [query] (case-insensitive); an empty query matches everything. */
export function matchesQuery(query: string, ...texts: readonly string[]): boolean {
  const needle = query.trim().toLocaleLowerCase();
  return needle === '' || texts.some((text) => text.toLocaleLowerCase().includes(needle));
}

/** A workspace matches by its name or by the name of any project it spans. */
export function workspaceMatches(workspace: Workspace, query: string): boolean {
  const projects = [workspace.mainProject, ...workspace.linkedProjects].map(workingDirName);
  return matchesQuery(query, workspace.name, ...projects);
}

/** The workspaces the picker's search keeps, in their order. */
export function filterWorkspaces(workspaces: readonly Workspace[], query: string): Workspace[] {
  return workspaces.filter((workspace) => workspaceMatches(workspace, query));
}

/** The workspaces that span [projectPath], as its main project or as a linked one (board 2G, "Alan: …"). */
export function workspacesOfProject(workspaces: readonly Workspace[], projectPath: string): Workspace[] {
  return workspaces.filter(
    (workspace) =>
      isSameWorkingDir(workspace.mainProject, projectPath) ||
      workspace.linkedProjects.some((linked) => isSameWorkingDir(linked, projectPath)),
  );
}

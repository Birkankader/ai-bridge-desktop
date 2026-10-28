import { resolveProjectForPath } from './resolveProject';
import type { WorkspaceProject } from './types';

/** The files of one project, in the order they were given. `project` is null for files that lie in none of them. */
export interface ProjectGroup<F> {
  project: WorkspaceProject | null;
  files: F[];
}

/** The project a changed file belongs to: the one containing its path, or the main project for a relative path. */
export function projectOfFile(path: string, projects: readonly WorkspaceProject[]): WorkspaceProject | null {
  const found = resolveProjectForPath(path, projects);
  if (found) return found;
  const absolute = /^([A-Za-z]:[\\/]|\\\\|\/)/.test(path);
  return absolute ? null : (projects.find((project) => project.isMain) ?? projects[0] ?? null);
}

/**
 * [files] grouped by the project that holds them, in the projects' colour order
 * (the main project first). Only projects with files appear; files outside every
 * project are collected in a last group with no project. Files keep their order
 * inside a group.
 */
export function groupFilesByProject<F extends { path: string }>(
  files: readonly F[],
  projects: readonly WorkspaceProject[],
): ProjectGroup<F>[] {
  const byProject = new Map<WorkspaceProject, F[]>();
  const outside: F[] = [];
  for (const file of files) {
    const project = projectOfFile(file.path, projects);
    if (!project) {
      outside.push(file);
      continue;
    }
    const bucket = byProject.get(project);
    if (bucket) bucket.push(file);
    else byProject.set(project, [file]);
  }
  const groups: ProjectGroup<F>[] = [];
  for (const project of projects) {
    const bucket = byProject.get(project);
    if (bucket) groups.push({ project, files: bucket });
  }
  if (outside.length > 0) groups.push({ project: null, files: outside });
  return groups;
}

/** How many of the projects [files] touch; files outside every project count for none. */
export function countProjectsTouched(files: readonly { path: string }[], projects: readonly WorkspaceProject[]): number {
  return groupFilesByProject(files, projects).filter((group) => group.project !== null).length;
}

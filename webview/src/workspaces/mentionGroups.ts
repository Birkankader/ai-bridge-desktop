import { isSameWorkingDir } from '@/shared';
import type { WorkspaceProject } from './types';

/** Files asked for per project of the chat when the `@` menu shows several projects. */
export const MENTION_LIMIT_PER_PROJECT = 10;

/** Files asked for per project that is not linked to the chat. */
export const MENTION_LIMIT_UNLINKED = 5;

/** The unlinked projects searched at most: the pinned ones and the most recently used. */
export const UNLINKED_PROJECT_CAP = 5;

/** The shortest query that searches projects not linked to the chat; a letter or two would match everywhere. */
export const UNLINKED_MIN_QUERY = 2;

/** The part of a known project this module reads (a row of PROJECTS_LIST). */
export interface KnownProject {
  path: string;
  name: string;
  lastModified: string;
}

/**
 * The known projects worth searching for a file the chat cannot see yet: not one
 * of the chat's own projects, the pinned ones first and then the most recently
 * used, no more than [cap]. The cap keeps a long project list from turning one
 * keystroke into dozens of searches.
 */
export function pickUnlinkedCandidates(
  known: readonly KnownProject[],
  favoritePaths: readonly string[],
  chatProjectPaths: readonly string[],
  cap: number = UNLINKED_PROJECT_CAP,
): KnownProject[] {
  const pinned = (project: KnownProject) => favoritePaths.some((favorite) => isSameWorkingDir(favorite, project.path));
  const time = (project: KnownProject) => {
    const value = new Date(project.lastModified).getTime();
    return Number.isNaN(value) ? 0 : value;
  };
  return known
    .filter((project) => !chatProjectPaths.some((own) => isSameWorkingDir(own, project.path)))
    .sort((a, b) => Number(pinned(b)) - Number(pinned(a)) || time(b) - time(a))
    .slice(0, cap);
}

/** [relativePath] under [root], written with the separator the root uses. */
export function joinProjectPath(root: string, relativePath: string): string {
  const separator = root.includes('\\') && !root.includes('/') ? '\\' : '/';
  const base = root.replace(/[\\/]+$/, '');
  const tail = relativePath.replace(/^[\\/]+/, '').split(/[\\/]/).join(separator);
  return `${base}${separator}${tail}`;
}

/**
 * The path a mention inserts. The main project's files keep the relative form
 * they always had (the CLI runs there); another project's files are absolute,
 * since a relative path would be read from the main project.
 */
export function mentionPath(project: WorkspaceProject | undefined, relativePath: string): string {
  if (!project || project.isMain) return relativePath;
  return joinProjectPath(project.path, relativePath);
}

/** A run of consecutive results from one project, for drawing a group header before it. */
export interface MentionGroup {
  project: WorkspaceProject;
  /** Part of the chat's own projects, as opposed to a project offered for linking. */
  inChat: boolean;
  /** Index of the group's first result in the flat list. */
  start: number;
  count: number;
}

/** The group runs of [items] (results that carry the project they came from), in list order. */
export function mentionGroupsOf(
  items: readonly { project?: WorkspaceProject; requiresLink?: boolean }[],
): MentionGroup[] {
  const groups: MentionGroup[] = [];
  items.forEach((item, index) => {
    if (!item.project) return;
    const last = groups[groups.length - 1];
    if (last && last.project === item.project && last.start + last.count === index) {
      last.count += 1;
      return;
    }
    groups.push({ project: item.project, inChat: !item.requiresLink, start: index, count: 1 });
  });
  return groups;
}

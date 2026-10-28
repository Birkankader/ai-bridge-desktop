import { isSameWorkingDir, workingDirName, parentWorkingDir } from '@/shared';
import type { Workspace, WorkspaceProject } from './types';

/** One tag colour: the text on the soft background, and the stronger square used for glyphs and list marks (workspaces-brief.md). */
export interface ProjectTagColor {
  fg: string;
  bg: string;
  mark: string;
}

/**
 * The tag colours, in the order a workspace hands them out.
 *
 * The first three are the brief's (`.p-ab`, `.p-pw`, `.p-pk`); the rest continue
 * the same recipe (a dark ink on a light tint, at least AA between them) for
 * workspaces of more than three projects. The tint stays light in dark themes
 * too: a tag is a small chip with its own ground, not text on the page.
 */
export const PROJECT_TAG_PALETTE: readonly ProjectTagColor[] = [
  { fg: '#17523F', bg: '#E2EFEA', mark: '#1F6B57' },
  { fg: '#1E5A85', bg: '#E4EEF6', mark: '#1E5A85' },
  { fg: '#6B4A12', bg: '#F4ECDD', mark: '#8C6420' },
  { fg: '#7A2E55', bg: '#F6E5EC', mark: '#A23E6E' },
  { fg: '#3A4A8C', bg: '#E6E9F6', mark: '#4A5CB0' },
  { fg: '#4F5B12', bg: '#EEF1DA', mark: '#6F7E1B' },
];

/** The colour of the project at [index] in the stable order; the palette repeats past its end. */
export function projectTagColor(index: number): ProjectTagColor {
  const size = PROJECT_TAG_PALETTE.length;
  return PROJECT_TAG_PALETTE[((index % size) + size) % size];
}

/**
 * The colours of a glyph for a project list: the front square is the first
 * project (the main one), the back square the second. A list of one repeats the
 * first colour, since there is nothing to put behind it.
 */
export function glyphColorsFor(projectCount: number): { back: string; front: string } {
  return {
    front: projectTagColor(0).mark,
    back: projectTagColor(projectCount > 1 ? 1 : 0).mark,
  };
}

/**
 * The names the tags carry for [paths], in order: the folder's own name, with
 * its parent folder added ("app (work)") when two paths of the list would
 * otherwise read the same. Paths that are the same directory spelled
 * differently keep one name.
 */
export function projectLabels(paths: readonly string[]): string[] {
  const names = paths.map((path) => workingDirName(path));
  return paths.map((path, index) => {
    const name = names[index];
    const clash = paths.some((other, at) => at !== index && names[at] === name && !isSameWorkingDir(other, path));
    if (!clash) return name;
    const parent = workingDirName(parentWorkingDir(path));
    return parent ? `${name} (${parent})` : name;
  });
}

/**
 * The projects of [paths] with their colours assigned by position, the way a
 * workspace does it: the first path (the main project) gets the first colour and
 * the others follow in the order given. A path listed twice (or spelled two ways)
 * keeps the colour of its first appearance and is not listed again.
 *
 * The assignment depends on the order alone, so a project keeps its colour in
 * every place it is drawn (rail, header, steps, menus), and adding a project at
 * the end changes no existing colour.
 */
export function buildProjects(paths: readonly string[], firstIsMain = true): WorkspaceProject[] {
  const unique: string[] = [];
  for (const path of paths) {
    if (path && !unique.some((seen) => isSameWorkingDir(seen, path))) unique.push(path);
  }
  const labels = projectLabels(unique);
  return unique.map((path, index) => ({
    path,
    name: labels[index],
    isMain: firstIsMain && index === 0,
    colorIndex: index,
  }));
}

/** The projects of [workspace]: the main project first, then the linked ones in their stored order. */
export function projectsOfWorkspace(workspace: Pick<Workspace, 'mainProject' | 'linkedProjects'>): WorkspaceProject[] {
  return buildProjects([workspace.mainProject, ...workspace.linkedProjects]);
}

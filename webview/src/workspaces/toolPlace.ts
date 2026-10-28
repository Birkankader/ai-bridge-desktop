import { isAbsolutePath, resolveCommandPlace, resolveProjectForPath } from './resolveProject';
import type { WorkspaceProject } from './types';

/** Where one tool call acts, in a workspace. */
export interface ToolPlace {
  /** The project it acts in; null when it reaches outside all of them. */
  project: WorkspaceProject | null;
  /** A shell command: the folder its leading `cd` named, when it has one. */
  dir: string | null;
  /** A shell command without its leading `cd`; the command itself for any other call. */
  shortCommand: string;
  /** A shell command that began with a `cd`. */
  hadCd: boolean;
}

const FILE_TOOLS = new Set(['Read', 'Edit', 'MultiEdit', 'Write', 'NotebookEdit', 'Delete']);
const SEARCH_TOOLS = new Set(['Glob', 'Grep']);
const SHELL_TOOLS = new Set(['Bash', 'PowerShell']);

function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

/** The project the CLI's own working directory is: the main one. */
function mainOf(projects: readonly WorkspaceProject[]): WorkspaceProject | null {
  return projects.find((project) => project.isMain) ?? projects[0] ?? null;
}

/**
 * The project a tool call acts in, or null for calls that act on no place (a web
 * fetch, a sub-agent, an MCP tool).
 *
 * A file tool acts where its path is: the project containing it, by the longest
 * matching prefix. A relative path (and a search with no path) is the CLI's own
 * directory, the main project. A shell command acts where its leading
 * `cd "<path>" &&` goes, else in the main project.
 */
export function placeOfToolUse(
  name: string,
  input: Record<string, unknown> | undefined,
  projects: readonly WorkspaceProject[],
): ToolPlace | null {
  if (projects.length === 0) return null;
  const main = mainOf(projects);
  const args = input ?? {};

  if (SHELL_TOOLS.has(name)) {
    const command = text(args.command);
    const place = resolveCommandPlace(command, projects, main);
    return { project: place.project, dir: place.dir, shortCommand: place.shortCommand, hadCd: place.hadCd };
  }

  if (FILE_TOOLS.has(name) || SEARCH_TOOLS.has(name)) {
    const path = FILE_TOOLS.has(name) ? text(args.file_path) || text(args.notebook_path) || text(args.path) : text(args.path);
    if (path && isAbsolutePath(path)) {
      return { project: resolveProjectForPath(path, projects), dir: null, shortCommand: '', hadCd: false };
    }
    return { project: main, dir: null, shortCommand: '', hadCd: false };
  }

  return null;
}

import { isInsideWorkingDir, isSameWorkingDir, normalizeWorkingDirPath } from '@/shared';

/** The part of a project the resolvers need: where it lives. */
export interface PlacedProject {
  path: string;
}

/** Whether [path] is written as an absolute path: a drive letter, a UNC share, or a leading slash. */
export function isAbsolutePath(path: string): boolean {
  return /^[A-Za-z]:[\\/]/.test(path) || path.startsWith('\\\\') || path.startsWith('/');
}

function isWindowsPath(path: string): boolean {
  return /^[A-Za-z]:[\\/]/.test(path) || path.startsWith('\\\\') || path.includes('\\');
}

/** Whether [path] is [project] itself or something below it, compared on whole segments. */
function isInProject(path: string, project: string): boolean {
  return isSameWorkingDir(path, project) || isInsideWorkingDir(path, project);
}

/**
 * The project that contains [filePath]: the longest matching project path wins,
 * so a project nested inside another is found rather than its parent.
 *
 * Paths are compared on whole segments (`D:\a\b` is not a prefix of `D:\a\bc`),
 * with separators and, for Windows paths, letter case ignored — the same rules
 * the working-directory helpers apply everywhere else. A relative path names
 * nothing here (null): relative to what is the caller's to say, and the CLI says
 * "the main project".
 */
export function resolveProjectForPath<T extends PlacedProject>(filePath: string, projects: readonly T[]): T | null {
  if (!filePath || !isAbsolutePath(filePath)) return null;
  let best: T | null = null;
  let bestLength = -1;
  for (const project of projects) {
    if (!project.path || !isInProject(filePath, project.path)) continue;
    const length = normalizeWorkingDirPath(project.path).length;
    if (length > bestLength) {
      best = project;
      bestLength = length;
    }
  }
  return best;
}

/** `/d/Projects/x` (Git Bash on Windows) as `D:/Projects/x`; anything else is returned as it was. */
function fromMsysPath(path: string): string {
  const match = /^\/([A-Za-z])(?:\/(.*))?$/.exec(path);
  return match ? `${match[1].toUpperCase()}:/${match[2] ?? ''}` : path;
}

/** [relative] joined onto [base] with `.` and `..` segments folded away. */
function joinPath(base: string, relative: string): string {
  const parts = normalizeWorkingDirPath(base).split('/');
  for (const segment of relative.replace(/\\/g, '/').split('/')) {
    if (segment === '' || segment === '.') continue;
    if (segment === '..') {
      if (parts.length > 1) parts.pop();
    } else {
      parts.push(segment);
    }
  }
  return parts.join('/');
}

/** A leading `cd`, split off a shell command. */
export interface CdPrefix {
  /** The directory as the command wrote it (quotes removed). */
  dir: string;
  /** What runs after the `cd`, without the joining `&&` or `;`. */
  rest: string;
}

const CD_PREFIX = /^\s*cd\s+(?:\/d\s+)?(?:"([^"]*)"|'([^']*)'|([^\s;&|"']+))\s*(?:&&|;)\s*([\s\S]+)$/;

/**
 * The `cd <dir> &&` (or `cd <dir>;`) a command starts with, or null.
 *
 * Quoted with double or single quotes, or bare; `cd /d` (cmd) is accepted. Only
 * a leading `cd` counts: one in the middle of a pipeline runs somewhere the
 * command does not start from, and guessing there would name the wrong place.
 */
export function parseCdPrefix(command: string): CdPrefix | null {
  const match = CD_PREFIX.exec(command);
  if (!match) return null;
  const dir = match[1] ?? match[2] ?? match[3] ?? '';
  const rest = match[4].trim();
  if (!dir || !rest) return null;
  return { dir, rest };
}

/** Where a shell command runs, and what it runs once the `cd` is taken off. */
export interface CommandPlace<T extends PlacedProject> {
  /** The project it runs in; null when the command cd's to a folder none of the projects contains. */
  project: T | null;
  /** The directory the command's `cd` named, resolved when relative; null without a `cd`. */
  dir: string | null;
  /** The command without its leading `cd`. */
  shortCommand: string;
  /** The command began with a `cd`. */
  hadCd: boolean;
}

/**
 * The place a shell command will run: the project its leading `cd` goes to, or
 * [main] (the CLI's working directory) when it does not start with one.
 *
 * A relative `cd` is taken from the main project; a Git Bash `/d/...` path is read
 * as the Windows drive it stands for when the projects are on Windows.
 */
export function resolveCommandPlace<T extends PlacedProject>(
  command: string,
  projects: readonly T[],
  main: T | null = projects[0] ?? null,
): CommandPlace<T> {
  const cd = parseCdPrefix(command);
  if (!cd) return { project: main, dir: null, shortCommand: command, hadCd: false };

  let dir = cd.dir;
  const onWindows = projects.some((project) => isWindowsPath(project.path));
  if (onWindows) dir = fromMsysPath(dir);
  if (!isAbsolutePath(dir) && main) dir = joinPath(main.path, dir);

  return { project: resolveProjectForPath(dir, projects), dir, shortCommand: cd.rest, hadCd: true };
}

/** The first line of a command, for a summary that has one line to spend. */
export function firstCommandLine(command: string): string {
  const line = command.split('\n').find((part) => part.trim() !== '') ?? '';
  return line.trim();
}

import type { PullRequestRef } from './useWork';

/**
 * The folders the user chose by hand to review a repository's pull requests in, by repository
 * (`PRJ/app`), so a folder outside the project list is offered again on the next pull request of
 * that repository. Per window and per machine only: a convenience, never a setting. The core still
 * checks each folder when a review starts.
 */
const STORAGE_KEY = 'aibridge:reviewFolders';
/** Folders kept per repository, the newest first. */
const KEPT = 5;

type Stored = Record<string, string[]>;

function repositoryOf(ref: PullRequestRef): string {
  return `${ref.projectKey}/${ref.slug}`;
}

function readAll(): Stored {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : {};
    return parsed && typeof parsed === 'object' && !Array.isArray(parsed) ? parsed as Stored : {};
  } catch {
    return {};
  }
}

/** The folders chosen before for this pull request's repository. */
export function rememberedFolders(ref: PullRequestRef): string[] {
  const list = readAll()[repositoryOf(ref)];
  return Array.isArray(list) ? list.filter((path): path is string => typeof path === 'string' && path.length > 0) : [];
}

/** Keep a chosen folder first in this repository's list; the answer is the new list. */
export function rememberFolder(ref: PullRequestRef, path: string): string[] {
  const list = [path, ...rememberedFolders(ref).filter(each => each !== path)].slice(0, KEPT);
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ ...readAll(), [repositoryOf(ref)]: list }));
  } catch {
    // Storage refused (private window, quota): the folder is still offered in this window.
  }
  return list;
}

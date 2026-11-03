import type { GitFileStatus } from '@/shared';
import type { SessionFileChange } from './sessionChanges';

function comparable(path: string): string {
  return path.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
}

function isAbsolute(path: string): boolean {
  return /^(?:[a-zA-Z]:)?[\\/]/.test(path);
}

/**
 * The files `git status` lists that the conversation's own edits do not: what commands changed, what
 * the user changed, what was already uncommitted. Git cannot say which, so nothing here claims it.
 * Paths are told apart without regard to case or slashes; a file listed by both is the conversation's.
 */
export function filesBeyondConversation(
  files: readonly GitFileStatus[],
  root: string,
  changes: readonly SessionFileChange[],
  workingDirectory: string | null,
): GitFileStatus[] {
  const known = new Set(
    changes
      .filter((change) => change.status !== 'rejected')
      .map((change) => comparable(isAbsolute(change.path) || !workingDirectory ? change.path : `${workingDirectory}/${change.path}`)),
  );
  return files.filter((file) => !known.has(comparable(`${root}/${file.path}`)));
}

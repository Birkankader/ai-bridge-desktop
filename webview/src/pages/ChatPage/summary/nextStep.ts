import type { GitSummaryAnswer } from '@/shared';

/** What a branch waits for next. Exactly one, or none when everything is where it belongs. */
export type NextStep =
  | { kind: 'resolve'; files: number }
  | { kind: 'commit' }
  | { kind: 'push'; commits: number }
  | { kind: 'pullRequest' };

/** The branch a base names without its remote: `origin/main` → `main`. A main branch here has no slash. */
export function withoutRemote(name: string): string {
  return name.slice(name.indexOf('/') + 1);
}

/**
 * The one step the summary offers as its button: conflicts first, then what is not committed, then
 * what is not on the remote, then the pull request. A branch that is the main one gets no pull
 * request, and a repository without a remote no push.
 */
export function nextStep(summary: GitSummaryAnswer): NextStep | null {
  const unmerged = summary.unmerged ?? 0;
  if (unmerged > 0) return { kind: 'resolve', files: unmerged };
  if ((summary.files ?? 0) > 0) return { kind: 'commit' };
  if (!summary.remote || !summary.head || summary.detached || !summary.branch) return null;
  const beyond = summary.base?.ahead ?? 0;
  if (summary.upstream) {
    if ((summary.ahead ?? 0) > 0) return { kind: 'push', commits: summary.ahead ?? 0 };
  } else {
    // Never pushed: with nothing of its own there is nothing to push yet.
    return beyond > 0 ? { kind: 'push', commits: beyond } : null;
  }
  const isMain = !!summary.base && withoutRemote(summary.base.name) === summary.branch;
  return beyond > 0 && !isMain ? { kind: 'pullRequest' } : null;
}

import { useEffect, type RefObject } from 'react';
import type { BitbucketPullRequest, BitbucketReviewView, JiraIssue } from '@/shared';

/** Case and accents do not count, and a Turkish keyboard's dotless ı finds an English i. */
export function fold(text: string): string {
  return text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replace(/ı/g, 'i');
}

/** The words of what the user typed, folded; none when the field is empty. */
export function wordsOf(text: string): string[] {
  return fold(text).split(/\s+/).filter(Boolean);
}

/** Whether every word is somewhere in one of the texts. */
export function allIn(words: readonly string[], texts: Array<string | null | undefined>): boolean {
  if (words.length === 0) return true;
  const haystack = fold(texts.filter(Boolean).join('\n'));
  return words.every(word => haystack.includes(word));
}

/**
 * Whether a card stays on the board under the quick filter: every word is in its key, summary,
 * assignee, type, priority or status. Only what the card already holds is read; Jira is not asked.
 */
export function issueMatches(issue: JiraIssue, words: string[]): boolean {
  const fields = issue.fields ?? {};
  return allIn(words, [
    issue.key,
    fields.summary,
    fields.assignee?.displayName,
    fields.assignee?.name,
    fields.issuetype?.name,
    fields.priority?.name,
    fields.status?.name,
  ]);
}

/** Whether a pull request stays in its list: every word is in its title, place, number, branches, author or reviewers. */
export function pullRequestMatches(pullRequest: BitbucketPullRequest, words: string[]): boolean {
  const repository = pullRequest.toRef?.repository;
  return allIn(words, [
    pullRequest.title,
    `#${pullRequest.id}`,
    repository?.project?.key && repository.slug ? `${repository.project.key}/${repository.slug}` : repository?.slug,
    pullRequest.fromRef?.displayId,
    pullRequest.toRef?.displayId,
    pullRequest.author?.user?.displayName,
    pullRequest.author?.user?.name,
    ...(pullRequest.reviewers ?? []).flatMap(each => [each.user?.displayName, each.user?.name]),
  ]);
}

/** How the pull request lists are ordered. */
export type PullRequestSort = 'updated' | 'created' | 'score';
export const PULL_REQUEST_SORTS: readonly PullRequestSort[] = ['updated', 'created', 'score'];
const SORT_KEY = 'aibridge:board:prSort';

/** The order the user last chose: a per-window convenience; anything missing or odd means `updated`. */
export function readPullRequestSort(): PullRequestSort {
  try {
    const stored = localStorage.getItem(SORT_KEY);
    return PULL_REQUEST_SORTS.find(each => each === stored) ?? 'updated';
  } catch {
    return 'updated';
  }
}

export function writePullRequestSort(sort: PullRequestSort): void {
  try {
    localStorage.setItem(SORT_KEY, sort);
  } catch {
    // Storage refused (private window, quota): the order still holds in this window.
  }
}

const time = (value: number | undefined) => (typeof value === 'number' ? value : 0);

/**
 * The pull requests in the chosen order: the latest change first, the one opened longest ago first,
 * or the lowest score of the agent's review first (pull requests without a score after the rest).
 * Ties keep the latest change first, then Bitbucket's own order.
 */
export function sortPullRequests(
  list: BitbucketPullRequest[],
  sort: PullRequestSort,
  scoreOf: (pullRequest: BitbucketPullRequest) => number | null,
): BitbucketPullRequest[] {
  const byUpdate = (a: BitbucketPullRequest, b: BitbucketPullRequest) => time(b.updatedDate) - time(a.updatedDate);
  const indexed = list.map((pullRequest, index) => ({ pullRequest, index }));
  indexed.sort((a, b) => {
    let order = 0;
    if (sort === 'created') {
      order = time(a.pullRequest.createdDate) - time(b.pullRequest.createdDate);
    } else if (sort === 'score') {
      const left = scoreOf(a.pullRequest);
      const right = scoreOf(b.pullRequest);
      order = left === null && right === null ? 0 : left === null ? 1 : right === null ? -1 : left - right;
    }
    return order || byUpdate(a.pullRequest, b.pullRequest) || a.index - b.index;
  });
  return indexed.map(each => each.pullRequest);
}

/** The score of a pull request's saved review, by the key its review is kept under. */
export function scoreFrom(reviews: Record<string, BitbucketReviewView> | undefined, key: string | null): number | null {
  const score = key ? reviews?.[key]?.review?.score : undefined;
  return typeof score === 'number' ? score : null;
}

function typing(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName);
}

/**
 * `/` takes the user to a search field of the page, as on many boards, unless they are typing
 * somewhere or a dialog is open over the page.
 */
export function useSlashToFocus(field: RefObject<HTMLInputElement>, enabled = true) {
  useEffect(() => {
    if (!enabled) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== '/' || event.ctrlKey || event.metaKey || event.altKey || event.defaultPrevented) return;
      if (typing(event.target) || document.querySelector('[aria-modal="true"]')) return;
      if (!field.current || field.current.disabled) return;
      event.preventDefault();
      field.current.focus();
      field.current.select();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [field, enabled]);
}

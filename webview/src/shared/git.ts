import type { BitbucketExplanation, BitbucketExplanationView } from './atlassian';

/** What the Git panel and the review's working tree section read from the core (`handlers/git.rs`). */

/** One path `git status` lists. `index` and `worktree` are its XY letters, `.` meaning unchanged. */
export interface GitFileStatus {
  path: string;
  /** The name it had before a rename or copy. */
  origPath: string | null;
  index: string;
  worktree: string;
  kind: 'changed' | 'untracked' | 'unmerged';
}

export interface GitStatusAnswer {
  status: 'ok' | 'error';
  /** The tool's own words when it failed. */
  error?: string;
  /** `git_missing` when no `git` is on PATH; the words are then ours and are translated. */
  reason?: string;
  /** False for a folder git does not call a repository; `message` is what git said. */
  repository?: boolean;
  message?: string;
  /** The repository's top level. Paths are relative to it, and every later request names it. */
  root?: string;
  branch?: string | null;
  detached?: boolean;
  upstream?: string | null;
  ahead?: number;
  behind?: number;
  files?: GitFileStatus[];
}

/** How far the working tree and its branch are, for the summary beside a chat (`handlers/git_summary.rs`). */
export interface GitSummaryAnswer {
  status: 'ok' | 'error';
  error?: string;
  /** `git_missing` when no `git` is on PATH. */
  reason?: string;
  /** False for a folder git does not call a repository. */
  repository?: boolean;
  message?: string;
  root?: string;
  branch?: string | null;
  detached?: boolean;
  /** The commit the folder is at; null in a repository without one. */
  head?: string | null;
  upstream?: string | null;
  ahead?: number;
  behind?: number;
  /** Whether the repository has a remote to push to. */
  remote?: boolean;
  /** Files that differ from the last commit, the ones git does not track yet included. */
  files?: number;
  /** The ones of them with a conflict to resolve. */
  unmerged?: number;
  added?: number;
  removed?: number;
  /** Some new files were too many or too large to count: `added` is a part. */
  partly?: boolean;
  /** The branch this one left, and the commits each has beyond the other. */
  base?: { name: string; ahead: number; behind: number } | null;
}

export interface GitBranchesAnswer {
  status: 'ok' | 'error';
  error?: string;
  reason?: string;
  repository?: boolean;
  current?: string | null;
  /** The branch the current one most likely left. */
  base?: string | null;
  branches?: string[];
}

export type GitDiffSide = 'staged' | 'unstaged' | 'untracked';

export interface GitDiffAnswer {
  status: 'ok' | 'error';
  error?: string;
  /** `git diff`'s own text. */
  diff?: string;
  /** More output than was read: what is here is the start of it. */
  truncated?: boolean;
}

export interface GitActionAnswer {
  status: 'ok' | 'error';
  /** `git_missing` or `gh_missing` when the program is not on PATH. */
  reason?: string;
  /** What the tool printed when it failed. */
  error?: string;
  /** What the tool printed when it worked. */
  output?: string;
  /** The pull request `gh` created. */
  url?: string;
}

export interface GitCommitMessageAnswer {
  status: 'ok' | 'error';
  message?: string;
  error?: string;
}

/** One comment of a review of the working tree, as the core read the reviewer's reply. */
export interface GitReviewDraft {
  text: string;
  /** `bug`, `risk`, `nit` or `unused`, as the reviewer wrote it. */
  severity?: string;
  /** Where in the diff: a changed file and, when the diff shows it, a line on one side. */
  anchor?: {
    path: string;
    line?: number;
    lineType?: 'ADDED' | 'REMOVED' | 'CONTEXT';
    fileType?: 'TO' | 'FROM';
  };
}

/** `REVIEW_GIT_CHANGES`'s review: scored and judged as the Board scores a pull request. */
export interface GitReview {
  /** 0 to 100: how ready the change is. */
  score: number;
  verdict: 'ready' | 'changes' | 'blocked';
  summary: string;
  drafts: GitReviewDraft[];
  /** How many changed files the reviewer was shown. */
  files: number;
  /** Changed files left out: their names say they hold secrets, or the agent may not read them. */
  withheld: string[];
  durationMs: number;
}

export interface GitReviewAnswer {
  status: 'ok' | 'error';
  review?: GitReview;
  /** `git_missing` when git is not on PATH. */
  reason?: string;
  error?: string;
}

/** One commit of the history (`handlers/git_history.rs`). */
export interface GitCommit {
  sha: string;
  parents: string[];
  author: string;
  /** ISO 8601, with the author's own offset. */
  date: string;
  /** Its names as `git log --decorate` writes them: `HEAD -> main`, `origin/main`, `tag: v1`. */
  refs: string[];
  subject: string;
}

export interface GitHistoryAnswer {
  status: 'ok' | 'error';
  commits?: GitCommit[];
  more?: boolean;
  /** `git_missing` when git is not on PATH. */
  reason?: string;
  error?: string;
}

export interface GitCommitAnswer {
  status: 'ok' | 'error';
  message?: string;
  /** As git printed it, one `diff --git` after another. */
  diff?: string;
  /** The diff is longer than what came. */
  truncated?: boolean;
  reason?: string;
  error?: string;
}

/** The sides of [file] that have a diff of their own. */
export function gitDiffSides(file: GitFileStatus): GitDiffSide[] {
  if (file.kind === 'untracked') return ['untracked'];
  const sides: GitDiffSide[] = [];
  if (file.index !== '.') sides.push('staged');
  if (file.worktree !== '.') sides.push('unstaged');
  return sides;
}

export type GitChangesScope = 'branch' | 'uncommitted';

/**
 * The app's explanation of a development without a pull request, as `~/.ai-bridge/change-explanations/`
 * keeps it: a pull request's, with what was compared in place of the author and the commit.
 */
export interface GitChangesExplanation extends BitbucketExplanation {
  /** The name of the repository's folder, and its path. */
  folder?: string;
  root?: string;
  scope?: GitChangesScope;
  /** The commit it was compared with, and the files that were explained. */
  base?: string;
  tree?: string;
  /** Changed files that were not read: they may hold secrets or are closed to the agent. */
  withheld?: string[];
  /** Changed files that were not read because of their size. */
  tooLarge?: string[];
  /** The change was longer than what was read of it. */
  partly?: boolean;
}

/** Where it stands: `GIT_CHANGES_EXPLANATION_CHANGED` and the answers. */
export interface GitChangesExplanationView extends BitbucketExplanationView {
  explanation: GitChangesExplanation | null;
}

export interface GitChangesExplanationAnswer {
  explanation: GitChangesExplanationView;
  root: string;
  folder: string;
  /** Null on a detached `HEAD`. */
  branch: string | null;
}

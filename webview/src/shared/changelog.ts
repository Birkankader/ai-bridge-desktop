/**
 * The changelog of a project, as the core's `changelog` module answers it (`GET_CHANGELOG` and
 * every request that changes something). An entry is written soon after each development lands on
 * the followed branch; a release is the stretch of history between two release commits.
 */

/** The release that is not made yet: what landed since the newest release commit. */
export const UNRELEASED = 'unreleased';

/** The headings of the page, in its order. Mirrors `changelog::page::KINDS` in the Rust core. */
export const CHANGELOG_KINDS = ['feature', 'improvement', 'fix', 'other'] as const;
export type ChangelogKind = (typeof CHANGELOG_KINDS)[number];

/** The languages an entry can be written in. Mirrors `changelog::page::LANGUAGES`. */
export const CHANGELOG_LANGUAGES = ['Turkish', 'English'] as const;
export type ChangelogLanguage = (typeof CHANGELOG_LANGUAGES)[number];

/** The most characters an entry holds. Mirrors `changelog::MAX_TEXT`. */
export const CHANGELOG_MAX_TEXT = 2000;

export type ChangelogMark = 'send' | 'skip';

/** A project with a changelog. `folder` is what its requests name as `workingDir`. */
export interface ChangelogProjectRef {
  id: string;
  folder: string;
  name: string;
}

/** The Confluence page each release's page goes under. */
export interface ConfluencePageRef {
  id: string;
  title: string;
  space: string;
  url: string;
}

export interface ChangelogProject extends ChangelogProjectRef {
  /** The app writes an entry for each new development by itself. */
  following: boolean;
  /** The branch releases come from, or null in a repository that is on none. */
  branch: string | null;
  branches: string[];
  language: ChangelogLanguage;
  /** How a release commit's subject reads, with `{version}`; null means the usual ones. */
  releasePattern: string | null;
  parent: ConfluencePageRef | null;
  /** Why the history could not be read; the settings can still be changed. */
  problem: string | null;
}

/** The page of a release that was sent. */
export interface ChangelogSent {
  pageId: string;
  title: string;
  url: string;
  sentAt: string;
  entries: number;
}

export interface ChangelogRelease {
  key: string;
  /** Null for what is unreleased. */
  version: string | null;
  date: string | null;
  subject: string | null;
  count: number;
  /** Developments past the most the app lists for one release. */
  leftOut: number;
  /** Entries without the user's mark; null for an older release that is not the chosen one. */
  undecided: number | null;
  sent: ChangelogSent | null;
}

/**
 * `waiting` and `writing`: its text is on the way. `missing`: nobody asked for it yet. `cancelled`:
 * it was taken back within the same release.
 */
export type ChangelogEntryState = 'written' | 'writing' | 'waiting' | 'cancelled' | 'failed' | 'missing';

/** One development: a commit of the followed branch, or a merged pull request as one. */
export interface ChangelogEntry {
  commit: string;
  subject: string;
  author: string;
  date: string;
  /** How many commits it merged; 0 for a plain commit. */
  merged: number;
  cancelled: boolean;
  issues: string[];
  state: ChangelogEntryState;
  error: string | null;
  kind: ChangelogKind | null;
  text: string;
  /** What the model would do with it, and why it would leave it out. */
  suggest: ChangelogMark | null;
  reason: string | null;
  /** The user's word. Only an entry marked `send` reaches Confluence. */
  mark: ChangelogMark | null;
}

export interface ChangelogView {
  /** The projects whose changelog is kept. */
  projects: ChangelogProjectRef[];
  /** Null when no folder was asked about. */
  project: ChangelogProject | null;
  /** The unreleased part first, then the releases, newest first. */
  releases?: ChangelogRelease[];
  /** The key of the release `entries` belongs to. */
  release?: string;
  entries?: ChangelogEntry[];
}

/** One entry's changes in `UPDATE_CHANGELOG_ENTRIES`; what is left out stays. */
export interface ChangelogEntryChange {
  commit: string;
  mark?: ChangelogMark | null;
  text?: string;
  kind?: ChangelogKind;
  issues?: string[];
}

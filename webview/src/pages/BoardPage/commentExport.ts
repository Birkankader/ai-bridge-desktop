import type { TFunction } from 'i18next';
import type { BitbucketActivity, BitbucketComment, BitbucketPullRequest } from '@/shared';
import type { Draft, Review } from './reviewDrafts';
import type { PullRequestRef } from './useWork';

/**
 * One comment the user can tick for the PDF: a Bitbucket comment or reply as the activity gave it,
 * or a draft of the app's review as the window holds it (its edits included). The fix in a chat
 * also offers each failed build of the branch's latest commit, as a `build` entry.
 */
export interface ExportEntry {
  /** `comment:<Bitbucket id>`, `draft:<the window's number>` or `build:<the build's key>`. */
  id: string;
  kind: 'comment' | 'draft' | 'build';
  /** A build's name. */
  author: string;
  /** A build's page on its build server, as Bitbucket gave it. */
  url?: string;
  /** Milliseconds, as Bitbucket gives them, or the review's ISO time. */
  date?: number | string;
  path?: string;
  line?: number;
  /** A draft's severity (`bug`, `risk`, `nit` or the reviewer's own word). */
  severity?: string;
  text: string;
  /** 0 for a comment, 1 and more for the replies under it. */
  depth: number;
  /** The draft was posted to Bitbucket from this window. */
  posted?: boolean;
  /** Somebody already said what the draft says, in a comment on the pull request. */
  said?: boolean;
  /** The comment's thread was resolved on Bitbucket (its `state` or `threadResolved`). */
  resolved?: boolean;
  /** The id of the entry the thread starts with: its own for a comment or a draft. */
  thread: string;
}

/** The document `EXPORT_BITBUCKET_PULL_REQUEST_COMMENTS` lays out as a PDF. */
export interface CommentDocument {
  title: string;
  facts: Array<{ label: string; value: string }>;
  sections: Array<{ heading: string; items: Array<{ author: string; details: string[]; text: string; depth: number }> }>;
  pageLabel: string;
}

function nameOf(user: { displayName?: string; name: string } | undefined): string {
  return user?.displayName ?? user?.name ?? '—';
}

/**
 * Every comment the activity carries, each reply under the comment it answers, in the order the page
 * shows them, then the review's drafts. A reply sits on the same file and line as its thread.
 */
export function exportEntries(activities: BitbucketActivity[], review: Review | null, reviewer: string): ExportEntry[] {
  const entries: ExportEntry[] = [];
  const thread = (comment: BitbucketComment, depth: number, root: string, resolved: boolean, path?: string, line?: number) => {
    entries.push({
      id: `comment:${comment.id}`,
      kind: 'comment',
      author: nameOf(comment.author),
      date: comment.createdDate,
      path,
      line,
      text: comment.text ?? '',
      depth,
      resolved: resolved || undefined,
      thread: root,
    });
    for (const reply of comment.comments ?? []) thread(reply, depth + 1, root, resolved, path, line);
  };
  for (const activity of activities) {
    if (activity.action !== 'COMMENTED' || !activity.comment) continue;
    const anchor = activity.commentAnchor;
    const comment = activity.comment;
    thread(comment, 0, `comment:${comment.id}`, isResolved(comment), anchor?.path || undefined, anchor?.path ? anchor.line : undefined);
  }
  for (const draft of review?.drafts ?? []) entries.push(draftEntry(draft, review, reviewer));
  return entries;
}

/** Bitbucket Data Center says a thread is resolved on its first comment, in one of two words. */
function isResolved(comment: BitbucketComment): boolean {
  return comment.state === 'RESOLVED' || comment.threadResolved === true;
}

function draftEntry(draft: Draft, review: Review | null, reviewer: string): ExportEntry {
  return {
    id: `draft:${draft.id}`,
    kind: 'draft',
    author: reviewer,
    date: review?.reviewedAt,
    path: draft.anchor?.path,
    line: draft.anchor?.path ? draft.anchor.line : undefined,
    severity: draft.severity,
    text: draft.text,
    depth: 0,
    posted: draft.posted,
    said: draft.said ? true : undefined,
    thread: `draft:${draft.id}`,
  };
}

export function entryDate(date: number | string | undefined, language: string): string {
  if (date === undefined || date === '') return '';
  const value = new Date(date);
  return Number.isNaN(value.getTime()) ? String(date) : value.toLocaleString(language);
}

/** A severity in the user's words, the reviewer's own word when the app has none for it. */
export function severityLabel(t: TFunction, severity: string): string {
  return t(`review.severity.${severity}`, { defaultValue: severity });
}

/**
 * The ticked entries as the PDF's document, in the user's language: the pull request's title, where
 * it is and its branches, when it was exported, and each comment with its author, date, file and
 * line, and, for a draft, its severity.
 */
export function commentDocument(options: {
  t: TFunction;
  language: string;
  ref: PullRequestRef;
  pullRequest: BitbucketPullRequest;
  url: string | null;
  review: Review | null;
  entries: ExportEntry[];
  chosen: ReadonlySet<string>;
  now: Date;
}): { fileName: string; document: CommentDocument } {
  const { t, language, ref, pullRequest, url, review, entries, chosen, now } = options;
  const picked = entries.filter(entry => chosen.has(entry.id));
  const item = (entry: ExportEntry) => {
    const details = [entryDate(entry.date, language)];
    if (entry.path) {
      details.push(entry.line ? t('export.placeLine', { path: entry.path, line: entry.line }) : t('export.placeFile', { path: entry.path }));
    } else if (entry.kind === 'draft') {
      details.push(t('export.onPullRequest'));
    }
    if (entry.severity) details.push(t('export.severity', { severity: severityLabel(t, entry.severity) }));
    if (entry.posted) details.push(t('export.posted'));
    else if (entry.said) details.push(t('export.said'));
    return { author: entry.author, details: details.filter(Boolean), text: entry.text, depth: entry.depth };
  };
  const comments = picked.filter(entry => entry.kind === 'comment').map(item);
  const drafts = picked.filter(entry => entry.kind === 'draft').map(item);

  const facts: CommentDocument['facts'] = [
    { label: t('export.repository'), value: `${ref.projectKey}/${ref.slug}` },
    { label: t('export.number'), value: `#${ref.id}` },
    { label: t('export.branches'), value: t('export.branchesValue', { from: pullRequest.fromRef.displayId, to: pullRequest.toRef.displayId }) },
    { label: t('export.state'), value: t(`pr.state.${pullRequest.state}`, { defaultValue: pullRequest.state }) },
  ];
  if (pullRequest.author) facts.push({ label: t('export.author'), value: nameOf(pullRequest.author.user) });
  if (url) facts.push({ label: t('export.link'), value: url });
  if (drafts.length > 0 && review?.score !== undefined) {
    facts.push({ label: t('export.score'), value: t('export.scoreValue', { score: review.score }) });
  }
  facts.push({ label: t('export.exportedAt'), value: now.toLocaleString(language) });

  const sections: CommentDocument['sections'] = [];
  if (comments.length > 0) sections.push({ heading: t('export.commentsHeading', { n: comments.length }), items: comments });
  if (drafts.length > 0) sections.push({ heading: t('export.draftsHeading', { n: drafts.length }), items: drafts });

  return {
    fileName: t('export.fileName', { slug: ref.slug, id: ref.id }),
    document: { title: pullRequest.title, facts, sections, pageLabel: t('export.pageLabel') },
  };
}

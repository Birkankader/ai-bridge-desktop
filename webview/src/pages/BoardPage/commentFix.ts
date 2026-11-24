import type { TFunction } from 'i18next';
import type { BitbucketPullRequest } from '@/shared';
import { severityLabel, type ExportEntry } from './commentExport';
import type { PullRequestRef } from './useWork';

/**
 * What the fix dialog ticks at first: every comment and reply of a thread that is still open, and
 * every draft not yet posted (a posted draft is a Bitbucket comment now, listed there).
 */
export function fixDefaults(entries: ExportEntry[]): Set<string> {
  return new Set(entries.filter(entry => !entry.resolved && !entry.posted).map(entry => entry.id));
}

/** One line per line of [text], as a Markdown quote. */
function quoted(text: string): string {
  const lines = text.replace(/\s+$/, '').split('\n');
  return lines.map(line => (line ? `> ${line}` : '>')).join('\n');
}

interface Item {
  entry: ExportEntry;
  replies: ExportEntry[];
}

/**
 * The ticked entries as items: a reply goes under the comment it answers when that comment is
 * ticked too, else it is an item of its own.
 */
function itemsOf(entries: ExportEntry[], chosen: ReadonlySet<string>): Item[] {
  const items: Item[] = [];
  for (const entry of entries) {
    if (!chosen.has(entry.id)) continue;
    const last = items[items.length - 1];
    if (entry.depth > 0 && last && last.entry.thread === entry.thread) {
      last.replies.push(entry);
    } else {
      items.push({ entry, replies: [] });
    }
  }
  return items;
}

/** The branch the folder was put on, and how far it is from Bitbucket's copy of it. */
export interface FixBranch {
  name: string;
  ahead: number;
  behind: number;
}

/**
 * The first message of a chat that fixes the chosen comments, in the user's language: which pull
 * request and branch, how to go about it (decide each comment, change the code, commit and push
 * nothing unasked, say at the end what was done), each comment with its place, author and replies,
 * and the user's own note. `branch` is where the folder was put, or null when it was not moved.
 */
export function fixMessage(options: {
  t: TFunction;
  ref: PullRequestRef;
  pullRequest: BitbucketPullRequest;
  url: string | null;
  entries: ExportEntry[];
  chosen: ReadonlySet<string>;
  note: string;
  branch: FixBranch | null;
}): string {
  const { t, ref, pullRequest, url, entries, chosen, note, branch } = options;
  const from = pullRequest.fromRef.displayId;
  const items = itemsOf(entries, chosen);
  const parts: string[] = [];
  parts.push(t('fix.message.intro', {
    repository: `${ref.projectKey}/${ref.slug}`, id: ref.id, title: pullRequest.title, from, to: pullRequest.toRef.displayId,
  }));
  if (!branch) {
    parts.push(t('fix.message.checkBranch', { branch: from }));
  } else if (branch.behind > 0) {
    // The branch went its own way here and on Bitbucket: the app merged nothing.
    parts.push(t('fix.message.behind', { branch: branch.name, ahead: branch.ahead, behind: branch.behind }));
  } else {
    parts.push(t('fix.message.onBranch', { branch: branch.name }));
  }
  if (url) parts.push(t('fix.message.link', { url }));
  parts.push(t('fix.message.how'));
  parts.push(`## ${t('fix.message.heading', { n: items.length })}`);
  items.forEach(({ entry, replies }, index) => {
    const place = entry.path
      ? (entry.line ? `${entry.path}:${entry.line}` : entry.path)
      : t('fix.message.general');
    const lines = [`### ${index + 1}. ${place} · ${entry.author}`];
    const facts: string[] = [];
    if (entry.kind === 'draft') facts.push(t('fix.message.fromReview'));
    if (entry.severity) facts.push(t('fix.message.severity', { severity: severityLabel(t, entry.severity) }));
    if (entry.depth > 0) facts.push(t('fix.message.reply'));
    if (facts.length > 0) lines.push(facts.join(' · '));
    lines.push(quoted(entry.text));
    if (replies.length > 0) {
      lines.push(t('fix.message.replies'));
      for (const reply of replies) {
        lines.push(`- ${reply.author}: ${reply.text.trim().replace(/\n/g, '\n  ')}`);
      }
    }
    parts.push(lines.join('\n'));
  });
  if (note.trim()) parts.push(`## ${t('fix.message.note')}\n${note.trim()}`);
  return parts.join('\n\n');
}

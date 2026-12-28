import {
  CHANGELOG_KINDS,
  isSameWorkingDir,
  UNRELEASED,
  type ChangelogEntry,
  type ChangelogEntryChange,
  type ChangelogKind,
  type ChangelogRelease,
  type ChangelogView,
} from '@/shared';

/** An entry that has its words: only this one can be sent. */
export function isWritten(entry: ChangelogEntry): boolean {
  return entry.state === 'written';
}

export interface EntryCounts {
  send: number;
  skip: number;
  undecided: number;
}

export function countEntries(entries: readonly ChangelogEntry[]): EntryCounts {
  const counts: EntryCounts = { send: 0, skip: 0, undecided: 0 };
  for (const entry of entries) {
    if (entry.mark === 'send') counts.send += 1;
    else if (entry.mark === 'skip') counts.skip += 1;
    else counts.undecided += 1;
  }
  return counts;
}

/**
 * What marking the rest as suggested would change: the entries without the user's mark that the
 * model said something about. One the user marked keeps its mark, and one with no words yet stays
 * undecided, so that it is not sent or left out unread.
 */
export function suggestedMarks(entries: readonly ChangelogEntry[]): ChangelogEntryChange[] {
  return entries
    .filter(entry => entry.mark === null && entry.suggest !== null && (isWritten(entry) || entry.cancelled))
    .map(entry => ({ commit: entry.commit, mark: entry.suggest }));
}

/** The entries nobody is writing: they were never asked for, or the last try failed. */
export function unwrittenCommits(entries: readonly ChangelogEntry[]): string[] {
  return entries
    .filter(entry => entry.mark === null && (entry.state === 'missing' || entry.state === 'failed'))
    .map(entry => entry.commit);
}

/** What will be on the page: a heading each kind that has entries, the oldest work first. */
export function pageOf(entries: readonly ChangelogEntry[]): Array<{ kind: ChangelogKind; entries: ChangelogEntry[] }> {
  const sent = entries.filter(entry => entry.mark === 'send').reverse();
  return CHANGELOG_KINDS
    .map(kind => ({ kind, entries: sent.filter(entry => (entry.kind ?? 'other') === kind) }))
    .filter(group => group.entries.length > 0);
}

/** Why the release on screen cannot be sent yet, or null when it can. */
export type SendBlock = 'unreleased' | 'undecided' | 'nothing' | 'notConnected';

export function sendBlock(release: ChangelogRelease | null, counts: EntryCounts, connected: boolean): SendBlock | null {
  if (!release || release.key === UNRELEASED) return 'unreleased';
  if (counts.undecided > 0) return 'undecided';
  if (counts.send === 0) return 'nothing';
  return connected ? null : 'notConnected';
}

export function releaseOf(view: ChangelogView | undefined): ChangelogRelease | null {
  return view?.releases?.find(release => release.key === view.release) ?? null;
}

/** The entries as they will be once [changes] arrived, so a click shows at once. */
export function withChanges(view: ChangelogView, changes: readonly ChangelogEntryChange[]): ChangelogView {
  const byCommit = new Map(changes.map(change => [change.commit, change]));
  const entries = view.entries?.map(entry => {
    const change = byCommit.get(entry.commit);
    if (!change) return entry;
    return {
      ...entry,
      ...change,
      state: change.text?.trim() ? 'written' as const : entry.state,
    };
  });
  return { ...view, entries };
}

/**
 * The project on screen: the one picked here, else the window's own when its changelog is kept,
 * else the one looked at last, else any whose changelog is kept, else the window's own to start one.
 */
export function projectToShow({ picked, here, last, followed, others }: {
  picked: string | null;
  here: string | null;
  last: string | null;
  followed: string[];
  others: string[];
}): string | null {
  const kept = (folder: string | null) => followed.find(each => folder !== null && isSameWorkingDir(each, folder)) ?? null;
  return picked ?? kept(here) ?? kept(last) ?? followed[0] ?? here ?? others[0] ?? null;
}

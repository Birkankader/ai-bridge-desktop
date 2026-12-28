import type { ChangelogEntry } from '@/shared';

/** An entry the model wrote and nobody decided on. */
export function entry(commit: string, patch: Partial<ChangelogEntry> = {}): ChangelogEntry {
  return {
    commit, subject: `feat: ${commit}`, author: 'Ada', date: '2026-12-20T10:00:00+03:00', merged: 0, cancelled: false,
    issues: [], state: 'written', error: null, kind: 'feature', text: `${commit} is there.`, suggest: 'send', reason: null, mark: null,
    ...patch,
  };
}

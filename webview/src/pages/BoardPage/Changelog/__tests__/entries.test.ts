import { describe, expect, it } from 'vitest';
import type { ChangelogEntry, ChangelogRelease, ChangelogView } from '@/shared';
import { countEntries, pageOf, projectToShow, sendBlock, suggestedMarks, unwrittenCommits, withChanges } from '../entries';
import { entry } from './entry';

const release = (key: string): ChangelogRelease => ({
  key, version: key === 'unreleased' ? null : key, date: null, subject: null, count: 1, leftOut: 0, undecided: 0, sent: null,
});

describe('the entries of a changelog', () => {
  it('marks the rest as suggested without touching a mark or an entry nobody wrote', () => {
    const entries = [
      entry('a'),
      entry('b', { suggest: 'skip' }),
      entry('c', { mark: 'skip' }),
      entry('d', { state: 'cancelled', cancelled: true, text: '', suggest: 'skip' }),
      entry('e', { state: 'failed', text: '', suggest: null }),
    ];
    expect(suggestedMarks(entries)).toEqual([
      { commit: 'a', mark: 'send' }, { commit: 'b', mark: 'skip' }, { commit: 'd', mark: 'skip' },
    ]);
    expect(unwrittenCommits(entries)).toEqual(['e']);
    expect(countEntries(entries)).toEqual({ send: 0, skip: 1, undecided: 4 });
  });

  it('lets a release go only when every entry was decided on and something is left to say', () => {
    const block = (key: string, entries: ChangelogEntry[], connected = true) => sendBlock(release(key), countEntries(entries), connected);
    expect(block('unreleased', [entry('a', { mark: 'send' })])).toBe('unreleased');
    expect(block('1.2.0', [entry('a', { mark: 'send' }), entry('b')])).toBe('undecided');
    expect(block('1.2.0', [entry('a', { mark: 'skip' })])).toBe('nothing');
    expect(block('1.2.0', [entry('a', { mark: 'send' })], false)).toBe('notConnected');
    expect(block('1.2.0', [entry('a', { mark: 'send' }), entry('b', { mark: 'skip' })])).toBeNull();
  });

  it('shows the page as the core writes it: a heading a kind, the oldest work first', () => {
    const page = pageOf([
      entry('new', { mark: 'send', kind: 'fix' }),
      entry('left', { mark: 'skip' }),
      entry('old', { mark: 'send', kind: 'fix' }),
      entry('first', { mark: 'send' }),
    ]);
    expect(page.map(group => [group.kind, group.entries.map(each => each.commit)])).toEqual([
      ['feature', ['first']], ['fix', ['old', 'new']],
    ]);
  });

  it('shows a change before the core answers', () => {
    const view = { projects: [], project: null, entries: [entry('a'), entry('b', { state: 'missing', text: '' })] } satisfies ChangelogView;
    const next = withChanges(view, [{ commit: 'b', text: 'Written by hand.' }, { commit: 'a', mark: 'send' }]);
    expect(next.entries?.map(each => [each.mark, each.state, each.text])).toEqual([
      ['send', 'written', 'a is there.'], [null, 'written', 'Written by hand.'],
    ]);
  });
});

describe('the project a changelog opens on', () => {
  const base = { picked: null, here: null, last: null, followed: ['C:/work/app', 'C:/work/site'], others: ['C:/work/other'] };
  it.each([
    ['the one picked', { ...base, picked: 'C:/work/other', here: 'C:/work/app' }, 'C:/work/other'],
    ['the window\'s own when it is kept, however it is spelled', { ...base, here: 'c:\\work\\site' }, 'C:/work/site'],
    ['the last one over another kept one', { ...base, here: 'C:/work/other', last: 'C:/work/site' }, 'C:/work/site'],
    ['a kept one that is gone is not opened again', { ...base, last: 'C:/work/gone' }, 'C:/work/app'],
    ['the window\'s own when none is kept', { ...base, followed: [], here: 'C:/work/other' }, 'C:/work/other'],
    ['none without a project', { ...base, followed: [], others: [] }, null],
  ])('%s', (_, places, folder) => {
    expect(projectToShow(places)).toBe(folder);
  });
});

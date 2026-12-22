import { describe, expect, it } from 'vitest';
import type { BitbucketMergeCheck, BitbucketPullRequest, BitbucketReviewView } from '@/shared';
import { gateToOpen, isApprovalVeto, readinessOf, reviewIsCurrent, reviewKey } from '../readiness';
import { issuePriorityLook, issueTypeLook } from '../IssueMarks';
import { ago, initialsOf } from '../ReviewMarks';
import { lineCounts } from '../DiffView';

const pullRequest = (patch: Partial<BitbucketPullRequest> = {}): BitbucketPullRequest => ({
  id: 7, title: 'T', state: 'OPEN',
  fromRef: { id: 'refs/heads/x', displayId: 'x', latestCommit: 'abc' },
  toRef: { id: 'refs/heads/main', displayId: 'main' },
  reviewers: [],
  ...patch,
});
const clean: BitbucketMergeCheck = { canMerge: true, conflicted: false, vetoes: [] };
const reviewed = (score: number, verdict: 'ready' | 'changes' | 'blocked', commit = 'abc'): BitbucketReviewView => ({
  key: 'PRJ/app/7', state: 'done',
  review: { source: 'model', agent: 'code-reviewer', summary: 'S', drafts: [], score, verdict, commit },
});
const tones = (readiness: ReturnType<typeof readinessOf>) => readiness.gates.map(gate => `${gate.id}:${gate.tone}:${gate.text}`);

describe('how ready a pull request is to merge', () => {
  it('is ready when Bitbucket allows the merge and the agent found nothing to change', () => {
    const readiness = readinessOf({ pullRequest: pullRequest(), merge: clean, review: reviewed(91, 'ready') });
    expect(readiness.tone).toBe('ready');
    expect(readiness.headline).toBe('ready');
    expect(readiness.blocker).toBeNull();
    // Nobody was asked to review: that gate waits, and does not hold a mergeable change back.
    expect(tones(readiness)).toEqual(['conflicts:ready:clean', 'checks:ready:passed', 'builds:pending:unknown', 'reviewers:pending:none', 'agent:ready:ready']);
  });

  it('is blocked by a conflict or a merge check whatever the agent scored, in Bitbucket\'s own words', () => {
    const conflicted = readinessOf({ pullRequest: pullRequest(), merge: { canMerge: false, conflicted: true }, review: reviewed(95, 'ready') });
    expect(conflicted.tone).toBe('blocked');
    expect(conflicted.blocker).toMatchObject({ id: 'conflicts', text: 'conflicted' });

    // Approvals with another check that fails: the other one blocks, and every veto is listed.
    const vetoed = readinessOf({
      pullRequest: pullRequest(),
      merge: { canMerge: false, conflicted: false, vetoes: [{ summaryMessage: 'Requires 2 approvals' }, { detailedMessage: 'Build failed' }] },
      review: reviewed(95, 'ready'),
    });
    expect(vetoed.blocker).toMatchObject({ id: 'checks', text: 'vetoed', values: { count: 2 }, details: ['Requires 2 approvals', 'Build failed'] });

    const refused = readinessOf({ pullRequest: pullRequest(), merge: { canMerge: false }, review: reviewed(95, 'ready') });
    expect(refused.blocker).toMatchObject({ id: 'checks', text: 'refused' });
  });

  it('waits for approvals rather than blocking when approvals are all the merge checks ask for', () => {
    const approvals: BitbucketMergeCheck = { canMerge: false, conflicted: false, vetoes: [
      { summaryMessage: 'Requires approvals', detailedMessage: 'You still need 2 approvals before this pull request can be merged.' },
    ] };
    const done = readinessOf({ pullRequest: pullRequest(), merge: approvals, review: reviewed(91, 'ready') });
    expect(done).toMatchObject({ tone: 'pending', headline: 'approvals', blocker: { id: 'checks', text: 'approvals', values: { count: 1 } } });
    expect(gateToOpen(done)).toBeNull();

    // While the agent reads, the panel says so first: the approvals do not hold the review up.
    const running = readinessOf({ pullRequest: pullRequest(), merge: approvals, review: { key: 'k', state: 'reviewing', review: null } });
    expect(running).toMatchObject({ tone: 'pending', headline: 'reviewing', blocker: { id: 'agent', text: 'reviewing' } });
    expect(tones(running)).toEqual(['conflicts:ready:clean', 'checks:pending:approvals', 'builds:pending:unknown', 'reviewers:pending:none', 'agent:pending:reviewing']);

    // What the agent found still counts as before.
    expect(readinessOf({ pullRequest: pullRequest(), merge: approvals, review: reviewed(35, 'blocked') }).blocker).toMatchObject({ id: 'agent', text: 'blocked' });
    // Other words of Bitbucket's own checks, and a check this does not recognise, still block.
    expect(isApprovalVeto({ summaryMessage: 'Not all required reviewers have approved yet' })).toBe(true);
    expect(isApprovalVeto({ summaryMessage: 'Benötigt Genehmigungen' })).toBe(true);
    expect(isApprovalVeto({ summaryMessage: 'Needs a successful build' })).toBe(false);
    expect(readinessOf({ pullRequest: pullRequest(), merge: { canMerge: false, vetoes: [{ summaryMessage: 'Needs a successful build' }] }, review: reviewed(91, 'ready') }).tone).toBe('blocked');
  });

  it('is blocked by the agent, and only cautioned by its suggestions or by a reviewer who wants work', () => {
    const blocked = readinessOf({ pullRequest: pullRequest(), merge: clean, review: reviewed(35, 'blocked') });
    expect(blocked.tone).toBe('blocked');
    expect(blocked.blocker).toMatchObject({ id: 'agent', text: 'blocked', values: { score: 35 } });

    const changes = readinessOf({ pullRequest: pullRequest(), merge: clean, review: reviewed(72, 'changes') });
    expect(changes.tone).toBe('caution');
    expect(changes.blocker?.id).toBe('agent');

    const needsWork = readinessOf({
      pullRequest: pullRequest({ reviewers: [
        { user: { name: 'a' }, status: 'APPROVED' }, { user: { name: 'b' }, status: 'NEEDS_WORK' }, { user: { name: 'c' }, status: 'UNAPPROVED' },
      ] }),
      merge: clean,
      review: reviewed(93, 'ready'),
    });
    expect(needsWork.tone).toBe('caution');
    expect(needsWork.blocker).toMatchObject({ id: 'reviewers', text: 'needsWork', values: { count: 1 } });

    const approved = readinessOf({
      pullRequest: pullRequest({ reviewers: [{ user: { name: 'a' }, status: 'APPROVED' }, { user: { name: 'c' }, status: 'UNAPPROVED' }] }),
      merge: clean,
      review: reviewed(93, 'ready'),
    });
    expect(approved.tone).toBe('ready');
    expect(approved.gates[3]).toMatchObject({ text: 'approved', values: { approved: 1, total: 2 } });
  });

  it('says a change with suggestions can be merged only when Bitbucket said so', () => {
    const changes = reviewed(72, 'changes');
    const headline = (merge: BitbucketMergeCheck | null) => {
      const { tone, headline: said, blocker } = readinessOf({ pullRequest: pullRequest(), merge, review: changes });
      expect({ tone, gate: blocker?.id }).toEqual({ tone: 'caution', gate: 'agent' });
      return said;
    };
    expect(headline(clean)).toBe('caution');
    expect(headline({ canMerge: false, conflicted: false, vetoes: [{ summaryMessage: 'Requires 2 approvals' }] })).toBe('approvals');
    expect(headline(null)).toBe('pending');
  });

  it('waits while something has not answered: no merge check, no review, a review under way, an older commit', () => {
    expect(readinessOf({ pullRequest: pullRequest(), merge: null, review: reviewed(91, 'ready') }))
      .toMatchObject({ tone: 'pending', headline: 'pending', blocker: { id: 'conflicts', text: 'unknown' } });
    expect(readinessOf({ pullRequest: pullRequest(), merge: clean, review: null }))
      .toMatchObject({ tone: 'pending', blocker: { id: 'agent', text: 'none' } });
    expect(readinessOf({ pullRequest: pullRequest(), merge: clean, review: { key: 'k', state: 'failed', review: null, error: 'x' } }).blocker)
      .toMatchObject({ id: 'agent', text: 'failed' });

    // A review that is running shows as such even though an older one is saved.
    const running = readinessOf({ pullRequest: pullRequest(), merge: clean, review: { ...reviewed(91, 'ready'), state: 'reviewing', agent: 'code-reviewer' } });
    expect(running).toMatchObject({ tone: 'pending', headline: 'reviewing' });
    expect(running.gates[4]).toMatchObject({ text: 'reviewing', working: true });
    expect(readinessOf({ pullRequest: pullRequest(), merge: clean, review: { key: 'k', state: 'queued', review: null } }).gates[4].text).toBe('queued');

    // The branch moved on: the old score is shown as old and counts for nothing.
    const stale = reviewed(91, 'ready', 'old');
    expect(reviewIsCurrent(pullRequest(), stale)).toBe(false);
    expect(readinessOf({ pullRequest: pullRequest(), merge: clean, review: stale }))
      .toMatchObject({ tone: 'pending', blocker: { id: 'agent', text: 'stale', values: { score: 91 } } });
  });

  it('is blocked by a failed build, waits for a running one, and is held by none it does not know', () => {
    const ready = reviewed(91, 'ready');
    const failed = readinessOf({
      pullRequest: pullRequest(), merge: clean, review: ready,
      builds: [{ state: 'FAILED', key: 'ci', name: 'CI #41' }, { state: 'SUCCESSFUL', key: 'lint', name: 'Lint' }, { state: 'FAILED', key: 'e2e' }],
    });
    expect(failed).toMatchObject({ tone: 'blocked', blocker: { id: 'builds', text: 'failed', values: { count: 2, total: 3 }, details: ['CI #41', 'e2e'] } });
    expect(gateToOpen(failed)).toBe('builds');

    const running = readinessOf({ pullRequest: pullRequest(), merge: clean, review: ready, builds: [{ state: 'INPROGRESS', key: 'ci' }, { state: 'SUCCESSFUL', key: 'lint' }] });
    expect(running).toMatchObject({ tone: 'pending', headline: 'pending', blocker: { id: 'builds', text: 'running', values: { count: 1, total: 2 } } });
    expect(gateToOpen(running)).toBeNull();

    // A state this does not know is never read as passed.
    expect(readinessOf({ pullRequest: pullRequest(), merge: clean, review: ready, builds: [{ state: 'CANCELLED', key: 'ci' }] }).blocker)
      .toMatchObject({ id: 'builds', text: 'other', values: { passed: 0, total: 1 } });

    const passed = readinessOf({ pullRequest: pullRequest(), merge: clean, review: ready, builds: [{ state: 'SUCCESSFUL', key: 'ci' }] });
    expect(passed.tone).toBe('ready');
    expect(passed.gates[2]).toMatchObject({ id: 'builds', tone: 'ready', text: 'passed', values: { count: 1 } });
    // No build server reported, or the server did not say: ready as before, and nothing waits on it.
    expect(readinessOf({ pullRequest: pullRequest(), merge: clean, review: ready, builds: [] })).toMatchObject({ tone: 'ready' });
    expect(readinessOf({ pullRequest: pullRequest(), merge: clean, review: ready, builds: null })).toMatchObject({ tone: 'ready' });
    expect(readinessOf({ pullRequest: pullRequest(), merge: clean, review: null, builds: [] }).blocker).toMatchObject({ id: 'agent', text: 'none' });
  });

  it('has nothing to judge once the pull request is merged or declined', () => {
    expect(readinessOf({ pullRequest: pullRequest({ state: 'MERGED' }), merge: null, review: null })).toMatchObject({ tone: 'closed', headline: 'merged', blocker: null });
    expect(readinessOf({ pullRequest: pullRequest({ state: 'DECLINED' }), merge: clean, review: reviewed(20, 'blocked') })).toMatchObject({ tone: 'closed', headline: 'declined' });
  });

  it('opens the first gate that blocks or cautions by itself, and none that found nothing or only waits', () => {
    const vetoed = readinessOf({
      pullRequest: pullRequest({ reviewers: [{ user: { name: 'b' }, status: 'NEEDS_WORK' }] }),
      merge: { canMerge: false, conflicted: false, vetoes: [{ summaryMessage: 'Requires a successful build' }] },
      review: reviewed(35, 'blocked'),
    });
    // Three gates stand in the way; the first of them in the crossing's order is the one shown.
    expect(gateToOpen(vetoed)).toBe('checks');
    expect(gateToOpen(readinessOf({ pullRequest: pullRequest(), merge: { canMerge: false, conflicted: true }, review: reviewed(95, 'ready') }))).toBe('conflicts');
    expect(gateToOpen(readinessOf({ pullRequest: pullRequest(), merge: clean, review: reviewed(72, 'changes') }))).toBe('agent');
    expect(gateToOpen(readinessOf({ pullRequest: pullRequest(), merge: clean, review: reviewed(91, 'ready') }))).toBeNull();
    expect(gateToOpen(readinessOf({ pullRequest: pullRequest(), merge: null, review: { key: 'k', state: 'failed', review: null, error: 'x' } }))).toBeNull();
    // Merged or declined: nothing is left to look into.
    expect(gateToOpen(readinessOf({ pullRequest: pullRequest({ state: 'MERGED' }), merge: { canMerge: false, conflicted: true }, review: reviewed(20, 'blocked') }))).toBeNull();
  });

  it('names a review by its repository and number', () => {
    expect(reviewKey({ projectKey: 'PRJ', slug: 'app', id: 7 })).toBe('PRJ/app/7');
  });
});

describe('the marks of the board', () => {
  it('draws a person as the first letters of their first and last name', () => {
    expect(initialsOf('Jane Doe')).toBe('JD');
    expect(initialsOf('ömer mert coşkun')).toBe('ÖC');
    expect(initialsOf('jdoe')).toBe('J');
    expect(initialsOf('j.doe')).toBe('JD');
    expect(initialsOf('  ')).toBe('?');
  });

  it('tells the usual issue types and priorities apart by their names, in English and Turkish', () => {
    expect(issueTypeLook('Bug').color).toBe('red');
    expect(issueTypeLook('Hata').color).toBe('red');
    expect(issueTypeLook('Story').color).toBe('green');
    expect(issueTypeLook('Epic').color).toBe('purple');
    expect(issueTypeLook('Sub-task').color).toBe('cyan');
    expect(issueTypeLook('Task').color).toBe('blue');
    expect(issueTypeLook(undefined).color).toBe('blue');
    expect(issuePriorityLook('Highest').tone).toBe('text-state-error-fg');
    expect(issuePriorityLook('Yüksek').tone).toBe('text-state-warning-fg');
    expect(issuePriorityLook('Low').tone).toBe('text-state-info-fg');
    expect(issuePriorityLook('Lowest').tone).toBe('text-text-tertiary');
    expect(issuePriorityLook('Medium').tone).toBe('text-text-tertiary');
  });

  it('says how long ago in the language of the page', () => {
    const now = Date.parse('2026-11-13T12:00:00Z');
    expect(ago('2026-11-13T11:57:00Z', 'en', now)).toBe('3 minutes ago');
    expect(ago('2026-11-12T12:00:00Z', 'en', now)).toBe('yesterday');
    expect(ago(Date.parse('2026-11-13T09:00:00Z'), 'tr', now)).toBe('3 saat önce');
    expect(ago('not a date', 'en', now)).toBe('');
    expect(ago(undefined, 'en', now)).toBe('');
  });

  it('counts the lines a file\'s diff adds and removes', () => {
    expect(lineCounts({ hunks: [{ sourceLine: 1, sourceSpan: 2, destinationLine: 1, destinationSpan: 3, segments: [
      { type: 'CONTEXT', lines: [{ source: 1, destination: 1, line: 'a' }] },
      { type: 'REMOVED', lines: [{ source: 2, destination: 2, line: 'b' }] },
      { type: 'ADDED', lines: [{ source: 3, destination: 2, line: 'c' }, { source: 3, destination: 3, line: 'd' }] },
    ] }] })).toEqual({ added: 2, removed: 1 });
    expect(lineCounts({ binary: true })).toEqual({ added: 0, removed: 0 });
  });
});

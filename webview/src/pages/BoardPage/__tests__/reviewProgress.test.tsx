import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, renderHook, screen, within } from '@testing-library/react';
import type { BitbucketReviewView } from '@/shared';
import { ReviewProgress, clock, durationWords, stepsOf, usualDurations } from '../ReviewProgress';
import { useSourceWords } from '../ReviewMarks';

const START = Date.parse('2026-11-13T10:00:00Z');
const at = (seconds: number) => new Date(START + seconds * 1000).toISOString();
const reviewing = (patch: Partial<BitbucketReviewView> = {}): BitbucketReviewView => ({
  key: 'PRJ/app/7', state: 'reviewing', review: null, source: 'model', agent: 'code-reviewer', since: at(0), ...patch,
});
const saved = (source: 'model' | 'agent', durationMs?: number, fallback?: string): BitbucketReviewView => ({
  key: `k${Math.random()}`, state: 'done', review: { source, summary: 'S', drafts: [], durationMs, fallback },
});
const steps = () => screen.getAllByRole('listitem').map(step => `${step.getAttribute('data-stage')}:${step.getAttribute('data-step')}`);

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(START);
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe('the words and numbers of a review', () => {
  it('knows the steps of each kind of review, in order', () => {
    expect(stepsOf('model')).toEqual(['pullRequest', 'diff', 'model', 'drafts', 'merge']);
    expect(stepsOf(undefined)).toEqual(['pullRequest', 'diff', 'model', 'drafts', 'merge']);
    expect(stepsOf('agent')).toEqual(['pullRequest', 'diff', 'fetch', 'checkout', 'model', 'verify', 'drafts', 'merge']);
  });

  it('writes a running time as a clock and a finished one in words', () => {
    expect(clock(0)).toBe('0:00');
    expect(clock(7_900)).toBe('0:07');
    expect(clock(65_000)).toBe('1:05');
    expect(clock(3_729_000)).toBe('1:02:09');
    expect(clock(-5)).toBe('0:00');
    expect(durationWords(38_400, 'en')).toBe('38 sec');
    expect(durationWords(125_000, 'en')).toBe('2 min 5 sec');
    expect(durationWords(120_000, 'en')).toBe('2 min');
    expect(durationWords(38_000, 'tr')).toBe('38 sn.');
    // A review is never said to have taken no time.
    expect(durationWords(200, 'en')).toBe('1 sec');
  });

  it('says what a review usually takes only from three saved ones of the same kind', () => {
    expect(usualDurations(undefined)).toEqual({ model: null, agent: null });
    expect(usualDurations({ a: saved('model', 30_000), b: saved('model', 50_000), c: saved('model'), d: saved('model', 0) }))
      .toEqual({ model: null, agent: null });
    // The middle one, so one very slow review does not move it; a checkout review is counted apart.
    expect(usualDurations({
      a: saved('model', 30_000), b: saved('model', 41_000), c: saved('model', 600_000), d: saved('agent', 200_000), e: saved('agent', 240_000),
    })).toEqual({ model: 41_000, agent: null });
    expect(usualDurations({ a: saved('agent', 100_000), b: saved('agent', 200_000), c: saved('agent', 300_000), d: saved('agent', 400_000) }).agent).toBe(250_000);
    // A review of the diff that a failed attempt of the agent came before is neither kind: it counts for none.
    expect(usualDurations({
      a: saved('model', 30_000), b: saved('model', 40_000), c: saved('model', 500_000, 'The agent stopped.'), d: saved('model', 600_000, 'The fetch failed.'),
    })).toEqual({ model: null, agent: null });
  });
});

describe('the step line of a running review', () => {
  it('ticks the done steps, keeps the current one alive and says what it is doing', () => {
    const { rerender } = render(<ReviewProgress view={reviewing({ stage: 'pullRequest', stageSince: at(0) })} variant="full" language="en" />);
    expect(steps()).toEqual(['pullRequest:now', 'diff:next', 'model:next', 'drafts:next', 'merge:next']);
    expect(screen.getByText('Reading the pull request from Bitbucket')).toBeTruthy();

    rerender(<ReviewProgress view={reviewing({ stage: 'model', stageSince: at(0), diffStats: { files: 12, added: 340, removed: 120 } })} variant="full" language="en" />);
    expect(steps()).toEqual(['pullRequest:done', 'diff:done', 'model:now', 'drafts:next', 'merge:next']);
    expect(screen.getByText('The model is reading the diff (files: 12, +340 −120)')).toBeTruthy();
    expect(screen.getByText('Model').closest('li')?.getAttribute('aria-current')).toBe('step');
    expect(within(screen.getByText('Diff').closest('li')!).getByText('done')).toBeTruthy();

    rerender(<ReviewProgress view={reviewing({ stage: 'model', stageSince: at(0), diffStats: { files: 12, added: 340, removed: 120 }, received: 5120 })} variant="full" language="en" />);
    expect(screen.getByText('The model is writing its reply. Characters received: 5,120')).toBeTruthy();

    rerender(<ReviewProgress view={reviewing({ stage: 'drafts', stageSince: at(0) })} variant="full" language="en" />);
    expect(steps()).toEqual(['pullRequest:done', 'diff:done', 'model:done', 'drafts:now', 'merge:next']);
    expect(screen.getByText('Checking the comments against the diff')).toBeTruthy();
  });

  it('says when the model last sent anything, and that it is silent, without motion', () => {
    vi.setSystemTime(START + 10_000);
    const model = (patch: Partial<BitbucketReviewView>) => reviewing({ stage: 'model', stageSince: at(0), ...patch });
    const heard = () => document.querySelector('.board-progress__heard');
    const { rerender } = render(<ReviewProgress view={model({})} variant="full" language="en" />);
    expect(heard()?.textContent).toBe('No data from the model yet.');
    expect(heard()?.hasAttribute('data-silent')).toBe(false);

    // Frames come: the line says how long ago the last one was, quietly.
    rerender(<ReviewProgress view={model({ received: 3, heardAt: at(8) })} variant="full" language="en" />);
    expect(heard()?.textContent).toBe('Last data from the model: 0:02 ago.');
    expect(heard()?.hasAttribute('data-silent')).toBe(false);

    // Nothing for half a minute: the same clock, in the warning colour, and in a row too.
    act(() => { vi.advanceTimersByTime(30_000); });
    expect(heard()?.textContent).toBe('Last data from the model: 0:32 ago.');
    expect(heard()?.hasAttribute('data-silent')).toBe(true);
    cleanup();
    render(<ReviewProgress view={model({ received: 3, heardAt: at(8) })} variant="compact" language="en" />);
    const silent = document.querySelector('[data-clock="silent"]');
    expect(silent?.textContent).toBe('silent 0:32');
    expect(silent?.getAttribute('title')).toBe('Nothing from the model for 0:32');
    cleanup();

    // A request that got no frame at all is silent since it went out; other steps say nothing of it.
    render(<ReviewProgress view={model({})} variant="compact" language="en" />);
    expect(document.querySelector('[data-clock="silent"]')?.textContent).toBe('silent 0:40');
    cleanup();
    render(<ReviewProgress view={reviewing({ stage: 'drafts', stageSince: at(0), heardAt: at(1) })} variant="full" language="en" />);
    expect(heard()).toBeNull();
    cleanup();
    render(<ReviewProgress view={reviewing({ source: 'agent', stage: 'model', stageSince: at(0) })} variant="full" language="en" />);
    expect(heard()).toBeNull();
  });

  it('says a review waits out a busy provider, with the clock to the next request, not as a failure', () => {
    vi.setSystemTime(START + 10_000);
    const waiting = reviewing({
      stage: 'model', stageSince: at(0),
      waiting: { error: 'Provider returned HTTP 429. Too many requests', retryAt: at(22), attempt: 3, kind: 'rate' },
    });
    const { rerender } = render(<ReviewProgress view={waiting} variant="full" language="en" />);
    const line = document.querySelector('.board-progress__waiting');
    expect(line?.getAttribute('data-waiting')).toBe('rate');
    expect(line?.textContent).toContain('The provider is getting too many requests (429). The review waits and asks again by itself.');
    expect(line?.textContent).toContain('Asks again in 0:12, try 3');
    expect(line?.getAttribute('title')).toBe('The provider said: Provider returned HTTP 429. Too many requests');
    // Nothing is expected from the model while it waits: no silence is said, and it is still reviewing.
    expect(document.querySelector('.board-progress__heard')).toBeNull();
    expect(document.querySelector('[data-review-progress="reviewing"]')).toBeTruthy();

    // The time comes: the request is out again.
    act(() => { vi.advanceTimersByTime(13_000); });
    expect(document.querySelector('.board-progress__waiting')?.textContent).toContain('Asking again, try 3');

    // A kind this page does not know is said plainly; a row says only how long it waits.
    rerender(<ReviewProgress view={{ ...waiting, waiting: { ...waiting.waiting!, kind: 'quota', retryAt: at(40) } }} variant="full" language="en" />);
    expect(document.querySelector('.board-progress__waiting')?.textContent).toContain('The provider failed for a while.');
    cleanup();
    render(<ReviewProgress view={waiting} variant="compact" language="en" />);
    expect(document.querySelector('[data-clock="waiting"]')?.textContent).toBe('waits 0:00');
    expect(document.querySelector('[data-clock="silent"]')).toBeNull();
  });

  it('has the steps of a checkout when the agent reads the branch', () => {
    render(<ReviewProgress view={reviewing({ source: 'agent', stage: 'checkout', stageSince: at(0) })} variant="full" language="en" />);
    expect(steps()).toEqual(['pullRequest:done', 'diff:done', 'fetch:done', 'checkout:now', 'model:next', 'verify:next', 'drafts:next', 'merge:next']);
    expect(screen.getByText('Making a checkout of the branch')).toBeTruthy();
    // The step the model has in a diff review is the agent's reviewers' here.
    expect(screen.getByText('Reviewers')).toBeTruthy();
    expect(screen.queryByText('Model')).toBeNull();
  });

  it('says how many of the reviewers are done while they read the branch', () => {
    render(<ReviewProgress view={reviewing({ source: 'agent', stage: 'model', stageSince: at(0), reviewers: { total: 3, done: 1 } })} variant="full" language="en" />);
    expect(screen.getByText('The reviewers are reading the branch: 1 of 3 done')).toBeTruthy();
    cleanup();
    // An older core names no reviewers: the agent reads the branch.
    render(<ReviewProgress view={reviewing({ source: 'agent', stage: 'model', stageSince: at(0) })} variant="full" language="en" />);
    expect(screen.getByText('The agent is reading the branch')).toBeTruthy();
  });

  it('has a step of its own for the auditor who checks and merges the reviewers\' findings', () => {
    render(<ReviewProgress view={reviewing({ source: 'agent', stage: 'verify', stageSince: at(0), reviewers: { total: 3, done: 3 } })} variant="full" language="en" />);
    expect(steps()).toEqual(['pullRequest:done', 'diff:done', 'fetch:done', 'checkout:done', 'model:done', 'verify:now', 'drafts:next', 'merge:next']);
    expect(screen.getByText('Audit')).toBeTruthy();
    expect(screen.getByText('The auditor is checking the reviewers\' findings against the code and merging them')).toBeTruthy();
  });

  it('says who reviewed: the team and its auditor, the agent alone, or the diff and why', () => {
    const { result } = renderHook(() => useSourceWords());
    const words = result.current;
    expect(words({ source: 'agent', reviewers: 3, audited: true })).toBe('Reviewed by 3 reviewers of the built-in agent at the same time, in a read-only checkout of the branch. An auditor checked their findings against the code and merged them into this review.');
    expect(words({ source: 'agent', reviewers: 2, audited: false })).toBe('Reviewed by 2 reviewers of the built-in agent at the same time, in a read-only checkout of the branch. The auditor could not finish, so their findings are merged here unchecked.');
    // No auditor ran: no reviewer found anything an auditor checks, so the record says neither.
    expect(words({ source: 'agent', reviewers: 2 })).toBe('Reviewed by 2 reviewers of the built-in agent at the same time, in a read-only checkout of the branch. They found nothing an auditor checks against the code (no bug, risk or unused code), so their reports are the review.');
    expect(words({ source: 'agent', reviewers: 1, team: { id: 't', name: 'Backend', agents: ['sql-reviewer'] } }))
      .toBe('Reviewed by the team Backend: its subagent sql-reviewer read the branch in a read-only checkout, as its own instructions say. It found nothing an auditor checks against the code (no bug, risk or unused code), so its report is the review.');
    // A record from before the team.
    expect(words({ source: 'agent' })).toBe('Reviewed by the built-in agent, in a read-only checkout of the branch.');
    expect(words({ source: 'model', fallback: 'No git.' })).toBe('Reviewed from the diff alone, because the agent could not review in a checkout: No git.');
  });

  it('runs a clock for the step and one for the review, and stops its interval when it leaves', () => {
    vi.setSystemTime(START + 65_000);
    const view = render(<ReviewProgress view={reviewing({ stage: 'model', stageSince: at(60) })} variant="full" language="en" />);
    const stepClock = () => document.querySelector('[data-clock="step"]')?.textContent;
    const totalClock = () => document.querySelector('[data-clock="total"]')?.textContent;
    expect(stepClock()).toBe('0:05');
    expect(totalClock()).toBe('Running for 1:05.');
    act(() => { vi.advanceTimersByTime(3000); });
    expect(stepClock()).toBe('0:08');
    expect(totalClock()).toBe('Running for 1:08.');
    expect(vi.getTimerCount()).toBe(1);
    view.unmount();
    // Nothing on the screen needs the clock any more.
    expect(vi.getTimerCount()).toBe(0);
  });

  it('shares one interval between every clock on the screen, and starts none for a finished review', () => {
    const done: BitbucketReviewView = { key: 'k', state: 'done', review: { source: 'model', summary: 'S', drafts: [], reviewedAt: at(-120), durationMs: 38_000 } };
    render(<ReviewProgress view={done} variant="compact" language="en" />);
    expect(screen.getByText('Reviewed 2 minutes ago, in 38 sec')).toBeTruthy();
    expect(vi.getTimerCount()).toBe(0);
    render(<ReviewProgress view={reviewing({ stage: 'diff', stageSince: at(0) })} variant="compact" language="en" />);
    render(<ReviewProgress view={{ key: 'q', state: 'queued', review: null, position: 3, queuedAt: at(0) }} variant="compact" language="en" />);
    expect(vi.getTimerCount()).toBe(1);
  });

  it('says what such a review usually takes, and stops saying it once the review runs far past that', () => {
    const usual = { model: 41_000, agent: null };
    render(<ReviewProgress view={reviewing({ stage: 'model', stageSince: at(0) })} variant="full" language="en" usual={usual} />);
    expect(screen.getByText('A review like this usually takes about 40 sec.')).toBeTruthy();
    act(() => { vi.advanceTimersByTime(60_000); });
    expect(screen.getByText('A review like this usually takes about 40 sec.')).toBeTruthy();
    // Past twice the usual time the expectation is gone and the clock goes on.
    act(() => { vi.advanceTimersByTime(30_000); });
    expect(screen.queryByText(/usually takes/)).toBeNull();
    expect(document.querySelector('[data-clock="total"]')?.textContent).toBe('Running for 1:30.');
  });

  it('says nothing about the usual time of a checkout review from reviews of the diff', () => {
    render(<ReviewProgress view={reviewing({ source: 'agent', stage: 'model', stageSince: at(0), diffStats: { files: 2, added: 5, removed: 1 } })} variant="full" language="en" usual={{ model: 41_000, agent: null }} />);
    expect(screen.getByText('The agent is reading the branch (files changed: 2, +5 −1)')).toBeTruthy();
    expect(screen.queryByText(/usually takes/)).toBeNull();
  });
});

describe('a review that is not running', () => {
  it('says the place in line and how long it has waited', () => {
    const { rerender } = render(<ReviewProgress view={{ key: 'q', state: 'queued', review: null, position: 2, queuedAt: at(0) }} variant="compact" language="en" />);
    expect(screen.getByText('Place in line: 2. It starts by itself.')).toBeTruthy();
    act(() => { vi.advanceTimersByTime(4000); });
    expect(document.querySelector('[data-clock="queued"]')?.textContent).toBe('0:04');
    rerender(<ReviewProgress view={{ key: 'q', state: 'queued', review: null, position: 1 }} variant="compact" language="en" />);
    expect(screen.getByText('Next in line. It starts by itself.')).toBeTruthy();
    rerender(<ReviewProgress view={{ key: 'q', state: 'queued', review: null }} variant="compact" language="en" />);
    expect(screen.getByText('In line. It starts by itself.')).toBeTruthy();
  });

  it('shows the words of a failure, and says so when there are none', () => {
    const { rerender } = render(<ReviewProgress view={{ key: 'f', state: 'failed', review: null, error: 'The gateway answered 502' }} variant="compact" language="en" />);
    expect(screen.getByText('The review failed: The gateway answered 502')).toBeTruthy();
    expect(screen.getByText('Open the pull request to review it again.')).toBeTruthy();
    rerender(<ReviewProgress view={{ key: 'f', state: 'failed', review: null, error: 'The gateway answered 502' }} variant="full" language="en" />);
    expect(screen.getByText('Why the review failed: The gateway answered 502')).toBeTruthy();
    rerender(<ReviewProgress view={{ key: 'f', state: 'failed', review: null }} variant="full" language="en" />);
    expect(screen.getByText('The review failed and gave no reason.')).toBeTruthy();
  });

  it('says when a finished review was made, how long it took, and that the branch moved on since', () => {
    const done: BitbucketReviewView = { key: 'k', state: 'done', review: { source: 'model', summary: 'S', drafts: [], reviewedAt: at(-7200) } };
    const { rerender, container } = render(<ReviewProgress view={done} variant="compact" language="en" />);
    expect(screen.getByText('Reviewed 2 hours ago')).toBeTruthy();
    rerender(<ReviewProgress view={done} variant="compact" language="en" stale />);
    expect(screen.getByText('Reviewed 2 hours ago, at an older commit')).toBeTruthy();
    // The panel and the tab have their own place for a finished review; nothing without one.
    rerender(<ReviewProgress view={done} variant="full" language="en" />);
    expect(container.textContent).toBe('');
    rerender(<ReviewProgress view={{ key: 'n', state: 'none', review: null }} variant="compact" language="en" />);
    expect(container.textContent).toBe('');
    rerender(<ReviewProgress view={null} variant="compact" language="en" />);
    expect(container.textContent).toBe('');
  });
});

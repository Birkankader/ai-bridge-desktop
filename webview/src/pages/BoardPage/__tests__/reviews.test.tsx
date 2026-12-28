import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { MessageType, type BitbucketDiff, type BitbucketPullRequest, type BitbucketReviewView } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const { send, listeners } = vi.hoisted(() => ({ send: vi.fn(), listeners: new Map<string, Set<(message: { payload: unknown }) => void>>() }));
vi.mock('@/hooks/useBridge', () => ({
  useBridge: () => ({
    isConnected: true,
    send,
    subscribe: (type: string, handler: (message: { payload: unknown }) => void) => {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type)!.add(handler);
      return () => { listeners.get(type)?.delete(handler); };
    },
  }),
}));
vi.mock('@/hooks/useProjectsList', () => ({
  useProjectsList: () => ({ projects: [], projectMeta: [], isLoading: false }),
  displayNameOf: (project: { name: string }) => project.name,
}));
const toasts = vi.hoisted(() => Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toasts }));
const openUrl = vi.hoisted(() => vi.fn(async () => undefined));
vi.mock('@/adapters', async importOriginal => ({ ...(await importOriginal<object>()), getAdapter: () => ({ openUrl }) }));

import { PullRequestsTab } from '../PullRequestsTab';
import { resetReviews } from '../reviewDrafts';

function push(view: BitbucketReviewView) {
  act(() => { for (const handler of listeners.get(MessageType.BITBUCKET_REVIEW_CHANGED) ?? []) handler({ payload: view }); });
}

const pullRequest: BitbucketPullRequest = {
  id: 7, title: 'PRJ-1: Reset a password', state: 'OPEN',
  fromRef: { id: 'refs/heads/feature/PRJ-1-x', displayId: 'feature/PRJ-1-x', latestCommit: 'abc' },
  toRef: { id: 'refs/heads/main', displayId: 'main', repository: { slug: 'app', project: { key: 'PRJ' } } },
  author: { user: { name: 'jdoe', displayName: 'Jane Doe' } },
  reviewers: [{ user: { name: 'asmith', displayName: 'Ann Smith' }, status: 'APPROVED' }],
  links: { self: [{ href: 'https://bitbucket.example.com/projects/PRJ/repos/app/pull-requests/7' }] },
};
/** The same pull request under another number, for a list with several. */
const numbered = (id: number): BitbucketPullRequest => ({ ...pullRequest, id, title: `PRJ-${id}: Another change` });
const reviewingAt = (id: number, patch: Partial<BitbucketReviewView> = {}): BitbucketReviewView => ({
  key: `PRJ/app/${id}`, state: 'reviewing', review: null, source: 'model', agent: 'code-reviewer',
  since: new Date().toISOString(), stage: 'diff', stageSince: new Date().toISOString(), ...patch,
});
const diff: BitbucketDiff = { diffs: [{
  source: { toString: 'src/a.rs' }, destination: { toString: 'src/a.rs' },
  hunks: [{ sourceLine: 1, sourceSpan: 1, destinationLine: 1, destinationSpan: 1, segments: [{ type: 'ADDED', lines: [{ source: 1, destination: 1, line: 'new();' }] }] }],
}] };
const done: BitbucketReviewView = {
  key: 'PRJ/app/7', state: 'done',
  review: {
    source: 'agent', agent: 'code-reviewer', summary: 'Small and safe.', score: 91, verdict: 'ready', commit: 'abc',
    counts: { bug: 0, risk: 0, nit: 1 }, reviewedAt: '2026-11-13T09:00:00Z',
    merge: { canMerge: true, conflicted: false, vetoes: [] },
    drafts: [
      { id: 1, text: 'rename this', severity: 'nit' },
      { id: 2, text: 'already said', severity: 'risk', posted: true },
      { id: 3, text: 'not worth saying', severity: 'nit' },
    ],
  },
};

interface State {
  reviews?: Record<string, BitbucketReviewView>;
  autoReview?: boolean;
  /** How many reviews the core runs at once; an older core does not say. */
  atOnce?: number;
  merge?: unknown;
  mergeError?: string | null;
  /** The builds page of the branch's latest commit; one build that passed when left out. */
  builds?: unknown;
  buildsError?: string | null;
  /** Whether Bitbucket cut the pull request's diff short. */
  diffCut?: boolean;
  /** The numbers of the builds of the listed commits; no build at all when left out. */
  counts?: unknown;
  /** The pull requests waiting for the user's review; the one above when left out. */
  pullRequests?: BitbucketPullRequest[];
  /** The pull requests the user opened; none when left out. */
  mine?: BitbucketPullRequest[];
}

function answers(state: State, extra: (type: string, payload?: Record<string, unknown>) => unknown = () => undefined) {
  send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
    switch (type) {
      case MessageType.GET_BITBUCKET_PULL_REQUESTS:
        return {
          pullRequests: { values: payload?.role === 'REVIEWER' ? state.pullRequests ?? [pullRequest] : state.mine ?? [] },
          builds: state.counts === undefined ? {} : state.counts,
        };
      case MessageType.GET_BITBUCKET_REVIEWS:
        return { reviews: state.reviews ?? {}, autoReview: state.autoReview ?? true, ...(state.atOnce === undefined ? {} : { atOnce: state.atOnce }) };
      case MessageType.QUEUE_BITBUCKET_REVIEWS: return { status: 'ok', autoReview: true, queued: ['PRJ/app/7'] };
      case MessageType.GET_BITBUCKET_PULL_REQUEST:
        return {
          pullRequest, diff: { ...diff, truncated: state.diffCut ?? false }, activities: { values: [] },
          merge: state.merge === undefined ? { canMerge: true, conflicted: false, vetoes: [] } : state.merge,
          mergeError: state.mergeError ?? null,
          builds: state.builds === undefined ? { values: [{ state: 'SUCCESSFUL', key: 'ci', name: 'CI #40' }] } : state.builds,
          buildsError: state.buildsError ?? null,
          review: state.reviews?.['PRJ/app/7'],
        };
      default: {
        const answer = extra(type, payload);
        if (answer === undefined) throw new Error(`unexpected ${type}`);
        return answer;
      }
    }
  });
}

function renderTab() {
  const Query = makeQueryWrapper(createTestQueryClient());
  return render(<MemoryRouter><Query><PullRequestsTab connected url="https://bitbucket.example.com" /></Query></MemoryRouter>);
}

beforeEach(() => {
  send.mockReset();
  listeners.clear();
  toasts.mockReset();
  toasts.error.mockReset();
  toasts.success.mockReset();
  openUrl.mockClear();
  resetReviews();
});
afterEach(cleanup);

describe('the automatic review of listed pull requests', () => {
  it('hands the listed pull requests to the core once, and follows the review as the core reports it', async () => {
    answers({});
    renderTab();
    const row = await screen.findByRole('button', { name: /PRJ-1: Reset a password/ });
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.QUEUE_BITBUCKET_REVIEWS, {
      pullRequests: [{ projectKey: 'PRJ', slug: 'app', id: 7, commit: 'abc' }],
    }));
    expect(row.getAttribute('data-tone')).toBe('pending');
    expect(within(row).getByText('Waiting')).toBeTruthy();

    push({ key: 'PRJ/app/7', state: 'reviewing', review: null, source: 'model', agent: 'code-reviewer', since: 'now' });
    // The list follows on the next tick: react-query tells its readers in a batch.
    expect(await within(row).findByText('code-reviewer is reading')).toBeTruthy();
    expect(screen.getByRole('region', { name: 'Automatic review' }).getAttribute('data-review-lane')).toBe('reading');

    push(done);
    await waitFor(() => expect(row.getAttribute('data-tone')).toBe('ready'));
    expect(within(row).getByText('Ready to merge')).toBeTruthy();
    expect(row.querySelector('[data-score="91"]')).toBeTruthy();
    const lane = screen.getByRole('region', { name: 'Automatic review' });
    expect(lane.querySelector('[data-lane-count="ready"] dd')?.textContent).toBe('1');
    // Asked once: the same pull request at the same commit is not handed over again.
    expect(send.mock.calls.filter(call => call[0] === MessageType.QUEUE_BITBUCKET_REVIEWS)).toHaveLength(1);
  });

  it('hands nothing over while automatic review is off, and the switch turns it on', async () => {
    answers({ autoReview: false }, type => (type === MessageType.SET_BITBUCKET_AUTO_REVIEW
      ? { jira: { url: null, hasToken: false, jql: null, boardId: null }, bitbucket: { url: 'https://bitbucket.example.com', hasToken: true, autoReview: true }, tokenLocation: 'unknown' }
      : undefined));
    renderTab();
    await screen.findByRole('button', { name: /PRJ-1: Reset a password/ });
    const toggle = await screen.findByRole('switch', { name: 'Review by itself' });
    await waitFor(() => expect(toggle).toBeEnabled());
    expect(toggle.getAttribute('aria-checked')).toBe('false');
    expect(screen.getByText('Off. A pull request is reviewed only when you ask.')).toBeTruthy();
    expect(send.mock.calls.some(call => call[0] === MessageType.QUEUE_BITBUCKET_REVIEWS)).toBe(false);

    fireEvent.click(toggle);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.SET_BITBUCKET_AUTO_REVIEW, { enabled: true }));
    await waitFor(() => expect(send.mock.calls.some(call => call[0] === MessageType.QUEUE_BITBUCKET_REVIEWS)).toBe(true));
  });
});

describe('a pull request with a saved review', () => {
  it('opens with the readiness panel: Bitbucket\'s answer and the agent\'s score as separate gates', async () => {
    answers({ reviews: { 'PRJ/app/7': done } });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    const panel = await screen.findByRole('region', { name: 'Merge readiness' });
    expect(panel.getAttribute('data-merge-readiness')).toBe('ready');
    expect(within(panel).getByRole('heading', { name: 'Ready to merge' })).toBeTruthy();
    expect(within(panel).getByRole('img', { name: 'code-reviewer scores this 91 out of 100' })).toBeTruthy();
    const gates = within(panel).getAllByRole('listitem');
    expect(gates.map(gate => `${gate.getAttribute('data-gate')}:${gate.getAttribute('data-tone')}`))
      .toEqual(['conflicts:ready', 'checks:ready', 'builds:ready', 'reviewers:ready', 'agent:ready']);
    // The light crosses every gate.
    expect(gates.every(gate => gate.hasAttribute('data-lit'))).toBe(true);
    expect(within(panel).getByText('91%, nothing that must change')).toBeTruthy();
    expect(within(panel).getByText('Approved: 1 of 1')).toBeTruthy();
  }, 10_000);

  it('says the risks beside Ready to merge, on the row and in the panel', async () => {
    const risky: BitbucketReviewView = {
      ...done,
      review: { ...done.review!, audited: true, score: 88, counts: { bug: 0, risk: 1, nit: 0 }, drafts: [{ id: 1, text: 'may be slow', severity: 'risk' }] },
    };
    answers({ reviews: { 'PRJ/app/7': risky }, builds: null });
    renderTab();
    const row = await screen.findByRole('button', { name: /PRJ-1: Reset a password/ });
    await waitFor(() => expect(row.querySelector('[data-readiness]')?.textContent).toBe('Ready to merge · 1 risk'));
    fireEvent.click(row);
    const panel = await screen.findByRole('region', { name: 'Merge readiness' });
    expect(within(panel).getByRole('heading', { name: 'Ready to merge' })).toBeTruthy();
    // The builds are not known here: said, and holding nothing up.
    expect(within(panel).getByText(
      'Bitbucket allows the merge. The review found no bug, but 1 risk to look at. Bitbucket did not say how the builds went.',
    )).toBeTruthy();
  }, 10_000);

  it('looks at the builds of every listed pull request, reviewed or not', async () => {
    const tagOf = async (counts: unknown, review: Partial<BitbucketReviewView['review']> = {}) => {
      answers({ reviews: { 'PRJ/app/7': { ...done, review: { ...done.review!, ...review } } }, counts });
      const { unmount } = renderTab();
      const row = await screen.findByRole('button', { name: /PRJ-1: Reset a password/ });
      await waitFor(() => expect(row.querySelector('[data-score="91"]')).toBeTruthy());
      const text = row.querySelector('[data-readiness]')?.textContent;
      unmount();
      return text;
    };
    expect(await tagOf({ abc: { successful: 1, inProgress: 0, failed: 1 } })).toBe('Not ready · builds');
    expect(await tagOf({ abc: { successful: 1, inProgress: 1, failed: 0 } })).toBe('Waiting');
    expect(await tagOf({ abc: { successful: 1, inProgress: 0, failed: 0 } })).toBe('Ready to merge');
    // Another commit's numbers say nothing of this one, which has no build.
    expect(await tagOf({ other: { failed: 1 } })).toBe('Ready to merge');
    // Not counted: the builds saved with the review of this commit stand in, else they are unknown.
    expect(await tagOf(null, { builds: { values: [{ state: 'FAILED', key: 'ci' }] } })).toBe('Not ready · builds');
    expect(await tagOf(null)).toBe('Ready to merge · builds unknown');
    // That none was reported when the review ended does not say that none is now.
    expect(await tagOf(null, { builds: { values: [] } })).toBe('Ready to merge · builds unknown');
  }, 20_000);

  it('never draws a review that did not look at everything as a plain yes', async () => {
    const partly: BitbucketReviewView = {
      ...done,
      review: {
        ...done.review!, source: 'model', unread: { files: ['src/far.rs'], count: 1, why: ['server'] },
        previous: { commit: 'old', score: 60, verdict: 'blocked', kept: 0, carried: 1, gone: 1, new: 0 },
        drafts: [{ id: 1, text: 'may be empty', severity: 'risk', earlier: 3, carriedOver: true }],
      },
    };
    answers({ reviews: { 'PRJ/app/7': partly } });
    renderTab();
    const row = await screen.findByRole('button', { name: /PRJ-1: Reset a password/ });
    await waitFor(() => expect(row.querySelector('[data-readiness]')?.textContent).toBe('Look before merging · agent review'));
    const lane = screen.getByRole('region', { name: 'Automatic review' });
    expect(lane.querySelector('[data-lane-count="ready"] dd')?.textContent).toBe('0');
    expect(lane.querySelector('[data-lane-count="caution"] dd')?.textContent).toBe('1');
    fireEvent.click(row);
    const panel = await screen.findByRole('region', { name: 'Merge readiness' });
    expect(panel.getAttribute('data-merge-readiness')).toBe('caution');
    expect(within(panel).getByText('91%, not a full review')).toBeTruthy();
    expect(within(panel).getByText('code-reviewer found no bug, but this is not a full review.')).toBeTruthy();
    // Its gate is open and names everything that was left out, the files with it.
    expect([...panel.querySelectorAll('[data-detail-caveat]')].map(each => each.getAttribute('data-detail-caveat')))
      .toEqual(['partial', 'unread', 'carried']);
    expect(within(panel).getByText('1 changed file may not have been read in full.').closest('p')?.getAttribute('title')).toBe('src/far.rs');
    fireEvent.click(screen.getByRole('tab', { name: 'Review drafts (1)' }));
    expect(await screen.findByRole('heading', { name: 'No bug found, but this is not a full review' })).toBeTruthy();
    expect([...document.querySelectorAll('[data-review-caveat]')].map(each => each.getAttribute('data-review-caveat'))).toEqual(['unread', 'carried']);
    expect(document.querySelector('[data-review-caveat="carried"]')?.textContent).toBe('1 finding of the review before it was not checked again.');
    expect(document.querySelector('[data-draft] [data-carried]')?.textContent).toBe('not checked again');
  }, 10_000);

  it('says what was not checked in place of Ready to merge', async () => {
    const risky: BitbucketReviewView = {
      ...done,
      review: {
        ...done.review!, source: 'agent', reviewers: 2, audited: true, auditCutShort: true, models: ['model-a', 'model-b'],
        score: 88, counts: { bug: 0, risk: 1, nit: 0 }, drafts: [{ id: 1, text: 'may be slow', severity: 'risk' }],
      },
    };
    answers({ reviews: { 'PRJ/app/7': risky } });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    const panel = await screen.findByRole('region', { name: 'Merge readiness' });
    expect(within(panel).queryByRole('heading', { name: 'Ready to merge' })).toBeNull();
    expect(within(panel).getByText('88%, not a full review')).toBeTruthy();
    // Said once, in the line that says who read it.
    expect(panel.textContent!.split('The auditor was stopped before it was done, so some findings may be unchecked.')).toHaveLength(2);
    expect(within(panel).queryByText(/nothing/i)).toBeNull();
    fireEvent.click(screen.getByRole('tab', { name: 'Review drafts (1)' }));
    expect(await screen.findByRole('heading', { name: 'No bug found, 1 risk to look at' })).toBeTruthy();
    expect(screen.getByText('2 reviewers, partly checked')).toBeTruthy();
    expect(document.querySelector('.board-findings-source')?.getAttribute('title')).toContain('Models: model-a, model-b.');
  }, 10_000);

  it('goes by the builds the review of this commit ended with when Bitbucket does not answer now, and says that it did not', async () => {
    const failed: BitbucketReviewView = { ...done, review: { ...done.review!, builds: { values: [{ state: 'FAILED', key: 'ci', name: 'CI #40' }] } } };
    const open = async (view: BitbucketReviewView) => {
      answers({ reviews: { 'PRJ/app/7': view }, builds: null, buildsError: 'The build status did not come.' });
      renderTab();
      fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
      return screen.findByRole('region', { name: 'Merge readiness' });
    };
    const panel = await open(failed);
    expect(panel.getAttribute('data-merge-readiness')).toBe('blocked');
    expect(within(panel).getByText('CI #40')).toBeTruthy();
    expect(panel.textContent).toContain('The build status did not come.');
    cleanup();
    // The builds of another commit say nothing of this one.
    const other = await open({ ...failed, review: { ...failed.review!, commit: 'older' } });
    expect(within(other).queryByText('CI #40')).toBeNull();
  }, 10_000);

  it('opens nothing for a finding in a file Bitbucket left out of its diff, and says why', async () => {
    const far = { id: 1, text: 'src/far.rs:812: leaks the handle', severity: 'bug', anchor: { path: 'src/far.rs' }, place: { path: 'src/far.rs', line: 812 } };
    const near = { id: 2, text: 'src/a.rs:90: races', severity: 'bug', anchor: { path: 'src/a.rs' }, place: { path: 'src/a.rs', line: 90 } };
    const open = async (diffCut: boolean) => {
      answers({ diffCut, reviews: { 'PRJ/app/7': { ...done, review: { ...done.review!, drafts: [far, near] } } } });
      renderTab();
      fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
      fireEvent.click(await screen.findByRole('tab', { name: 'Review drafts (2)' }));
      return waitFor(() => document.querySelector<HTMLElement>('[data-file="src/far.rs"]')!);
    };
    // Of a whole diff the file left it since the review.
    expect(within(await open(false)).getAllByTitle(/src\/far\.rs(:812)? is not in the pull request's diff any more/)).toHaveLength(2);
    cleanup();
    const group = await open(true);
    expect(within(group).queryByRole('button', { name: /Open in Changes|line 812/i })).toBeNull();
    expect(within(group).getAllByTitle(/left src\/far\.rs(:812)? out of it/)).toHaveLength(2);
    // Of a file the diff has, the file opens, though the diff does not show the line.
    const other = document.querySelector<HTMLElement>('[data-file="src/a.rs"]')!;
    expect(within(other).getAllByRole('button', { name: /Open in Changes|line 90/i })).toHaveLength(2);
  }, 10_000);

  it('says what Bitbucket refuses in its own words, and the light stops at that gate', async () => {
    answers({ reviews: { 'PRJ/app/7': done }, merge: { canMerge: false, conflicted: false, vetoes: [{ summaryMessage: 'Requires a successful build' }] } });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    const panel = await screen.findByRole('region', { name: 'Merge readiness' });
    expect(panel.getAttribute('data-merge-readiness')).toBe('blocked');
    expect(within(panel).getByRole('heading', { name: 'Not ready to merge' })).toBeTruthy();
    expect(within(panel).getByText('Requires a successful build')).toBeTruthy();
    const lit = within(panel).getAllByRole('listitem').map(gate => gate.hasAttribute('data-lit'));
    expect(lit).toEqual([true, false, false, false, false]);
  }, 10_000);

  it('names the gate that holds a well-scored pull request back on its row', async () => {
    const vetoed: BitbucketReviewView = {
      ...done,
      review: { ...done.review!, merge: { canMerge: false, conflicted: false, vetoes: [{ summaryMessage: 'Requires a successful build' }] } },
    };
    answers({ reviews: { 'PRJ/app/7': vetoed } });
    renderTab();
    const row = await screen.findByRole('button', { name: /PRJ-1: Reset a password/ });
    const tag = await waitFor(() => {
      const found = row.querySelector('[data-readiness]');
      expect(found).toBeTruthy();
      return found!;
    });
    expect(tag.getAttribute('data-blocker')).toBe('checks');
    expect(tag.textContent).toBe('Not ready · merge check');
  }, 10_000);

  it('waits for approvals when they are all Bitbucket asks for: the light goes on and nothing reads as a fault', async () => {
    answers({ reviews: { 'PRJ/app/7': done }, merge: { canMerge: false, conflicted: false, vetoes: [
      { summaryMessage: 'Requires approvals', detailedMessage: 'You still need 2 approvals before this pull request can be merged.' },
    ] } });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    const panel = await screen.findByRole('region', { name: 'Merge readiness' });
    expect(panel.getAttribute('data-merge-readiness')).toBe('pending');
    expect(within(panel).getByRole('heading', { name: 'Waiting for approvals' })).toBeTruthy();
    expect(within(panel).getByText('Bitbucket allows the merge once enough reviewers approve. Nothing in the change holds it back.')).toBeTruthy();
    const gates = within(panel).getAllByRole('listitem');
    expect(gates.map(gate => `${gate.getAttribute('data-gate')}:${gate.getAttribute('data-tone')}`))
      .toEqual(['conflicts:ready', 'checks:pending', 'builds:ready', 'reviewers:ready', 'agent:ready']);
    expect(gates.every(gate => gate.hasAttribute('data-lit'))).toBe(true);
    // Its words are a click away, drawn as waiting.
    fireEvent.click(within(panel).getByRole('button', { name: /^Merge checks/ }));
    const checks = within(panel).getByRole('region', { name: 'Merge checks: details' });
    expect(checks.querySelector('[data-veto]')?.getAttribute('data-tone')).toBe('pending');
    expect(within(checks).getByText('You still need 2 approvals before this pull request can be merged.')).toBeTruthy();
  }, 10_000);

  it('brings the saved drafts into the page, posts one by its number and tells the core what was discarded', async () => {
    answers({ reviews: { 'PRJ/app/7': done } }, type => {
      if (type === MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT) return { status: 'ok', comment: { id: 1 } };
      if (type === MessageType.DELETE_BITBUCKET_REVIEW_DRAFTS) return { status: 'ok', review: done };
      return undefined;
    });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: 'Review drafts (2)' }));
    expect(await screen.findByText('Small and safe.')).toBeTruthy();
    const rowOf = (text: string) => screen.getByText(text).closest<HTMLElement>('[data-finding]')!;
    // The one that was posted before waits, closed, at the end, and cannot be chosen again.
    const postedGroup = screen.getByRole('region', { name: 'Posted to Bitbucket' });
    expect(within(postedGroup).queryByText('already said')).toBeNull();
    fireEvent.click(within(postedGroup).getByRole('button', { name: 'Posted to Bitbucket' }));
    expect(within(rowOf('already said')).getByText('Posted')).toBeTruthy();
    expect(within(rowOf('already said')).queryByRole('checkbox')).toBeNull();

    // A discarded draft can be taken back while the tab is open, and leaves the saved review once
    // the tab closes, so it does not come back with the next start.
    fireEvent.click(within(rowOf('not worth saying')).getByRole('button', { name: 'Discard' }));
    expect(screen.queryByText('not worth saying')).toBeNull();
    expect(screen.getByText('Draft discarded.')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
    fireEvent.click(within(rowOf('not worth saying')).getByRole('button', { name: 'Discard' }));
    expect(screen.getByRole('tab', { name: 'Review drafts (1)' })).toBeTruthy();
    expect(send.mock.calls.some(call => call[0] === MessageType.DELETE_BITBUCKET_REVIEW_DRAFTS)).toBe(false);
    fireEvent.click(screen.getByRole('tab', { name: /^Changes/ }));
    // Discarded one by one: the core remembers it, so the next review does not raise it again.
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.DELETE_BITBUCKET_REVIEW_DRAFTS, { projectKey: 'PRJ', slug: 'app', id: 7, draftIds: [3], reviewedAt: '2026-11-13T09:00:00Z', remember: true }));
    fireEvent.click(screen.getByRole('tab', { name: 'Review drafts (1)' }));
    expect(await screen.findByText('rename this')).toBeTruthy();
    expect(screen.queryByText('Draft discarded.')).toBeNull();

    // Nothing can be posted until a draft is chosen.
    expect(screen.getByRole('button', { name: 'Post to Bitbucket' })).toBeDisabled();
    fireEvent.click(within(rowOf('rename this')).getByRole('checkbox', { name: 'Choose this draft' }));
    expect(screen.getByText('1 of 1 chosen')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Post to Bitbucket (1)' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT, {
      projectKey: 'PRJ', slug: 'app', id: 7, text: 'rename this', anchor: undefined, draftId: 1, reviewedAt: '2026-11-13T09:00:00Z',
    }));
    // Both posted ones are at the end now, and with nothing left to post the bar is gone.
    await waitFor(() => expect(screen.getByRole('region', { name: 'Posted to Bitbucket' }).querySelector('[data-kind="posted"]')?.textContent).toBe('2'));
    expect(screen.queryByRole('region', { name: 'Chosen drafts' })).toBeNull();
  }, 10_000);

  it('says on the Review drafts tab that reviewers and an auditor made it', async () => {
    const team: BitbucketReviewView = { ...done, review: { ...done.review!, source: 'agent', reviewers: 3, audited: true } };
    answers({ reviews: { 'PRJ/app/7': team } });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: 'Review drafts (2)' }));
    expect(await screen.findByText('Small and safe.')).toBeTruthy();
    // A short mark beside the review's other facts, its whole story in the tooltip.
    const mark = document.querySelector<HTMLElement>('.board-findings-source')!;
    expect(mark.textContent).toMatch(/^3 reviewers: Reviewed by 3 reviewers of the built-in agent at the same time/);
    expect(mark.getAttribute('title')).toMatch(/An auditor checked their findings/);
    // A first review says nothing of one before it.
    expect(document.querySelector('[data-review-previous]')).toBeNull();
  });

  it('says what became of the findings of the review before it, and what was left out', async () => {
    const after: BitbucketReviewView = {
      ...done,
      review: {
        ...done.review!,
        previous: { commit: '0123abc4567', score: 60, verdict: 'changes', reviewedAt: '2026-11-12T09:00:00Z', kept: 1, gone: 3, new: 1 },
        heldBack: 2,
      },
    };
    answers({ reviews: { 'PRJ/app/7': after } });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: 'Review drafts (2)' }));
    expect(await screen.findByText('Small and safe.')).toBeTruthy();
    const line = document.querySelector<HTMLElement>('[data-review-previous]')!;
    expect(line.textContent).toBe(
      'Since the review before it (60/100): 1 still found, 3 no longer found, 1 new. '
      + '2 new small findings in code that has not changed since that review were left out.',
    );
    expect(line.querySelector('[data-review-held-back]')?.getAttribute('title')).toMatch(/adds only bugs it can show with a concrete case/);
  });
});

const openPullRequest = async () => {
  fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
  return screen.findByRole('region', { name: 'Merge readiness' });
};

/** The core's first answer about the reviews has arrived (the page hands the list over right after it), so a push is not overwritten by it. */
const listIsKnown = () => waitFor(() => expect(send.mock.calls.some(call => call[0] === MessageType.QUEUE_BITBUCKET_REVIEWS)).toBe(true));

describe('a review that visibly works', () => {
  it('says its place in line, follows the steps with a clock, then says when it was made and how long it took', async () => {
    answers({});
    renderTab();
    const row = await screen.findByRole('button', { name: /PRJ-1: Reset a password/ });
    expect(row.getAttribute('data-review-state')).toBe('none');
    await listIsKnown();

    push({ key: 'PRJ/app/7', state: 'queued', review: null, queuedAt: new Date().toISOString(), position: 2 });
    expect(await within(row).findByText('Place in line: 2. It starts by itself.')).toBeTruthy();
    push({ key: 'PRJ/app/7', state: 'queued', review: null, position: 1 });
    expect(await within(row).findByText('Next in line. It starts by itself.')).toBeTruthy();

    push(reviewingAt(7));
    expect(await within(row).findByText('Reading the diff')).toBeTruthy();
    expect(row.getAttribute('data-review-state')).toBe('reviewing');
    const steps = () => Array.from(row.querySelectorAll('.board-progress__dot')).map(dot => dot.getAttribute('data-step'));
    expect(steps()).toEqual(['done', 'now', 'next', 'next', 'next']);
    expect(within(row).getByText('Step 2 of 5')).toBeTruthy();
    expect(row.querySelector('[data-clock="total"]')?.textContent).toMatch(/^0:0\d$/);

    const diffStats = { files: 12, added: 340, removed: 120 };
    push(reviewingAt(7, { stage: 'model', diffStats }));
    expect(await within(row).findByText('The model is reading the diff (files: 12, +340 −120)')).toBeTruthy();
    expect(steps()).toEqual(['done', 'done', 'now', 'next', 'next']);
    push(reviewingAt(7, { stage: 'model', diffStats, received: 1240 }));
    expect(await within(row).findByText('The model is writing its reply. Characters received: 1,240')).toBeTruthy();

    // The same line turns into the result: no step is left behind.
    push({ ...done, review: { ...done.review!, durationMs: 38_000 } });
    expect(await within(row).findByText(/^Reviewed .+, in 38 sec$/)).toBeTruthy();
    expect(row.querySelector('.board-progress__dot')).toBeNull();
    expect(row.getAttribute('data-review-state')).toBe('done');
  });

  it('shows the running review in the panel and on the Review drafts tab, with what such a review usually takes', async () => {
    const took = (id: number, durationMs: number): BitbucketReviewView => ({ ...done, key: `PRJ/app/${id}`, review: { ...done.review!, source: 'model', durationMs } });
    answers({ reviews: {
      'PRJ/app/1': took(1, 30_000), 'PRJ/app/2': took(2, 41_000), 'PRJ/app/3': took(3, 90_000),
      'PRJ/app/7': reviewingAt(7, { stage: 'model', diffStats: { files: 3, added: 10, removed: 2 } }),
    } });
    renderTab();
    const panel = await openPullRequest();
    expect(within(panel).getByRole('heading', { name: 'Being reviewed' })).toBeTruthy();
    const progress = within(panel).getByRole('group', { name: 'Review progress' });
    expect(within(progress).getAllByRole('listitem').map(step => `${step.getAttribute('data-stage')}:${step.getAttribute('data-step')}`))
      .toEqual(['pullRequest:done', 'diff:done', 'model:now', 'drafts:next', 'merge:next']);
    expect(within(progress).getByText('Model').closest('li')?.getAttribute('aria-current')).toBe('step');
    expect(within(progress).getByText('The model is reading the diff (files: 3, +10 −2)')).toBeTruthy();
    expect(progress.querySelector('[data-clock="step"]')?.textContent).toMatch(/^0:0\d$/);
    // The middle of 30, 41 and 90 seconds, said roundly.
    expect(within(progress).getByText('A review like this usually takes about 40 sec.')).toBeTruthy();

    fireEvent.click(screen.getByRole('tab', { name: 'Review drafts' }));
    const card = await waitFor(() => {
      const found = document.querySelector<HTMLElement>('[data-review-running="reviewing"]');
      expect(found).toBeTruthy();
      return found!;
    });
    expect(within(card).getByRole('group', { name: 'Review progress' })).toBeTruthy();
    // Beside the steps, the agent's own line says only that it works.
    expect(within(card).getByText('Reviewing now')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Reviewing...' })).toBeDisabled();

    // Its last step, then the result takes the step line's place.
    push(reviewingAt(7, { stage: 'merge' }));
    expect(await within(card).findByText('Asking Bitbucket whether it can be merged')).toBeTruthy();
    push({ ...done, review: { ...done.review!, durationMs: 38_000 } });
    await waitFor(() => expect(document.querySelector('[data-review-running]')).toBeNull());
    // The panel is one line on this tab; the review's head says when it was made and how long it took.
    const compact = screen.getByRole('region', { name: 'Merge readiness' });
    expect(compact.hasAttribute('data-compact')).toBe(true);
    expect(within(compact).queryByRole('group', { name: 'Review progress' })).toBeNull();
    expect(document.querySelector('[data-reviewed]')?.textContent).toMatch(/^Reviewed .+, in 38 sec$/);
    // Opened, the whole panel says it too.
    fireEvent.click(within(compact).getByRole('button', { name: 'Show the whole readiness panel' }));
    const whole = screen.getByRole('region', { name: 'Merge readiness' });
    expect(whole.hasAttribute('data-compact')).toBe(false);
    expect(within(whole).getByText(/^Reviewed .+, in 38 sec$/)).toBeTruthy();
    expect(within(whole).getByRole('button', { name: 'Show the readiness panel in one line' })).toBeTruthy();
  }, 10_000);

  it('says nothing about the usual time while fewer than three reviews are known, and draws no steps for a core that names none', async () => {
    answers({ reviews: {
      'PRJ/app/1': { ...done, key: 'PRJ/app/1', review: { ...done.review!, durationMs: 30_000 } },
      'PRJ/app/7': { key: 'PRJ/app/7', state: 'reviewing', review: null, source: 'model', agent: 'code-reviewer', since: new Date().toISOString() },
    } });
    renderTab();
    const panel = await openPullRequest();
    const progress = within(panel).getByRole('group', { name: 'Review progress' });
    expect(within(progress).queryAllByRole('listitem')).toHaveLength(0);
    // What it does is said once, by the agent's own line; the step line keeps the clock.
    expect(within(panel).getAllByText('Reading the diff')).toHaveLength(1);
    expect(within(progress).queryByText('Reading the diff')).toBeNull();
    expect(progress.querySelector('[data-clock="total"]')?.textContent).toMatch(/^Running for 0:0\d\.$/);
    expect(progress.querySelector('[data-usual]')).toBeNull();
  }, 10_000);
});

describe('the crew in the lane', () => {
  it('shows one agent for each pull request that is being read, how many wait, and opens the one that is clicked', async () => {
    answers({ atOnce: 3, pullRequests: [pullRequest, numbered(8), numbered(9), numbered(10)] });
    renderTab();
    await screen.findByRole('button', { name: /PRJ-1: Reset a password/ });
    const lane = screen.getByRole('region', { name: 'Automatic review' });
    // Nothing runs: the lane is the calm strip, with no crew.
    expect(within(lane).queryByRole('group', { name: 'Agents at work' })).toBeNull();
    await listIsKnown();

    push(reviewingAt(7, { stage: 'model' }));
    push(reviewingAt(8));
    push(reviewingAt(9, { stage: 'pullRequest' }));
    push({ key: 'PRJ/app/10', state: 'queued', review: null, position: 1 });
    const crew = await within(lane).findByRole('group', { name: 'Agents at work' });
    await waitFor(() => expect(Array.from(crew.querySelectorAll('[data-crew-unit]')).map(unit => unit.getAttribute('data-crew-unit'))).toEqual(['7', '8', '9']));
    expect(within(crew).getByRole('button', { name: 'Open pull request #7. code-reviewer: The model is reading the diff' })).toBeTruthy();
    expect(within(crew).getByRole('button', { name: 'Open pull request #9. code-reviewer: Reading the pull request from Bitbucket' })).toBeTruthy();
    expect(crew.querySelectorAll('.board-crew__clock')).toHaveLength(3);
    expect(crew.querySelectorAll('.board-orbit')).toHaveLength(3);
    await waitFor(() => expect(within(crew).getByText('In line: 1')).toBeTruthy());
    // How many work at once came with the first answer and outlives the pushes.
    expect(within(lane).getByText('Agents at work: 3. In line: 1. At most 3 work at the same time.')).toBeTruthy();
    expect(lane.getAttribute('data-review-lane')).toBe('reading');

    fireEvent.click(within(crew).getByRole('button', { name: 'Open pull request #8. code-reviewer: Reading the diff' }));
    expect(await screen.findByRole('dialog', { name: 'Pull request #8' })).toBeTruthy();
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.GET_BITBUCKET_PULL_REQUEST, { projectKey: 'PRJ', slug: 'app', id: 8 }));
  }, 10_000);

  it('names the user\'s team on its crew unit, its row and the lane while it reads, and in the panel once saved', async () => {
    answers({ atOnce: 3 });
    renderTab();
    const row = await screen.findByRole('button', { name: /PRJ-1: Reset a password/ });
    const lane = screen.getByRole('region', { name: 'Automatic review' });
    await listIsKnown();

    const backend = { id: 't-1', name: 'Backend', agents: ['code-reviewer', 'debugger'], color: 'cyan' };
    push(reviewingAt(7, { source: 'agent', stage: 'model', team: backend, reviewers: { done: 1, total: 2 } }));
    const crew = await within(lane).findByRole('group', { name: 'Agents at work' });
    const unit = await within(crew).findByRole('button', { name: 'Open pull request #7. Team Backend: The team Backend is reading the branch: 1 of 2 done' });
    // The team's round mark, not the agent's.
    expect(unit.closest('[data-review-team]')?.getAttribute('data-review-team')).toBe('t-1');
    expect(unit.querySelector('[data-identity-mark]')?.getAttribute('data-identity-mark')).toBe('team');
    expect(unit.querySelector('[data-identity-mark]')?.getAttribute('data-identity-color')).toBe('cyan');
    expect(within(row).getByText('Team Backend is reading')).toBeTruthy();

    push({ ...done, review: { ...done.review!, source: 'agent', reviewers: 2, audited: true, team: { ...backend, unavailable: ['gone-agent'] } } });
    await waitFor(() => expect(row.getAttribute('data-tone')).toBe('ready'));
    fireEvent.click(row);
    const panel = await screen.findByRole('region', { name: 'Merge readiness' });
    const presence = panel.querySelector<HTMLElement>('[data-agent-presence]')!;
    expect(presence.getAttribute('data-review-team')).toBe('t-1');
    expect(presence.textContent).toContain('Team Backend');
    expect(presence.querySelector('[data-identity-mark]')?.getAttribute('data-identity-mark')).toBe('team');
    // The lane's own mark is the agent's again once nothing reads.
    expect(lane.querySelector('[data-identity-mark="team"]')).toBeNull();
  }, 10_000);

  it('says the reviews go one at a time, and until when they rest while the gateway asked for a long wait', async () => {
    answers({ atOnce: 1, pullRequests: [pullRequest, numbered(8), numbered(9)] });
    renderTab();
    await screen.findByRole('button', { name: /PRJ-1: Reset a password/ });
    const lane = screen.getByRole('region', { name: 'Automatic review' });
    await listIsKnown();

    // Nothing runs and the line rests: the lane says until when, and how many wait.
    const until = new Date(Date.now() + 30 * 60_000).toISOString();
    push({ key: 'PRJ/app/8', state: 'queued', review: null, position: 1, restUntil: until });
    expect(await within(lane).findByText(/^The model's gateway asked for a long wait, so it is left to the chats: the next review starts after .+\. In line: 1$/)).toBeTruthy();
    expect(lane.getAttribute('data-review-lane')).toBe('idle');

    // One the user asked for runs meanwhile: the crew line keeps the rest, and says one at a time.
    push(reviewingAt(7, { stage: 'model' }));
    expect(await within(lane).findByText(/^Agents at work: 1\. In line: 1\. Automatic reviews run one at a time\. The model's gateway asked for a long wait/)).toBeTruthy();

    // A rest that is over says nothing more.
    push({ key: 'PRJ/app/8', state: 'queued', review: null, position: 1, restUntil: new Date(Date.now() - 1000).toISOString() });
    expect(await within(lane).findByText('Agents at work: 1. In line: 1. Automatic reviews run one at a time.')).toBeTruthy();
  }, 10_000);
});

describe('gates that open', () => {
  it('opens the gate that blocks by itself with each veto in Bitbucket\'s words, and one gate at a time after that', async () => {
    answers({ reviews: { 'PRJ/app/7': done }, merge: { canMerge: false, conflicted: false, vetoes: [
      { summaryMessage: 'Requires 2 approvals', detailedMessage: 'You need 2 approvals before this pull request can be merged.' },
      { detailedMessage: 'The build has not finished.' },
    ] } });
    renderTab();
    const panel = await openPullRequest();
    const gate = (name: RegExp) => within(panel).getByRole('button', { name });
    expect(gate(/^Merge checks/).getAttribute('aria-expanded')).toBe('true');
    expect(gate(/^Conflicts/).getAttribute('aria-expanded')).toBe('false');
    const checks = within(panel).getByRole('region', { name: 'Merge checks: details' });
    expect(gate(/^Merge checks/).getAttribute('aria-controls')).toBe(checks.id);
    expect(checks.querySelectorAll('[data-veto]')).toHaveLength(2);
    expect(within(checks).getByText('Requires 2 approvals')).toBeTruthy();
    expect(within(checks).getByText('You need 2 approvals before this pull request can be merged.')).toBeTruthy();
    expect(within(checks).getByText('The build has not finished.')).toBeTruthy();
    fireEvent.click(within(checks).getByRole('button', { name: 'Open in Bitbucket' }));
    expect(openUrl).toHaveBeenCalledWith('https://bitbucket.example.com/projects/PRJ/repos/app/pull-requests/7');

    fireEvent.click(gate(/^Reviewers/));
    expect(gate(/^Merge checks/).getAttribute('aria-expanded')).toBe('false');
    expect(within(panel).queryByRole('region', { name: 'Merge checks: details' })).toBeNull();
    const reviewers = within(panel).getByRole('region', { name: 'Reviewers: details' });
    expect(within(reviewers).getByText('Ann Smith')).toBeTruthy();
    expect(within(reviewers).getByText('approved')).toBeTruthy();

    fireEvent.click(gate(/^Agent review/));
    const agent = within(panel).getByRole('region', { name: 'Agent review: details' });
    expect(within(agent).getByText('Score: 91 of 100')).toBeTruthy();
    expect(Array.from(agent.querySelectorAll('[data-count]')).map(chip => chip.textContent)).toEqual(['Bugs: 0', 'Risks: 0', 'Small things: 1']);
    // The summary is on the screen once: here now, and on the Review drafts tab once that is open.
    expect(screen.getAllByText('Small and safe.')).toHaveLength(1);
    expect(within(agent).getByText('Small and safe.')).toBeTruthy();

    // The open gate closes with a second click.
    fireEvent.click(gate(/^Agent review/));
    expect(within(panel).queryByRole('region', { name: /details$/ })).toBeNull();

    fireEvent.click(gate(/^Agent review/));
    fireEvent.click(within(within(panel).getByRole('region', { name: 'Agent review: details' })).getByRole('button', { name: 'Open the review drafts' }));
    expect((await screen.findByRole('tab', { name: 'Review drafts (2)' })).getAttribute('aria-selected')).toBe('true');
    await waitFor(() => expect(screen.getAllByText('Small and safe.')).toHaveLength(1));
    // There the panel is one line: each gate a small mark, none of them open.
    const compact = screen.getByRole('region', { name: 'Merge readiness' });
    expect(compact.hasAttribute('data-compact')).toBe(true);
    expect(within(compact).queryByText('Small and safe.')).toBeNull();
    expect(within(compact).queryByRole('region', { name: /details$/ })).toBeNull();
    expect(Array.from(compact.querySelectorAll('[data-gate]')).map(mark => `${mark.getAttribute('data-gate')}:${mark.getAttribute('data-tone')}`))
      .toEqual(['conflicts:ready', 'checks:blocked', 'builds:ready', 'reviewers:ready', 'agent:ready']);
  }, 10_000);

  it('opens the conflicts gate with what it means, and keeps every gate closed when nothing stands in the way', async () => {
    answers({ reviews: { 'PRJ/app/7': done }, merge: { canMerge: false, conflicted: true, vetoes: [] } });
    const first = renderTab();
    let panel = await openPullRequest();
    const conflicts = within(panel).getByRole('region', { name: 'Conflicts: details' });
    expect(within(conflicts).getByText(/Bring the target into the branch/)).toBeTruthy();
    expect(within(conflicts).getByRole('button', { name: 'Open in Bitbucket' })).toBeTruthy();
    first.unmount();

    answers({ reviews: { 'PRJ/app/7': done } });
    renderTab();
    panel = await openPullRequest();
    expect(within(panel).getAllByRole('button', { name: /Details$/ }).map(each => each.getAttribute('aria-expanded'))).toEqual(['false', 'false', 'false', 'false', 'false']);
    expect(within(panel).queryByRole('region', { name: /details$/ })).toBeNull();
  }, 10_000);

  it('stops the light at a failed build, opens it with its page, and lets a build server that reported nothing pass', async () => {
    answers({ reviews: { 'PRJ/app/7': done }, builds: { values: [
      { state: 'SUCCESSFUL', key: 'lint', name: 'Lint' },
      { state: 'FAILED', key: 'ci', name: 'CI #41', url: 'https://ci.example.com/41', description: '2 tests failed' },
      { state: 'FAILED', key: 'js', name: 'Script', url: 'javascript:alert(1)' },
    ] } });
    const first = renderTab();
    let panel = await openPullRequest();
    expect(panel.getAttribute('data-merge-readiness')).toBe('blocked');
    expect(within(panel).getByText('Failed: 2 of 3')).toBeTruthy();
    expect(within(panel).getAllByRole('listitem').map(gate => gate.hasAttribute('data-lit'))).toEqual([true, true, false, false, false]);
    const builds = within(panel).getByRole('region', { name: 'Builds: details' });
    // The failed ones first, each with Bitbucket's words for it.
    expect([...builds.querySelectorAll('[data-build]')].map(each => each.getAttribute('data-build'))).toEqual(['ci', 'js', 'lint']);
    expect(within(builds).getByText('2 tests failed')).toBeTruthy();
    // Only a web address is opened.
    const opens = within(builds).getAllByRole('button', { name: 'Open the build' });
    expect(opens).toHaveLength(1);
    fireEvent.click(opens[0]);
    expect(openUrl).toHaveBeenCalledWith('https://ci.example.com/41');
    first.unmount();

    answers({ reviews: { 'PRJ/app/7': done }, builds: { values: [] } });
    renderTab();
    panel = await openPullRequest();
    expect(panel.getAttribute('data-merge-readiness')).toBe('ready');
    expect(within(panel).getByText('None reported')).toBeTruthy();
    expect(within(panel).getAllByRole('listitem').every(gate => gate.hasAttribute('data-lit'))).toBe(true);
  }, 10_000);

  it('says so when Bitbucket refuses without naming a check', async () => {
    answers({ reviews: { 'PRJ/app/7': done }, merge: { canMerge: false, conflicted: false } });
    renderTab();
    const panel = await openPullRequest();
    const checks = within(panel).getByRole('region', { name: 'Merge checks: details' });
    expect(within(checks).getByText('Bitbucket refuses this merge and names no check. Its page for the pull request may say why.')).toBeTruthy();
    expect(checks.querySelector('[data-veto]')).toBeNull();
  }, 10_000);

  it('shows what came back when Bitbucket gave no answer, once', async () => {
    answers({ reviews: { 'PRJ/app/7': done }, merge: null, mergeError: 'HTTP 503 from Bitbucket' });
    renderTab();
    const panel = await openPullRequest();
    // A gate that only waits stays closed; the words are under the crossing.
    expect(within(panel).queryByRole('region', { name: /details$/ })).toBeNull();
    expect(within(panel).getByText('Bitbucket did not say whether this can be merged: HTTP 503 from Bitbucket')).toBeTruthy();
    fireEvent.click(within(panel).getByRole('button', { name: /^Merge checks/ }));
    const checks = within(panel).getByRole('region', { name: 'Merge checks: details' });
    expect(within(checks).getByText('HTTP 503 from Bitbucket')).toBeTruthy();
    expect(within(panel).getAllByText(/HTTP 503 from Bitbucket/)).toHaveLength(1);
  }, 10_000);
});

describe('a review that failed', () => {
  it('says why in the row, in the panel and on the Review drafts tab, with what to do', async () => {
    const failed: BitbucketReviewView = { key: 'PRJ/app/7', state: 'failed', review: null, error: 'The gateway answered 502' };
    answers({ reviews: { 'PRJ/app/7': failed } });
    renderTab();
    const row = await screen.findByRole('button', { name: /PRJ-1: Reset a password/ });
    expect(await within(row).findByText('The review failed: The gateway answered 502')).toBeTruthy();
    expect(within(row).getByText('Open the pull request to review it again.')).toBeTruthy();

    fireEvent.click(row);
    const panel = await screen.findByRole('region', { name: 'Merge readiness' });
    expect(within(panel).getByText('Why the review failed: The gateway answered 502')).toBeTruthy();
    // Opened, the agent's own detail carries the words and the line under the headline gives way.
    fireEvent.click(within(panel).getByRole('button', { name: /^Agent review/ }));
    const agent = within(panel).getByRole('region', { name: 'Agent review: details' });
    expect(agent.querySelector('[data-detail-failure]')?.textContent).toBe('Why the review failed: The gateway answered 502');
    expect(within(panel).getAllByText('Why the review failed: The gateway answered 502')).toHaveLength(1);

    fireEvent.click(within(agent).getByRole('button', { name: 'Open the review drafts' }));
    const again = await waitFor(() => {
      const found = document.querySelector<HTMLElement>('[data-review-failed]');
      expect(found).toBeTruthy();
      return found!;
    });
    expect(within(again).getByText('Why the review failed: The gateway answered 502')).toBeTruthy();
    expect(within(again).getByText('Start it again with the button above.')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Review with the agent' })).toBeEnabled();
  }, 10_000);
});

describe('what somebody already said', () => {
  const said = { commentId: 90, author: { name: 'ayse', displayName: 'Ayşe Y' }, text: 'Burada null gelebilir.' };
  const withSaid: BitbucketReviewView = {
    ...done,
    review: {
      ...done.review!,
      drafts: [
        { id: 1, text: 'rename this', severity: 'nit' },
        { id: 4, text: 'check for null', severity: 'risk', said },
      ],
    },
  };

  it('lists a draft somebody already said as a finding, marked posted, that cannot be chosen', async () => {
    answers({ reviews: { 'PRJ/app/7': withSaid } });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    // Still a finding: counted on the tab and listed under its file.
    fireEvent.click(await screen.findByRole('tab', { name: 'Review drafts (2)' }));
    const row = (await screen.findByText('check for null')).closest<HTMLElement>('[data-finding]')!;
    expect(row.hasAttribute('data-said')).toBe(true);
    expect(within(row).getByText('Posted · Ayşe Y said it')).toBeTruthy();
    expect(within(row).getByText('Posted · Ayşe Y said it').closest('[title]')?.getAttribute('title')).toContain('Burada null gelebilir.');
    expect(within(row).queryByRole('checkbox')).toBeNull();
    expect(within(row).queryByRole('button', { name: 'Edit' })).toBeNull();
    // Choosing every draft chooses the one nobody said.
    fireEvent.click(screen.getByRole('checkbox', { name: 'Choose all drafts' }));
    expect(screen.getByText('1 of 1 chosen')).toBeTruthy();
  });

  it('compares the drafts with what was said since before posting, and posts none somebody said meanwhile', async () => {
    const later: BitbucketReviewView = {
      ...done,
      review: { ...done.review!, drafts: [{ id: 1, text: 'rename this', severity: 'nit', said: { ...said, commentId: 95 } }, done.review!.drafts[2]] },
    };
    answers({ reviews: { 'PRJ/app/7': { ...done, review: { ...done.review!, drafts: [done.review!.drafts[0], done.review!.drafts[2]] } } } }, type => {
      if (type === MessageType.CHECK_BITBUCKET_REVIEW_DRAFTS) return { status: 'ok', marked: true, review: later };
      if (type === MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT) return { status: 'ok', comment: { id: 2 } };
      return undefined;
    });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: 'Review drafts (2)' }));
    const rowOf = (text: string) => screen.getByText(text).closest<HTMLElement>('[data-finding]')!;
    fireEvent.click(within(await waitFor(() => rowOf('rename this'))).getByRole('checkbox', { name: 'Choose this draft' }));
    fireEvent.click(within(rowOf('not worth saying')).getByRole('checkbox', { name: 'Choose this draft' }));
    fireEvent.click(screen.getByRole('button', { name: 'Post to Bitbucket (2)' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CHECK_BITBUCKET_REVIEW_DRAFTS, { projectKey: 'PRJ', slug: 'app', id: 7 }, expect.anything()));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT, {
      projectKey: 'PRJ', slug: 'app', id: 7, text: 'not worth saying', anchor: undefined, draftId: 3, reviewedAt: '2026-11-13T09:00:00Z',
    }));
    expect(send.mock.calls.filter(call => call[0] === MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT)).toHaveLength(1);
    expect(toasts).toHaveBeenCalledWith('One of the chosen drafts was already said by someone on the pull request, so it was not posted.');
    expect(within(rowOf('rename this')).getByText('Posted · Ayşe Y said it')).toBeTruthy();
  });

  it('marks a draft said when the core finds it said later, keeping what the user typed into the others', async () => {
    answers({ reviews: { 'PRJ/app/7': done } });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: 'Review drafts (2)' }));
    const rowOf = (text: string) => screen.getByText(text).closest<HTMLElement>('[data-finding]')!;
    fireEvent.click(within(await waitFor(() => rowOf('rename this'))).getByRole('checkbox', { name: 'Choose this draft' }));
    push({ ...done, review: { ...done.review!, drafts: [{ ...done.review!.drafts[0], said }, ...done.review!.drafts.slice(1)] } });
    await waitFor(() => expect(rowOf('rename this').hasAttribute('data-said')).toBe(true));
    expect(screen.getByText('0 of 1 chosen')).toBeTruthy();
  });
});

describe('a review that moves on while its page is open', () => {
  const discards = () => send.mock.calls.filter(call => call[0] === MessageType.DELETE_BITBUCKET_REVIEW_DRAFTS).map(call => call[1]);
  const rowOf = (text: string) => screen.getByText(text).closest<HTMLElement>('[data-finding]')!;
  const at = { projectKey: 'PRJ', slug: 'app', id: 7, reviewedAt: '2026-11-13T09:00:00Z' };
  const openDraftsTab = async () => {
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: 'Review drafts (2)' }));
    await screen.findByText('rename this');
  };
  const newer: BitbucketReviewView = {
    ...done, review: { ...done.review!, reviewedAt: '2026-11-13T10:00:00Z', drafts: [{ id: 1, text: 'a new finding', severity: 'nit' }] },
  };

  it('shows the number the core works out again after a discard', async () => {
    answers({ reviews: { 'PRJ/app/7': done } });
    renderTab();
    await openDraftsTab();
    push({ ...done, review: { ...done.review!, score: 97, drafts: [] } });
    const head = document.querySelector<HTMLElement>('[data-review-summary]')!;
    await waitFor(() => expect(head.querySelector('[data-score="97"]')).toBeTruthy());
  });

  it('keeps the review with its posted drafts after Discard all drafts, and remembers only what was discarded one by one', async () => {
    const left: BitbucketReviewView = { ...done, review: { ...done.review!, score: 95, drafts: [done.review!.drafts[1]] } };
    answers({ reviews: { 'PRJ/app/7': done } }, type => (type === MessageType.DELETE_BITBUCKET_REVIEW_DRAFTS ? { status: 'ok', review: left } : undefined));
    renderTab();
    await openDraftsTab();
    fireEvent.click(within(rowOf('not worth saying')).getByRole('button', { name: 'Discard' }));
    fireEvent.click(screen.getByRole('button', { name: 'More review actions' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Discard all drafts' }));
    await waitFor(() => expect(discards()).toEqual([{ ...at, draftIds: [3], remember: true }, { ...at, draftIds: [1] }]));
    expect(screen.queryByText('Not reviewed yet')).toBeNull();
    expect(screen.getByRole('region', { name: 'Posted to Bitbucket' })).toBeTruthy();
    await waitFor(() => expect(document.querySelector('[data-review-summary] [data-score="95"]')).toBeTruthy());
  });

  it('sends what was discarded before the review is asked for again', async () => {
    answers({ reviews: { 'PRJ/app/7': done } }, type => {
      if (type === MessageType.DELETE_BITBUCKET_REVIEW_DRAFTS) return { status: 'ok', review: done };
      if (type === MessageType.REVIEW_BITBUCKET_PULL_REQUEST) return { status: 'ok', ...newer.review! };
      return undefined;
    });
    renderTab();
    await openDraftsTab();
    fireEvent.click(within(rowOf('not worth saying')).getByRole('button', { name: 'Discard' }));
    fireEvent.click(screen.getByRole('button', { name: 'Review again' }));
    expect(await screen.findByText('a new finding')).toBeTruthy();
    const order = send.mock.calls.map(call => call[0]).filter(type => type === MessageType.DELETE_BITBUCKET_REVIEW_DRAFTS || type === MessageType.REVIEW_BITBUCKET_PULL_REQUEST);
    expect(order).toEqual([MessageType.DELETE_BITBUCKET_REVIEW_DRAFTS, MessageType.REVIEW_BITBUCKET_PULL_REQUEST]);
    expect(discards()).toEqual([{ ...at, draftIds: [3], remember: true }]);
  });

  it('sends what was discarded when a review starts by itself, and when its result replaces the drafts', async () => {
    answers({ reviews: { 'PRJ/app/7': done } }, type => (type === MessageType.DELETE_BITBUCKET_REVIEW_DRAFTS ? { status: 'ok', review: done } : undefined));
    renderTab();
    await openDraftsTab();
    fireEvent.click(within(rowOf('not worth saying')).getByRole('button', { name: 'Discard' }));
    push(reviewingAt(7, { review: done.review }));
    await waitFor(() => expect(discards()).toEqual([{ ...at, draftIds: [3], remember: true }]));
    fireEvent.click(within(rowOf('rename this')).getByRole('button', { name: 'Discard' }));
    push(newer);
    expect(await screen.findByText('a new finding')).toBeTruthy();
    expect(discards()).toEqual([{ ...at, draftIds: [3], remember: true }, { ...at, draftIds: [1], remember: true }]);
  });

  it('leaves an open editor and what the user edited alone when a newer review arrives', async () => {
    answers({ reviews: { 'PRJ/app/7': done } });
    renderTab();
    await openDraftsTab();
    fireEvent.click(within(rowOf('not worth saying')).getByRole('button', { name: 'Edit' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Draft comment' }), { target: { value: 'worth it after all' } });
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    fireEvent.click(within(rowOf('rename this')).getByRole('button', { name: 'Edit' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Draft comment' }), { target: { value: 'rename this to' } });
    push({
      ...done,
      review: {
        ...done.review!, reviewedAt: '2026-11-13T10:00:00Z', previous: { reviewedAt: '2026-11-13T09:00:00Z', kept: 1, gone: 1, new: 1 },
        drafts: [{ id: 1, text: 'a new finding', severity: 'nit' }, { id: 2, text: 'the name says too little', severity: 'nit', earlier: 1 }],
      },
    });
    expect(await screen.findByText('a new finding')).toBeTruthy();
    // The sentence the user is in the middle of is still in its editor.
    expect(screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Draft comment' }).value).toBe('rename this to');
    // The edited draft the new review does not have says why it is still here.
    const left = rowOf('worth it after all');
    expect(within(left).getByText('from an earlier review')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.getByText('the name says too little')).toBeTruthy();
  });

  it('does not post a draft on another line when the branch moved on, and says where it can go', async () => {
    const anchor = { path: 'src/a.rs', line: 1, lineType: 'ADDED' as const, fileType: 'TO' as const };
    const onLine = { ...done, review: { ...done.review!, drafts: [{ id: 1, text: 'can fail', severity: 'bug', anchor, code: 'old_call();' }, { id: 2, text: 'overall' }] } };
    let asked = 0;
    answers({ reviews: { 'PRJ/app/7': onLine } }, type => {
      if (type === MessageType.CHECK_BITBUCKET_REVIEW_DRAFTS) return { status: 'ok', marked: false, review: onLine };
      if (type !== MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT) return undefined;
      asked += 1;
      return asked === 1 ? { status: 'moved', anchor: { path: 'src/a.rs' } } : { status: 'ok', comment: { id: 2 }, anchor: { path: 'src/a.rs' } };
    });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: 'Review drafts (2)' }));
    const row = await waitFor(() => rowOf('can fail'));
    // Another line has the draft's number now: its code is not shown as the draft's.
    expect(within(row).queryByRole('button', { name: /code/i })).toBeNull();
    fireEvent.click(within(row).getByRole('checkbox', { name: 'Choose this draft' }));
    const posts = () => send.mock.calls.filter(call => call[0] === MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT).map(call => call[1]);
    fireEvent.click(screen.getByRole('button', { name: 'Post to Bitbucket (1)' }));
    expect(await within(row).findByText(/it is not certain where this line is now/)).toBeTruthy();
    expect(posts()).toEqual([{ projectKey: 'PRJ', slug: 'app', id: 7, text: 'can fail', anchor, draftId: 1, reviewedAt: '2026-11-13T09:00:00Z', commit: 'abc', code: 'old_call();' }]);
    expect(toasts.success).not.toHaveBeenCalled();
    // The user posts it again, knowing where it goes: on the file.
    fireEvent.click(await screen.findByRole('button', { name: 'Post to Bitbucket (1)' }));
    await waitFor(() => expect(posts()[1]).toMatchObject({ anchor: { path: 'src/a.rs' }, draftId: 1 }));
    await waitFor(() => expect(toasts.success).toHaveBeenCalledWith('Comments posted: 1'));
  });

  it('takes the old line number out of a draft whose file changed before it is posted on the file', async () => {
    const drafts = [{ id: 1, text: 'src/a.rs:90: can fail', severity: 'bug', anchor: { path: 'src/a.rs' }, place: { path: 'src/a.rs', line: 90 } }];
    const view = { ...done, review: { ...done.review!, drafts } };
    let asked = 0;
    answers({ reviews: { 'PRJ/app/7': view } }, type => {
      if (type === MessageType.CHECK_BITBUCKET_REVIEW_DRAFTS) return { status: 'ok', marked: false, review: view };
      if (type !== MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT) return undefined;
      asked += 1;
      return asked === 1 ? { status: 'moved', anchor: { path: 'src/a.rs' }, text: 'can fail' } : { status: 'ok', comment: { id: 2 }, anchor: { path: 'src/a.rs' } };
    });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: 'Review drafts (1)' }));
    const row = await waitFor(() => rowOf('can fail'));
    expect(within(row).getByRole('button', { name: 'line 90' })).toBeTruthy();
    fireEvent.click(within(row).getByRole('checkbox', { name: 'Choose this draft' }));
    fireEvent.click(screen.getByRole('button', { name: 'Post to Bitbucket (1)' }));
    expect(await within(row).findByText(/it is not certain where this line is now/)).toBeTruthy();
    expect(within(row).queryByRole('button', { name: 'line 90' })).toBeNull();
    fireEvent.click(await screen.findByRole('button', { name: 'Post to Bitbucket (1)' }));
    const posts = () => send.mock.calls.filter(call => call[0] === MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT).map(call => call[1]);
    await waitFor(() => expect(posts()[1]).toMatchObject({ text: 'can fail', anchor: { path: 'src/a.rs' } }));
  });

  it('asks for the pull request and the lists again when a newer review is saved, not while one runs', async () => {
    answers({ reviews: { 'PRJ/app/7': done } });
    renderTab();
    await openDraftsTab();
    const asked = (type: MessageType) => send.mock.calls.filter(call => call[0] === type).length;
    const lists = asked(MessageType.GET_BITBUCKET_PULL_REQUESTS);
    push(reviewingAt(7, { review: { ...done.review!, commit: 'older' } }));
    // The same review saved again, with a draft of it posted.
    push(done);
    expect(asked(MessageType.GET_BITBUCKET_PULL_REQUEST)).toBe(1);
    expect(asked(MessageType.GET_BITBUCKET_PULL_REQUESTS)).toBe(lists);
    // Of the same commit too: a build may have failed, or the target moved, while it was read.
    push(newer);
    await waitFor(() => expect(asked(MessageType.GET_BITBUCKET_PULL_REQUEST)).toBe(2));
    await waitFor(() => expect(asked(MessageType.GET_BITBUCKET_PULL_REQUESTS)).toBeGreaterThan(lists));
  });

  it('draws the score of a review of an older commit in no colour of a verdict', async () => {
    answers({ reviews: { 'PRJ/app/7': done } });
    renderTab();
    await openDraftsTab();
    const tone = () => document.querySelector('[data-review-summary] .board-ring')?.getAttribute('data-tone');
    expect(tone()).toBe('ready');
    expect(screen.getByRole('heading', { name: 'Nothing found that blocks the merge' })).toBeTruthy();
    push({ ...newer, review: { ...newer.review!, commit: 'older' } });
    await waitFor(() => expect(tone()).toBe('pending'));
  });

  it('asks for a pull request again each time it is opened', async () => {
    answers({ reviews: { 'PRJ/app/7': done } });
    renderTab();
    const asked = () => send.mock.calls.filter(call => call[0] === MessageType.GET_BITBUCKET_PULL_REQUEST).length;
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    await screen.findByRole('region', { name: 'Merge readiness' });
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    await waitFor(() => expect(asked()).toBe(2));
  });

  it('asks for the reviews again when the tab is opened again and with the refresh button', async () => {
    answers({ reviews: { 'PRJ/app/7': reviewingAt(7) } });
    const Query = makeQueryWrapper(createTestQueryClient());
    const tab = (shown: boolean) => <MemoryRouter><Query>{shown && <PullRequestsTab connected url="https://bitbucket.example.com" />}</Query></MemoryRouter>;
    const page = render(tab(true));
    const state = async () => (await screen.findByRole('button', { name: /PRJ-1: Reset a password/ })).getAttribute('data-review-state');
    await waitFor(async () => expect(await state()).toBe('reviewing'));
    page.rerender(tab(false));
    answers({ reviews: { 'PRJ/app/7': done } });
    page.rerender(tab(true));
    await waitFor(async () => expect(await state()).toBe('done'));
    answers({ reviews: { 'PRJ/app/7': reviewingAt(7) } });
    const refresh = screen.getByRole('button', { name: 'Refresh' });
    await waitFor(() => expect(refresh).toBeEnabled());
    fireEvent.click(refresh);
    await waitFor(async () => expect(await state()).toBe('reviewing'));
  });

  it('does not hold a row back by the merge check of a review of an older commit', async () => {
    answers({ reviews: { 'PRJ/app/7': { ...done, review: { ...done.review!, commit: 'older', merge: { canMerge: false, conflicted: true, vetoes: [] } } } } });
    renderTab();
    const row = await screen.findByRole('button', { name: /PRJ-1: Reset a password/ });
    await waitFor(() => expect(row.getAttribute('data-review-state')).toBe('done'));
    expect(row.getAttribute('data-tone')).toBe('pending');
    const lane = screen.getByRole('region', { name: 'Automatic review' });
    expect(lane.querySelector('[data-lane-count="blocked"] dd')?.textContent).toBe('0');
  });
});

describe('the comments on the user\'s own pull requests', () => {
  const own: BitbucketPullRequest = { ...numbered(12), title: 'PRJ-12: My change', author: { user: { name: 'me', displayName: 'Me Myself' } }, properties: { commentCount: 5 } };
  const quiet: BitbucketPullRequest = { ...numbered(13), title: 'PRJ-13: Nobody said a word', author: { user: { name: 'me' } } };

  it('lists what others said under the row, newest first, and opens the pull request on its activity', async () => {
    answers({ pullRequests: [], mine: [own, quiet] }, (type, payload) => {
      if (type === MessageType.GET_BITBUCKET_PULL_REQUEST_ACTIVITIES) {
        expect(payload).toEqual({ projectKey: 'PRJ', slug: 'app', id: 12 });
        return { activities: { values: [
          { id: 1, action: 'COMMENTED', commentAction: 'ADDED', commentAnchor: { path: 'src/a.rs', line: 4 },
            comment: { id: 10, text: 'Bu satır boş listede patlar.', createdDate: 1000, author: { name: 'ayse', displayName: 'Ayşe Y' },
              comments: [{ id: 11, text: 'Düzelttim.', createdDate: 2000, author: { name: 'me' } },
                         { id: 12, text: 'Teşekkürler!', createdDate: 3000, author: { name: 'ayse', displayName: 'Ayşe Y' } }] } },
          { id: 2, action: 'APPROVED' },
          { id: 3, action: 'COMMENTED', commentAction: 'ADDED',
            comment: { id: 13, text: 'Testi de ekler misin?', createdDate: 500, state: 'RESOLVED', author: { name: 'can', displayName: 'Can K' } } },
          { id: 4, action: 'COMMENTED', commentAction: 'ADDED', comment: { id: 14, text: 'A note to myself', createdDate: 4000, author: { name: 'ME' } } },
        ] } };
      }
      if (type === MessageType.GET_BITBUCKET_PULL_REQUEST) return undefined;
      return undefined;
    });
    renderTab();
    const talk = await screen.findByRole('region', { name: 'Comments on pull request #12' });
    expect(within(talk).getByText('3 comments from others')).toBeTruthy();
    const items = within(talk).getAllByRole('button').filter(button => button.hasAttribute('data-comment'));
    expect(items.map(item => item.getAttribute('data-comment'))).toEqual(['12', '10', '13']);
    expect(within(items[0]).getByText('reply')).toBeTruthy();
    expect(within(items[1]).getByText('src/a.rs:4')).toBeTruthy();
    expect(items[2].hasAttribute('data-resolved')).toBe(true);
    expect(within(talk).queryByText('Düzelttim.')).toBeNull();
    expect(within(talk).queryByText('A note to myself')).toBeNull();
    // A pull request with no comments asks for nothing.
    expect(send.mock.calls.filter(call => call[0] === MessageType.GET_BITBUCKET_PULL_REQUEST_ACTIVITIES)).toHaveLength(1);
    expect(screen.queryByRole('region', { name: 'Comments on pull request #13' })).toBeNull();

    send.mockImplementationOnce(async () => ({
      pullRequest: own, diff, activities: { values: [] }, merge: null, mergeError: null, builds: null, buildsError: null,
    }));
    fireEvent.click(items[1]);
    expect(await screen.findByRole('tab', { name: /^Activity/, selected: true })).toBeTruthy();
  });
});

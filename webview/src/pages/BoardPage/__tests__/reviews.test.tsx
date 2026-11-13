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
const toasts = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toasts }));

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
};
const diff: BitbucketDiff = { diffs: [{
  source: { toString: 'src/a.rs' }, destination: { toString: 'src/a.rs' },
  hunks: [{ sourceLine: 1, sourceSpan: 1, destinationLine: 1, destinationSpan: 1, segments: [{ type: 'ADDED', lines: [{ source: 1, destination: 1, line: 'new();' }] }] }],
}] };
const done: BitbucketReviewView = {
  key: 'PRJ/app/7', state: 'done',
  review: {
    source: 'model', agent: 'code-reviewer', summary: 'Small and safe.', score: 91, verdict: 'ready', commit: 'abc',
    counts: { bug: 0, risk: 0, nit: 1 }, reviewedAt: '2026-11-13T09:00:00Z',
    merge: { canMerge: true, conflicted: false, vetoes: [] },
    drafts: [
      { id: 1, text: 'rename this', severity: 'nit' },
      { id: 2, text: 'already said', severity: 'risk', posted: true },
      { id: 3, text: 'not worth saying', severity: 'nit' },
    ],
  },
};

function answers(state: { reviews?: Record<string, BitbucketReviewView>; autoReview?: boolean; merge?: unknown }, extra: (type: string, payload?: Record<string, unknown>) => unknown = () => undefined) {
  send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
    switch (type) {
      case MessageType.GET_BITBUCKET_PULL_REQUESTS:
        return { pullRequests: { values: payload?.role === 'REVIEWER' ? [pullRequest] : [] } };
      case MessageType.GET_BITBUCKET_REVIEWS: return { reviews: state.reviews ?? {}, autoReview: state.autoReview ?? true };
      case MessageType.QUEUE_BITBUCKET_REVIEWS: return { status: 'ok', autoReview: true, queued: ['PRJ/app/7'] };
      case MessageType.GET_BITBUCKET_PULL_REQUEST:
        return { pullRequest, diff, activities: { values: [] }, merge: state.merge ?? { canMerge: true, conflicted: false, vetoes: [] }, mergeError: null, review: state.reviews?.['PRJ/app/7'] };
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
  toasts.error.mockReset();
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
      .toEqual(['conflicts:ready', 'checks:ready', 'reviewers:ready', 'agent:ready']);
    // The light crosses every gate.
    expect(gates.every(gate => gate.hasAttribute('data-lit'))).toBe(true);
    expect(within(panel).getByText('91%, nothing to change')).toBeTruthy();
    expect(within(panel).getByText('Approved: 1 of 1')).toBeTruthy();
  }, 10_000);

  it('says what Bitbucket refuses in its own words, and the light stops at that gate', async () => {
    answers({ reviews: { 'PRJ/app/7': done }, merge: { canMerge: false, conflicted: false, vetoes: [{ summaryMessage: 'Requires 2 approvals' }] } });
    renderTab();
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    const panel = await screen.findByRole('region', { name: 'Merge readiness' });
    expect(panel.getAttribute('data-merge-readiness')).toBe('blocked');
    expect(within(panel).getByRole('heading', { name: 'Not ready to merge' })).toBeTruthy();
    expect(within(panel).getByText('Requires 2 approvals')).toBeTruthy();
    const lit = within(panel).getAllByRole('listitem').map(gate => gate.hasAttribute('data-lit'));
    expect(lit).toEqual([true, false, false, false]);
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
    // The one that was posted before stays marked and cannot be posted twice.
    expect(screen.getByText('Posted')).toBeTruthy();
    const boxes = screen.getAllByLabelText('Post this draft');
    expect(boxes[1]).toBeDisabled();

    // A discarded draft leaves the saved review too, so it does not come back with the next start.
    fireEvent.click(screen.getAllByRole('button', { name: 'Discard' })[1]);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.DELETE_BITBUCKET_REVIEW_DRAFTS, { projectKey: 'PRJ', slug: 'app', id: 7, draftIds: [3] }));
    expect(screen.queryByDisplayValue('not worth saying')).toBeNull();

    fireEvent.click(screen.getAllByLabelText('Post this draft')[0]);
    fireEvent.click(screen.getByRole('button', { name: 'Post chosen (1)' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT, {
      projectKey: 'PRJ', slug: 'app', id: 7, text: 'rename this', anchor: undefined, draftId: 1,
    }));
    await waitFor(() => expect(screen.getAllByText('Posted')).toHaveLength(2));
  }, 10_000);
});

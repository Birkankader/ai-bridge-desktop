import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { MessageType, type BitbucketPullRequest } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send, subscribe: () => () => {} }) }));
vi.mock('@/hooks/useProjectsList', () => ({
  useProjectsList: () => ({ projects: [], projectMeta: [], isLoading: false }),
  displayNameOf: (project: { name: string }) => project.name,
}));
vi.mock('react-hot-toast', () => ({ default: { error: vi.fn(), success: vi.fn() } }));

import { PullRequestsTab } from '../PullRequestsTab';
import { resetReviews } from '../reviewDrafts';

const pullRequest: BitbucketPullRequest = {
  id: 7, title: 'PRJ-1: Reset a password', state: 'OPEN',
  fromRef: { id: 'refs/heads/feature/PRJ-1-x', displayId: 'feature/PRJ-1-x', latestCommit: 'abc' },
  toRef: { id: 'refs/heads/main', displayId: 'main', repository: { slug: 'app', project: { key: 'PRJ' } } },
  author: { user: { name: 'jdoe', displayName: 'Jane Doe' } },
  reviewers: [{ user: { name: 'asmith', displayName: 'Ann Smith' }, status: 'APPROVED' }],
};

/** A request whose answer the test gives when it chooses to. */
function held<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}

beforeEach(() => {
  send.mockReset();
  resetReviews();
});
afterEach(cleanup);

describe('the pull requests while Bitbucket is asked for them', () => {
  it('draws rows in the shape of the rows to come, and no count that is not known yet', async () => {
    const lists = { REVIEWER: held<unknown>(), AUTHOR: held<unknown>() };
    const reviews = held<unknown>();
    send.mockImplementation((type: string, payload?: Record<string, unknown>) => {
      switch (type) {
        case MessageType.GET_BITBUCKET_PULL_REQUESTS: return lists[payload?.role as 'REVIEWER' | 'AUTHOR'].promise;
        case MessageType.GET_BITBUCKET_REVIEWS: return reviews.promise;
        case MessageType.QUEUE_BITBUCKET_REVIEWS: return Promise.resolve({ status: 'ok', autoReview: true, queued: [] });
        default: return Promise.reject(new Error(`unexpected ${type}`));
      }
    });
    const Query = makeQueryWrapper(createTestQueryClient());
    render(<MemoryRouter><Query><PullRequestsTab connected url="https://bitbucket.example.com" /></Query></MemoryRouter>);

    const waiting = screen.getByRole('region', { name: 'Waiting for my review' });
    const mine = screen.getByRole('region', { name: 'Opened by me' });
    expect(waiting.querySelectorAll('[data-pull-request-skeleton]')).toHaveLength(3);
    expect(mine.querySelectorAll('[data-pull-request-skeleton]')).toHaveLength(2);
    // The shapes say nothing to a screen reader; a status line beside them does.
    expect(within(waiting).getByRole('status').textContent).toBe('Loading pull requests...');
    expect(waiting.querySelector('[data-pull-request-skeleton]')?.getAttribute('aria-hidden')).toBe('true');
    // A row to come has the ring, its lines and the reviewers of a real row.
    expect(waiting.querySelector('[data-pull-request-skeleton] .board-avatars')).toBeTruthy();
    const lane = screen.getByRole('region', { name: 'Automatic review' });
    for (const tone of ['ready', 'caution', 'blocked']) {
      const count = lane.querySelector(`[data-lane-count="${tone}"] dd`)!;
      expect(count.textContent).toBe('');
      expect(count.querySelector('.board-skel')).toBeTruthy();
    }

    await act(async () => {
      lists.REVIEWER.resolve({ pullRequests: { values: [pullRequest] } });
      lists.AUTHOR.resolve({ pullRequests: { values: [] } });
    });
    expect(await within(waiting).findByRole('button', { name: /PRJ-1: Reset a password/ })).toBeTruthy();
    expect(document.querySelector('[data-pull-request-skeleton]')).toBeNull();
    expect(screen.queryByRole('status')).toBeNull();
    expect(within(mine).getByText('None.')).toBeTruthy();
    // The lists are here, the reviews are not: the counts still wait.
    expect(lane.querySelector('[data-lane-count="ready"] dd')?.textContent).toBe('');

    await act(async () => { reviews.resolve({ reviews: {}, autoReview: true }); });
    await waitFor(() => expect(lane.querySelector('[data-lane-count="ready"] dd')?.textContent).toBe('0'));
    expect(lane.querySelector('.board-skel')).toBeNull();
  });
});

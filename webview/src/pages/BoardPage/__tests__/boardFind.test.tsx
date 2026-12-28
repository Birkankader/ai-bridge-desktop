import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { MessageType, type AtlassianConnections, type BitbucketPullRequest, type BitbucketReviewView, type JiraIssue } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send, subscribe: () => () => {} }) }));
vi.mock('@/hooks/useProjectsList', () => ({
  useProjectsList: () => ({ projects: [], projectMeta: [], isLoading: false }),
  displayNameOf: (project: { name: string }) => project.name,
}));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: { error: vi.fn(), success: vi.fn() } }));

import { BoardPage } from '../BoardPage';
import { PullRequestsTab } from '../PullRequestsTab';
import { issueMatches, pullRequestMatches, readPullRequestSort, sortPullRequests, wordsOf } from '../boardFilter';

const connected: AtlassianConnections = {
  jira: { url: 'https://jira.example.com', hasToken: true, jql: null, boardId: null },
  bitbucket: { url: null, hasToken: false },
  confluence: { url: null, hasToken: false },
  tokenLocation: 'windows_credential_manager',
  notice: null,
};

const issue = (key: string, category: string, patch: Partial<JiraIssue['fields']> = {}): JiraIssue => ({
  id: key, key,
  fields: { summary: `Summary ${key}`, status: { id: category, name: `S-${category}`, statusCategory: { key: category } }, assignee: { displayName: 'Jane Doe' }, ...patch },
});

const ISSUES = [
  issue('PRJ-1', 'new', { summary: 'İşlem kaydı' }),
  issue('PRJ-2', 'new', { summary: 'Reset a password', assignee: { displayName: 'Ann Smith' } }),
  issue('PRJ-3', 'indeterminate', { summary: 'Café menu' }),
];

function jira(extra: (type: string) => unknown = () => undefined) {
  send.mockImplementation(async (type: string) => {
    switch (type) {
      case MessageType.GET_ATLASSIAN_CONNECTIONS: return connected;
      case MessageType.GET_JIRA_BOARDS: return { boards: { values: [] } };
      case MessageType.GET_JIRA_WORKLOG_DRAFTS: return { worklogs: [] };
      case MessageType.GET_JIRA_ISSUES:
        return { jql: 'assignee = currentUser()', search: { startAt: 0, maxResults: 50, total: 3, issues: ISSUES } };
      default: {
        const answer = extra(type);
        if (answer === undefined) throw new Error(`unexpected ${type}`);
        return answer;
      }
    }
  });
}

const asked = (type: MessageType) => send.mock.calls.filter(call => call[0] === type).length;
const cardButton = (key: string) => document.querySelector<HTMLElement>(`[data-issue-key="${key}"] .board-card__open`)!;

beforeEach(() => {
  send.mockReset();
  localStorage.clear();
});
afterEach(() => {
  vi.useRealTimers();
  cleanup();
});

describe('what the quick filter and the search read', () => {
  it('ignores case and accents, and finds a dotted or dotless I either way', () => {
    expect(wordsOf('  İŞLEM   kaydı ')).toEqual(['islem', 'kaydi']);
    expect(issueMatches(ISSUES[0], wordsOf('islem'))).toBe(true);
    expect(issueMatches(ISSUES[2], wordsOf('CAFE'))).toBe(true);
    expect(issueMatches(ISSUES[1], wordsOf('ann reset'))).toBe(true);
    expect(issueMatches(ISSUES[1], wordsOf('ann café'))).toBe(false);
    expect(issueMatches(ISSUES[1], [])).toBe(true);
  });

  it('finds a pull request by its place, number, branch and people', () => {
    const pullRequest: BitbucketPullRequest = {
      id: 12, title: 'Faster search', state: 'OPEN',
      fromRef: { id: 'refs/heads/feature/x', displayId: 'feature/x' },
      toRef: { id: 'refs/heads/main', displayId: 'main', repository: { slug: 'app', project: { key: 'PRJ' } } },
      author: { user: { name: 'jdoe', displayName: 'Jane Doe' } },
      reviewers: [{ user: { name: 'asmith', displayName: 'Ann Smith' } }],
    };
    for (const text of ['prj/app', '#12', 'feature/x', 'jdoe', 'ann', 'faster main']) {
      expect(pullRequestMatches(pullRequest, wordsOf(text))).toBe(true);
    }
    expect(pullRequestMatches(pullRequest, wordsOf('#13'))).toBe(false);
  });

  it('orders by the latest change, the longest wait or the lowest score, unscored last', () => {
    const at = (id: number, createdDate: number, updatedDate: number) => ({ id, title: `#${id}`, state: 'OPEN', createdDate, updatedDate } as BitbucketPullRequest);
    const list = [at(1, 300, 400), at(2, 100, 900), at(3, 200, 500)];
    const scores: Record<number, number | null> = { 1: 80, 2: null, 3: 40 };
    const ids = (sort: 'updated' | 'created' | 'score') => sortPullRequests(list, sort, each => scores[each.id]).map(each => each.id);
    expect(ids('updated')).toEqual([2, 3, 1]);
    expect(ids('created')).toEqual([2, 3, 1]);
    expect(ids('score')).toEqual([3, 1, 2]);
    localStorage.setItem('aibridge:board:prSort', 'sideways');
    expect(readPullRequestSort()).toBe('updated');
  });
});

describe('the quick filter on the issues board', () => {
  it('narrows the cards on screen without asking Jira, says how many it kept, and empties with Escape', async () => {
    jira();
    render(<MemoryRouter><BoardPage /></MemoryRouter>, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    await screen.findByText('İşlem kaydı');
    const searches = asked(MessageType.GET_JIRA_ISSUES);

    fireEvent.keyDown(document.body, { key: '/' });
    const field = screen.getByRole('textbox', { name: 'Filter the cards' });
    expect(document.activeElement).toBe(field);

    fireEvent.change(field, { target: { value: 'ISLEM' } });
    expect(screen.getByText('İşlem kaydı')).toBeTruthy();
    expect(screen.queryByText('Reset a password')).toBeNull();
    expect(screen.queryByText('Café menu')).toBeNull();
    expect(document.querySelector('[data-board-matched]')?.textContent).toBe('1 of 3');
    // The lanes stay: one with no card left is still drawn.
    expect(within(screen.getByRole('region', { name: 'In Progress' })).queryByText('Café menu')).toBeNull();

    fireEvent.change(field, { target: { value: 'nothing like it' } });
    expect(screen.getByText('No card matches “nothing like it”.')).toBeTruthy();

    fireEvent.keyDown(field, { key: 'Escape' });
    expect((field as HTMLInputElement).value).toBe('');
    expect(screen.getByText('Reset a password')).toBeTruthy();
    expect(asked(MessageType.GET_JIRA_ISSUES)).toBe(searches);
  });
});

describe('the arrow keys on the issues board', () => {
  it('go up and down a lane, across to the next lane with a card, and to a lane\'s ends', async () => {
    jira();
    render(<MemoryRouter><BoardPage /></MemoryRouter>, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    await screen.findByText('Café menu');
    cardButton('PRJ-1').focus();

    fireEvent.keyDown(cardButton('PRJ-1'), { key: 'ArrowDown' });
    expect(document.activeElement).toBe(cardButton('PRJ-2'));
    fireEvent.keyDown(cardButton('PRJ-2'), { key: 'ArrowRight' });
    expect(document.activeElement).toBe(cardButton('PRJ-3'));
    // Done has no card: the key does nothing.
    fireEvent.keyDown(cardButton('PRJ-3'), { key: 'ArrowRight' });
    expect(document.activeElement).toBe(cardButton('PRJ-3'));
    fireEvent.keyDown(cardButton('PRJ-3'), { key: 'ArrowLeft' });
    expect(document.activeElement).toBe(cardButton('PRJ-1'));
    fireEvent.keyDown(cardButton('PRJ-1'), { key: 'End' });
    expect(document.activeElement).toBe(cardButton('PRJ-2'));
    fireEvent.keyDown(cardButton('PRJ-2'), { key: 'Home' });
    expect(document.activeElement).toBe(cardButton('PRJ-1'));
    // With a modifier the key is someone else's.
    fireEvent.keyDown(cardButton('PRJ-1'), { key: 'ArrowDown', shiftKey: true });
    expect(document.activeElement).toBe(cardButton('PRJ-1'));
  });
});

describe('coming back to the board', () => {
  it('asks Jira again only once the issues are older than half a minute, and once for both events', async () => {
    // The query turns stale on a timer of its own, so the timers run ahead, not only the clock.
    vi.useFakeTimers({ shouldAdvanceTime: true });
    jira();
    render(<MemoryRouter><BoardPage /></MemoryRouter>, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    await screen.findByText('Café menu');
    expect(asked(MessageType.GET_JIRA_ISSUES)).toBe(1);

    await act(async () => { vi.advanceTimersByTime(10_000); });
    fireEvent.focus(window);
    await act(async () => { vi.advanceTimersByTime(50); });
    expect(asked(MessageType.GET_JIRA_ISSUES)).toBe(1);

    await act(async () => { vi.advanceTimersByTime(25_000); });
    fireEvent.focus(window);
    fireEvent(document, new Event('visibilitychange'));
    await waitFor(() => expect(asked(MessageType.GET_JIRA_ISSUES)).toBe(2));
    await act(async () => { vi.advanceTimersByTime(50); });
    expect(asked(MessageType.GET_JIRA_ISSUES)).toBe(2);
  });
});

describe('searching and ordering the pull requests', () => {
  const at = (id: number, title: string, createdDate: number, updatedDate: number): BitbucketPullRequest => ({
    id, title, state: 'OPEN', createdDate, updatedDate,
    fromRef: { id: `refs/heads/feature/${id}`, displayId: `feature/${id}`, latestCommit: 'abc' },
    toRef: { id: 'refs/heads/main', displayId: 'main', repository: { slug: 'app', project: { key: 'PRJ' } } },
    author: { user: { name: 'jdoe', displayName: 'Jane Doe' } },
  });
  const scored = (id: number, score: number): BitbucketReviewView => ({
    key: `PRJ/app/${id}`, state: 'done',
    review: { source: 'model', summary: '', score, verdict: 'changes', commit: 'abc', counts: {}, reviewedAt: '2026-11-13T09:00:00Z', drafts: [] },
  } as unknown as BitbucketReviewView);
  const LIST = [at(1, 'Faster search', 300, 400), at(2, 'Login page', 100, 900), at(3, 'Search index', 200, 500)];

  function bitbucket() {
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      switch (type) {
        case MessageType.GET_BITBUCKET_PULL_REQUESTS: return { pullRequests: { values: payload?.role === 'REVIEWER' ? LIST : [] } };
        case MessageType.GET_BITBUCKET_REVIEWS: return { reviews: { 'PRJ/app/1': scored(1, 80), 'PRJ/app/3': scored(3, 40) }, autoReview: false };
        default: throw new Error(`unexpected ${type}`);
      }
    });
  }
  const rows = () => [...within(screen.getByRole('region', { name: 'Waiting for my review' })).getByRole('list').querySelectorAll('[data-pull-request]')]
    .map(each => each.getAttribute('data-pull-request'));

  function renderTab() {
    const Query = makeQueryWrapper(createTestQueryClient());
    return render(<MemoryRouter><Query><PullRequestsTab connected url="https://bitbucket.example.com" /></Query></MemoryRouter>);
  }

  it('narrows both lists by what the rows show and keeps the order the user chose for next time', async () => {
    bitbucket();
    const view = renderTab();
    await screen.findByText('Login page');
    expect(rows()).toEqual(['2', '3', '1']);

    fireEvent.keyDown(document.body, { key: '/' });
    const field = screen.getByRole('textbox', { name: 'Search the pull requests' });
    expect(document.activeElement).toBe(field);
    fireEvent.change(field, { target: { value: 'search' } });
    expect(rows()).toEqual(['3', '1']);
    const section = screen.getByRole('region', { name: 'Waiting for my review' });
    expect(within(section).getByText('2 of 3')).toBeTruthy();
    fireEvent.change(field, { target: { value: 'nobody wrote this' } });
    expect(within(section).getByText('No pull request here matches the search.')).toBeTruthy();
    // The other list has nothing at all, and says so as before.
    expect(within(screen.getByRole('region', { name: 'Opened by me' })).getByText('None.')).toBeTruthy();
    fireEvent.keyDown(field, { key: 'Escape' });

    fireEvent.click(screen.getByRole('combobox', { name: 'Order' }));
    fireEvent.click(await screen.findByRole('option', { name: 'Lowest score first' }));
    expect(rows()).toEqual(['3', '1', '2']);
    expect(localStorage.getItem('aibridge:board:prSort')).toBe('score');

    view.unmount();
    renderTab();
    await screen.findByText('Login page');
    expect(rows()).toEqual(['3', '1', '2']);
    expect(asked(MessageType.GET_BITBUCKET_PULL_REQUESTS)).toBeGreaterThan(0);
  });
});

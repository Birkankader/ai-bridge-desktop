import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, renderHook, screen, waitFor, within } from '@testing-library/react';
import { MessageType, type GitSummaryAnswer } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), request: vi.fn(), subscribe: vi.fn(() => () => undefined) }));
const tasks = vi.hoisted(() => ({ runningCount: 0 }));
vi.mock('@/api/bridge/resolvePanelId', () => ({ resolvePanelId: () => 'window-a' }));
vi.mock('@/api/bridge/BridgeClient', async (original) => ({
  ...await original<typeof import('@/api/bridge/BridgeClient')>(),
  getBridgeClient: () => ({ request: bridge.request, subscribe: () => () => undefined }),
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({ currentSessionId: 'chat-1' }) }));
vi.mock('@/contexts/NativeTasksContext', () => ({ useNativeTasks: () => tasks }));
const sheet = vi.hoisted(() => ({ openProposal: vi.fn() }));
vi.mock('@/components/ReviewSheet', () => ({ useReviewSheet: () => sheet }));
vi.mock('@/pages/BoardPage/PullRequestDialog', () => ({
  PullRequestDialog: ({ workingDir }: { workingDir: string }) => <div role="dialog">{workingDir}</div>,
}));

import { resetChangesDock, useChangesDockRequest } from '../../changes/changesDock';
import { openPanel, resetPanelLayout } from '../../panels/panelState';
import type { SessionFileChange } from '../../changes/sessionChanges';
import { ChatPlaceLine } from '../ChatPlaceLine';
import { closeChangeExplanation, useChangeExplanation } from '../changeExplanation';
import { refreshGitSummary, resetGitSummaries } from '../gitSummary';
import { SummaryColumn } from '../SummaryColumn';
import { resetSummary } from '../summaryState';

const PROJECT = { name: 'shop', path: '/work/shop' };
const API = { name: 'shop-api', path: '/work/api' };

const base: GitSummaryAnswer = {
  status: 'ok',
  repository: true,
  root: '/work/shop',
  branch: 'feature/cart',
  detached: false,
  head: 'abc',
  upstream: 'origin/feature/cart',
  ahead: 0,
  behind: 0,
  remote: true,
  files: 0,
  unmerged: 0,
  added: 0,
  removed: 0,
  partly: false,
  base: { name: 'origin/main', ahead: 0, behind: 0 },
};
let answers: Record<string, GitSummaryAnswer> = {};
let sent: Record<string, unknown> = {};

beforeEach(() => {
  window.localStorage.clear();
  resetPanelLayout();
  resetSummary();
  resetGitSummaries();
  resetChangesDock();
  closeChangeExplanation();
  tasks.runningCount = 0;
  answers = {};
  sent = { [MessageType.GET_NATIVE_PROCESSES]: { processes: [] }, [MessageType.GET_CANVAS]: { documents: [] } };
  bridge.request.mockReset().mockImplementation(async (_type: string, { workingDir }: { workingDir: string }) => answers[workingDir] ?? { status: 'ok', repository: false });
  bridge.send.mockReset().mockImplementation(async (type: string) => sent[type] ?? { status: 'ok' });
});
afterEach(cleanup);

async function show(summary: Partial<GitSummaryAnswer>, folders = [PROJECT], native = true, chat: { changes?: SessionFileChange[]; partial?: boolean; loadOlder?: () => Promise<void> } = {}) {
  answers[PROJECT.path] = { ...base, ...summary };
  await act(async () => {
    await Promise.all(folders.map((folder) => refreshGitSummary(folder.path)));
  });
  render(<SummaryColumn place="beside" top={44} folders={folders} sessionId="chat-1" native={native} {...chat} />);
  await act(async () => undefined);
}
const section = (name: string) => screen.queryByRole('region', { name });
const dock = () => renderHook(() => useChangesDockRequest()).result.current;

describe('the summary beside the chat', () => {
  it('counts what is not committed and offers the commit, the review and the explanation', async () => {
    await show({ files: 3, added: 120, removed: 8, base: { name: 'origin/main', ahead: 2, behind: 0 } });
    const changes = within(section('Changes')!);
    expect(changes.getByText('3 changed files')).toBeInTheDocument();
    expect(changes.getByText('+120')).toBeInTheDocument();
    expect(changes.getByText('−8')).toBeInTheDocument();

    fireEvent.click(changes.getByRole('button', { name: 'Commit' }));
    expect(dock()).toMatchObject({ view: 'tree', folder: PROJECT.path, action: 'commit' });
    expect(openPanel()).toBe('changes');
    fireEvent.click(changes.getByRole('button', { name: 'Review' }));
    expect(dock()).toMatchObject({ action: 'review' });
    fireEvent.click(changes.getByRole('button', { name: 'Explain' }));
    expect(renderHook(() => useChangeExplanation()).result.current).toBe(PROJECT.path);
  });

  it('lists what the conversation changed, the waiting ones first, and opens each where it is reviewed', async () => {
    const changed = (name: string, status: SessionFileChange['status'] = 'applied'): SessionFileChange => (
      { path: `/work/shop/src/${name}`, added: 2, removed: 1, toolUseIds: [`call-${name}`], status });
    const loadOlder = vi.fn(async () => undefined);
    await show({ files: 9 }, [PROJECT], true, {
      changes: [changed('a.ts'), changed('b.ts'), changed('c.ts'), changed('d.ts'), changed('e.ts'), changed('no.ts', 'rejected'), changed('wait.ts', 'pending')],
      partial: true,
      loadOlder,
    });
    const chat = within(section('In this chat')!);
    expect(chat.getByText('6 files changed')).toBeInTheDocument();
    expect(chat.getByText('1 waiting')).toBeInTheDocument();
    expect(chat.queryByText('no.ts')).toBeNull();
    expect(chat.getAllByText(/\.ts$/).map((file) => file.textContent)).toEqual(['wait.ts', 'a.ts', 'b.ts', 'c.ts', 'd.ts']);
    expect(chat.getByRole('button', { name: '1 more file' })).toBeInTheDocument();

    fireEvent.click(chat.getByText('wait.ts'));
    expect(sheet.openProposal).toHaveBeenCalledExactlyOnceWith('call-wait.ts');
    expect(openPanel()).toBeNull();
    fireEvent.click(chat.getByRole('button', { name: 'Load earlier messages' }));
    await waitFor(() => expect(loadOlder).toHaveBeenCalledTimes(1));
    fireEvent.click(chat.getByText('a.ts'));
    expect(dock()).toMatchObject({ focusPath: '/work/shop/src/a.ts' });
  });

  it('leaves the conversation out while it has changed no file', async () => {
    await show({ files: 3 });
    expect(section('In this chat')).toBeNull();
  });

  it('has nothing to press in a branch with nothing of its own', async () => {
    await show({});
    const changes = within(section('Changes')!);
    expect(changes.getByText('Nothing uncommitted')).toBeInTheDocument();
    expect(changes.getAllByRole('button')).toHaveLength(1);
    expect(section('Outputs')).toBeNull();
    expect(section('Running')).toBeNull();
  });

  it('pushes where it stands, and shows what git said when it could not', async () => {
    sent[MessageType.PUSH_GIT_BRANCH] = { status: 'error', error: 'remote: rejected' };
    await show({ ahead: 2, base: { name: 'origin/main', ahead: 2, behind: 0 } });
    fireEvent.click(screen.getByRole('button', { name: 'Push · 2 commits' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('remote: rejected');
    expect(bridge.send).toHaveBeenCalledWith(MessageType.PUSH_GIT_BRANCH, { workingDir: '/work/shop' }, expect.anything());
    expect(openPanel()).toBeNull();
  });

  it("opens the pull request in the app's own dialog for the user's Bitbucket, and in the Git view otherwise", async () => {
    const pushed = { base: { name: 'origin/main', ahead: 2, behind: 0 } };
    sent[MessageType.GET_BITBUCKET_REPOSITORY] = { repository: { projectKey: 'SHOP', slug: 'cart' } };
    await show(pushed);
    fireEvent.click(screen.getByRole('button', { name: 'Create PR' }));
    expect(await screen.findByRole('dialog')).toHaveTextContent(PROJECT.path);
    cleanup();

    sent[MessageType.GET_BITBUCKET_REPOSITORY] = { repository: null };
    await show(pushed);
    fireEvent.click(screen.getByRole('button', { name: 'Create PR' }));
    await waitFor(() => expect(dock()).toMatchObject({ view: 'tree', action: 'pullRequest' }));
  });

  it('says where the chat works, and what is not committed in the other folders of its environment', async () => {
    answers[API.path] = { ...base, root: API.path, branch: 'main', files: 1, added: 4, removed: 0 };
    await show({ base: { name: 'origin/main', ahead: 5, behind: 1 } }, [PROJECT, API]);
    const project = within(section('Project')!);
    expect(project.getByText('feature/cart')).toBeInTheDocument();
    expect(project.getByText('5 commits ahead of main · 1 behind')).toBeInTheDocument();
    fireEvent.click(project.getByRole('button', { name: /shop-api/ }));
    expect(dock()).toMatchObject({ view: 'tree', folder: API.path });
  });

  it('lists the documents of the chat and what still runs, and stops a command', async () => {
    sent[MessageType.GET_CANVAS] = { documents: [{ id: 'd1', title: 'Release plan', kind: 'markdown', content: '', version: 1, history: [] }] };
    sent[MessageType.GET_NATIVE_PROCESSES] = { processes: [{ processId: 'p1', command: 'npm run dev', running: true }] };
    tasks.runningCount = 2;
    await show({});
    fireEvent.click(within(section('Outputs')!).getByRole('button', { name: 'Release plan' }));
    expect(openPanel()).toBe('canvas');
    const running = within(section('Running')!);
    expect(running.getByText('2 subtasks at work')).toBeInTheDocument();
    fireEvent.click(running.getByRole('button', { name: 'Stop npm run dev' }));
    expect(bridge.send).toHaveBeenCalledWith(MessageType.STOP_NATIVE_PROCESS, { sessionId: 'chat-1', processId: 'p1' });
  });

  it("asks for no canvas and no commands in a chat of another agent", async () => {
    await show({}, [PROJECT], false);
    expect(bridge.send).not.toHaveBeenCalled();
  });
});

describe('the line under the composer', () => {
  it('names the folder and the branch, and opens the files and the changes', async () => {
    answers[PROJECT.path] = base;
    await refreshGitSummary(PROJECT.path);
    render(<ChatPlaceLine folder={PROJECT} />);
    fireEvent.click(screen.getByRole('button', { name: 'Open the files of shop' }));
    expect(openPanel()).toBe('files');
    fireEvent.click(screen.getByRole('button', { name: 'Branch feature/cart: open the changes in Git' }));
    expect(openPanel()).toBe('changes');
  });

  it('names only the folder outside a repository', async () => {
    await refreshGitSummary(PROJECT.path);
    render(<ChatPlaceLine folder={PROJECT} />);
    expect(screen.getAllByRole('button')).toHaveLength(1);
  });
});

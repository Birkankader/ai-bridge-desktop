import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { nativeGroup, nativeTask } from '@/__tests__/nativeDelegationFixtures';
import { ChatInputFocusProvider, useChatInputFocus } from '@/contexts/ChatInputFocusContext';
import { MessageType, type NativeTask, type NativeTaskGroup, type NativeTaskMerge } from '@/shared';
import { boardStatus, clockText, TaskBoard } from '../TaskBoard';
import { resetBoardStateForTests, setBoardOpen } from '../boardState';

const mocks = vi.hoisted(() => ({
  send: vi.fn(), navigate: vi.fn(), cancel: vi.fn(), group: null as NativeTaskGroup | null, merge: null as NativeTaskMerge | null,
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, subscribe: () => () => {}, isConnected: true }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({ currentSessionId: 'root', workingDirectory: '/workspace', navigateToSession: mocks.navigate }) }));
vi.mock('@/contexts/NativeTasksContext', () => ({
  useNativeTasks: () => ({
    group: mocks.group, merge: mocks.merge, isNative: true, connected: true, runningCount: mocks.group?.tasks.filter(task => !['completed', 'failed', 'cancelled'].includes(task.status)).length ?? 0,
    pending: [], error: '', reload: () => {}, cancel: mocks.cancel, answer: vi.fn(), inspectionRunId: null, inspectRun: () => {},
  }),
}));
vi.mock('@/api/bridge/resolvePanelId', () => ({ resolvePanelId: () => 'main' }));
vi.mock('../../BackgroundTasksPanel/useNativeTaskRuns', () => ({
  useNativeTaskRuns: () => [], useHistoricalNativeTaskGroup: () => ({ group: null, loading: false, error: '' }),
}));

const changes = { schemaVersion: 1 as const, state: 'ready' as const, changedFiles: 2, manifestSha256: 'manifest', appliedToSource: false as const };
const done = (overrides: Partial<NativeTask> = {}) => nativeTask({
  taskId: 'done', title: 'Write the migration', status: 'completed', agent: 'postgis-specialist', pendingPermission: undefined,
  startedAt: '2026-10-28T12:00:00Z', endedAt: '2026-10-28T12:04:05Z',
  workspace: { kind: 'worktree', schemaVersion: 1, worktreeId: 'w', state: 'ready', sourceCwd: '/workspace', path: '/tree', totalBytes: 3 * 1024 * 1024 },
  result: { receiptId: 'r', text: 'Report', truncated: false, totalBytes: 6, nextOffset: null, sha256: 'h', sourceHeadSeq: 1, sourceJournalSha256: 's', inspectionRequired: false, changes },
  ...overrides,
});

const merge = (overrides: Partial<NativeTaskMerge> = {}): NativeTaskMerge => ({
  schemaVersion: 1, mergeId: 'm1', state: 'open', runId: 'other-run', sourceCwd: '/workspace', tree: '/data/native-worktrees/m1/tree',
  tasks: [
    { taskId: 'done', title: 'Write the migration', changedFiles: 2, merged: ['db/migrate.sql'], already: [], conflicts: [] },
    { taskId: 'second', title: 'Rename the layer', changedFiles: 1, merged: [], already: [], conflicts: [] },
  ],
  conflicts: [
    { path: 'map/style.json', taskId: 'second', title: 'Rename the layer', reason: 'Both changed the same lines; the file carries conflict markers', markers: true },
    { path: 'old.txt', taskId: 'second', title: 'Rename the layer', reason: 'This task deleted the file, and an earlier task changed it', markers: false },
  ],
  skipped: [{ taskId: 'broken', reason: 'This task has no verified saved changes.' }],
  createdAt: '2026-11-04T09:00:00Z',
  ...overrides,
});

beforeEach(() => {
  vi.clearAllMocks();
  mocks.merge = null;
  window.localStorage.clear();
  resetBoardStateForTests();
  mocks.cancel.mockResolvedValue(undefined);
  mocks.group = nativeGroup({
    status: 'running',
    tasks: [
      done(),
      nativeTask({ taskId: 'running', title: 'Check the indexes', status: 'running', pendingPermission: undefined, progress: { doing: 'Reading the schema', why: 'The index names come from it', at: '2026-10-28T12:01:00Z' } }),
      nativeTask({ taskId: 'queued', title: 'Update the docs', status: 'queued', pendingPermission: undefined }),
    ],
  });
  mocks.send.mockImplementation((type: string) => {
    if (type === MessageType.GET_NATIVE_TASK_CHANGES) return Promise.resolve({ workspace: null, changes, nextOffset: null, files: [
      { fileId: 'a', path: 'db/migrate.sql', change: 'added', before: null, after: null, lines: { added: 12, removed: 0 } },
      { fileId: 'b', path: 'map.png', change: 'modified', before: null, after: null },
    ] });
    return Promise.resolve({});
  });
});
const flush = async () => { await act(async () => {}); };

describe('task board', () => {
  it('names the six states a card shows and keeps the time readable in every language', () => {
    expect(['queued', 'starting', 'waiting_permission', 'completed', 'cancelled', 'uncertain'].map(status => boardStatus(status as NativeTask['status'])))
      .toEqual(['queued', 'running', 'waiting', 'done', 'stopped', 'failed']);
    expect(clockText(42_000)).toBe('0:42');
    expect(clockText(3_729_000)).toBe('1:02:09');
  });

  it('shows the progress of the run and one card per task with its agent, state, note and figures', async () => {
    render(<TaskBoard onClose={() => {}} goal={{ goalId: 'g', objective: 'Make the map load in a second', status: 'active', turnsUsed: 2 }} />);
    await flush();
    const summary = screen.getByRole('region', { name: 'Progress of the subtasks' });
    expect(within(summary).getByText('Make the map load in a second')).toBeVisible();
    expect(within(summary).getByText('1 of 3 done')).toBeVisible();
    expect(within(summary).queryByText(/Did not complete/)).not.toBeInTheDocument();
    expect(within(summary).getByText('Running: 1 · queued: 1')).toBeVisible();

    const finished = screen.getByRole('article', { name: 'Write the migration' });
    expect(within(finished).getByText('postgis-specialist')).toBeVisible();
    // The agent's mark beside its name, decoration only; the general agent has its own.
    expect(finished.querySelector('[data-identity-mark="agent"]')).toHaveAttribute('aria-hidden', 'true');
    expect(within(finished).getByText('Done')).toBeVisible();
    expect(within(finished).getByText(/Time: 4:05 · Requests: 2 · Tokens: 130 · Worktree: 3 MB/)).toBeVisible();
    expect(within(finished).queryByRole('button', { name: /^Stop/ })).not.toBeInTheDocument();
    expect(within(finished).getByRole('button', { name: 'Report' })).toBeVisible();

    const running = screen.getByRole('article', { name: 'Check the indexes' });
    expect(within(running).getByText('General subagent')).toBeVisible();
    expect(running.querySelector('[data-identity-mark="general"]')).not.toBeNull();
    expect(within(running).getByText('Running')).toBeVisible();
    expect(within(running).getByText('Now: Reading the schema')).toBeVisible();
    expect(within(running).getByText('Why: The index names come from it')).toBeVisible();
    expect(within(screen.getByRole('article', { name: 'Update the docs' })).getByText('Queued')).toBeVisible();
  });

  it('says how many ended tasks did not complete, so a run that only failed does not read as done', async () => {
    mocks.group = nativeGroup({
      status: 'completed',
      tasks: [
        done(),
        nativeTask({ taskId: 'failed', title: 'Write note A', status: 'failed', pendingPermission: undefined }),
        nativeTask({ taskId: 'stopped', title: 'Write note B', status: 'cancelled', pendingPermission: undefined }),
      ],
    });
    render(<TaskBoard onClose={() => {}} />); await flush();
    const summary = screen.getByRole('region', { name: 'Progress of the subtasks' });
    expect(within(summary).getByText('3 of 3 done')).toBeVisible();
    expect(within(summary).getByText('Did not complete: 2')).toBeVisible();
  });

  it('opens a task\'s own chat, stops one task or all of them, and never one that already ended', async () => {
    render(<TaskBoard onClose={() => {}} />); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Open the chat of Check the indexes' }));
    expect(mocks.navigate).toHaveBeenCalledWith('child-session-1', '/workspace');
    fireEvent.click(screen.getByRole('button', { name: 'Stop Update the docs' })); await flush();
    expect(mocks.cancel).toHaveBeenCalledTimes(1);
    expect(mocks.cancel.mock.calls[0][0].taskId).toBe('queued');
    mocks.cancel.mockClear();
    fireEvent.click(screen.getByRole('button', { name: 'Stop all' })); await flush();
    expect(mocks.cancel.mock.calls.map(([task]) => task.taskId)).toEqual(['running', 'queued']);
  });

  it('lists a finished task\'s changed files with their lines only when the reader opens them', async () => {
    render(<TaskBoard onClose={() => {}} />); await flush();
    expect(mocks.send).not.toHaveBeenCalledWith(MessageType.GET_NATIVE_TASK_CHANGES, expect.anything());
    const details = screen.getByText('Changed files: 2').closest('details')!;
    details.open = true;
    fireEvent(details, new Event('toggle'));
    await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TASK_CHANGES, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'done', offset: 0 });
    expect(screen.getByLabelText('12 lines added, 0 lines removed')).toHaveTextContent('+12 −0');
    expect(within(details).getByText('no line count')).toBeVisible();
  });

  it('says there is nothing yet, and points a child chat to its lead agent', async () => {
    mocks.group = null;
    const view = render(<TaskBoard onClose={() => {}} />); await flush();
    expect(screen.getByText(/No subtasks in this chat yet/)).toBeVisible();
    view.rerender(<TaskBoard onClose={() => {}} leadChat={{ rootSessionId: 'lead' }} />);
    fireEvent.click(screen.getByRole('button', { name: 'Back to the lead agent' }));
    expect(mocks.navigate).toHaveBeenCalledWith('lead', '/workspace');
  });

  it('shows an open merge with what is left to resolve and what was not merged, and a brought-in one only beside its run', async () => {
    mocks.merge = merge();
    const view = render(<TaskBoard onClose={() => {}} />); await flush();
    const card = screen.getByRole('region', { name: 'Merged results' });
    expect(within(card).getByText('Conflicts to resolve')).toBeVisible();
    expect(within(card).getByText(/The project changes only on the approval card/)).toBeVisible();
    expect(within(card).getByText('Rename the layer')).toBeVisible();
    expect(within(card).getByText('map/style.json')).toHaveAttribute('dir', 'ltr');
    expect(within(card).getByText(/both changed the same lines; the file has conflict markers/)).toBeVisible();
    expect(within(card).getByText(/This task deleted the file, and an earlier task changed it/)).toBeVisible();
    expect(within(card).getByText('Not merged:')).toBeVisible();
    expect(within(card).getByText(/This task has no verified saved changes/)).toBeVisible();
    expect(within(card).getByText('/data/native-worktrees/m1/tree')).toBeVisible();
    view.unmount();

    // Brought in during another run: the board of this run does not show it.
    mocks.merge = merge({ state: 'applied', appliedAt: '2026-11-04T09:05:00Z' });
    const other = render(<TaskBoard onClose={() => {}} />); await flush();
    expect(screen.queryByRole('region', { name: 'Merged results' })).not.toBeInTheDocument();
    other.unmount();

    mocks.merge = merge({ state: 'applied', runId: mocks.group!.rootRunId, conflicts: [], skipped: [] });
    render(<TaskBoard onClose={() => {}} />); await flush();
    const applied = screen.getByRole('region', { name: 'Merged results' });
    expect(within(applied).getByText('Brought in')).toBeVisible();
    expect(within(applied).getByText('The merged result is in the project.')).toBeVisible();
    expect(within(applied).queryByText('Merge worktree', { exact: false })).not.toBeInTheDocument();
  });

  it('resizes from its edge with the keys, toward the chat in either direction of writing', async () => {
    const widths: number[] = [];
    render(<TaskBoard onClose={() => {}} width={360} onWidth={width => widths.push(width)} />); await flush();
    const edge = screen.getByRole('separator', { name: 'Resize the subtasks panel' });
    fireEvent.keyDown(edge, { key: 'ArrowLeft' });
    fireEvent.keyDown(edge, { key: 'ArrowRight', shiftKey: true });
    fireEvent.keyDown(edge, { key: 'End' });
    expect(widths).toEqual([368, 328, 640]);
    expect(window.localStorage.getItem('aibridge:taskBoard:width:main')).toBe('640');
  });

  it('gives the focus back when it closes with the focus in it: to what had it, else to the message box', async () => {
    const MessageBox = () => {
      const { textareaRef } = useChatInputFocus();
      return <div ref={textareaRef} role="textbox" aria-label="Message" tabIndex={0} />;
    };
    const page = (open: boolean, opener = true) => <ChatInputFocusProvider>
      <MessageBox />
      {opener && <button type="button">Opener</button>}
      {open && <TaskBoard onClose={() => {}} />}
    </ChatInputFocusProvider>;
    const view = render(page(false));
    const box = screen.getByRole('textbox', { name: 'Message' });
    const close = () => screen.getByRole('button', { name: 'Close the subtasks panel' });

    screen.getByRole('button', { name: 'Opener' }).focus();
    view.rerender(page(true)); await flush();
    close().focus();
    view.rerender(page(false));
    expect(screen.getByRole('button', { name: 'Opener' })).toHaveFocus();

    // The header's button of a chat without subtasks goes away with the board.
    view.rerender(page(true)); await flush();
    close().focus();
    view.rerender(page(false, false));
    expect(box).toHaveFocus();

    // Closed from elsewhere (the shortcut, in the message box), it moves nothing.
    view.rerender(page(true)); await flush();
    act(() => box.focus());
    view.rerender(page(false));
    expect(box).toHaveFocus();
  });

  it('takes the focus when a link asks for it, also while it is already open', async () => {
    act(() => setBoardOpen(true, 'root'));
    render(<><button type="button">1 subtask</button><TaskBoard onClose={() => {}} /></>); await flush();
    const heading = screen.getByRole('heading', { name: 'Subtasks' });
    expect(heading).toHaveFocus();
    screen.getByRole('button', { name: '1 subtask' }).focus();
    act(() => setBoardOpen(true, 'root'));
    expect(heading).toHaveFocus();
  });
});

import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { NativeTasksProvider } from '@/contexts/NativeTasksContext';
import { NativeChildRequests, NativeDelegationCard } from '../NativeTasks';
import { TaskBoard } from '../../taskBoard/TaskBoard';
import { isClosedInChat, resetBoardStateForTests, useBoardOpen } from '../../taskBoard/boardState';
import { nativeDetail, nativeEnvelope, nativeGroup, nativeTask } from '@/__tests__/nativeDelegationFixtures';
import { MessageType, type NativeTaskGroup, type NativeTask } from '@/shared';
import type { LoadedMessageDto } from '@/types';
import { projectNativeHistory } from '@/hooks/chatStream/nativeProjection';
import { createSavedTextDecoder } from '../NativeTaskChanges';
import { StrictMode } from 'react';

const isolatedWorkspace: NonNullable<NativeTask['workspace']> = { kind: 'worktree', schemaVersion: 1, worktreeId: 'worktree-1', state: 'ready', sourceCwd: '/workspace', path: '/retained/worktree-1/tree', sourceHead: 'abc123', preparedAt: '2026-10-28T12:00:00Z', fileCount: 4, totalBytes: 12, inheritedDirtyPathCount: 2 };
const capturedChanges = { schemaVersion: 1 as const, state: 'ready' as const, changedFiles: 1, manifestSha256: 'manifest', baselineSha256: 'baseline', capturedAt: '2026-10-28T12:01:00Z', appliedToSource: false as const };
const isolatedTask = () => nativeTask({ status: 'completed', pendingPermission: undefined, workspace: isolatedWorkspace, result: { receiptId: 'receipt', text: 'done', truncated: false, totalBytes: 4, nextOffset: null, sha256: 'hash', sourceHeadSeq: 8, sourceJournalSha256: 'source', inspectionRequired: false, changes: capturedChanges } });

const mocks = vi.hoisted(() => ({ send: vi.fn(), open: vi.fn(), messages: [] as LoadedMessageDto[], listeners: new Map<string, Set<(message: { payload: unknown }) => void>>() }));
const subscribe = (type: string, callback: (message: { payload: unknown }) => void) => {
  const listeners = mocks.listeners.get(type) ?? new Set(); mocks.listeners.set(type, listeners); listeners.add(callback);
  return () => { listeners.delete(callback); };
};
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, subscribe, isConnected: true }) }));
vi.mock('@/contexts/SessionContext', () => {
  const session = () => ({ currentSessionId: 'root', currentSession: { harness: 'native' }, currentSessionHarness: 'native', workingDirectory: '/workspace' });
  return { useSessionContext: session, useSessionContextOrNull: session };
});
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings: {} }) }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamMessages: () => mocks.messages }));
vi.mock('@/contexts/WorkflowStateContext', () => ({ useWorkflowState: () => ({ openPanel: mocks.open }), useWorkflowStateOrNull: () => ({ openPanel: mocks.open }) }));

function BoardProbe() { return <output data-testid="board-open">{String(useBoardOpen())}</output>; }
function Harness({ panel = true, onClose = () => {} }: { panel?: boolean; onClose?: () => void }) {
  return <NativeTasksProvider><NativeChildRequests /><NativeDelegationCard />{panel && <TaskBoard onClose={onClose} />}<BoardProbe /></NativeTasksProvider>;
}
/** The board keeps budgets and a task's exact limits behind Details; the reader opens them. */
const openDetails = () => { document.querySelectorAll('details').forEach(details => { details.open = true; }); };
let group: NativeTaskGroup;
beforeEach(() => {
  vi.clearAllMocks(); mocks.listeners.clear(); mocks.messages = []; group = nativeGroup();
  window.localStorage.clear(); resetBoardStateForTests();
  mocks.send.mockImplementation((type: string) => {
    if (type === MessageType.GET_NATIVE_TASKS) return Promise.resolve({ group });
    if (type === MessageType.GET_NATIVE_TASK) return Promise.resolve(nativeDetail(group.tasks[0]));
    if (type === MessageType.GET_NATIVE_CHECKPOINTS) return Promise.resolve({ checkpoints: [], restore: null, recovery: null });
    return Promise.resolve({ status: 'ok' });
  });
});
const flush = async () => { await act(async () => {}); };

describe('native Background tasks surfaces', () => {
  it('decodes exact UTF-8 and UTF-16 text across raw-byte page boundaries', () => {
    const utf8 = createSavedTextDecoder('utf8');
    expect(utf8('4oI=', false)).toBe('');
    expect(utf8('rCBB', true)).toBe('€ A');
    const utf16 = createSavedTextDecoder('utf16_le');
    expect(utf16('//5B', false)).toBe('');
    expect(utf16('AEIA', true)).toBe('AB');
  });
  it('labels old children as shared and never requests saved worktree changes for them', async () => {
    render(<Harness />); await flush(); fireEvent.click(screen.getByRole('button', { name: 'Inspect parser' })); await flush();
    expect(screen.getAllByText("The chat's folder (older release)").length).toBeGreaterThan(0);
    expect(mocks.send.mock.calls.some(([type]) => type === MessageType.GET_NATIVE_TASK_CHANGES)).toBe(false);
  });
  it('counts only the tasks still at work on the inline card and removes it once none runs', async () => {
    const running = (overrides: Partial<NativeTask>) => nativeTask({ status: 'running', pendingPermission: undefined, ...overrides });
    const first = running({});
    const second = running({ taskId: 'child-task-2', childSessionId: 'child-session-2', childRunId: 'child-run-2', title: 'Inspect lexer' });
    group = nativeGroup({ status: 'running', tasks: [first, second] });
    render(<Harness panel={false} />); await flush();
    expect(screen.getByRole('button', { name: 'Subtasks · 2' })).toBeVisible();
    const emit = async (seq: number, event: Parameters<typeof nativeEnvelope>[1]) => {
      await act(async () => { for (const listener of mocks.listeners.get(MessageType.ENGINE_EVENT) ?? []) listener({ payload: nativeEnvelope(seq, event) }); });
    };
    // A failed child is no longer at work, though the group still holds it.
    const failed = { ...first, status: 'failed' as const, error: 'Provider refused the request' };
    group = nativeGroup({ revision: 6, status: 'running', tasks: [failed, second] });
    await emit(6, { type: 'delegation_task_updated', task: failed });
    expect(screen.getByRole('button', { name: 'Subtasks · 1' })).toBeVisible();
    // The run ends: the context keeps its group for the board, and the card goes away.
    group = nativeGroup({ revision: 7, status: 'completed', tasks: [failed, { ...second, status: 'completed' }] });
    await emit(7, { type: 'delegation_finished', group });
    await flush();
    expect(screen.queryByRole('button', { name: /Subtasks/ })).not.toBeInTheDocument();
  });
  it('reviews paged child changes independently of a missing live worktree and opens only verified saved folder targets', async () => {
    group = nativeGroup({ tasks: [isolatedTask()] });
    const file = { fileId: 'file-1', path: 'src/é.txt', change: 'modified' as const,
      before: { sha256: 'before', bytes: 3, mode: '100644', encoding: 'utf8' as const },
      after: { sha256: 'after', bytes: 4, mode: '100644', encoding: 'utf8' as const } };
    mocks.send.mockImplementation((type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.GET_NATIVE_TASKS) return Promise.resolve({ group });
      if (type === MessageType.GET_NATIVE_TASK) return Promise.resolve({ ...nativeDetail(group.tasks[0]), workspaceAvailability: { worktreeAvailable: false, savedChangesAvailable: true, worktreeError: 'Worktree missing' } });
      if (type === MessageType.GET_NATIVE_TASK_CHANGES) return Promise.resolve(payload?.offset === 0 ? { workspace: isolatedWorkspace, changes: capturedChanges, files: [file], nextOffset: 1 } : { workspace: isolatedWorkspace, changes: capturedChanges, files: [], nextOffset: null });
      if (type === MessageType.GET_NATIVE_TASK_CHANGE_FILE) return Promise.resolve({ fileId: 'file-1', side: payload?.side, path: file.path, dataBase64: payload?.side === 'before' ? 'b2xk' : 'bmV3IQ==', offset: 0, totalBytes: payload?.side === 'before' ? 3 : 4, sha256: payload?.side === 'before' ? 'before' : 'after', encoding: 'utf8', nextOffset: null });
      return Promise.resolve({ status: 'ok' });
    });
    render(<Harness />); await flush(); fireEvent.click(screen.getByRole('button', { name: 'Inspect parser' })); await flush();
    expect(screen.getByText(/Files copied with their uncommitted changes: 2/)).toBeVisible();
    expect(screen.getByText(/are not in your project until they are applied/)).toBeVisible();
    expect(screen.getByText(/Global Git ignore rules are not read, so files ignored only globally may be copied/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Open worktree folder' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Open saved changes folder' })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.OPEN_NATIVE_TASK_FOLDER, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'child-task-1', target: 'saved_changes' });
    fireEvent.click(screen.getByRole('button', { name: 'Load changed files' })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TASK_CHANGES, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'child-task-1', offset: 0 });
    fireEvent.click(screen.getByRole('button', { name: 'src/é.txt · Modified' }));
    const detail = screen.getByRole('dialog', { name: 'Inspect parser' });
    fireEvent.click(within(detail).getAllByRole('button', { name: 'Load saved text' })[0]); await flush();
    expect(screen.getByText('old')).toBeVisible();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TASK_CHANGE_FILE, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'child-task-1', fileId: 'file-1', side: 'before', offset: 0 });
  });
  it('keeps a split UTF-8 character intact when React StrictMode repeats state updater checks', async () => {
    group = nativeGroup({ tasks: [isolatedTask()] });
    const file = { fileId: 'split-file', path: 'split.txt', change: 'added' as const, before: null,
      after: { sha256: 'euro-hash', bytes: 3, mode: '100644', encoding: 'utf8' as const } };
    mocks.send.mockImplementation((type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.GET_NATIVE_TASKS) return Promise.resolve({ group });
      if (type === MessageType.GET_NATIVE_TASK) return Promise.resolve({ ...nativeDetail(group.tasks[0]), workspaceAvailability: { worktreeAvailable: true, savedChangesAvailable: true } });
      if (type === MessageType.GET_NATIVE_TASK_CHANGES) return Promise.resolve({ workspace: isolatedWorkspace, changes: capturedChanges, files: [file], nextOffset: null });
      if (type === MessageType.GET_NATIVE_TASK_CHANGE_FILE) return Promise.resolve(payload?.offset === 0
        ? { fileId: file.fileId, side: 'after', path: file.path, dataBase64: '4oI=', offset: 0, totalBytes: 3, sha256: 'euro-hash', encoding: 'utf8', nextOffset: 2 }
        : { fileId: file.fileId, side: 'after', path: file.path, dataBase64: 'rA==', offset: 2, totalBytes: 3, sha256: 'euro-hash', encoding: 'utf8', nextOffset: null });
      return Promise.resolve({ status: 'ok' });
    });
    render(<StrictMode><Harness /></StrictMode>); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Inspect parser' })); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Load changed files' })); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'split.txt · Added' }));
    fireEvent.click(screen.getByRole('button', { name: 'Load saved text' })); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Load more saved text' })); await flush();
    expect(screen.getByText('€')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Load more saved text' })).not.toBeInTheDocument();
  });
  it('renders separate approvals with exact previews and sends Allow once for the selected child only', async () => {
    group.tasks.push(nativeTask({ taskId: 'second', title: 'Inspect tests', childSessionId: 'child-two', childRunId: 'run-two', pendingPermission: { requestId: 'request-two', toolCallId: 'command-two', name: 'run_command', arguments: { command: 'echo test' }, preview: { command: 'echo test', shell: 'powershell', cwd: '/workspace' } } }));
    render(<Harness />); await flush();
    expect(screen.getByText('Review subtask requests (2)')).toBeVisible();
    expect(screen.getByText('original')).toBeVisible(); expect(screen.getByText('updated')).toBeVisible();
    expect(screen.getByText('echo test')).toBeVisible();
    expect(screen.getAllByText(/powershell/).length).toBeGreaterThan(0);
    const heading = screen.getByRole('heading', { name: 'Inspect tests · run_command' });
    const approval = heading.closest('section')!;
    fireEvent.click(within(approval).getByRole('button', { name: /Allow once/ })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.ANSWER_NATIVE_TASK_PERMISSION, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'second', childSessionId: 'child-two', childRunId: 'run-two', requestId: 'request-two', toolCallId: 'command-two', approved: true });
    expect(screen.getByText('Review subtask requests (1)')).toBeVisible();
    expect(screen.getAllByRole('button', { name: /Allow once/ })).toHaveLength(1);
  });
  it('keeps the pending action above the composer when closing the board, with no cancel or deny', async () => {
    const close = vi.fn(); const view = render(<Harness onClose={close} />); await flush();
    // Escape belongs to whatever has focus: outside the board it does not close it.
    screen.getByRole('button', { name: 'Review subtask requests (1)' }).focus();
    fireEvent.keyDown(window, { key: 'Escape' }); expect(close).not.toHaveBeenCalled();
    screen.getByRole('heading', { name: 'Subtasks' }).focus();
    fireEvent.keyDown(window, { key: 'Escape' }); expect(close).toHaveBeenCalledOnce();
    expect(mocks.send.mock.calls.some(([type]) => type === MessageType.CANCEL_NATIVE_TASK || type === MessageType.ANSWER_NATIVE_TASK_PERMISSION)).toBe(false);
    view.rerender(<Harness panel={false} />);
    expect(screen.getByTestId('board-open')).toHaveTextContent('false');
    fireEvent.click(screen.getByRole('button', { name: 'Review subtask requests (1)' }));
    expect(screen.getByTestId('board-open')).toHaveTextContent('true');
    expect(isClosedInChat('root')).toBe(false);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });
  it('distinguishes waiting parent, exact bounds and incomplete provider usage without an invented token total', async () => {
    render(<Harness />); await flush(); openDetails();
    expect(screen.getAllByText('The lead agent is waiting for its subtasks.').length).toBeGreaterThan(0);
    expect(screen.getByText('Requests 2/8 · tools 1/32')).toBeVisible();
    expect(screen.getByText('Context sent: 2000 bytes total · up to 2097152 bytes per request')).toBeVisible();
    expect(screen.getByText(/Combined usage: 4 requests · known input 200 \/ output 60 tokens/)).toHaveTextContent('Incomplete: input unknown for 2 requests; output unknown for 2 requests');
    expect(screen.getByText(/When a subtask has a time limit, its waits for the queue, the folder and your approval count too/)).toBeVisible();
  });
  it('renders authoritative checked aggregate usage without overflowing safe parent and child subtotals', async () => {
    group = nativeGroup({
      parentUsage: { requests: 1, knownPromptTokens: Number.MAX_SAFE_INTEGER, knownCompletionTokens: 5, unknownPromptRequests: 0, unknownCompletionRequests: 0 },
      childUsage: { requests: 1, knownPromptTokens: 10, knownCompletionTokens: 7, unknownPromptRequests: 0, unknownCompletionRequests: 0 },
      totalUsage: { requests: 2, knownPromptTokens: Number.MAX_SAFE_INTEGER, knownCompletionTokens: 12, unknownPromptRequests: 1, unknownCompletionRequests: 0 },
    });
    render(<Harness />); await flush(); openDetails();
    const total = screen.getByText(/Combined usage: 2 requests/);
    expect(total).toHaveTextContent('known input 9007199254740991 / output 12 tokens');
    expect(total).toHaveTextContent('Incomplete: input unknown for 1 requests; output unknown for 0 requests');
    expect(total).not.toHaveTextContent('9007199254741000');
    expect(screen.getByText(/Usage of the subtasks: 1 requests · known input 10 \/ output 7 tokens/)).toBeVisible();
  });
  it('labels combined usage unavailable for an older snapshot and keeps both original subtotals visible', async () => {
    group = nativeGroup({ totalUsage: undefined });
    render(<Harness />); await flush(); openDetails();
    expect(screen.getByText('Combined usage is unavailable for this historical snapshot. See the subtotals of the lead agent and the subtasks.')).toBeVisible();
    expect(screen.getByText(/Usage of the lead agent: 2 requests/)).toBeVisible();
    expect(screen.getByText(/Usage of the subtasks: 2 requests/)).toBeVisible();
    expect(screen.queryByText(/Combined usage: 4 requests/)).not.toBeInTheDocument();
  });
  it('opens independently projected child history, complete originals and exact seed, without a child composer or subscription switch', async () => {
    render(<Harness />); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Inspect parser' })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TASK, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'child-task-1' });
    const detail = screen.getByRole('dialog', { name: 'Inspect parser' });
    expect(within(detail).getByText('Read parser.ts and report the exact grammar.')).toBeVisible();
    expect(within(detail).getByText('Only the parser is relevant.')).toBeVisible();
    expect(within(detail).getByText('Found a parser issue.')).toBeVisible();
    fireEvent.click(within(detail).getByText('Raw records (JSON)'));
    expect(within(detail).getByText(/"future_extension"/)).toHaveTextContent('"extension": [');
    expect(within(detail).queryByRole('textbox')).not.toBeInTheDocument();
    expect(mocks.send.mock.calls.some(([type]) => type === MessageType.LOAD_SESSION || type === MessageType.SEND_MESSAGE)).toBe(false);
  });
  it('loads the full saved result by verified task offset and opens child-scoped checkpoint recovery', async () => {
    group = nativeGroup({ tasks: [nativeTask({ status: 'completed', pendingPermission: undefined, result: { receiptId: 'receipt', text: 'first ', truncated: true, totalBytes: 10, nextOffset: 6, sha256: 'hash', sourceHeadSeq: 8, sourceJournalSha256: 'source', inspectionRequired: false } })] });
    mocks.send.mockImplementation((type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.GET_NATIVE_TASKS) return Promise.resolve({ group });
      if (type === MessageType.GET_NATIVE_TASK) return Promise.resolve({ ...nativeDetail(group.tasks[0]), ...(payload?.resultOffset === 6 ? { resultPage: { text: 'last', totalBytes: 10, nextOffset: null } } : {}) });
      if (type === MessageType.GET_NATIVE_CHECKPOINTS) return Promise.resolve({ checkpoints: [], restore: null, recovery: { restoreId: 'recovery', checkpointId: 'checkpoint', status: 'recovery_required', files: [] } });
      return Promise.resolve({ status: 'ok' });
    });
    render(<Harness />); await flush(); fireEvent.click(screen.getByRole('button', { name: 'Inspect parser' })); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Load more saved result' })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TASK, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'child-task-1', resultOffset: 6 });
    expect(screen.getByText('first last')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Load more saved result' })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'File checkpoints' })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_CHECKPOINTS, { workingDir: '/workspace', sessionId: 'child-session-1', nativeTask: { rootSessionId: 'root', rootRunId: 'root-run', taskId: 'child-task-1' } });
    expect(screen.getByRole('button', { name: 'Keep current files' })).toBeVisible();
  });
  it('cancels one child and preserves explicit uncertain outcome inspection', async () => {
    group.tasks.push(nativeTask({ taskId: 'uncertain', title: 'Command result', status: 'uncertain', pendingPermission: undefined }));
    render(<Harness />); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Stop Inspect parser' })); await flush(); openDetails();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.CANCEL_NATIVE_TASK, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'child-task-1' });
    expect(screen.getByText(/Unknown effects; inspection required/)).toBeVisible();
    expect(screen.getByText(/may be incomplete or unknown/)).toBeVisible();
  });
  it('keeps Escape and focus in the innermost child detail before closing the task panel', async () => {
    const close = vi.fn(); render(<Harness onClose={close} />); await flush();
    const taskButton = screen.getByRole('button', { name: 'Inspect parser' }); taskButton.focus(); fireEvent.click(taskButton); await flush();
    const detail = screen.getByRole('dialog', { name: 'Inspect parser' });
    expect(detail.contains(document.activeElement)).toBe(true);
    const buttons = within(detail).getAllByRole('button'); buttons[buttons.length - 1].focus();
    fireEvent.keyDown(window, { key: 'Tab' }); expect(document.activeElement).toBe(buttons[0]);
    fireEvent.keyDown(window, { key: 'Escape' }); expect(close).not.toHaveBeenCalled();
    expect(screen.queryByRole('dialog', { name: 'Inspect parser' })).not.toBeInTheDocument();
    expect(document.activeElement).toBe(taskButton);
    fireEvent.keyDown(window, { key: 'Escape' }); expect(close).toHaveBeenCalledOnce();
  });

  it('discards an older running detail reply after a terminal transition and keeps live permission removal authoritative', async () => {
    let resolveOld!: (value: ReturnType<typeof nativeDetail>) => void;
    mocks.send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_TASKS) return Promise.resolve({ group });
      if (type === MessageType.GET_NATIVE_TASK) return new Promise(resolve => { resolveOld = resolve; });
      return Promise.resolve({ status: 'ok' });
    });
    render(<Harness />); await flush(); fireEvent.click(screen.getByRole('button', { name: 'Inspect parser' })); await flush();
    const oldReply = resolveOld;
    group = nativeGroup({ revision: 20, tasks: [nativeTask({ status: 'cancelled', pendingPermission: undefined })] });
    await act(async () => {
      for (const listener of mocks.listeners.get(MessageType.ENGINE_EVENT) ?? []) listener({ payload: { schemaVersion: 1, runtimeId: 'native', sessionId: 'root', runId: 'root-run', seq: 20, timestamp: '2026-10-28T12:01:00Z', event: { type: 'delegation_group_updated', group } } });
    });
    await act(async () => { oldReply(nativeDetail()); });
    expect(screen.queryByText('Read parser.ts and report the exact grammar.')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Allow once/ })).not.toBeInTheDocument();
    const terminal = nativeDetail(group.tasks[0]); terminal.prompt = 'Current terminal child seed';
    await act(async () => { resolveOld(terminal); });
    expect(screen.getByText('Current terminal child seed')).toBeVisible();
  });

  it('keeps earlier child originals, saved results and checkpoints reachable after another delegated run and reload, without hiding live permissions', async () => {
    const earlierTask = nativeTask({ taskId: 'earlier-task', rootRunId: 'earlier-run', childSessionId: 'earlier-child', childRunId: 'earlier-child-run', title: 'Earlier parser', status: 'completed',
      result: { receiptId: 'earlier-receipt', text: 'Saved result from the first run.', truncated: false, totalBytes: 32, nextOffset: null, sha256: 'hash', sourceHeadSeq: 8, sourceJournalSha256: 'source', inspectionRequired: false } });
    const earlierGroup = nativeGroup({ rootRunId: 'earlier-run', revision: 8, status: 'completed', tasks: [earlierTask] });
    group = nativeGroup({ revision: 30 });
    mocks.messages = projectNativeHistory([
      nativeEnvelope(1, { type: 'delegation_started', group: earlierGroup }, 'earlier-run'),
      nativeEnvelope(8, { type: 'delegation_finished', group: earlierGroup }, 'earlier-run'),
      nativeEnvelope(20, { type: 'delegation_started', group }),
    ]);
    mocks.send.mockImplementation((type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.GET_NATIVE_TASKS) return Promise.resolve({ group: payload?.rootRunId === 'earlier-run' ? earlierGroup : group });
      if (type === MessageType.GET_NATIVE_TASK) return Promise.resolve(nativeDetail(payload?.rootRunId === 'earlier-run' ? earlierTask : group.tasks[0]));
      if (type === MessageType.GET_NATIVE_CHECKPOINTS) return Promise.resolve({ checkpoints: [], restore: null, recovery: null });
      return Promise.resolve({ status: 'ok' });
    });
    const view = render(<Harness />); await flush();
    expect(screen.getByRole('button', { name: 'Review subtask requests (1)' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: /Earlier tasks · run earlier-/ })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TASKS, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'earlier-run' });
    expect(screen.getByRole('button', { name: 'Review current subtask requests (1)' })).toBeVisible();
    expect(screen.queryByRole('button', { name: /Allow once|Cancel this child/ })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Earlier parser' })); await flush();
    expect(screen.getByText('Saved result from the first run.')).toBeVisible();
    fireEvent.click(screen.getByText('Raw records (JSON)'));
    expect(screen.getByText(/"future_extension"/)).toHaveTextContent('earlier-child-run');
    fireEvent.click(screen.getByRole('button', { name: 'File checkpoints' })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_CHECKPOINTS, { workingDir: '/workspace', sessionId: 'earlier-child', nativeTask: { rootSessionId: 'root', rootRunId: 'earlier-run', taskId: 'earlier-task' } });
    expect(screen.getByRole('button', { name: 'Review subtask requests (1)' })).toBeVisible();
    expect(mocks.send.mock.calls.some(([type]) => type === MessageType.LOAD_SESSION || type === MessageType.SEND_MESSAGE || type === MessageType.ANSWER_NATIVE_TASK_PERMISSION || type === MessageType.CANCEL_NATIVE_TASK)).toBe(false);
    view.unmount(); // Restore the same intact root journal in a freshly mounted view.
    render(<Harness />); await flush();
    fireEvent.click(screen.getByRole('button', { name: /Earlier tasks · run earlier-/ })); await flush();
    expect(screen.getByRole('button', { name: 'Earlier parser' })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Review subtask requests (1)' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Review current subtask requests (1)' })); await flush();
    expect(screen.getByRole('button', { name: /Allow once/ })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Inspect parser' })).toBeVisible();
  });

  it('ignores a late historical snapshot after returning to current live requests', async () => {
    const earlier = nativeGroup({ rootRunId: 'earlier-run', revision: 8, status: 'completed', tasks: [nativeTask({ rootRunId: 'earlier-run', title: 'Earlier child' })] });
    mocks.messages = projectNativeHistory([nativeEnvelope(1, { type: 'delegation_started', group: earlier }, 'earlier-run')]);
    let reply!: (response: { group: NativeTaskGroup }) => void;
    mocks.send.mockImplementation((type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.GET_NATIVE_TASKS && payload?.rootRunId) return new Promise(resolve => { reply = resolve; });
      return Promise.resolve({ group });
    });
    render(<Harness />); await flush();
    fireEvent.click(screen.getByRole('button', { name: /Earlier tasks · run earlier-/ })); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Review current subtask requests (1)' })); await flush();
    await act(async () => reply({ group: earlier }));
    expect(screen.getByRole('button', { name: 'Inspect parser' })).toBeVisible();
    expect(screen.getByRole('button', { name: /Allow once/ })).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Earlier child' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Review subtask requests (1)' })).toBeVisible();
  });

  it('does not invent a delegation group for a new turn that only recovers earlier receipts', async () => {
    const task = nativeTask({ rootRunId: 'earlier-run', status: 'completed', pendingPermission: undefined });
    group = nativeGroup({ rootRunId: 'earlier-run', status: 'completed', tasks: [task] });
    mocks.messages = projectNativeHistory([
      nativeEnvelope(1, { type: 'delegation_started', group }, 'earlier-run'),
      nativeEnvelope(10, { type: 'delegation_recovered_results', sourceRootRunId: 'earlier-run', receiptIds: ['receipt'], results: [task] }, 'new-run'),
      nativeEnvelope(11, { type: 'delegation_child_notice', taskId: task.taskId, childSessionId: task.childSessionId, childRunId: task.childRunId, sourceSeq: 8, sourceEventSha256: 'hash', message: 'Child file recovery completed.' }, 'new-run'),
    ]);
    render(<Harness />); await flush();
    expect(screen.queryByRole('combobox', { name: 'Task runs' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Earlier tasks · run new-run/ })).not.toBeInTheDocument();
    expect(mocks.send.mock.calls.filter(([type, payload]) => type === MessageType.GET_NATIVE_TASKS && payload?.rootRunId === 'new-run')).toHaveLength(0);
  });

  it('previews the exact parent diff, names a conflict, and applies only after one confirmation', async () => {
    group = nativeGroup({ tasks: [isolatedTask()] });
    const file = { fileId: 'file-1', path: 'src/a.txt', change: 'modified' as const,
      before: { sha256: 'before', bytes: 3, mode: '100644', encoding: 'utf8' as const },
      after: { sha256: 'after', bytes: 3, mode: '100644', encoding: 'utf8' as const } };
    mocks.send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_TASKS) return Promise.resolve({ group });
      if (type === MessageType.GET_NATIVE_TASK) return Promise.resolve(nativeDetail(group.tasks[0]));
      if (type === MessageType.GET_NATIVE_TASK_CHANGES) return Promise.resolve({ workspace: isolatedWorkspace, changes: capturedChanges, files: [file], nextOffset: null });
      if (type === MessageType.PREVIEW_NATIVE_TASK_APPLY) return Promise.resolve({
        applyId: 'apply-1', canApply: true, conflicts: [],
        files: [{ path: 'src/a.txt', change: 'modified', beforeText: 'old parent', afterText: 'child result', conflict: null }],
      });
      if (type === MessageType.APPLY_NATIVE_TASK_RESULT) return Promise.resolve({ status: 'applied', applyId: 'apply-1', files: ['src/a.txt'] });
      return Promise.resolve({ status: 'ok' });
    });
    render(<Harness />); await flush(); fireEvent.click(screen.getByRole('button', { name: 'Inspect parser' })); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Load changed files' })); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Preview apply' })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.PREVIEW_NATIVE_TASK_APPLY, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'child-task-1' });
    expect(screen.getByText('old parent')).toBeVisible();
    expect(screen.getByText('child result')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Apply to the project' })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.APPLY_NATIVE_TASK_RESULT, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'child-task-1', applyId: 'apply-1' });
    expect(screen.getByText('Applied 1 file(s) to your project.')).toBeVisible();
  });

  it('offers nothing to apply when the preview reports a conflict', async () => {
    group = nativeGroup({ tasks: [isolatedTask()] });
    const file = { fileId: 'file-1', path: 'src/a.txt', change: 'modified' as const,
      before: { sha256: 'before', bytes: 3, mode: '100644', encoding: 'utf8' as const },
      after: { sha256: 'after', bytes: 3, mode: '100644', encoding: 'utf8' as const } };
    mocks.send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_TASKS) return Promise.resolve({ group });
      if (type === MessageType.GET_NATIVE_TASK) return Promise.resolve(nativeDetail(group.tasks[0]));
      if (type === MessageType.GET_NATIVE_TASK_CHANGES) return Promise.resolve({ workspace: isolatedWorkspace, changes: capturedChanges, files: [file], nextOffset: null });
      if (type === MessageType.PREVIEW_NATIVE_TASK_APPLY) return Promise.resolve({
        applyId: null, canApply: false,
        conflicts: [{ path: 'src/a.txt', reason: 'This file changed since the child task recorded it' }],
        files: [{ path: 'src/a.txt', change: 'modified', beforeText: 'outside', afterText: 'child result', conflict: 'This file changed since the child task recorded it' }],
      });
      return Promise.resolve({ status: 'ok' });
    });
    render(<Harness />); await flush(); fireEvent.click(screen.getByRole('button', { name: 'Inspect parser' })); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Load changed files' })); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Preview apply' })); await flush();
    expect(screen.getByRole('button', { name: 'Apply to the project' })).toBeDisabled();
    expect(screen.getAllByText(/src\/a\.txt: This file changed since the child task recorded it/).length).toBeGreaterThan(0);
  });
});

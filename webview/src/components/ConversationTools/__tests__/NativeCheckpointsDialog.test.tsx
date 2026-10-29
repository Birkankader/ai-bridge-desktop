import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { NativeCheckpointsDialog } from '../NativeCheckpointsDialog';
import { MessageType, type NativeCheckpointPreview, type NativeCheckpointsResponse, type NativeRestoreResult } from '@/shared';
import { i18n } from '@/i18n';

const state = vi.hoisted(() => ({ sessionId: 's1', send: vi.fn(), handlers: new Map<string, (message: IPCMessage) => void>() }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: state.send, subscribe: (type: string, handler: (message: IPCMessage) => void) => {
  state.handlers.set(type, handler); return () => { state.handlers.delete(type); };
} }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({ currentSessionId: state.sessionId, workingDirectory: '/workspace' }) }));

const label = (key: string) => i18n.t(`checkpoints.${key}`, { ns: 'chat' });
const page: NativeCheckpointsResponse = { checkpoints: [{ checkpointId: 'run', runId: 'run', messageId: 'user', turnSeq: 1, createdAt: '2026-10-28', label: 'Change the file', fileCount: 2, commandCount: 1, status: 'available' }], restore: null, recovery: null };
const preview: NativeCheckpointPreview = { checkpointId: 'run', previewId: 'preview', expiresAt: '2026-10-28T12:05:00Z', journalSeq: 10, canRestore: true, commandChangesExcluded: true, commandInspectionRequired: true, commands: [{ toolCallId: 'cmd-1', outcome: 'success' }, { toolCallId: 'cmd-2', outcome: 'unknown' }], conflicts: [], files: [
  { path: 'dirty.txt', action: 'modify', beforeText: 'current\n', afterText: 'original dirty text\n', beforeHash: 'a', afterHash: 'b', encoding: 'utf-8' },
  { path: 'created.txt', action: 'delete', beforeText: 'created\n', afterText: '', beforeHash: 'c', afterHash: null, encoding: 'utf-8' },
] };
function deferred<T>() { let resolve!: (value: T) => void; const promise = new Promise<T>(yes => { resolve = yes; }); return { promise, resolve }; }
beforeEach(() => {
  state.sessionId = 's1'; state.handlers.clear(); state.send.mockReset();
  state.send.mockImplementation((type: string) => {
    if (type === MessageType.GET_NATIVE_CHECKPOINTS) return Promise.resolve(page);
    if (type === MessageType.PREVIEW_NATIVE_CHECKPOINT) return Promise.resolve(preview);
    return Promise.resolve({ restoreId: 'preview', status: 'completed', files: [{ path: 'dirty.txt', status: 'restored' }] });
  });
});
afterEach(cleanup);

describe('native file checkpoints', () => {
  it('lists, previews the current-to-restored diff and restores only the opaque token', async () => {
    const user = userEvent.setup();
    render(<NativeCheckpointsDialog onClose={vi.fn()} />);
    expect(await screen.findByText('Change the file')).toBeVisible();
    expect(screen.getByText(label('coverage'))).toBeVisible();
    expect(screen.getByText(new RegExp(i18n.t('checkpoints.commands', { count: 1, ns: 'chat' })))).toBeVisible();
    await user.click(screen.getByText('Change the file'));
    expect(await screen.findByText('original dirty text')).toBeVisible();
    expect(screen.getByText('current')).toBeVisible();
    expect(screen.getByText(i18n.t('checkpoints.commandEffects', { count: 2, ns: 'chat' }))).toBeVisible();
    expect(screen.getByText(label('commandUnknown'))).toBeVisible();
    expect(screen.getByText(/created.txt/)).toHaveTextContent(label('deleteFile'));
    await user.click(screen.getByRole('button', { name: label('restore') }));
    expect(await screen.findByText(label('result.completed'))).toBeVisible();
    expect(state.send).toHaveBeenCalledWith(MessageType.RESTORE_NATIVE_CHECKPOINT,
      { sessionId: 's1', workingDir: '/workspace', previewId: 'preview' }, { timeout: 60_000 });
    expect(state.send).not.toHaveBeenCalledWith(MessageType.REWIND_CODE, expect.anything());
  });
  it('previews the selected native send and disables restoration for conflicts', async () => {
    state.send.mockImplementation((type: string) => Promise.resolve(type === MessageType.GET_NATIVE_CHECKPOINTS ? page : { ...preview, canRestore: false, conflicts: [{ path: 'dirty.txt', reason: 'File identity changed' }] }));
    render(<NativeCheckpointsDialog onClose={vi.fn()} messageId="user" />);
    expect(await screen.findByText('dirty.txt: File identity changed')).toBeVisible();
    expect(screen.getByRole('button', { name: label('restore') })).toBeDisabled();
    expect(state.send).toHaveBeenCalledWith(MessageType.PREVIEW_NATIVE_CHECKPOINT, { sessionId: 's1', workingDir: '/workspace', checkpointId: 'run' });
  });
  it('ignores a late preview from a previously selected session', async () => {
    const pending = deferred<NativeCheckpointPreview>();
    state.send.mockImplementation((type: string) => type === MessageType.PREVIEW_NATIVE_CHECKPOINT ? pending.promise : Promise.resolve(page));
    const view = render(<NativeCheckpointsDialog onClose={vi.fn()} messageId="user" />);
    await waitFor(() => expect(state.send).toHaveBeenCalledWith(MessageType.PREVIEW_NATIVE_CHECKPOINT, expect.anything()));
    state.sessionId = 's2';
    view.rerender(<NativeCheckpointsDialog onClose={vi.fn()} />);
    await act(async () => pending.resolve(preview));
    expect(screen.queryByText('original dirty text')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: label('restore') })).not.toBeInTheDocument();
    await waitFor(() => expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_CHECKPOINTS, { sessionId: 's2', workingDir: '/workspace' }));
  });
  it('shows an ACK refusal without treating it as a file preview', async () => {
    const user = userEvent.setup();
    state.send.mockImplementation((type: string) => Promise.resolve(type === MessageType.GET_NATIVE_CHECKPOINTS ? page : { status: 'error', error: 'Overlapping native work is running' }));
    render(<NativeCheckpointsDialog onClose={vi.fn()} />);
    await user.click(await screen.findByText('Change the file'));
    expect(await screen.findByRole('alert')).toHaveTextContent('Overlapping native work is running');
    expect(screen.queryByRole('button', { name: label('restore') })).not.toBeInTheDocument();
  });
  it('can cancel an in-progress restore without closing or replaying it', async () => {
    const user = userEvent.setup(); const pending = deferred<NativeRestoreResult>();
    state.send.mockImplementation((type: string) => {
      if (type === MessageType.RESTORE_NATIVE_CHECKPOINT) return pending.promise;
      if (type === MessageType.PREVIEW_NATIVE_CHECKPOINT) return Promise.resolve(preview);
      if (type === MessageType.CANCEL_NATIVE_CHECKPOINT_RESTORE) return Promise.resolve({ status: 'cancelling' });
      return Promise.resolve(page);
    });
    render(<NativeCheckpointsDialog onClose={vi.fn()} messageId="user" />);
    await user.click(await screen.findByRole('button', { name: label('restore') }));
    await user.click(screen.getByRole('button', { name: label('cancel') }));
    expect(state.send).toHaveBeenCalledWith(MessageType.CANCEL_NATIVE_CHECKPOINT_RESTORE, { sessionId: 's1', workingDir: '/workspace', restoreId: 'preview' });
    await act(async () => pending.resolve({ restoreId: 'preview', status: 'cancelled', files: [] }));
    expect(await screen.findByText(label('result.cancelled'))).toBeVisible();
  });
  it.each(['rollback', 'keep_current'] as const)('offers %s recovery even without normal checkpoints', async resolution => {
    const user = userEvent.setup();
    state.send.mockImplementation((type: string) => Promise.resolve(type === MessageType.GET_NATIVE_CHECKPOINTS
      ? { checkpoints: [], restore: null, recovery: { restoreId: 'interrupted', checkpointId: 'run', status: 'recovery_required', files: [{ path: 'dirty.txt', status: 'conflict' }] } }
      : { restoreId: 'interrupted', status: 'completed', files: [] }));
    render(<NativeCheckpointsDialog onClose={vi.fn()} />);
    await user.click(await screen.findByRole('button', { name: label(resolution === 'rollback' ? 'rollback' : 'keepCurrent') }));
    expect(state.send).toHaveBeenCalledWith(MessageType.RESOLVE_NATIVE_CHECKPOINT_RESTORE, { sessionId: 's1', workingDir: '/workspace', restoreId: 'interrupted', resolution }, { timeout: 60_000 });
  });
  it('reopens a running operation and refreshes its final result from engine events', async () => {
    let current = { ...page, restore: { restoreId: 'external', checkpointId: 'run', status: 'running', files: [{ path: 'dirty.txt', status: 'restored' }] } };
    state.send.mockImplementation(() => Promise.resolve(current));
    render(<NativeCheckpointsDialog onClose={vi.fn()} />);
    expect(await screen.findByText(label('restoring'))).toBeVisible();
    expect(screen.getByRole('button', { name: /Change the file/ })).toBeDisabled();
    current = { ...current, restore: { ...current.restore, status: 'completed' } };
    act(() => state.handlers.get(MessageType.ENGINE_EVENT)?.({ type: MessageType.ENGINE_EVENT, timestamp: Date.now(), payload: {
      schemaVersion: 1, runtimeId: 'native', sessionId: 's1', runId: 'run', seq: 50, timestamp: '2026-10-28T12:00:00Z',
      event: { type: 'checkpoint_restore_finished', restoreId: 'external', checkpointId: 'run', status: 'completed', files: current.restore.files, message: 'Workspace restored' },
    } } as IPCMessage));
    expect(await screen.findByText(label('result.completed'))).toBeVisible();
    expect(screen.queryByText(label('restoring'))).not.toBeInTheDocument();
  });
  it('leaves a started operation running when the dialog closes', async () => {
    const user = userEvent.setup(); const pending = deferred<NativeRestoreResult>();
    state.send.mockImplementation((type: string) => type === MessageType.RESTORE_NATIVE_CHECKPOINT ? pending.promise : Promise.resolve(type === MessageType.GET_NATIVE_CHECKPOINTS ? page : preview));
    const view = render(<NativeCheckpointsDialog onClose={vi.fn()} messageId="user" />);
    await user.click(await screen.findByRole('button', { name: label('restore') }));
    view.unmount();
    await act(async () => pending.resolve({ restoreId: 'preview', status: 'completed', files: [] }));
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.CANCEL_NATIVE_CHECKPOINT_RESTORE)).toHaveLength(0);
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.RESTORE_NATIVE_CHECKPOINT)).toHaveLength(1);
  });
});

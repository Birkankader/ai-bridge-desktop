import { act, cleanup, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { NativeCheckpointsDialog } from '../NativeCheckpointsDialog';
import { MessageType, type NativeCheckpointPreview, type NativeCheckpointsResponse, type NativeRestoreResult } from '@/shared';
import { i18n } from '@/i18n';

const state = vi.hoisted(() => ({ sessionId: 's1', send: vi.fn(), handlers: new Map<string, (message: IPCMessage) => void>() }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: state.send, subscribe: (type: string, handler: (message: IPCMessage) => void) => {
  state.handlers.set(type, handler); return () => { state.handlers.delete(type); };
} }) }));
vi.mock('@/contexts/SessionContext', () => {
  const session = () => ({ currentSessionId: state.sessionId, workingDirectory: '/workspace' });
  return { useSessionContext: session, useSessionContextOrNull: session };
});

const label = (key: string) => i18n.t(`checkpoints.${key}`, { ns: 'chat' });
const page: NativeCheckpointsResponse = { checkpoints: [{ checkpointId: 'run', runId: 'run', messageId: 'user', turnSeq: 1, createdAt: '2026-10-28', label: 'Change the file', fileCount: 2, commandCount: 1, status: 'recorded' }], restore: null, recovery: null };
const preview: NativeCheckpointPreview = { checkpointId: 'run', previewId: 'preview', expiresAt: '2026-10-28T12:05:00Z', journalSeq: 10, canRestore: true, commandChangesExcluded: true, commandInspectionRequired: true, commands: [{ toolCallId: 'cmd-1', outcome: 'success' }, { toolCallId: 'cmd-2', outcome: 'unknown' }], conflicts: [], files: [
  { path: 'dirty.txt', action: 'modify', beforeText: 'current\n', afterText: 'original dirty text\n', beforeHash: 'a', afterHash: 'b', encoding: 'utf-8' },
  { path: 'created.txt', action: 'delete', beforeText: 'created\n', afterText: '', beforeHash: 'c', afterHash: null, encoding: 'utf-8' },
] };
function deferred<T>() { let resolve!: (value: T) => void; const promise = new Promise<T>(yes => { resolve = yes; }); return { promise, resolve }; }

/** The turn's one action: it previews what restoring would write. */
async function reviewRestore(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole('button', { name: label('previewThisTurn') }));
}
/** Restoring writes files, so it asks first; this answers that question. */
async function confirmRestore(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole('button', { name: label('restore') }));
  const dialog = await screen.findByRole('dialog', { name: label('confirmTitle') });
  await user.click(within(dialog).getByRole('button', { name: label('restore') }));
}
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
  it('says plainly what a workspace snapshot restores and what it does not', async () => {
    const snapshot = 'checkpoints.snapshot';
    const covered: NativeCheckpointPreview = { ...preview, commandChangesExcluded: false, files: [
      { path: 'generated.txt', action: 'modify', beforeText: 'now\n', afterText: 'then\n', beforeHash: 'a', afterHash: 'b', encoding: 'utf-8', source: 'command' },
      { path: 'image.bin', action: 'modify', beforeText: '', afterText: '', beforeHash: 'c', afterHash: 'd', encoding: 'binary', source: 'command', binary: true },
    ], workspaceSnapshot: { roots: [
      { root: '/workspace', status: 'captured', note: null, partial: true, skipped: [{ path: 'big.dat', reason: 'too_large' }], skippedCount: 1, left: [{ path: 'new.txt', reason: 'older' }] },
      { root: '/elsewhere', status: 'not_git', note: null, partial: false, skipped: [], skippedCount: 0, left: [] },
    ] } };
    state.send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_CHECKPOINTS) return Promise.resolve({ checkpoints: [{ ...page.checkpoints[0], commandFileCount: 2 }] });
      if (type === MessageType.PREVIEW_NATIVE_CHECKPOINT) return Promise.resolve(covered);
      return Promise.resolve({});
    });
    const user = userEvent.setup();
    render(<NativeCheckpointsDialog onClose={vi.fn()} />);
    const rowLine = await screen.findByTitle('2026-10-28');
    expect(rowLine.textContent).toContain(i18n.t(`${snapshot}.commandFiles`, { count: 2, ns: 'chat' }));
    await reviewRestore(user);
    expect(await screen.findByText(i18n.t(`${snapshot}.status.captured`, { root: '/workspace', ns: 'chat' }))).toBeVisible();
    expect(screen.getByText(i18n.t(`${snapshot}.status.not_git`, { root: '/elsewhere', ns: 'chat' }))).toBeVisible();
    expect(screen.getByText(i18n.t(`${snapshot}.partial`, { ns: 'chat' }))).toHaveAttribute('role', 'alert');
    expect(screen.getByText(i18n.t(`${snapshot}.skipped`, { count: 1, ns: 'chat' }))).toBeInTheDocument();
    expect(screen.getByText(/new\.txt/)).toBeVisible();
    expect(screen.getByText(i18n.t(`${snapshot}.limits`, { ns: 'chat' }))).toBeVisible();
    expect(screen.getByText(/generated\.txt/).textContent).toContain(i18n.t(`${snapshot}.commandFile`, { ns: 'chat' }));
    expect(screen.getByText(i18n.t(`${snapshot}.binary`, { ns: 'chat' }))).toBeInTheDocument();
  });

  it('lists, previews the current-to-restored diff and restores only the opaque token', async () => {
    const user = userEvent.setup();
    render(<NativeCheckpointsDialog onClose={vi.fn()} />);
    expect(await screen.findByText('Change the file')).toBeVisible();
    expect(screen.getByText(label('coverage'))).toBeVisible();
    // The normal state needs no word of its own; the count and the caveat are two lines.
    expect(screen.queryByText(label('stateNeedsAttention'), { exact: false })).not.toBeInTheDocument();
    // The row's own line ends with the file/command counts, never "recorded": the
    // heading above it ("Recorded turns") is a different element. The line holds
    // several counts, so the command count is read from that line, not as a whole
    // text node of its own.
    const rowLine = screen.getByTitle('2026-10-28');
    expect(rowLine.textContent).not.toMatch(/recorded/i);
    expect(rowLine.textContent).toContain(i18n.t('checkpoints.commands', { count: 1, ns: 'chat' }));
    await reviewRestore(user);
    expect(await screen.findByText('original dirty text')).toBeVisible();
    expect(screen.getByText('current')).toBeVisible();
    expect(screen.getByText(i18n.t('checkpoints.commandCount', { count: 2, ns: 'chat' }))).toBeVisible();
    expect(screen.getByText(label('commandEffectsDetail'))).toBeVisible();
    expect(screen.getByText(label('commandUnknown'))).toBeVisible();
    expect(screen.getByText(/created.txt/)).toHaveTextContent(label('deleteFile'));
    await confirmRestore(user);
    expect(await screen.findByText(label('result.completed'))).toBeVisible();
    expect(state.send).toHaveBeenCalledWith(MessageType.RESTORE_NATIVE_CHECKPOINT,
      { sessionId: 's1', workingDir: '/workspace', previewId: 'preview' }, { timeout: 60_000 });
    expect(state.send).not.toHaveBeenCalledWith(MessageType.REWIND_CODE, expect.anything());
  });
  it('keeps the top explanation at one size and leaves child checkpoints to chats that have children', async () => {
    render(<NativeCheckpointsDialog onClose={vi.fn()} />);
    const coverage = await screen.findByText(label('coverage'));
    const history = screen.getByText(label('historyKept'));
    // Three paragraphs in three sizes read as three levels of one explanation.
    expect(coverage.className).toBe(history.className);
    expect(screen.queryByText(i18n.t('delegation.rootCheckpointScope', { ns: 'chat' }))).not.toBeInTheDocument();
  });
  it('names an unusual checkpoint state in plain words, and names nothing for the normal one', async () => {
    state.send.mockImplementation((type: string) => Promise.resolve(type === MessageType.GET_NATIVE_CHECKPOINTS
      ? { ...page, checkpoints: [{ ...page.checkpoints[0], checkpointId: 'odd', status: 'conflicted' }] }
      : preview));
    render(<NativeCheckpointsDialog onClose={vi.fn()} />);
    expect(await screen.findByText(label('stateNeedsAttention'), { exact: false })).toBeVisible();
  });
  it('names a restored file as the project does, keeping the whole path as its tooltip', async () => {
    const user = userEvent.setup();
    state.send.mockImplementation((type: string) => Promise.resolve(type === MessageType.PREVIEW_NATIVE_CHECKPOINT
      ? { ...preview, commands: [], files: [
        { path: '/workspace/sub/dirty.txt', action: 'modify', beforeText: 'a\n', afterText: 'b\n', beforeHash: 'a', afterHash: 'b', encoding: 'utf-8' },
        { path: '/workspace/latin.txt', action: 'modify', beforeText: 'a\n', afterText: 'b\n', beforeHash: 'a', afterHash: 'b', encoding: 'iso-8859-1' },
      ] }
      : Promise.resolve(page)));
    render(<NativeCheckpointsDialog onClose={vi.fn()} />);
    await reviewRestore(user);
    const relative = await screen.findByText('sub/dirty.txt', { selector: 'summary' });
    expect(relative).toHaveAttribute('title', '/workspace/sub/dirty.txt');
    // UTF-8 is the ordinary case and needs no word of its own.
    expect(relative.textContent).not.toContain('utf-8');
    const other = screen.getByText(/latin\.txt/, { selector: 'summary' });
    expect(other.textContent).toContain('iso-8859-1');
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
    await reviewRestore(user);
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
    await confirmRestore(user);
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
    expect(screen.getByRole('button', { name: label('previewThisTurn') })).toBeDisabled();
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
    await confirmRestore(user);
    view.unmount();
    await act(async () => pending.resolve({ restoreId: 'preview', status: 'completed', files: [] }));
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.CANCEL_NATIVE_CHECKPOINT_RESTORE)).toHaveLength(0);
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.RESTORE_NATIVE_CHECKPOINT)).toHaveLength(1);
  });
});

describe('undo this turn', () => {
  const undo = (key: string) => i18n.t(`undoTurn.${key}`, { ns: 'chat' });
  /** The undo's own confirmation, the same question a restore asks, in the undo's words. */
  async function confirmUndo(user: ReturnType<typeof userEvent.setup>) {
    await user.click(await screen.findByRole('button', { name: undo('button') }));
    const dialog = await screen.findByRole('dialog', { name: undo('confirmTitle') });
    await user.click(within(dialog).getByRole('button', { name: undo('button') }));
  }

  it('previews the files, asks, restores, and only then takes the conversation back', async () => {
    const user = userEvent.setup();
    const onUndone = vi.fn();
    render(<NativeCheckpointsDialog onClose={vi.fn()} messageId="user" onUndone={onUndone} />);

    expect(await screen.findByText('original dirty text')).toBeVisible();
    expect(onUndone).not.toHaveBeenCalled();
    expect(state.send).not.toHaveBeenCalledWith(MessageType.RESTORE_NATIVE_CHECKPOINT, expect.anything(), expect.anything());

    await confirmUndo(user);

    await waitFor(() => expect(onUndone).toHaveBeenCalledTimes(1));
    expect(state.send).toHaveBeenCalledWith(MessageType.RESTORE_NATIVE_CHECKPOINT,
      { sessionId: 's1', workingDir: '/workspace', previewId: 'preview' }, { timeout: 60_000 });
  });

  it.each(['partial', 'failed', 'cancelled'])('leaves the conversation alone when the restore ends %s', async (status) => {
    const user = userEvent.setup();
    const onUndone = vi.fn();
    state.send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_CHECKPOINTS) return Promise.resolve(page);
      if (type === MessageType.PREVIEW_NATIVE_CHECKPOINT) return Promise.resolve(preview);
      return Promise.resolve({ restoreId: 'preview', status, files: [] });
    });
    render(<NativeCheckpointsDialog onClose={vi.fn()} messageId="user" onUndone={onUndone} />);

    await confirmUndo(user);

    await waitFor(() => expect(state.send).toHaveBeenCalledWith(MessageType.RESTORE_NATIVE_CHECKPOINT, expect.anything(), expect.anything()));
    await act(async () => { await Promise.resolve(); });
    expect(onUndone).not.toHaveBeenCalled();
  });

  it('asks before the undo, and a No sends nothing', async () => {
    const user = userEvent.setup();
    const onUndone = vi.fn();
    render(<NativeCheckpointsDialog onClose={vi.fn()} messageId="user" onUndone={onUndone} />);

    await user.click(await screen.findByRole('button', { name: undo('button') }));
    const dialog = await screen.findByRole('dialog', { name: undo('confirmTitle') });
    await user.keyboard('{Escape}');

    await waitFor(() => expect(dialog).not.toBeInTheDocument());
    expect(onUndone).not.toHaveBeenCalled();
    expect(state.send).not.toHaveBeenCalledWith(MessageType.RESTORE_NATIVE_CHECKPOINT, expect.anything(), expect.anything());
  });

  it('goes back in the conversation alone for a turn with no checkpoint, and says so first', async () => {
    const user = userEvent.setup();
    const onUndone = vi.fn();
    render(<NativeCheckpointsDialog onClose={vi.fn()} messageId="another" onUndone={onUndone} />);

    expect((await screen.findAllByText(undo('noFiles'))).length).toBeGreaterThan(0);
    await confirmUndo(user);

    await waitFor(() => expect(onUndone).toHaveBeenCalledTimes(1));
    expect(state.send).not.toHaveBeenCalledWith(MessageType.RESTORE_NATIVE_CHECKPOINT, expect.anything(), expect.anything());
  });
});

describe('regenerate the last reply', () => {
  const regen = (key: string) => i18n.t(`regenerate.${key}`, { ns: 'chat' });

  it('previews the files, asks in its own words, restores, and then hands over to send again', async () => {
    const user = userEvent.setup();
    const onUndone = vi.fn();
    const onClose = vi.fn();
    render(<NativeCheckpointsDialog onClose={onClose} messageId="user" onUndone={onUndone} mode="regenerate" />);

    expect(await screen.findByText(regen('explains'))).toBeVisible();
    expect(await screen.findByText('original dirty text')).toBeVisible();
    await user.click(await screen.findByRole('button', { name: regen('confirmButton') }));
    const dialog = await screen.findByRole('dialog', { name: regen('confirmTitle') });
    await user.click(within(dialog).getByRole('button', { name: regen('confirmButton') }));

    await waitFor(() => expect(onUndone).toHaveBeenCalledTimes(1));
    expect(onUndone).toHaveBeenCalledWith(true);
  });

  it('lists only the turn it takes back, so the files of no other turn can be restored from here', async () => {
    const older = { ...page.checkpoints[0], checkpointId: 'older', runId: 'older', messageId: 'earlier', label: 'An earlier change' };
    state.send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_CHECKPOINTS) return Promise.resolve({ ...page, checkpoints: [older, ...page.checkpoints] });
      if (type === MessageType.PREVIEW_NATIVE_CHECKPOINT) return Promise.resolve(preview);
      return Promise.resolve({});
    });
    render(<NativeCheckpointsDialog onClose={vi.fn()} messageId="user" onUndone={vi.fn()} mode="regenerate" />);
    expect(await screen.findByText('Change the file')).toBeVisible();
    expect(screen.queryByText('An earlier change')).not.toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: label('previewThisTurn') })).toHaveLength(1);
  });

  it('does not ask when the turn left no file to put back: it hands over once and closes', async () => {
    const onUndone = vi.fn();
    const onClose = vi.fn();
    render(<NativeCheckpointsDialog onClose={onClose} messageId="another" onUndone={onUndone} mode="regenerate" />);

    await waitFor(() => expect(onUndone).toHaveBeenCalledTimes(1));
    expect(onUndone).toHaveBeenCalledWith(false);
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('button', { name: i18n.t('undoTurn.button', { ns: 'chat' }) })).not.toBeInTheDocument();
    expect(state.send).not.toHaveBeenCalledWith(MessageType.RESTORE_NATIVE_CHECKPOINT, expect.anything(), expect.anything());
  });

  it('hands over once when the preview shows nothing to write', async () => {
    const onUndone = vi.fn();
    state.send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_CHECKPOINTS) return Promise.resolve(page);
      if (type === MessageType.PREVIEW_NATIVE_CHECKPOINT) return Promise.resolve({ ...preview, files: [], conflicts: [] });
      return Promise.resolve({});
    });
    render(<NativeCheckpointsDialog onClose={vi.fn()} messageId="user" onUndone={onUndone} mode="regenerate" />);
    await waitFor(() => expect(onUndone).toHaveBeenCalledTimes(1));
    await act(async () => { await Promise.resolve(); });
    expect(onUndone).toHaveBeenCalledTimes(1);
  });
});

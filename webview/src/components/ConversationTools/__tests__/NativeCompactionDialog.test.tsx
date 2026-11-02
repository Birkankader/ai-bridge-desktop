import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { NativeCompactionDialog } from '../NativeCompactionDialog';
import { MessageType, type EngineEvent, type NativeCompactionOperation, type NativeCompactionPreview, type NativeCompactionState } from '@/shared';
import { i18n } from '@/i18n';

const state = vi.hoisted(() => ({ sessionId: 's1', send: vi.fn(), handlers: new Map<string, (message: IPCMessage) => void>() }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: state.send, subscribe: (type: string, handler: (message: IPCMessage) => void) => {
  state.handlers.set(type, handler); return () => { state.handlers.delete(type); };
} }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({ currentSessionId: state.sessionId, workingDirectory: '/workspace' }) }));
const label = (key: string) => i18n.t(`compaction.${key}`, { ns: 'chat' });
const operation: NativeCompactionOperation = { compactionId: 'preview-1', status: 'queued', sourceHeadSeq: 20, coveredThroughSeq: 8, beforeContextJsonBytes: 12000 };
const page: NativeCompactionState = { sessionId: 's1', journalSeq: 20, canCompact: true, operation: null,
  accounting: { messageCount: 6, contextJsonBytes: 12000, lastProviderUsage: null, contextLimitTokens: null } };
const preview: NativeCompactionPreview = { ...page, previewId: 'preview-1', expiresAt: '2026-10-28T12:05:00Z', coveredThroughSeq: 8, compactedTurnCount: 3, retainedTurnCount: 2 };
const completed: NativeCompactionOperation = { ...operation, status: 'completed', summary: 'Historical goals and decisions.', afterContextJsonBytes: 3000 };
function deferred<T>() { let resolve!: (value: T) => void; let reject!: (reason: Error) => void; const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; }); return { promise, resolve, reject }; }
function emit(seq: number, event: EngineEvent, sessionId = 's1') {
  act(() => state.handlers.get(MessageType.ENGINE_EVENT)?.({ type: MessageType.ENGINE_EVENT, timestamp: Date.now(), payload: {
    schemaVersion: 1, runtimeId: 'native', sessionId, runId: 'preview-1', seq, timestamp: '2026-10-28T12:00:00Z', event,
  } } as IPCMessage));
}
let current: NativeCompactionState;
beforeEach(() => {
  state.sessionId = 's1'; state.handlers.clear(); state.send.mockReset(); current = page;
  state.send.mockImplementation((type: string) => {
    if (type === MessageType.GET_NATIVE_COMPACTION) return Promise.resolve({ ...current, sessionId: state.sessionId });
    if (type === MessageType.PREVIEW_NATIVE_COMPACTION) return Promise.resolve({ ...preview, sessionId: state.sessionId });
    if (type === MessageType.COMPACT_NATIVE_CONTEXT) { current = { ...page, operation }; return Promise.resolve(operation); }
    if (type === MessageType.CANCEL_NATIVE_COMPACTION) { current = { ...current, operation: { ...operation, status: 'cancelled' } }; return Promise.resolve(current.operation); }
    throw new Error(`Unexpected request ${type}`);
  });
});
afterEach(cleanup);

async function previewAndStart() {
  const user = userEvent.setup();
  await user.click(await screen.findByRole('button', { name: label('preview') }));
  await user.click(await screen.findByRole('button', { name: label('start') }));
  return user;
}

describe('native manual context compaction', () => {
  it('labels the recorded catalogue and refuses stale accounting without discovery', async () => {
    current = { ...page, canCompact: true, accounting: { ...page.accounting, toolsetId: 'frozen-tools', toolsetSource: 'last_request', toolsetStale: true } };
    render(<NativeCompactionDialog onClose={vi.fn()} />);
    // The exact catalogue is a technical detail; the plain size is the headline.
    expect(await screen.findByText(/about 12 KB of conversation/)).toBeVisible();
    const details = document.querySelector('[data-technical-details]') as HTMLDetailsElement;
    details.open = true;
    fireEvent(details, new Event('toggle'));
    expect(await screen.findByText('Tool catalogue: frozen-tools')).toBeVisible();
    expect(screen.getByText(/Exact bytes for the last recorded request catalogue/)).toBeVisible();
    expect(screen.getByRole('alert')).toHaveTextContent('recorded tool catalogue is stale');
    expect(screen.queryByRole('button', { name: label('preview') })).not.toBeInTheDocument();
    expect(state.send.mock.calls.map(([type]) => type)).toEqual([MessageType.GET_NATIVE_COMPACTION]);
  });
  it('invalidates a preview immediately on native MCP config change without discovery', async () => {
    render(<NativeCompactionDialog onClose={vi.fn()} />);
    await userEvent.setup().click(await screen.findByRole('button', { name: label('preview') }));
    expect(await screen.findByRole('button', { name: label('start') })).toBeEnabled();
    await act(async () => state.handlers.get(MessageType.NATIVE_MCP_SERVERS_UPDATED)?.({ type: MessageType.NATIVE_MCP_SERVERS_UPDATED } as IPCMessage));
    expect(screen.queryByRole('button', { name: label('start') })).not.toBeInTheDocument();
    expect(state.send.mock.calls.some(([type]) => type === MessageType.DISCOVER_NATIVE_MCP_SERVER)).toBe(false);
  });
  it('previews locally, starts once with only the server token, and shows measured context bytes', async () => {
    render(<NativeCompactionDialog onClose={vi.fn()} />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole('button', { name: label('preview') }));
    expect(screen.getByText(/Summarize 3 older turns; retain 2 recent turns/)).toBeVisible();
    expect(screen.getByText(label('oneRequest'))).toBeVisible();
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.COMPACT_NATIVE_CONTEXT)).toHaveLength(0);
    const pending = deferred<NativeCompactionOperation>();
    state.send.mockImplementation((type: string) => type === MessageType.COMPACT_NATIVE_CONTEXT ? pending.promise : Promise.resolve(current));
    await user.dblClick(screen.getByRole('button', { name: label('start') }));
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.COMPACT_NATIVE_CONTEXT)).toHaveLength(1);
    expect(state.send).toHaveBeenCalledWith(MessageType.COMPACT_NATIVE_CONTEXT, { sessionId: 's1', workingDir: '/workspace', previewId: 'preview-1' });
    current = { ...page, journalSeq: 22, operation: completed };
    await act(async () => pending.resolve(completed));
    expect(await screen.findByText(label('status.completed'))).toBeVisible();
    await user.click(screen.getByText(label('summary')));
    expect(screen.getByText(completed.summary!)).toBeVisible();
    expect(screen.getByText(/12 KB → 2\.9 KB of conversation/)).toBeVisible();
  });
  it('cancels the precise queued operation and retains prior context', async () => {
    render(<NativeCompactionDialog onClose={vi.fn()} />);
    const user = await previewAndStart();
    expect(await screen.findByText(label('status.queued'))).toBeVisible();
    await user.click(screen.getByRole('button', { name: label('cancel') }));
    expect(state.send).toHaveBeenCalledWith(MessageType.CANCEL_NATIVE_COMPACTION, { sessionId: 's1', workingDir: '/workspace', compactionId: 'preview-1' });
    expect(await screen.findByText(label('status.cancelled'))).toBeVisible();
    expect(screen.getByText(label('priorContextKept'))).toBeVisible();
  });
  it('recovers queued/running/completed state across close, reopen and a reload', async () => {
    const first = render(<NativeCompactionDialog onClose={vi.fn()} />);
    await previewAndStart(); first.unmount();
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.CANCEL_NATIVE_COMPACTION)).toHaveLength(0);
    current = { ...page, journalSeq: 21, operation: { ...operation, status: 'running' } };
    const second = render(<NativeCompactionDialog onClose={vi.fn()} />);
    expect(await screen.findByText(label('status.running'))).toBeVisible();
    second.unmount();
    current = { ...page, journalSeq: 22, operation: completed };
    render(<NativeCompactionDialog onClose={vi.fn()} />);
    expect(await screen.findByText(label('status.completed'))).toBeVisible();
    await userEvent.setup().click(screen.getByText(label('summary')));
    expect(screen.getByText(completed.summary!)).toBeVisible();
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.COMPACT_NATIVE_CONTEXT)).toHaveLength(1);
  });
  it.each(['failed', 'cancelled', 'interrupted'] as const)('recovers %s without automatic retry', async status => {
    current = { ...page, operation: { ...operation, status, error: 'Check native recovery before continuing' } };
    render(<NativeCompactionDialog onClose={vi.fn()} />);
    expect(await screen.findByText(label(`status.${status}`))).toBeVisible();
    expect(screen.getByText(label('priorContextKept'))).toBeVisible();
    expect(screen.getByText('Check native recovery before continuing')).toBeVisible();
    expect(state.send.mock.calls.map(([type]) => type)).toEqual([MessageType.GET_NATIVE_COMPACTION]);
  });
  it('ignores an old session preview and a wrong-session state response', async () => {
    const pending = deferred<NativeCompactionPreview>();
    state.send.mockImplementation((type: string) => type === MessageType.PREVIEW_NATIVE_COMPACTION ? pending.promise : Promise.resolve(page));
    const view = render(<NativeCompactionDialog onClose={vi.fn()} />);
    await userEvent.setup().click(await screen.findByRole('button', { name: label('preview') }));
    state.sessionId = 's2'; view.rerender(<NativeCompactionDialog onClose={vi.fn()} />);
    await act(async () => pending.resolve(preview));
    expect(screen.queryByRole('button', { name: label('start') })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: label('preview') })).not.toBeInTheDocument();
    expect(screen.queryByText(/12[,.]000 bytes/)).not.toBeInTheDocument();
  });
  it('ignores wrong-operation and duplicate events; a delayed start ACK cannot overwrite completion', async () => {
    const pending = deferred<NativeCompactionOperation>();
    const original = state.send.getMockImplementation()!;
    state.send.mockImplementation((type: string, payload: unknown) => type === MessageType.COMPACT_NATIVE_CONTEXT ? pending.promise : original(type, payload));
    render(<NativeCompactionDialog onClose={vi.fn()} />);
    await previewAndStart();
    emit(21, { type: 'compaction_finished', compactionId: 'older-operation', status: 'failed', error: 'stale failure' });
    emit(22, { type: 'compaction_finished', compactionId: 'preview-1', status: 'failed', error: 'other session' }, 's2');
    expect(screen.queryByText('stale failure')).not.toBeInTheDocument();
    current = { ...page, journalSeq: 23, operation: completed };
    const committed: EngineEvent = { type: 'compaction_committed', ...completed, summary: completed.summary!, afterContextJsonBytes: 3000,
      previousCompactionId: null, sourceContextSha256: 'hash', compactedTurnCount: 3, retainedTurnCount: 2 };
    emit(23, committed); emit(23, committed);
    expect(await screen.findByText(label('status.completed'))).toBeVisible();
    await act(async () => pending.resolve(operation));
    expect(screen.getByText(label('status.completed'))).toBeVisible();
    expect(screen.queryByRole('button', { name: label('cancel') })).not.toBeInTheDocument();
    expect(screen.getAllByText(label('summary'))).toHaveLength(1);
  });
  it('invalidates a preview if a new turn arrives while the preview request is pending', async () => {
    const pending = deferred<NativeCompactionPreview>();
    state.send.mockImplementation((type: string) => type === MessageType.PREVIEW_NATIVE_COMPACTION ? pending.promise : Promise.resolve(page));
    render(<NativeCompactionDialog onClose={vi.fn()} />);
    await userEvent.setup().click(await screen.findByRole('button', { name: label('preview') }));
    emit(21, { type: 'turn_started', messageId: 'new-turn', content: 'new context' });
    await act(async () => pending.resolve(preview));
    expect(screen.queryByRole('button', { name: label('start') })).not.toBeInTheDocument();
  });
  it('shows stale/ACK errors and requires a fresh preview, without automatically making another model request', async () => {
    state.send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_COMPACTION) return Promise.resolve(page);
      if (type === MessageType.PREVIEW_NATIVE_COMPACTION) return Promise.resolve(preview);
      return Promise.resolve({ status: 'error', error: 'Preview expired; request a new preview' });
    });
    render(<NativeCompactionDialog onClose={vi.fn()} />);
    await previewAndStart();
    expect(await screen.findByRole('alert')).toHaveTextContent('Preview expired');
    await waitFor(() => expect(screen.getByRole('button', { name: label('preview') })).toBeEnabled());
    expect(screen.queryByRole('button', { name: label('start') })).not.toBeInTheDocument();
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.COMPACT_NATIVE_CONTEXT)).toHaveLength(1);
  });
  it('shows busy/no-op reasons and never invents tokens or context percentages from bytes', async () => {
    current = { ...page, canCompact: false, reason: 'A native turn is queued. Wait, then refresh.', accounting: { ...page.accounting,
      lastProviderUsage: { requestId: 'request-summary', purpose: 'compaction', model: 'custom-model', promptTokens: null, completionTokens: null, seq: 19 } } };
    render(<NativeCompactionDialog onClose={vi.fn()} />);
    expect(await screen.findByText(current.reason!)).toBeVisible();
    // A reason takes the place of the action instead of a dead button.
    expect(screen.queryByRole('button', { name: label('preview') })).not.toBeInTheDocument();
    const details = document.querySelector('[data-technical-details]') as HTMLDetailsElement;
    details.open = true;
    fireEvent(details, new Event('toggle'));
    expect(screen.getByText(label('unknownLimit'))).toBeVisible();
    expect(screen.getByText(/Last provider request · compaction · custom-model · input unknown tokens · output unknown tokens/)).toBeVisible();
    expect(screen.queryByText(/\d+%/)).not.toBeInTheDocument();
    expect(screen.queryByText(/prompt cache/)).not.toBeInTheDocument();
  });
  it('says how much of the last prompt came from the cache only when the provider reports it', async () => {
    current = { ...page, accounting: { ...page.accounting,
      lastProviderUsage: { requestId: 'request-chat', purpose: 'chat', model: 'custom-model', promptTokens: 2105, cachedPromptTokens: 2000, completionTokens: 9, seq: 19 } } };
    render(<NativeCompactionDialog onClose={vi.fn()} />);
    expect(await screen.findByText(/2000 of the input tokens came from the provider's prompt cache/)).toBeInTheDocument();
  });
});

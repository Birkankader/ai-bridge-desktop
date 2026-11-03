import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { MessageType } from '@/shared';
import { usePendingNativeQuestion } from '../usePendingNativeQuestion';
import { usePendingPermissions } from '../usePendingPermissions';

const client = vi.hoisted(() => {
  const handlers = new Map<string, Set<(message: { payload: unknown }) => void>>();
  return {
    handlers,
    request: vi.fn(),
    subscribe: (type: string, handler: (message: { payload: unknown }) => void) => {
      if (!handlers.has(type)) handlers.set(type, new Set());
      handlers.get(type)!.add(handler);
      return () => { handlers.get(type)?.delete(handler); };
    },
  };
});
vi.mock('@/api/bridge/BridgeClient', () => ({ getBridgeClient: () => client }));
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => ({ tools: {} }) }));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: 'chat', workingDirectory: '/project' }),
}));
vi.mock('../useSessionParent', () => ({ useSessionParent: () => null }));

const questions = [{ question: 'Which database?', header: 'Database', options: [{ label: 'Postgres', description: '' }, { label: 'SQLite', description: '' }], multiSelect: false }];

const envelope = (seq: number, event: Record<string, unknown>) => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 'chat', runId: 'run', seq, timestamp: '2026-11-02T00:00:00.000Z', event,
});
const asked = { type: 'permission_requested', requestId: 'r1', toolCallId: 'c1', name: 'ask_user', arguments: {}, preview: { tool: 'ask_user', questions } };

function push(type: string, payload: unknown) {
  act(() => { client.handlers.get(type)?.forEach(handler => handler({ payload })); });
}

describe('a question from the built-in agent', () => {
  beforeEach(() => {
    client.handlers.clear();
    client.request.mockReset();
    client.request.mockResolvedValue({ status: 'ok' });
  });

  it('is a question and not an approval', () => {
    const question = renderHook(() => usePendingNativeQuestion());
    const permission = renderHook(() => usePendingPermissions());
    push(MessageType.ENGINE_EVENT, envelope(1, asked));
    expect(question.result.current.pending?.toolUse.input.questions).toEqual(questions);
    expect(question.result.current.pending?.toolUse.id).toBe('c1');
    expect(permission.result.current.pending).toBeNull();
  });

  it('sends the answers with the run, and leaves when the core has them', async () => {
    const { result } = renderHook(() => usePendingNativeQuestion());
    push(MessageType.ENGINE_EVENT, envelope(1, asked));
    await act(async () => { await result.current.answer({ 'Which database?': 'SQLite' }); });
    expect(client.request).toHaveBeenCalledWith(MessageType.TOOL_RESPONSE, {
      sessionId: 'chat', runId: 'run', controlRequestId: 'r1', toolUseId: 'c1', approved: true,
      answers: { 'Which database?': 'SQLite' },
    });
    expect(result.current.pending).toBeNull();
  });

  it('stays with the reason when the answer does not reach the core', async () => {
    client.request.mockResolvedValue({ status: 'error', error: 'The request is stale' });
    const { result } = renderHook(() => usePendingNativeQuestion());
    push(MessageType.ENGINE_EVENT, envelope(1, asked));
    await act(async () => { await result.current.answer({ 'Which database?': 'SQLite' }); });
    expect(result.current.pending?.error).toBe('The request is stale');
  });

  it('declines without answers', async () => {
    const { result } = renderHook(() => usePendingNativeQuestion());
    push(MessageType.ENGINE_EVENT, envelope(1, asked));
    await act(async () => { await result.current.decline(); });
    expect(client.request).toHaveBeenCalledWith(MessageType.TOOL_RESPONSE, {
      sessionId: 'chat', runId: 'run', controlRequestId: 'r1', toolUseId: 'c1', approved: false,
    });
  });

  it('comes back after a reload only while its run is active', () => {
    const { result } = renderHook(() => usePendingNativeQuestion());
    const load = (active: boolean, events: unknown[]) => push(MessageType.SESSION_LOADED, {
      sessionId: 'chat', runtimeId: 'native', nativeRunActive: active, engineEvents: events,
    });
    load(true, [envelope(1, asked)]);
    expect(result.current.pending?.controlRequestId).toBe('r1');
    load(false, [envelope(1, asked)]);
    expect(result.current.pending).toBeNull();
    load(true, [envelope(1, asked), envelope(2, { type: 'permission_resolved', requestId: 'r1', toolCallId: 'c1', approved: true })]);
    expect(result.current.pending).toBeNull();
  });
});

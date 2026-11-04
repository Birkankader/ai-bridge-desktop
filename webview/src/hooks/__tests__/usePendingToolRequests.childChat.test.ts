import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { MessageType, type SessionParent } from '@/shared';
import { usePendingToolRequests } from '../usePendingToolRequests';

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
const parent = vi.hoisted(() => ({ value: null as SessionParent | null }));
vi.mock('@/api/bridge/BridgeClient', () => ({ getBridgeClient: () => client }));
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => ({ tools: {} }) }));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: 'child', workingDirectory: '/project' }),
}));
vi.mock('../useSessionParent', () => ({ useSessionParent: () => parent.value }));

const acceptAll = () => true;

function requestPermission() {
  act(() => {
    client.handlers.get(MessageType.ENGINE_EVENT)?.forEach(handler => handler({ payload: {
      schemaVersion: 1, runtimeId: 'native', sessionId: 'child', runId: 'child-run', seq: 1, timestamp: '2026-11-01T00:00:00.000Z',
      event: { type: 'permission_requested', requestId: 'r1', toolCallId: 'c1', name: 'write_file', arguments: {}, preview: {} },
    } }));
  });
}

describe('an approval in a child chat', () => {
  beforeEach(() => {
    client.request.mockReset();
    client.request.mockResolvedValue({ status: 'ok' });
  });

  it('is answered through the parent task, and session means this task', async () => {
    parent.value = {
      rootSessionId: 'root', rootRunId: 'root-run', taskId: 'task', childSessionId: 'child', childRunId: 'child-run', title: 'Develop', status: 'waiting_permission',
    };
    const { result } = renderHook(() => usePendingToolRequests(acceptAll));
    requestPermission();
    await act(async () => { await result.current.approveForSession('r1'); });
    expect(client.request).toHaveBeenCalledWith(MessageType.ANSWER_NATIVE_TASK_PERMISSION, {
      workingDir: '/project', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'task', childSessionId: 'child', childRunId: 'child-run',
      requestId: 'r1', toolCallId: 'c1', approved: true, session: true,
    });
    expect(result.current.pending).toBeNull();
  });

  // E4: the reason typed on a child's card never reached the child's model.
  it('carries the reason typed when it is declined', async () => {
    parent.value = {
      rootSessionId: 'root', rootRunId: 'root-run', taskId: 'task', childSessionId: 'child', childRunId: 'child-run', title: 'Develop', status: 'waiting_permission',
    };
    const { result } = renderHook(() => usePendingToolRequests(acceptAll));
    requestPermission();
    await act(async () => { await result.current.deny('r1', 'Use the staging folder'); });
    expect(client.request).toHaveBeenCalledWith(MessageType.ANSWER_NATIVE_TASK_PERMISSION, expect.objectContaining({
      requestId: 'r1', approved: false, reason: 'Use the staging folder',
    }));
  });

  it('stays an ordinary answer in any other chat', async () => {
    parent.value = null;
    const { result } = renderHook(() => usePendingToolRequests(acceptAll));
    requestPermission();
    await act(async () => { await result.current.approve('r1'); });
    expect(client.request).toHaveBeenCalledWith(MessageType.TOOL_RESPONSE, expect.objectContaining({ runId: 'child-run', controlRequestId: 'r1', approved: true }));
  });
});

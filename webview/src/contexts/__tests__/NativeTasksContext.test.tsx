import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { NativeTasksProvider, useNativeTasks } from '../NativeTasksContext';
import { MessageType, type EngineEventEnvelope, type NativeTaskGroup } from '@/shared';
import { nativeEnvelope, nativeGroup, nativeTask, nativeUsage } from '@/__tests__/nativeDelegationFixtures';

const state = vi.hoisted(() => ({ session: 'root', harness: 'native', connected: true, send: vi.fn(),
  listeners: new Map<string, Set<(message: { payload: unknown }) => void>>() }));
const subscribe = (type: string, callback: (message: { payload: unknown }) => void) => {
  const listeners = state.listeners.get(type) ?? new Set(); state.listeners.set(type, listeners); listeners.add(callback);
  return () => { listeners.delete(callback); };
};
vi.mock('../BridgeContext', () => ({ useBridgeContext: () => ({ send: state.send, subscribe, isConnected: state.connected }) }));
vi.mock('../SessionContext', () => ({ useSessionContext: () => ({ currentSessionId: state.session, currentSession: { harness: state.harness }, currentSessionHarness: state.harness, workingDirectory: '/workspace' }) }));
vi.mock('../SettingsContext', () => ({ useSettings: () => ({ settings: {} }) }));
const wrapper = ({ children }: { children: React.ReactNode }) => <NativeTasksProvider>{children}</NativeTasksProvider>;
const flush = async () => { await act(async () => {}); };
const emit = (envelope: EngineEventEnvelope) => act(() => { for (const listener of state.listeners.get(MessageType.ENGINE_EVENT) ?? []) listener({ payload: envelope }); });

beforeEach(() => {
  vi.clearAllMocks(); state.listeners.clear(); state.session = 'root'; state.harness = 'native'; state.connected = true;
  state.send.mockResolvedValue({ group: nativeGroup() });
});
describe('root native task observation and authority', () => {
  it('restores live requests from GET with exact root scope and keeps multiple child permissions distinct', async () => {
    state.send.mockResolvedValue({ group: nativeGroup({ tasks: [nativeTask(), nativeTask({ taskId: 'second', childSessionId: 'child-2', childRunId: 'run-2', pendingPermission: { requestId: 'permission-2', toolCallId: 'tool-2', name: 'run_command', arguments: { command: 'echo two' }, preview: { shell: 'powershell', cwd: '/workspace', command: 'echo two' } } })] }) });
    const { result } = renderHook(useNativeTasks, { wrapper }); await flush();
    expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TASKS, { workingDir: '/workspace', rootSessionId: 'root' });
    expect(result.current?.pending.map(task => task.pendingPermission?.requestId)).toEqual(['permission-1', 'permission-2']);
    expect(result.current?.runningCount).toBe(2);
  });
  it('sends exact child/run/request/tool identities and an actual boolean decision', async () => {
    const { result } = renderHook(useNativeTasks, { wrapper }); await flush();
    await act(async () => { await result.current!.answer(result.current!.pending[0], false); });
    expect(state.send).toHaveBeenCalledWith(MessageType.ANSWER_NATIVE_TASK_PERMISSION, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'child-task-1', childSessionId: 'child-session-1', childRunId: 'child-run-1', requestId: 'permission-1', toolCallId: 'write-1', approved: false });
    expect(result.current?.pending).toEqual([]); // an equal-revision stale GET cannot reinsert the request
    await expect(result.current!.answer(nativeTask(), true)).rejects.toThrow('no longer active');
  });
  it('cancels a selected child through native IPC without sending a chat prompt or root TOOL_RESPONSE', async () => {
    const { result } = renderHook(useNativeTasks, { wrapper }); await flush();
    await act(async () => { await result.current!.cancel(nativeTask()); });
    expect(state.send).toHaveBeenCalledWith(MessageType.CANCEL_NATIVE_TASK, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'root-run', taskId: 'child-task-1' });
    expect(state.send.mock.calls.some(([type]) => type === MessageType.SEND_MESSAGE || type === MessageType.TOOL_RESPONSE)).toBe(false);
  });
  it('does not let an older GET or task push resurrect a terminal child', async () => {
    const replies: Array<(reply: { group: NativeTaskGroup }) => void> = [];
    state.send.mockImplementation(() => new Promise(resolve => replies.push(resolve)));
    const { result } = renderHook(useNativeTasks, { wrapper });
    emit(nativeEnvelope(6, { type: 'delegation_started', group: nativeGroup({ revision: 6 }) }));
    emit(nativeEnvelope(8, { type: 'delegation_task_updated', task: nativeTask({ status: 'cancelled', pendingPermission: undefined }) }));
    await act(async () => replies.forEach(reply => reply({ group: nativeGroup() })));
    emit(nativeEnvelope(7, { type: 'delegation_task_updated', task: nativeTask() }));
    expect(result.current?.group?.tasks[0].status).toBe('cancelled');
    expect(result.current?.pending).toEqual([]);
  });
  it('uses owned group revisions for final-before-child waiting, aggregate usage and capacity resumption', async () => {
    const { result } = renderHook(useNativeTasks, { wrapper }); await flush();
    emit(nativeEnvelope(10, { type: 'delegation_group_updated', group: nativeGroup({ revision: 10, status: 'waiting', consumed: { children: 1, childRequests: 7, childToolCalls: 9, childContextJsonBytes: 9999 } }) }));
    expect(result.current?.group).toMatchObject({ status: 'waiting', revision: 10, consumed: { childRequests: 7, childToolCalls: 9 } });
    emit(nativeEnvelope(9, { type: 'delegation_group_updated', group: nativeGroup({ revision: 9, status: 'running' }) }));
    expect(result.current?.group?.status).toBe('waiting');
    emit(nativeEnvelope(11, { type: 'delegation_group_updated', group: nativeGroup({ revision: 11, status: 'running' }) }));
    await flush();
    expect(result.current?.group?.status).toBe('running');
  });
  it('keeps a newer root-run group when an older run snapshot finishes last', async () => {
    let reply!: (value: { group: NativeTaskGroup }) => void;
    state.send.mockImplementation(() => new Promise(resolve => { reply = resolve; }));
    const { result } = renderHook(useNativeTasks, { wrapper });
    emit(nativeEnvelope(10, { type: 'turn_started', messageId: 'u', content: 'new run' }, 'new-run'));
    const nextGroup = nativeGroup({ rootRunId: 'new-run', revision: 12, tasks: [nativeTask({ rootRunId: 'new-run' })] });
    emit(nativeEnvelope(12, { type: 'delegation_started', group: nextGroup }, 'new-run'));
    await act(async () => reply({ group: nativeGroup() }));
    expect(result.current?.group?.rootRunId).toBe('new-run');
    expect(result.current?.group?.revision).toBe(12);
  });
  it('rejects stale run replies and late previous-root data after a session switch', async () => {
    let reply!: (value: { group: NativeTaskGroup }) => void;
    state.send.mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
    const { result, rerender } = renderHook(useNativeTasks, { wrapper });
    emit(nativeEnvelope(10, { type: 'turn_started', messageId: 'new-user', content: 'new run' }, 'new-run'));
    await act(async () => reply({ group: nativeGroup() }));
    // The most recent historical group stays inspectable, but is not live authority for a new turn.
    expect(result.current?.group?.rootRunId).toBe('root-run'); expect(result.current?.pending).toEqual([]);
    state.session = 'other'; rerender(); await flush();
    emit(nativeEnvelope(20, { type: 'delegation_finished', group: nativeGroup({ revision: 20 }) }));
    expect(result.current?.group).toBeNull();
  });
  it('does not answer historical journal requests after restart or expose stale approvals during reconnect', async () => {
    const { result, rerender } = renderHook(useNativeTasks, { wrapper }); await flush();
    expect(result.current?.pending).toHaveLength(1);
    state.connected = false; rerender(); expect(result.current?.pending).toEqual([]);
    let reply!: (value: { group: NativeTaskGroup }) => void;
    state.send.mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
    state.connected = true; rerender(); expect(result.current?.pending).toEqual([]);
    await act(async () => reply({ group: nativeGroup({ status: 'interrupted', tasks: [nativeTask({ status: 'interrupted', pendingPermission: undefined })] }) }));
    expect(result.current?.pending).toEqual([]);
    expect(result.current?.group?.tasks[0].status).toBe('interrupted');
  });
  it('does not interpret historical SESSION_LOADED child permission records as live authority', async () => {
    state.send.mockResolvedValue({ group: nativeGroup({ tasks: [nativeTask({ status: 'interrupted', pendingPermission: undefined })] }) });
    const { result } = renderHook(useNativeTasks, { wrapper }); await flush();
    act(() => { for (const listener of state.listeners.get(MessageType.SESSION_LOADED) ?? []) listener({ payload: { sessionId: 'root', engineEvents: [nativeEnvelope(1, { type: 'permission_requested', ...nativeTask().pendingPermission! })] } }); });
    await flush(); expect(result.current?.pending).toEqual([]);
  });
  it('clears a stale group when the authoritative reconnect snapshot is empty', async () => {
    const { result, rerender } = renderHook(useNativeTasks, { wrapper }); await flush();
    state.connected = false; rerender(); state.send.mockResolvedValue({ group: null }); state.connected = true; rerender(); await flush();
    expect(result.current?.group).toBeNull(); expect(result.current?.pending).toEqual([]);
  });
  it('removes a stopping child request immediately and refuses an old approval while cleanup finishes', async () => {
    const { result } = renderHook(useNativeTasks, { wrapper }); await flush();
    const old = result.current!.pending[0];
    emit(nativeEnvelope(8, { type: 'delegation_task_updated', task: nativeTask({ status: 'stopping' }) }));
    await flush();
    expect(result.current?.pending).toEqual([]);
    await expect(result.current!.answer(old, true)).rejects.toThrow('no longer active');
    expect(state.send.mock.calls.some(([type]) => type === MessageType.ANSWER_NATIVE_TASK_PERMISSION)).toBe(false);
  });
  it('shows a task\'s usage from its own record and asks again for the group\'s usage', async () => {
    const { result } = renderHook(useNativeTasks, { wrapper }); await flush();
    const asked = () => state.send.mock.calls.filter(([type]) => type === MessageType.GET_NATIVE_TASKS).length;
    const before = asked();
    // A child's request writes only its task's record; the task board shows it at once.
    const usage = { requests: 5, knownPromptTokens: 900, knownCompletionTokens: 90, unknownPromptRequests: 0, unknownCompletionRequests: 0 };
    state.send.mockResolvedValue({ group: nativeGroup({ revision: 8, tasks: [nativeTask({ status: 'running', pendingPermission: undefined, usage, consumed: { requests: 5, toolCalls: 4, contextJsonBytes: 5000 } })],
      consumed: { children: 1, childRequests: 5, childToolCalls: 4, childContextJsonBytes: 5000 }, childUsage: usage }) });
    emit(nativeEnvelope(8, { type: 'delegation_task_updated', task: nativeTask({ status: 'running', pendingPermission: undefined, usage, consumed: { requests: 5, toolCalls: 4, contextJsonBytes: 5000 } }) }));
    expect(result.current?.group?.tasks[0].usage).toEqual(usage);
    await flush();
    // The group's totals come from the live snapshot it asked for.
    expect(asked()).toBe(before + 1);
    expect(result.current?.group).toMatchObject({ revision: 8, consumed: { childRequests: 5, childToolCalls: 4 }, childUsage: usage });
    // A parent's own request changes the parent's usage, which no record of the journal carries.
    const parentUsage = { ...nativeUsage, requests: 3, knownPromptTokens: 300 };
    state.send.mockResolvedValue({ group: nativeGroup({ revision: 8, tasks: [nativeTask({ status: 'running', pendingPermission: undefined, usage })], parentUsage }) });
    emit(nativeEnvelope(9, { type: 'provider_request', requestId: 'parent-3', purpose: 'chat', model: 'configured-model', messageCount: 4, contextJsonBytes: 100 }));
    await flush();
    expect(asked()).toBe(before + 2);
    expect(result.current?.group?.parentUsage).toEqual(parentUsage);
    emit(nativeEnvelope(10, { type: 'usage', requestId: 'parent-3', usage: { prompt_tokens: 300 } }));
    await flush();
    expect(asked()).toBe(before + 3);
    // Another run's requests say nothing about this group.
    emit(nativeEnvelope(11, { type: 'usage', requestId: 'other', usage: {} }, 'other-run'));
    await flush();
    expect(asked()).toBe(before + 3);
  });
  it('leaves external adapters on their existing task protocol', async () => {
    state.harness = 'claude'; const { result } = renderHook(useNativeTasks, { wrapper }); await flush();
    expect(state.send).not.toHaveBeenCalled(); expect(result.current?.isNative).toBe(false);
  });
});

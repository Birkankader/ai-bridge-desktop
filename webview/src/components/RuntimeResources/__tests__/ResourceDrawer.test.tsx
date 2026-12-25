import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import ResourceDrawer from '../ResourceDrawer';
import { MessageType, type RuntimeResources } from '@/shared';
import { PANEL_VISIBILITY_EVENT } from '@/pages/ChatPage/performance/usePageActivity';
import { chooseValue } from '@/components/Select/__tests__/choose';

const mocks = vi.hoisted(() => ({ send: vi.fn(), navigateToSession: vi.fn(), subscribe: vi.fn(() => () => {}) }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ ...mocks, isConnected: true }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({ navigateToSession: mocks.navigateToSession }) }));
vi.mock('../labels', () => ({ useRuntimeLabels: () => ({
  title: 'Running chats & resources', close: 'Close', backend: 'Backend', cli: 'Claude processes', cpu: 'CPU', memory: 'Memory',
  limit: 'Chats working at once', limitHint: 'Limit hint', active: 'Active', queued: 'Queued', running: 'Running', starting: 'Starting', stopping: 'Stopping',
  waiting: 'Waiting for subtasks; not counted in the limit', resuming: 'Waiting for capacity to resume',
  cancel: 'Cancel', stop: 'Stop', empty: 'No tasks', noCli: 'No processes', sampling: 'Sampling help', local: 'Local measurement', updated: 'Updated', loading: 'Loading',
  process: 'Process', disconnected: 'Connection unavailable', connectedViews: 'Connected chat views',
}) }));

const snapshot: RuntimeResources = {
  sampledAt: 1_000, limit: 2, tasks: [], cli: [], connectedViews: 3,
  backend: { pid: 10, cpuPercent: null, rssBytes: 64 * 1024 ** 2, processCount: 1 },
};

describe('ResourceDrawer', () => {
  beforeEach(() => {
    vi.useFakeTimers(); vi.clearAllMocks(); mocks.send.mockResolvedValue(snapshot);
    vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
    (window as Window & { __AI_BRIDGE_PANEL_VISIBLE__?: boolean }).__AI_BRIDGE_PANEL_VISIBLE__ = true;
  });
  afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); });
  const flush = async () => { await act(async () => { await vi.advanceTimersByTimeAsync(0); }); };

  it('samples only while mounted and visible and stops on close', async () => {
    const view = render(<ResourceDrawer onClose={vi.fn()} />);
    await flush();
    expect(mocks.send).toHaveBeenCalledTimes(1);
    expect(screen.getByText('64 MB')).toBeTruthy();
    expect(screen.getByText('—')).toBeTruthy();
    await act(async () => { await vi.advanceTimersByTimeAsync(2000); });
    expect(mocks.send).toHaveBeenCalledTimes(2);
    vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    fireEvent(document, new Event('visibilitychange'));
    await act(async () => { await vi.advanceTimersByTimeAsync(10_000); });
    expect(mocks.send).toHaveBeenCalledTimes(2);
    view.unmount();
    await act(async () => { await vi.advanceTimersByTimeAsync(10_000); });
    expect(mocks.send).toHaveBeenCalledTimes(2);
  });

  it('pauses native-hidden JCEF panels even when the document stays visible and resumes on showing', async () => {
    const unsubscribe = vi.fn();
    mocks.subscribe.mockReturnValue(unsubscribe);
    const view = render(<ResourceDrawer onClose={vi.fn()} />); await flush();
    expect(mocks.send).toHaveBeenCalledTimes(1);
    expect(screen.getByText('Connected chat views').textContent).toBe('Connected chat views 3');
    (window as Window & { __AI_BRIDGE_PANEL_VISIBLE__?: boolean }).__AI_BRIDGE_PANEL_VISIBLE__ = false;
    fireEvent(window, new Event(PANEL_VISIBILITY_EVENT));
    expect(document.hidden).toBe(false);
    expect(unsubscribe).toHaveBeenCalledOnce();
    await act(async () => { await vi.advanceTimersByTimeAsync(10_000); });
    expect(mocks.send).toHaveBeenCalledTimes(1);
    (window as Window & { __AI_BRIDGE_PANEL_VISIBLE__?: boolean }).__AI_BRIDGE_PANEL_VISIBLE__ = true;
    fireEvent(window, new Event(PANEL_VISIBILITY_EVENT)); await flush();
    expect(mocks.send).toHaveBeenCalledTimes(2);
    await act(async () => { await vi.advanceTimersByTimeAsync(2000); });
    expect(mocks.send).toHaveBeenCalledTimes(3);
    view.unmount();
  });

  it('saves the concurrency setting and cancels an actual queued task id', async () => {
    mocks.send.mockResolvedValue({ ...snapshot, tasks: [{ id: 'q1', sessionId: 'session', workingDir: '/project', state: 'queued', createdAt: 0 }] });
    render(<ResourceDrawer onClose={vi.fn()} />); await flush();
    chooseValue(screen.getByLabelText('Chats working at once'), '1'); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.SET_TASK_CONCURRENCY, { limit: 1 });
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.CANCEL_QUEUED_TASK, { taskId: 'q1' });
  });

  it('closes with Escape and traps focus inside the drawer', async () => {
    const close = vi.fn();
    render(<ResourceDrawer onClose={close} />); await flush();
    expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Close' }));
    fireEvent.keyDown(window, { key: 'Escape' }); expect(close).toHaveBeenCalledOnce();
  });

  it('closes the open list of the select with Escape, and the drawer only with the next one', async () => {
    const close = vi.fn();
    render(<ResourceDrawer onClose={close} />); await flush();
    const limit = screen.getByLabelText('Chats working at once');
    fireEvent.click(limit);
    expect(limit).toHaveAttribute('aria-expanded', 'true');
    fireEvent.keyDown(limit, { key: 'Escape' });
    expect(limit).toHaveAttribute('aria-expanded', 'false');
    expect(limit).toHaveFocus();
    expect(close).not.toHaveBeenCalled();
    fireEvent.keyDown(limit, { key: 'Escape' });
    expect(close).toHaveBeenCalledOnce();
  });

  it('says which chat a stop button belongs to', async () => {
    mocks.send.mockResolvedValue({ ...snapshot, tasks: [
      { id: 'r1', sessionId: 'one', workingDir: '/acme-web', state: 'running', createdAt: 0 },
      { id: 'r2', sessionId: 'two', workingDir: '/acme-api', state: 'running', createdAt: 1 },
    ] });
    render(<ResourceDrawer onClose={vi.fn()} />); await flush();
    expect(screen.getAllByRole('button', { name: 'Stop' }).map(button => document.getElementById(button.getAttribute('aria-describedby')!)?.textContent)).toEqual(['acme-web', 'acme-api']);
  });

  it('says what runs and what waits before the figures of the processes', async () => {
    mocks.send.mockResolvedValue({ ...snapshot, tasks: [{ id: 'q1', sessionId: 'session', workingDir: '/project', state: 'queued', createdAt: 0 }] });
    render(<ResourceDrawer onClose={vi.fn()} />); await flush();
    const list = screen.getByRole('heading', { level: 3, name: /Active 0.*Queued 1/ });
    const waiting = screen.getByText('project');
    const figures = screen.getByText('Local measurement');
    expect(list.compareDocumentPosition(waiting) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(waiting.compareDocumentPosition(figures) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('counts occupied slots, groups native children under their waiting root and opens that parent', async () => {
    const native = { runtimeId: 'native' as const, rootSessionId: 'root', rootRunId: 'run' };
    mocks.send.mockResolvedValue({ ...snapshot, tasks: [
      { id: 'child-slot', sessionId: 'child', workingDir: '/workspace', state: 'running', createdAt: 1, slotHeld: true, native: { ...native, nativeTaskId: 'durable-child', pendingPermissionCount: 1 } },
      { id: 'root-slot', sessionId: 'root', workingDir: '/workspace', state: 'waiting', createdAt: 0, slotHeld: false, native },
    ] });
    const close = vi.fn(); render(<ResourceDrawer onClose={close} />); await flush();
    expect(screen.getByRole('heading', { level: 3, name: /Active 1.*Queued 0/ })).toBeVisible();
    const parent = screen.getByText('Built-in agent'); const child = screen.getByText('Subtask of chat root');
    expect(screen.getByText(/Waiting for subtasks; not counted in the limit/)).toBeVisible();
    expect(parent.compareDocumentPosition(child) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(screen.getByText('Review subtask requests (1)')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Open the chat' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: "Open the lead agent's chat" }));
    expect(mocks.navigateToSession).toHaveBeenCalledWith('root', '/workspace'); expect(close).toHaveBeenCalledOnce();
  });

  it('cancels a queued native child by its durable identity and stops a parked root by its limiter identity', async () => {
    const native = { runtimeId: 'native' as const, rootSessionId: 'root', rootRunId: 'run' };
    mocks.send.mockResolvedValue({ ...snapshot, tasks: [
      { id: 'root-slot', sessionId: 'root', workingDir: '/workspace', state: 'waiting', createdAt: 0, slotHeld: false, native },
      { id: 'child-slot', sessionId: 'child', workingDir: '/workspace', state: 'queued', createdAt: 1, slotHeld: false, native: { ...native, nativeTaskId: 'durable-child' } },
    ] });
    render(<ResourceDrawer onClose={vi.fn()} />); await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.CANCEL_NATIVE_TASK, { workingDir: '/workspace', rootSessionId: 'root', rootRunId: 'run', taskId: 'durable-child' });
    fireEvent.click(screen.getByRole('button', { name: 'Stop' })); await flush();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.STOP_RUNTIME_TASK, { taskId: 'root-slot' });
    expect(mocks.send).not.toHaveBeenCalledWith(MessageType.CANCEL_QUEUED_TASK, { taskId: 'child-slot' });
  });
});

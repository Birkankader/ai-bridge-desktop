import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

const stop = vi.fn();
const cancelAllRunning = vi.fn();
let stream = { isStreaming: false, isBusy: false };
let native: { isNative: boolean; runningCount: number; group: object } | null = null;
let runtimeTask: { state: string } | null = null;
vi.mock('@/contexts/NativeTasksContext', () => ({ useNativeTasks: () => native }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ isConnected: true }) }));
vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({ ...stream, runtimeTask, apiRecoveryStatus: null, stop }),
}));
const openPanel = vi.fn();
const setBoardOpen = vi.fn();
vi.mock('@/contexts/WorkflowStateContext', () => ({ useWorkflowStateOrNull: () => ({ openPanel }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContextOrNull: () => ({ currentSessionId: 'chat-1' }) }));
vi.mock('../taskBoard/boardState', () => ({ setBoardOpen: (...args: unknown[]) => setBoardOpen(...args) }));
vi.mock('@/hooks/useBackgroundTaskActions', () => ({
  useBackgroundTaskActions: () => ({ runningCount: 2, cancelAllRunning }),
}));

import { ChatActivityStatus } from '../ChatActivityStatus';
import { OPEN_SETTINGS_EVENT, type OpenSettingsDetail } from '@/utils/openSettingsAt';
import { Route } from '@/router/routes';

beforeEach(() => {
  stop.mockReset();
  cancelAllRunning.mockReset();
  openPanel.mockReset();
  setBoardOpen.mockReset();
  stream = { isStreaming: false, isBusy: false };
  native = null;
  runtimeTask = null;
});

describe('ChatActivityStatus way to the running tasks', () => {
  it('opens the task board of a chat on the built-in agent, where the other panel draws nothing', () => {
    native = { isNative: true, runningCount: 2, group: {} };
    render(<ChatActivityStatus waitingPermission={false} />);
    // Named as the board is: subtasks, never background tasks.
    expect(screen.getByRole('status')).toHaveTextContent('The response ended; subtasks are still running');
    fireEvent.click(screen.getByRole('button', { name: '2 subtasks' }));
    expect(setBoardOpen).toHaveBeenCalledWith(true, 'chat-1');
    expect(openPanel).not.toHaveBeenCalled();
  });

  it('opens the Background tasks panel of a chat on another agent', () => {
    render(<ChatActivityStatus waitingPermission={false} />);
    fireEvent.click(screen.getByRole('button', { name: '2 background tasks' }));
    expect(openPanel).toHaveBeenCalledTimes(1);
    expect(setBoardOpen).not.toHaveBeenCalled();
  });
});

describe('ChatActivityStatus of a turn that waits for a free place', () => {
  it.each(['queued', 'resuming'])('leads to the limit while the turn is %s', (state) => {
    runtimeTask = { state };
    const opened: OpenSettingsDetail[] = [];
    const listen = (event: Event) => { opened.push((event as CustomEvent<OpenSettingsDetail>).detail); };
    window.addEventListener(OPEN_SETTINGS_EVENT, listen);
    render(<ChatActivityStatus waitingPermission={false} />);
    fireEvent.click(screen.getByRole('button', { name: 'Change the limit' }));
    window.removeEventListener(OPEN_SETTINGS_EVENT, listen);
    expect(opened).toEqual([{ route: Route.SETTINGS_CHAT, settingId: 'concurrent-chats' }]);
  });

  it('does not offer the limit where it holds nothing back', () => {
    stream = { isStreaming: true, isBusy: true };
    render(<ChatActivityStatus waitingPermission={false} />);
    expect(screen.queryByRole('button', { name: 'Change the limit' })).toBeNull();
  });
});

describe('ChatActivityStatus stop confirmation', () => {
  it('asks only about background tasks when no reply is running', async () => {
    render(<ChatActivityStatus waitingPermission={false} />);
    fireEvent.click(screen.getByRole('button', { name: 'Stop background tasks' }));

    const dialog = await screen.findByRole('dialog');
    expect(dialog.textContent).toContain('Request cancellation of 2 background tasks');
    expect(dialog.textContent).not.toContain('current response');

    fireEvent.click(within(dialog).getByRole('button', { name: 'Stop background tasks' }));
    await waitFor(() => expect(cancelAllRunning).toHaveBeenCalledTimes(1));
    expect(stop).not.toHaveBeenCalled();
  });

  it('names the response too while one is running', async () => {
    stream = { isStreaming: true, isBusy: true };
    render(<ChatActivityStatus waitingPermission={false} />);
    fireEvent.click(screen.getByRole('button', { name: 'Stop response and background tasks' }));

    const dialog = await screen.findByRole('dialog');
    expect(dialog.textContent).toContain('Stop the current response and request cancellation of 2 background tasks');

    fireEvent.click(within(dialog).getByRole('button', { name: 'Stop response and background tasks' }));
    await waitFor(() => expect(cancelAllRunning).toHaveBeenCalledTimes(1));
    expect(stop).toHaveBeenCalledTimes(1);
  });
  it('routes native Stop to the root tree and never sends legacy background cancellation', async () => {
    native = { isNative: true, runningCount: 2, group: {} };
    render(<ChatActivityStatus waitingPermission={false} />);
    fireEvent.click(screen.getByRole('button', { name: 'Stop response and all subtasks' }));

    const dialog = await screen.findByRole('dialog');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Stop response and all subtasks' }));
    await waitFor(() => expect(stop).toHaveBeenCalledOnce());
    expect(cancelAllRunning).not.toHaveBeenCalled();
    expect(screen.queryByRole('button', { name: 'Stop response and background tasks' })).not.toBeInTheDocument();
  });

  it('leaves the reply\'s own Stop to the composer', () => {
    stream = { isStreaming: true, isBusy: true };
    native = { isNative: true, runningCount: 2, group: {} };
    const { unmount } = render(<ChatActivityStatus waitingPermission={false} />);
    expect(screen.queryAllByRole('button', { name: /stop/i })).toHaveLength(0);
    expect(screen.getByRole('button', { name: '2 subtasks' })).toBeInTheDocument();
    unmount();

    native = { isNative: true, runningCount: 0, group: {} };
    render(<ChatActivityStatus waitingPermission={false} />);
    expect(screen.queryAllByRole('button')).toHaveLength(0);
  });
});

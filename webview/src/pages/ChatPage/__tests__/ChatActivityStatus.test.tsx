import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

const stop = vi.fn();
const cancelAllRunning = vi.fn();
let stream = { isStreaming: false, isBusy: false };
let native: { isNative: boolean; runningCount: number; group: object } | null = null;
vi.mock('@/contexts/NativeTasksContext', () => ({ useNativeTasks: () => native }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ isConnected: true }) }));
vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({ ...stream, runtimeTask: null, apiRecoveryStatus: null, stop }),
}));
vi.mock('@/contexts/WorkflowStateContext', () => ({ useWorkflowState: () => ({ openPanel: vi.fn() }) }));
vi.mock('@/hooks/useBackgroundTaskActions', () => ({
  useBackgroundTaskActions: () => ({ runningCount: 2, cancelAllRunning }),
}));

import { ChatActivityStatus } from '../ChatActivityStatus';

beforeEach(() => {
  stop.mockReset();
  cancelAllRunning.mockReset();
  stream = { isStreaming: false, isBusy: false };
  native = null;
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
    fireEvent.click(screen.getByRole('button', { name: 'Stop response and all children' }));

    const dialog = await screen.findByRole('dialog');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Stop response and all children' }));
    await waitFor(() => expect(stop).toHaveBeenCalledOnce());
    expect(cancelAllRunning).not.toHaveBeenCalled();
    expect(screen.queryByRole('button', { name: 'Stop response and background tasks' })).not.toBeInTheDocument();
  });

  it('leaves the reply\'s own Stop to the composer', () => {
    stream = { isStreaming: true, isBusy: true };
    native = { isNative: true, runningCount: 2, group: {} };
    const { unmount } = render(<ChatActivityStatus waitingPermission={false} />);
    expect(screen.queryAllByRole('button', { name: /stop/i })).toHaveLength(0);
    expect(screen.getByRole('button', { name: /2 background/i })).toBeInTheDocument();
    unmount();

    native = { isNative: true, runningCount: 0, group: {} };
    render(<ChatActivityStatus waitingPermission={false} />);
    expect(screen.queryAllByRole('button')).toHaveLength(0);
  });
});

import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

const bridge = vi.hoisted(() => ({
  send: vi.fn(),
  subscribe: vi.fn(() => () => undefined),
}));

vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: 'chat-1' }),
}));

import { NativeProcessesBar } from '../NativeProcessesBar';
import { MessageType } from '@/shared';

function process(running = true) {
  return {
    processId: 'p1',
    command: 'npm test --watch',
    cwd: '/project',
    shell: '/bin/sh',
    startedAt: '2026-10-31T10:00:00.000Z',
    running,
    stopped: !running,
    exitCode: null,
    bytes: 12,
    outputCap: 8 * 1024 * 1024,
  };
}

describe('the background process indicator', () => {
  beforeEach(() => {
    bridge.send.mockReset();
    bridge.subscribe.mockClear();
  });

  it('shows the running count and stops the one process', async () => {
    bridge.send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_PROCESSES) {
        return Promise.resolve({ sessionId: 'chat-1', processes: [process()] });
      }
      return Promise.resolve({ status: 'ok' });
    });
    render(<NativeProcessesBar />);
    await waitFor(() => expect(screen.getByText(/1 background process running/)).toBeInTheDocument());
    expect(screen.getByText('npm test --watch')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /stop/i }));
    await waitFor(() =>
      expect(bridge.send).toHaveBeenCalledWith(MessageType.STOP_NATIVE_PROCESS, {
        sessionId: 'chat-1',
        processId: 'p1',
      }),
    );
  });

  it('draws nothing when the chat has no running process', async () => {
    bridge.send.mockResolvedValue({ sessionId: 'chat-1', processes: [process(false)] });
    const { container } = render(<NativeProcessesBar />);
    await waitFor(() => expect(bridge.send).toHaveBeenCalled());
    expect(container).toBeEmptyDOMElement();
  });
});

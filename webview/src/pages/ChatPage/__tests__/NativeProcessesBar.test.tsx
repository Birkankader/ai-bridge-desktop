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

  it('shows what the process prints on request, and reads on from where it stopped', async () => {
    const reads: Array<Record<string, unknown>> = [];
    bridge.send.mockImplementation((type: string, payload: Record<string, unknown>) => {
      if (type === MessageType.GET_NATIVE_PROCESSES) {
        return Promise.resolve({ sessionId: 'chat-1', processes: [process()] });
      }
      if (type === MessageType.READ_NATIVE_PROCESS_OUTPUT) {
        reads.push(payload);
        return Promise.resolve(reads.length === 1
          ? { data: 'server listening', cursor: 16, bytes: 28, running: true, hasMore: true }
          : { data: ' on 3000', cursor: 28, bytes: 28, running: false, hasMore: false });
      }
      return Promise.resolve({ status: 'ok' });
    });
    render(<NativeProcessesBar />);
    fireEvent.click(await screen.findByRole('button', { name: 'Show output' }));
    await waitFor(() => expect(screen.getByText('server listening on 3000')).toBeInTheDocument());
    expect(reads.map((read) => read.cursor)).toEqual([0, 16]);
    expect(reads[0]).toMatchObject({ sessionId: 'chat-1', processId: 'p1' });
    fireEvent.click(screen.getByRole('button', { name: 'Hide output' }));
    expect(screen.queryByText('server listening on 3000')).toBeNull();
  });

  it('starts near the end of a very long log, and says so', async () => {
    const huge = 10 * 1024 * 1024;
    const cursors: unknown[] = [];
    bridge.send.mockImplementation((type: string, payload: Record<string, unknown>) => {
      if (type === MessageType.GET_NATIVE_PROCESSES) {
        return Promise.resolve({ sessionId: 'chat-1', processes: [process()] });
      }
      if (type === MessageType.READ_NATIVE_PROCESS_OUTPUT) {
        cursors.push(payload.cursor);
        return Promise.resolve(cursors.length === 1
          ? { data: 'the beginning', cursor: 1024, bytes: huge, running: true, hasMore: true }
          : { data: 'the end', cursor: huge, bytes: huge, running: false, hasMore: false });
      }
      return Promise.resolve({ status: 'ok' });
    });
    render(<NativeProcessesBar />);
    fireEvent.click(await screen.findByRole('button', { name: 'Show output' }));
    await waitFor(() => expect(screen.getByText('the end')).toBeInTheDocument());
    expect(screen.queryByText(/the beginning/)).toBeNull();
    expect(screen.getByText('The end of the output')).toBeInTheDocument();
    expect(cursors).toEqual([0, huge - 256 * 1024]);
  });

  it('says so when the output cannot be read, and keeps the bar', async () => {
    bridge.send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_PROCESSES) {
        return Promise.resolve({ sessionId: 'chat-1', processes: [process()] });
      }
      if (type === MessageType.READ_NATIVE_PROCESS_OUTPUT) return Promise.reject(new Error('gone'));
      return Promise.resolve({ status: 'ok' });
    });
    render(<NativeProcessesBar />);
    fireEvent.click(await screen.findByRole('button', { name: 'Show output' }));
    await waitFor(() =>
      expect(screen.getByText('The output of this process is not available.')).toBeInTheDocument(),
    );
    expect(screen.getByRole('button', { name: /stop/i })).toBeInTheDocument();
  });

  it('draws nothing when the chat has no running process', async () => {
    bridge.send.mockResolvedValue({ sessionId: 'chat-1', processes: [process(false)] });
    const { container } = render(<NativeProcessesBar />);
    await waitFor(() => expect(bridge.send).toHaveBeenCalled());
    expect(container).toBeEmptyDOMElement();
  });
});

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { renderHook, waitFor, act } from '@testing-library/react';

const sendMock = vi.fn();

vi.mock('@/hooks/useBridge', () => ({
  useBridge: () => ({ send: sendMock }),
}));

// The window's project, or null in a window without one (the project selector).
let workingDirectory: string | null = null;
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDirOrNull: () => (workingDirectory === null ? null : { workingDirectory }),
}));

import { useAgentTranscript } from '../useAgentTranscript';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

describe('useAgentTranscript', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    workingDirectory = null;
  });

  // A project may set its own CLAUDE_CONFIG_DIR, and the transcripts are under it: the backend
  // names that directory from the project the request is about.
  it("sends the window's project so the backend reads that project's config directory", async () => {
    workingDirectory = '/work/proj';
    sendMock.mockResolvedValue({ status: 'ok', entries: [], truncated: false });
    const client = createTestQueryClient();
    const { result } = renderHook(() => useAgentTranscript('/x/y', 'a1'), { wrapper: makeQueryWrapper(client) });

    await waitFor(() => expect(result.current.isSuccess).toBe(true));

    expect(sendMock).toHaveBeenCalledWith(MessageType.GET_AGENT_TRANSCRIPT, {
      transcriptDir: '/x/y',
      agentId: 'a1',
      workingDir: '/work/proj',
    });
  });

  it('requests the transcript with transcriptDir/agentId and returns entries', async () => {
    sendMock.mockResolvedValue({ status: 'ok', entries: [{ type: 'user', uuid: 'u1' }], truncated: false });
    const client = createTestQueryClient();
    const { result } = renderHook(() => useAgentTranscript('/x/y', 'a1'), { wrapper: makeQueryWrapper(client) });

    await waitFor(() => expect(result.current.isSuccess).toBe(true));

    expect(sendMock).toHaveBeenCalledWith(MessageType.GET_AGENT_TRANSCRIPT, { transcriptDir: '/x/y', agentId: 'a1' });
    expect(result.current.data).toEqual({ entries: [{ type: 'user', uuid: 'u1' }], truncated: false });
  });

  it('does not fire the request when transcriptDir or agentId is missing', () => {
    const client = createTestQueryClient();
    const { result } = renderHook(() => useAgentTranscript(undefined, undefined), { wrapper: makeQueryWrapper(client) });

    expect(sendMock).not.toHaveBeenCalled();
    expect(result.current.fetchStatus).toBe('idle');
  });

  it('surfaces a status:error ack as a query error', async () => {
    sendMock.mockResolvedValue({ status: 'error', error: 'boom' });
    const client = createTestQueryClient();
    const { result } = renderHook(() => useAgentTranscript('/x/y', 'a1'), { wrapper: makeQueryWrapper(client) });

    await waitFor(() => expect(result.current.isError).toBe(true));
    expect((result.current.error as Error).message).toBe('boom');
  });

  it('reads again when the live stats change', async () => {
    sendMock.mockResolvedValue({ status: 'ok', entries: [], truncated: false });
    const client = createTestQueryClient();
    const { result, rerender } = renderHook(
      ({ fingerprint }: { fingerprint: string }) => useAgentTranscript('/x/y', 'a1', fingerprint),
      { wrapper: makeQueryWrapper(client), initialProps: { fingerprint: '0:0:0' } },
    );
    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(sendMock).toHaveBeenCalledTimes(1);

    rerender({ fingerprint: '10:1:2' });
    await waitFor(() => expect(sendMock).toHaveBeenCalledTimes(2), { timeout: 3000 });
    // One cache entry for the agent, not one per tick.
    expect(client.getQueryCache().findAll({ queryKey: ['agent-transcript'] })).toHaveLength(1);
  });

  describe('throttling', () => {
    beforeEach(() => { vi.useFakeTimers(); });
    afterEach(() => { vi.useRealTimers(); });

    const flush = () => act(async () => { await vi.advanceTimersByTimeAsync(0); });

    it('reads at most once per two seconds however fast the stats tick', async () => {
      sendMock.mockResolvedValue({ status: 'ok', entries: [], truncated: false });
      const client = createTestQueryClient();
      const { rerender } = renderHook(
        ({ fingerprint }: { fingerprint: string }) => useAgentTranscript('/x/y', 'a1', fingerprint),
        { wrapper: makeQueryWrapper(client), initialProps: { fingerprint: '0' } },
      );
      await flush();
      expect(sendMock).toHaveBeenCalledTimes(1);

      for (let tick = 1; tick <= 8; tick++) {
        rerender({ fingerprint: String(tick) });
        await act(async () => { await vi.advanceTimersByTimeAsync(250); });
      }
      // Eight ticks over two seconds: the first read's window has just closed.
      expect(sendMock).toHaveBeenCalledTimes(2);

      await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
      // Nothing changed after that read, so nothing more is read.
      expect(sendMock).toHaveBeenCalledTimes(2);
    });

    it('follows a read that was under way when the stats changed with one more', async () => {
      let finish!: (value: unknown) => void;
      sendMock.mockImplementationOnce(() => new Promise((resolve) => { finish = resolve; }));
      sendMock.mockResolvedValue({ status: 'ok', entries: [], truncated: false });
      const client = createTestQueryClient();
      const { rerender } = renderHook(
        ({ fingerprint }: { fingerprint: string }) => useAgentTranscript('/x/y', 'a1', fingerprint),
        { wrapper: makeQueryWrapper(client), initialProps: { fingerprint: '0' } },
      );
      await flush();

      rerender({ fingerprint: '1' });
      await flush();
      expect(sendMock).toHaveBeenCalledTimes(1);

      await act(async () => { finish({ status: 'ok', entries: [], truncated: false }); });
      await act(async () => { await vi.advanceTimersByTimeAsync(2000); });
      expect(sendMock).toHaveBeenCalledTimes(2);
    });

    it('reads nothing more once the modal closes', async () => {
      sendMock.mockResolvedValue({ status: 'ok', entries: [], truncated: false });
      const client = createTestQueryClient();
      const { rerender, unmount } = renderHook(
        ({ fingerprint }: { fingerprint: string }) => useAgentTranscript('/x/y', 'a1', fingerprint),
        { wrapper: makeQueryWrapper(client), initialProps: { fingerprint: '0' } },
      );
      await flush();
      rerender({ fingerprint: '1' });
      unmount();

      await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
      expect(sendMock).toHaveBeenCalledTimes(1);
    });
  });
});

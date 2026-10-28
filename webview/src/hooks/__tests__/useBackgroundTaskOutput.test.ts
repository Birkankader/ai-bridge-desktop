import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';

const sendRawMock = vi.fn();
// Keyed by message type so multiple subscriptions (unlikely here, but keeps
// the mock honest) don't clobber each other.
const handlers = new Map<string, (message: { type: string; payload?: Record<string, unknown> }) => void>();
const unsubscribeMock = vi.fn();
const subscribeMock = vi.fn((type: string, handler: (message: { type: string; payload?: Record<string, unknown> }) => void) => {
  handlers.set(type, handler);
  return unsubscribeMock;
});

// The window's project, or null in a window without one.
let workingDirectory: string | null = null;
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDirOrNull: () => (workingDirectory === null ? null : { workingDirectory }),
}));

// Mutable so a test can take the connection down and bring it back.
let isConnected = true;
vi.mock('@/hooks/useBridge', () => ({
  useBridge: () => ({ isConnected, sendRaw: sendRawMock, subscribe: subscribeMock }),
}));

import { useBackgroundTaskOutput } from '../useBackgroundTaskOutput';
import { MessageType } from '@/shared';

function emitChange(outputFile: string, text: string, truncated = false) {
  const handler = handlers.get(MessageType.BACKGROUND_TASK_OUTPUT_CHANGED);
  handler?.({ type: MessageType.BACKGROUND_TASK_OUTPUT_CHANGED, payload: { outputFile, text, truncated } });
}

describe('useBackgroundTaskOutput', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    handlers.clear();
    isConnected = true;
    workingDirectory = null;
  });

  // A project may set its own CLAUDE_CONFIG_DIR; the file is allowed under that project's one.
  it("sends the window's project with the watch, again when the watch is renewed", () => {
    workingDirectory = '/work/proj';
    renderHook(() => useBackgroundTaskOutput('/x/y.output'));

    expect(sendRawMock).toHaveBeenCalledWith(MessageType.WATCH_BACKGROUND_TASK_OUTPUT, {
      outputFile: '/x/y.output',
      workingDir: '/work/proj',
    });

    // An append that does not continue the held text renews the watch for a snapshot.
    sendRawMock.mockClear();
    const handler = handlers.get(MessageType.BACKGROUND_TASK_OUTPUT_CHANGED);
    act(() =>
      handler?.({
        type: MessageType.BACKGROUND_TASK_OUTPUT_CHANGED,
        payload: { outputFile: '/x/y.output', kind: 'append', offset: 5, endOffset: 9, text: 'more' },
      }),
    );
    expect(sendRawMock).toHaveBeenCalledWith(MessageType.WATCH_BACKGROUND_TASK_OUTPUT, {
      outputFile: '/x/y.output',
      workingDir: '/work/proj',
    });
  });

  it('sends no project when the window has none', () => {
    renderHook(() => useBackgroundTaskOutput('/x/y.output'));

    expect(sendRawMock).toHaveBeenCalledWith(MessageType.WATCH_BACKGROUND_TASK_OUTPUT, { outputFile: '/x/y.output' });
    expect(Object.keys(sendRawMock.mock.calls[0][1] as object)).toEqual(['outputFile']);
  });

  it('starts loading and does nothing when outputFile is undefined', () => {
    const { result } = renderHook(() => useBackgroundTaskOutput(undefined));
    expect(sendRawMock).not.toHaveBeenCalled();
    expect(result.current).toEqual({ text: '', truncated: false, loading: true });
  });

  it('subscribes and sends WATCH_BACKGROUND_TASK_OUTPUT when outputFile is given', () => {
    renderHook(() => useBackgroundTaskOutput('/x/y.output'));

    expect(subscribeMock).toHaveBeenCalledWith(MessageType.BACKGROUND_TASK_OUTPUT_CHANGED, expect.any(Function));
    expect(sendRawMock).toHaveBeenCalledWith(MessageType.WATCH_BACKGROUND_TASK_OUTPUT, { outputFile: '/x/y.output' });
  });

  it('applies a BACKGROUND_TASK_OUTPUT_CHANGED push for the same file', () => {
    const { result } = renderHook(() => useBackgroundTaskOutput('/x/y.output'));

    act(() => emitChange('/x/y.output', 'count: 1\n', false));

    expect(result.current).toEqual({ text: 'count: 1\n', truncated: false, loading: false });
  });

  it('ignores a push for a different outputFile', () => {
    const { result } = renderHook(() => useBackgroundTaskOutput('/x/y.output'));

    act(() => emitChange('/other/file.output', 'unrelated\n', false));

    expect(result.current.loading).toBe(true);
    expect(result.current.text).toBe('');
  });

  it('unsubscribes and sends UNWATCH_BACKGROUND_TASK_OUTPUT on unmount', () => {
    const { unmount } = renderHook(() => useBackgroundTaskOutput('/x/y.output'));

    unmount();

    expect(unsubscribeMock).toHaveBeenCalledTimes(1);
    expect(sendRawMock).toHaveBeenCalledWith(MessageType.UNWATCH_BACKGROUND_TASK_OUTPUT, { outputFile: '/x/y.output' });
  });

  it('unwatches the old file and watches the new one when outputFile changes', () => {
    const { rerender } = renderHook(({ file }: { file: string }) => useBackgroundTaskOutput(file), {
      initialProps: { file: '/x/y.output' },
    });

    rerender({ file: '/x/z.output' });

    expect(sendRawMock).toHaveBeenCalledWith(MessageType.UNWATCH_BACKGROUND_TASK_OUTPUT, { outputFile: '/x/y.output' });
    expect(sendRawMock).toHaveBeenCalledWith(MessageType.WATCH_BACKGROUND_TASK_OUTPUT, { outputFile: '/x/z.output' });
  });

  it('applies byte-offset appends, resets replacements and requests a snapshot on a gap', () => {
    const { result } = renderHook(() => useBackgroundTaskOutput('/task.output'));
    const emit = (payload: Record<string, unknown>) => act(() => handlers.get(MessageType.BACKGROUND_TASK_OUTPUT_CHANGED)?.({
      type: MessageType.BACKGROUND_TASK_OUTPUT_CHANGED, payload: { outputFile: '/task.output', ...payload },
    }));
    emit({ kind: 'snapshot', endOffset: 2, text: 'ç' });
    emit({ kind: 'append', offset: 2, endOffset: 6, text: ' 🧭' });
    expect(result.current.text).toBe('ç 🧭');
    emit({ kind: 'reset', offset: 0, endOffset: 3, text: 'new' });
    expect(result.current.text).toBe('new');
    emit({ kind: 'append', offset: 10, endOffset: 14, text: 'lost' });
    expect(result.current.text).toBe('new');
    expect(sendRawMock.mock.calls.slice(-2).map(call => call[0])).toEqual([
      MessageType.UNWATCH_BACKGROUND_TASK_OUTPUT, MessageType.WATCH_BACKGROUND_TASK_OUTPUT,
    ]);
  });

  describe('connection loss', () => {
    const watchCalls = () => sendRawMock.mock.calls.filter(([type]) => type === MessageType.WATCH_BACKGROUND_TASK_OUTPUT);
    const unwatchCalls = () => sendRawMock.mock.calls.filter(([type]) => type === MessageType.UNWATCH_BACKGROUND_TASK_OUTPUT);

    it('does not watch while the connection is down, and watches once it is up', () => {
      isConnected = false;
      const { rerender } = renderHook(() => useBackgroundTaskOutput('/x/y.output'));

      expect(watchCalls()).toHaveLength(0);
      expect(subscribeMock).not.toHaveBeenCalled();

      isConnected = true;
      rerender();

      expect(watchCalls()).toEqual([[MessageType.WATCH_BACKGROUND_TASK_OUTPUT, { outputFile: '/x/y.output' }]]);
    });

    it('watches again after a reconnect, because the backend drops watches with the socket', () => {
      const { rerender } = renderHook(() => useBackgroundTaskOutput('/x/y.output'));
      expect(watchCalls()).toHaveLength(1);

      isConnected = false;
      rerender();
      isConnected = true;
      rerender();

      expect(unwatchCalls()).toHaveLength(1);
      expect(watchCalls()).toHaveLength(2);
      // UNWATCH (cleanup of the old watch) comes before the new WATCH.
      const order = sendRawMock.mock.calls.map(([type]) => type);
      expect(order).toEqual([
        MessageType.WATCH_BACKGROUND_TASK_OUTPUT,
        MessageType.UNWATCH_BACKGROUND_TASK_OUTPUT,
        MessageType.WATCH_BACKGROUND_TASK_OUTPUT,
      ]);
    });

    it('keeps the last output on screen while disconnected and takes a fresh snapshot after the reconnect', () => {
      const { result, rerender } = renderHook(() => useBackgroundTaskOutput('/x/y.output'));
      act(() => emitChange('/x/y.output', 'count: 1\n', false));
      expect(result.current.text).toBe('count: 1\n');

      isConnected = false;
      rerender();
      expect(result.current).toEqual({ text: 'count: 1\n', truncated: false, loading: false });

      isConnected = true;
      rerender();
      expect(result.current.loading).toBe(true); // waiting for the new snapshot, not appending to the old one
      act(() => emitChange('/x/y.output', 'count: 1\ncount: 2\n', false));
      expect(result.current).toEqual({ text: 'count: 1\ncount: 2\n', truncated: false, loading: false });
    });
  });
});

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { useChatStream, type LoadedMessage } from '../useChatStream';
import type { LoadedMessageDto } from '../../types';
import { ContextType, FileAttachment, getTextContent, isAuthErrorMessage, isLimitErrorMessage, TeamAttachment } from '../../types';
import { LoadedMessageType, MessageRole } from '../../dto/common';
import { ErrorCode, MessageType } from '@/shared';
import { ApiRecoveryStoppedError } from '../apiRecoveryStoppedError';

// Mock requestAnimationFrame and cancelAnimationFrame
const rafCallbacks: ((time: number) => void)[] = [];
let rafId = 0;

vi.stubGlobal('requestAnimationFrame', vi.fn((cb: (time: number) => void) => {
  rafCallbacks.push(cb);
  return ++rafId;
}));

vi.stubGlobal('cancelAnimationFrame', vi.fn((id: number) => {
  const index = rafCallbacks.findIndex((_, i) => i === id - 1);
  if (index !== -1) {
    rafCallbacks.splice(index, 1);
  }
}));

// Helper to flush RAF callbacks
function flushRAF() {
  const callbacks = [...rafCallbacks];
  rafCallbacks.length = 0;
  callbacks.forEach(cb => cb(Date.now()));
}

// Mock bridge factory
function createMockBridge() {
  const handlers = new Map<string, Set<(msg: IPCMessage) => void>>();

  return {
    bridge: {
      isConnected: true,
      send: vi.fn().mockResolvedValue(undefined),
      subscribe: vi.fn((type: string, handler: (msg: IPCMessage) => void) => {
        if (!handlers.has(type)) handlers.set(type, new Set());
        handlers.get(type)!.add(handler);
        return () => {
          handlers.get(type)?.delete(handler);
        };
      }),
    },
    // Helper to simulate host events
    emit: (type: string, payload: Record<string, unknown>) => {
      const msg: IPCMessage = { type, payload, timestamp: Date.now() };
      handlers.get(type)?.forEach(h => h(msg));
    },
  };
}


describe('useChatStream', () => {
  it('admits a steer at the CLI boundary, ignores replays and keeps the previous tool intact', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));
    let queuedId: string | undefined;
    const stream = (event: Record<string, unknown>) => emit(MessageType.CLI_EVENT, { type: 'stream_event', event });
    act(() => {
      result.current.addUserMessage('original');
      stream({ type: 'message_start', message: { id: 'api-a' } });
      stream({ type: 'content_block_start', index: 0, content_block: { type: 'tool_use', id: 'tool-a', name: 'Read', input: {} } });
      stream({ type: 'content_block_delta', index: 0, delta: { type: 'input_json_delta', partial_json: '{"file_path":' } });
    });
    act(() => { queuedId = result.current.addUserMessage('make it blue'); });
    act(() => {
      stream({ type: 'content_block_delta', index: 0, delta: { type: 'input_json_delta', partial_json: '"/project/a.ts"}' } });
      stream({ type: 'content_block_stop', index: 0 });
      emit(MessageType.USER_MESSAGE_BROADCAST, { userMessageId: queuedId, content: 'make it blue', deliveryState: 'sent', steering: true });
      emit(MessageType.CLI_EVENT, { type: 'user', uuid: 'cli-steer', isReplay: true, message: { role: 'user', content: 'make it blue' } });
      stream({ type: 'message_start', message: { id: 'api-b' } });
      stream({ type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } });
      stream({ type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: 'Blue result' } });
    });
    act(() => flushRAF());
    expect(result.current.messages).toHaveLength(4);
    expect((result.current.messages[1].message!.content as unknown[])[0]).toMatchObject({ id: 'tool-a', input: { file_path: '/project/a.ts' } });
    expect(result.current.messages[1].isStreaming).toBe(false);
    expect(result.current.messages[2]).toMatchObject({ uuid: queuedId, deliveryState: undefined });
    expect(getTextContent(result.current.messages[3])).toBe('Blue result');
  });

  it('keeps recovery status through intermediate results and clears it on completion or session switch', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));
    act(() => {
      emit(MessageType.API_RECOVERY_STATUS, { phase: 'waiting', attempt: 1, retryAt: 10000 });
      emit(MessageType.CLI_EVENT, { type: 'result', is_error: true });
    });
    expect(result.current.apiRecoveryStatus).toMatchObject({ phase: 'waiting', attempt: 1 });
    act(() => emit(MessageType.API_RECOVERY_STATUS, { phase: 'compacting', attempt: 2 }));
    expect(result.current.apiRecoveryStatus?.phase).toBe('compacting');
    act(() => emit(MessageType.API_RECOVERY_STATUS, { phase: 'idle', attempt: 3 }));
    expect(result.current.apiRecoveryStatus).toBeNull();
    act(() => emit(MessageType.API_RECOVERY_STATUS, { phase: 'failed', attempt: 3 }));
    act(() => result.current.resetStreamState());
    expect(result.current.apiRecoveryStatus).toBeNull();
  });

  it('keeps the API retries the CLI reports, as it sent them, until anything else arrives', () => {
    vi.useFakeTimers();
    try {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));
      const retry = (attempt: number) => ({
        type: 'system', subtype: 'api_retry', attempt, max_retries: 10, retry_delay_ms: 1175, error_status: 529, error: 'overloaded',
      });
      act(() => { result.current.addUserMessage('hi'); });
      vi.setSystemTime(1000);
      act(() => emit(MessageType.CLI_EVENT, retry(1)));
      vi.setSystemTime(2500);
      act(() => {
        emit(MessageType.CLI_EVENT, retry(2));
        emit(MessageType.CLI_EVENT, { type: 'system', subtype: 'status', status: null });
      });
      expect(result.current.apiRetry).toEqual({ event: retry(2), receivedAt: 2500, since: 1000 });
      act(() => emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { type: 'message_start', message: { id: 'api-a' } } }));
      expect(result.current.apiRetry).toBeNull();

      vi.setSystemTime(9000);
      act(() => emit(MessageType.CLI_EVENT, retry(1)));
      expect(result.current.apiRetry?.since).toBe(9000);
      act(() => emit(MessageType.CLI_EVENT, { type: 'result', subtype: 'error_during_execution', is_error: true }));
      expect(result.current.apiRetry).toBeNull();
      act(() => emit(MessageType.CLI_EVENT, retry(1)));
      act(() => result.current.resetStreamState());
      expect(result.current.apiRetry).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('keeps what automatic recovery reports and types its final failure for the banner', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));
    act(() => emit(MessageType.API_RECOVERY_STATUS, { phase: 'waiting', attempt: 2, maxAttempts: 8, kind: 'network', retryAt: 5000 }));
    expect(result.current.apiRecoveryStatus).toEqual({ phase: 'waiting', attempt: 2, maxAttempts: 8, kind: 'network', retryAt: 5000 });
    act(() => emit(MessageType.SERVICE_ERROR, {
      error: 'Automatic retry stopped after 8 attempts.', errorCode: ErrorCode.API_RECOVERY_STOPPED, kind: 'network',
    }));
    expect(result.current.error).toBeInstanceOf(ApiRecoveryStoppedError);
    expect((result.current.error as ApiRecoveryStoppedError).kind).toBe('network');
    act(() => result.current.clearError());
    expect(result.current.error).toBeNull();
    act(() => emit(MessageType.SERVICE_ERROR, { type: MessageType.CLI_EXIT_ERROR, reason: 'boom', error: 'boom' }));
    expect(result.current.error).not.toBeInstanceOf(ApiRecoveryStoppedError);
    expect(result.current.error?.message).toBe('Service error: CLI_EXIT_ERROR - boom');
  });

  it('uses the effective gateway budget after raw CLI metadata without rewriting the API error', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));
    const text = "API Error:400 This model's maximum context length is 126000 tokens.";
    act(() => {
      emit(MessageType.CLI_EVENT, { type: 'assistant', is_api_error_message: true, message: { id: 'api-error', content: [{ type: 'text', text }] } });
      emit(MessageType.CLI_EVENT, { type: 'result', is_error: true, modelUsage: { custom: { contextWindow: 200000 } } });
      emit(MessageType.CONTEXT_BUDGET, { totalTokens: 101011, contextWindow: 126000, maxOutputTokens: 12600 });
    });
    expect(result.current.contextWindowUsage).toEqual({ totalTokens: 101011, contextWindow: 126000, maxOutputTokens: 12600 });
    expect(result.current.messages.some(m => getTextContent(m) === text && m.isApiErrorMessage)).toBe(true);
    act(() => emit(MessageType.CONTEXT_BUDGET, { totalTokens: 0, contextWindow: 0, maxOutputTokens: 32000 }));
    expect(result.current.contextWindowUsage?.contextWindow).toBe(0);
  });

  it('carries the cached share of a budget only when the provider reported one', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));
    act(() => emit(MessageType.CONTEXT_BUDGET, { totalTokens: 1000, contextWindow: 100000, maxOutputTokens: 0, cachedPromptTokens: 0 }));
    expect(result.current.contextWindowUsage?.cachedPromptTokens).toBe(0);
    act(() => emit(MessageType.CONTEXT_BUDGET, { totalTokens: 1000, contextWindow: 100000, maxOutputTokens: 0 }));
    expect(result.current.contextWindowUsage).not.toHaveProperty('cachedPromptTokens');
  });

  it('carries the breakdown and the runway of a budget, leaving out what it cannot read', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));
    act(() => emit(MessageType.CONTEXT_BUDGET, {
      totalTokens: 1000, contextWindow: 100000, maxOutputTokens: 0, compactAt: 75000, turnsLeft: 4,
      breakdown: { images: 1, parts: [
        { id: 'system', bytes: 400, tokens: 100 },
        { id: 'futurePart', bytes: 1, tokens: 1 },
        { id: 'dialogue', bytes: 3600, tokens: 899 },
      ] },
    }));
    expect(result.current.contextWindowUsage).toMatchObject({
      turnsLeft: 4,
      breakdown: { images: 1, parts: [{ id: 'system', tokens: 100 }, { id: 'dialogue', tokens: 899 }] },
    });
    act(() => emit(MessageType.CONTEXT_BUDGET, { totalTokens: 1000, contextWindow: 100000, maxOutputTokens: 0, turnsLeft: -1, breakdown: { parts: 'x' } }));
    expect(result.current.contextWindowUsage).not.toHaveProperty('turnsLeft');
    expect(result.current.contextWindowUsage).not.toHaveProperty('breakdown');
  });

  beforeEach(() => {
    vi.clearAllMocks();
    rafCallbacks.length = 0;
    rafId = 0;
  });

  afterEach(() => {
    rafCallbacks.length = 0;
  });

  describe('addUserMessage', () => {
    it('keeps an offline send pending without fabricating an assistant response', () => {
      vi.useFakeTimers();
      const { bridge } = createMockBridge();
      bridge.isConnected = false;
      const { result, unmount } = renderHook(() => useChatStream({ bridge }));
      try {
        act(() => { result.current.addUserMessage('offline prompt'); });
        act(() => { vi.advanceTimersByTime(5000); flushRAF(); });
        expect(result.current.messages.filter(message => message.type === 'assistant').map(getTextContent)).toEqual(['']);
        expect(result.current.isStreaming).toBe(true);
        expect(vi.getTimerCount()).toBe(0);
      } finally {
        unmount();
        vi.useRealTimers();
      }
    });

    it('does not mix a delayed offline mock into the actual answer after reconnect', () => {
      vi.useFakeTimers();
      const { bridge, emit } = createMockBridge();
      bridge.isConnected = false;
      const { result, rerender, unmount } = renderHook(() => useChatStream({ bridge }));
      try {
        act(() => { result.current.addUserMessage('reconnecting prompt'); });
        act(() => { vi.advanceTimersByTime(1000); });
        bridge.isConnected = true;
        rerender();
        act(() => {
          emit(MessageType.CLI_EVENT, {
            type: 'assistant', uuid: 'real-answer',
            message: { id: 'real-api', role: 'assistant', content: [{ type: 'text', text: 'Actual CLI answer' }] },
          });
        });
        act(() => { vi.advanceTimersByTime(4000); flushRAF(); });
        expect(result.current.messages.filter(message => message.type === 'assistant').map(getTextContent)).toEqual(['Actual CLI answer']);
        expect(result.current.isStreaming).toBe(true);
        act(() => { emit(MessageType.CLI_EVENT, { type: 'result', is_error: false }); });
        expect(result.current.isStreaming).toBe(false);
      } finally {
        unmount();
        vi.useRealTimers();
      }
    });

    it('does not start offline response timers after the pending send is stopped', () => {
      vi.useFakeTimers();
      const { bridge } = createMockBridge();
      bridge.isConnected = false;
      const { result, unmount } = renderHook(() => useChatStream({ bridge }));
      try {
        act(() => { result.current.addUserMessage('cancelled offline prompt'); });
        act(() => { result.current.stop(); });
        expect(vi.getTimerCount()).toBe(0);
        act(() => { vi.advanceTimersByTime(5000); flushRAF(); });
        expect(result.current.messages.filter(message => message.type === 'assistant').map(getTextContent).filter(Boolean)).toEqual([]);
        expect(result.current.isStreaming).toBe(false);
      } finally {
        unmount();
        vi.useRealTimers();
      }
    });

    it('returns the exact user UUID both when starting and while streaming a turn', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));
      let firstUuid: string | undefined;
      let secondUuid: string | undefined;
      act(() => { firstUuid = result.current.addUserMessage('continue'); });
      expect(firstUuid).toBe(result.current.messages[0].uuid);
      expect(firstUuid).toBeTruthy();
      act(() => { secondUuid = result.current.addUserMessage('manual follow-up'); });
      const users = result.current.messages.filter((message) => message.type === 'user');
      expect(users).toHaveLength(2);
      expect(secondUuid).toBe(users[1].uuid);
      expect(secondUuid).not.toBe(firstUuid);
      act(() => { expect(result.current.addUserMessage(' ')).toBeUndefined(); });
    });

    it('keeps one active placeholder for three sends batched before React commits and retains all replies', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));
      act(() => {
        for (const text of ['first', 'second', 'third']) result.current.addUserMessage(text);
      });
      expect(result.current.messages.filter(message => message.type === 'user')).toHaveLength(3);
      expect(result.current.messages.filter(message => message.isStreaming)).toHaveLength(1);
      for (const text of ['first', 'second', 'third']) {
        act(() => {
          emit(MessageType.CLI_EVENT, {
            type: 'assistant', uuid: `cli-${text}`, session_id: 'batched-session',
            message: { id: `api-${text}`, role: 'assistant', content: [{ type: 'text', text: `reply-${text}` }] },
          });
          emit(MessageType.CLI_EVENT, { type: 'result', session_id: 'batched-session', is_error: false });
        });
      }
      const replies = result.current.messages.filter(message => message.type === 'assistant').map(getTextContent).filter(Boolean);
      expect(replies).toEqual(['reply-first', 'reply-second', 'reply-third']);
      expect(result.current.messages.filter(message => message.isStreaming)).toHaveLength(0);
      expect(result.current.isStreaming).toBe(false);
    });

    it('adds the user message to messages', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addUserMessage('Hello');
      });

      expect(result.current.messages.length).toBe(2); // user + assistant placeholder
      expect(result.current.messages[0].type).toBe('user');
      expect(result.current.messages[0].message?.content).toBe('Hello');
    });

    it('includes the correct role/content/timestamp', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      const beforeTime = Date.now();
      act(() => {
        result.current.addUserMessage('Test message');
      });
      const afterTime = Date.now();

      const userMsg = result.current.messages[0];
      expect(userMsg.type).toBe('user');
      expect(userMsg.message?.content).toBe('Test message');
      const timestamp = new Date(userMsg.timestamp!).getTime();
      expect(timestamp).toBeGreaterThanOrEqual(beforeTime);
      expect(timestamp).toBeLessThanOrEqual(afterTime);
      expect(userMsg.uuid).toBeDefined();
    });

    it('creates an assistant placeholder automatically and sets isStreaming=true', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addUserMessage('Hello');
      });

      const assistantMsg = result.current.messages[1];
      expect(assistantMsg.type).toBe('assistant');
      expect(assistantMsg.message?.content).toEqual([]);
      expect(assistantMsg.isStreaming).toBe(true);
      expect(result.current.isStreaming).toBe(true);
      expect(result.current.streamingMessageId).toBe(assistantMsg.uuid);
    });

    it('ignores an empty string', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addUserMessage('   ');
      });

      expect(result.current.messages.length).toBe(0);
    });

    it('stores the context correctly', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      const context = [
        { type: ContextType.File, path: '/test.ts', content: 'test content' },
      ];

      act(() => {
        result.current.addUserMessage('Hello', context);
      });

      expect(result.current.messages[0].context).toEqual(context);
    });

    it('shows a file as a chip and a team as none, sent here or echoed from another view', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));
      const file = new FileAttachment({ fileName: 'a.ts', absolutePath: '/project/a.ts' });
      const team = new TeamAttachment({ templateId: 'map-team', name: 'Map team' });

      act(() => { result.current.addUserMessage('Index it', undefined, [file, team]); });
      act(() => {
        emit(MessageType.USER_MESSAGE_BROADCAST, { userMessageId: 'peer', content: 'Review it', deliveryState: 'sent',
          attachments: [{ type: 'team', id: 'map-team', name: 'Map team' }] });
      });

      // The core's record of the turn names the team in the message itself.
      expect(result.current.messages[0].context).toEqual([{ type: ContextType.File, path: '/project/a.ts', content: 'a.ts' }]);
      const echoed = result.current.messages.find(row => row.uuid === 'peer');
      expect(echoed && getTextContent(echoed)).toBe('Review it');
      expect(echoed?.context).toEqual([]);
    });
  });

  describe('stream_event handling', () => {
    it('creates an assistant placeholder on text_delta when there is no streamingMessageId', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      // Emit text_delta without prior message
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'stream_event',
          event: { delta: { type: 'text_delta', text: 'Hello' } },
        });
      });

      // Should auto-create assistant message
      expect(result.current.messages.length).toBe(1);
      expect(result.current.messages[0].type).toBe('assistant');
      expect(result.current.isStreaming).toBe(true);
      expect(result.current.streamingMessageId).toBeDefined();
    });

    it('accumulates consecutive text_delta events into content', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { delta: { type: 'text_delta', text: 'Hello' } } });
        flushRAF();
      });

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { delta: { type: 'text_delta', text: ' world' } } });
        flushRAF();
      });

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { delta: { type: 'text_delta', text: '!' } } });
        flushRAF();
      });

      expect(result.current.messages[0].message?.content).toEqual([{ type: 'text', text: 'Hello world!' }]);
    });

    it('switches isStreaming to true', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      expect(result.current.isStreaming).toBe(false);

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { delta: { type: 'text_delta', text: 'Test' } } });
      });

      expect(result.current.isStreaming).toBe(true);
    });

    it('calls the onSystemMessage callback on a system event', () => {
      const { bridge, emit } = createMockBridge();
      const onSystemMessage = vi.fn();
      renderHook(() => useChatStream({ bridge, onSystemMessage }));

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'system',
          subtype: 'init',
          sessionId: 'session-123',
          content: { type: 'status', message: 'Processing' },
        });
      });

      expect(onSystemMessage).toHaveBeenCalledWith({
        type: 'system',
        subtype: 'init',
        sessionId: 'session-123',
        content: { type: 'status', message: 'Processing' },
      });
    });

    it('skips delta handling for system messages', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'system',
          subtype: 'init',
          sessionId: 'session-123',
          content: 'System message',
        });
      });

      // No messages should be added
      expect(result.current.messages.length).toBe(0);
      expect(result.current.isStreaming).toBe(false);
    });
  });

  describe('result handling', () => {
    it('switches isStreaming to false on receipt', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      // Start streaming
      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { delta: { type: 'text_delta', text: 'Hello' } } });
      });

      expect(result.current.isStreaming).toBe(true);

      // End streaming
      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'result' });
      });

      expect(result.current.isStreaming).toBe(false);
    });

    it('resets streamingMessageId to null', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { delta: { type: 'text_delta', text: 'Hello' } } });
      });

      expect(result.current.streamingMessageId).not.toBeNull();

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'result' });
      });

      expect(result.current.streamingMessageId).toBeNull();
    });

    it('sets the error state for an error payload', () => {
      const { bridge, emit } = createMockBridge();
      const onError = vi.fn();
      const { result } = renderHook(() => useChatStream({ bridge, onError }));

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { delta: { type: 'text_delta', text: 'Hello' } } });
      });

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'result',
          error: { code: 'ERR_001', message: 'Test error', details: 'Details' },
        });
      });

      expect(result.current.error).toBeDefined();
      expect(result.current.error?.message).toBe('Test error');
      expect(onError).toHaveBeenCalled();
    });

    it('calls the onStreamEnd callback', () => {
      const { bridge, emit } = createMockBridge();
      const onStreamEnd = vi.fn();
      const { result } = renderHook(() => useChatStream({ bridge, onStreamEnd }));

      act(() => {
        result.current.addUserMessage('Test');
      });

      const streamingId = result.current.streamingMessageId;

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'result' });
      });

      expect(onStreamEnd).toHaveBeenCalledWith(streamingId);
    });
  });

  // A tool_use block's input arrives as `input_json_delta`, which is buffered and
  // applied on the next RAF frame. Measured against a live CLI, the `assistant`
  // event for the same turn can arrive *before* that frame runs — and it resets
  // the active-block index. The buffered delta then had no block to write to and
  // was dropped, leaving the tool card with an empty input (issue #232).
  describe('race between tool_use input_json_delta and the assistant event (issue #232)', () => {
    const TOOL_ID = 'toolu_probe232';

    it('keeps partial tool arguments intact when a follow-up is queued between deltas', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));
      act(() => {
        result.current.addUserMessage('active');
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: {
          type: 'content_block_start', index: 0, content_block: { type: 'tool_use', id: TOOL_ID, name: 'Write', input: {} },
        } });
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: {
          type: 'content_block_delta', index: 0, delta: { type: 'input_json_delta', partial_json: '{"file_path":"/tmp/a.txt",' },
        } });
        result.current.addUserMessage('queued');
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: {
          type: 'content_block_delta', index: 0, delta: { type: 'input_json_delta', partial_json: '"content":"complete"}' },
        } });
        flushRAF();
      });
      const reply = result.current.messages.find(message => message.uuid === result.current.streamingMessageId);
      expect(reply?.message?.content).toMatchObject([{ type: 'tool_use', id: TOOL_ID, input: { file_path: '/tmp/a.txt', content: 'complete' } }]);
      expect(result.current.messages.filter(message => message.type === 'assistant')).toHaveLength(1);
    });

    it('does not lose the accumulated input when the assistant event arrives before the flush', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'stream_event',
          event: {
            type: 'content_block_start',
            index: 0,
            content_block: { type: 'tool_use', id: TOOL_ID, name: 'Write', input: {} },
          },
        });
      });

      // The input streams in as partial JSON; it is buffered, not yet applied.
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'stream_event',
          event: {
            type: 'content_block_delta',
            index: 0,
            delta: { type: 'input_json_delta', partial_json: '{"file_path":"/tmp/a.txt"}' },
          },
        });
      });

      // Measured ordering: the `assistant` event lands *before* the RAF frame and
      // resets the active-block index, then content_block_stop forces the flush.
      // The assistant payload here carries only the id/name — no `input` — so the
      // buffered delta is the only source of the tool's arguments.
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'assistant',
          message: {
            id: 'msg_probe232',
            content: [{ type: 'tool_use', id: TOOL_ID, name: 'Write', input: {} }],
          },
        });
        emit(MessageType.CLI_EVENT, {
          type: 'stream_event',
          event: { type: 'content_block_stop', index: 0 },
        });
        flushRAF();
      });

      const blocks = result.current.messages[0].message?.content as Array<{
        type: string;
        input?: Record<string, unknown>;
      }>;
      const toolUse = blocks.find(b => b.type === 'tool_use');
      expect(toolUse?.input).toEqual({ file_path: '/tmp/a.txt' });
    });
  });

  describe('assistant handling', () => {
    it('handles the complete content', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      // Start streaming
      act(() => {
        result.current.addUserMessage('Test');
      });

      const streamingId = result.current.streamingMessageId;

      // Receive complete assistant message
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'assistant',
          message: {
            id: 'msg_123',
            content: [
              { type: 'text', text: 'Hello world' },
            ],
          },
        });
      });

      const assistantMsg = result.current.messages.find(m => m.uuid === streamingId);
      expect(assistantMsg?.message?.content).toEqual([
        { type: 'text', text: 'Hello world' },
      ]);
      expect(assistantMsg?.message_id).toBe('msg_123');
    });

    it('includes tool_use blocks in the content array', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addUserMessage('Test');
      });

      const expectedContent = [
        { type: 'text', text: 'Using tool' },
        {
          type: 'tool_use',
          id: 'tool_1',
          name: 'read_file',
          input: { path: '/test.ts' },
        },
      ];

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'assistant',
          message: {
            id: 'msg_123',
            content: expectedContent,
          },
        });
      });

      const assistantMsg = result.current.messages[1];
      expect(assistantMsg.message?.content).toEqual(expectedContent);
    });

    it('stores multiple text blocks as an array', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addUserMessage('Test');
      });

      const expectedContent = [
        { type: 'text', text: 'First paragraph' },
        { type: 'text', text: 'Second paragraph' },
        { type: 'text', text: 'Third paragraph' },
      ];

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'assistant',
          message: {
            id: 'msg_123',
            content: expectedContent,
          },
        });
      });

      const assistantMsg = result.current.messages[1];
      expect(assistantMsg.message?.content).toEqual(expectedContent);
    });

    it('adds a new message when there is no streamingMessageId', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      // Emit without prior streaming
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'assistant',
          message: {
            id: 'msg_123',
            content: [
              { type: 'text', text: 'Direct message' },
            ],
          },
        });
      });

      expect(result.current.messages.length).toBe(1);
      expect(result.current.messages[0].type).toBe('assistant');
      expect(result.current.messages[0].message?.content).toEqual([
        { type: 'text', text: 'Direct message' },
      ]);
    });
  });

  describe('SERVICE_ERROR subscription', () => {
    it('sets the error state when an error arrives', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.SERVICE_ERROR, {
          type: 'CONNECTION_ERROR',
          reason: 'Network timeout',
        });
      });

      expect(result.current.error).toBeDefined();
      expect(result.current.error?.message).toContain('CONNECTION_ERROR');
      expect(result.current.error?.message).toContain('Network timeout');
    });

    it('ends streaming', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addUserMessage('Test');
      });

      expect(result.current.isStreaming).toBe(true);

      act(() => {
        emit(MessageType.SERVICE_ERROR, {
          type: 'API_ERROR',
          reason: 'Invalid request',
        });
      });

      expect(result.current.isStreaming).toBe(false);
    });

    it('calls the onError callback', () => {
      const { bridge, emit } = createMockBridge();
      const onError = vi.fn();
      renderHook(() => useChatStream({ bridge, onError }));

      act(() => {
        emit(MessageType.SERVICE_ERROR, {
          type: 'API_ERROR',
          reason: 'Test error',
        });
      });

      expect(onError).toHaveBeenCalledWith(expect.any(Error));
    });
  });

  describe('clearMessages / loadMessages', () => {
    it('clearMessages empties messages', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addUserMessage('Test');
      });

      expect(result.current.messages.length).toBeGreaterThan(0);

      act(() => {
        result.current.clearMessages();
      });

      expect(result.current.messages.length).toBe(0);
    });

    it('clearMessages also resets error', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.SERVICE_ERROR, {
          type: MessageType.ERROR,
          reason: 'Test',
        });
      });

      expect(result.current.error).toBeDefined();

      act(() => {
        result.current.clearMessages();
      });

      expect(result.current.error).toBeNull();
    });

    it('loadMessages loads existing messages', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      const loadedMessages: LoadedMessage[] = [
        {
          uuid: 'loaded-msg-1',
          type: LoadedMessageType.User,
          timestamp: '2024-01-01T00:00:00Z',
          message: { role: MessageRole.User, content: 'Hello' },
        },
        {
          uuid: 'loaded-msg-2',
          type: LoadedMessageType.Assistant,
          timestamp: '2024-01-01T00:00:01Z',
          message: { role: MessageRole.Assistant, content: 'Hi there' },
        },
      ];

      act(() => {
        result.current.loadMessages(loadedMessages);
      });

      expect(result.current.messages.length).toBe(2);
      // loadMessages transforms via toInstance(MessageDto, raw) - check transformed structure
      for (const loaded of result.current.messages as Array<{ type?: unknown; role?: unknown }>) {
        expect(loaded.type ?? loaded.role).toBeDefined();
      }
    });

    it('loadMessages replaces the existing messages', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addUserMessage('Old message');
      });

      const loadedMessages: LoadedMessage[] = [
        {
          uuid: 'new-msg-1',
          type: LoadedMessageType.User,
          timestamp: '2024-01-01T00:00:00Z',
          message: { role: MessageRole.User, content: 'New message' },
        },
      ];

      act(() => {
        result.current.loadMessages(loadedMessages);
      });

      expect(result.current.messages.length).toBe(1);
    });
  });

  describe('appendMessage / updateMessage', () => {
    it('can add a message with appendMessage', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      const newMessage = {
        uuid: 'test-123',
        type: 'assistant' as const,
        message: { role: 'assistant' as const, content: 'Test message' },
        timestamp: new Date().toISOString(),
      } as LoadedMessageDto;

      act(() => {
        result.current.appendMessage(newMessage);
      });

      expect(result.current.messages.length).toBe(1);
      expect(result.current.messages[0]).toEqual(newMessage);
    });

    it('can update an existing message with updateMessage', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      const message = {
        uuid: 'test-123',
        type: 'assistant' as const,
        message: { role: 'assistant' as const, content: 'Original' },
        timestamp: new Date().toISOString(),
      } as LoadedMessageDto;

      act(() => {
        result.current.appendMessage(message);
      });

      act(() => {
        result.current.updateMessage('test-123', { isStreaming: false });
      });

      expect(result.current.messages[0].isStreaming).toBe(false);
    });

    it('updateMessage leaves other messages untouched', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      const message1 = {
        uuid: 'msg-1',
        type: 'user' as const,
        message: { role: 'user' as const, content: 'First' },
        timestamp: new Date().toISOString(),
      } as LoadedMessageDto;

      const message2 = {
        uuid: 'msg-2',
        type: 'assistant' as const,
        message: { role: 'assistant' as const, content: 'Second' },
        timestamp: new Date().toISOString(),
      } as LoadedMessageDto;

      act(() => {
        result.current.appendMessage(message1);
        result.current.appendMessage(message2);
      });

      act(() => {
        result.current.updateMessage('msg-1', { isStreaming: true });
      });

      expect(result.current.messages[0].isStreaming).toBe(true);
      expect(result.current.messages[1].isStreaming).toBeUndefined();
    });
  });

  describe('retry', () => {
    it('can retry a failed message', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      // Add initial message
      act(() => {
        result.current.addUserMessage('Test message');
      });

      const assistantMessageId = result.current.messages[1].uuid!;

      // Simulate failure
      act(() => {
        result.current.updateMessage(assistantMessageId, {
          isStreaming: false,
        });
      });

      // Clear streaming state
      act(() => {
        result.current.stop();
      });

      // Retry
      act(() => {
        result.current.retry(assistantMessageId);
      });

      // Should have sent message via bridge
      expect(bridge.send).toHaveBeenCalledWith(MessageType.SEND_MESSAGE, {
        content: 'Test message',
        context: [],
      });
    });

    it('retry removes the messages after the failed one', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      // Add multiple exchanges
      act(() => {
        result.current.addUserMessage('First');
      });

      // Manually end streaming to add second message
      act(() => {
        result.current.stop();
      });

      const firstAssistantId = result.current.messages[1].uuid!;

      // The retry should remove messages from the failed one onwards
      act(() => {
        result.current.retry(firstAssistantId);
      });

      // Messages should be truncated and new messages added
      expect(result.current.messages.length).toBeGreaterThanOrEqual(2);
    });
  });

  describe('callbacks', () => {
    it('calls onStreamStart when the stream starts', () => {
      const { bridge } = createMockBridge();
      const onStreamStart = vi.fn();
      const { result } = renderHook(() => useChatStream({ bridge, onStreamStart }));

      act(() => {
        result.current.addUserMessage('Test');
      });

      expect(onStreamStart).toHaveBeenCalledWith(result.current.streamingMessageId);
    });

    it('calls onStreamEnd when the stream ends', () => {
      const { bridge, emit } = createMockBridge();
      const onStreamEnd = vi.fn();
      const { result } = renderHook(() => useChatStream({ bridge, onStreamEnd }));

      act(() => {
        result.current.addUserMessage('Test');
      });

      const streamingId = result.current.streamingMessageId;

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'result' });
      });

      expect(onStreamEnd).toHaveBeenCalledWith(streamingId);
    });
  });

  describe('RAF throttling', () => {
    it('batches multiple text_delta events through RAF', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { delta: { type: 'text_delta', text: 'A' } } });
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { delta: { type: 'text_delta', text: 'B' } } });
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { delta: { type: 'text_delta', text: 'C' } } });
      });

      // Before RAF flush, content should not be updated yet
      // (Due to RAF batching, content accumulates in pendingDelta)

      act(() => {
        flushRAF();
      });

      // After RAF flush, all deltas should be accumulated
      const assistantMsg = result.current.messages[0];
      expect(assistantMsg.message?.content).toEqual([{ type: 'text', text: 'ABC' }]);
    });
  });

  describe('thinking token estimate & duration', () => {
    // Helper: open a thinking block at content index 0.
    function startThinkingBlock(emit: (t: string, p: Record<string, unknown>) => void) {
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'stream_event',
          event: { type: 'content_block_start', index: 0, content_block: { type: 'thinking', thinking: '' } },
        });
      });
    }

    it('applies estimatedTokens to the active thinking block on system/thinking_tokens', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      startThinkingBlock(emit);

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'system', subtype: 'thinking_tokens', estimated_tokens: 28, estimated_tokens_delta: 27 });
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { type: 'content_block_delta', index: 0, delta: { type: 'thinking_delta', thinking: 'The' } } });
        flushRAF();
      });

      const block = result.current.messages[0].message?.content as unknown as Array<Record<string, unknown>>;
      expect(block[0]).toMatchObject({ type: 'thinking', thinking: 'The', estimatedTokens: 28 });
    });

    it('keeps the last thinking_tokens value as the cumulative absolute value', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      startThinkingBlock(emit);

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'system', subtype: 'thinking_tokens', estimated_tokens: 28 });
        flushRAF();
      });
      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'system', subtype: 'thinking_tokens', estimated_tokens: 288 });
        flushRAF();
      });

      const block = result.current.messages[0].message?.content as unknown as Array<Record<string, unknown>>;
      expect(block[0]).toMatchObject({ estimatedTokens: 288 });
    });

    it('records durationMillis on the thinking block at content_block_stop', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      startThinkingBlock(emit);
      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { type: 'content_block_delta', index: 0, delta: { type: 'thinking_delta', thinking: 'done' } } });
        flushRAF();
      });
      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { type: 'content_block_stop', index: 0 } });
      });

      const block = result.current.messages[0].message?.content as unknown as Array<Record<string, unknown>>;
      expect(typeof block[0].durationMillis).toBe('number');
      expect(block[0].durationMillis as number).toBeGreaterThanOrEqual(0);
    });

    it('records durationMillis even when the assistant event arrives before content_block_stop (index ref reset regression guard)', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      startThinkingBlock(emit);
      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { type: 'content_block_delta', index: 0, delta: { type: 'thinking_delta', thinking: 'done' } } });
        flushRAF();
      });
      // Real CLI ordering: the `assistant` event (final blocks) lands BEFORE the
      // thinking content_block_stop and resets the active-block index refs.
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'assistant',
          message: { id: 'msg_1', content: [{ type: 'thinking', thinking: 'done' }] },
        });
      });
      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { type: 'content_block_stop', index: 0 } });
      });

      const block = result.current.messages[0].message?.content as unknown as Array<Record<string, unknown>>;
      expect(block[0]).toMatchObject({ type: 'thinking' });
      expect(typeof block[0].durationMillis).toBe('number');
    });
  });

  describe('contextWindowUsage', () => {
    // Measured (claude-opus-4-8[1m]): system/init.model === 'claude-opus-4-8[1m]',
    // the result event has no top-level model, and the modelUsage key equals init.model.
    const MODEL = 'claude-opus-4-8[1m]';

    it('looks up modelUsage by the system/init model key to apply contextWindow even without a top-level model on the result event', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'system', subtype: 'init', model: MODEL });
      });
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'assistant',
          message: {
            id: 'm1',
            role: 'assistant',
            content: [],
            usage: {
              input_tokens: 100,
              output_tokens: 5,
              cache_read_input_tokens: 200,
              cache_creation_input_tokens: 300,
            },
          },
        });
      });
      // No top-level model — only reachable through the modelUsage key
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'result',
          modelUsage: { [MODEL]: { contextWindow: 1_000_000, maxOutputTokens: 64_000 } },
        });
      });

      expect(result.current.contextWindowUsage).toEqual({
        totalTokens: 600,
        contextWindow: 1_000_000,
        maxOutputTokens: 64_000,
      });
    });

    it('matches the init model key exactly even with several modelUsage keys (no reliance on the single-key fallback)', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'system', subtype: 'init', model: MODEL });
      });
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'result',
          // Several models mixed (e.g. via subagents): an exact key match is needed without a top-level model
          modelUsage: {
            'claude-haiku-4-5': { contextWindow: 200_000, maxOutputTokens: 8_000 },
            [MODEL]: { contextWindow: 1_000_000, maxOutputTokens: 64_000 },
          },
        });
      });

      expect(result.current.contextWindowUsage?.contextWindow).toBe(1_000_000);
      expect(result.current.contextWindowUsage?.maxOutputTokens).toBe(64_000);
    });

    it('uses only the latest main-agent input across three turns and compaction', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));
      const usages = [
        { input_tokens: 100, cache_creation_input_tokens: 20_000, cache_read_input_tokens: 0, output_tokens: 10_000 },
        { input_tokens: 200, cache_creation_input_tokens: 1_000, cache_read_input_tokens: 30_000, output_tokens: 12_000 },
        { input_tokens: 300, cache_creation_input_tokens: 1_000, cache_read_input_tokens: 43_000, output_tokens: 15_000 },
        { input_tokens: 400, cache_creation_input_tokens: 2_000, cache_read_input_tokens: 5_000, output_tokens: 2_000 },
      ];
      act(() => emit(MessageType.CLI_EVENT, { type: 'system', subtype: 'init', model: MODEL }));
      for (const [index, usage] of usages.entries()) {
        act(() => {
          emit(MessageType.CLI_EVENT, {
            type: 'assistant',
            message: { id: `main-${index}`, role: 'assistant', content: [], usage },
          });
          emit(MessageType.CLI_EVENT, {
            type: 'assistant', parent_tool_use_id: `tool-${index}`,
            message: { id: `sub-${index}`, role: 'assistant', content: [], usage: { input_tokens: 180_000 } },
          });
          emit(MessageType.CLI_EVENT, {
            type: 'result',
            usage: { input_tokens: 500_000 * (index + 1) },
            modelUsage: { [MODEL]: { inputTokens: 500_000 * (index + 1), contextWindow: 200_000, maxOutputTokens: 64_000 } },
          });
        });
        expect(result.current.contextWindowUsage).toEqual({
          totalTokens: usage.input_tokens + usage.cache_creation_input_tokens + usage.cache_read_input_tokens,
          contextWindow: 200_000, maxOutputTokens: 64_000,
        });
      }
    });

    it('restores input usage from history and clears it when loading an empty session', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));
      act(() => result.current.loadMessages([{
        type: LoadedMessageType.Assistant, uuid: 'history-usage',
        message: {
          role: MessageRole.Assistant, content: [],
          usage: { input_tokens: 100, cache_creation_input_tokens: 200, cache_read_input_tokens: 300, output_tokens: 9_000 },
        },
      } as LoadedMessageDto]));
      expect(result.current.contextWindowUsage?.totalTokens).toBe(600);
      act(() => result.current.loadMessages([]));
      expect(result.current.contextWindowUsage).toBeNull();
    });

    it('keeps contextWindow at 0 before result (only assistant usage arrived) — no arbitrary 200k', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'system', subtype: 'init', model: MODEL });
      });
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'assistant',
          message: {
            id: 'm1',
            role: 'assistant',
            content: [],
            usage: { input_tokens: 500_000, output_tokens: 0 },
          },
        });
      });

      // modelUsage has not arrived yet, so the gauge must not be drawn (contextWindow 0).
      expect(result.current.contextWindowUsage?.totalTokens).toBe(500_000);
      expect(result.current.contextWindowUsage?.contextWindow).toBe(0);
    });
  });

  // The CLI streams a compact (auto-compact / `/compact`) boundary entry as a plain
  // `user` event carrying `isCompactSummary: true`. It can arrive after the assistant reply
  // that follows it, so appendMessage picks the insert position by timestamp. If the `user`
  // handler did not keep the original CLI timestamp, the ordering key would be lost and the
  // summary bubble would always sink to the end of the list (issue #220).
  describe('user event ordering (compact summary, issue #220)', () => {
    const COMPACT_TEXT =
      'This session is being continued from a previous conversation that ran out of context.';

    it('keeps the original CLI timestamp', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'user',
          uuid: 'compact-1',
          timestamp: '2026-07-24T11:41:57.478Z',
          isCompactSummary: true,
          message: { role: 'user', content: COMPACT_TEXT },
        });
      });

      expect(result.current.messages[0].timestamp).toBe('2026-07-24T11:41:57.478Z');
    });

    it('is inserted before a later assistant message that arrived first', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      // The assistant reply after the compaction arrives first.
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'assistant',
          timestamp: '2026-07-24T11:42:30.000Z',
          message: {
            id: 'm-after',
            role: 'assistant',
            content: [{ type: 'text', text: 'after compact' }],
          },
        });
      });

      // The compact summary user event arrives late (with an earlier timestamp).
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'user',
          uuid: 'compact-1',
          timestamp: '2026-07-24T11:41:57.478Z',
          isCompactSummary: true,
          message: { role: 'user', content: COMPACT_TEXT },
        });
      });

      // The summary must sit before the assistant reply, not at the end of the list.
      const types = result.current.messages.map(m => m.type);
      expect(types).toEqual([LoadedMessageType.User, LoadedMessageType.Assistant]);
      expect(result.current.messages[0].message?.content).toBe(COMPACT_TEXT);
    });

    it('keeps the compact marker fields (isCompactSummary/isVisibleInTranscriptOnly)', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'user',
          uuid: 'compact-1',
          timestamp: '2026-07-24T11:41:57.478Z',
          isCompactSummary: true,
          isVisibleInTranscriptOnly: true,
          message: { role: 'user', content: COMPACT_TEXT },
        });
      });

      expect(result.current.messages[0].isCompactSummary).toBe(true);
      expect(result.current.messages[0].isVisibleInTranscriptOnly).toBe(true);
    });

    it('falls back to the receive time for a user event without a timestamp', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      const before = Date.now();
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'user',
          uuid: 'no-ts',
          message: { role: 'user', content: 'no timestamp' },
        });
      });
      const after = Date.now();

      const ts = new Date(result.current.messages[0].timestamp!).getTime();
      expect(ts).toBeGreaterThanOrEqual(before);
      expect(ts).toBeLessThanOrEqual(after);
    });
  });

  // A message the user sends while streaming must stay where it was sent. One assistant turn
  // renders as a single element, so if the in-progress reply kept growing with each delta,
  // it would keep pushing the just-added user bubble down the screen (issue #220).
  describe('user message ordering while streaming (issue #220)', () => {
    it('shows it after the in-progress assistant bubble', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      // The first turn starts — the assistant bubble is streaming.
      act(() => {
        result.current.addUserMessage('first');
      });
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'stream_event',
          event: { delta: { type: 'text_delta', text: 'working...' } },
        });
      });
      act(() => flushRAF());

      expect(result.current.isStreaming).toBe(true);

      // The user sends a second message before the turn ends.
      act(() => {
        result.current.addUserMessage('mid-stream probe');
      });

      // The new user message must be at the very end of the list.
      const last = result.current.messages[result.current.messages.length - 1];
      expect(last.type).toBe(LoadedMessageType.User);
      expect(last.message?.content).toBe('mid-stream probe');
    });

    it('keeps subsequent deltas in the active reply while the follow-up is queued', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addUserMessage('first');
      });
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'stream_event',
          event: { delta: { type: 'text_delta', text: 'part one ' } },
        });
      });
      act(() => flushRAF());

      const beforeText = getTextContent(result.current.messages[1]);

      // The user sends a message mid-turn.
      act(() => {
        result.current.addUserMessage('Already?');
      });
      const userIndex = result.current.messages.length - 1;

      // The reply keeps streaming.
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'stream_event',
          event: { delta: { type: 'text_delta', text: 'part two' } },
        });
      });
      act(() => flushRAF());

      expect(getTextContent(result.current.messages[1])).toBe(beforeText + 'part two');
      expect(result.current.messages[1].isStreaming).toBe(true);
      expect(result.current.streamingMessageId).toBe(result.current.messages[1].uuid);
      expect(result.current.messages[userIndex].message?.content).toBe('Already?');
      expect(result.current.messages[userIndex].deliveryState).toBe('queued');
      expect(result.current.messages).toHaveLength(3);
    });

    it('updates a merged prompt and its attachments without disturbing the active reply', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));
      let firstId: string | undefined, secondId: string | undefined;
      act(() => { result.current.addUserMessage('active'); });
      const activeReply = result.current.streamingMessageId;
      act(() => {
        firstId = result.current.addUserMessage('B');
        secondId = result.current.addUserMessage('C');
      });
      act(() => {
        emit(MessageType.TASK_QUEUE_CHANGED, { limit: 1, tasks: [{ id: 'b', userMessageId: firstId, state: 'queued' }],
          changedTask: { userMessageId: secondId, state: 'cancelled', replacedBy: 'b' } });
        emit(MessageType.USER_MESSAGE_BROADCAST, { content: 'B\n\nC', userMessageId: firstId, deliveryState: 'queued', queueUpdated: true,
          attachments: [{ type: 'image', fileName: 'C.png', mimeType: 'image/png', base64: 'aW1hZ2U=' }] });
      });
      const merged = result.current.messages.find(row => row.uuid === firstId)!;
      expect(getTextContent(merged)).toBe('B\n\nC');
      expect(merged.message?.content).toMatchObject([{ type: 'text', text: 'B\n\nC' }, { type: 'image', source: { data: 'aW1hZ2U=' } }]);
      expect(result.current.messages.some(row => row.uuid === secondId)).toBe(false);
      expect(result.current.streamingMessageId).toBe(activeReply);
      act(() => { emit(MessageType.CLI_EVENT, { type: 'result', is_error: false }); });
      act(() => { emit(MessageType.USER_MESSAGE_BROADCAST, { content: 'B\n\nC', userMessageId: firstId, deliveryState: 'sent' }); });
      expect(getTextContent(result.current.messages[result.current.messages.length - 1])).toBe('B\n\nC');
      expect(result.current.messages.filter(row => row.uuid === firstId)).toHaveLength(1);
    });

    it('removes a merged-away send, preserves the active stream, then admits the remaining prompt after the completed reply', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));
      let oldId: string | undefined;
      let latestId: string | undefined;
      act(() => { result.current.addUserMessage('active'); });
      const activeReply = result.current.streamingMessageId;
      act(() => {
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { delta: { type: 'text_delta', text: 'still working' } } });
        oldId = result.current.addUserMessage('old');
        latestId = result.current.addUserMessage('latest');
        emit(MessageType.TASK_QUEUE_CHANGED, {
          limit: 1, tasks: [{ id: 'latest-task', userMessageId: latestId, state: 'queued' }],
          changedTask: { id: 'old-task', userMessageId: oldId, state: 'cancelled', replacedBy: 'latest-task' },
        });
        flushRAF();
      });
      expect(result.current.messages.some(message => message.uuid === oldId)).toBe(false);
      expect(result.current.streamingMessageId).toBe(activeReply);
      expect(getTextContent(result.current.messages.find(message => message.uuid === activeReply)!)).toBe('still working');
      // The active task may have more than one assistant message/tool round.
      act(() => { result.current.appendMessage({ type: LoadedMessageType.Assistant, uuid: 'final-part', message: { role: 'assistant', content: 'finished active' } } as LoadedMessageDto); });
      act(() => { emit(MessageType.CLI_EVENT, { type: 'result', is_error: false }); });
      act(() => { emit(MessageType.USER_MESSAGE_BROADCAST, { content: 'latest', userMessageId: latestId, deliveryState: 'sent' }); });
      expect(result.current.messages[result.current.messages.length - 1]).toMatchObject({ uuid: latestId, deliveryState: undefined });
      act(() => {
        emit(MessageType.USER_MESSAGE_BROADCAST, { content: 'latest', userMessageId: latestId, deliveryState: 'sent' });
        emit(MessageType.CLI_EVENT, { type: 'stream_event', event: { delta: { type: 'text_delta', text: 'reply to latest' } } });
        flushRAF();
      });
      expect(result.current.messages.filter(message => message.uuid === latestId)).toHaveLength(1);
      expect(getTextContent(result.current.messages[result.current.messages.length - 1])).toBe('reply to latest');
      expect(bridge.send).not.toHaveBeenCalled();
    });

    it('receives attachment-only queued sends from a peer and removes only the cancelled pending row', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));
      act(() => { result.current.addUserMessage('active'); });
      const activeReply = result.current.streamingMessageId;
      act(() => {
        emit(MessageType.USER_MESSAGE_BROADCAST, { content: '', userMessageId: 'peer-send', deliveryState: 'queued', attachments: [
          { type: 'image', fileName: 'diagram.png', mimeType: 'image/png', base64: 'aW1hZ2U=' },
          { type: 'file', fileName: 'code.ts', absolutePath: '/project/code.ts' },
        ] });
      });
      expect(result.current.messages[result.current.messages.length - 1]).toMatchObject({ uuid: 'peer-send', deliveryState: 'queued', context: [{ path: '/project/code.ts' }] });
      expect(result.current.messages[result.current.messages.length - 1]?.message?.content).toMatchObject([{ type: 'image', source: { data: 'aW1hZ2U=' } }]);
      act(() => { emit(MessageType.TASK_QUEUE_CHANGED, { limit: 1, tasks: [], changedTask: { userMessageId: 'peer-send', state: 'cancelled' } }); });
      expect(result.current.messages.some(message => message.uuid === 'peer-send')).toBe(false);
      expect(result.current.streamingMessageId).toBe(activeReply);
    });

    it('does not end the active stream when a queued admission fails', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));
      act(() => { result.current.addUserMessage('active'); });
      const activeReply = result.current.streamingMessageId;
      let queuedId: string | undefined;
      act(() => { queuedId = result.current.addUserMessage('queued'); });
      act(() => { result.current.reportSendError(new Error('Queue full'), queuedId); });
      expect(result.current.streamingMessageId).toBe(activeReply);
      expect(result.current.isStreaming).toBe(true);
      expect(result.current.error?.message).toBe('Queue full');
      expect(result.current.messages.some(message => message.uuid === queuedId)).toBe(false);
    });
  });

  describe('position of a message the CLI sends mid-turn (Stop hook feedback, issue #211)', () => {
    // The shape of the entry the real CLI emits after running a Stop hook.
    // Neither isCompactSummary nor isVisibleInTranscriptOnly — only isSynthetic is set.
    const STOP_HOOK_TEXT =
      'Stop hook feedback:\n[resume]: the goal remains in-progress, not complete.';

    const emitStopHookFeedback = (
      emit: (type: string, payload: Record<string, unknown>) => void,
      opts: { uuid: string; timestamp: string; text?: string },
    ) => {
      emit(MessageType.CLI_EVENT, {
        type: 'user',
        uuid: opts.uuid,
        timestamp: opts.timestamp,
        isSynthetic: true,
        message: { role: 'user', content: opts.text ?? STOP_HOOK_TEXT },
      });
    };

    it('is inserted at its CLI timestamp position even when it arrives late', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      // A message timed later than the hook feedback is already on screen.
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'user',
          uuid: 'later',
          timestamp: '2026-07-26T20:50:30.000Z',
          message: { role: 'user', content: 'next iteration' },
        });
      });

      // The hook feedback is timed earlier but arrives late.
      act(() => {
        emitStopHookFeedback(emit, {
          uuid: 'stop-1',
          timestamp: '2026-07-26T20:50:03.297Z',
        });
      });

      // It must sit in its chronological place (before), not at the very end.
      const contents = result.current.messages.map(m => m.message?.content);
      expect(contents).toEqual([STOP_HOOK_TEXT, 'next iteration']);
    });

    it('does not pile up at the bottom of the screen over repeated cycles', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      // Three iterations: each hook feedback is followed by the next turn's result.
      const cycles = [
        { hookTs: '2026-07-26T20:50:03.000Z', turnTs: '2026-07-26T20:50:10.000Z' },
        { hookTs: '2026-07-26T20:51:03.000Z', turnTs: '2026-07-26T20:51:10.000Z' },
        { hookTs: '2026-07-26T20:52:03.000Z', turnTs: '2026-07-26T20:52:10.000Z' },
      ];

      cycles.forEach((c, i) => {
        act(() => {
          emitStopHookFeedback(emit, {
            uuid: `stop-${i}`,
            timestamp: c.hookTs,
            text: `HOOK-${i}`,
          });
        });
        act(() => {
          emit(MessageType.CLI_EVENT, {
            type: 'user',
            uuid: `turn-${i}`,
            timestamp: c.turnTs,
            message: { role: 'user', content: `TURN-${i}` },
          });
        });
      });

      // The hook feedback alternates between the cycles instead of bunching up at the end.
      expect(result.current.messages.map(m => m.message?.content)).toEqual([
        'HOOK-0', 'TURN-0', 'HOOK-1', 'TURN-1', 'HOOK-2', 'TURN-2',
      ]);
    });

    it('does not let later deltas push the hook feedback down', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addUserMessage('go');
      });
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'stream_event',
          event: { delta: { type: 'text_delta', text: 'part one ' } },
        });
      });
      act(() => flushRAF());

      const assistantIndex = 1;
      const beforeText = getTextContent(result.current.messages[assistantIndex]);

      // Hook feedback arrives while the turn is still streaming.
      act(() => {
        emitStopHookFeedback(emit, {
          uuid: 'stop-mid',
          timestamp: new Date(Date.now() + 1000).toISOString(),
        });
      });
      const hookIndex = result.current.messages.length - 1;
      expect(getTextContent(result.current.messages[hookIndex])).toBe(STOP_HOOK_TEXT);

      // The reply keeps streaming.
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'stream_event',
          event: { delta: { type: 'text_delta', text: 'part two' } },
        });
      });
      act(() => flushRAF());

      // The bubble above the hook feedback stops growing; new text accumulates below it.
      expect(getTextContent(result.current.messages[assistantIndex])).toBe(beforeText);
      expect(getTextContent(result.current.messages[hookIndex])).toBe(STOP_HOOK_TEXT);
      const after = result.current.messages.slice(hookIndex + 1);
      expect(after.length).toBeGreaterThan(0);
      expect(getTextContent(after[after.length - 1])).toContain('part two');
    });

    it('does not split the assistant bubble on tool_result, which has no bubble of its own', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addUserMessage('go');
      });
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'stream_event',
          event: { delta: { type: 'text_delta', text: 'part one ' } },
        });
      });
      act(() => flushRAF());

      const assistantIndex = 1;
      expect(result.current.isStreaming).toBe(true);

      // Streaming must continue when the tool result arrives.
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'user',
          uuid: 'tr-1',
          timestamp: new Date(Date.now() + 1000).toISOString(),
          message: {
            role: 'user',
            content: [{ type: 'tool_result', tool_use_id: 'toolu_1', content: 'ok' }],
          },
        });
      });

      expect(result.current.isStreaming).toBe(true);

      // Later deltas keep accumulating in the original bubble (no split into a new bubble).
      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'stream_event',
          event: { delta: { type: 'text_delta', text: 'part two' } },
        });
      });
      act(() => flushRAF());

      expect(getTextContent(result.current.messages[assistantIndex])).toContain('part one');
      expect(getTextContent(result.current.messages[assistantIndex])).toContain('part two');
    });
  });

  // Commands the CLI only accepts as a control_request are not turns: the CLI
  // answers once with a control_response and never sends the `result` that ends
  // a turn. Echoing them through addUserMessage left a placeholder spinning
  // forever (#270).
  describe('control_request slash commands (#270)', () => {
    it('addCommandEcho turns on the progress indicator without creating a placeholder that waits for result', () => {
      const { bridge } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addCommandEcho('/reload-plugins');
      });

      expect(result.current.messages).toHaveLength(1);
      expect(result.current.messages[0].type).toBe(LoadedMessageType.User);
      expect(getTextContent(result.current.messages[0])).toBe('/reload-plugins');
      // Spins while the CLI works — the command is running, and that should show.
      expect(result.current.isStreaming).toBe(true);
      // But with no message bound to `result`, which never arrives for a
      // control_request. The control_response is what ends it.
      expect(result.current.streamingMessageId).toBeNull();
    });

    it('turns off the progress indicator when control_response arrives', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addCommandEcho('/reload-plugins');
      });
      expect(result.current.isStreaming).toBe(true);

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'control_response',
          response: {
            subtype: 'success',
            request_id: 'ai-bridge-cmd-reload_plugins-abc',
            response: { plugins: [{ name: 'omc' }], error_count: 0 },
          },
        });
      });

      expect(result.current.isStreaming).toBe(false);
    });

    it('renders control_response as an assistant message', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        result.current.addCommandEcho('/reload-plugins');
      });

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'control_response',
          response: {
            subtype: 'success',
            request_id: 'ai-bridge-cmd-reload_plugins-abc',
            response: { plugins: [{ name: 'omc' }], error_count: 0 },
          },
        });
      });

      const last = result.current.messages[result.current.messages.length - 1];
      expect(last.type).toBe(LoadedMessageType.Assistant);
      expect(getTextContent(last)).toContain('omc');
      expect(result.current.isStreaming).toBe(false);
    });

    it('ignores a control_response we did not send', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'control_response',
          response: {
            subtype: 'success',
            request_id: 'can_use_tool_42',
            response: { behavior: 'allow' },
          },
        });
      });

      expect(result.current.messages).toHaveLength(0);
    });
  });

  // The live stream and the JSONL file disagree on spelling. The CLI writes the
  // marker to disk as `isApiErrorMessage`, but emits it on stdout as
  // `is_api_error_message` — same message, same uuid, two spellings. Reading only
  // the camelCase one dropped the marker on the live path, so
  // `isLimitErrorMessage()` returned false and the usage-limit notice rendered as
  // ordinary text with no auto-resume button. Reloading the session re-read the
  // JSONL and the button appeared, which is exactly the "works after refresh"
  // symptom that was reported.
  describe('snake_case spelling of the API error marker (auto-resume button)', () => {
    // A usage-limit assistant event captured from real CLI stdout.
    const emitLimitNotice = (
      emit: (type: string, payload: Record<string, unknown>) => void,
    ) => {
      emit(MessageType.CLI_EVENT, {
        type: 'assistant',
        uuid: '563ce3f4-c5ed-4fb0-9bd2-3bcfbb1a1511',
        timestamp: '2026-08-18T17:41:12.737Z',
        session_id: '53b44151-c093-434e-8ef4-aaedca392ec3',
        parent_tool_use_id: null,
        error: 'rate_limit',
        is_api_error_message: true,
        message: {
          id: 'a084fc1d-595b-4575-bfff-d024f7754f27',
          role: 'assistant',
          model: '<synthetic>',
          type: 'message',
          stop_reason: 'stop_sequence',
          content: [
            { type: 'text', text: "You've hit your session limit · resets 5:10am (Asia/Seoul)" },
          ],
        },
      });
    };

    it('keeps is_api_error_message sent in snake_case as the marker', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => emitLimitNotice(emit));

      const last = result.current.messages[result.current.messages.length - 1];
      expect(last.isApiErrorMessage).toBe(true);
      expect(last.error).toBe('rate_limit');
    });

    it('identifies the usage-limit message by the kept marker', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => emitLimitNotice(emit));

      const last = result.current.messages[result.current.messages.length - 1];
      // If this check were false the message would not route to LimitReachedRenderer and the button could not appear.
      expect(isLimitErrorMessage(last)).toBe(true);
    });

    it('keeps working with the existing camelCase spelling', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'assistant',
          uuid: 'camel-1',
          isApiErrorMessage: true,
          apiErrorStatus: 429,
          error: 'rate_limit',
          message: {
            id: 'msg-camel',
            role: 'assistant',
            content: [{ type: 'text', text: "You've hit your session limit · resets 5:10am" }],
          },
        });
      });

      const last = result.current.messages[result.current.messages.length - 1];
      expect(last.isApiErrorMessage).toBe(true);
      expect(last.apiErrorStatus).toBe(429);
      expect(isLimitErrorMessage(last)).toBe(true);
    });

    it('keeps the marker the same way for an authentication failure', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'assistant',
          uuid: 'auth-1',
          error: 'authentication_failed',
          is_api_error_message: true,
          api_error_status: 401,
          message: {
            id: 'msg-auth',
            role: 'assistant',
            content: [{ type: 'text', text: 'Failed to authenticate' }],
          },
        });
      });

      const last = result.current.messages[result.current.messages.length - 1];
      expect(last.isApiErrorMessage).toBe(true);
      expect(last.apiErrorStatus).toBe(401);
      expect(isAuthErrorMessage(last)).toBe(true);
    });

    it('does not mistake an ordinary reply without the marker for a limit message', () => {
      const { bridge, emit } = createMockBridge();
      const { result } = renderHook(() => useChatStream({ bridge }));

      act(() => {
        emit(MessageType.CLI_EVENT, {
          type: 'assistant',
          uuid: 'plain-1',
          message: {
            id: 'msg-plain',
            role: 'assistant',
            content: [{ type: 'text', text: "You've hit your session limit · resets 5:10am" }],
          },
        });
      });

      const last = result.current.messages[result.current.messages.length - 1];
      expect(last.isApiErrorMessage).toBeUndefined();
      expect(isLimitErrorMessage(last)).toBe(false);
    });
  });
});

/**
 * A turn that runs tools does not end at `result`: the CLI keeps going and
 * emits a NEW assistant message per continuation, each with its own
 * `message.id`. The streaming placeholder, however, lives until `result`.
 *
 * Both messages therefore resolved to the same placeholder, and the second
 * payload replaced the first one's blocks instead of following them — taking
 * that turn's `tool_use` with it. The matching `tool_result` still arrived,
 * found no tool call to fold into, and rendered as a bubble with nothing in it,
 * one per overwritten turn (issue #232).
 *
 * The session logs attached to the issue are what pinned this down: streamed,
 * 14 standalone tool_results whose tool_use_id matched none of the 236 tool_use
 * blocks present; reloaded, the same 14 ids all present, each on its own
 * assistant entry. Same data, so nothing was lost in transport — only the live
 * assembly collapsed them.
 */
describe('useChatStream — one assistant entry per CLI message id (issue #232)', () => {
  function toolUseIdsIn(messages: LoadedMessage[]): string[] {
    return messages.flatMap(m => {
      const content = m.message?.content;
      if (!Array.isArray(content)) return [];
      return content
        .filter((b): b is typeof b & { id: string } => b.type === 'tool_use')
        .map(b => b.id);
    });
  }

  /**
   * Streams one assistant turn that calls a single tool, as the CLI does.
   *
   * `content_block_start` matters as much as the payload: it is what opens the
   * streaming placeholder, and the overwrite only happens while one is open. A
   * turn built from `message_start` + the final payload alone never reproduced
   * the bug, because the placeholder was already closed and the second turn
   * took the append path regardless.
   */
  function emitToolTurn(
    emit: (type: string, payload: Record<string, unknown>) => void,
    apiMessageId: string,
    toolUseId: string,
  ) {
    emit(MessageType.CLI_EVENT, {
      type: 'stream_event',
      event: { type: 'message_start', message: { id: apiMessageId } },
    });
    emit(MessageType.CLI_EVENT, {
      type: 'stream_event',
      event: {
        type: 'content_block_start',
        index: 0,
        content_block: { type: 'tool_use', id: toolUseId, name: 'Bash', input: {} },
      },
    });
    emit(MessageType.CLI_EVENT, {
      type: 'assistant',
      message: {
        id: apiMessageId,
        role: 'assistant',
        content: [{ type: 'tool_use', id: toolUseId, name: 'Bash', input: { command: 'ls' } }],
      },
    });
  }

  /**
   * A full turn: text streamed as deltas and confirmed by a payload, then a
   * tool call under the SAME message id — the shape the session logs show, where
   * one id spans several `assistant` events.
   */
  function emitTextThenToolTurn(
    emit: (type: string, payload: Record<string, unknown>) => void,
    apiMessageId: string,
    text: string,
    toolUseId: string,
  ) {
    emit(MessageType.CLI_EVENT, {
      type: 'stream_event',
      event: { type: 'message_start', message: { id: apiMessageId } },
    });
    emit(MessageType.CLI_EVENT, {
      type: 'stream_event',
      event: { type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } },
    });
    emit(MessageType.CLI_EVENT, {
      type: 'stream_event',
      event: { delta: { type: 'text_delta', text } },
    });
    flushRAF();
    emit(MessageType.CLI_EVENT, {
      type: 'assistant',
      message: { id: apiMessageId, role: 'assistant', content: [{ type: 'text', text }] },
    });
    emit(MessageType.CLI_EVENT, {
      type: 'stream_event',
      event: {
        type: 'content_block_start',
        index: 1,
        content_block: { type: 'tool_use', id: toolUseId, name: 'Bash', input: {} },
      },
    });
    emit(MessageType.CLI_EVENT, {
      type: 'assistant',
      message: {
        id: apiMessageId,
        role: 'assistant',
        content: [
          { type: 'text', text },
          { type: 'tool_use', id: toolUseId, name: 'Bash', input: { command: 'ls' } },
        ],
      },
    });
  }

  it('keeps an earlier turn\'s tool_use when the next turn arrives', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));

    // One `act`, as the CLI delivers it: the turns arrive back to back with no
    // render committed in between, which is the state the placeholder is open
    // in. Splitting them across two `act` calls lets React close the stream
    // first, and then the second turn appends no matter what — the bug cannot
    // reproduce and the test proves nothing.
    act(() => {
      emitToolTurn(emit, 'msg_first', 'toolu_first');
      emitToolTurn(emit, 'msg_second', 'toolu_second');
      flushRAF();
    });

    // Before the fix the second payload overwrote the first, leaving only
    // `toolu_second` — and stranding `toolu_first`'s result as an empty bubble.
    expect(toolUseIdsIn(result.current.messages)).toEqual(['toolu_first', 'toolu_second']);
  });

  it('keeps a direct usage-limit assistant event separate from the previous tool turn', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));

    act(() => {
      emitToolTurn(emit, 'msg_tool', 'toolu_before_limit');
      emit(MessageType.CLI_EVENT, {
        type: 'assistant',
        uuid: 'limit-entry',
        timestamp: '2026-09-03T19:03:20.766Z',
        session_id: 'session-with-limit',
        parent_tool_use_id: null,
        is_api_error_message: true,
        api_error_status: 429,
        error: 'rate_limit',
        message: {
          id: 'synthetic-limit-message',
          role: 'assistant',
          model: '<synthetic>',
          type: 'message',
          stop_reason: 'stop_sequence',
          content: [
            { type: 'text', text: "You've hit your session limit · resets 5:50am (Asia/Seoul)" },
          ],
        },
      });
      flushRAF();
    });

    const assistantEntries = result.current.messages.filter(
      m => m.type === LoadedMessageType.Assistant,
    );
    expect(assistantEntries).toHaveLength(2);
    expect(toolUseIdsIn(result.current.messages)).toEqual(['toolu_before_limit']);

    const limit = assistantEntries[1] as LoadedMessageDto;
    expect(getTextContent(limit)).toBe("You've hit your session limit · resets 5:50am (Asia/Seoul)");
    expect(isLimitErrorMessage(limit)).toBe(true);
  });

  it('gives each CLI message id its own entry, so a tool_result finds its call', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));

    // Five continuations of one turn, the shape the reported session had.
    const ids = ['a', 'b', 'c', 'd', 'e'];
    act(() => {
      ids.forEach(id => emitToolTurn(emit, `msg_${id}`, `toolu_${id}`));
      flushRAF();
    });

    expect(toolUseIdsIn(result.current.messages)).toEqual(ids.map(id => `toolu_${id}`));

    // Every tool_result now has a tool_use to fold into — the property whose
    // absence *is* the empty bubble.
    const present = new Set(toolUseIdsIn(result.current.messages));
    ids.forEach(id => expect(present.has(`toolu_${id}`)).toBe(true));
  });

  it('does not repeat text when a message spans several assistant events', () => {
    // The first attempt at this fix sealed on the `assistant` payload instead of
    // `message_start`. By then the message's deltas were already in the entry,
    // so the next payload re-added the same text under a fresh entry and every
    // line of the reply appeared twice on screen. Sealing on `message_start` —
    // before any delta of the new message arrives — is what keeps each block in
    // exactly one entry.
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));

    act(() => {
      emitTextThenToolTurn(emit, 'msg_first', 'HELLO', 'toolu_first');
      emitTextThenToolTurn(emit, 'msg_second', 'WORLD', 'toolu_second');
      flushRAF();
    });

    const texts = result.current.messages.flatMap(m => {
      const content = m.message?.content;
      if (!Array.isArray(content)) return [];
      return content
        .filter((b): b is typeof b & { text: string } => b.type === 'text')
        .map(b => b.text)
        .filter(t => t !== '');
    });

    expect(texts).toEqual(['HELLO', 'WORLD']);
    // Both tool calls survive too — the defect this fix exists for.
    expect(toolUseIdsIn(result.current.messages)).toEqual(['toolu_first', 'toolu_second']);
  });

  it('does not split a turn whose deltas keep arriving under one message id', () => {
    // The seal keys on the id CHANGING, not on every assistant event. Text
    // deltas and their final payload all carry one id, and splitting there
    // would scatter a single reply across several bubbles.
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));

    act(() => {
      emit(MessageType.CLI_EVENT, {
        type: 'stream_event',
        event: { type: 'message_start', message: { id: 'msg_same' } },
      });
      emit(MessageType.CLI_EVENT, {
        type: 'stream_event',
        event: { delta: { type: 'text_delta', text: 'first' } },
      });
      emit(MessageType.CLI_EVENT, {
        type: 'stream_event',
        event: { delta: { type: 'text_delta', text: ' and second' } },
      });
      emit(MessageType.CLI_EVENT, {
        type: 'assistant',
        message: {
          id: 'msg_same',
          role: 'assistant',
          content: [{ type: 'text', text: 'first and second' }],
        },
      });
      flushRAF();
    });

    const assistantEntries = result.current.messages.filter(
      m => m.type === LoadedMessageType.Assistant,
    );
    expect(assistantEntries).toHaveLength(1);
    expect(getTextContent(assistantEntries[0] as LoadedMessageDto)).toContain('first and second');
  });
});

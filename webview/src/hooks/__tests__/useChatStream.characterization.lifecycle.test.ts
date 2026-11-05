import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { useChatStream } from '@/hooks/useChatStream';
import { ContextType, LoadedMessageDto, getTextContent, type Context } from '@/types';
import { LoadedMessageType } from '@/dto/common';
import { MessageType } from '@/shared';
import { createMockBridge, cli, streamEvent, installRafStub } from './chatStreamHarness';

const raf = installRafStub();
beforeEach(() => raf.reset());

const textDelta = (text: string) => ({ type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text } });

describe('useChatStream characterization: resets, interrupts, session switch, errors', () => {
  it('C8 seal: a mid-turn entry with its own bubble closes the reply but not the turn', () => {
    const { bridge, emit } = createMockBridge();
    const onStreamStart = vi.fn();
    const onStreamEnd = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, onStreamStart, onStreamEnd }));
    act(() => {
      result.current.addUserMessage('go');
      streamEvent(emit, { type: 'message_start', message: { id: 'api-1' } });
      streamEvent(emit, textDelta('before '));
    });
    const first = result.current.streamingMessageId!;
    act(() => {
      streamEvent(emit, textDelta('hook'));
      cli(emit, { type: 'user', uuid: 'hook-feedback', message: { role: 'user', content: 'Stop hook says continue' } });
    });
    // The buffered delta was flushed into the sealed reply before it closed.
    expect(getTextContent(result.current.messages.find(m => m.uuid === first)!)).toBe('before hook');
    expect(result.current.messages.find(m => m.uuid === first)?.isStreaming).toBe(false);
    expect(result.current.streamingMessageId).toBeNull();
    expect(result.current.isStreaming).toBe(true);
    expect(onStreamEnd).not.toHaveBeenCalled();
    expect(raf.pendingFrames()).toBe(1);

    act(() => {
      streamEvent(emit, { type: 'message_start', message: { id: 'api-1' } });
      streamEvent(emit, textDelta('after'));
    });
    act(() => raf.flushRAF());
    const second = result.current.streamingMessageId!;
    expect(second).not.toBe(first);
    expect(onStreamStart.mock.calls.map(call => call[0])).toEqual([first, second]);
    expect(result.current.messages.map(m => m.uuid)).toEqual([expect.any(String), first, 'hook-feedback', second]);
    expect(getTextContent(result.current.messages[3])).toBe('after');
  });

  it('C9 end: stop() flushes the buffered delta, cancels the frame and closes the reply once', () => {
    const { bridge, emit } = createMockBridge();
    const onStreamEnd = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, onStreamEnd }));
    act(() => {
      result.current.addUserMessage('go');
      streamEvent(emit, textDelta('partial answer'));
      cli(emit, { type: 'system', subtype: 'api_retry', attempt: 1 });
    });
    const reply = result.current.streamingMessageId!;
    expect(raf.pendingFrames()).toBe(1);
    expect(result.current.apiRetry).not.toBeNull();
    act(() => result.current.stop());
    // The synchronous flush already cleared the frame id, so the queued frame is
    // not cancelled; when it runs it finds nothing left to apply.
    expect(raf.pendingFrames()).toBe(1);
    expect(onStreamEnd).toHaveBeenCalledTimes(1);
    expect(onStreamEnd).toHaveBeenCalledWith(reply);
    expect(result.current).toMatchObject({ isStreaming: false, streamingMessageId: null, apiRetry: null });
    const closed = result.current.messages.find(m => m.uuid === reply)!;
    expect(closed.isStreaming).toBe(false);
    expect(getTextContent(closed)).toBe('partial answer');
    const afterStop = result.current.messages;
    act(() => raf.flushRAF());
    expect(result.current.messages).toBe(afterStop);

    // A stray delta after the stop opens a new reply instead of reviving the stopped one.
    act(() => { streamEvent(emit, textDelta('late')); });
    act(() => raf.flushRAF());
    expect(result.current.streamingMessageId).not.toBe(reply);
    expect(getTextContent(result.current.messages.find(m => m.uuid === reply)!)).toBe('partial answer');
    expect(getTextContent(result.current.messages[result.current.messages.length - 1])).toBe('late');
  });

  it('C10 resetStreamState: drops the buffer without flushing or ending, and clears the per-session status', () => {
    const { bridge, emit } = createMockBridge();
    const onStreamEnd = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, onStreamEnd }));
    act(() => {
      cli(emit, { type: 'system', subtype: 'init', model: 'claude-test' });
      emit(MessageType.API_RECOVERY_STATUS, { phase: 'waiting', attempt: 1 });
      emit(MessageType.CONTEXT_BUDGET, { totalTokens: 10, contextWindow: 100, maxOutputTokens: 5 });
      emit(MessageType.SERVICE_ERROR, { error: 'earlier failure' });
    });
    act(() => {
      result.current.addUserMessage('go');
      streamEvent(emit, textDelta('lost'));
      cli(emit, { type: 'system', subtype: 'api_retry', attempt: 1 });
    });
    const reply = result.current.streamingMessageId!;
    act(() => result.current.resetStreamState());
    expect(raf.pendingFrames()).toBe(0);
    expect(onStreamEnd).not.toHaveBeenCalled();
    expect(result.current).toMatchObject({
      isStreaming: false, streamingMessageId: null, apiRecoveryStatus: null, apiRetry: null, contextWindowUsage: null,
    });
    // Not part of this set: messages (the open reply keeps its flag), error and process-level init.
    const left = result.current.messages.find(m => m.uuid === reply)!;
    expect(left.isStreaming).toBe(true);
    expect(getTextContent(left)).toBe('');
    expect(result.current.error).toBeNull();
    expect(result.current.systemInit).toMatchObject({ subtype: 'init', model: 'claude-test' });
  });

  it('C11 session switch: clear + reset + load replaces the transcript; a late result of the old turn changes nothing', () => {
    const { bridge, emit } = createMockBridge();
    const onStreamEnd = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, onStreamEnd }));
    act(() => { result.current.addCommandEcho('/btw note'); });
    act(() => {
      result.current.addUserMessage('old session');
      streamEvent(emit, textDelta('old reply'));
      emit(MessageType.AUTH_ERROR_DIAGNOSIS, { envApiKeys: ['ANTHROPIC_API_KEY'], message: 'env key' });
    });
    const history = [
      { type: LoadedMessageType.User, uuid: 'h1', message: { role: 'user', content: 'new session question' } },
      { type: LoadedMessageType.Assistant, uuid: 'h2', message: { role: 'assistant', content: [{ type: 'text', text: 'answer' }],
        usage: { input_tokens: 100, cache_creation_input_tokens: 20, cache_read_input_tokens: 3, output_tokens: 9 } } },
    ] as LoadedMessageDto[];
    act(() => {
      result.current.clearMessages();
      result.current.resetStreamState();
      result.current.loadMessages(history);
    });
    expect(result.current.messages.map(m => m.uuid)).toEqual(['h1', 'h2']);
    expect(result.current.messages[1]).toBeInstanceOf(LoadedMessageDto);
    expect(result.current.contextWindowUsage).toEqual({ totalTokens: 123, contextWindow: 0, maxOutputTokens: 0 });
    expect(result.current.authDiagnosis).toBeNull();
    expect(result.current.isStreaming).toBe(false);

    act(() => { raf.flushRAF(); cli(emit, { type: 'result', subtype: 'success' }); });
    expect(onStreamEnd).not.toHaveBeenCalled();
    expect(result.current.messages.map(m => m.uuid)).toEqual(['h1', 'h2']);

    // The pending control request was part of the reset: a follow-up during the next turn queues.
    act(() => { result.current.addUserMessage('first'); });
    let second: string | undefined;
    act(() => { second = result.current.addUserMessage('second'); });
    expect(result.current.messages.find(m => m.uuid === second)?.deliveryState).toBe('queued');
  });

  it('C12 errors: service error shapes, result errors and the auth diagnosis', () => {
    const { bridge, emit } = createMockBridge();
    const onError = vi.fn();
    const onStreamEnd = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, onError, onStreamEnd }));
    act(() => { result.current.addUserMessage('go'); });
    act(() => emit(MessageType.SERVICE_ERROR, { error: 'spawn ENOENT' }));
    expect(result.current.error?.message).toBe('Service error: spawn ENOENT');
    expect(result.current.isStreaming).toBe(false);
    expect(onStreamEnd).toHaveBeenCalledTimes(1);
    act(() => emit(MessageType.SERVICE_ERROR, {}));
    expect(result.current.error?.message).toBe('Service error: Unknown service error');
    expect(onStreamEnd).toHaveBeenCalledTimes(1);

    act(() => { result.current.addUserMessage('again'); });
    expect(result.current.error).toBeNull();
    act(() => cli(emit, { type: 'result', subtype: 'error_during_execution', is_error: true, error: { code: 'X' } }));
    expect(result.current.error?.message).toBe('Unknown error');
    act(() => cli(emit, { type: 'result', error: { message: 'Model overloaded' } }));
    expect(result.current.error?.message).toBe('Model overloaded');
    expect(onError.mock.calls.map(call => (call[0] as Error).message)).toEqual([
      'Service error: spawn ENOENT', 'Service error: Unknown service error', 'Unknown error', 'Model overloaded',
    ]);

    act(() => emit(MessageType.AUTH_ERROR_DIAGNOSIS, { envApiKeys: [], message: 'none' }));
    expect(result.current.authDiagnosis).toBeNull();
    act(() => emit(MessageType.AUTH_ERROR_DIAGNOSIS, { envApiKeys: ['ANTHROPIC_API_KEY'], message: 'env key wins' }));
    expect(result.current.authDiagnosis).toEqual({ envApiKeys: ['ANTHROPIC_API_KEY'], message: 'env key wins' });
    act(() => result.current.clearError());
    expect(result.current.error).toBeNull();
    expect(result.current.authDiagnosis).toBeNull();
  });

  it('C13 reportSendError ends the turn its own send started and keeps that row', () => {
    const { bridge } = createMockBridge();
    const onError = vi.fn();
    const onStreamEnd = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, onError, onStreamEnd }));
    let own: string | undefined;
    act(() => { own = result.current.addUserMessage('rejected'); });
    const reply = result.current.streamingMessageId;
    const failure = new Error('Admission refused');
    act(() => result.current.reportSendError(failure, own));
    expect(result.current.error).toBe(failure);
    expect(onError).toHaveBeenCalledWith(failure);
    expect(onStreamEnd).toHaveBeenCalledWith(reply);
    expect(result.current.isStreaming).toBe(false);
    expect(result.current.messages.some(m => m.uuid === own)).toBe(true);

    // Without an id it is treated as the turn's own failure too.
    act(() => { result.current.addUserMessage('next'); });
    act(() => result.current.reportSendError(new Error('No bridge')));
    expect(result.current.isStreaming).toBe(false);
    expect(onError).toHaveBeenCalledTimes(2);
  });

  it('reportSendError can discard a refused regeneration: no banner, and its optimistic row goes away', () => {
    const { bridge } = createMockBridge();
    const onError = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, onError }));
    let own: string | undefined;
    act(() => { own = result.current.addUserMessage('again'); });
    act(() => result.current.reportSendError(new Error('Only the last reply can be regenerated.'), own, true));
    expect(result.current.error).toBeNull();
    expect(onError).not.toHaveBeenCalled();
    expect(result.current.isStreaming).toBe(false);
    expect(result.current.messages.some(m => m.uuid === own)).toBe(false);
  });

  it('reportSendError shows nothing for a refused regeneration that has no optimistic row (images only)', () => {
    const { bridge } = createMockBridge();
    const onError = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, onError }));
    act(() => result.current.reportSendError(new Error('refused'), undefined, true));
    expect(result.current.error).toBeNull();
    expect(onError).not.toHaveBeenCalled();
  });

  it('C14 retry resends the user prompt through the latest send and ends the turn when the send rejects', async () => {
    const { bridge } = createMockBridge();
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      const { result, rerender } = renderHook(({ send }) => useChatStream({ bridge: { ...bridge, send } }), {
        initialProps: { send: bridge.send },
      });
      const context: Context[] = [{ type: ContextType.File, path: '/a.ts', content: 'a.ts' }];
      act(() => { result.current.addUserMessage('try me', context); });
      act(() => { result.current.stop(); });
      const failedReply = result.current.messages[1].uuid!;
      const rejection = new Error('socket closed');
      const latestSend = vi.fn().mockRejectedValue(rejection);
      rerender({ send: latestSend });
      await act(async () => { result.current.retry(failedReply); });
      expect(bridge.send).not.toHaveBeenCalled();
      expect(latestSend).toHaveBeenCalledWith(MessageType.SEND_MESSAGE, {
        content: 'try me', context,
      });
      expect(result.current.error).toBe(rejection);
      expect(result.current.isStreaming).toBe(false);
      // Everything from the failed reply on is dropped; the prompt is added again
      // below the original one, with a fresh reply that the rejection closed.
      expect(result.current.messages.map(m => m.type)).toEqual(['user', 'user', 'assistant']);
      expect(getTextContent(result.current.messages[1])).toBe('try me');
      expect(result.current.messages[1].context).toEqual(context);
      expect(result.current.messages[2].uuid).not.toBe(failedReply);
      expect(result.current.messages[2].isStreaming).toBe(false);
    } finally {
      error.mockRestore();
    }
  });

  it('C15 STREAM_END closes only an open reply; SEND_RECORDED tags the matching locally minted send', () => {
    const { bridge, emit } = createMockBridge();
    const onStreamEnd = vi.fn();
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    try {
      const { result } = renderHook(() => useChatStream({ bridge, onStreamEnd }));
      act(() => emit(MessageType.STREAM_END, {}));
      expect(onStreamEnd).not.toHaveBeenCalled();
      act(() => { result.current.addUserMessage('  same text  '); });
      act(() => { streamEvent(emit, textDelta('unfinished')); });
      act(() => emit(MessageType.STREAM_END, {}));
      expect(onStreamEnd).toHaveBeenCalledTimes(1);
      expect(result.current.isStreaming).toBe(false);
      expect(getTextContent(result.current.messages[1])).toBe('unfinished');

      act(() => result.current.appendMessage({ type: LoadedMessageType.User, uuid: 'from-transcript',
        timestamp: '2999-01-01T00:00:00.000Z', message: { role: 'user', content: 'same text' } } as LoadedMessageDto));
      act(() => emit(MessageType.SEND_RECORDED, { uuid: 'cli-1', canRewind: true, text: 'same text' }));
      const local = result.current.messages[0];
      expect(local).toMatchObject({ cliUuid: 'cli-1', canRewind: true });
      expect(result.current.messages.find(m => m.uuid === 'from-transcript')?.cliUuid).toBeUndefined();
      const snapshot = result.current.messages;
      act(() => emit(MessageType.SEND_RECORDED, { uuid: 'cli-2', text: 'same text' }));
      act(() => emit(MessageType.SEND_RECORDED, { uuid: 'cli-3', text: '   ' }));
      act(() => emit(MessageType.SEND_RECORDED, { text: 'same text' }));
      expect(result.current.messages).toBe(snapshot);
    } finally {
      warn.mockRestore();
    }
  });
});

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { StrictMode, type ReactNode } from 'react';
import { renderHook, act } from '@testing-library/react';
import { useChatStream, type UseChatStreamReturn } from '@/hooks/useChatStream';
import type { LoadedMessageDto } from '@/types';
import { MessageType } from '@/shared';
import { createMockBridge, cli, streamEvent, installRafStub, type MockBridge } from './chatStreamHarness';

const raf = installRafStub();
beforeEach(() => raf.reset());

const CHANNELS = [
  MessageType.API_RECOVERY_STATUS,
  MessageType.CONTEXT_BUDGET,
  MessageType.CLI_EVENT,
  MessageType.ENGINE_EVENT,
  MessageType.SERVICE_ERROR,
  MessageType.AUTH_ERROR_DIAGNOSIS,
  MessageType.TASK_QUEUE_CHANGED,
  MessageType.USER_MESSAGE_BROADCAST,
  MessageType.STREAM_END,
  MessageType.SEND_RECORDED,
];

type Actions = { [K in keyof UseChatStreamReturn as UseChatStreamReturn[K] extends (...args: never[]) => unknown ? K : never]: UseChatStreamReturn[K] };
const ACTION_NAMES = [
  'addUserMessage', 'addCommandEcho', 'clearMessages', 'loadMessages', 'prependOlderMessages', 'appendMessage',
  'updateMessage', 'retry', 'stop', 'reportSendError', 'clearError', 'resetStreamState',
] as const satisfies ReadonlyArray<keyof Actions>;
const actionsOf = (value: UseChatStreamReturn) => Object.fromEntries(ACTION_NAMES.map(name => [name, value[name]]));

describe('useChatStream characterization: wiring', () => {
  it('C16 subscribes each channel once per subscribe function and keeps its actions stable', () => {
    const first = createMockBridge();
    const { result, rerender, unmount } = renderHook(({ bridge }: { bridge: MockBridge['bridge'] }) => useChatStream({ bridge }), {
      initialProps: { bridge: first.bridge },
    });
    expect(first.bridge.subscribe.mock.calls.map(call => call[0])).toEqual(CHANNELS);

    // A new bridge object with the same subscribe does not resubscribe.
    rerender({ bridge: { ...first.bridge, isConnected: false, send: vi.fn<MockBridge['bridge']['send']>() } });
    expect(first.bridge.subscribe).toHaveBeenCalledTimes(CHANNELS.length);

    act(() => { result.current.addUserMessage('go'); });
    const streaming = actionsOf(result.current);
    act(() => { streamEvent(first.emit, { type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: 'x' } }); });
    act(() => raf.flushRAF());
    expect(actionsOf(result.current)).toEqual(streaming);
    for (const name of ACTION_NAMES) expect(result.current[name]).toBe(streaming[name]);

    act(() => cli(first.emit, { type: 'result', subtype: 'success' }));
    const changed = ACTION_NAMES.filter(name => result.current[name] !== streaming[name]);
    expect(changed).toEqual(['addUserMessage', 'retry']);

    // A different subscribe function moves every subscription over.
    const second = createMockBridge();
    rerender({ bridge: second.bridge });
    expect(second.bridge.subscribe.mock.calls.map(call => call[0])).toEqual(CHANNELS);
    for (const channel of CHANNELS) {
      expect(first.liveHandlerCount(channel)).toBe(0);
      expect(second.liveHandlerCount(channel)).toBe(1);
    }

    act(() => { result.current.addUserMessage('again'); });
    act(() => { streamEvent(second.emit, { type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: 'y' } }); });
    expect(raf.pendingFrames()).toBe(1);
    unmount();
    expect(raf.pendingFrames()).toBe(0);
    for (const channel of CHANNELS) expect(second.liveHandlerCount(channel)).toBe(0);
  });

  describe('C17 StrictMode', () => {
    beforeEach(() => {
      vi.useFakeTimers({ toFake: ['Date'] });
      vi.setSystemTime(new Date('2026-10-24T10:00:00.000Z'));
    });
    afterEach(() => vi.useRealTimers());

    function runTurns(wrapper?: (props: { children: ReactNode }) => ReactNode) {
      const { bridge, emit, liveHandlerCount } = createMockBridge();
      const onStreamStart = vi.fn();
      const onStreamEnd = vi.fn();
      const { result } = renderHook(() => useChatStream({ bridge, onStreamStart, onStreamEnd }), { wrapper });
      const handlerCounts = CHANNELS.map(liveHandlerCount);
      act(() => {
        result.current.addUserMessage('first');
        streamEvent(emit, { type: 'message_start', message: { id: 'api-1' } });
        streamEvent(emit, { type: 'content_block_start', index: 0, content_block: { type: 'thinking', thinking: '' } });
        streamEvent(emit, { type: 'content_block_delta', index: 0, delta: { type: 'thinking_delta', thinking: 'hmm' } });
      });
      act(() => raf.flushRAF());
      act(() => {
        streamEvent(emit, { type: 'content_block_stop', index: 0 });
        streamEvent(emit, { type: 'content_block_start', index: 1, content_block: { type: 'text', text: '' } });
        streamEvent(emit, { type: 'content_block_delta', index: 1, delta: { type: 'text_delta', text: 'one ' } });
        streamEvent(emit, { type: 'content_block_delta', index: 1, delta: { type: 'text_delta', text: 'two' } });
        cli(emit, { type: 'user', uuid: 'hook', timestamp: '2026-10-24T10:00:01.000Z', message: { role: 'user', content: 'hook note' } });
        streamEvent(emit, { type: 'content_block_delta', index: 1, delta: { type: 'text_delta', text: ' three' } });
      });
      act(() => raf.flushRAF());
      act(() => {
        cli(emit, { type: 'assistant', message: { id: 'api-1', role: 'assistant', content: [{ type: 'text', text: 'three' }],
          usage: { input_tokens: 7 } } });
        cli(emit, { type: 'result', subtype: 'success' });
      });
      act(() => { result.current.addUserMessage('second'); });
      act(() => { streamEvent(emit, { type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: 'reply' } }); });
      act(() => raf.flushRAF());
      act(() => cli(emit, { type: 'result', subtype: 'success' }));
      const ids = new Map<string, string>();
      const normalize = (messages: LoadedMessageDto[]) => JSON.parse(JSON.stringify(messages, (key, value) => {
        if (key === 'uuid' && typeof value === 'string' && value.startsWith('msg-')) {
          if (!ids.has(value)) ids.set(value, `local-${ids.size}`);
          return ids.get(value);
        }
        return value;
      })) as unknown;
      return {
        subscribeCalls: bridge.subscribe.mock.calls.length,
        observed: {
          messages: normalize(result.current.messages),
          handlerCounts,
          starts: onStreamStart.mock.calls.length,
          ends: onStreamEnd.mock.calls.length,
          usage: result.current.contextWindowUsage,
          isStreaming: result.current.isStreaming,
        },
      };
    }

    it('C17 a StrictMode mount streams exactly what a plain mount streams, with one live handler per channel', () => {
      const plain = runTurns();
      raf.reset();
      const strict = runTurns(({ children }) => <StrictMode>{children}</StrictMode>);
      // StrictMode really ran its mount, unmount, mount cycle.
      expect(plain.subscribeCalls).toBe(CHANNELS.length);
      expect(strict.subscribeCalls).toBe(2 * CHANNELS.length);
      expect(strict.observed.handlerCounts).toEqual(CHANNELS.map(() => 1));
      expect(strict.observed).toEqual(plain.observed);
      expect(plain.observed.starts).toBe(3);
      expect(plain.observed.ends).toBe(2);
    });
  });
});

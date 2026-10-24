import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { useChatStream } from '@/hooks/useChatStream';
import { LoadedMessageDto, getTextContent } from '@/types';
import { LoadedMessageType } from '@/dto/common';
import { createMockBridge, cli, streamEvent, installRafStub } from './chatStreamHarness';

const raf = installRafStub();
beforeEach(() => raf.reset());

describe('useChatStream characterization: streamed events', () => {
  it('C1 evolves one assistant entry through thinking, text and tool deltas, then takes the final payload', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));
    act(() => {
      result.current.addUserMessage('explain');
      streamEvent(emit, { type: 'message_start', message: { id: 'api-1' } });
      streamEvent(emit, { type: 'content_block_start', index: 0, content_block: { type: 'thinking', thinking: '' } });
      streamEvent(emit, { type: 'content_block_delta', index: 0, delta: { type: 'thinking_delta', thinking: 'Let me ' } });
      streamEvent(emit, { type: 'content_block_delta', index: 0, delta: { type: 'thinking_delta', thinking: 'think' } });
      cli(emit, { type: 'system', subtype: 'thinking_tokens', estimated_tokens: 42 });
    });
    act(() => raf.flushRAF());
    const reply = () => result.current.messages[1];
    expect(reply().message?.content).toEqual([{ type: 'thinking', thinking: 'Let me think', estimatedTokens: 42 }]);

    act(() => {
      streamEvent(emit, { type: 'content_block_stop', index: 0 });
      streamEvent(emit, { type: 'content_block_start', index: 1, content_block: { type: 'text', text: '' } });
      streamEvent(emit, { type: 'content_block_delta', index: 1, delta: { type: 'text_delta', text: 'Hello ' } });
      streamEvent(emit, { type: 'content_block_delta', index: 1, delta: { type: 'text_delta', text: 'world' } });
      streamEvent(emit, { type: 'content_block_start', index: 2, content_block: { type: 'tool_use', id: 'tool-1', name: 'Read', input: {} } });
      streamEvent(emit, { type: 'content_block_delta', index: 2, delta: { type: 'input_json_delta', partial_json: '{"file_path":' } });
      streamEvent(emit, { type: 'content_block_delta', index: 2, delta: { type: 'tool_use_delta', partial_json: '"/a.ts"}' } });
    });
    act(() => raf.flushRAF());
    const streamed = reply().message?.content as unknown as Array<Record<string, unknown>>;
    expect(streamed.map(block => block.type)).toEqual(['thinking', 'text', 'tool_use']);
    expect(streamed[0].durationMillis).toEqual(expect.any(Number));
    expect(streamed[1]).toEqual({ type: 'text', text: 'Hello world' });
    expect(streamed[2]).toEqual({ type: 'tool_use', id: 'tool-1', name: 'Read', input: { file_path: '/a.ts' } });
    expect(reply().isStreaming).toBe(true);

    const finalBlocks = [
      { type: 'thinking', thinking: 'Let me think', signature: 'sig' },
      { type: 'text', text: 'Hello world' },
      { type: 'tool_use', id: 'tool-1', name: 'Read', input: {} },
    ];
    act(() => {
      streamEvent(emit, { type: 'content_block_stop', index: 2 });
      cli(emit, { type: 'assistant', message: { id: 'api-1', role: 'assistant', content: finalBlocks } });
    });
    expect(reply()).toMatchObject({ type: 'assistant', message_id: 'api-1', isStreaming: false });
    expect(reply().message?.content).toEqual([
      finalBlocks[0],
      finalBlocks[1],
      { type: 'tool_use', id: 'tool-1', name: 'Read', input: { file_path: '/a.ts' } },
    ]);
    expect(result.current.isStreaming).toBe(true);

    act(() => cli(emit, { type: 'result', subtype: 'success' }));
    expect(result.current.isStreaming).toBe(false);
    expect(result.current.streamingMessageId).toBeNull();
    expect(result.current.messages).toHaveLength(2);
  });

  it('C2 turns sub-agent assistant/user events and progress events into progress entries, ordered by timestamp', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));
    const inner = { id: 'sub-api', role: 'assistant', content: [{ type: 'tool_use', id: 'sub-tool', name: 'Grep', input: { pattern: 'x' } }] };
    act(() => {
      cli(emit, { type: 'assistant', uuid: 'sub-a', timestamp: '2026-10-24T10:00:02.000Z', parent_tool_use_id: 'task-1', message: inner });
      cli(emit, { type: 'user', uuid: 'sub-u', timestamp: '2026-10-24T10:00:03.000Z', parent_tool_use_id: 'task-1',
        message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: 'sub-tool', content: 'hit' }] } });
      cli(emit, { type: 'progress', uuid: 'prog-1', parentToolUseID: 'task-1', timestamp: '2026-10-24T10:00:01.000Z',
        data: { type: 'hook_progress', message: { type: 'user', message: { role: 'user', content: 'raw' } } } });
    });
    expect(result.current.messages.map(m => m.uuid)).toEqual(['prog-1', 'sub-a', 'sub-u']);
    expect(result.current.messages[1]).toEqual({
      type: LoadedMessageType.Progress,
      uuid: 'sub-a',
      parentToolUseID: 'task-1',
      timestamp: '2026-10-24T10:00:02.000Z',
      data: { type: 'agent_progress', message: { type: 'assistant', message: inner, uuid: 'sub-a', timestamp: '2026-10-24T10:00:02.000Z' } },
    });
    expect(result.current.messages[2].data?.message.type).toBe('user');
    expect(result.current.messages[0]).toEqual({
      type: LoadedMessageType.Progress, uuid: 'prog-1', parentToolUseID: 'task-1', timestamp: '2026-10-24T10:00:01.000Z',
      data: { type: 'hook_progress', message: { type: 'user', message: { role: 'user', content: 'raw' } } },
    });
    expect(result.current.isStreaming).toBe(false);
    expect(result.current.streamingMessageId).toBeNull();
  });

  it('C3 links a skill-expanded synthetic prompt to its Skill tool_result; only plain entries seal the reply', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));
    act(() => { result.current.addUserMessage('/review'); });
    const replyId = result.current.streamingMessageId;
    act(() => {
      cli(emit, { type: 'user', uuid: 'skill-result', timestamp: '2026-10-24T10:00:01.000Z', tool_use_result: { commandName: 'review' },
        message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: 'skill-tool', content: 'Launching skill' }] } });
      cli(emit, { type: 'user', uuid: 'skill-prompt', timestamp: '2026-10-24T10:00:02.000Z', isSynthetic: true,
        message: { role: 'user', content: [{ type: 'text', text: 'Expanded skill prompt' }] } });
    });
    // Both fold into the Skill call, so the reply stays open.
    expect(result.current.streamingMessageId).toBe(replyId);
    act(() => {
      cli(emit, { type: 'user', uuid: 'later-synthetic', timestamp: '2026-10-24T10:00:03.000Z', isSynthetic: true,
        message: { role: 'user', content: [{ type: 'text', text: 'Not linked' }] } });
      cli(emit, { type: 'user', uuid: 'explicit', timestamp: '2026-10-24T10:00:04.000Z', sourceToolUseID: 'given-tool',
        message: { role: 'user', content: [{ type: 'text', text: 'Linked by the CLI' }] } });
    });
    const byUuid = (uuid: string) => result.current.messages.find(m => m.uuid === uuid)!;
    expect(byUuid('skill-result').sourceToolUseID).toBeUndefined();
    expect(byUuid('skill-prompt')).toMatchObject({ sourceToolUseID: 'skill-tool', isSynthetic: true });
    expect(byUuid('later-synthetic')).toMatchObject({ isSynthetic: true });
    expect(byUuid('later-synthetic').sourceToolUseID).toBeUndefined();
    expect(byUuid('explicit').sourceToolUseID).toBe('given-tool');
    // The plain-text entry renders as its own bubble and seals the reply, but the turn goes on.
    expect(result.current.streamingMessageId).toBeNull();
    expect(result.current.isStreaming).toBe(true);
    expect(result.current.messages.find(m => m.uuid === replyId)?.isStreaming).toBe(false);
  });

  it('C4 reports each named tool_use start once and opens every block from its start event', () => {
    const { bridge, emit } = createMockBridge();
    const onToolUseStart = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, onToolUseStart }));
    act(() => {
      result.current.addUserMessage('plan it');
      streamEvent(emit, { type: 'message_start', message: { id: 'api-1' } });
      streamEvent(emit, { type: 'content_block_start', index: 0, content_block: { type: 'text', text: 'Pre' } });
      streamEvent(emit, { type: 'content_block_start', index: 1, content_block: { type: 'tool_use', id: 'plan-1', name: 'EnterPlanMode', input: { a: 1 } } });
      streamEvent(emit, { type: 'content_block_start', index: 2, content_block: { type: 'tool_use' } });
      streamEvent(emit, { type: 'content_block_start', index: 3, content_block: { type: 'thinking' } });
      streamEvent(emit, { type: 'content_block_start', index: 4 });
    });
    expect(onToolUseStart).toHaveBeenCalledTimes(1);
    expect(onToolUseStart).toHaveBeenCalledWith('EnterPlanMode');
    expect(result.current.messages[1].message?.content).toEqual([
      { type: 'text', text: 'Pre' },
      { type: 'tool_use', id: 'plan-1', name: 'EnterPlanMode', input: { a: 1 } },
      { type: 'tool_use', id: '', name: '', input: {} },
      { type: 'thinking', thinking: '' },
    ]);
  });

  it('C5 ends a control_request command on its control_response and hands the parsed result to the callback', () => {
    const { bridge, emit } = createMockBridge();
    const onControlRequestResult = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, onControlRequestResult }));
    let realTurnUser: string | undefined;
    act(() => { result.current.addCommandEcho('  /reload-plugins  '); });
    act(() => { realTurnUser = result.current.addUserMessage('real question'); });
    // A real turn started under the pending command still gets its own placeholder.
    expect(result.current.messages.map(m => m.type)).toEqual(['user', 'user', 'assistant']);
    expect(getTextContent(result.current.messages[0])).toBe('/reload-plugins');
    expect(result.current.messages.find(m => m.uuid === realTurnUser)?.deliveryState).toBeUndefined();
    const placeholder = result.current.streamingMessageId;
    expect(placeholder).toBeTruthy();
    act(() => cli(emit, { type: 'control_response', response: {
      subtype: 'success', request_id: 'ai-bridge-cmd-reload_plugins-abc', response: { plugins: [{ name: 'omc' }], error_count: 0 },
    } }));
    expect(onControlRequestResult).toHaveBeenCalledTimes(1);
    expect(onControlRequestResult).toHaveBeenCalledWith(expect.objectContaining({ subtype: 'reload_plugins', isError: false }));
    const last = result.current.messages[result.current.messages.length - 1];
    expect(last).toMatchObject({ type: 'assistant', isStreaming: false });
    expect(getTextContent(last)).toContain('omc');
    // The spinner stops although the real turn's placeholder is still open.
    expect(result.current.isStreaming).toBe(false);
    expect(result.current.streamingMessageId).toBe(placeholder);
  });

  it('C6 prepends older pages as DTO instances, skipping entries already shown', () => {
    const { bridge } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));
    act(() => result.current.loadMessages([
      { type: LoadedMessageType.User, uuid: 'u2', message: { role: 'user', content: 'second' } } as LoadedMessageDto,
    ]));
    act(() => result.current.prependOlderMessages([
      { type: LoadedMessageType.User, uuid: 'u1', message: { role: 'user', content: 'first' } } as LoadedMessageDto,
      { type: LoadedMessageType.Summary, summary: 'no uuid' } as LoadedMessageDto,
      { type: LoadedMessageType.User, uuid: 'u2', message: { role: 'user', content: 'duplicate' } } as LoadedMessageDto,
    ]));
    expect(result.current.messages.map(m => m.uuid ?? m.summary)).toEqual(['u1', 'no uuid', 'u2']);
    expect(getTextContent(result.current.messages[2])).toBe('second');
    expect(result.current.messages.every(m => m instanceof LoadedMessageDto)).toBe(true);
  });

  it('C7 ignores unknown event types and replays, but any non-system event clears a shown API retry', () => {
    const { bridge, emit } = createMockBridge();
    const log = vi.spyOn(console, 'log').mockImplementation(() => {});
    try {
      const { result } = renderHook(() => useChatStream({ bridge }));
      act(() => { result.current.addUserMessage('hi'); });
      const before = result.current.messages;
      act(() => cli(emit, { type: 'system', subtype: 'api_retry', attempt: 1 }));
      expect(result.current.apiRetry?.event).toEqual({ type: 'system', subtype: 'api_retry', attempt: 1 });
      act(() => cli(emit, { type: 'system', subtype: 'status', status: 'requesting' }));
      expect(result.current.apiRetry).not.toBeNull();
      act(() => cli(emit, { type: 'rate_limit_event', rate_limit_info: { status: 'allowed' } }));
      expect(result.current.apiRetry).toBeNull();
      expect(log).toHaveBeenCalledWith('[useChatStream] Unhandled CLI_EVENT type:', 'rate_limit_event', expect.any(Object));
      act(() => cli(emit, { type: 'system', subtype: 'api_retry', attempt: 2 }));
      act(() => cli(emit, { type: 'user', isReplay: true, uuid: 'replayed', message: { role: 'user', content: 'hi' } }));
      expect(result.current.apiRetry).toBeNull();
      expect(result.current.messages).toBe(before);
      expect(result.current.isStreaming).toBe(true);
    } finally {
      log.mockRestore();
    }
  });
});

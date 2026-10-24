import { describe, it, expect, vi, beforeEach } from 'vitest';
import { StrictMode, type ReactNode } from 'react';
import { renderHook, act } from '@testing-library/react';
import { useChatStream } from '@/hooks/useChatStream';
import { MessageType } from '@/shared';
import { createMockBridge, streamEvent, installRafStub, type MockBridge } from './chatStreamHarness';

const raf = installRafStub();
beforeEach(() => raf.reset());

const strict = ({ children }: { children: ReactNode }) => <StrictMode>{children}</StrictMode>;
const MODES = [['a plain mount', undefined], ['StrictMode', strict]] as const;

/** Open a turn whose first tool call streams its input in two parts, the first one already applied by a frame. */
function startToolTurn(emit: MockBridge['emit'], addUserMessage: (content: string) => string | undefined) {
  act(() => {
    addUserMessage('read it');
    streamEvent(emit, { type: 'message_start', message: { id: 'api-1' } });
    streamEvent(emit, { type: 'content_block_start', index: 0, content_block: { type: 'tool_use', id: 'tool-a', name: 'Read', input: {} } });
    streamEvent(emit, { type: 'content_block_delta', index: 0, delta: { type: 'input_json_delta', partial_json: '{"file_path":"/pro' } });
  });
  act(() => raf.flushRAF());
}

const toolInput = (content: unknown) => (content as Array<{ type: string; input?: unknown }>).find(block => block.type === 'tool_use')?.input;

describe('useChatStream fixes (M5 phase 3)', () => {
  it('F1 calls the onToolUseStart passed on the latest render', () => {
    const { bridge, emit } = createMockBridge();
    const first = vi.fn();
    const latest = vi.fn();
    const { result, rerender } = renderHook(({ onToolUseStart }) => useChatStream({ bridge, onToolUseStart }), {
      initialProps: { onToolUseStart: first },
    });
    rerender({ onToolUseStart: latest });
    act(() => {
      result.current.addUserMessage('plan');
      streamEvent(emit, { type: 'content_block_start', index: 0, content_block: { type: 'tool_use', id: 'plan-1', name: 'EnterPlanMode', input: {} } });
    });
    expect(first).not.toHaveBeenCalled();
    expect(latest).toHaveBeenCalledTimes(1);
    expect(latest).toHaveBeenCalledWith('EnterPlanMode');
  });

  it.each(MODES)('F2 reports a tool_use start exactly once under %s', (_mode, wrapper) => {
    const { bridge, emit } = createMockBridge();
    const onToolUseStart = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, onToolUseStart }), { wrapper });
    act(() => {
      result.current.addUserMessage('plan');
      streamEvent(emit, { type: 'message_start', message: { id: 'api-1' } });
      streamEvent(emit, { type: 'content_block_start', index: 0, content_block: { type: 'tool_use', id: 'plan-1', name: 'EnterPlanMode', input: {} } });
    });
    expect(onToolUseStart).toHaveBeenCalledTimes(1);
  });

  it.each(MODES)('F3 assembles tool input finished by a synchronous flush under %s', (_mode, wrapper) => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }), { wrapper });
    startToolTurn(emit, content => result.current.addUserMessage(content));
    act(() => {
      // Any other update first, so React defers the flush below to the render.
      emit(MessageType.CONTEXT_BUDGET, { totalTokens: 1, contextWindow: 2, maxOutputTokens: 3 });
      streamEvent(emit, { type: 'content_block_delta', index: 0, delta: { type: 'input_json_delta', partial_json: 'ject/a.ts"}' } });
      streamEvent(emit, { type: 'content_block_stop', index: 0 });
    });
    expect(toolInput(result.current.messages[1].message?.content)).toEqual({ file_path: '/project/a.ts' });
  });
});

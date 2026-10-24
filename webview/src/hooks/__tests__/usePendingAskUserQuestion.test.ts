import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import type { LoadedMessageDto } from '@/types';
import { MessageType } from '@/shared';
import { usePendingAskUserQuestion } from '../usePendingAskUserQuestion';

type BridgeHandler = (msg: { type: string; payload: unknown }) => void;

const bridge = vi.hoisted(() => ({
  handlers: new Set<(msg: { type: string; payload: unknown }) => void>(),
}));

vi.mock('@/api/bridge/BridgeClient', () => ({
  getBridgeClient: () => ({
    subscribe: (_type: string, handler: BridgeHandler) => {
      bridge.handlers.add(handler);
      return () => bridge.handlers.delete(handler);
    },
  }),
}));

const emitControlRequest = (toolUseId: string, requestId: string) =>
  act(() => {
    bridge.handlers.forEach(handler =>
      handler({
        type: MessageType.CLI_EVENT,
        payload: {
          type: 'control_request',
          request_id: requestId,
          request: { subtype: 'can_use_tool', tool_name: 'AskUserQuestion', tool_use_id: toolUseId },
        },
      }),
    );
  });

const askMessage = {
  type: 'assistant',
  message: {
    content: [
      {
        type: 'tool_use',
        id: 'tool-ask-1',
        name: 'AskUserQuestion',
        input: {
          questions: [
            {
              question: 'Which database?',
              header: 'Database',
              multiSelect: false,
              options: [{ label: 'SQLite', description: '' }],
            },
          ],
        },
      },
    ],
  },
} as unknown as LoadedMessageDto;

const messages = [askMessage];

beforeEach(() => {
  bridge.handlers.clear();
});

describe('usePendingAskUserQuestion - restore', () => {
  it('shows the question again after its dismissal, with the control request it was waiting on', () => {
    const { result } = renderHook(() => usePendingAskUserQuestion(messages, true));
    emitControlRequest('tool-ask-1', 'ctrl-1');
    expect(result.current.pending?.controlRequestId).toBe('ctrl-1');

    act(() => result.current.dismiss('tool-ask-1'));
    expect(result.current.pending).toBeNull();

    act(() => result.current.restore('tool-ask-1', 'ctrl-1'));
    expect(result.current.pending?.toolUse.id).toBe('tool-ask-1');
    expect(result.current.pending?.controlRequestId).toBe('ctrl-1');
  });

  it('brings back a question that has no control request (the fallback path) once streaming is over', () => {
    const { result } = renderHook(() => usePendingAskUserQuestion(messages, false));
    expect(result.current.pending?.controlRequestId).toBeUndefined();

    act(() => result.current.dismiss('tool-ask-1'));
    expect(result.current.pending).toBeNull();

    act(() => result.current.restore('tool-ask-1'));
    expect(result.current.pending?.toolUse.id).toBe('tool-ask-1');
    expect(result.current.pending?.controlRequestId).toBeUndefined();
  });

  it('leaves everything alone for a question that was never dismissed', () => {
    const { result } = renderHook(() => usePendingAskUserQuestion(messages, false));
    const before = result.current.pending;

    act(() => result.current.restore('tool-ask-1'));
    expect(result.current.pending).toBe(before);
  });
});

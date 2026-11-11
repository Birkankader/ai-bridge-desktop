import { describe, it, expect, beforeEach, vi, afterEach } from 'vitest';
import { MemoryRouter } from 'react-router-dom';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { act } from 'react';
import React from 'react';
import { ChatStreamProvider, useChatStreamContext, useChatStreamMessages, useThinkingExpanded } from '../contexts/ChatStreamContext';
import { ChatInputStateProvider, useChatInputState } from '../contexts/ChatInputStateContext';
import { MessageType } from '@/shared';

// Mock requestAnimationFrame/cancelAnimationFrame
globalThis.requestAnimationFrame = vi.fn((cb) => {
  cb(0);
  return 0;
});
globalThis.cancelAnimationFrame = vi.fn();

// Mock scrollIntoView
Element.prototype.scrollIntoView = vi.fn();

// Mock BridgeContext
const mockBridge = {
  isConnected: true,
  send: vi.fn().mockResolvedValue({ taskId: 'admitted-task', queued: false }),
  subscribe: vi.fn(),
  lastMessage: null,
  connectionStatus: 'connected' as const,
};

vi.mock('../contexts/BridgeContext', () => ({
  useBridgeContext: () => mockBridge,
  BridgeProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

// Mock SessionContext
const mockSession = {
  currentSessionId: null as string | null,
  sessions: [],
  sessionState: 'idle' as const,
  isLoading: false,
  workingDirectory: '/test',
  inputMode: 'ask_before_edit' as const,
  // The mode the composer asks the CLI for. These tests start from a session whose
  // mode is already settled, so it matches inputMode.
  requestedInputMode: 'ask_before_edit' as string | null,
  autoModeAvailable: false,
  autoFallbackNotice: false,
  loadSessions: vi.fn(),
  resetToNewSession: vi.fn(),
  openNewTab: vi.fn(),
  openSettings: vi.fn(),
  switchSession: vi.fn(),
  deleteSession: vi.fn(),
  renameSession: vi.fn(),
  setSessionState: vi.fn(),
  setWorkingDirectory: vi.fn(),
  navigateToSession: vi.fn(),
  navigateToNewSession: vi.fn(),
  addNewSession: vi.fn(),
  setInputMode: vi.fn(),
  cycleInputMode: vi.fn(),
  syncEffectiveMode: vi.fn(),
  setAutoModeAvailable: vi.fn(),
  notifyAutoFallback: vi.fn(),
  dismissAutoFallback: vi.fn(),
  isNewlyCreatedSession: vi.fn().mockReturnValue(false),
};

vi.mock('../contexts/SessionContext', () => ({
  useSessionContext: () => mockSession,
  SessionProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

vi.mock('../contexts/CliConfigContext', () => ({
  useCliConfig: () => ({ controlResponse: null, isLoading: false, refresh: vi.fn() }),
  CliConfigProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

vi.mock('../contexts/ClaudeSettingsContext', () => ({
  useClaudeSettings: () => ({ settings: { permissions: {} } }),
  ClaudeSettingsProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

function TestWrapper({ children }: { children: React.ReactNode }) {
  const inputRef = React.useRef('');
  const setInputCallbackRef = React.useRef<(value: string) => void>(() => {});
  const setInput = React.useCallback((value: string) => {
    setInputCallbackRef.current(value);
  }, []);
  return (
    // ChatStreamProvider reads the router: a session opened by forking carries the
    // origin on the navigation, and the provider spends it on the first send
    // (issue #356). In the app there is always a router above it.
    <MemoryRouter>
      <ChatStreamProvider setInput={setInput} inputRef={inputRef}>
        <ChatInputStateProvider inputRef={inputRef} setInputCallbackRef={setInputCallbackRef}>
          {children}
        </ChatInputStateProvider>
      </ChatStreamProvider>
    </MemoryRouter>
  );
}

// Test component that uses ChatStreamContext
function TestChatComponent() {
  const ctx = useChatStreamContext();
  const messages = useChatStreamMessages();
  const { input, setInput } = useChatInputState();
  return (
    <div>
      <div data-testid="messages-count">{messages.length}</div>
      <div data-testid="is-streaming">{String(ctx.isStreaming)}</div>
      <div data-testid="error">{ctx.error?.message || 'none'}</div>
      <div data-testid="streaming-id">{ctx.streamingMessageId || 'none'}</div>
      <input
        data-testid="input"
        value={input}
        onChange={(e) => setInput(e.target.value)}
      />
      <button data-testid="submit" onClick={() => ctx.handleSubmit(undefined, 'ask_before_edit')}>
        Send
      </button>
      <button data-testid="stop" onClick={ctx.stop}>
        Stop
      </button>
      <button data-testid="continue" onClick={ctx.continue}>
        Continue
      </button>
      <button data-testid="submit-with-mode" onClick={() => {
        ctx.sendMessage('Hello with mode', 'plan', undefined);
      }}>
        Send with Mode
      </button>
      <div data-testid="messages">
        {messages.map((m) => (
          <div key={m.uuid} data-testid={`msg-${m.type}`}>
            {typeof m.message?.content === 'string'
              ? m.message.content
              : Array.isArray(m.message?.content)
                ? (m.message!.content as Array<{type: string; text?: string}>)
                    .filter((b) => b.type === 'text')
                    .map((b) => b.text ?? '')
                    .join('')
                : ''}
          </div>
        ))}
      </div>
    </div>
  );
}

describe('chat streaming integration', () => {
  const bridgeHandlers = new Map<string, Set<(msg: IPCMessage) => void>>();

  function emitBridgeEvent(type: string, payload: Record<string, unknown>) {
    const msg: IPCMessage = { type, payload, timestamp: Date.now() };
    bridgeHandlers.get(type)?.forEach((h) => h(msg));
  }

  beforeEach(() => {
    // Reset mocks
    vi.clearAllMocks();
    bridgeHandlers.clear();
    mockSession.requestedInputMode = 'ask_before_edit';

    // Setup bridge.subscribe to capture handlers
    mockBridge.subscribe.mockImplementation(
      (type: string, handler: (msg: IPCMessage) => void) => {
        if (!bridgeHandlers.has(type)) {
          bridgeHandlers.set(type, new Set());
        }
        bridgeHandlers.get(type)!.add(handler);
        return () => {
          bridgeHandlers.get(type)?.delete(handler);
        };
      }
    );

    // Reset session mock state
    mockSession.currentSessionId = null;
  });

  afterEach(() => {
    bridgeHandlers.clear();
  });

  it('starts in the correct initial state', () => {
    render(
      <TestWrapper>
        <TestChatComponent />
      </TestWrapper>
    );

    expect(screen.getByTestId('messages-count')).toHaveTextContent('0');
    expect(screen.getByTestId('is-streaming')).toHaveTextContent('false');
    expect(screen.getByTestId('error')).toHaveTextContent('none');
    expect(screen.getByTestId('streaming-id')).toHaveTextContent('none');
    expect(screen.getByTestId('input')).toHaveValue('');
  });

  it('sendMessage: adds a user message and calls bridge.send', async () => {
    mockSession.currentSessionId = 'existing-session';

    render(
      <TestWrapper>
        <TestChatComponent />
      </TestWrapper>
    );

    const input = screen.getByTestId('input');
    const submit = screen.getByTestId('submit');

    await act(async () => {
      fireEvent.change(input, { target: { value: 'Hello' } });
    });

    await act(async () => {
      fireEvent.click(submit);
    });

    // addUserMessage creates 2 messages: user + assistant placeholder
    await waitFor(() => {
      expect(screen.getByTestId('messages-count')).toHaveTextContent('2');
    });

    expect(screen.getByTestId('msg-user')).toHaveTextContent('Hello');
    expect(mockBridge.send).toHaveBeenCalledWith(MessageType.SEND_MESSAGE, expect.objectContaining({
      content: 'Hello',
      context: [],
      inputMode: 'ask_before_edit',
      sessionId: 'existing-session',
      workingDir: '/test',
    }));
    expect(screen.getByTestId('input')).toHaveValue('');
  });

  it('sendMessage: includes inputMode in the bridge.send payload', async () => {
    mockSession.currentSessionId = 'existing-session';
    // The user picked plan — the payload must carry this mode
    mockSession.requestedInputMode = 'plan';

    render(
      <TestWrapper>
        <TestChatComponent />
      </TestWrapper>
    );

    const submitWithMode = screen.getByTestId('submit-with-mode');

    await act(async () => {
      fireEvent.click(submitWithMode);
    });

    await waitFor(() => {
      expect(screen.getByTestId('messages-count')).toHaveTextContent('2');
    });

    expect(mockBridge.send).toHaveBeenCalledWith(MessageType.SEND_MESSAGE, expect.objectContaining({
      content: 'Hello with mode',
      inputMode: 'plan',
    }));
  });

  it('CLI_EVENT(stream_event) received: text accumulates in the assistant message', async () => {
    mockSession.currentSessionId = 'test-session';

    render(
      <TestWrapper>
        <TestChatComponent />
      </TestWrapper>
    );

    const input = screen.getByTestId('input');
    const submit = screen.getByTestId('submit');

    // Send user message - creates user + assistant placeholder
    await act(async () => {
      fireEvent.change(input, { target: { value: 'Test' } });
      fireEvent.click(submit);
    });

    await waitFor(() => {
      expect(screen.getByTestId('messages-count')).toHaveTextContent('2');
    });

    // Simulate stream deltas via CLI_EVENT channel
    await act(async () => {
      emitBridgeEvent(MessageType.CLI_EVENT, {
        type: 'stream_event',
        event: {
          type: 'content_block_delta',
          delta: {
            type: 'text_delta',
            text: 'Hello',
          },
        },
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('is-streaming')).toHaveTextContent('true');
    });

    expect(screen.getByTestId('messages-count')).toHaveTextContent('2'); // user + assistant
    expect(screen.getByTestId('msg-assistant')).toHaveTextContent('Hello');

    // Simulate more stream chunks
    await act(async () => {
      emitBridgeEvent(MessageType.CLI_EVENT, {
        type: 'stream_event',
        event: {
          type: 'content_block_delta',
          delta: {
            type: 'text_delta',
            text: ' world',
          },
        },
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('msg-assistant')).toHaveTextContent('Hello world');
    });
  });

  it('stream deltas re-render message readers only, not every context consumer', async () => {
    mockSession.currentSessionId = 'test-session';
    const renders = { stream: 0, thinking: 0 };
    function StreamConsumer() {
      useChatStreamContext();
      renders.stream++;
      return null;
    }
    function ThinkingConsumer() {
      useThinkingExpanded();
      renders.thinking++;
      return null;
    }

    render(
      <TestWrapper>
        <TestChatComponent />
        <StreamConsumer />
        <ThinkingConsumer />
      </TestWrapper>
    );

    await act(async () => {
      fireEvent.change(screen.getByTestId('input'), { target: { value: 'Test' } });
      fireEvent.click(screen.getByTestId('submit'));
    });
    await waitFor(() => {
      expect(screen.getByTestId('messages-count')).toHaveTextContent('2');
    });
    const delta = (text: string) => emitBridgeEvent(MessageType.CLI_EVENT, {
      type: 'stream_event',
      event: { type: 'content_block_delta', delta: { type: 'text_delta', text } },
    });
    // The first delta starts the stream, which consumers of the stream state do see.
    await act(async () => { delta('0'); });
    await waitFor(() => {
      expect(screen.getByTestId('is-streaming')).toHaveTextContent('true');
    });
    const before = { ...renders };

    for (let i = 1; i <= 10; i++) {
      await act(async () => { delta(String(i)); });
    }
    await waitFor(() => {
      expect(screen.getByTestId('msg-assistant')).toHaveTextContent('012345678910');
    });
    expect(renders).toEqual(before);
  });

  it('CLI_EVENT(result) received: isStreaming switches to false', async () => {
    mockSession.currentSessionId = 'test-session';

    render(
      <TestWrapper>
        <TestChatComponent />
      </TestWrapper>
    );

    // Start streaming
    await act(async () => {
      emitBridgeEvent(MessageType.CLI_EVENT, {
        type: 'stream_event',
        event: {
          type: 'content_block_delta',
          delta: {
            type: 'text_delta',
            text: 'Test',
          },
        },
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('is-streaming')).toHaveTextContent('true');
    });

    // End streaming via result event
    await act(async () => {
      emitBridgeEvent(MessageType.CLI_EVENT, {
        type: 'result',
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('is-streaming')).toHaveTextContent('false');
    });

    expect(screen.getByTestId('streaming-id')).toHaveTextContent('none');
  });

  // Regression for #196 (/context returns nothing): local slash commands emit a
  // complete `assistant` event immediately followed by `result`, with NO partial
  // stream_events. Both land in the same React batch, so `result`'s endStreaming()
  // nulls streamingMessageIdRef before the `assistant` handler's setMessages updater
  // runs. If that updater reads the ref (instead of a value captured up-front), it
  // matches no message and the finished content is dropped. This asserts the
  // placeholder is replaced with the assistant content even in that ordering.
  it('CLI_EVENT: replaces the placeholder even when a complete assistant + result arrive back to back with no partials (#196)', async () => {
    mockSession.currentSessionId = 'test-session';

    render(
      <TestWrapper>
        <TestChatComponent />
      </TestWrapper>
    );

    const input = screen.getByTestId('input');
    const submit = screen.getByTestId('submit');

    // user message → user + assistant placeholder (streaming)
    await act(async () => {
      fireEvent.change(input, { target: { value: '/context' } });
      fireEvent.click(submit);
    });

    await waitFor(() => {
      expect(screen.getByTestId('messages-count')).toHaveTextContent('2');
    });

    // Emit a complete assistant → result back to back in one batch (no partial stream_event).
    // result's endStreaming nulls the ref before the assistant's setMessages is flushed.
    await act(async () => {
      emitBridgeEvent(MessageType.CLI_EVENT, {
        type: 'assistant',
        message: {
          id: 'asst_ctx_1',
          role: 'assistant',
          content: [{ type: 'text', text: '## Context Usage\n\n**Tokens:** 28.2k / 1m (3%)' }],
        },
      });
      emitBridgeEvent(MessageType.CLI_EVENT, { type: 'result', subtype: 'success' });
    });

    // The placeholder must be replaced by the complete message and render its content (empty string if lost).
    await waitFor(() => {
      expect(screen.getByTestId('msg-assistant')).toHaveTextContent('Context Usage');
    });
    expect(screen.getByTestId('is-streaming')).toHaveTextContent('false');
  });

  it('SERVICE_ERROR received: sets the error state', async () => {
    mockSession.currentSessionId = 'test-session';

    render(
      <TestWrapper>
        <TestChatComponent />
      </TestWrapper>
    );

    await act(async () => {
      emitBridgeEvent(MessageType.SERVICE_ERROR, {
        type: 'ERROR_TYPE',
        reason: 'API error message',
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('error')).toHaveTextContent('Service error: ERROR_TYPE - API error message');
    });

    expect(screen.getByTestId('is-streaming')).toHaveTextContent('false');
  });

  it('stop: sends STOP_SESSION over the bridge, and isStreaming=false after result', async () => {
    mockSession.currentSessionId = 'test-session';

    render(
      <TestWrapper>
        <TestChatComponent />
      </TestWrapper>
    );

    // Start streaming
    await act(async () => {
      emitBridgeEvent(MessageType.CLI_EVENT, {
        type: 'stream_event',
        event: {
          type: 'content_block_delta',
          delta: {
            type: 'text_delta',
            text: 'Test',
          },
        },
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('is-streaming')).toHaveTextContent('true');
    });

    // Stop streaming — sends interrupt signal
    const stopButton = screen.getByTestId('stop');
    await act(async () => {
      fireEvent.click(stopButton);
    });

    expect(mockBridge.send).toHaveBeenCalledWith(MessageType.STOP_SESSION, { sessionId: 'test-session' });

    // CLI responds with result event to end streaming
    await act(async () => {
      emitBridgeEvent(MessageType.CLI_EVENT, {
        type: 'result',
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('is-streaming')).toHaveTextContent('false');
    });
  });

  it('stop: a Stop pressed before the backend admitted the send is sent again once it has', async () => {
    mockSession.currentSessionId = 'test-session';
    let admit!: (response: { taskId: string; queued: boolean }) => void;
    mockBridge.send.mockImplementation((type: string) => type === MessageType.SEND_MESSAGE
      ? new Promise((resolve) => { admit = resolve; })
      : Promise.resolve({}));

    render(
      <TestWrapper>
        <TestChatComponent />
      </TestWrapper>
    );

    await act(async () => {
      fireEvent.change(screen.getByTestId('input'), { target: { value: 'Hello' } });
    });
    await act(async () => {
      fireEvent.click(screen.getByTestId('submit'));
    });
    await act(async () => {
      fireEvent.click(screen.getByTestId('stop'));
    });
    const stops = () => mockBridge.send.mock.calls.filter(([type]) => type === MessageType.STOP_SESSION);
    expect(stops()).toEqual([[MessageType.STOP_SESSION, { sessionId: 'test-session' }]]);

    await act(async () => {
      admit({ taskId: 'admitted-task', queued: false });
    });
    expect(stops()).toHaveLength(2);
    expect(stops()[1]).toEqual([MessageType.STOP_SESSION, { sessionId: 'test-session' }]);

    // A Stop after admission goes out once, as before.
    mockBridge.send.mockClear();
    await act(async () => {
      fireEvent.click(screen.getByTestId('stop'));
    });
    expect(stops()).toHaveLength(1);
    mockBridge.send.mockResolvedValue({ taskId: 'admitted-task', queued: false });
  });

  // The window is still subscribed to the chat it showed before, and that chat runs on. Its pushes
  // used to start a reply in the empty chat, and Stop there, naming no chat, ended the other one.
  it('an empty chat takes no other chat\'s pushes, and its Stop asks the core for nothing', async () => {
    render(
      <TestWrapper>
        <TestChatComponent />
      </TestWrapper>
    );
    const fromOtherChat = (type: string, payload: Record<string, unknown>) => {
      const msg: IPCMessage = { type, sessionId: 'other-chat', payload, timestamp: Date.now() };
      bridgeHandlers.get(type)?.forEach((h) => h(msg));
    };
    const record = (seq: number, event: Record<string, unknown>) => ({
      schemaVersion: 1, runtimeId: 'native', sessionId: 'other-chat', runId: 'run-1', seq,
      timestamp: '2026-11-10T12:00:00Z', event,
    });

    await act(async () => {
      fromOtherChat(MessageType.ENGINE_EVENT, record(1, { type: 'turn_started', messageId: 'u', content: 'Elsewhere' }));
      fromOtherChat(MessageType.ENGINE_EVENT, record(2, { type: 'assistant_message', messageId: 'a', text: 'A reply for the other chat' }));
      fromOtherChat(MessageType.USER_MESSAGE_BROADCAST, { sessionId: 'other-chat', content: 'Queued elsewhere', userMessageId: 'q' });
      fromOtherChat(MessageType.SERVICE_ERROR, { error: 'The other chat failed' });
      fromOtherChat(MessageType.CLI_EVENT, { type: 'assistant', message: { id: 'm', role: 'assistant', content: [{ type: 'text', text: 'CLI reply elsewhere' }] } });
    });

    expect(screen.getByTestId('messages-count')).toHaveTextContent('0');
    expect(screen.getByTestId('is-streaming')).toHaveTextContent('false');
    expect(screen.getByTestId('error')).toHaveTextContent('none');

    await act(async () => {
      fireEvent.click(screen.getByTestId('stop'));
    });
    expect(mockBridge.send.mock.calls.filter(([type]) => type === MessageType.STOP_SESSION)).toEqual([]);
  });

  it('a chat on screen takes its own pushes and not those of the chat the window is still subscribed to', async () => {
    mockSession.currentSessionId = 'test-session';
    render(
      <TestWrapper>
        <TestChatComponent />
      </TestWrapper>
    );
    const from = (sessionId: string, type: string, payload: Record<string, unknown>) => {
      const msg: IPCMessage = { type, sessionId, payload, timestamp: Date.now() };
      bridgeHandlers.get(type)?.forEach((h) => h(msg));
    };

    await act(async () => {
      fireEvent.change(screen.getByTestId('input'), { target: { value: 'Hello' } });
    });
    await act(async () => {
      fireEvent.click(screen.getByTestId('submit'));
    });
    await waitFor(() => {
      expect(screen.getByTestId('is-streaming')).toHaveTextContent('true');
    });

    // The other chat's turn ends and fails: neither is this chat's.
    await act(async () => {
      from('other-chat', MessageType.STREAM_END, {});
      from('other-chat', MessageType.SERVICE_ERROR, { error: 'The other chat failed' });
      from('other-chat', MessageType.USER_MESSAGE_BROADCAST, { sessionId: 'other-chat', content: 'Queued elsewhere', userMessageId: 'q' });
    });
    expect(screen.getByTestId('is-streaming')).toHaveTextContent('true');
    expect(screen.getByTestId('error')).toHaveTextContent('none');
    expect(screen.getByTestId('messages-count')).toHaveTextContent('2');

    // Its own end does end it.
    await act(async () => {
      from('test-session', MessageType.STREAM_END, {});
    });
    expect(screen.getByTestId('is-streaming')).toHaveTextContent('false');
  });

  it('full flow: input → sendMessage → CLI_EVENT(stream) → CLI_EVENT(result) → done', async () => {
    mockSession.currentSessionId = 'test-session';

    render(
      <TestWrapper>
        <TestChatComponent />
      </TestWrapper>
    );

    const input = screen.getByTestId('input');
    const submit = screen.getByTestId('submit');

    // 1. User inputs message - creates user + assistant placeholder
    await act(async () => {
      fireEvent.change(input, { target: { value: 'Complete test' } });
      fireEvent.click(submit);
    });

    await waitFor(() => {
      expect(screen.getByTestId('messages-count')).toHaveTextContent('2');
    });

    expect(screen.getByTestId('msg-user')).toHaveTextContent('Complete test');

    // 2. Start streaming via CLI_EVENT
    await act(async () => {
      emitBridgeEvent(MessageType.CLI_EVENT, {
        type: 'stream_event',
        event: {
          type: 'content_block_delta',
          delta: {
            type: 'text_delta',
            text: 'Response',
          },
        },
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('is-streaming')).toHaveTextContent('true');
    });

    expect(screen.getByTestId('messages-count')).toHaveTextContent('2');
    expect(screen.getByTestId('msg-assistant')).toHaveTextContent('Response');

    // 3. More stream chunks
    await act(async () => {
      emitBridgeEvent(MessageType.CLI_EVENT, {
        type: 'stream_event',
        event: {
          type: 'content_block_delta',
          delta: {
            type: 'text_delta',
            text: ' part 2',
          },
        },
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('msg-assistant')).toHaveTextContent('Response part 2');
    });

    // 4. Complete streaming via result
    await act(async () => {
      emitBridgeEvent(MessageType.CLI_EVENT, {
        type: 'result',
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('is-streaming')).toHaveTextContent('false');
    });

    expect(screen.getByTestId('streaming-id')).toHaveTextContent('none');
    expect(screen.getByTestId('error')).toHaveTextContent('none');

    // Verify final state
    expect(screen.getByTestId('messages-count')).toHaveTextContent('2');
    expect(screen.getAllByTestId(/^msg-/).length).toBe(2);
  });
});

/**
 * Test harness for useChatStream: a fake bridge whose channels the test drives,
 * and a requestAnimationFrame stub whose frames the test runs on demand.
 *
 * Shared by the M5 characterization suites. useChatStream.test.ts keeps its own
 * inline copy; both drive the hook only through its public API.
 */
import { vi, type Mock } from 'vitest';
import { MessageType } from '@/shared';
import type { UseChatStreamOptions } from '@/hooks/useChatStream';

type Handler = (message: IPCMessage) => void;
type ChatStreamBridge = UseChatStreamOptions['bridge'];

export interface MockBridge {
  bridge: {
    isConnected: boolean;
    send: Mock<ChatStreamBridge['send']>;
    subscribe: Mock<ChatStreamBridge['subscribe']>;
  };
  /** Deliver one backend message on a channel, as the WebSocket would. */
  emit: (type: string, payload: Record<string, unknown>) => void;
  /** Handlers currently subscribed to a channel. */
  liveHandlerCount: (type: string) => number;
}

export function createMockBridge(): MockBridge {
  const handlers = new Map<string, Set<Handler>>();
  const subscribe = vi.fn<ChatStreamBridge['subscribe']>((type, handler) => {
    if (!handlers.has(type)) handlers.set(type, new Set());
    handlers.get(type)!.add(handler);
    return () => { handlers.get(type)?.delete(handler); };
  });
  return {
    bridge: { isConnected: true, send: vi.fn<ChatStreamBridge['send']>().mockResolvedValue(undefined), subscribe },
    emit: (type, payload) => {
      const message: IPCMessage = { type, payload, timestamp: Date.now() };
      handlers.get(type)?.forEach(handler => handler(message));
    },
    liveHandlerCount: type => handlers.get(type)?.size ?? 0,
  };
}

/** Deliver a CLI stdout event the way the backend forwards it. */
export function cli(emit: MockBridge['emit'], event: Record<string, unknown>): void {
  emit(MessageType.CLI_EVENT, event);
}

/** Deliver a raw API stream event inside the CLI's `stream_event` envelope. */
export function streamEvent(emit: MockBridge['emit'], event: Record<string, unknown>): void {
  emit(MessageType.CLI_EVENT, { type: 'stream_event', event });
}

export interface RafStub {
  /** Run every queued frame callback once (frames queued meanwhile wait). */
  flushRAF: () => void;
  /** Frames requested and neither run nor cancelled. */
  pendingFrames: () => number;
  reset: () => void;
}

/**
 * Replace requestAnimationFrame/cancelAnimationFrame with a queue keyed by id,
 * so a cancelled frame really is gone. Call once at the top of a test file.
 */
export function installRafStub(): RafStub {
  const frames = new Map<number, FrameRequestCallback>();
  let nextId = 0;
  vi.stubGlobal('requestAnimationFrame', vi.fn((callback: FrameRequestCallback) => {
    nextId += 1;
    frames.set(nextId, callback);
    return nextId;
  }));
  vi.stubGlobal('cancelAnimationFrame', vi.fn((id: number) => { frames.delete(id); }));
  return {
    flushRAF: () => {
      const due = [...frames.values()];
      frames.clear();
      due.forEach(callback => callback(Date.now()));
    },
    pendingFrames: () => frames.size,
    reset: () => { frames.clear(); nextId = 0; },
  };
}

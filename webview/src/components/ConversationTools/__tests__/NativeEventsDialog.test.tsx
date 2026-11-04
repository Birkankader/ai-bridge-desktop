import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import type { EngineEventEnvelope } from '@/shared';
import type { LoadedMessageDto } from '@/types';

const state = vi.hoisted(() => ({ messages: [] as LoadedMessageDto[], hasMoreOlder: false }));
vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamMessages: () => state.messages,
  useChatStreamContext: () => ({ hasMoreOlder: state.hasMoreOlder }),
}));

import { NativeEventsDialog } from '@/components/ConversationTools/NativeEventsDialog';

afterEach(() => { cleanup(); state.messages = []; state.hasMoreOlder = false; });

function frame(seq: number, event: EngineEventEnvelope['event']): EngineEventEnvelope {
  return { schemaVersion: 1, runtimeId: 'native', sessionId: 's', runId: 'run', seq, timestamp: '2026-10-30T10:00:00Z', event };
}

describe('the raw events dialog', () => {
  it('keeps every original event, complete, outside the reading flow', () => {
    const events = [frame(1, { type: 'text_delta', messageId: 'm1', text: 'hi' }), frame(2, { type: 'turn_ended', status: 'completed' })];
    state.messages = [{ type: 'system', uuid: 'native-journal:s', runtimeId: 'native', nativeEvents: events } as LoadedMessageDto];
    render(<NativeEventsDialog onClose={vi.fn()} />);
    expect(screen.getByRole('dialog', { name: 'AI Bridge event records' })).toBeInTheDocument();
    expect(screen.getByText(/"status": "completed"/)).toBeInTheDocument();
    expect(screen.getByText(/"text": "hi"/)).toBeInTheDocument();
    expect(screen.queryByText(/not loaded/)).toBeNull();
    expect(screen.queryByText(/Reopen the chat/)).toBeNull();
  });

  it('says when the chat holds only its newest records', () => {
    state.messages = [{ type: 'system', uuid: 'native-journal:s', runtimeId: 'native', nativeEvents: [frame(9, { type: 'turn_ended', status: 'completed' })] } as LoadedMessageDto];
    state.hasMoreOlder = true;
    render(<NativeEventsDialog onClose={vi.fn()} />);
    expect(screen.getByText(/not loaded/)).toBeVisible();
  });

  it('says when a running chat joined its streaming records, and how to see each one', () => {
    state.messages = [{ type: 'system', uuid: 'native-journal:s', runtimeId: 'native', nativeEventsShortened: true,
      nativeEvents: [frame(3, { type: 'text_delta', messageId: 'm1', text: 'hello' })] } as LoadedMessageDto];
    render(<NativeEventsDialog onClose={vi.fn()} />);
    expect(screen.getByText(/Reopen the chat to see every record/)).toBeVisible();
  });

  it('says so when the conversation has recorded nothing yet', () => {
    render(<NativeEventsDialog onClose={vi.fn()} />);
    expect(screen.getByText('This conversation has no recorded native events yet.')).toBeVisible();
    expect(screen.queryByText(/"schemaVersion"/)).toBeNull();
  });
});

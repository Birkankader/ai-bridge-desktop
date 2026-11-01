import { describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/react';
import type { ReactNode } from 'react';
import { ChatMessageRow } from '../ChatMessageRow';
import type { LoadedMessageDto } from '@/types';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import { ContentBlockType } from '@/dto/message/ContentBlockDto';

vi.mock('../MessageBubble', () => ({
  MessageBubble: ({ message }: { message: LoadedMessageDto }) => <div>{message.uuid}</div>,
}));
vi.mock('../performance/MessageViewport', () => ({
  MessageViewport: ({ children }: { children: ReactNode }) => <>{children}</>,
}));

const nativeStep = {
  uuid: 'step-1',
  type: LoadedMessageType.Assistant,
  nativeTool: { toolCallId: 'call-1', name: 'run_command', arguments: { command: 'npm test' }, status: 'done' },
  message: { role: MessageRole.Assistant, content: 'run_command' },
} as unknown as LoadedMessageDto;

const claudeStep = {
  uuid: 'step-2',
  type: LoadedMessageType.Assistant,
  message: {
    role: MessageRole.Assistant,
    content: [{ type: ContentBlockType.ToolUse, id: 'toolu_1', name: 'Bash', input: { command: 'make' } }],
  },
} as unknown as LoadedMessageDto;

const prose = {
  uuid: 'prose-1',
  type: LoadedMessageType.Assistant,
  message: { role: MessageRole.Assistant, content: [{ type: ContentBlockType.Text, text: 'hello' }] },
} as unknown as LoadedMessageDto;

function row(message: LoadedMessageDto) {
  return render(
    <ChatMessageRow message={message} sessionId={null} onRetry={vi.fn()} enabled onDebugMessage={vi.fn()} />,
  );
}

describe('a step row takes the same width as a grouped step', () => {
  // The annotation button's room (pe-7, ~28px) is what made a lone step narrower
  // than the same step inside a group card. A step has no reply to bookmark.
  it('keeps no room for a bookmark on a native step row', () => {
    const view = row(nativeStep);
    expect(view.container.querySelector('.pe-7')).toBeNull();
  });

  it('keeps no room for a bookmark on a Claude step row either', () => {
    const view = row(claudeStep);
    expect(view.container.querySelector('.pe-7')).toBeNull();
  });

  it('still keeps that room on a prose reply, which can be bookmarked', () => {
    const view = row(prose);
    expect(view.container.querySelector('.pe-7')).not.toBeNull();
  });
});

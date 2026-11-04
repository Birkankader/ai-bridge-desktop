import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { ChatMessageRow } from '../ChatMessageRow';
import type { LoadedMessageDto } from '@/types';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import { i18n } from '@/i18n';

vi.mock('../MessageBubble', () => ({
  MessageBubble: ({ message }: { message: LoadedMessageDto }) => {
    if (message.uuid === 'broken') throw new Error('cannot draw this entry');
    return <div>{message.uuid}</div>;
  },
}));
vi.mock('../performance/MessageViewport', () => ({
  MessageViewport: ({ children }: { children: ReactNode }) => <>{children}</>,
}));
vi.mock('@/api/errorReporting', () => ({ reportClientError: vi.fn() }));

const entry = (uuid: string) => ({
  uuid,
  type: LoadedMessageType.Assistant,
  message: { role: MessageRole.Assistant, content: uuid },
}) as unknown as LoadedMessageDto;

// E2: one entry that cannot be drawn used to take the whole chat down, and Retry opened the same chat
// into the same failure.
describe('a row that fails to draw', () => {
  it('shows a line of its own and leaves the rows around it', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    render(
      <>
        {['before', 'broken', 'after'].map(uuid => (
          <ChatMessageRow key={uuid} message={entry(uuid)} sessionId={null} onRetry={vi.fn()} enabled
            onDebugMessage={vi.fn()} />
        ))}
      </>,
    );
    expect(screen.getByText('before')).toBeTruthy();
    expect(screen.getByText('after')).toBeTruthy();
    expect(screen.getByRole('alert').textContent)
      .toBe(i18n.t('errorBoundary.messageFailed', { ns: 'common' }));
  });
});

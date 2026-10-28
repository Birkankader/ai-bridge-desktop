import { describe, it, expect, vi, beforeEach } from 'vitest';
import { MemoryRouter } from 'react-router-dom';
import { render, screen, within } from '@testing-library/react';
import { ChatMessageArea } from '../ChatMessageArea';
import type { LoadedMessageDto } from '../../../types';
import { LoadedMessageType, MessageRole } from '../../../dto/common';
import { _resetRuntimeCache } from '@/config/environment';

const mockSessionContext = {
  workingDirectory: '/repo' as string | null,
  setWorkingDirectory: vi.fn(),
  sessions: [] as Array<{ id: string; title: string }>,
  currentSessionId: 's1' as string | null,
  addNewSession: vi.fn(),
};
const mockChatStreamContext = { messages: [] as LoadedMessageDto[], retry: vi.fn() };

vi.mock('../../../contexts/SessionContext', () => ({ useSessionContext: () => mockSessionContext }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: vi.fn().mockResolvedValue({ status: 'ok' }) }) }));
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => ({ sessions: { load: vi.fn() } }) }));
vi.mock('../../../contexts/ChatStreamContext', () => ({ useChatStreamContext: () => mockChatStreamContext }));
vi.mock('../MessageBubble', () => ({
  MessageBubble: ({ message }: { message: LoadedMessageDto }) => <div data-testid={`bubble-${message.uuid}`}>{message.uuid}</div>,
}));
vi.mock('@/pages/ProjectSelectorPage', () => ({ ProjectSelectorPage: () => null }));
vi.mock('../EmptyState', () => ({ EmptyState: () => null }));

const tools = (uuid: string, ...names: string[]) => ({
  uuid,
  type: LoadedMessageType.Assistant,
  timestamp: '2026-10-27T11:04:00.000Z',
  message: { role: MessageRole.Assistant, content: names.map((name, i) => ({ type: 'tool_use', id: `${uuid}-${i}`, name, input: {} })) },
}) as unknown as LoadedMessageDto;
const prose = (uuid: string) => ({
  uuid,
  type: LoadedMessageType.Assistant,
  message: { role: MessageRole.Assistant, content: [{ type: 'text', text: 'hello' }] },
}) as unknown as LoadedMessageDto;
const user = (uuid: string) => ({
  uuid,
  type: LoadedMessageType.User,
  message: { role: MessageRole.User, content: 'please do it' },
}) as unknown as LoadedMessageDto;

function renderArea(messages: LoadedMessageDto[]) {
  return render(
    <MemoryRouter>
      <ChatMessageArea isStreaming={false} mergedMessages={messages} hasMore={false} isLoadingMore={false} onLoadMore={vi.fn()} />
    </MemoryRouter>,
  );
}

describe('ChatMessageArea — steps', () => {
  beforeEach(() => {
    Element.prototype.scrollIntoView = vi.fn();
    _resetRuntimeCache();
  });

  it('draws consecutive tool-only replies as one card, counted in the gutter', () => {
    const { container } = renderArea([user('u1'), tools('a1', 'Read'), tools('a2', 'Grep', 'Read'), prose('p1'), tools('a3', 'Bash')]);

    const groups = container.querySelectorAll('[data-step-group]');
    expect(groups).toHaveLength(2);
    expect(within(groups[0] as HTMLElement).getByTestId('bubble-a1')).toBeInTheDocument();
    expect(within(groups[0] as HTMLElement).getByTestId('bubble-a2')).toBeInTheDocument();
    expect(within(groups[0] as HTMLElement).queryByTestId('bubble-p1')).not.toBeInTheDocument();
    expect(within(groups[1] as HTMLElement).getByTestId('bubble-a3')).toBeInTheDocument();
    expect(screen.getByText('3 steps')).toBeInTheDocument();
    expect(screen.getByText('1 step')).toBeInTheDocument();
  });

  it('keeps every message, in order, and leaves prose as an ordinary row outside the cards', () => {
    const { container } = renderArea([user('u1'), tools('a1', 'Read'), prose('p1'), tools('a2', 'Bash')]);
    const order = Array.from(container.querySelectorAll('[data-testid^="bubble-"]')).map(node => node.getAttribute('data-testid'));
    expect(order).toEqual(['bubble-u1', 'bubble-a1', 'bubble-p1', 'bubble-a2']);
    expect(screen.getByTestId('bubble-p1').closest('[data-step-group]')).toBeNull();
  });

  it('draws no step card for a reply with no tool calls', () => {
    const { container } = renderArea([user('u1'), prose('p1')]);
    expect(container.querySelector('[data-step-group]')).toBeNull();
  });

  it('does not offer a bookmark on a row inside a step card, and still does on prose', () => {
    const { container } = renderArea([user('u1'), tools('a1', 'Read'), prose('p1')]);
    const stepRow = screen.getByTestId('bubble-a1').closest('[data-message-uuid]') as HTMLElement;
    const proseRow = screen.getByTestId('bubble-p1').closest('[data-message-uuid]') as HTMLElement;
    expect(stepRow.querySelector('.absolute')).toBeNull();
    expect(proseRow.querySelector('.absolute')).not.toBeNull();
    expect(container.querySelectorAll('[data-step-group]')).toHaveLength(1);
  });
});

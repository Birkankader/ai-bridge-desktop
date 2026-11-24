import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { i18n } from '@/i18n';
import { ChatHarnessContext } from '@/hooks/useChatHarness';
import { LoadedMessageDto } from '../../../../types';
import { LoadedMessageType, toInstance } from '../../../../dto/common';

// The reply path is not under test here; stub its heavy renderers.
vi.mock('../../StreamingMessage', () => ({
  StreamingMessage: ({ content }: { content: string }) => <div data-testid="reply-text">{content}</div>,
}));
vi.mock('../ToolRenderer', () => ({
  ToolRenderer: () => <div data-testid="tool-card" />,
}));

import { AssistantMessageRenderer } from '../AssistantMessageRenderer';

const SOCKET = 'API Error: The socket connection was closed unexpectedly. For more information, pass `verbose: true` in the second argument to fetch()';

function apiError(text: string, extra: Record<string, unknown> = {}, content?: unknown[]): LoadedMessageDto {
  return toInstance(LoadedMessageDto, {
    type: LoadedMessageType.Assistant,
    uuid: 'api-error',
    message: { role: 'assistant', content: content ?? [{ type: 'text', text }] },
    isApiErrorMessage: true,
    error: 'unknown',
    ...extra,
  });
}

describe('API error entries', () => {
  beforeEach(async () => { await i18n.changeLanguage('en'); });

  it('shows a dropped connection as one line, with the provider text one click away', () => {
    const { container } = render(<AssistantMessageRenderer message={apiError(SOCKET)} />);
    expect(screen.getByText('Connection dropped (temporary network error)')).toBeInTheDocument();
    expect(screen.queryByText('Claude')).toBeNull();
    expect(screen.queryByText(SOCKET)).toBeNull();
    expect(container.querySelector('[data-api-error="network"]')).not.toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Details' }));
    expect(screen.getByText(SOCKET)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Hide' }));
    expect(screen.queryByText(SOCKET)).toBeNull();
  });

  it('says how many attempts a folded run of failures stands for', () => {
    const folded = toInstance(LoadedMessageDto, { ...apiError(SOCKET), apiRetryCount: 9 });
    render(<AssistantMessageRenderer message={folded} />);
    expect(screen.getByText('· 9 attempts')).toBeInTheDocument();
  });

  it('summarizes provider failures and keeps actionable errors in full', () => {
    const server = render(<AssistantMessageRenderer message={apiError('API Error: Server error mid-response. The response above may be incomplete.', { error: 'server_error' })} />);
    expect(screen.getByText('The model was temporarily unavailable')).toBeInTheDocument();
    server.unmount();
    const billing = 'Credit balance is too low';
    render(<AssistantMessageRenderer message={apiError(billing, { error: 'billing_error' })} />);
    expect(screen.getByText(billing)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Details' })).toBeNull();
  });

  it('never hides reply blocks that arrived in the same entry', () => {
    render(<AssistantMessageRenderer message={apiError(SOCKET, {}, [
      { type: 'text', text: 'Partial answer' },
      { type: 'tool_use', id: 'tool-1', name: 'Read', input: { file_path: '/a.ts' } },
    ])} />);
    expect(screen.getByTestId('tool-card')).toBeInTheDocument();
    expect(screen.getByText('Partial answer')).toBeInTheDocument();
  });

  it('renders ordinary replies that merely quote an API error as replies', () => {
    render(
      <ChatHarnessContext.Provider value="claude">
        <AssistantMessageRenderer message={toInstance(LoadedMessageDto, {
          type: LoadedMessageType.Assistant, uuid: 'reply',
          message: { role: 'assistant', content: [{ type: 'text', text: `The log says: ${SOCKET}` }] },
        })} />
      </ChatHarnessContext.Provider>,
    );
    expect(screen.getByText('Claude')).toBeInTheDocument();
    expect(screen.getByTestId('reply-text')).toHaveTextContent('The log says');
  });
});

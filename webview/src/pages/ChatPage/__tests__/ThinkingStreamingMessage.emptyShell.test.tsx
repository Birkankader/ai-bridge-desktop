import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render } from '@testing-library/react';
import { ThinkingStreamingMessage } from '../ThinkingStreamingMessage';

vi.mock('@/i18n', () => ({
  useTranslation: () => ({ t: (key: string) => ({ 'thinking.thoughtFor': 'Thought for {{seconds}}s', 'thinking.thinking': 'Thinking', 'thinking.thinkingEllipsis': 'Thinking…' }[key] ?? key) }),
}));
vi.mock('@/pages/ChatPage/message-renderers/ToolRenderers/common', () => ({
  ToolWrapper: ({ children }: { children: unknown }) => <>{children}</>,
}));
vi.mock('@/contexts/ChatStreamContext', () => ({
  useThinkingExpanded: () => ({ isThinkingExpanded: true, toggleThinkingExpanded: vi.fn() }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => null }));
vi.mock('../../hooks/useAnimatedThinkingTokens', () => ({ useAnimatedThinkingTokens: () => 0 }));
vi.mock('@/pages/ChatPage/performance/MessageMarkdown', () => ({
  MessageMarkdown: ({ content }: { content: string }) => <div data-testid="markdown">{content}</div>,
}));
vi.mock('@/pages/ChatPage/message-renderers/components/CodeBlockWrapControls', () => ({
  CodeBlockWrapControls: () => null,
}));

afterEach(cleanup);

describe('ThinkingStreamingMessage', () => {
  it('draws nothing for a completed block that recorded no text', () => {
    const { container } = render(
      <ThinkingStreamingMessage thinking="  " isStreaming={false} durationMillis={1200} />,
    );
    expect(container).toBeEmptyDOMElement();
  });

  it('draws nothing for a finished block of blank lines that has no duration', () => {
    const { container } = render(<ThinkingStreamingMessage thinking={'\n\n'} isStreaming={false} />);
    expect(container).toBeEmptyDOMElement();
  });

  it('keeps substantive thinking, and a block still thinking keeps its one status', () => {
    const substantive = render(
      <ThinkingStreamingMessage thinking="Checking the parser." isStreaming={false} durationMillis={1200} />,
    );
    expect(substantive.getByTestId('markdown')).toHaveTextContent('Checking the parser.');

    const active = render(<ThinkingStreamingMessage thinking="" isStreaming estimatedTokens={12} />);
    expect(active.getByText(/Thinking/)).toBeInTheDocument();
  });
});

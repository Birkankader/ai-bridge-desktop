import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render } from '@testing-library/react';
import { ThinkingStreamingMessage } from '../ThinkingStreamingMessage';

vi.mock('@/i18n', () => ({
  useTranslation: () => ({ t: (key: string) => ({ 'thinking.thoughtFor': 'Thought for {{seconds}}s', 'thinking.thought': 'Thought', 'thinking.thinking': 'Thinking', 'thinking.thinkingEllipsis': 'Thinking…' }[key] ?? key) }),
}));
vi.mock('@/pages/ChatPage/message-renderers/ToolRenderers/common', () => ({
  ToolWrapper: ({ children }: { children: unknown }) => <>{children}</>,
}));
const expanded = vi.hoisted(() => ({ value: true }));
vi.mock('@/contexts/ChatStreamContext', () => ({
  useThinkingExpanded: () => ({ isThinkingExpanded: expanded.value, toggleThinkingExpanded: vi.fn() }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => null }));
vi.mock('../../hooks/useAnimatedThinkingTokens', () => ({ useAnimatedThinkingTokens: () => 0 }));
vi.mock('@/pages/ChatPage/performance/MessageMarkdown', () => ({
  MessageMarkdown: ({ content }: { content: string }) => <div data-testid="markdown">{content}</div>,
}));
vi.mock('@/pages/ChatPage/message-renderers/components/CodeBlockWrapControls', () => ({
  CodeBlockWrapControls: () => null,
}));

afterEach(() => {
  cleanup();
  expanded.value = true;
});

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

  it('says what a closed thought came to, and leaves that out once its text is open', () => {
    expanded.value = false;
    const thought = <ThinkingStreamingMessage thinking={'The user wants a build.\n\nNext I check the trust store.'} isStreaming={false} durationMillis={3100} />;
    const { container, rerender } = render(thought);
    expect(container.querySelector('[data-thinking-gist="done"]')).toHaveTextContent('Next I check the trust store.');
    expanded.value = true;
    rerender(<ThinkingStreamingMessage thinking={'The user wants a build.\n\nNext I check the trust store. '} isStreaming={false} durationMillis={3100} />);
    expect(container.querySelector('[data-thinking-gist]')).toBeNull();
  });

  it('shows a thought while it is written, and gives one of no length no seconds', () => {
    expanded.value = false;
    const live = render(<ThinkingStreamingMessage thinking="Looking at the wrapper" isStreaming />);
    expect(live.container.querySelector('[data-thinking-gist="live"]')).toHaveTextContent('Looking at the wrapper');
    cleanup();
    const brief = render(<ThinkingStreamingMessage thinking="Reading both files." isStreaming={false} durationMillis={300} />);
    expect(brief.getByText('Thought')).toBeInTheDocument();
  });
});

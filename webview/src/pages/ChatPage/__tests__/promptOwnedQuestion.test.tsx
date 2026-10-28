import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { ContentBlockType, ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';

/**
 * While the card for a question Claude asked is open at the end of the stream, the
 * question's tool call is not drawn above it: a bare "AskUserQuestion" bullet says
 * nothing the card does not. A reply that is only that call has no row either. Once
 * the question is answered, the call is drawn again with the question and answer.
 */

// The renderers' barrel would build the API singleton; only the pills are needed from it.
vi.mock('@/pages/ChatPage/message-renderers', () => ({ ContextPills: () => null }));
vi.mock('../MessageBubble', () => ({
  MessageBubble: ({ message }: { message: LoadedMessageDto }) => <div data-testid="bubble">{message.uuid}</div>,
}));
vi.mock('../performance/MessageViewport', () => ({
  MessageViewport: ({ children }: { children: React.ReactNode }) => <div data-testid="viewport">{children}</div>,
}));
vi.mock('@/components/ConversationTools/ConversationAnnotationButton', () => ({
  ConversationAnnotationButton: () => <button type="button" data-testid="bookmark" />,
}));

import { AskUserQuestionRenderer } from '../message-renderers/ToolRenderers/AskUserQuestion';
import { PromptOwnedToolContext } from '../message-renderers/ToolRenderers/common/promptOwned';
import { ChatMessageRow } from '../ChatMessageRow';

const QUESTIONS = { questions: [{ question: 'Where should refreshed tokens be stored?', header: 'Storage', multiSelect: false, options: [] }] };

function ask(id = 'toolu_ask', result?: LoadedMessageDto): ToolUseBlockDto {
  return Object.assign(new ToolUseBlockDto(), { type: ContentBlockType.ToolUse, id, name: 'AskUserQuestion', input: QUESTIONS, tool_result: result });
}

const answer = { message: { content: [{ type: ContentBlockType.ToolResult, content: 'Redis' }] } } as unknown as LoadedMessageDto;

function assistant(uuid: string, ...blocks: unknown[]): LoadedMessageDto {
  return {
    uuid,
    type: LoadedMessageType.Assistant,
    message: { role: MessageRole.Assistant, content: blocks },
  } as unknown as LoadedMessageDto;
}
const text = (value: string) => ({ type: 'text', text: value });
const toolUse = (block: ToolUseBlockDto) => ({ ...block });

function renderRow(message: LoadedMessageDto, ownedId: string | null) {
  return render(
    <PromptOwnedToolContext.Provider value={ownedId}>
      <ChatMessageRow message={message} sessionId="s1" onRetry={vi.fn()} enabled onDebugMessage={vi.fn()} />
    </PromptOwnedToolContext.Provider>,
  );
}

afterEach(cleanup);

describe('the question tool call while its card is open', () => {
  it('draws nothing of its own: the card is the question', () => {
    const { container } = render(
      <PromptOwnedToolContext.Provider value="toolu_ask">
        <AskUserQuestionRenderer toolUse={ask()} />
      </PromptOwnedToolContext.Provider>,
    );
    expect(container).toBeEmptyDOMElement();
    expect(screen.queryByText('AskUserQuestion')).not.toBeInTheDocument();
  });

  it('is drawn as before where no card is open, or the card is for another question', () => {
    const { rerender } = render(<AskUserQuestionRenderer toolUse={ask()} />);
    expect(screen.getByText('AskUserQuestion')).toBeInTheDocument();

    rerender(
      <PromptOwnedToolContext.Provider value="toolu_other">
        <AskUserQuestionRenderer toolUse={ask()} />
      </PromptOwnedToolContext.Provider>,
    );
    expect(screen.getByText('AskUserQuestion')).toBeInTheDocument();
  });

  it('comes back with the question and the answer once it has a result', () => {
    render(
      <PromptOwnedToolContext.Provider value="toolu_ask">
        <AskUserQuestionRenderer toolUse={ask('toolu_ask', answer)} toolResult={answer} />
      </PromptOwnedToolContext.Provider>,
    );
    expect(screen.getByText('AskUserQuestion')).toBeInTheDocument();
    expect(screen.getByText('Where should refreshed tokens be stored?')).toBeInTheDocument();
    expect(screen.getByText('Redis')).toBeInTheDocument();
  });
});

describe('the reply that holds the question', () => {
  it('has no row when the question is all of it: no time, no label, no bookmark beside nothing', () => {
    const { container } = renderRow(assistant('a1', toolUse(ask())), 'toolu_ask');
    expect(container).toBeEmptyDOMElement();
  });

  it('keeps its row when it also says something', () => {
    renderRow(assistant('a1', text('Let me do that.'), toolUse(ask())), 'toolu_ask');
    expect(screen.getByTestId('bubble')).toBeInTheDocument();
    expect(screen.getByTestId('bookmark')).toBeInTheDocument();
  });

  it('keeps its row when the card is for another question, or none is open', () => {
    const { rerender } = renderRow(assistant('a1', toolUse(ask())), 'toolu_other');
    expect(screen.getByTestId('bubble')).toBeInTheDocument();

    rerender(
      <PromptOwnedToolContext.Provider value={null}>
        <ChatMessageRow message={assistant('a1', toolUse(ask()))} sessionId="s1" onRetry={vi.fn()} enabled onDebugMessage={vi.fn()} />
      </PromptOwnedToolContext.Provider>,
    );
    expect(screen.getByTestId('bubble')).toBeInTheDocument();
  });

  it('keeps its row once the question has its answer', () => {
    renderRow(assistant('a1', toolUse(ask('toolu_ask', answer))), 'toolu_ask');
    expect(screen.getByTestId('bubble')).toBeInTheDocument();
  });
});

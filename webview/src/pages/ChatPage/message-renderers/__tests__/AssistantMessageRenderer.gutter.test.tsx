import { describe, it, expect, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { LoadedMessageDto } from '../../../../types';
import { LoadedMessageType, toInstance } from '../../../../dto/common';

// The tool cards are not what is under test: the gutter label is.
vi.mock('../ToolRenderer', () => ({ ToolRenderer: () => <div data-testid="tool" /> }));
vi.mock('@/hooks/useChatHarness', () => ({ useChatHarness: () => null, agentName: () => 'Claude' }));

import { AssistantMessageRenderer } from '../AssistantMessageRenderer';

function toolOnly(...names: string[]): LoadedMessageDto {
  return toInstance(LoadedMessageDto, {
    type: LoadedMessageType.Assistant,
    uuid: 'a-test',
    timestamp: '2026-10-27T14:05:00.000Z',
    message: {
      role: 'assistant',
      content: names.map((name, index) => ({ type: 'tool_use', id: `t${index}`, name, input: {} })),
    },
  });
}

describe('AssistantMessageRenderer — the gutter label of a reply made of tool calls', () => {
  it('counts the steps when every call is a compact step', () => {
    render(<AssistantMessageRenderer message={toolOnly('Read', 'Grep')} />);
    expect(screen.getByText('2 steps')).toBeInTheDocument();
  });

  it('names the agent on a lone step instead of counting to one', () => {
    render(<AssistantMessageRenderer message={toolOnly('Read')} />);
    expect(screen.getByText('Claude')).toBeInTheDocument();
    expect(screen.queryByText('1 step')).not.toBeInTheDocument();
  });

  it('does not call a question a step: a tool that keeps its full card is Claude\'s, not "1 step"', () => {
    render(<AssistantMessageRenderer message={toolOnly('AskUserQuestion')} />);
    expect(screen.queryByText('1 step')).not.toBeInTheDocument();
    expect(screen.getByText('Claude')).toBeInTheDocument();
  });

  it('does not count a mixed reply as steps either', () => {
    render(<AssistantMessageRenderer message={toolOnly('Read', 'ExitPlanMode')} />);
    expect(screen.queryByText('2 steps')).not.toBeInTheDocument();
    expect(screen.getByText('Claude')).toBeInTheDocument();
  });
});

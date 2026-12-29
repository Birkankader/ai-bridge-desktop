import { describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';
import { StepGroup } from '../StepGroup';
import { CHAT_FIND_REVEAL_EVENT } from '../find/findInTranscript';
import { summarizeStepRun } from '../groupStepRuns';

function command(status: 'running' | 'failed' | 'unavailable'): LoadedMessageDto {
  const tool = {
    type: 'tool_use', id: 't1', name: 'Bash', input: { command: 'npm test' },
    ...(status === 'failed' ? {
      tool_result: {
        type: LoadedMessageType.User,
        message: { role: MessageRole.User, content: [{ type: 'tool_result', tool_use_id: 't1', content: 'boom', is_error: true }] },
      },
    } : {}),
  };
  return {
    uuid: 'a1',
    type: LoadedMessageType.Assistant,
    timestamp: '2026-10-30T10:00:00.000Z',
    isStreaming: status === 'running',
    message: { role: MessageRole.Assistant, content: [tool] },
  } as unknown as LoadedMessageDto;
}

function running(name: string): LoadedMessageDto {
  return {
    uuid: name,
    type: LoadedMessageType.Assistant,
    timestamp: '2026-10-30T10:00:00.000Z',
    message: { role: MessageRole.Assistant, content: [{ type: 'tool_use', id: name, name, input: {} }] },
  } as unknown as LoadedMessageDto;
}

describe('StepGroup status', () => {
  it('says running without asking for attention, and stays folded while its steps run', () => {
    const message = command('running');
    render(
      <StepGroup summary={summarizeStepRun([message])}>
        <div>npm test</div>
      </StepGroup>,
    );
    const group = document.querySelector('[data-step-group]') as HTMLElement;
    expect(group).toHaveAttribute('data-status', 'running');
    expect(group).not.toHaveAttribute('open');
    expect(screen.getByText('Ran 1 command')).toBeInTheDocument();
    expect(screen.getByText('Running')).toBeInTheDocument();
    expect(screen.queryByText(/failed/)).toBeNull();
  });

  it('says how many failed, and leaves the fold to the reader', () => {
    const running = command('running');
    const { rerender } = render(
      <StepGroup summary={summarizeStepRun([running])}>
        <div>npm test</div>
      </StepGroup>,
    );
    const group = document.querySelector('[data-step-group]') as HTMLElement;
    const failed = command('failed');
    rerender(
      <StepGroup summary={summarizeStepRun([failed])}>
        <div>npm test</div>
      </StepGroup>,
    );
    expect(group).toHaveAttribute('data-status', 'failed');
    expect(group).not.toHaveAttribute('open');
    expect(screen.getByText('1 failed')).toBeInTheDocument();
    fireEvent.click(screen.getByText('Ran 1 command'));
    expect(group).toHaveAttribute('open');
    rerender(
      <StepGroup summary={summarizeStepRun([running])}>
        <div>npm test</div>
      </StepGroup>,
    );
    expect(group).toHaveAttribute('open');
  });

  describe('a long run', () => {
    const run = (count: number) => (
      <StepGroup summary={summarizeStepRun(Array.from({ length: count }, (_, at) => running(`Read-${at}`)))}>
        {Array.from({ length: count }, (_, at) => <div key={at}>{`step ${at}`}</div>)}
      </StepGroup>
    );
    const shown = () => screen.getAllByText(/^step \d+$/).filter(step => !step.closest('[hidden]')).map(step => step.textContent);

    it('shows every step up to eight', () => {
      render(run(8));
      expect(shown()).toHaveLength(8);
      expect(screen.queryByRole('button', { name: /earlier/ })).toBeNull();
    });

    it('shows its latest steps and says how many came before, until the reader asks for them', () => {
      const { rerender } = render(run(12));
      expect(shown()).toEqual(['step 5', 'step 6', 'step 7', 'step 8', 'step 9', 'step 10', 'step 11']);
      fireEvent.click(screen.getByRole('button', { name: 'Show 5 earlier steps' }));
      expect(shown()).toHaveLength(12);
      rerender(run(13));
      expect(shown()).toHaveLength(13);
    });

    it('shows all of it when find in chat reaches a match in a step left out', () => {
      render(run(12));
      fireEvent(screen.getByText('step 0'), new CustomEvent(CHAT_FIND_REVEAL_EVENT, { bubbles: true }));
      expect(shown()).toHaveLength(12);
    });
  });

  it('writes the work in a fixed order, starting with a capital', () => {
    const summary = summarizeStepRun([running('Bash'), running('Read'), running('Edit'), running('Grep'), running('Task')]);
    render(<StepGroup summary={summary}><div /></StepGroup>);
    expect(screen.getByText('Read 1 file, searched 1 time, edited 1 file, ran 1 command, used 1 tool')).toBeInTheDocument();
  });

  it('names a missing result without calling it a failure', () => {
    const message = command('unavailable');
    render(
      <StepGroup summary={summarizeStepRun([message])}>
        <div>npm test</div>
      </StepGroup>,
    );
    const group = document.querySelector('[data-step-group]') as HTMLElement;
    expect(group).toHaveAttribute('data-status', 'unavailable');
    expect(screen.getByText('No result')).toBeInTheDocument();
    expect(screen.queryByText(/failed/)).toBeNull();
  });
});

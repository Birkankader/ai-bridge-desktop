import { describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';
import { StepGroup } from '../StepGroup';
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

describe('StepGroup status', () => {
  it('says running without asking for attention, and opens while it runs', () => {
    const message = command('running');
    render(
      <StepGroup summary={summarizeStepRun([message])}>
        <div>npm test</div>
      </StepGroup>,
    );
    const group = document.querySelector('[data-step-group]') as HTMLElement;
    expect(group).toHaveAttribute('data-status', 'running');
    expect(group).toHaveAttribute('open');
    expect(screen.getByText('Running')).toBeInTheDocument();
    expect(screen.queryByText('Failed')).toBeNull();
  });

  it('keeps a later failure visible after the reader collapsed a running group', () => {
    const running = command('running');
    const { rerender } = render(
      <StepGroup summary={summarizeStepRun([running])}>
        <div>npm test</div>
      </StepGroup>,
    );
    fireEvent.click(screen.getByText('Running'));
    const group = document.querySelector('[data-step-group]') as HTMLElement;
    expect(group).not.toHaveAttribute('open');

    const failed = command('failed');
    rerender(
      <StepGroup summary={summarizeStepRun([failed])}>
        <div>npm test</div>
      </StepGroup>,
    );
    expect(group).toHaveAttribute('data-status', 'failed');
    expect(group).not.toHaveAttribute('open');
    expect(screen.getByText('Failed')).toBeInTheDocument();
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
    expect(screen.queryByText('Failed')).toBeNull();
  });
});

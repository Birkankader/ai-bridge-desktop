import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { ContentBlockType, ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import type { LoadedMessageDto } from '@/types';
import { buildUserDeclinedContent } from '@/shared';
import { ToolStep } from '../ToolStep';
import { StepGroupContext, ToolWrapper, toolStatus } from '../ToolRenderers/common';
import { AwaitingApprovalToolContext } from '../ToolRenderers/common/awaitingApproval';

// ToolWrapper pulls in the renderer barrel for its context pills; keep that out of a step test.
vi.mock('@/pages/ChatPage/message-renderers', () => ({ ContextPills: () => null }));
vi.mock('@/contexts/SettingsContext', () => ({ useSettingsOrNull: () => null }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/repo' }) }));

afterEach(cleanup);

function call(name: string, input: Record<string, unknown>): ToolUseBlockDto {
  return Object.assign(new ToolUseBlockDto(), { type: ContentBlockType.ToolUse, id: 'toolu_1', name, input });
}

function result(content: string, isError = false): LoadedMessageDto {
  return {
    message: { content: [{ type: ContentBlockType.ToolResult, tool_use_id: 'toolu_1', content, is_error: isError }] },
  } as unknown as LoadedMessageDto;
}

function step(toolUse: ToolUseBlockDto, toolResult?: LoadedMessageDto, streaming = false) {
  const status = toolStatus(toolResult, streaming);
  return (
    <ToolStep toolUse={toolUse} toolResult={toolResult} status={status}>
      <ToolWrapper>
        <div>full detail of the call</div>
      </ToolWrapper>
    </ToolStep>
  );
}

describe('ToolStep', () => {
  it('draws one compact line and opens to the full detail on a click, and closes again', () => {
    render(step(call('Read', { file_path: '/repo/webview/src/catalog.tsx' }), result('ok')));

    const toggle = screen.getByRole('button', { name: /catalog\.tsx/ });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByText('full detail of the call')).not.toBeInTheDocument();

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByText('full detail of the call')).toBeInTheDocument();
    expect(toggle).toHaveAttribute('aria-controls', screen.getByText('full detail of the call').closest('[id]')?.id);

    fireEvent.click(toggle);
    expect(screen.queryByText('full detail of the call')).not.toBeInTheDocument();
  });

  it('shows the folder next to the file, relative to the project', () => {
    render(step(call('Read', { file_path: '/repo/webview/src/catalog.tsx' }), result('ok')));
    expect(screen.getByRole('button')).toHaveTextContent('webview/src');
    expect(screen.getByRole('button')).not.toHaveTextContent('/repo/');
  });

  it('puts the verb and the target in the line, the target in the code font', () => {
    render(step(call('Edit', { file_path: '/repo/src/a.ts', old_string: 'a', new_string: 'b' }), result('ok')));
    expect(screen.getByText('a.ts').tagName).toBe('B');
    expect(screen.getByRole('button')).toHaveTextContent(/Edited\s*a\.ts/);
  });

  it('keeps a failed call closed, with the failure on its line and the end of its output under it', () => {
    const { container } = render(step(call('Bash', { command: 'make' }), result('Exit code 2\nboom', true)));
    expect(screen.getByRole('button', { name: /Failed: Exit code 2/ })).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByText('full detail of the call')).not.toBeInTheDocument();
    expect(container.querySelector('[data-output-peek]')).toHaveTextContent('boom');
  });

  it('keeps a declined call closed, and the reader can open it', () => {
    render(step(call('Bash', { command: 'make' }), result(buildUserDeclinedContent(), true)));
    const toggle = screen.getByRole('button', { name: /Declined/ });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
  });

  it('says a call is running while its reply streams, and that it has no result once it stopped', () => {
    const { container, unmount } = render(step(call('Bash', { command: 'make' }), undefined, true));
    expect(screen.getByRole('button')).toHaveTextContent('Running make');
    // The verb is the status: no second "Running" word at the end of the row.
    expect(container.querySelector('[data-step-result]')).toBeNull();
    unmount();
    render(step(call('Bash', { command: 'make' }), undefined, false));
    expect(screen.getByRole('button')).toHaveTextContent('Run make');
    expect(screen.getByRole('button')).toHaveTextContent('No result');
  });

  it('reads a call waiting for approval in the base form, with that word at the end', () => {
    render(
      <AwaitingApprovalToolContext.Provider value="toolu_1">
        {step(call('Bash', { command: 'make' }), undefined, true)}
      </AwaitingApprovalToolContext.Provider>,
    );
    const row = screen.getByRole('button');
    expect(row.textContent).toContain('Run make');
    expect(row.textContent).toContain('Waiting for approval');
    expect(row.textContent).not.toContain('Running make');
  });

  it('counts as exactly one message for the fold, closed or open', () => {
    const { container } = render(step(call('Read', { file_path: '/repo/a.ts' }), result('ok')));
    expect(container.querySelectorAll('[data-message-bullet]')).toHaveLength(1);
    fireEvent.click(screen.getByRole('button'));
    // The detail's own wrapper draws no bullet inside a step.
    expect(container.querySelectorAll('[data-message-bullet]')).toHaveLength(1);
  });

  it('stands alone as a bordered card, and as a member of a group it draws no border of its own', () => {
    const alone = render(step(call('Read', { file_path: '/repo/a.ts' }), result('ok')));
    expect(alone.container.querySelector('[data-tool-step]')?.className).toContain('border');
    alone.unmount();

    const grouped = render(<StepGroupContext.Provider value>{step(call('Read', { file_path: '/repo/a.ts' }), result('ok'))}</StepGroupContext.Provider>);
    expect(grouped.container.querySelector('[data-tool-step]')?.className).not.toContain('border');
  });

  it('keeps a step inside another step\'s detail standing alone', () => {
    const inner = step(call('Read', { file_path: '/repo/inner.ts' }), result('ok'));
    render(
      <StepGroupContext.Provider value>
        <ToolStep toolUse={call('Task', { description: 'look around' })} toolResult={result('ok')} status="success">
          {inner}
        </ToolStep>
      </StepGroupContext.Provider>,
    );
    fireEvent.click(screen.getByRole('button', { name: /look around/ }));
    const steps = document.querySelectorAll('[data-tool-step]');
    expect(steps).toHaveLength(2);
    expect(steps[0].className).not.toContain('border');
    expect(steps[1].className).toContain('border');
  });
});

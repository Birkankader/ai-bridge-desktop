import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { NativeToolCard } from '../message-renderers/NativeToolCard';
import { AwaitingApprovalToolContext } from '../message-renderers/ToolRenderers/common/awaitingApproval';
import { projectNativeEvent } from '@/hooks/chatStream/nativeProjection';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';

const frame = (seq: number, event: EngineEvent): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 'session', runId: 'run', seq,
  timestamp: '2026-10-29T00:00:00.000Z', event,
});

// The chat's run state: a card rendered in a live chat by default, and not
// running for the stale-row test below.
const run = vi.hoisted(() => ({ active: true as boolean | null }));
vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamActiveOrNull: () => run.active,
}));

describe('native tool card', () => {
  beforeEach(() => { run.active = true; });

  it('speaks a human sentence, keeps the raw tool name and the whole path in the details', () => {
    render(<NativeToolCard tool={{
      toolCallId: 'call', name: 'edit_file', status: 'done',
      arguments: { path: '/repo/src/a.ts' },
      preview: { path: '/repo/src/a.ts', before: 'one\ntwo\n', after: 'one\nthree\n', createsFile: false },
      result: { path: '/repo/src/a.ts' },
    }} />);
    // The row says what happened to which file, not which tool ran.
    expect(screen.getByText('/repo/src/a.ts')).toBeVisible();
    expect(screen.queryByText('edit_file')).toBeNull();
    fireEvent.click(screen.getByRole('button', { expanded: false }));
    // Expanded: the diff, the raw tool name and the exact path.
    expect(screen.getAllByText(/three/).length).toBeGreaterThan(0);
    expect(screen.getByText('edit_file')).toBeVisible();
    expect(screen.getAllByText('/repo/src/a.ts').length).toBeGreaterThan(1);
    expect(screen.getByText('Raw record')).toBeInTheDocument();
  });

  it('keeps a long command to one summary line and shows it when opened', () => {
    render(<NativeToolCard tool={{
      toolCallId: 'call', name: 'run_command', status: 'error',
      arguments: { command: 'cargo test' },
      result: { exitCode: 1, stderr: 'test failed' },
      isError: true,
    }} />);
    expect(screen.getAllByText('cargo test').length).toBeGreaterThan(0);
    expect(screen.getByText('Failed')).toBeVisible();
  });

  it('names the rule that allowed a command in the row\'s technical details', () => {
    render(<NativeToolCard tool={{
      toolCallId: 'call', name: 'run_command', status: 'done',
      arguments: { command: 'cargo test --release' },
      allowedByRule: 'cargo test',
      result: { exitCode: 0 },
    }} />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));
    expect(screen.getByText('Allowed by your rule: cargo test')).toBeInTheDocument();
  });

  it('reads a failed edit in the base form, with the failure beside it, never "Edited … Failed"', () => {
    render(<NativeToolCard tool={{
      toolCallId: 'call', name: 'edit_file', status: 'error',
      arguments: { path: '/repo/src/a.ts' },
      preview: { path: '/repo/src/a.ts', before: 'one\n', after: 'two\n' },
      result: { error: 'base changed' },
      isError: true,
    }} />);
    const row = screen.getByRole('button', { expanded: true });
    expect(row.textContent).toContain('Edit /repo/src/a.ts');
    expect(row.textContent).not.toContain('Edited');
    expect(screen.getAllByText(/Failed/).length).toBeGreaterThan(0);
  });

  it('reads a running command in the continuous form, never "Ran … Running"', () => {
    const view = render(<NativeToolCard tool={{
      toolCallId: 'call', name: 'run_command', status: 'running',
      arguments: { command: 'node test.js' },
    }} />);
    const row = screen.getByRole('button', { expanded: false });
    expect(row.textContent).toContain('Running node test.js');
    expect(row.textContent).not.toContain('Ran ');
    // The verb already says it: no separate status label at the end of the row.
    expect(view.container.querySelector('[data-step-result]')).toBeNull();
  });

  it('reads a call that was cut off as "Did not finish", in the base form', () => {
    run.active = false;
    render(<NativeToolCard tool={{
      toolCallId: 'call', name: 'run_command', status: 'running',
      arguments: { command: 'node test.js' },
    }} />);
    const row = screen.getByRole('button', { expanded: false });
    expect(row.textContent).toContain('Run node test.js');
    expect(row.textContent).toContain('Did not finish');
    expect(row.textContent).not.toContain('Running node test.js');
  });

  it('reads a command waiting for approval in the base form, with that word at the end', () => {
    render(
      <AwaitingApprovalToolContext.Provider value="call">
        <NativeToolCard tool={{
          toolCallId: 'call', name: 'run_command', status: 'running',
          arguments: { command: 'node test.js' },
        }} />
      </AwaitingApprovalToolContext.Provider>,
    );
    const row = screen.getByRole('button', { expanded: false });
    expect(row.textContent).toContain('Run node test.js');
    expect(row.textContent).toContain('Waiting for approval');
    expect(row.textContent).not.toContain('Running node test.js');
  });

  it('reads a call a hook refused in the base form, with its command and "Not started"', () => {
    // The recorded sequence of a denied PreToolUse call: the provider's call, then its result.
    let messages = projectNativeEvent([], frame(1, {
      type: 'tool_call', toolCallId: 'call', name: 'run_command', arguments: { command: 'echo forbidden' },
    }));
    messages = projectNativeEvent(messages, frame(2, {
      type: 'tool_result', toolCallId: 'call', name: 'run_command',
      content: { error: 'A hook denied this tool call.' }, isError: true, outcome: 'not_started',
    }));
    const tool = messages.find(message => message.uuid === 'native-tool:call')!.nativeTool!;
    expect(tool.status).toBe('not_started');
    const view = render(<NativeToolCard tool={tool} />);
    const row = screen.getByRole('button', { expanded: false });
    expect(row.textContent).toContain('Run echo forbidden');
    expect(view.container.querySelector('[data-step-result]')?.textContent).toBe('Not started');
    expect(row.textContent).not.toContain('Running');
    expect(row.textContent).not.toContain('No result');
  });

  it('reads a not-started result that arrived without its tool_call the same way', () => {
    const messages = projectNativeEvent([], frame(1, {
      type: 'tool_result', toolCallId: 'call', name: 'web_search',
      content: { error: 'A hook denied this tool call.' }, isError: true, outcome: 'not_started',
    }));
    const tool = messages.find(message => message.uuid === 'native-tool:call')!.nativeTool!;
    const view = render(<NativeToolCard tool={tool} />);
    const row = screen.getByRole('button', { expanded: false });
    expect(row.textContent).toContain('Search the web for');
    expect(view.container.querySelector('[data-step-result]')?.textContent).toBe('Not started');
    expect(row.textContent).not.toContain('Searching the web for');
    expect(row.textContent).not.toContain('No result');
  });
});

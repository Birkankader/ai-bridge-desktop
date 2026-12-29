import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { NativeToolCard } from '../message-renderers/NativeToolCard';
import { AwaitingApprovalToolContext } from '../message-renderers/ToolRenderers/common/awaitingApproval';
import { PromptOwnedToolContext } from '../message-renderers/ToolRenderers/common/promptOwned';
import { projectNativeEvent, projectNativeHistory } from '@/hooks/chatStream/nativeProjection';
import { MessageType } from '@/shared';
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
const bridge = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));

describe('native tool card', () => {
  beforeEach(() => {
    run.active = true;
    bridge.send.mockReset();
  });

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

  it('lists a search\'s source, its notes, the web results and then the news', () => {
    render(<NativeToolCard tool={{
      toolCallId: 'call', name: 'web_search', status: 'done',
      arguments: { query: 'rust release', news: true },
      result: {
        turn: 4, provider: 'exa', providerName: 'Exa', query: 'rust release', pagesRead: 2,
        notes: ['Serper failed (HTTP 500). These results are from Exa.'],
        results: [{ title: 'Rust 1.90', url: 'https://blog.rust-lang.org/1.90' }],
        newsResults: [{ title: 'Rust ships', url: 'https://news.test/rust' }],
      },
    }} />);
    // Web and news results are counted together on the row.
    expect(screen.getByRole('button', { expanded: false }).textContent).toContain('2');
    fireEvent.click(screen.getByRole('button', { expanded: false }));
    expect(screen.getByText('Results from Exa, pages read: 2.')).toBeVisible();
    expect(screen.getByText('Serper failed (HTTP 500). These results are from Exa.')).toBeVisible();
    expect(screen.getByRole('link', { name: 'Rust 1.90' })).toHaveAttribute('href', 'https://blog.rust-lang.org/1.90');
    expect(screen.getByText('News')).toBeVisible();
    expect(screen.getByRole('link', { name: 'Rust ships' })).toHaveAttribute('href', 'https://news.test/rust');
  });

  it('keeps a long command to one summary line and shows it when opened', () => {
    render(<NativeToolCard tool={{
      toolCallId: 'call', name: 'run_command', status: 'error',
      arguments: { command: 'cargo test' },
      result: { exitCode: 1, stderr: 'test failed' },
      isError: true,
    }} />);
    expect(screen.getAllByText('cargo test').length).toBeGreaterThan(0);
    expect(screen.getByText('Failed: test failed')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { expanded: false }));
    expect(screen.getByText('Failed')).toBeVisible();
  });

  it('copies the command, and opens an edit that landed in the Changes tab', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    const { unmount } = render(<NativeToolCard tool={{
      toolCallId: 'call', name: 'run_command', status: 'error',
      arguments: { command: 'cargo test --workspace' },
      result: { exitCode: 1, stderr: 'test failed' },
      isError: true,
    }} />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));
    fireEvent.click(screen.getByRole('button', { name: 'Copy the command' }));
    expect(writeText).toHaveBeenCalledWith('cargo test --workspace');
    expect(await screen.findByRole('button', { name: 'Copied' })).toBeInTheDocument();
    unmount();

    const { resetChangesDock, changesDockRequest } = await import('../changes/changesDock');
    resetChangesDock();
    const edit = (status: 'done' | 'declined') => render(<NativeToolCard tool={{
      toolCallId: `edit-${status}`, name: 'edit_file', status,
      arguments: { path: '/repo/src/a.ts' },
      preview: { path: '/repo/src/a.ts', before: 'one\n', after: 'two\n', createsFile: false },
      result: status === 'done' ? { path: '/repo/src/a.ts' } : { error: 'declined' },
      isError: status !== 'done',
    }} />);
    // A declined edit is no change of the conversation.
    const declined = edit('declined');
    fireEvent.click(screen.getByRole('button', { expanded: false }));
    expect(screen.queryByRole('button', { name: 'Open in Changes' })).toBeNull();
    declined.unmount();
    edit('done');
    fireEvent.click(screen.getByRole('button', { expanded: false }));
    fireEvent.click(screen.getByRole('button', { name: 'Open in Changes' }));
    expect(changesDockRequest()).toMatchObject({ focusPath: '/repo/src/a.ts' });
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
    const row = screen.getByRole('button', { expanded: false });
    expect(row.textContent).toContain('Failed: base changed');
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

  it('reads a question whose card is open as waiting for an answer, also after a reload', () => {
    // After a reload no frame streams, yet the run waits on the card below.
    run.active = false;
    const tool = {
      toolCallId: 'ask', name: 'ask_user', status: 'running' as const, arguments: {},
      preview: { tool: 'ask_user', questions: [{ question: 'Which database?', options: [] }] },
    };
    const view = render(
      <PromptOwnedToolContext.Provider value="ask">
        <NativeToolCard tool={tool} />
      </PromptOwnedToolContext.Provider>,
    );
    const row = screen.getByRole('button', { expanded: false });
    expect(row.textContent).toContain('Which database?');
    expect(row.textContent).toContain('Waiting for your answer');
    expect(row.textContent).not.toContain('Did not finish');
    // With no card open, the same call is one that was cut off.
    view.rerender(<NativeToolCard tool={tool} />);
    expect(screen.getByRole('button', { expanded: false }).textContent).toContain('Did not finish');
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

  describe('a command\'s output', () => {
    const delta = (seq: number, text: string, stream: 'stdout' | 'stderr' = 'stdout', skippedBytes?: number) => frame(seq, {
      type: 'tool_output_delta', toolCallId: 'call', stream, text, ...(skippedBytes ? { skippedBytes } : {}),
    });
    const started = () => projectNativeEvent([], frame(1, {
      type: 'tool_call', toolCallId: 'call', name: 'run_command', arguments: { command: 'cargo build' },
    }));
    const toolOf = (messages: ReturnType<typeof projectNativeEvent>) =>
      messages.find(message => message.uuid === 'native-tool:call')!.nativeTool!;
    const result = (seq: number) => frame(seq, {
      type: 'tool_result', toolCallId: 'call', name: 'run_command', isError: false, outcome: 'completed',
      content: { exitCode: 0, success: true, stdout: 'whole stdout', stderr: 'whole stderr' },
    });

    it('stays closed while the command runs, with the end of its output under the line, and shows it all when opened', () => {
      let messages = projectNativeEvent(started(), delta(2, '\x1b[32mCompiling\x1b[0m a\n'));
      const view = render(<NativeToolCard tool={toolOf(messages)} />);
      const row = screen.getByRole('button', { expanded: false });
      expect(view.container.querySelector('[data-output-peek]')).toHaveTextContent('Compiling a');
      expect(view.container.textContent).not.toContain('\x1b');
      fireEvent.click(row);
      expect(view.container.querySelector('[data-output-peek]')).toBeNull();

      messages = projectNativeEvent(messages, delta(3, 'warning\n', 'stderr'));
      messages = projectNativeEvent(messages, delta(4, 'Compiling b\n', 'stdout', 1234));
      view.rerender(<NativeToolCard tool={toolOf(messages)} />);
      const shown = view.container.querySelector('[data-native-output]')!.textContent;
      expect(shown).toContain('warning');
      expect(shown).toContain('1234');
      expect(shown).toContain('Compiling b');
    });

    it('is still closed when it ends and shows the two streams when opened', () => {
      let messages = projectNativeEvent(started(), delta(2, 'partial'));
      const view = render(<NativeToolCard tool={toolOf(messages)} />);
      messages = projectNativeEvent(messages, result(3));
      view.rerender(<NativeToolCard tool={toolOf(messages)} />);
      fireEvent.click(screen.getByRole('button', { expanded: false }));
      expect(screen.getByText('whole stdout')).toBeVisible();
      expect(screen.getByText('whole stderr')).toBeVisible();
      expect(screen.getByText('Exit code: 0')).toBeVisible();
      expect(view.container.textContent).not.toContain('partial');
    });

    it('stays open if the reader opened it', () => {
      let messages = projectNativeEvent(started(), delta(2, 'output'));
      const view = render(<NativeToolCard tool={toolOf(messages)} />);
      fireEvent.click(screen.getByRole('button', { expanded: false }));
      messages = projectNativeEvent(messages, result(3));
      view.rerender(<NativeToolCard tool={toolOf(messages)} />);
      expect(screen.getByRole('button', { expanded: true })).toBeVisible();
    });

    it('comes back the same from the journal after a reload', () => {
      const journal = [frame(1, {
        type: 'tool_call', toolCallId: 'call', name: 'run_command', arguments: { command: 'cargo build' },
      }), delta(2, 'partial'), result(3)];
      const reloaded = toolOf(projectNativeHistory(journal));
      expect(reloaded.status).toBe('done');
      render(<NativeToolCard tool={reloaded} />);
      fireEvent.click(screen.getByRole('button', { expanded: false }));
      expect(screen.getByText('whole stdout')).toBeVisible();
    });

    it('still shows what came when the result has no output, and when the app quit mid-command', () => {
      const interrupted = projectNativeHistory([
        frame(1, { type: 'tool_call', toolCallId: 'call', name: 'run_command', arguments: { command: 'cargo build' } }),
        delta(2, 'before the quit'),
      ]);
      run.active = false;
      const view = render(<NativeToolCard tool={toolOf(interrupted)} />);
      fireEvent.click(screen.getByRole('button', { expanded: false }));
      expect(screen.getByText('before the quit')).toBeVisible();
      view.unmount();

      const uncertain = projectNativeHistory([
        frame(1, { type: 'tool_call', toolCallId: 'call', name: 'run_command', arguments: { command: 'cargo build' } }),
        delta(2, 'before the failure'),
        frame(3, {
          type: 'tool_result', toolCallId: 'call', name: 'run_command', isError: true, outcome: 'unknown',
          content: { error: 'COMMAND_UNCERTAIN: lost' },
        }),
      ]);
      render(<NativeToolCard tool={toolOf(uncertain)} />);
      const row = screen.getAllByRole('button').find(button => button.getAttribute('aria-expanded') === 'false');
      if (row) fireEvent.click(row);
      expect(screen.getByText('before the failure')).toBeVisible();
    });

    it('reads a background process\'s output when its card is opened', async () => {
      bridge.send.mockResolvedValue({ data: 'listening', cursor: 9, bytes: 9, running: false, hasMore: false });
      render(<NativeToolCard sessionId="session" tool={{
        toolCallId: 'call', name: 'start_process', status: 'done',
        arguments: { command: 'serve' }, result: { processId: 'p1', running: true },
      }} />);
      expect(bridge.send).not.toHaveBeenCalled();
      fireEvent.click(screen.getByRole('button', { expanded: false }));
      expect(await screen.findByText('listening')).toBeVisible();
      expect(bridge.send).toHaveBeenCalledWith(MessageType.READ_NATIVE_PROCESS_OUTPUT, expect.objectContaining({
        sessionId: 'session', processId: 'p1', cursor: 0,
      }));
    });

    it('shows a result that is not a command\'s output as it was', () => {
      render(<NativeToolCard tool={{
        toolCallId: 'call', name: 'run_command', status: 'error', isError: true,
        arguments: { command: 'x' }, result: { error: 'refused' },
      }} />);
      expect(screen.getAllByText(/refused/).length).toBeGreaterThan(0);
    });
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

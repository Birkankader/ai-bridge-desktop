import { cleanup, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { NativeTurnInspectorDialog } from '../NativeTurnInspectorDialog';
import { MessageType, type NativeTurnList, type NativeTurnTrace } from '@/shared';
import type { SessionParent } from '@/shared';

const state = vi.hoisted(() => ({ send: vi.fn(), parent: null as SessionParent | null, settled: true }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: state.send }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({ currentSessionId: 's1', workingDirectory: '/workspace' }) }));
vi.mock('@/hooks/useSessionParent', () => ({ useSessionParentState: () => ({ parent: state.parent, settled: state.settled }) }));

const list: NativeTurnList = {
  turns: [
    { seq: 12, runId: 'run-2', timestamp: '2026-11-05T14:03:00Z', preview: 'fix the build' },
    { seq: 3, runId: 'run-1', timestamp: '2026-11-05T13:00:00Z', preview: 'hello' },
  ],
  turnsOmitted: 0,
};

const trace: NativeTurnTrace = {
  turn: {
    seq: 12, runId: 'run-2', startedAt: '2026-11-05T14:03:00Z', endedAt: '2026-11-05T14:03:09Z', endSeq: 25, status: 'completed', durationMs: 9000,
    totals: { requests: 2, retries: 1, promptTokens: 1500, cachedTokens: 900, cacheReported: true, completionTokens: 200, toolCalls: 2, toolErrors: 1, notStarted: 1, approvalWaitMs: 3000 },
  },
  steps: [
    {
      kind: 'request', seqs: [13, 14, 17], at: '2026-11-05T14:03:00Z', offsetMs: 100, durationMs: 2000, requestId: 'a', purpose: 'chat', model: 'glm-5.3-flash',
      protocol: 'openai_chat', messageCount: 4, contextJsonBytes: 2048, retries: [{ seq: 14, attempt: 1, status: 503, reason: 'http', delaySeconds: 2 }],
      firstTokenMs: 1400, frames: 5, usage: { promptTokens: 1000, cachedTokens: 900, completionTokens: 120 }, outcome: 'ok',
      answer: { seq: 17, textChars: 40, reasoningChars: 0, toolCalls: 2 }, error: null,
    },
    {
      kind: 'tool', seqs: [18, 19, 20, 21, 22], at: '2026-11-05T14:03:03Z', offsetMs: 3000, durationMs: 500, toolCallId: 't1', name: 'run_command', preview: 'cargo test',
      permission: { requestedSeq: 18, resolvedSeq: 19, waitMs: 3000, approved: true, cancelled: false }, outcome: 'error', isError: true, resultBytes: 120, error: 'exit code 101',
    },
    {
      kind: 'tool', seqs: [23], at: '2026-11-05T14:03:04Z', offsetMs: 4000, durationMs: null, toolCallId: 't2', name: 'write_file', preview: '',
      permission: null, outcome: 'not_started', isError: true, resultBytes: 80, error: 'Tool arguments were not valid JSON: {',
    },
    { kind: 'event', seqs: [24], at: '2026-11-05T14:03:05Z', offsetMs: 5000, durationMs: null, type: 'context_trimmed', label: '' },
  ],
  stepsOmitted: 0,
  truncated: false,
  bytesRead: 4096,
};

let current: NativeTurnTrace;
beforeEach(() => {
  state.parent = null;
  state.settled = true;
  current = trace;
  state.send.mockReset();
  state.send.mockImplementation((type: string, payload: Record<string, unknown>) => {
    if (type === MessageType.GET_NATIVE_TURNS) return Promise.resolve(list);
    if (type === MessageType.GET_NATIVE_TURN_TRACE) return Promise.resolve(current);
    if (type === MessageType.GET_NATIVE_TURN_RECORDS) return Promise.resolve({ records: (payload.seqs as number[]).map((seq) => ({ seq, event: { type: 'original' } })) });
    throw new Error(`Unexpected request ${type}`);
  });
});
afterEach(cleanup);

describe('the turn inspector', () => {
  it('opens on the newest turn and asks for its trace', async () => {
    render(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    expect(await screen.findByRole('list', { name: 'Steps of the turn' })).toBeVisible();
    expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TURNS, { sessionId: 's1', workingDir: '/workspace' });
    expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TURN_TRACE, { sessionId: 's1', workingDir: '/workspace', turnSeq: 12 });
    const picker = screen.getByRole('combobox') as HTMLSelectElement;
    expect(picker.value).toBe('12');
    expect(within(picker).getAllByRole('option')[0]).toHaveTextContent(/Turn 2 · .* · fix the build/);
    expect(within(picker).getAllByRole('option')[1]).toHaveTextContent(/Turn 1 · .* · hello/);
  });

  it('shows the totals and the steps in the order given', async () => {
    render(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    const rows = await screen.findAllByRole('listitem');
    expect(rows.map((row) => row.getAttribute('data-step-kind'))).toEqual(['request', 'tool', 'tool', 'event']);
    expect(screen.getByText('Completed')).toBeVisible();
    const summary = screen.getByText(/2 model requests \(1 retry\)/);
    expect(summary).toHaveTextContent('9 s');
    expect(summary).toHaveTextContent('1,500 in, 900 cached, 200 out');
    expect(summary).toHaveTextContent('2 tool calls');
    expect(summary).toHaveTextContent('1 error');
    expect(summary).toHaveTextContent('1 not run');
    expect(summary).toHaveTextContent('3 s waiting for approval');
    // The request: size, first token, the retry and its cause, tokens and what came back.
    expect(within(rows[0]).getByText('Model request · Reply · glm-5.3-flash')).toBeVisible();
    expect(within(rows[0]).getByText(/4 messages, 2 KB/)).toBeVisible();
    expect(within(rows[0]).getByText('first token after 1.4 s')).toBeVisible();
    expect(within(rows[0]).getByText(/1 retry: HTTP 503, waited 2 s/)).toBeVisible();
    expect(within(rows[0]).getByText('1,000 in (900 cached) · 120 out')).toBeVisible();
    expect(within(rows[0]).getByText('text: 40 characters · 2 tool calls')).toBeVisible();
    // The tool: its card text, the approval wait, its failure.
    expect(within(rows[1]).getByText('run_command')).toBeVisible();
    expect(within(rows[1]).getByText('cargo test')).toBeVisible();
    expect(within(rows[1]).getByText('waited 3 s for approval (approved)')).toBeVisible();
    expect(within(rows[1]).getByText('Failed: exit code 101')).toBeVisible();
    expect(within(rows[2]).getByText('Not run: Tool arguments were not valid JSON: {')).toBeVisible();
    expect(within(rows[3]).getByText('Long tool results were cut to fit')).toBeVisible();
  });

  it('fetches a step\'s original records once, by its seqs, and shows them unedited', async () => {
    const user = userEvent.setup();
    render(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    const rows = await screen.findAllByRole('listitem');
    const button = within(rows[0]).getByRole('button', { name: 'Original records' });
    expect(button).toHaveAttribute('aria-expanded', 'false');
    await user.click(button);
    expect(await within(rows[0]).findByText(/"type": "original"/)).toBeVisible();
    expect(button).toHaveAttribute('aria-expanded', 'true');
    expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TURN_RECORDS, { sessionId: 's1', workingDir: '/workspace', turnSeq: 12, seqs: [13, 14, 17] });
    await user.click(button);
    await user.click(button);
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.GET_NATIVE_TURN_RECORDS)).toHaveLength(1);
  });

  it("offers the turn's own first and last records from the summary", async () => {
    const user = userEvent.setup();
    render(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    await screen.findByRole('list', { name: 'Steps of the turn' });
    const [summaryButton] = screen.getAllByRole('button', { name: 'Original records' });
    await user.click(summaryButton);
    await waitFor(() => expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TURN_RECORDS, { sessionId: 's1', workingDir: '/workspace', turnSeq: 12, seqs: [12, 25] }));
  });

  it("forgets a row's fetched records when a refresh gives the row other records", async () => {
    const user = userEvent.setup();
    render(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    const before = (await screen.findAllByRole('listitem'))[0];
    await user.click(within(before).getByRole('button', { name: 'Original records' }));
    expect(await within(before).findByText(/"type": "original"/)).toBeVisible();
    // The turn is still running: the same request now has one more record.
    const [request, ...rest] = trace.steps;
    current = { ...trace, steps: [{ ...request, seqs: [13, 14, 17, 26] } as typeof request, ...rest] };
    await user.click(screen.getByRole('button', { name: 'Refresh' }));
    await waitFor(() => expect(state.send.mock.calls.filter(([type]) => type === MessageType.GET_NATIVE_TURN_TRACE)).toHaveLength(2));
    const after = (await screen.findAllByRole('listitem'))[0];
    const button = within(after).getByRole('button', { name: 'Original records' });
    expect(button).toHaveAttribute('aria-expanded', 'false');
    expect(within(after).queryByText(/"type": "original"/)).toBeNull();
    await user.click(button);
    await waitFor(() => expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TURN_RECORDS, { sessionId: 's1', workingDir: '/workspace', turnSeq: 12, seqs: [13, 14, 17, 26] }));
  });

  it('reads another turn when it is picked and again on Refresh', async () => {
    const user = userEvent.setup();
    render(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    await screen.findByRole('list', { name: 'Steps of the turn' });
    await user.selectOptions(screen.getByRole('combobox'), '3');
    await waitFor(() => expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TURN_TRACE, { sessionId: 's1', workingDir: '/workspace', turnSeq: 3 }));
    await user.click(screen.getByRole('button', { name: 'Refresh' }));
    await waitFor(() => expect(state.send.mock.calls.filter(([type]) => type === MessageType.GET_NATIVE_TURNS)).toHaveLength(2));
    // The turn that was picked stays picked.
    await waitFor(() => expect(state.send.mock.calls.filter(([type]) => type === MessageType.GET_NATIVE_TURN_TRACE).pop()?.[1]).toMatchObject({ turnSeq: 3 }));
  });

  it('says when steps are not listed or the turn was too large', async () => {
    current = { ...trace, stepsOmitted: 7, truncated: true };
    render(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    expect(await screen.findByText('7 more steps are not listed.')).toBeVisible();
    expect(screen.getByText('This turn is too large to read whole; the list stops early.')).toBeVisible();
  });

  it('says so when the chat has no turns, and when a request fails', async () => {
    state.send.mockImplementation((type: string) => type === MessageType.GET_NATIVE_TURNS ? Promise.resolve({ turns: [], turnsOmitted: 0 }) : Promise.reject(new Error('no')));
    const { unmount } = render(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    expect(await screen.findByText('This chat has no turns yet.')).toBeVisible();
    unmount();
    state.send.mockImplementation(() => Promise.reject(new Error('This turn was not found.')));
    render(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    expect(await screen.findByRole('alert')).toHaveTextContent('This turn was not found.');
  });

  it('names the owning task when the chat is a child', async () => {
    state.parent = { rootSessionId: 'root', rootRunId: 'run-r', taskId: 'task-1', childSessionId: 's1', childRunId: 'c', title: 'child', status: 'running' };
    render(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    await screen.findByRole('list', { name: 'Steps of the turn' });
    expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TURN_TRACE, {
      sessionId: 's1', workingDir: '/workspace', nativeTask: { rootSessionId: 'root', rootRunId: 'run-r', taskId: 'task-1' }, turnSeq: 12,
    });
  });

  it('asks nothing until it is known whether the chat is a child', async () => {
    state.settled = false;
    const { rerender } = render(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    expect(screen.getByText('Reading the turn…')).toBeVisible();
    expect(state.send).not.toHaveBeenCalled();
    state.settled = true;
    rerender(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    await screen.findByRole('list', { name: 'Steps of the turn' });
  });

  it('drops the previous turn while another one is read', async () => {
    const user = userEvent.setup();
    render(<NativeTurnInspectorDialog onClose={vi.fn()} />);
    await screen.findByRole('list', { name: 'Steps of the turn' });
    let finish: (value: NativeTurnTrace) => void = () => {};
    state.send.mockImplementation((type: string) => type === MessageType.GET_NATIVE_TURN_TRACE
      ? new Promise<NativeTurnTrace>((resolve) => { finish = resolve; })
      : Promise.resolve(list));
    await user.selectOptions(screen.getByRole('combobox'), '3');
    expect(screen.queryByRole('list', { name: 'Steps of the turn' })).toBeNull();
    finish(trace);
    await screen.findByRole('list', { name: 'Steps of the turn' });
  });
});

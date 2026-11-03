import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import toast from 'react-hot-toast';
import type { PendingAskUserQuestion } from '@/hooks/usePendingAskUserQuestion';
import { AskUserQuestionInputPanel } from '../index';

const stop = vi.hoisted(() => vi.fn());
const tools = vi.hoisted(() => ({ deny: vi.fn(), respond: vi.fn() }));
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => ({ tools }) }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ stop }) }));
vi.mock('react-hot-toast', () => ({ default: { error: vi.fn() } }));

const toolUse = {
  type: 'tool_use', id: 'c1', name: 'ask_user',
  input: { questions: [{ question: 'Which database?', header: 'Database', options: [{ label: 'Postgres', description: '' }, { label: 'SQLite', description: 'No server' }], multiSelect: false }] },
} as unknown as PendingAskUserQuestion['toolUse'];

describe('the question card for the built-in agent', () => {
  const native = { answer: vi.fn(async () => {}), decline: vi.fn(async () => {}) };
  const onDismiss = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('answers through the pending request and stays until it is gone', async () => {
    render(<AskUserQuestionInputPanel toolUse={toolUse} controlRequestId="r1" onDismiss={onDismiss} native={native} />);
    fireEvent.click(screen.getByText('SQLite'));
    const submit = screen.queryByRole('button', { name: /submit/i });
    if (submit) fireEvent.click(submit);
    await waitFor(() => expect(native.answer).toHaveBeenCalledWith({ 'Which database?': 'SQLite' }));
    expect(tools.respond).not.toHaveBeenCalled();
    expect(onDismiss).not.toHaveBeenCalled();
  });

  it('declines and stops on cancel, without the external agent path', () => {
    render(<AskUserQuestionInputPanel toolUse={toolUse} controlRequestId="r1" onDismiss={onDismiss} native={native} />);
    fireEvent.click(screen.getByRole('button', { name: /cancel/i }));
    expect(native.decline).toHaveBeenCalledTimes(1);
    expect(stop).toHaveBeenCalledTimes(1);
    expect(tools.deny).not.toHaveBeenCalled();
  });

  it('says why an answer did not arrive', () => {
    render(<AskUserQuestionInputPanel toolUse={toolUse} controlRequestId="r1" onDismiss={onDismiss} native={{ ...native, error: 'The request is stale' }} />);
    expect(toast.error).toHaveBeenCalledWith('The request is stale');
  });
});

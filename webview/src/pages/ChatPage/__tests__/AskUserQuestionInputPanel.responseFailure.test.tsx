/**
 * The answer to an AskUserQuestion prompt not reaching the backend.
 *
 * The panel is dismissed up front (that flow is unchanged), then restored through
 * `onRestore` once the failure is known, so the "try again" in the toast is true;
 * and the rejection must not escape as an unhandled one.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { AskUserQuestionInputPanel } from '../AskUserQuestionInputPanel';
import type { PendingAskUserQuestion } from '@/hooks/usePendingAskUserQuestion';

const mockDeny = vi.fn();
const mockRespond = vi.fn();
const mockStop = vi.fn();
const toastError = vi.hoisted(() => vi.fn());

vi.mock('react-hot-toast', () => ({ default: { error: toastError } }));
vi.mock('@/contexts/ApiContext', () => ({
  useApi: () => ({ tools: { deny: mockDeny, respond: mockRespond } }),
}));
vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({ stop: mockStop }),
}));

const toolUse = {
  id: 'tool-ask-1',
  name: 'AskUserQuestion',
  input: {
    questions: [
      {
        question: 'Which database should we use?',
        header: 'Database',
        multiSelect: false,
        options: [
          { label: 'PostgreSQL', description: 'Relational, battle-tested' },
          { label: 'SQLite', description: 'Zero-config, embedded' },
        ],
      },
    ],
  },
} as PendingAskUserQuestion['toolUse'];

const FAILURE_TEXT = 'Your response could not be sent. The request is still waiting; try again.';

function renderPanel(controlRequestId?: string) {
  const onDismiss = vi.fn();
  const onRestore = vi.fn();
  render(
    <AskUserQuestionInputPanel
      toolUse={toolUse}
      controlRequestId={controlRequestId}
      onDismiss={onDismiss}
      onRestore={onRestore}
    />,
  );
  return { onDismiss, onRestore };
}

beforeEach(() => {
  toastError.mockReset();
  mockStop.mockReset();
  mockDeny.mockReset().mockResolvedValue({ status: 'resolved' });
  mockRespond.mockReset().mockResolvedValue(undefined);
  vi.spyOn(console, 'error').mockImplementation(() => {});
});

describe('AskUserQuestionInputPanel when the response cannot be sent', () => {
  it('shows the failure toast when the denial is rejected (Esc to cancel)', async () => {
    mockDeny.mockRejectedValue(new Error('Bridge disconnected'));
    const { onDismiss, onRestore } = renderPanel('ctrl-ask-1');

    fireEvent.click(screen.getByRole('button', { name: 'Esc to cancel' }));

    await waitFor(() => expect(toastError).toHaveBeenCalledWith(FAILURE_TEXT));
    // The dismiss/stop order is deliberately unchanged.
    expect(mockStop).toHaveBeenCalled();
    expect(onDismiss).toHaveBeenCalled();
    // The toast says "try again", so the question comes back after the failure.
    expect(onRestore).toHaveBeenCalledOnce();
    expect(onDismiss.mock.invocationCallOrder[0]).toBeLessThan(onRestore.mock.invocationCallOrder[0]);
  });

  it('shows the failure toast and restores the question when the control response is rejected', async () => {
    mockRespond.mockRejectedValue(new Error('Bridge disconnected'));
    const { onDismiss, onRestore } = renderPanel('ctrl-ask-1');

    fireEvent.click(screen.getByText('PostgreSQL'));
    fireEvent.click(screen.getByRole('button', { name: 'Submit answers' }));

    await waitFor(() => expect(toastError).toHaveBeenCalledWith(FAILURE_TEXT));
    expect(mockRespond).toHaveBeenCalledWith('tool-ask-1', expect.any(String), expect.objectContaining({ controlRequestId: 'ctrl-ask-1' }));
    expect(onDismiss).toHaveBeenCalled();
    expect(onRestore).toHaveBeenCalledOnce();
    expect(onDismiss.mock.invocationCallOrder[0]).toBeLessThan(onRestore.mock.invocationCallOrder[0]);
  });

  it('shows the failure toast and restores the question when the fallback tool_result response is rejected', async () => {
    mockRespond.mockRejectedValue(new Error('Bridge disconnected'));
    const { onRestore } = renderPanel(undefined);

    fireEvent.click(screen.getByText('PostgreSQL'));
    fireEvent.click(screen.getByRole('button', { name: 'Submit answers' }));

    await waitFor(() => expect(toastError).toHaveBeenCalledWith(FAILURE_TEXT));
    expect(onRestore).toHaveBeenCalledOnce();
  });

  it('shows no toast and keeps the question dismissed when the response goes through', async () => {
    const { onRestore } = renderPanel('ctrl-ask-1');

    fireEvent.click(screen.getByText('PostgreSQL'));
    fireEvent.click(screen.getByRole('button', { name: 'Submit answers' }));

    await waitFor(() => expect(mockRespond).toHaveBeenCalled());
    expect(toastError).not.toHaveBeenCalled();
    expect(onRestore).not.toHaveBeenCalled();
  });
});

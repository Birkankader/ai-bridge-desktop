import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send, subscribe: () => () => {} }) }));
const toasts = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toasts }));

import { WorklogDrafts, type WorklogDraft } from '../WorklogDrafts';

const drafts: WorklogDraft[] = [
  { id: 'd1', key: 'PRJ-1', timeSpent: '2h', date: '2026-11-05', comment: 'Review' },
  { id: 'd2', key: 'PRJ-2', timeSpent: '1h 30m', date: '2026-11-06' },
];

beforeEach(() => { send.mockReset(); toasts.error.mockReset(); toasts.success.mockReset(); });
afterEach(cleanup);

describe('worklogs a chat proposed', () => {
  it('draws nothing while nothing waits', async () => {
    send.mockResolvedValue({ worklogs: [] });
    const { container } = render(<WorklogDrafts />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    await waitFor(() => expect(send).toHaveBeenCalled());
    expect(container.textContent).toBe('');
  });

  it('adds one to Jira only on its button, and discards another without sending it', async () => {
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.GET_JIRA_WORKLOG_DRAFTS) return { worklogs: drafts };
      if (type === MessageType.CREATE_JIRA_WORKLOG) return { status: 'ok', worklog: { id: '10' }, worklogs: drafts.filter(draft => draft.id !== payload?.id) };
      if (type === MessageType.DELETE_JIRA_WORKLOG_DRAFT) return { status: 'ok', worklogs: [] };
      throw new Error(`unexpected ${type}`);
    });
    render(<WorklogDrafts />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    expect(await screen.findByRole('region', { name: 'Worklogs waiting for you' })).toBeTruthy();
    expect(send.mock.calls.map(call => call[0])).toEqual([MessageType.GET_JIRA_WORKLOG_DRAFTS]);

    fireEvent.click(screen.getAllByRole('button', { name: 'Add to Jira' })[0]);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_JIRA_WORKLOG, { id: 'd1' }));
    await waitFor(() => expect(toasts.success).toHaveBeenCalledWith('2h logged on PRJ-1'));
    await waitFor(() => expect(screen.queryByText('PRJ-1')).toBeNull());

    fireEvent.click(screen.getByRole('button', { name: 'Discard' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.DELETE_JIRA_WORKLOG_DRAFT, { id: 'd2' }));
    await waitFor(() => expect(screen.queryByRole('region')).toBeNull());
    expect(send.mock.calls.filter(call => call[0] === MessageType.CREATE_JIRA_WORKLOG)).toHaveLength(1);
  });

  it('keeps a worklog waiting when Jira refuses it', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_JIRA_WORKLOG_DRAFTS) return { worklogs: drafts.slice(0, 1) };
      throw new Error('Jira answered 400: timeSpent: Invalid time duration entered');
    });
    render(<WorklogDrafts />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    fireEvent.click(await screen.findByRole('button', { name: 'Add to Jira' }));
    await waitFor(() => expect(toasts.error).toHaveBeenCalledWith('Jira answered 400: timeSpent: Invalid time duration entered'));
    expect(screen.getByText('PRJ-1')).toBeTruthy();
  });
});

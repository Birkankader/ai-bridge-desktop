import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MessageType, type JiraWorklog } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send, subscribe: () => () => {} }) }));
const toasts = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toasts }));

import { IssueWorklogs, isTimeSpent, today } from '../IssueWorklogs';

const older: JiraWorklog = { id: '10', author: { name: 'jdoe', displayName: 'Jane Doe' }, timeSpent: '2h', started: '2026-11-03T09:00:00.000+0300', comment: 'Review' };
const newer: JiraWorklog = { id: '11', author: { name: 'ali', displayName: 'Ali Veli' }, timeSpent: '30m', started: '2026-11-10T12:00:00.000+0000' };

beforeEach(() => { send.mockReset(); toasts.error.mockReset(); toasts.success.mockReset(); });
afterEach(cleanup);

describe('the time spent a worklog takes', () => {
  it('is Jira duration text in whole numbers', () => {
    for (const ok of ['2h', ' 1h  30m ', '45m', '1d', '1w 2d 3h 4m']) expect(isTimeSpent(ok), ok).toBe(true);
    for (const bad of ['', '2', 'h', '0h', '1.5h', '1,5h', '2 saat', '1h 2m 3d 4w 5h', '12345h']) expect(isTimeSpent(bad), bad).toBe(false);
  });

  it('is logged on today in the local calendar unless changed', () => {
    expect(today(new Date(2026, 0, 5, 23, 59))).toBe('2026-01-05');
  });
});

describe('the work log of an issue', () => {
  it('lists the worklogs newest first with the time tracking', async () => {
    send.mockResolvedValue({ worklogs: { startAt: 0, maxResults: 20, total: 2, worklogs: [older, newer] } });
    render(<IssueWorklogs issueKey="PRJ-1" timetracking={{ timeSpent: '2h 30m', remainingEstimate: '1h' }} />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    await waitFor(() => expect(document.querySelectorAll('[data-worklog]')).toHaveLength(2));
    expect(send).toHaveBeenCalledWith(MessageType.GET_JIRA_WORKLOGS, { key: 'PRJ-1' });
    expect([...document.querySelectorAll('[data-worklog]')].map(row => row.getAttribute('data-worklog'))).toEqual(['11', '10']);
    expect(screen.getByText('Logged 2h 30m · Remaining 1h')).toBeTruthy();
    expect(screen.getByText('Review')).toBeTruthy();
  });

  it('sends nothing until Add to Jira, then sends what was typed and reads Jira again', async () => {
    let logs: JiraWorklog[] = [];
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_JIRA_WORKLOGS) return { worklogs: { total: logs.length, worklogs: logs } };
      if (type === MessageType.CREATE_JIRA_WORKLOG) {
        logs = [{ id: '12', author: { displayName: 'Jane Doe' }, timeSpent: '1h 30m', started: '2026-11-16T12:00:00.000+0000', comment: 'Pairing' }];
        return { status: 'ok', worklog: logs[0], worklogs: [] };
      }
      throw new Error(`unexpected ${type}`);
    });
    render(<IssueWorklogs issueKey="PRJ-1" />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    expect(await screen.findByText('No work logged on this issue yet.')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Log work' }));
    const form = screen.getByRole('form', { name: 'Log work on PRJ-1' });
    const add = within(form).getByRole('button', { name: 'Add to Jira' }) as HTMLButtonElement;
    expect(add.disabled).toBe(true);

    const spent = within(form).getByLabelText('Time spent');
    fireEvent.change(spent, { target: { value: '1,5 saat' } });
    expect(within(form).getByText(/Write it the way Jira does/)).toBeTruthy();
    expect(add.disabled).toBe(true);

    fireEvent.change(spent, { target: { value: ' 1h  30m ' } });
    fireEvent.change(within(form).getByLabelText('Date'), { target: { value: '2026-11-16' } });
    fireEvent.change(within(form).getByLabelText('Work description'), { target: { value: '  Pairing ' } });
    expect(send.mock.calls.filter(call => call[0] === MessageType.CREATE_JIRA_WORKLOG)).toHaveLength(0);
    fireEvent.click(add);

    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_JIRA_WORKLOG, { key: 'PRJ-1', timeSpent: '1h 30m', date: '2026-11-16', comment: 'Pairing' }));
    await waitFor(() => expect(toasts.success).toHaveBeenCalledWith('1h 30m logged on PRJ-1'));
    await waitFor(() => expect(document.querySelector('[data-worklog="12"]')).not.toBeNull());
    expect(screen.queryByRole('form')).toBeNull();
    expect(send.mock.calls.filter(call => call[0] === MessageType.GET_JIRA_WORKLOGS).length).toBeGreaterThanOrEqual(2);
  });

  it('keeps what was typed when Jira refuses it, with Jira\'s words', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_JIRA_WORKLOGS) return { worklogs: { total: 0, worklogs: [] } };
      throw new Error('Jira answered 400: You do not have the permission to log work on this issue.');
    });
    render(<IssueWorklogs issueKey="PRJ-1" />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    fireEvent.click(await screen.findByRole('button', { name: 'Log work' }));
    const form = screen.getByRole('form', { name: 'Log work on PRJ-1' });
    fireEvent.change(within(form).getByLabelText('Time spent'), { target: { value: '2h' } });
    fireEvent.click(within(form).getByRole('button', { name: 'Add to Jira' }));
    expect((await within(form).findByRole('alert')).textContent).toContain('permission to log work');
    expect((within(form).getByLabelText('Time spent') as HTMLInputElement).value).toBe('2h');
    expect(toasts.success).not.toHaveBeenCalled();
  });
});

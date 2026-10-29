import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { RetainedTasksDialog } from '../RetainedTasksDialog';
import { MessageType } from '@/shared';
import { i18n } from '@/i18n';

const state = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: state.send }) }));
vi.mock('react-hot-toast', () => ({ default: { success: vi.fn(), error: vi.fn() } }));

const label = (key: string, values?: Record<string, unknown>) => i18n.t(`retention.${key}`, { ns: 'settings', ...values });
const page = {
  totalBytes: 3000,
  packages: [
    { worktreeId: 'id-1', sourceCwd: '/work/project-a', taskId: 'id-1', childSessionId: 'c1', preparedAt: '2026-10-28T10:00:00Z', bytes: 2000, savedChanges: true, state: 'ready', error: null },
    { worktreeId: 'id-2', sourceCwd: '/work/project-b', taskId: 'id-2', childSessionId: 'c2', preparedAt: null, bytes: 1000, savedChanges: false, state: 'invalid', error: 'Worktree ownership record is missing or unreadable' },
  ],
};
const empty = { totalBytes: 0, packages: [] };

beforeEach(() => {
  state.send.mockReset();
  let lists = 0;
  state.send.mockImplementation((type: string) => {
    if (type === MessageType.GET_NATIVE_RETENTION) {
      lists += 1;
      return Promise.resolve(lists === 1 ? page : empty);
    }
    return Promise.resolve({ status: 'ok' });
  });
});
afterEach(cleanup);

describe('retained task files', () => {
  it('lists packages, selects one and deletes it only after the destructive confirmation', async () => {
    const user = userEvent.setup();
    render(<RetainedTasksDialog onClose={vi.fn()} />);
    expect(await screen.findByText('/work/project-a')).toBeVisible();
    expect(screen.getByText('/work/project-b')).toBeVisible();
    expect(screen.getByText(new RegExp(label('state.invalid')))).toBeVisible();
    expect(screen.getByText(new RegExp(label('row', { size: '2.0 KB', date: '' }).replace(' · ', '.*')))).toBeVisible();

    await user.click(screen.getAllByRole('checkbox')[0]);
    expect(screen.getByText(label('selected', { count: 1, size: '2.0 KB' }))).toBeVisible();
    await user.click(screen.getByRole('button', { name: label('delete') }));
    expect(await screen.findByRole('button', { name: label('confirm') })).toBeVisible();
    expect(state.send).not.toHaveBeenCalledWith(MessageType.DELETE_NATIVE_RETENTION, expect.anything());
    await user.click(screen.getByRole('button', { name: label('confirm') }));
    await waitFor(() => expect(state.send).toHaveBeenCalledWith(MessageType.DELETE_NATIVE_RETENTION, { worktreeId: 'id-1' }));
    expect(state.send).not.toHaveBeenCalledWith(MessageType.DELETE_NATIVE_RETENTION, { worktreeId: 'id-2' });
    expect(await screen.findByText(label('empty'))).toBeVisible();
    expect(screen.getByText(label('deleted', { count: 1 }))).toBeVisible();
  });

  it('keeps the list and reports a package that could not be deleted', async () => {
    const user = userEvent.setup();
    state.send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_RETENTION) return Promise.resolve(page);
      return Promise.reject(new Error('Retained task is still running'));
    });
    render(<RetainedTasksDialog onClose={vi.fn()} />);
    await user.click((await screen.findAllByRole('checkbox'))[0]);
    await user.click(screen.getByRole('button', { name: label('delete') }));
    await user.click(await screen.findByRole('button', { name: label('confirm') }));
    expect(await screen.findByText(label('deleteFailed', { count: 1 }))).toBeVisible();
    expect(screen.getByText('/work/project-a')).toBeVisible();
  });
});

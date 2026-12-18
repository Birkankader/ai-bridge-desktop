import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { MessageType, ScheduledMessageKind, ScheduledRepeatFrequency } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const context = vi.hoisted(() => ({ workingDirectory: '' }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => context }));
const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send, subscribe: () => () => {} }) }));
vi.mock('@/hooks/useProjectsList', () => ({
  useProjectsList: () => ({ projects: [{ name: 'app', path: 'D:/code/app', sessionCount: 1, lastModified: '', createdAt: '' }], projectMeta: [], isLoading: false }),
  displayNameOf: (project: { name: string }) => project.name,
}));

import { ScheduledTasksPage, tasksOf, type ScheduledTask } from '../ScheduledTasksPage';

const task = (patch: Partial<ScheduledTask>): ScheduledTask => ({
  id: 't1', sessionId: 's1', sendAt: '2026-11-12T06:00:00.000Z', message: 'Look at my pull requests', kind: ScheduledMessageKind.USER_SCHEDULED,
  createdAt: '2026-11-11T00:00:00.000Z', workingDir: 'D:/code/app', inputMode: 'plan',
  repeat: { frequency: ScheduledRepeatFrequency.WEEKDAYS, time: '09:00', timeZone: 'Europe/Istanbul' },
  ...patch,
});

function Where() {
  const location = useLocation();
  return <p data-testid="where">{location.pathname + location.search}</p>;
}

function renderPage() {
  const Query = makeQueryWrapper(createTestQueryClient());
  return render(<MemoryRouter initialEntries={['/scheduled']}><Query><Where /><ScheduledTasksPage /></Query></MemoryRouter>);
}

beforeEach(() => { context.workingDirectory = ''; send.mockReset(); });
afterEach(cleanup);

describe('scheduled tasks', () => {
  it('lists what the user scheduled across chats, named tasks first, and leaves the rest out', () => {
    const all = {
      s1: [task({ id: 'a', sendAt: '2026-11-13T00:00:00.000Z' }), task({ id: 'auto', kind: ScheduledMessageKind.AUTO_RESUME })],
      s2: [task({ id: 'b', sessionId: 's2', title: 'PR comments', sendAt: '2026-11-14T00:00:00.000Z' })],
    };
    expect(tasksOf(all).map(each => each.id)).toEqual(['b', 'a']);
    expect(tasksOf(undefined)).toEqual([]);
  });

  it('creates a task in a chat of its own, read only unless the user says otherwise', async () => {
    let schedules: Record<string, ScheduledTask[]> = {};
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.GET_ALL_SCHEDULED_MESSAGES) return { schedules };
      if (type === MessageType.OPEN_CHAT_WITHOUT_FOLDER) return { path: 'C:/Users/me/AI Bridge Chats' };
      if (type === MessageType.SCHEDULE_MESSAGE) {
        const made = task({ id: 'new', sessionId: payload?.sessionId as string, title: payload?.title as string, message: payload?.message as string, workingDir: payload?.workingDir as string });
        schedules = { [made.sessionId]: [made] };
        return { scheduledMessage: made };
      }
      throw new Error(`unexpected ${type}`);
    });
    renderPage();
    expect(await screen.findByText('No scheduled tasks yet.')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'New task' }));
    const create = screen.getByRole('button', { name: 'Create task' });
    expect(create).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Pull request comments' }));
    expect(screen.getByLabelText('Name')).toHaveValue('Pull request comments');
    expect((screen.getByLabelText('What to do') as HTMLTextAreaElement).value).toContain('Bitbucket');
    fireEvent.click(create);
    await waitFor(() => expect(send.mock.calls.some(call => call[0] === MessageType.SCHEDULE_MESSAGE)).toBe(true));
    const payload = send.mock.calls.find(call => call[0] === MessageType.SCHEDULE_MESSAGE)![1];
    expect(payload).toMatchObject({
      title: 'Pull request comments',
      kind: ScheduledMessageKind.USER_SCHEDULED,
      inputMode: 'plan',
      // No project was picked: the task runs where chats without a folder live.
      workingDir: 'C:/Users/me/AI Bridge Chats',
      repeat: { frequency: ScheduledRepeatFrequency.WEEKDAYS, time: '09:00' },
    });
    expect(payload.sessionId).toMatch(/^[0-9a-f-]{36}$/);
    expect(await screen.findByRole('heading', { name: 'Pull request comments' })).toBeTruthy();
  });

  it('with no task yet, offers New task and an example inside the empty state, and the example fills the form', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_ALL_SCHEDULED_MESSAGES) return { schedules: {} };
      throw new Error(`unexpected ${type}`);
    });
    renderPage();
    expect(await screen.findByText('No scheduled tasks yet.')).toBeTruthy();
    // One New task, the one in the empty state: none above it in the page's own row.
    expect(screen.getAllByRole('button', { name: 'New task' })).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: 'Start from this example' }));
    expect(screen.queryByText('No scheduled tasks yet.')).toBeNull();
    expect(screen.getByLabelText('Name')).toHaveValue("Yesterday's changes");
    expect((screen.getByLabelText('What to do') as HTMLTextAreaElement).value).toContain('commits');
    expect(screen.getByRole('button', { name: 'Create task' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Pull request comments' }));
    expect(screen.getByRole('button', { name: 'Create task' })).toBeEnabled();
  });

  it('suggests the active project for a commit summary and cancels without scheduling', async () => {
    context.workingDirectory = 'D:/code/app';
    send.mockResolvedValue({ schedules: {} });
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'Start from this example' }));
    expect(screen.getByRole('combobox', { name: 'Runs in' })).toHaveTextContent('D:/code/app');
    expect(screen.getByRole('button', { name: 'Create task' })).toBeEnabled();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(send.mock.calls.some(call => call[0] === MessageType.SCHEDULE_MESSAGE)).toBe(false);
  });

  it('edits a task in place: the same chat, a new name, prompt, time and mode, and never its folder', async () => {
    let row = task({ title: 'PR comments' });
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.GET_ALL_SCHEDULED_MESSAGES) return { schedules: { s1: [row] } };
      if (type === MessageType.UPDATE_SCHEDULED_MESSAGE) {
        row = { ...row, title: (payload?.title as string | null) ?? undefined, message: payload?.message as string };
        return {};
      }
      throw new Error(`unexpected ${type}`);
    });
    renderPage();
    await screen.findByRole('heading', { name: 'PR comments' });
    fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
    const form = screen.getByRole('form', { name: 'Edit PR comments' });
    // The form opens with what the task has; there are no examples to overwrite it with.
    expect(screen.getByLabelText('Name')).toHaveValue('PR comments');
    expect(screen.getByLabelText('What to do')).toHaveValue('Look at my pull requests');
    expect(screen.getByLabelText('At')).toHaveValue('09:00');
    expect(screen.queryByText('Start from an example:')).toBeNull();
    // The folder is where the chat lives: shown, not offered for a change.
    expect(form.textContent).toContain('D:/code/app');
    expect(screen.queryByRole('button', { name: 'Runs in' })).toBeNull();

    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Morning review' } });
    fireEvent.change(screen.getByLabelText('What to do'), { target: { value: 'Look at my review queue' } });
    fireEvent.change(screen.getByLabelText('At'), { target: { value: '10:30' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_SCHEDULED_MESSAGE, {
      sessionId: 's1', id: 't1', title: 'Morning review', message: 'Look at my review queue', inputMode: 'plan',
      repeat: { frequency: ScheduledRepeatFrequency.WEEKDAYS, time: '10:30', timeZone: 'Europe/Istanbul' },
    }));
    expect(await screen.findByRole('heading', { name: 'Morning review' })).toBeTruthy();
    expect(send.mock.calls.some(call => call[0] === MessageType.SCHEDULE_MESSAGE)).toBe(false);

    // An emptied name takes the name away; Cancel changes nothing.
    fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: '  ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(send.mock.calls.filter(call => call[0] === MessageType.UPDATE_SCHEDULED_MESSAGE)).toHaveLength(2));
    expect(send.mock.calls.filter(call => call[0] === MessageType.UPDATE_SCHEDULED_MESSAGE)[1][1]).toMatchObject({ title: null });
    fireEvent.click(await screen.findByRole('button', { name: 'Edit' }));
    fireEvent.change(screen.getByLabelText('What to do'), { target: { value: 'thrown away' } });
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(send.mock.calls.filter(call => call[0] === MessageType.UPDATE_SCHEDULED_MESSAGE)).toHaveLength(2);
  });

  it('offers no edit for a message scheduled once', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_ALL_SCHEDULED_MESSAGES) return { schedules: { s1: [task({ repeat: undefined, message: 'continue' })] } };
      throw new Error(`unexpected ${type}`);
    });
    renderPage();
    await screen.findByRole('heading', { name: 'continue' });
    expect(screen.queryByRole('button', { name: 'Edit' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Pause' })).toBeNull();
  });

  it('pauses, runs and deletes a task, and opens its chat once it has run', async () => {
    const rows = [task({ title: 'PR comments', lastRunAt: '2026-11-11T06:00:00.000Z', lastStatus: 'sent' as ScheduledTask['lastStatus'] })];
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_ALL_SCHEDULED_MESSAGES) return { schedules: { s1: rows } };
      return {};
    });
    renderPage();
    await screen.findByRole('heading', { name: 'PR comments' });
    fireEvent.click(screen.getByRole('button', { name: 'Pause' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_SCHEDULED_MESSAGE, { sessionId: 's1', id: 't1', paused: true }, undefined));
    fireEvent.click(screen.getByRole('button', { name: 'Run now' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.RUN_SCHEDULED_MESSAGE, { sessionId: 's1', id: 't1' }, { timeout: 120_000 }));
    // Delete asks first, and Cancel keeps the task.
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    let dialog = await screen.findByRole('dialog', { name: 'Delete the task PR comments?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(send.mock.calls.some(call => call[0] === MessageType.CANCEL_SCHEDULED_MESSAGE)).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    dialog = await screen.findByRole('dialog', { name: 'Delete the task PR comments?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CANCEL_SCHEDULED_MESSAGE, { sessionId: 's1', id: 't1' }, undefined));
    fireEvent.click(screen.getByRole('button', { name: 'Open its chat' }));
    expect(screen.getByTestId('where').textContent).toBe(`/sessions/s1?workingDir=${encodeURIComponent('D:/code/app')}`);
  });
});

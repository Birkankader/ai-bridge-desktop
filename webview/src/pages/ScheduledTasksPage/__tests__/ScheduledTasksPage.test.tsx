import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { notifyManager, type QueryClient } from '@tanstack/react-query';
import { i18n } from '@/i18n';
import { MessageType, ScheduledMessageKind, ScheduledRepeatFrequency } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const context = vi.hoisted(() => ({ workingDirectory: '' }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => context }));
const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send, subscribe: () => () => {} }) }));
const { openPanelIn } = vi.hoisted(() => ({ openPanelIn: vi.fn() }));
vi.mock('@/contexts/ScheduledMessagesContext', () => ({ useScheduledMessagesOrNull: () => ({ openPanelIn }) }));
const { projects } = vi.hoisted(() => ({ projects: { list: ['app', 'site'] } }));
vi.mock('@/hooks/useProjectsList', () => ({
  useProjectsList: () => ({
    projects: projects.list.map(name => ({ name, path: `D:/code/${name}`, sessionCount: 1, lastModified: '', createdAt: '' })), projectMeta: [], isLoading: false,
  }),
  displayNameOf: (project: { name: string }) => project.name,
}));

import { chooseValue } from '@/components/Select/__tests__/choose';
import { resetTaskDrafts, ScheduledTasksPage, tasksOf, type ScheduledTask } from '../ScheduledTasksPage';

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

/** One for a test, as the app has one: a page opened again starts with the list it remembers. */
let client: QueryClient;
function renderPage() {
  const Query = makeQueryWrapper(client);
  return render(<MemoryRouter initialEntries={['/scheduled']}><Query><Where /><ScheduledTasksPage /></Query></MemoryRouter>);
}

beforeEach(() => {
  context.workingDirectory = '';
  send.mockReset();
  openPanelIn.mockReset();
  resetTaskDrafts();
  client = createTestQueryClient();
});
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
        // As the core does: what is not named stays.
        row = { ...row, title: (payload?.title as string | null) ?? undefined, message: (payload?.message as string | undefined) ?? row.message };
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
      // The mode was not touched, so it is not sent.
      sessionId: 's1', id: 't1', title: 'Morning review', message: 'Look at my review queue',
      repeat: { frequency: ScheduledRepeatFrequency.WEEKDAYS, time: '10:30', timeZone: 'Europe/Istanbul' },
    }));
    expect(await screen.findByRole('heading', { name: 'Morning review' })).toBeTruthy();
    expect(send.mock.calls.some(call => call[0] === MessageType.SCHEDULE_MESSAGE)).toBe(false);

    // An emptied name takes the name away; Cancel changes nothing.
    fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: '  ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(send.mock.calls.filter(call => call[0] === MessageType.UPDATE_SCHEDULED_MESSAGE)).toHaveLength(2));
    expect(send.mock.calls.filter(call => call[0] === MessageType.UPDATE_SCHEDULED_MESSAGE)[1][1]).toEqual({ sessionId: 's1', id: 't1', title: null });
    fireEvent.click(await screen.findByRole('button', { name: 'Edit' }));
    fireEvent.change(screen.getByLabelText('What to do'), { target: { value: 'thrown away' } });
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(send.mock.calls.filter(call => call[0] === MessageType.UPDATE_SCHEDULED_MESSAGE)).toHaveLength(2);
  });

  it('has an unfinished form open again when the page is left and opened again, until it is saved or cancelled', async () => {
    let row = task({ title: 'PR comments' });
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.GET_ALL_SCHEDULED_MESSAGES) return { schedules: { s1: [row] } };
      if (type === MessageType.UPDATE_SCHEDULED_MESSAGE) { row = { ...row, message: payload?.message as string }; return {}; }
      throw new Error(`unexpected ${type}`);
    });
    const leaveAndReturn = async () => {
      cleanup();
      renderPage();
      await waitFor(() => expect(screen.queryByRole('heading', { name: 'PR comments' }) ?? screen.queryByRole('form', { name: 'Edit PR comments' })).toBeTruthy());
    };
    renderPage();
    await screen.findByRole('heading', { name: 'PR comments' });
    fireEvent.click(screen.getByRole('button', { name: 'New task' }));
    // A form with nothing in it is not kept.
    await leaveAndReturn();
    expect(screen.queryByRole('form')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'New task' }));
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Morning' } });
    fireEvent.change(screen.getByLabelText('What to do'), { target: { value: 'Read the build log' } });
    fireEvent.change(screen.getByLabelText('At'), { target: { value: '07:45' } });
    await leaveAndReturn();
    const form = screen.getByRole('form', { name: 'New task' });
    expect(within(form).getByLabelText('Name')).toHaveValue('Morning');
    expect(within(form).getByLabelText('What to do')).toHaveValue('Read the build log');
    expect(within(form).getByLabelText('At')).toHaveValue('07:45');
    fireEvent.click(within(form).getByRole('button', { name: 'Cancel' }));
    await leaveAndReturn();
    expect(screen.queryByRole('form')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
    fireEvent.change(screen.getByLabelText('What to do'), { target: { value: 'Look at my review queue' } });
    await leaveAndReturn();
    expect(screen.getByRole('form', { name: 'Edit PR comments' })).toBeInTheDocument();
    expect(screen.getByLabelText('What to do')).toHaveValue('Look at my review queue');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await screen.findByRole('heading', { name: 'PR comments' });
    expect(row.message).toBe('Look at my review queue');
    await leaveAndReturn();
    expect(screen.queryByRole('form')).toBeNull();
  });

  it('saves of a kept edit only what was changed in it, not what its chat changed meanwhile', async () => {
    let row = task({ title: 'PR comments' });
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_ALL_SCHEDULED_MESSAGES) return { schedules: { s1: [row] } };
      if (type === MessageType.UPDATE_SCHEDULED_MESSAGE) return {};
      throw new Error(`unexpected ${type}`);
    });
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'Edit' }));
    fireEvent.change(screen.getByLabelText('What to do'), { target: { value: 'Look at my review queue' } });
    cleanup();
    row = { ...row, inputMode: 'ask_before_edit', repeat: { frequency: ScheduledRepeatFrequency.WEEKDAYS, time: '07:30', timeZone: 'Europe/Istanbul' } };
    renderPage();
    await screen.findByRole('form', { name: 'Edit PR comments' });
    expect(screen.getByLabelText('What to do')).toHaveValue('Look at my review queue');
    // Drawn from the list the page remembers at first, then as the task is now.
    await waitFor(() => expect(screen.getByLabelText('At')).toHaveValue('07:30'));
    // Of the schedule too only what was changed here: how often, not when.
    chooseValue(screen.getByRole('combobox', { name: 'Repeats' }), 'daily');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_SCHEDULED_MESSAGE, {
      sessionId: 's1', id: 't1', message: 'Look at my review queue',
      repeat: { frequency: ScheduledRepeatFrequency.DAILY, time: '07:30', timeZone: 'Europe/Istanbul' },
    }));
  });

  it('never saves a mode the user did not see: one lowered in its chat is not put back', async () => {
    let row = task({ title: 'PR comments', inputMode: 'bypass' });
    send.mockImplementation(async () => ({ schedules: { s1: [row] } }));
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'Edit' }));
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Morning review' } });
    cleanup();
    row = { ...row, inputMode: 'auto_edit' };
    renderPage();
    const mode = await screen.findByRole('combobox', { name: 'May it change things?' });
    await waitFor(() => expect(mode).toHaveTextContent('Read only'));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_SCHEDULED_MESSAGE, { sessionId: 's1', id: 't1', title: 'Morning review', inputMode: 'plan' }));
  });

  it('forgets a form that was saved, also when the list comes back before the form is gone', async () => {
    // The order of a browser: the notice of the new list, posted first, is drawn before the form goes.
    const { setImmediate } = globalThis as unknown as { setImmediate: (run: () => void) => void };
    notifyManager.setScheduler(notice => { setImmediate(notice); });
    try {
      let schedules: Record<string, ScheduledTask[]> = {};
      send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
        await new Promise(resolve => setTimeout(resolve, 3));
        // No event is being handled when the core answers; jsdom keeps the last one here.
        Object.defineProperty(window, 'event', { value: undefined, configurable: true, writable: true });
        if (type === MessageType.SCHEDULE_MESSAGE) schedules = { s1: [task({ title: payload?.title as string })] };
        return type === MessageType.OPEN_CHAT_WITHOUT_FOLDER ? { path: 'C:/Users/me/AI Bridge Chats' } : { schedules };
      });
      renderPage();
      fireEvent.click(await screen.findByRole('button', { name: 'New task' }));
      fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Morning' } });
      fireEvent.change(screen.getByLabelText('What to do'), { target: { value: 'Read the build log' } });
      fireEvent.click(screen.getByRole('button', { name: 'Create task' }));
      await screen.findByRole('heading', { name: 'Morning' });
      await waitFor(() => expect(screen.queryByRole('form')).toBeNull());
      fireEvent.click(screen.getByRole('button', { name: 'New task' }));
      expect(screen.getByLabelText('Name')).toHaveValue('');
      expect(screen.getByLabelText('Name')).toHaveFocus();
    } finally {
      notifyManager.setScheduler(notice => { setTimeout(notice, 0); });
      delete (window as { event?: Event }).event;
    }
  });

  it('names the folder of a kept form that left the list of projects meanwhile', async () => {
    send.mockResolvedValue({ schedules: {} });
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'New task' }));
    fireEvent.change(screen.getByLabelText('What to do'), { target: { value: 'Read the build log' } });
    chooseValue(screen.getByRole('combobox', { name: 'Runs in' }), 'D:/code/site');
    cleanup();
    const known = projects.list;
    projects.list = known.filter(name => name !== 'site');
    try {
      renderPage();
      expect(screen.getByRole('combobox', { name: 'Runs in' })).toHaveTextContent('site · D:/code/site');
    } finally {
      projects.list = known;
    }
  });

  it('saves the mode it shows for a task whose own mode it does not offer', async () => {
    send.mockResolvedValue({ schedules: { s1: [task({ title: 'PR comments', inputMode: 'auto_edit' })] } });
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'Edit' }));
    expect(screen.getByRole('combobox', { name: 'May it change things?' })).toHaveTextContent('Read only');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_SCHEDULED_MESSAGE, { sessionId: 's1', id: 't1', inputMode: 'plan' }));
  });

  it('keeps the folder a kept form showed when the window is in another project by then', async () => {
    context.workingDirectory = 'D:/code/app';
    send.mockResolvedValue({ schedules: {} });
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'Start from this example' }));
    fireEvent.change(screen.getByLabelText('At'), { target: { value: '08:15' } });
    cleanup();
    context.workingDirectory = 'D:/code/site';
    renderPage();
    expect(screen.getByLabelText('At')).toHaveValue('08:15');
    expect(screen.getByRole('combobox', { name: 'Runs in' })).toHaveTextContent('D:/code/app');
  });

  it('puts the caret in a form the user opens, not in the ones it opens again by itself', async () => {
    send.mockResolvedValue({ schedules: { s1: [task({ title: 'PR comments' })] } });
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'Edit' }));
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Reviews' } });
    fireEvent.click(screen.getByRole('button', { name: 'New task' }));
    const form = screen.getByRole('form', { name: 'New task' });
    expect(within(form).getByLabelText('Name')).toHaveFocus();
    fireEvent.change(within(form).getByLabelText('Name'), { target: { value: 'Morning' } });
    cleanup();
    renderPage();
    await screen.findByRole('form', { name: 'Edit PR comments' });
    expect(screen.getByRole('form', { name: 'New task' })).toBeInTheDocument();
    expect(document.body).toHaveFocus();
  });

  it('takes an example for one also after the app changed its language', async () => {
    send.mockResolvedValue({ schedules: { s1: [task({ title: 'PR comments' })] } });
    await i18n.loadNamespaces('tasks');
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'New task' }));
    fireEvent.click(screen.getByRole('button', { name: 'Pull request comments' }));
    cleanup();
    await act(async () => { await i18n.changeLanguage('tr'); });
    try {
      renderPage();
      const [another] = await screen.findAllByRole('button', { name: i18n.t('tasks:examples.dailyChanges.name') });
      fireEvent.click(another);
      expect(screen.queryByRole('dialog')).toBeNull();
      expect(screen.getByRole('form', { name: i18n.t('tasks:new') }).querySelector('textarea')).toHaveValue(i18n.t('tasks:examples.dailyChanges.prompt'));
    } finally {
      await act(async () => { await i18n.changeLanguage('en'); });
    }
  });

  it('lets an example take the place of another one at once, and of the user\'s own words only after asking', async () => {
    send.mockResolvedValue({ schedules: { s1: [task({ title: 'PR comments' })] } });
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'New task' }));
    const example = (name: string) => screen.getByRole('button', { name });
    const prompt = () => screen.getByLabelText('What to do') as HTMLTextAreaElement;
    fireEvent.click(example('Pull request comments'));
    expect(prompt().value).toContain('Bitbucket');
    fireEvent.click(example("Yesterday's changes"));
    expect(prompt().value).toContain('commits');
    expect(screen.queryByRole('dialog')).toBeNull();

    fireEvent.change(prompt(), { target: { value: 'Read the build log' } });
    fireEvent.click(example('Pull request comments'));
    let dialog = await screen.findByRole('dialog', { name: 'Replace what you wrote with the example?' });
    // An Enter held a moment too long on the example's button must not throw the words away.
    expect(within(dialog).getByRole('button', { name: 'Cancel' })).toHaveFocus();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(prompt()).toHaveValue('Read the build log');
    expect(screen.getByLabelText('Name')).toHaveValue("Yesterday's changes");

    fireEvent.click(example('Pull request comments'));
    dialog = await screen.findByRole('dialog', { name: 'Replace what you wrote with the example?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Replace' }));
    await waitFor(() => expect(prompt().value).toContain('Bitbucket'));
    expect(screen.getByLabelText('Name')).toHaveValue('Pull request comments');
  });

  it('sends a message scheduled once to its own chat for an edit, before it has ever run', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_ALL_SCHEDULED_MESSAGES) return { schedules: { s1: [task({ repeat: undefined, message: 'continue' })] } };
      throw new Error(`unexpected ${type}`);
    });
    renderPage();
    await screen.findByRole('heading', { name: 'continue' });
    expect(screen.queryByRole('button', { name: 'Edit' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Pause' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Open its chat' }));
    // The chat opens with its list of scheduled messages, where the time can be changed.
    expect(openPanelIn).toHaveBeenCalledWith('s1');
    expect(screen.getByTestId('where').textContent).toBe(`/sessions/s1?workingDir=${encodeURIComponent('D:/code/app')}`);
  });

  it('keeps the keyboard with the form, the task and the list', async () => {
    let schedules: Record<string, ScheduledTask[]> = { s1: [task({ title: 'PR comments' })] };
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_ALL_SCHEDULED_MESSAGES) return { schedules };
      if (type === MessageType.CANCEL_SCHEDULED_MESSAGE) { schedules = {}; return {}; }
      throw new Error(`unexpected ${type}`);
    });
    renderPage();
    await screen.findByRole('heading', { name: 'PR comments' });
    const button = (name: string) => screen.getByRole('button', { name });

    fireEvent.click(button('New task'));
    expect(screen.getByLabelText('Name')).toHaveFocus();
    fireEvent.click(button('Cancel'));
    expect(button('New task')).toHaveFocus();

    fireEvent.click(button('Edit'));
    expect(screen.getByLabelText('Name')).toHaveFocus();
    fireEvent.click(button('Cancel'));
    await waitFor(() => expect(button('Edit')).toHaveFocus());

    button('Delete').focus();
    fireEvent.click(button('Delete'));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Delete' }));
    expect(await screen.findByText('No scheduled tasks yet.')).toBeInTheDocument();
    expect(button('New task')).toHaveFocus();
  });

  it('keeps the keyboard on Run now and Pause while they work', async () => {
    let answer: () => void = () => {};
    send.mockImplementation((type: string) => (type === MessageType.GET_ALL_SCHEDULED_MESSAGES
      ? Promise.resolve({ schedules: { s1: [task({ title: 'PR comments' })] } })
      : new Promise<object>(resolve => { answer = () => resolve({}); })));
    renderPage();
    for (const name of ['Run now', 'Pause']) {
      const button = await screen.findByRole('button', { name });
      button.focus();
      fireEvent.click(button);
      expect(button).toBeDisabled();
      // What a browser does to a focused button that was disabled, at its next drawing.
      act(() => { document.body.tabIndex = -1; document.body.focus(); });
      await act(async () => { answer(); });
      expect(button).toBeEnabled();
      expect(button).toHaveFocus();
    }
  });

  it('offers no chat for a task that has not run: its first run makes the chat', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_ALL_SCHEDULED_MESSAGES) return { schedules: { s1: [task({ title: 'PR comments' })] } };
      throw new Error(`unexpected ${type}`);
    });
    renderPage();
    await screen.findByRole('heading', { name: 'PR comments' });
    expect(screen.getByRole('button', { name: 'Edit' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Open its chat' })).toBeNull();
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
    // A task is edited on this page, so its chat opens as any chat does.
    expect(openPanelIn).not.toHaveBeenCalled();
  });
});

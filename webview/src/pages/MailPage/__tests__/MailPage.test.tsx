import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { i18n } from '@/i18n';
import { Route } from '@/router/routes';
import { MessageType } from '@/shared';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';

const { send, listeners, openSettingsAt, remote, toastError, toastSuccess } = vi.hoisted(() => ({
  send: vi.fn(),
  listeners: new Map<string, (message: { payload: unknown }) => void>(),
  openSettingsAt: vi.fn(),
  remote: { page: false },
  toastError: vi.fn(),
  toastSuccess: vi.fn(),
}));
vi.mock('@/hooks/useBridge', () => {
  const bridge = {
    isConnected: true,
    send,
    subscribe: (type: string, listener: (message: { payload: unknown }) => void) => {
      listeners.set(type, listener);
      return () => listeners.delete(type);
    },
  };
  return { useBridge: () => bridge };
});
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt }));
vi.mock('@/config/environment', async original => ({ ...await original<object>(), isRemotePage: () => remote.page }));
vi.mock('react-hot-toast', () => ({ default: { error: toastError, success: toastSuccess } }));
vi.mock('@/components/AppShell/PageHeader', () => ({ PageHeader: ({ title }: { title: string }) => <h1>{title}</h1> }));

import { MailPage } from '../MailPage';
import { byDay, dayName, when } from '../mailDays';
import type { MailEntry, MailView } from '../mailTypes';

const mail = (patch: Partial<MailEntry>): MailEntry => ({
  id: 'a', received: Date.now() - 60_000, from: 'Ada Example', subject: 'Budget', summary: 'Ada sent the budget.',
  needsReply: false, private: false, answered: false, done: false, gone: false, ...patch,
});
const view = (patch: Partial<MailView> = {}): MailView => ({
  supported: true, enabled: true, everyMinutes: 15, notice: null,
  status: { phase: 'ok', error: null, checkedAt: Date.now() }, waiting: 0, noDraftFor: [], mails: [],
  model: { name: 'small-model', host: 'llm.example.com' }, ...patch,
});

/** What the core answers to `GET_MAIL`; every other request gets the same view unless a test says otherwise. */
async function open(first: MailView) {
  send.mockImplementation(async (type: string) => (type === MessageType.OPEN_MAIL ? { opened: true } : first));
  await act(async () => { render(<MailPage />); });
}
const push = (next: MailView) => act(() => { listeners.get(MessageType.MAIL_CHANGED)!({ payload: next }); });
const sent = (type: MessageType) => send.mock.calls.filter(call => call[0] === type).map(call => call[1]);

beforeEach(async () => {
  send.mockReset();
  openSettingsAt.mockReset();
  toastError.mockReset();
  toastSuccess.mockReset();
  listeners.clear();
  remote.page = false;
  await i18n.loadNamespaces('mail');
});
afterEach(cleanup);

describe('the mail page while mail is off', () => {
  it('says where the text of a mail goes before it is turned on', async () => {
    await open(view({ enabled: false, status: { phase: 'off', error: null, checkedAt: null } }));
    expect(screen.getByText(/goes to small-model at llm\.example\.com/)).toBeTruthy();
    expect(screen.getByText(/sent only when you press Send/)).toBeTruthy();
    expect(sent(MessageType.UPDATE_MAIL)).toEqual([]);
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Turn on' })); });
    expect(sent(MessageType.UPDATE_MAIL)).toEqual([{ enabled: true }]);
  });

  it('leads to the model settings while no model is connected', async () => {
    await open(view({ enabled: false, model: null }));
    fireEvent.click(screen.getByRole('button', { name: 'Connect a model' }));
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_MODEL);
  });

  it('offers nothing to turn on where no Outlook can be read', async () => {
    await open(view({ supported: false, enabled: false }));
    expect(screen.getByText(/only on a Windows computer/)).toBeTruthy();
    expect(screen.queryByRole('button')).toBeNull();
  });
});

describe('the mail page while mail is on', () => {
  const waiting = mail({ id: 'w', from: 'Grace Example', subject: 'Release date', summary: 'Grace asks for a date.', needsReply: true, ask: 'Which day?', due: 'Friday' });

  it('puts the mails that wait for an answer first, with what is asked and until when', async () => {
    await open(view({ waiting: 1, mails: [mail({}), waiting] }));
    const list = screen.getByRole('region', { name: /Waiting for your answer/ });
    expect(within(list).getByText('Grace Example')).toBeTruthy();
    expect(within(list).getByText(/Which day\?/).textContent).toBe('Asked: Which day? · By: Friday');
    expect(within(list).queryByText('Ada Example')).toBeNull();
    expect(within(screen.getByRole('region', { name: 'Other mail' })).getByText('Ada Example')).toBeTruthy();
  });

  describe('with a reply drafted', () => {
    const drafted = { ...waiting, draft: 'Hello Grace,\n[which day] suits me.' };
    const box = () => screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Draft reply to Grace Example' });
    const press = async (name: string, within_?: HTMLElement) => {
      await act(async () => { fireEvent.click((within_ ? within(within_) : screen).getByRole('button', { name })); });
    };

    it('sends the words of the user, once they said yes to who gets it', async () => {
      await open(view({ waiting: 1, mails: [drafted] }));
      send.mockImplementation(async (type: string) => (type === MessageType.SEND_MAIL_REPLY ? { sent: true } : view({ waiting: 1, mails: [drafted] })));
      expect(box().value).toBe(drafted.draft);
      expect(screen.getByText(/square brackets/)).toBeTruthy();
      fireEvent.change(box(), { target: { value: 'Hello Grace,\nFriday suits me.' } });
      expect(screen.queryByText(/square brackets/)).toBeNull();
      await press('Send');
      const dialog = screen.getByText('Send the reply to Grace Example?').closest<HTMLElement>('[role="dialog"], [role="alertdialog"]')!;
      expect(sent(MessageType.SEND_MAIL_REPLY)).toEqual([]);
      await press('Cancel', dialog);
      expect(sent(MessageType.SEND_MAIL_REPLY)).toEqual([]);
      await press('Send');
      await press('Send', screen.getByText('Send the reply to Grace Example?').closest<HTMLElement>('[role="dialog"], [role="alertdialog"]')!);
      expect(sent(MessageType.SEND_MAIL_REPLY)).toEqual([{ id: 'w', text: 'Hello Grace,\nFriday suits me.' }]);
      expect(toastSuccess).toHaveBeenCalled();
    });

    it('keeps what the user wrote, and an empty reply cannot be sent', async () => {
      await open(view({ waiting: 1, mails: [drafted] }));
      fireEvent.blur(box());
      expect(sent(MessageType.SET_MAIL_DRAFT)).toEqual([]);
      fireEvent.change(box(), { target: { value: '' } });
      await act(async () => { fireEvent.blur(box()); });
      expect(sent(MessageType.SET_MAIL_DRAFT)).toEqual([{ id: 'w', draft: '' }]);
      expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Send' }).disabled).toBe(true);
    });

    it('names who the sender asked replies to go to, and says when Outlook is closed', async () => {
      const elsewhere = { ...drafted, draft: 'Yes.', replyTo: 'Help desk' };
      await open(view({ waiting: 1, mails: [elsewhere] }));
      send.mockImplementation(async (type: string) => (type === MessageType.SEND_MAIL_REPLY ? { sent: false } : view({ waiting: 1, mails: [elsewhere] })));
      await press('Send');
      await press('Send', screen.getByText('Send the reply to Help desk?').closest<HTMLElement>('[role="dialog"], [role="alertdialog"]')!);
      expect(toastError).toHaveBeenCalledWith(expect.stringMatching(/Outlook is not open/));
      expect(screen.getByRole<HTMLTextAreaElement>('textbox').value).toBe('Yes.');
    });

    it('is only read on a paired device', async () => {
      remote.page = true;
      await open(view({ waiting: 1, mails: [drafted] }));
      expect(screen.getByText(/suits me/)).toBeTruthy();
      expect(screen.queryByRole('textbox')).toBeNull();
      expect(screen.queryByRole('button', { name: 'Send' })).toBeNull();
    });

    it('says that a reply is being written', async () => {
      await open(view({ waiting: 1, mails: [waiting], drafting: 'w' }));
      expect(screen.getByText('Drafting a reply…')).toBeTruthy();
    });
  });

  it('takes a mail off the waiting list and puts it back', async () => {
    await open(view({ waiting: 1, mails: [waiting] }));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Done' })); });
    expect(sent(MessageType.SET_MAIL_DONE)).toEqual([{ id: 'w', done: true }]);
    push(view({ mails: [{ ...waiting, done: true }] }));
    expect(screen.getByText('No mail waits for your answer.')).toBeTruthy();
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Back to waiting' })); });
    expect(sent(MessageType.SET_MAIL_DONE)).toEqual([{ id: 'w', done: true }, { id: 'w', done: false }]);
  });

  it('keeps the keyboard inside the page when the button that was pressed goes away', async () => {
    await open(view({ enabled: false }));
    screen.getByRole('button', { name: 'Turn on' }).focus();
    send.mockResolvedValue(view({ waiting: 1, mails: [waiting] }));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Turn on' })); });
    const inside = document.activeElement!;
    expect(inside).not.toBe(document.body);
    expect(inside.contains(screen.getByText('Grace Example'))).toBe(true);
    screen.getByRole('button', { name: 'Done' }).focus();
    send.mockResolvedValue(view({ mails: [{ ...waiting, done: true }] }));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Done' })); });
    expect(document.activeElement).toBe(inside);
  });

  it('opens a mail in Outlook, and says so when Outlook is not open', async () => {
    await open(view({ waiting: 1, mails: [waiting] }));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Open in Outlook' })); });
    expect(sent(MessageType.OPEN_MAIL)).toEqual([{ id: 'w' }]);
    expect(toastError).not.toHaveBeenCalled();
    send.mockResolvedValue({ opened: false });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Open in Outlook' })); });
    expect(toastError).toHaveBeenCalledTimes(1);
  });

  it('does not offer to open one from a paired device or once it left the inbox', async () => {
    await open(view({ mails: [mail({ gone: true })] }));
    expect(screen.queryByRole('button', { name: 'Open in Outlook' })).toBeNull();
    cleanup();
    remote.page = true;
    await open(view({ waiting: 1, mails: [waiting] }));
    expect(screen.queryByRole('button', { name: 'Open in Outlook' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Done' })).toBeTruthy();
  });

  it('says that a private mail was not read', async () => {
    await open(view({ mails: [mail({ private: true, summary: undefined })] }));
    expect(screen.getByText('Marked private, so it was not read.')).toBeTruthy();
  });

  it('changes how often it reads, keeps an interval written by hand as a choice and reads now', async () => {
    await open(view({ everyMinutes: 45 }));
    const every = screen.getByRole('combobox', { name: 'How often the inbox is read' });
    expect(offeredOptions(every).map(option => option.value)).toEqual(['5', '10', '15', '30', '45', '60', '120', '240']);
    chooseValue(every, '60');
    await waitFor(() => expect(sent(MessageType.UPDATE_MAIL)).toHaveLength(1));
    expect(sent(MessageType.UPDATE_MAIL)).toEqual([{ everyMinutes: 60 }]);
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Read now' })); });
    expect(sent(MessageType.CHECK_MAIL)).toHaveLength(1);
  });

  it('asks before it turns off, because the summaries go with it', async () => {
    await open(view({ mails: [mail({})] }));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Turn off' })); });
    const dialog = screen.getByRole('dialog');
    expect(within(dialog).getByText(/summaries and drafts here are deleted/)).toBeTruthy();
    expect(sent(MessageType.UPDATE_MAIL)).toEqual([]);
    await act(async () => { fireEvent.click(within(dialog).getByRole('button', { name: 'Turn off' })); });
    await waitFor(() => expect(sent(MessageType.UPDATE_MAIL)).toEqual([{ enabled: false }]));
  });

  it.each([
    ['noOutlook', /is not open on this computer/],
    ['noModel', /No model can sum up the mail: no key/],
    ['failed', /not read to the end and is tried again: no key/],
  ] as const)('says why a check came to nothing: %s', async (phase, text) => {
    await open(view({ status: { phase, error: phase === 'noOutlook' ? null : 'no key', checkedAt: null } }));
    expect(screen.getByText(text)).toBeTruthy();
  });

  it('draws two weeks of mail a part at a time', async () => {
    const mails = Array.from({ length: 65 }, (_, index) => mail({ id: `m${index}`, received: Date.now() - index * 1000 }));
    await open(view({ mails }));
    expect(document.querySelectorAll('[data-mail]')).toHaveLength(30);
    fireEvent.click(screen.getByRole('button', { name: 'Show more (35)' }));
    fireEvent.click(screen.getByRole('button', { name: 'Show more (5)' }));
    expect(document.querySelectorAll('[data-mail]')).toHaveLength(65);
  });

  it('shows the reason of a request that failed', async () => {
    await open(view());
    send.mockRejectedValue(new Error('disk is full'));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Read now' })); });
    expect(screen.getByRole('alert').textContent).toBe('disk is full');
  });
});

describe('the days of the mail', () => {
  const now = new Date(2026, 11, 28, 9, 30).getTime();
  const at = (day: number, hour: number) => new Date(2026, 11, day, hour, 5).getTime();

  it('names today and yesterday and dates the rest, in the language of the app', () => {
    expect(dayName(at(28, 1), 'en', now)).toBe('Today');
    expect(dayName(at(27, 23), 'tr', now)).toBe('Dün');
    expect(dayName(at(24, 8), 'tr', now)).toContain('24 Aralık');
    expect(when(at(28, 8), 'tr', now)).toBe('08:05');
    expect(when(at(27, 23), 'tr', now)).toBe('Dün 23:05');
  });

  it('groups by calendar day, the newest first', () => {
    const days = byDay([mail({ id: 'old', received: at(27, 23) }), mail({ id: 'new', received: at(28, 8) }), mail({ id: 'early', received: at(28, 0) })]);
    expect(days.map(({ mails }) => mails.map(({ id }) => id))).toEqual([['new', 'early'], ['old']]);
  });
});

describe('the people who get no draft', () => {
  const waitingMail = mail({ id: 'w', needsReply: true, ask: 'Say yes', address: 'ada@example.com' });

  it('puts the sender of a mail on the list by their address', async () => {
    await open(view({ waiting: 1, mails: [{ ...waitingMail, draft: 'Yes.' }] }));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'No drafts for this person' })); });
    expect(sent(MessageType.UPDATE_MAIL)).toEqual([{ noDraftAdd: 'ada@example.com' }]);
    expect(toastSuccess).toHaveBeenCalledWith('No more drafts for Ada Example');
    push(view({ waiting: 1, noDraftFor: ['ada@example.com'], mails: [{ ...waitingMail, noDraftRule: 'ada@example.com' }] }));
    expect(screen.getByText('No reply was drafted, on your list: ada@example.com')).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'No drafts for this person' })).toBeNull();
  });

  it('is a list that is added to and taken from by hand', async () => {
    await open(view({ noDraftFor: ['@example.org'] }));
    const heading = screen.getByRole('button', { name: /People who get no draft/ });
    expect(heading.getAttribute('aria-expanded')).toBe('false');
    fireEvent.click(heading);
    const box = screen.getByRole<HTMLInputElement>('textbox', { name: 'Name, address or domain that gets no draft' });
    fireEvent.change(box, { target: { value: ' Ece Su ' } });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Add' })); });
    expect(box.value).toBe('');
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Take off the list: @example.org' })); });
    expect(sent(MessageType.UPDATE_MAIL)).toEqual([{ noDraftAdd: 'Ece Su' }, { noDraftRemove: '@example.org' }]);
  });

  it('keeps what was typed when the core refuses it', async () => {
    await open(view());
    fireEvent.click(screen.getByRole('button', { name: /People who get no draft/ }));
    const box = screen.getByRole<HTMLInputElement>('textbox', { name: 'Name, address or domain that gets no draft' });
    fireEvent.change(box, { target: { value: 'Ece Su' } });
    send.mockRejectedValueOnce(new Error('The list is full.'));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Add' })); });
    expect(box.value).toBe('Ece Su');
    expect(screen.getByRole('alert').textContent).toBe('The list is full.');
  });
});

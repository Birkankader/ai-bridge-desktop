import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { MessageType } from '@/shared';
import { SettingKey } from '@/types/settings';

const send = vi.fn();
const openSettingsAt = vi.fn();
let settings: Record<string, unknown>;

vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send }) }));
vi.mock('@/contexts/SettingsContext', () => ({ useSettingsOrNull: () => ({ settings }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: 'D:\\Projects\\demo' }) }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: (...args: unknown[]) => openSettingsAt(...args) }));

import { BugReportHost } from '../BugReportHost';
import { BugReportButton } from '../BugReportButton';
import { openBugReport } from '../bugReport';

function renderForm(path = '/sessions/chat-42') {
  render(
    <MemoryRouter initialEntries={[path]}>
      <BugReportButton />
      <BugReportHost />
    </MemoryRouter>,
  );
  fireEvent.click(screen.getByRole('button', { name: 'Report a bug' }));
  return screen.getByRole('dialog', { name: 'Report a bug' });
}

function fill({ title = 'Save does nothing', description = 'Pressing Save does nothing.', reporter = 'ada@example.com' } = {}) {
  fireEvent.change(screen.getByLabelText('Title'), { target: { value: title } });
  fireEvent.change(screen.getByLabelText('What happened?'), { target: { value: description } });
  fireEvent.change(screen.getByLabelText('Your email address'), { target: { value: reporter } });
}

beforeEach(() => {
  send.mockReset();
  openSettingsAt.mockReset();
  settings = { [SettingKey.BUG_REPORT_TO]: 'dev@example.com' };
  window.localStorage.clear();
});

describe('the bug report form', () => {
  it('opens from the bug button with the focus in the title and names where it goes', () => {
    renderForm();
    expect(screen.getByLabelText('Title')).toHaveFocus();
    expect(screen.getByText('To: dev@example.com')).toBeInTheDocument();
    expect(screen.queryByTestId('bug-report-not-configured')).toBeNull();
  });

  it('says where to set an address and cannot send while none is set', () => {
    settings = { [SettingKey.BUG_REPORT_TO]: '' };
    renderForm();
    expect(screen.getByTestId('bug-report-not-configured')).toHaveTextContent('Settings › About & diagnostics');
    fill();
    expect(screen.getByRole('button', { name: 'Send' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Open settings' }));
    expect(openSettingsAt).toHaveBeenCalledWith(expect.stringContaining('about'));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(send).not.toHaveBeenCalled();
  });

  it('names the fields that are missing and sends nothing', () => {
    renderForm();
    fireEvent.change(screen.getByLabelText('Your email address'), { target: { value: 'ada' } });
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    expect(screen.getAllByText('This field is required.')).toHaveLength(2);
    expect(screen.getByText('Enter a valid email address.')).toBeInTheDocument();
    expect(send).not.toHaveBeenCalled();
  });

  it('sends the report with where the window was, says it went, and remembers the address', async () => {
    send.mockResolvedValue({ status: 'ok', recipients: 1 });
    renderForm();
    fill({ title: '  Save does nothing  ' });
    fireEvent.change(screen.getByLabelText('Steps to reproduce (optional)'), { target: { value: '1. Open Settings' } });
    fireEvent.click(screen.getByRole('checkbox', { name: /Attach the app's logs/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));

    expect(await screen.findByText('Report sent')).toBeInTheDocument();
    expect(send).toHaveBeenCalledTimes(1);
    const [type, payload, options] = send.mock.calls[0];
    expect(type).toBe(MessageType.SEND_BUG_REPORT);
    expect(payload).toEqual({
      title: 'Save does nothing',
      description: 'Pressing Save does nothing.',
      steps: '1. Open Settings',
      severity: 'medium',
      reporter: 'ada@example.com',
      includeLogs: false,
      language: 'en',
      context: { route: '/sessions/chat-42', sessionId: 'chat-42', workingDir: 'D:\\Projects\\demo' },
      attachments: [],
    });
    expect(options.timeout).toBeGreaterThan(120_000);
    expect(screen.getByText('Thank you. The report went to dev@example.com.')).toBeInTheDocument();
    expect(window.localStorage.getItem('aibridge:bugReportReporter')).toBe('ada@example.com');

    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    // The next report starts with the address filled in.
    act(() => openBugReport());
    expect(screen.getByLabelText('Your email address')).toHaveValue('ada@example.com');
  });

  it('says why the server did not take it, with its own words, and keeps the form', async () => {
    send.mockResolvedValue({ status: 'error', reason: 'unreachable', detail: 'the connection timed out' });
    renderForm();
    fill();
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'The mail server could not be reached. Make sure you are on the company network or VPN. (the connection timed out)',
    );
    expect(screen.getByLabelText('Title')).toHaveValue('Save does nothing');
    expect(screen.getByRole('button', { name: 'Send' })).toBeEnabled();
  });

  it('attaches a picked file and a pasted screenshot, and one can be taken away again', async () => {
    send.mockResolvedValue({ status: 'ok', recipients: 1 });
    renderForm('/settings/about');
    fill();
    const file = new File(['hello'], 'notes.txt', { type: 'text/plain' });
    fireEvent.change(screen.getByTestId('bug-report-file-input'), { target: { files: [file] } });
    expect(await screen.findByText('notes.txt')).toBeInTheDocument();

    const image = new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], 'image.png', { type: 'image/png' });
    fireEvent.paste(screen.getByLabelText('What happened?'), { clipboardData: { files: [image] } });
    await waitFor(() => expect(screen.getAllByRole('listitem')).toHaveLength(2));
    expect(screen.getAllByRole('listitem')[1]).toHaveTextContent(/^screenshot-.*\.png/);

    fireEvent.click(screen.getByRole('button', { name: 'Remove notes.txt' }));
    expect(screen.queryByText('notes.txt')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    await screen.findByText('Report sent');
    const payload = send.mock.calls[0][1];
    expect(payload.context).toEqual({ route: '/settings/about', sessionId: undefined, workingDir: 'D:\\Projects\\demo' });
    expect(payload.attachments).toHaveLength(1);
    expect(payload.attachments[0]).toMatchObject({ type: 'image/png', data: 'iVBORw==' });
  });

  it('refuses more files than the mail can carry before reading them', async () => {
    renderForm();
    const big = new File(['x'], 'big.bin', { type: 'application/octet-stream' });
    Object.defineProperty(big, 'size', { value: 11 * 1024 * 1024 });
    fireEvent.change(screen.getByTestId('bug-report-file-input'), { target: { files: [big] } });
    expect(await screen.findByRole('alert')).toHaveTextContent('The files are larger than 10.0 MB together.');
    expect(screen.queryByRole('listitem')).toBeNull();
  });
});

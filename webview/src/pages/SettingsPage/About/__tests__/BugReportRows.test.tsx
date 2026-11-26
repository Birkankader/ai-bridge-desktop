import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { SettingKey } from '@/types/settings';

let settings: Record<string, unknown>;
const updateSettingWithScope = vi.fn();
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings, updateSettingWithScope }) }));

import { BugReportRecipientsRow } from '../BugReportRecipientsRow';
import { BugReportServerRow } from '../BugReportServerRow';

beforeEach(() => {
  settings = {};
  updateSettingWithScope.mockReset();
  updateSettingWithScope.mockResolvedValue(undefined);
});

describe('where bug reports go', () => {
  it('saves the address to the global settings when the field is left, not while it is typed', async () => {
    const { rerender } = render(<BugReportRecipientsRow />);
    const field = screen.getByRole('textbox', { name: 'Send reports to' });
    expect(field).toHaveValue('');
    fireEvent.change(field, { target: { value: 'dev@' } });
    fireEvent.change(field, { target: { value: ' dev@example.com ' } });
    expect(updateSettingWithScope).not.toHaveBeenCalled();
    fireEvent.blur(field);
    await waitFor(() => expect(updateSettingWithScope).toHaveBeenCalledTimes(1));
    expect(updateSettingWithScope).toHaveBeenCalledWith(
      SettingKey.BUG_REPORT_TO, 'dev@example.com', 'global', { throwOnError: true },
    );
    // The saved value comes back from the core; leaving the field again unchanged saves nothing.
    settings = { [SettingKey.BUG_REPORT_TO]: 'dev@example.com' };
    rerender(<BugReportRecipientsRow />);
    expect(field).toHaveValue('dev@example.com');
    fireEvent.blur(field);
    expect(updateSettingWithScope).toHaveBeenCalledTimes(1);
  });

  it('says why the core refused an address and keeps what was typed', async () => {
    updateSettingWithScope.mockRejectedValue(new Error('bugReportTo: nope is not a mail address'));
    render(<BugReportRecipientsRow />);
    const field = screen.getByRole('textbox', { name: 'Send reports to' });
    fireEvent.change(field, { target: { value: 'nope' } });
    fireEvent.keyDown(field, { key: 'Enter' });
    expect(await screen.findByRole('alert')).toHaveTextContent('nope is not a mail address');
    expect(field).toHaveValue('nope');
  });

  it('shows the company mail server until it is changed, and checks the port before saving', async () => {
    render(<BugReportServerRow />);
    const host = screen.getByRole('textbox', { name: 'Mail server' });
    const port = screen.getByRole('textbox', { name: 'Port' });
    expect(host).toHaveValue('mail.example.com');
    expect(port).toHaveValue('25');

    fireEvent.change(port, { target: { value: '99999' } });
    fireEvent.blur(port);
    expect(await screen.findByRole('alert')).toHaveTextContent('The port must be a number from 1 to 65535');
    expect(updateSettingWithScope).not.toHaveBeenCalled();

    fireEvent.change(port, { target: { value: '587' } });
    fireEvent.blur(port);
    await waitFor(() => expect(updateSettingWithScope).toHaveBeenCalledWith(
      SettingKey.BUG_REPORT_SMTP_PORT, 587, 'global', { throwOnError: true },
    ));

    fireEvent.change(host, { target: { value: 'relay.example.com' } });
    fireEvent.blur(host);
    await waitFor(() => expect(updateSettingWithScope).toHaveBeenCalledWith(
      SettingKey.BUG_REPORT_SMTP_HOST, 'relay.example.com', 'global', { throwOnError: true },
    ));
  });
});

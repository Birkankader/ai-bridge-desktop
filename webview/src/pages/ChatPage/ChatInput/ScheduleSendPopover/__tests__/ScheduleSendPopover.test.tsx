import type React from 'react';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, act, waitFor } from '@testing-library/react';
import { MessageType, ScheduledMessageKind, ScheduledRepeatFrequency, type ScheduledMessage } from '@/shared';
import { systemTimeZone } from '../repeat';

// ---------------------------------------------------------------------------
// Mutable context read by the mocked hooks.
// ---------------------------------------------------------------------------
const ctx = {
  sessionId: 'sess-a' as string | null,
  draft: '',
};

const sendMock = vi.fn((_type: string, _payload?: Record<string, unknown>) => Promise.resolve({}));
const onCloseMock = vi.fn();
const { sponsorRequestMock, toastSuccessMock, toastErrorMock } = vi.hoisted(() => ({
  sponsorRequestMock: vi.fn(),
  toastSuccessMock: vi.fn(),
  toastErrorMock: vi.fn(),
}));

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send: sendMock }),
}));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: ctx.sessionId }),
}));
vi.mock('@/contexts/ChatInputStateContext', () => ({
  useChatInputState: () => ({ input: ctx.draft, setInput: vi.fn() }),
}));
const scheduled = vi.hoisted(() => ({ reservations: [] as unknown[], openPanel: vi.fn() }));
vi.mock('@/contexts/ScheduledMessagesContext', () => ({ useScheduledMessagesOrNull: () => scheduled }));
vi.mock('@/api/bridge/Bridge', () => ({
  getBridge: () => ({ request: sponsorRequestMock }),
}));
vi.mock('@/i18n', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));
// Detect an accidental reintroduction of the sponsorship badge.
vi.mock('@/components', () => ({
  // Render the tooltip override so the test can assert the softer wording is
  // passed through (the real badge shows it inside a Tippy tooltip).
  SettingBadge: ({ tooltipOverride }: { tooltipOverride?: string }) => (
    <span data-testid="sponsor-badge" data-tooltip={tooltipOverride} />
  ),
  SettingBadgeVariant: { Sponsor: 'sponsor', ClaudeNative: 'claudeNative' },
}));
vi.mock('react-hot-toast', () => ({
  default: { success: toastSuccessMock, error: toastErrorMock },
}));

import { ScheduleSendPopover } from '../index';

function renderPopover(props: Partial<React.ComponentProps<typeof ScheduleSendPopover>> = {}) {
  return render(<ScheduleSendPopover onClose={onCloseMock} {...props} />);
}

beforeEach(() => {
  sendMock.mockClear();
  onCloseMock.mockClear();
  sponsorRequestMock.mockReset();
  toastSuccessMock.mockClear();
  toastErrorMock.mockClear();
  ctx.sessionId = 'sess-a';
  ctx.draft = '';
  scheduled.reservations = [];
  scheduled.openPanel.mockClear();
  sponsorRequestMock.mockRejectedValue(new Error('sponsorship service offline'));
});

describe('ScheduleSendPopover', () => {
  it('pre-fills the message box from the composer draft', () => {
    ctx.draft = 'keep refactoring the auth module';
    renderPopover();
    // The message box is a RichInput (contentEditable div, role=textbox), so the
    // seeded text lives in textContent, not a .value property.
    expect(screen.getByRole('textbox').textContent).toBe('keep refactoring the auth module');
  });

  it('shows scheduling without a sponsorship badge', () => {
    renderPopover();
    expect(screen.queryByTestId('sponsor-badge')).not.toBeInTheDocument();
  });

  it('focuses the message box on open', () => {
    ctx.draft = 'continue';
    renderPopover();
    expect(document.activeElement).toBe(screen.getByRole('textbox'));
  });

  it('closes on Escape', () => {
    renderPopover();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onCloseMock).toHaveBeenCalled();
  });

  it('submit sends SCHEDULE_MESSAGE with kind USER_SCHEDULED and closes', async () => {
    ctx.draft = 'continue';
    renderPopover();
    await act(async () => {
      fireEvent.click(screen.getByText('scheduleSend.submit'));
    });
    await waitFor(() => expect(sendMock).toHaveBeenCalled());
    const [type, payload] = sendMock.mock.calls[0];
    const p = payload!;
    expect(type).toBe(MessageType.SCHEDULE_MESSAGE);
    expect(p.sessionId).toBe('sess-a');
    expect(p.message).toBe('continue');
    expect(p.kind).toBe(ScheduledMessageKind.USER_SCHEDULED);
    expect(typeof p.sendAt).toBe('string');
    expect(Number.isNaN(Date.parse(p.sendAt as string))).toBe(false);
    expect(toastSuccessMock).toHaveBeenCalled();
    expect(onCloseMock).toHaveBeenCalled();
  });

  it('keeps the popover open and says why when the core refuses the schedule', async () => {
    ctx.draft = 'continue';
    sendMock.mockImplementationOnce(() => Promise.reject(new Error('At most 20 repeating messages.')));
    renderPopover();
    await act(async () => {
      fireEvent.click(screen.getByText('scheduleSend.submit'));
    });
    expect(toastErrorMock).toHaveBeenCalledWith('At most 20 repeating messages.');
    expect(onCloseMock).not.toHaveBeenCalled();
  });

  it('creates a schedule without contacting the unavailable sponsor service', async () => {
    ctx.draft = 'continue';
    renderPopover();
    await act(async () => {
      fireEvent.click(screen.getByText('scheduleSend.submit'));
    });
    expect(sponsorRequestMock).not.toHaveBeenCalled();
    expect(sendMock).toHaveBeenCalledTimes(1);
    expect(onCloseMock).toHaveBeenCalled();
  });

  it('disables submit when the message is empty', () => {
    ctx.draft = '';
    renderPopover();
    expect(screen.getByText('scheduleSend.submit').closest('button')).toBeDisabled();
  });

  it('disables submit when there is no active session', () => {
    ctx.sessionId = null;
    ctx.draft = 'continue';
    renderPopover();
    expect(screen.getByText('scheduleSend.submit').closest('button')).toBeDisabled();
  });

  it('closes when the X button is clicked', () => {
    renderPopover();
    fireEvent.click(screen.getByLabelText('scheduleSend.close'));
    expect(onCloseMock).toHaveBeenCalled();
  });

  it('reveals day/hour/min/sec fields when the "after duration" option is chosen', () => {
    ctx.draft = 'continue';
    renderPopover();
    // Open the preset dropdown and pick "after a duration".
    fireEvent.click(screen.getByRole('combobox', { name: 'scheduleSend.whenLabel' }));
    fireEvent.click(screen.getByRole('option', { name: 'scheduleSend.presets.afterDuration' }));
    // All four unit inputs are now present.
    expect(screen.getByLabelText('scheduleSend.duration.days')).toBeInTheDocument();
    expect(screen.getByLabelText('scheduleSend.duration.hours')).toBeInTheDocument();
    expect(screen.getByLabelText('scheduleSend.duration.minutes')).toBeInTheDocument();
    expect(screen.getByLabelText('scheduleSend.duration.seconds')).toBeInTheDocument();
  });

  it('after-duration submit sends a sendAt in the future (now + duration)', async () => {
    ctx.draft = 'continue';
    renderPopover();
    fireEvent.click(screen.getByRole('combobox', { name: 'scheduleSend.whenLabel' }));
    fireEvent.click(screen.getByRole('option', { name: 'scheduleSend.presets.afterDuration' }));
    // Dial in 2 minutes (defaults seed hours=1, so this is well in the future).
    fireEvent.change(screen.getByLabelText('scheduleSend.duration.minutes'), { target: { value: '2' } });
    const before = Date.now();
    await act(async () => {
      fireEvent.click(screen.getByText('scheduleSend.submit'));
    });
    await waitFor(() => expect(sendMock).toHaveBeenCalled());
    const p = sendMock.mock.calls[0][1]!;
    expect(p.kind).toBe(ScheduledMessageKind.USER_SCHEDULED);
    expect(Date.parse(p.sendAt as string)).toBeGreaterThan(before);
  });

  it('does NOT close when a mousedown lands inside the preset Select listbox', () => {
    // Regression: the Select renders its options through a Portal into
    // document.body — outside the popover's panelRef. A mousedown on an option
    // used to register as an outside click and close the popover mid-selection.
    renderPopover();
    fireEvent.click(screen.getByRole('combobox', { name: 'scheduleSend.whenLabel' }));
    const option = screen.getByRole('option', { name: 'scheduleSend.presets.afterDuration' });
    fireEvent.mouseDown(option);
    expect(onCloseMock).not.toHaveBeenCalled();
  });

  it('DOES close on a mousedown truly outside the popover and the listbox', () => {
    renderPopover();
    fireEvent.mouseDown(document.body);
    expect(onCloseMock).toHaveBeenCalled();
  });

  it('submits on Cmd/Ctrl+Enter from anywhere', async () => {
    ctx.draft = 'continue';
    renderPopover();
    await act(async () => {
      fireEvent.keyDown(window, { key: 'Enter', metaKey: true });
    });
    await waitFor(() => expect(sendMock).toHaveBeenCalled());
    expect(sendMock.mock.calls[0][0]).toBe(MessageType.SCHEDULE_MESSAGE);
  });

  it('does NOT submit on a plain Enter (stays a newline in the message box)', async () => {
    ctx.draft = 'continue';
    renderPopover();
    await act(async () => {
      fireEvent.keyDown(window, { key: 'Enter' });
    });
    // Give any async path a tick; nothing should have been sent.
    await Promise.resolve();
    expect(sendMock).not.toHaveBeenCalled();
  });

  it('keeps the close (X) button out of the Tab order', () => {
    renderPopover();
    expect(screen.getByLabelText('scheduleSend.close')).toHaveAttribute('tabindex', '-1');
  });

  it("leads to this chat's scheduled messages while it has some", async () => {
    scheduled.reservations = [{ id: 'r1' }, { id: 'r2' }];
    renderPopover();
    fireEvent.click(screen.getByRole('button', { name: 'scheduleSend.openList' }));
    expect(onCloseMock).toHaveBeenCalled();
    // The panel opens once the composer has taken its focus back, or the focus would leave the panel.
    expect(scheduled.openPanel).not.toHaveBeenCalled();
    await waitFor(() => expect(scheduled.openPanel).toHaveBeenCalledTimes(1));
    expect(sendMock).not.toHaveBeenCalled();
  });

  it('offers no list while the chat has nothing scheduled', () => {
    renderPopover();
    expect(screen.queryByRole('button', { name: 'scheduleSend.openList' })).toBeNull();
  });
});

describe('ScheduleSendPopover (edit mode)', () => {
  const reservation: ScheduledMessage = {
    id: 'res-1',
    sessionId: 'sess-a',
    sendAt: '2031-06-15T09:30:00.000Z',
    message: 'follow up on the migration',
    kind: ScheduledMessageKind.USER_SCHEDULED,
    createdAt: '2031-06-14T00:00:00.000Z',
  };

  it('seeds the message box from the reservation (not the composer draft)', () => {
    ctx.draft = 'a different composer draft';
    renderPopover({ editReservation: reservation });
    expect(screen.getByRole('textbox').textContent).toBe('follow up on the migration');
  });

  it('shows the edit title and the custom datetime field pre-filled', () => {
    scheduled.reservations = [reservation];
    renderPopover({ editReservation: reservation });
    // An edit was opened from that list, so it offers no way to it.
    expect(screen.queryByRole('button', { name: 'scheduleSend.openList' })).toBeNull();
    expect(screen.getByText('scheduleSend.editTitle')).toBeInTheDocument();
    // Edit opens on the custom datetime (an absolute sendAt), so the input is present.
    expect(screen.getByLabelText('scheduleSend.customLabel')).toBeInTheDocument();
  });

  it('submit sends UPDATE_SCHEDULED_MESSAGE with the reservation id', async () => {
    renderPopover({ editReservation: reservation });
    await act(async () => {
      fireEvent.click(screen.getByText('scheduleSend.updateSubmit'));
    });
    await waitFor(() => expect(sendMock).toHaveBeenCalled());
    const [type, payload] = sendMock.mock.calls[0];
    const p = payload!;
    expect(type).toBe(MessageType.UPDATE_SCHEDULED_MESSAGE);
    expect(p.id).toBe('res-1');
    expect(p.sessionId).toBe('sess-a');
    expect(p.message).toBe('follow up on the migration');
    expect(typeof p.sendAt).toBe('string');
    expect(onCloseMock).toHaveBeenCalled();
  });

  it('edits a schedule without contacting the unavailable sponsor service', async () => {
    renderPopover({ editReservation: reservation });
    await act(async () => {
      fireEvent.click(screen.getByText('scheduleSend.updateSubmit'));
    });
    expect(sponsorRequestMock).not.toHaveBeenCalled();
    expect(sendMock).toHaveBeenCalledWith(MessageType.UPDATE_SCHEDULED_MESSAGE, expect.objectContaining({ id: 'res-1' }));
    expect(onCloseMock).toHaveBeenCalled();
  });
});

describe('ScheduleSendPopover (repeat)', () => {
  const chooseRepeat = (name: string) => {
    fireEvent.click(screen.getByRole('combobox', { name: 'scheduleSend.repeatLabel' }));
    fireEvent.click(screen.getByRole('option', { name }));
  };

  it('does not repeat by default: the When block shows and no repeat is sent', async () => {
    ctx.draft = 'continue';
    renderPopover();
    expect(screen.getByRole('combobox', { name: 'scheduleSend.whenLabel' })).toBeInTheDocument();
    expect(screen.queryByLabelText('scheduleSend.timeZoneLabel')).not.toBeInTheDocument();
    await act(async () => {
      fireEvent.click(screen.getByText('scheduleSend.submit'));
    });
    await waitFor(() => expect(sendMock).toHaveBeenCalled());
    expect(sendMock.mock.calls[0][1]).not.toHaveProperty('repeat');
  });

  it('every hour: asks for a minute, hides When and sends the repeat without a sendAt', async () => {
    ctx.draft = 'check CI';
    renderPopover();
    chooseRepeat('scheduleSend.repeat.hourly');
    expect(screen.queryByRole('combobox', { name: 'scheduleSend.whenLabel' })).not.toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('scheduleSend.minuteLabel'), { target: { value: '15' } });
    await act(async () => {
      fireEvent.click(screen.getByText('scheduleSend.submit'));
    });
    await waitFor(() => expect(sendMock).toHaveBeenCalled());
    const [type, payload] = sendMock.mock.calls[0];
    expect(type).toBe(MessageType.SCHEDULE_MESSAGE);
    expect(payload).toEqual({
      sessionId: 'sess-a',
      message: 'check CI',
      kind: ScheduledMessageKind.USER_SCHEDULED,
      repeat: { frequency: 'hourly', minute: 15, timeZone: systemTimeZone() },
    });
  });

  it('every day and every weekday: a time and the time zone', async () => {
    ctx.draft = 'check CI';
    renderPopover();
    chooseRepeat('scheduleSend.repeat.weekdays');
    expect(screen.queryByLabelText('scheduleSend.minuteLabel')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('scheduleSend.weekdayLabel')).not.toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('scheduleSend.timeLabel'), { target: { value: '08:30' } });
    await act(async () => {
      fireEvent.click(screen.getByText('scheduleSend.submit'));
    });
    await waitFor(() => expect(sendMock).toHaveBeenCalled());
    expect(sendMock.mock.calls[0][1]!.repeat).toEqual({
      frequency: 'weekdays', time: '08:30', timeZone: systemTimeZone(),
    });
  });

  it('every week: a weekday as well', async () => {
    ctx.draft = 'weekly report';
    renderPopover();
    chooseRepeat('scheduleSend.repeat.weekly');
    expect(screen.getByLabelText('scheduleSend.weekdayLabel')).toBeInTheDocument();
    await act(async () => {
      fireEvent.click(screen.getByText('scheduleSend.submit'));
    });
    await waitFor(() => expect(sendMock).toHaveBeenCalled());
    expect(sendMock.mock.calls[0][1]!.repeat).toEqual({
      frequency: 'weekly', time: '09:00', weekday: 'monday', timeZone: systemTimeZone(),
    });
  });

  it('the time zone defaults to the computer\'s', () => {
    renderPopover();
    chooseRepeat('scheduleSend.repeat.daily');
    expect(screen.getByRole('combobox', { name: 'scheduleSend.timeZoneLabel' })).toHaveTextContent(
      systemTimeZone(),
    );
  });

  it('disables submit while the time is empty', () => {
    ctx.draft = 'check CI';
    renderPopover();
    chooseRepeat('scheduleSend.repeat.daily');
    fireEvent.change(screen.getByLabelText('scheduleSend.timeLabel'), { target: { value: '' } });
    expect(screen.getByText('scheduleSend.submit').closest('button')).toBeDisabled();
  });

  it('edit mode starts from the reservation\'s repeat and sends it back', async () => {
    renderPopover({
      editReservation: {
        id: 'res-2',
        sessionId: 'sess-a',
        sendAt: '2031-06-15T06:00:00.000Z',
        message: 'check CI',
        kind: ScheduledMessageKind.USER_SCHEDULED,
        createdAt: '2031-06-14T00:00:00.000Z',
        repeat: { frequency: ScheduledRepeatFrequency.DAILY, time: '07:45', timeZone: 'Europe/Istanbul' },
      },
    });
    expect(screen.queryByRole('combobox', { name: 'scheduleSend.whenLabel' })).not.toBeInTheDocument();
    expect(screen.getByLabelText('scheduleSend.timeLabel')).toHaveValue('07:45');
    expect(screen.getByRole('combobox', { name: 'scheduleSend.timeZoneLabel' })).toHaveTextContent(
      'Europe/Istanbul',
    );
    await act(async () => {
      fireEvent.click(screen.getByText('scheduleSend.updateSubmit'));
    });
    await waitFor(() => expect(sendMock).toHaveBeenCalled());
    expect(sendMock.mock.calls[0]).toEqual([
      MessageType.UPDATE_SCHEDULED_MESSAGE,
      {
        sessionId: 'sess-a',
        id: 'res-2',
        message: 'check CI',
        repeat: { frequency: 'daily', time: '07:45', timeZone: 'Europe/Istanbul' },
      },
    ]);
  });

  it('edit mode: choosing "does not repeat" sends repeat null with the time', async () => {
    renderPopover({
      editReservation: {
        id: 'res-2',
        sessionId: 'sess-a',
        sendAt: '2031-06-15T06:00:00.000Z',
        message: 'check CI',
        kind: ScheduledMessageKind.USER_SCHEDULED,
        createdAt: '2031-06-14T00:00:00.000Z',
        repeat: { frequency: ScheduledRepeatFrequency.DAILY, time: '07:45', timeZone: 'UTC' },
      },
    });
    chooseRepeat('scheduleSend.repeat.none');
    await act(async () => {
      fireEvent.click(screen.getByText('scheduleSend.updateSubmit'));
    });
    await waitFor(() => expect(sendMock).toHaveBeenCalled());
    const p = sendMock.mock.calls[0][1]!;
    expect(p.repeat).toBeNull();
    expect(typeof p.sendAt).toBe('string');
  });
});

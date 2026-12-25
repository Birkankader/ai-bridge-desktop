import { useEffect } from 'react';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import {
  ScheduledMessageKind,
  ScheduledRepeatFrequency,
  ScheduledRunStatus,
  type ScheduledMessage,
} from '@/shared';

// ── Mutable context read by the mocked hook ──────────────────────────────────
const state = {
  reservations: [] as ScheduledMessage[],
  panelOpen: true,
  editing: null as ScheduledMessage | null,
};
const openPanel = vi.fn();
const closePanel = vi.fn();
const cancel = vi.fn();
const startEdit = vi.fn();
const stopEdit = vi.fn();
const runNow = vi.fn();
const setPaused = vi.fn();

vi.mock('@/contexts/ScheduledMessagesContext', () => ({
  useScheduledMessages: () => ({
    reservations: state.reservations,
    panelOpen: state.panelOpen,
    openPanel,
    closePanel,
    cancel,
    runNow,
    setPaused,
    editing: state.editing,
    startEdit,
    stopEdit,
  }),
}));
const messageBox = { current: null as HTMLElement | null };
const takeKeyboard = () => messageBox.current?.focus();
vi.mock('@/contexts/ChatInputFocusContext', () => ({ useChatInputFocus: () => ({ takeKeyboard }) }));
vi.mock('@/i18n', () => ({
  useTranslation: () => ({
    t: (k: string, o?: Record<string, unknown>) => (o ? `${k} ${JSON.stringify(o)}` : k),
  }),
}));
// The edit overlay pulls in the popover (many contexts); stub it out — this
// suite covers the panel, not the popover internals. The stub takes the focus, as the popover does.
vi.mock('../../ChatInput/ScheduleSendPopover', () => ({
  ScheduleSendPopover: function Stub() {
    useEffect(() => screen.getByTestId('edit-popover').focus(), []);
    return <input data-testid="edit-popover" />;
  },
}));

import { ScheduledMessageEditOverlay, ScheduledMessagesPanel } from '../index';

function res(id: string, kind = ScheduledMessageKind.USER_SCHEDULED): ScheduledMessage {
  return {
    id,
    sessionId: 'sess-a',
    sendAt: '2031-01-01T09:30:00.000Z',
    message: `message ${id}`,
    kind,
    createdAt: '2030-12-31T00:00:00.000Z',
  };
}

beforeEach(() => {
  state.reservations = [];
  state.panelOpen = true;
  state.editing = null;
  openPanel.mockClear();
  closePanel.mockClear();
  cancel.mockClear();
  startEdit.mockClear();
  stopEdit.mockClear();
  runNow.mockClear();
  setPaused.mockClear();
});

describe('ScheduledMessagesPanel', () => {
  it('renders nothing when the panel is closed', () => {
    state.panelOpen = false;
    state.reservations = [res('r1')];
    const { container } = render(<ScheduledMessagesPanel />);
    expect(container.firstChild).toBeNull();
  });

  it('shows the empty state when there are no reservations', () => {
    state.reservations = [];
    render(<ScheduledMessagesPanel />);
    expect(screen.getByText('scheduledMessages.empty')).toBeInTheDocument();
  });

  it('lists reservations with their message text', () => {
    state.reservations = [res('r1'), res('r2')];
    render(<ScheduledMessagesPanel />);
    expect(screen.getByText('message r1')).toBeInTheDocument();
    expect(screen.getByText('message r2')).toBeInTheDocument();
  });

  it('Edit starts editing; Cancel cancels the reservation (USER_SCHEDULED)', () => {
    state.reservations = [res('r1')];
    render(<ScheduledMessagesPanel />);
    fireEvent.click(screen.getByTitle('scheduledMessages.edit'));
    expect(startEdit).toHaveBeenCalledWith(expect.objectContaining({ id: 'r1' }));
    fireEvent.click(screen.getByTitle('scheduledMessages.cancel'));
    expect(cancel).toHaveBeenCalledWith('r1');
  });

  it('hides Edit for AUTO_RESUME reservations (managed by the limit banner)', () => {
    state.reservations = [res('ar', ScheduledMessageKind.AUTO_RESUME)];
    render(<ScheduledMessagesPanel />);
    expect(screen.queryByTitle('scheduledMessages.edit')).toBeNull();
    // Cancel is still available.
    expect(screen.getByTitle('scheduledMessages.cancel')).toBeInTheDocument();
  });

  it('sorts reservations by soonest send time first', () => {
    const at = (id: string, iso: string): ScheduledMessage => ({ ...res(id), sendAt: iso });
    // Provided out of order; the panel should render them ascending by sendAt.
    state.reservations = [
      at('late', '2031-03-01T00:00:00.000Z'),
      at('soon', '2031-01-01T00:00:00.000Z'),
      at('mid', '2031-02-01T00:00:00.000Z'),
    ];
    render(<ScheduledMessagesPanel />);
    const order = screen.getAllByText(/^message (soon|mid|late)$/).map((el) => el.textContent);
    expect(order).toEqual(['message soon', 'message mid', 'message late']);
  });

  it('toggles the full message when the message text is clicked', () => {
    state.reservations = [res('r1')];
    render(<ScheduledMessagesPanel />);
    const msg = screen.getByText('message r1');
    // Collapsed by default (3-line clamp class present).
    expect(msg.className).toContain('line-clamp-3');
    fireEvent.click(msg);
    expect(msg.className).not.toContain('line-clamp-3');
    fireEvent.click(msg);
    expect(msg.className).toContain('line-clamp-3');
  });
});

describe('ScheduledMessagesPanel (repeating messages)', () => {
  function repeating(over: Partial<ScheduledMessage> = {}): ScheduledMessage {
    return {
      ...res('rep'),
      repeat: { frequency: ScheduledRepeatFrequency.WEEKDAYS, time: '09:00', timeZone: 'Europe/Istanbul' },
      ...over,
    };
  }

  it('shows how it repeats and the last run with its status', () => {
    state.reservations = [
      repeating({ lastRunAt: '2030-12-31T06:00:03.000Z', lastStatus: ScheduledRunStatus.NOT_SENT }),
    ];
    render(<ScheduledMessagesPanel />);
    expect(screen.getByText(/scheduledMessages\.repeat\.zone/)).toBeInTheDocument();
    expect(screen.getByText(/scheduledMessages\.repeat\.weekdays/)).toBeInTheDocument();
    expect(screen.getByText(/scheduledMessages\.lastRun/)).toHaveTextContent(
      'scheduledMessages.status.notSent',
    );
  });

  it('a one-off message shows neither a repeat nor a last run', () => {
    state.reservations = [res('r1')];
    render(<ScheduledMessagesPanel />);
    expect(screen.queryByText(/scheduledMessages\.repeat/)).not.toBeInTheDocument();
    expect(screen.queryByText(/scheduledMessages\.lastRun/)).not.toBeInTheDocument();
    expect(screen.queryByTitle('scheduledMessages.pause')).not.toBeInTheDocument();
  });

  it('Run now sends the reservation now, for a one-off and a repeating message alike', () => {
    state.reservations = [res('one'), repeating({ id: 'rep' })];
    render(<ScheduledMessagesPanel />);
    const buttons = screen.getAllByTitle('scheduledMessages.runNow');
    expect(buttons).toHaveLength(2);
    fireEvent.click(buttons[0]);
    fireEvent.click(buttons[1]);
    expect(runNow.mock.calls).toEqual([['one'], ['rep']]);
  });

  it('Pause pauses a repeating message and Resume resumes it', () => {
    state.reservations = [repeating()];
    const { unmount } = render(<ScheduledMessagesPanel />);
    fireEvent.click(screen.getByTitle('scheduledMessages.pause'));
    expect(setPaused).toHaveBeenCalledWith('rep', true);
    unmount();

    state.reservations = [repeating({ paused: true })];
    render(<ScheduledMessagesPanel />);
    fireEvent.click(screen.getByTitle('scheduledMessages.resume'));
    expect(setPaused).toHaveBeenCalledWith('rep', false);
  });

  it('a paused message says so instead of when it runs, with the reason after failures', () => {
    state.reservations = [
      repeating({ paused: true, pausedReason: 'failures', consecutiveFailures: 3 }),
    ];
    render(<ScheduledMessagesPanel />);
    expect(screen.getByText('scheduledMessages.paused')).toBeInTheDocument();
    expect(screen.getByText(/scheduledMessages\.pausedAfterFailures/)).toHaveTextContent('"count":3');
  });

  it('a paused message shows no stale run time, and says when its next run could not be worked out', () => {
    state.reservations = [repeating({ paused: true, pausedReason: 'no-next-run' })];
    render(<ScheduledMessagesPanel />);
    expect(screen.getByText('scheduledMessages.pausedNoNextRun')).toBeInTheDocument();
    expect(screen.queryByText(/^\d{4}-\d{2}-\d{2} /)).not.toBeInTheDocument();
  });

  it('gives the focus back to what had it, or to the message box when it opened with the chat', () => {
    const [opener, box] = ['button', 'div'].map((tag) => document.body.appendChild(document.createElement(tag)));
    box.tabIndex = 0;
    messageBox.current = box;
    try {
      opener.focus();
      const first = render(<ScheduledMessagesPanel />);
      expect(opener).not.toHaveFocus();
      state.panelOpen = false;
      first.rerender(<ScheduledMessagesPanel />);
      expect(opener).toHaveFocus();
      // On arrival nothing has the focus: the page the user came from is gone.
      opener.blur();
      state.panelOpen = true;
      first.rerender(<ScheduledMessagesPanel />);
      expect(box).not.toHaveFocus();
      state.panelOpen = false;
      first.rerender(<ScheduledMessagesPanel />);
      expect(box).toHaveFocus();
    } finally {
      messageBox.current = null;
      opener.remove();
      box.remove();
    }
  });

  it('gives the focus back to the row when its editor closes', () => {
    state.reservations = [res('r1')];
    const both = () => <><ScheduledMessagesPanel /><ScheduledMessageEditOverlay /></>;
    const { rerender } = render(both());
    const edit = screen.getByTitle('scheduledMessages.edit');
    edit.focus();
    state.editing = state.reservations[0];
    rerender(both());
    expect(screen.getByTestId('edit-popover')).toHaveFocus();
    state.editing = null;
    rerender(both());
    expect(edit).toHaveFocus();
  });

  it('a row that goes away hands focus back to the panel', () => {
    state.reservations = [res('r1')];
    const { rerender } = render(<ScheduledMessagesPanel />);
    const button = screen.getByTitle('scheduledMessages.cancel');
    button.focus();
    state.reservations = [];
    rerender(<ScheduledMessagesPanel />);
    expect(screen.getByRole('region', { name: 'scheduledMessages.title' })).toHaveFocus();
  });

  it('paused messages are listed after the ones that will run', () => {
    state.reservations = [
      repeating({ id: 'paused', message: 'paused one', paused: true, sendAt: '2030-01-01T00:00:00.000Z' }),
      res('later'),
    ];
    render(<ScheduledMessagesPanel />);
    const texts = screen.getAllByText(/^message |^paused one$/).map((el) => el.textContent);
    expect(texts).toEqual(['message later', 'paused one']);
  });

  it('an auto-resume reservation has neither Run now nor Pause', () => {
    state.reservations = [res('ar', ScheduledMessageKind.AUTO_RESUME)];
    render(<ScheduledMessagesPanel />);
    expect(screen.queryByTitle('scheduledMessages.runNow')).not.toBeInTheDocument();
  });
});

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { i18n } from '@/i18n';
import { IDLE_RECONNECT_STATUS, type ReconnectStatus } from '@/api/bridge/Connector';

let isConnected = false;
let reconnect: ReconnectStatus = IDLE_RECONNECT_STATUS;
const retryNow = vi.fn();
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ isConnected }) }));
vi.mock('@/hooks/useReconnectStatus', () => ({ useReconnectStatus: () => ({ status: reconnect, retryNow }) }));

import { ConnectionLostBanner, formatElapsed } from '../ConnectionLostBanner';

describe('formatElapsed', () => {
  it('shows minutes and two-digit seconds, and hours once there are any', () => {
    expect(formatElapsed(0)).toBe('0:00');
    expect(formatElapsed(42_900)).toBe('0:42');
    expect(formatElapsed(125_000)).toBe('2:05');
    expect(formatElapsed(3_725_000)).toBe('1:02:05');
  });
});

describe('ConnectionLostBanner', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    isConnected = false;
    reconnect = IDLE_RECONNECT_STATUS;
    retryNow.mockReset();
  });
  afterEach(async () => {
    vi.useRealTimers();
    await act(() => i18n.changeLanguage('en'));
  });

  it('counts the time since the connection was lost', () => {
    render(<ConnectionLostBanner />);
    expect(screen.getByTestId('connection-lost-elapsed').textContent).toBe('0:00');

    act(() => vi.advanceTimersByTime(65_000));

    expect(screen.getByTestId('connection-lost-elapsed').textContent).toBe('1:05');
  });

  it('starts from zero again after a reconnect', () => {
    const { rerender } = render(<ConnectionLostBanner />);
    act(() => vi.advanceTimersByTime(30_000));

    isConnected = true;
    rerender(<ConnectionLostBanner />);
    expect(screen.queryByTestId('connection-lost-elapsed')).toBeNull();

    isConnected = false;
    rerender(<ConnectionLostBanner />);
    expect(screen.getByTestId('connection-lost-elapsed').textContent).toBe('0:00');
  });

  describe('reconnect countdown', () => {
    it('says when the next attempt comes and counts down', () => {
      reconnect = { attempt: 1, nextAttemptAt: Date.now() + 4_000, connecting: false };
      render(<ConnectionLostBanner />);

      expect(screen.getByText('Backend disconnected. Next try in 4s')).toBeInTheDocument();

      act(() => vi.advanceTimersByTime(1_500));

      expect(screen.getByText('Backend disconnected. Next try in 3s')).toBeInTheDocument();
    });

    it('never shows zero seconds while an attempt is still scheduled', () => {
      reconnect = { attempt: 1, nextAttemptAt: Date.now() + 400, connecting: false };
      render(<ConnectionLostBanner />);

      expect(screen.getByText('Backend disconnected. Next try in 1s')).toBeInTheDocument();

      act(() => vi.advanceTimersByTime(2_000)); // the schedule is overdue, the status has not moved yet

      expect(screen.getByText('Backend disconnected. Next try in 1s')).toBeInTheDocument();
    });

    it('shows the new delay straight away when a fresh retry is scheduled', () => {
      reconnect = { attempt: 1, nextAttemptAt: Date.now() + 1_000, connecting: false };
      const { rerender } = render(<ConnectionLostBanner />);
      act(() => vi.advanceTimersByTime(700)); // between two ticks of the 500 ms interval

      reconnect = { attempt: 2, nextAttemptAt: Date.now() + 2_000, connecting: false };
      rerender(<ConnectionLostBanner />);

      expect(screen.getByText('Backend disconnected. Next try in 2s')).toBeInTheDocument();
    });

    it('shows "Reconnecting" while an attempt is in flight, and the button cannot be pressed', () => {
      reconnect = { attempt: 2, nextAttemptAt: null, connecting: true };
      render(<ConnectionLostBanner />);

      expect(screen.getByText(/^Backend disconnected\. Reconnecting/)).toBeInTheDocument();
      expect(screen.queryByText(/Next try in/)).toBeNull();
      expect(screen.getByRole('button', { name: 'Retry now' })).toBeDisabled();
    });

    it('shows "Reconnecting" when nothing is scheduled', () => {
      render(<ConnectionLostBanner />);

      expect(screen.getByText(/^Backend disconnected\. Reconnecting/)).toBeInTheDocument();
    });

    it('prefers the offline message to the countdown', () => {
      reconnect = { attempt: 1, nextAttemptAt: Date.now() + 4_000, connecting: false };
      const online = vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(false);
      try {
        render(<ConnectionLostBanner />);

        expect(screen.getByText(/^No internet connection/)).toBeInTheDocument();
        expect(screen.queryByText(/Next try in/)).toBeNull();
      } finally {
        online.mockRestore();
      }
    });
  });

  describe('Retry now', () => {
    it('asks the connection to retry immediately', () => {
      reconnect = { attempt: 3, nextAttemptAt: Date.now() + 8_000, connecting: false };
      render(<ConnectionLostBanner />);

      const button = screen.getByRole('button', { name: 'Retry now' });
      expect(button).toBeEnabled();
      fireEvent.click(button);

      expect(retryNow).toHaveBeenCalledOnce();
    });

    it('is offered whenever the backend is unreachable', () => {
      render(<ConnectionLostBanner />);

      expect(screen.getByRole('button', { name: 'Retry now' })).toBeEnabled();
    });

    it('shows neither banner nor button while connected', () => {
      isConnected = true;
      reconnect = { attempt: 0, nextAttemptAt: null, connecting: false };
      render(<ConnectionLostBanner />);

      expect(screen.queryByRole('button', { name: 'Retry now' })).toBeNull();
      expect(screen.queryByText(/Backend disconnected/)).toBeNull();
    });
  });

  it('follows the interface language', async () => {
    reconnect = { attempt: 1, nextAttemptAt: Date.now() + 4_000, connecting: false };
    await act(() => i18n.changeLanguage('tr'));
    render(<ConnectionLostBanner />);

    expect(screen.queryByRole('button', { name: 'Retry now' })).toBeNull();
    expect(screen.getByRole('button', { name: i18n.t('chat:connectionLost.retryNow', { lng: 'tr' }) })).toBeInTheDocument();
    expect(screen.queryByText(/Next try in/)).toBeNull();
    expect(screen.getByText(i18n.t('chat:connectionLost.retryingIn', { lng: 'tr', seconds: 4 }))).toBeInTheDocument();
  });
});

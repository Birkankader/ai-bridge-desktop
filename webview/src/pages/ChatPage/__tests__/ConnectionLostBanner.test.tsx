import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render, screen } from '@testing-library/react';

let isConnected = false;
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ isConnected }) }));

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
  });
  afterEach(() => vi.useRealTimers());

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
});

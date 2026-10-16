import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render, screen } from '@testing-library/react';
import { i18n } from '@/i18n';
import { StreamingIndicator } from '..';
import { RecoveryIndicator } from '../RecoveryIndicator';
import { PANEL_VISIBILITY_EVENT } from '../../performance/usePageActivity';

type PanelWindow = Window & { __AI_BRIDGE_PANEL_VISIBLE__?: boolean };

function setPanelVisible(visible: boolean | undefined) {
  act(() => {
    (window as PanelWindow).__AI_BRIDGE_PANEL_VISIBLE__ = visible;
    window.dispatchEvent(new Event(PANEL_VISIBILITY_EVENT));
  });
}

const label = (container: HTMLElement) => container.querySelector('.ai-bridge-thinking__label');

describe('StreamingIndicator', () => {
  beforeEach(async () => {
    await i18n.changeLanguage('en');
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
    setPanelVisible(undefined);
  });

  it('says it is thinking, in the active language, instead of a random verb', async () => {
    vi.useRealTimers();
    await i18n.changeLanguage('tr');
    try {
      const { container } = render(<StreamingIndicator />);
      expect(screen.getByRole('status')).toHaveAccessibleName('Düşünüyor');
      expect(label(container)).toHaveTextContent('Düşünüyor…');
    } finally {
      await i18n.changeLanguage('en');
    }
  });

  it('pulses smoothly, blinks in two steps in low resource mode and stays still in a hidden panel', () => {
    const smooth = render(<StreamingIndicator />);
    expect(label(smooth.container)).toHaveAttribute('data-motion', 'smooth');
    const steps = render(<StreamingIndicator lowResource />);
    expect(label(steps.container)).toHaveAttribute('data-motion', 'steps');
    setPanelVisible(false);
    expect(label(smooth.container)).not.toHaveAttribute('data-motion');
    expect(label(steps.container)).not.toHaveAttribute('data-motion');
  });

  it('shows the elapsed time once a reply takes a while, and recovers it after the panel was hidden', () => {
    render(<StreamingIndicator lowResource />);
    act(() => { vi.advanceTimersByTime(1000); });
    expect(screen.queryByText('1s')).toBeNull();
    act(() => { vi.advanceTimersByTime(1000); });
    expect(screen.getByText('2s')).toBeInTheDocument();
    setPanelVisible(false);
    act(() => { vi.advanceTimersByTime(63000); });
    setPanelVisible(true);
    expect(screen.getByText('1m 05s')).toBeInTheDocument();
  });

  it('shows a detail next to a custom label without counting time', () => {
    render(<StreamingIndicator label="Waiting" detail="attempt 2/8" showElapsed={false} />);
    act(() => { vi.advanceTimersByTime(5000); });
    expect(screen.getByRole('status')).toHaveAccessibleName('Waiting');
    expect(screen.getByText('attempt 2/8')).toBeInTheDocument();
  });
});

describe('RecoveryIndicator', () => {
  beforeEach(async () => {
    await i18n.changeLanguage('en');
    vi.useFakeTimers();
  });
  afterEach(() => vi.useRealTimers());

  it('counts down to the next attempt of a dropped connection and shows which attempt it is', () => {
    render(<RecoveryIndicator status={{ phase: 'waiting', kind: 'network', attempt: 2, maxAttempts: 8, retryAt: Date.now() + 4000 }} />);
    expect(screen.getByText('Connection lost — continuing automatically in 4s…')).toBeInTheDocument();
    expect(screen.getByText('attempt 2/8')).toBeInTheDocument();
    act(() => { vi.advanceTimersByTime(1000); });
    expect(screen.getByText('Connection lost — continuing automatically in 3s…')).toBeInTheDocument();
  });

  it('names provider failures, the resume itself and compaction', () => {
    const { rerender } = render(<RecoveryIndicator status={{ phase: 'waiting', kind: 'server', attempt: 1, maxAttempts: 6, retryAt: Date.now() + 5000 }} />);
    expect(screen.getByText('Claude is temporarily unavailable — continuing automatically in 5s…')).toBeInTheDocument();
    rerender(<RecoveryIndicator status={{ phase: 'continuing', kind: 'server', attempt: 1, maxAttempts: 6 }} />);
    expect(screen.getByText('Resuming where it left off…')).toBeInTheDocument();
    rerender(<RecoveryIndicator status={{ phase: 'waiting', kind: 'context', attempt: 1, retryAt: Date.now() + 2000 }} />);
    expect(screen.getByText('Temporary error — continuing automatically in 2s…')).toBeInTheDocument();
    expect(screen.queryByText(/attempt/)).toBeNull();
    rerender(<RecoveryIndicator status={{ phase: 'compacting', attempt: 1 }} />);
    expect(screen.getByText('Compacting the conversation…')).toBeInTheDocument();
  });
});

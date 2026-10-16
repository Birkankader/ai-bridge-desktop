import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { i18n } from '@/i18n';
import { ApiRecoveryStoppedError } from '@/hooks/apiRecoveryStoppedError';

const state = vi.hoisted(() => ({
  error: null as Error | null,
  isBusy: false,
  isConnected: true as boolean | null,
  continue: vi.fn(),
  clearError: vi.fn(),
}));

vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({
    error: state.error, authDiagnosis: null, isBusy: state.isBusy,
    continue: state.continue, clearError: state.clearError,
  }),
}));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ isConnected: state.isConnected }),
}));

import { StreamErrorBanner } from '..';

describe('StreamErrorBanner', () => {
  beforeEach(async () => {
    await i18n.changeLanguage('en');
    state.error = null;
    state.isBusy = false;
    state.isConnected = true;
    state.continue.mockReset();
    state.clearError.mockReset();
  });

  it('says retries stopped, that nothing was lost, and continues the reply on request', () => {
    state.error = new ApiRecoveryStoppedError('Automatic retry stopped after 8 attempts.', 'network');
    render(<StreamErrorBanner />);
    expect(screen.getByRole('alert')).toHaveTextContent('The connection problem persists; automatic retries stopped.');
    expect(screen.getByRole('alert')).toHaveTextContent('Your conversation is preserved.');
    expect(screen.queryByText(/after 8 attempts/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Continue where it left off' }));
    expect(state.continue).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole('button', { name: 'Dismiss' }));
    expect(state.clearError).toHaveBeenCalledOnce();
  });

  it('does not offer to continue while a task runs or the backend is unreachable', () => {
    state.error = new ApiRecoveryStoppedError('stopped', 'server');
    state.isBusy = true;
    const { rerender } = render(<StreamErrorBanner />);
    expect(screen.getByRole('button', { name: 'Continue where it left off' })).toBeDisabled();
    state.isBusy = false;
    state.isConnected = false;
    rerender(<StreamErrorBanner />);
    expect(screen.getByRole('button', { name: 'Continue where it left off' })).toBeDisabled();
  });

  it('titles process failures, keeps their detail and can be dismissed', () => {
    state.error = new Error('Service error: CLI_EXIT_ERROR - Error: spawn EACCES');
    render(<StreamErrorBanner />);
    expect(screen.getByText('Claude CLI stopped unexpectedly')).toBeInTheDocument();
    expect(screen.getByText('Error: spawn EACCES')).toBeInTheDocument();
    expect(screen.queryByText(/Service error/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Dismiss' }));
    expect(state.clearError).toHaveBeenCalledOnce();
  });

  it('shows other errors verbatim', () => {
    state.error = new Error('Queue is full');
    render(<StreamErrorBanner />);
    expect(screen.getByText('Queue is full')).toBeVisible();
  });
});

import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TunnelStatusNotice } from '../index';

const mocks = vi.hoisted(() => ({ openUrl: vi.fn() }));
vi.mock('@/adapters', () => ({ getAdapter: () => ({ openUrl: mocks.openUrl }) }));

const baseProps = {
  cloudflaredAvailable: true,
  tunnelEnabled: false,
  tunnelLoading: false,
  installing: false,
  awaitingInstallConsent: false,
  error: null,
  errorCode: null,
  onRetry: vi.fn(),
  onConfirmInstall: vi.fn(),
  onCancelInstall: vi.fn(),
};

const clipboardDescriptor = Object.getOwnPropertyDescriptor(navigator, 'clipboard');

beforeEach(() => {
  vi.clearAllMocks();
  mocks.openUrl.mockResolvedValue(undefined);
});

afterEach(() => {
  if (clipboardDescriptor) Object.defineProperty(navigator, 'clipboard', clipboardDescriptor);
  else delete (navigator as unknown as Record<string, unknown>).clipboard;
  vi.restoreAllMocks();
});

describe('TunnelStatusNotice', () => {
  it('shows the translated title for a failed stop and "Try again" calls onRetry', () => {
    render(<TunnelStatusNotice {...baseProps} error="boom" errorCode="stop-failed" />);
    expect(screen.getByText('Couldn’t stop the tunnel')).toBeInTheDocument();
    expect(screen.getByText('The tunnel may still be running. Try again.')).toBeInTheDocument();
    // The raw transport message is not user text.
    expect(screen.queryByText('boom')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(baseProps.onRetry).toHaveBeenCalledTimes(1);
  });

  it.each([
    ['status-failed', 'Couldn’t read the tunnel status'],
    ['sleep-failed', 'Couldn’t change sleep prevention'],
    ['pairing-failed', 'Couldn’t create a pairing code'],
  ] as const)('shows the guidance for %s', (errorCode, title) => {
    render(<TunnelStatusNotice {...baseProps} error="x" errorCode={errorCode} />);
    expect(screen.getByText(title)).toBeInTheDocument();
  });

  it('copies the manual install command through the clipboard when cloudflared is missing', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    render(<TunnelStatusNotice {...baseProps} error="x" errorCode="cloudflared-missing" />);

    fireEvent.click(screen.getByRole('button', { name: 'Copy command' }));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith('brew install cloudflared'));
  });

  it('does not throw when the clipboard API does not exist', async () => {
    Object.defineProperty(navigator, 'clipboard', { value: undefined, configurable: true });
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    render(<TunnelStatusNotice {...baseProps} error="x" errorCode="cloudflared-missing" />);

    expect(() => fireEvent.click(screen.getByRole('button', { name: 'Copy command' }))).not.toThrow();
    await waitFor(() => expect(consoleError).toHaveBeenCalled());
  });

  it('does not leave an unhandled rejection when opening the install guide fails', async () => {
    const failure = new Error('no browser');
    mocks.openUrl.mockRejectedValue(failure);
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    render(<TunnelStatusNotice {...baseProps} error="x" errorCode="cloudflared-missing" />);

    fireEvent.click(screen.getByRole('button', { name: 'Install guide' }));
    await waitFor(() => expect(consoleError).toHaveBeenCalledWith('[TunnelStatusNotice] openUrl failed', failure));
  });

  it('keeps the install-consent prompt for a missing cloudflared', () => {
    render(<TunnelStatusNotice {...baseProps} cloudflaredAvailable={false} awaitingInstallConsent />);
    fireEvent.click(screen.getByRole('button', { name: 'Install & enable' }));
    expect(baseProps.onConfirmInstall).toHaveBeenCalledTimes(1);
  });

  it('renders nothing when there is nothing to report', () => {
    const { container } = render(<TunnelStatusNotice {...baseProps} />);
    expect(container).toBeEmptyDOMElement();
  });
});

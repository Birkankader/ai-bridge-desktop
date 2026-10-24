import { render } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { TunnelSettings } from '../index';

const mocks = vi.hoisted(() => ({ status: {} as Record<string, unknown>, issuePairing: vi.fn() }));

vi.mock('@/hooks', () => ({ useTunnelStatus: () => mocks.status }));
vi.mock('@/components/TunnelStatusNotice', () => ({ TunnelStatusNotice: () => null }));

const runningTunnel = () => ({
  tunnelEnabled: true,
  tunnelUrl: 'https://x',
  tunnelLoading: false,
  pairUrl: null,
  pairLoading: false,
  issuePairing: mocks.issuePairing,
  cloudflaredAvailable: true,
  awaitingInstallConsent: false,
  installing: false,
  preventSleep: false,
  sleepLoading: false,
  error: null,
  errorCode: null,
  handleTunnelToggle: vi.fn(),
  handleSleepToggle: vi.fn(),
  confirmInstallAndStart: vi.fn(),
  cancelInstall: vi.fn(),
  retryTunnel: vi.fn(),
});

beforeEach(() => {
  vi.clearAllMocks();
  mocks.issuePairing.mockResolvedValue(undefined);
  mocks.status = runningTunnel();
});

describe('Tunnel settings pairing', () => {
  it('issues a pairing code once the tunnel is up', () => {
    render(<TunnelSettings />);
    expect(mocks.issuePairing).toHaveBeenCalledTimes(1);
  });

  it('does not issue a new code while the last attempt is still a pairing failure', () => {
    mocks.status = { ...runningTunnel(), error: 'x', errorCode: 'pairing-failed' };
    const view = render(<TunnelSettings />);
    view.rerender(<TunnelSettings />);
    expect(mocks.issuePairing).not.toHaveBeenCalled();
  });

  it('issues again once the pairing failure has been cleared', () => {
    mocks.status = { ...runningTunnel(), error: 'x', errorCode: 'pairing-failed' };
    const view = render(<TunnelSettings />);
    mocks.status = runningTunnel();
    view.rerender(<TunnelSettings />);
    expect(mocks.issuePairing).toHaveBeenCalledTimes(1);
  });
});

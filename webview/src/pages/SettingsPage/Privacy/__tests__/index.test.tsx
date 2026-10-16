import { describe, it, expect, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { PrivacySettings } from '../index';
import { AboutSettings } from '../../About';
import { ReleasesSettings } from '../../Releases';
import { VoiceSection } from '../../General/VoiceSection';
import { SETTINGS_SUB_ROUTES, Route } from '@/router/routes';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send, isConnected: true }),
}));
vi.mock('@/hooks/useVersionInfo', () => ({
  useVersionInfo: () => ({ pluginVersion: '1.0.0', cliVersion: '2.0.0', refresh: vi.fn(), isLoading: false }),
}));
vi.mock('../../About/CliUpdateControl', () => ({ CliUpdateControl: () => null }));

describe('independent local settings', () => {
  it('explains local data and configured provider connections without requesting hosted consent', () => {
    render(<PrivacySettings />);
    expect(screen.getByText(/stores its settings, drafts, bookmarks/)).toBeInTheDocument();
    expect(screen.getByText(/Messages, selected files and tool requests/)).toBeInTheDocument();
    expect(screen.getByText(/does not send product telemetry/)).toBeInTheDocument();
    expect(screen.queryByRole('switch')).toBeNull();
    expect(screen.queryByRole('link')).toBeNull();
    expect(send).not.toHaveBeenCalled();
  });

  it('identifies the owner and explains the license without hosted links', () => {
    render(<AboutSettings />);
    expect(screen.getByText('Birkan Kader')).toBeInTheDocument();
    expect(screen.getByText('AI Bridge')).toBeInTheDocument();
    expect(screen.getByText('License')).toBeInTheDocument();
    expect(screen.getByText(/without warranty/)).toBeInTheDocument();
    expect(screen.getByText(/GNU AGPL v3/)).toBeInTheDocument();
    expect(screen.queryByRole('link')).toBeNull();
    expect(send).not.toHaveBeenCalled();
  });

  it('documents local ZIP updates without probing a release or installer service', () => {
    render(<ReleasesSettings />);
    expect(screen.getByText(/Install Plugin from Disk/)).toBeInTheDocument();
    expect(screen.getByText(/official Claude CLI/)).toBeInTheDocument();
    expect(screen.queryByRole('button')).toBeNull();
    expect(screen.queryByRole('link')).toBeNull();
    expect(send).not.toHaveBeenCalled();
  });

  it('does not offer an unsupported voice package installation', () => {
    render(<VoiceSection />);
    expect(screen.getByText(/Voice input is unavailable/)).toBeInTheDocument();
    expect(screen.getByText(/operating system’s dictation/)).toBeInTheDocument();
    expect(screen.queryByRole('button')).toBeNull();
    expect(screen.queryByRole('switch')).toBeNull();
    expect(send).not.toHaveBeenCalled();
  });

  it('keeps three office settings destinations without account or hosted sponsorship screens', () => {
    expect(SETTINGS_SUB_ROUTES).toEqual([Route.SETTINGS_GENERAL, Route.SETTINGS_APPEARANCE, Route.SETTINGS_CLI]);
    expect(SETTINGS_SUB_ROUTES.some((route) => String(route).includes('sponsor'))).toBe(false);
    expect(Object.keys(Route)).not.toContain('SETTINGS_SPONSOR');
  });
});

import { describe, it, expect, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { PrivacySection } from '../PrivacySection';
import { AboutAppSection } from '../AboutAppSection';
import { Route } from '@/router/routes';
import { SETTINGS_CATEGORIES } from '../../catalog';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send, isConnected: true }),
}));

describe('independent local settings', () => {
  it('explains local data and configured provider connections without requesting hosted consent', () => {
    render(<PrivacySection />);
    expect(screen.getByRole('heading', { name: 'Privacy' })).toBeInTheDocument();
    expect(screen.getByText(/stores its settings, drafts, bookmarks/)).toBeInTheDocument();
    expect(screen.getByText(/Messages, selected files and tool requests/)).toBeInTheDocument();
    expect(screen.getByText(/does not send product telemetry/)).toBeInTheDocument();
    // The one request AI Bridge makes of its own, and how to stop it.
    expect(screen.getByText(/asks GitHub \(github\.com\) for the latest version number once/)).toBeInTheDocument();
    expect(screen.getByText(/the song comes from YouTube \(youtube-nocookie\.com\)/)).toBeInTheDocument();
    expect(screen.queryByText(/automatic plugin update service/)).toBeNull();
    expect(screen.queryByRole('switch')).toBeNull();
    expect(screen.queryByRole('link')).toBeNull();
    expect(send).not.toHaveBeenCalled();
  });

  it('identifies the owner and explains the license without hosted links', () => {
    render(<AboutAppSection />);
    expect(screen.getByText('Birkan Kader')).toBeInTheDocument();
    expect(screen.getByText('AI Bridge')).toBeInTheDocument();
    expect(screen.getByText('License')).toBeInTheDocument();
    expect(screen.getByText(/without warranty/)).toBeInTheDocument();
    expect(screen.getByText(/GNU AGPL v3/)).toBeInTheDocument();
    expect(screen.queryByRole('link')).toBeNull();
    expect(send).not.toHaveBeenCalled();
  });

  it('has no account or hosted sponsorship screens', () => {
    expect(SETTINGS_CATEGORIES.some((category) => /account|sponsor/i.test(category.id))).toBe(false);
    expect(Object.keys(Route)).not.toContain('SETTINGS_SPONSOR');
  });
});

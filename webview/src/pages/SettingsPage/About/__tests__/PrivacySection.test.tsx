import { describe, it, expect, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { PrivacySection } from '../PrivacySection';
import { AboutAppSection } from '../AboutAppSection';
import { Route } from '@/router/routes';
import { OPEN_GUIDE_EVENT } from '@/utils/openGuide';
import { SETTINGS_CATEGORIES } from '../../catalog';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send, isConnected: true }),
}));

describe('independent local settings', () => {
  it('promises no telemetry in sight and says what goes where once its list is opened', () => {
    render(<PrivacySection />);
    expect(screen.getByRole('heading', { name: 'Privacy' })).toBeInTheDocument();
    expect(screen.getByText(/sends no product telemetry or error reports by itself/)).toBeInTheDocument();
    expect(screen.queryByText('Model provider')).toBeNull();

    const fold = screen.getByRole('button', { name: 'What goes where' });
    expect(fold).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(fold);
    const said = (label: string) => screen.getByText(label).nextElementSibling?.textContent;
    expect(said('Kept on this computer')).toMatch(/^Settings, chats, drafts, notes, memory and logs/);
    // Kept here, and still sent with a chat: the list must not promise otherwise.
    expect(said('Model provider')).toMatch(/^Your messages, the agent's memory.*go to the provider you connect/);
    // What a chosen embedding model reads is sent without a chat asking for it.
    expect(said('Model provider')).toMatch(/With an embedding model chosen, so do the project's source files/);
    expect(said('Web search')).toMatch(/go(es)? to the search services in Settings › Tools & MCP servers/);
    // What the office's own notice names, the calendar included.
    expect(said('Office')).toMatch(/at your computer, when your meeting in classic Outlook ends.*YouTube \(youtube-nocookie\.com\)/);
    // The one request AI Bridge makes of its own, and how to stop it.
    expect(said('Updates')).toMatch(/GitHub \(github\.com\) is asked for the latest version.*Turn either off on this page/);
    expect(screen.queryByRole('switch')).toBeNull();
    expect(screen.queryByRole('link')).toBeNull();
    expect(send).not.toHaveBeenCalled();
  });

  it('opens the Guide from its Help row', () => {
    const opened = vi.fn();
    window.addEventListener(OPEN_GUIDE_EVENT, opened);
    render(<AboutAppSection />);
    fireEvent.click(screen.getByRole('button', { name: 'Open the guide' }));
    window.removeEventListener(OPEN_GUIDE_EVENT, opened);
    expect(opened).toHaveBeenCalledOnce();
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

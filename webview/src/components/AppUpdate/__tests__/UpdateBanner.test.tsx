import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { ContextType } from 'react';
import { MessageType } from '@/shared';

/** The top banner that offers a newer AI Bridge: text, the two buttons, progress, and a stop. */

type Handler = (message: { payload?: unknown }) => void;
const handlers = new Map<string, Set<Handler>>();
const send = vi.fn();
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({
    isConnected: true,
    send,
    subscribe: (type: string, handler: Handler) => {
      if (!handlers.has(type)) handlers.set(type, new Set());
      handlers.get(type)!.add(handler);
      return () => handlers.get(type)!.delete(handler);
    },
  }),
}));

import { AppUpdateProvider } from '@/contexts/AppUpdateContext';
import { UpdateBanner } from '../UpdateBanner';
import { SettingsContext } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';

/** What the window sent of one type (the ask for what is known is a CHECK_FOR_UPDATE of its own). */
const sent = (type: MessageType) => send.mock.calls.filter(([sentType]) => sentType === type);

const push = (type: MessageType, payload: unknown) =>
  act(() => { handlers.get(type)?.forEach((handler) => handler({ payload })); });

const UPDATE = { version: '0.14.0', currentVersion: '0.13.0' };

const mount = () => render(<AppUpdateProvider><UpdateBanner /></AppUpdateProvider>);

beforeEach(() => {
  handlers.clear();
  send.mockReset();
  sessionStorage.clear();
});
afterEach(cleanup);

describe('UpdateBanner', () => {
  it('draws nothing while no update is known, and nothing without the provider', () => {
    mount();
    expect(screen.queryByTestId('update-banner')).toBeNull();
    cleanup();
    render(<UpdateBanner />);
    expect(screen.queryByTestId('update-banner')).toBeNull();
  });

  it('offers the update by version, and downloads nothing until the button is clicked', () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);

    expect(screen.getByRole('status')).toHaveTextContent('AI Bridge 0.14.0 is available');
    expect(screen.getByRole('button', { name: 'Install and restart' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Dismiss' })).toBeInTheDocument();
    expect(sent(MessageType.INSTALL_UPDATE)).toHaveLength(0);
  });

  it('says the update installs by itself when idle, as the default does', () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    expect(screen.getByRole('status')).toHaveTextContent('AI Bridge 0.14.0 is available. It installs by itself when AI Bridge is idle.');
  });

  it('offers only the version once automatic installs are turned off', () => {
    const settings = { settings: { [SettingKey.AUTO_INSTALL_UPDATES]: false } } as unknown as ContextType<typeof SettingsContext>;
    render(
      <SettingsContext.Provider value={settings}>
        <AppUpdateProvider><UpdateBanner /></AppUpdateProvider>
      </SettingsContext.Provider>,
    );
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    expect(screen.getByRole('status')).toHaveTextContent('AI Bridge 0.14.0 is available');
    expect(screen.getByRole('status')).not.toHaveTextContent('by itself');
  });

  it('"Install and restart" sends INSTALL_UPDATE once', () => {
    send.mockResolvedValue({ status: 'ok' });
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);

    fireEvent.click(screen.getByRole('button', { name: 'Install and restart' }));
    expect(sent(MessageType.INSTALL_UPDATE)).toHaveLength(1);
  });

  it('shows the download and takes both buttons away while the app is about to restart', async () => {
    send.mockResolvedValue({ status: 'ok' });
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Install and restart' })); });
    expect(screen.getByRole('status')).toHaveTextContent('Starting the update');

    push(MessageType.UPDATE_PROGRESS, { downloaded: 25, total: 100 });
    expect(screen.getByRole('status')).toHaveTextContent('Downloading AI Bridge 0.14.0… 25%');
    expect(screen.getByRole('progressbar')).toHaveValue(25);
    expect(screen.queryByRole('button')).toBeNull();

    push(MessageType.UPDATE_PROGRESS, { downloaded: 100 });
    expect(screen.getByRole('status')).toHaveTextContent('Downloading AI Bridge 0.14.0…');
    expect(screen.getByRole('status')).not.toHaveTextContent('%');

    push(MessageType.UPDATE_PROGRESS, { phase: 'installing' });
    expect(screen.getByRole('status')).toHaveTextContent('Installing AI Bridge 0.14.0. It restarts when it is done.');
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('says "a reply is running" on busy and lets the user try again', async () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    send.mockResolvedValueOnce({ status: 'busy', reason: 'reply' });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Install and restart' })); });

    expect(screen.getByRole('status')).toHaveTextContent('A reply is running. Try again when it finishes.');
    send.mockResolvedValueOnce({ status: 'ok' });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Install and restart' })); });
    expect(sent(MessageType.INSTALL_UPDATE)).toHaveLength(2);
    // The retry is a plain install: it never gives anything up.
    expect(sent(MessageType.INSTALL_UPDATE)[1]).toEqual([MessageType.INSTALL_UPDATE]);
  });

  it.each([
    ['cliUpdate', 'Claude Code is being updated. Try again when that has finished.'],
    ['harnessInstall', 'An agent harness is being installed. Try again when that has finished.'],
    ['mcpSignIn', 'An MCP server sign-in is waiting for you. Finish or cancel it, then try again.'],
    ['rewind', 'Files are being restored. Try again when that has finished.'],
    ['mcpConfig', 'An MCP server setting is being saved. Try again when that has finished.'],
  ] as const)('names %s as the reason, and offers no way to override it', async (reason, text) => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    send.mockResolvedValueOnce({ status: 'busy', reason });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Install and restart' })); });

    expect(screen.getByRole('status')).toHaveTextContent(text);
    expect(screen.queryByRole('button', { name: 'Install anyway' })).toBeNull();
    // A plain retry, once the work is done.
    send.mockResolvedValueOnce({ status: 'ok' });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Install and restart' })); });
    expect(sent(MessageType.INSTALL_UPDATE)[1]).toEqual([MessageType.INSTALL_UPDATE]);
  });

  it('says how many background tasks will be stopped and offers "Install anyway", which gives them up', async () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    send.mockResolvedValueOnce({ status: 'busy', reason: 'backgroundTasks', count: 3 });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Install and restart' })); });

    expect(screen.getByRole('status')).toHaveTextContent('3 background tasks will be stopped.');
    // The one primary action is the one that stops them.
    expect(screen.queryByRole('button', { name: 'Install and restart' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Dismiss' })).toBeInTheDocument();

    send.mockResolvedValueOnce({ status: 'ok' });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Install anyway' })); });
    expect(sent(MessageType.INSTALL_UPDATE)).toHaveLength(2);
    expect(sent(MessageType.INSTALL_UPDATE)[1]).toEqual([MessageType.INSTALL_UPDATE, { allowBackgroundTasks: true }]);
    expect(screen.getByRole('status')).toHaveTextContent('Starting the update');
  });

  it('says "1 background task" for one, and follows the same stop when the host pushes it', () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    push(MessageType.UPDATE_PROGRESS, { phase: 'busy', reason: 'backgroundTasks', count: 1 });

    expect(screen.getByRole('status')).toHaveTextContent('1 background task will be stopped.');
    expect(screen.getByRole('button', { name: 'Install anyway' })).toBeInTheDocument();
  });

  it('asks again plainly when "Install anyway" meets a reply that started meanwhile', async () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    push(MessageType.UPDATE_PROGRESS, { phase: 'busy', reason: 'backgroundTasks', count: 2 });
    send.mockResolvedValueOnce({ status: 'busy', reason: 'reply' });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Install anyway' })); });

    expect(screen.getByRole('status')).toHaveTextContent('A reply is running. Try again when it finishes.');
    expect(screen.queryByRole('button', { name: 'Install anyway' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Install and restart' })).toBeInTheDocument();
  });

  it('says why a download failed and offers the button again', () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    push(MessageType.UPDATE_PROGRESS, { phase: 'failed', error: 'signature does not match' });

    expect(screen.getByRole('status')).toHaveTextContent('The update could not be installed: signature does not match');
    expect(screen.getByRole('button', { name: 'Install and restart' })).toBeInTheDocument();
  });

  it('hides for a dismissed version and comes back for a newer one', () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    fireEvent.click(screen.getByRole('button', { name: 'Dismiss' }));
    expect(screen.queryByTestId('update-banner')).toBeNull();
    expect(sent(MessageType.INSTALL_UPDATE)).toHaveLength(0);

    push(MessageType.UPDATE_AVAILABLE, { ...UPDATE, version: '0.15.0' });
    expect(screen.getByRole('status')).toHaveTextContent('AI Bridge 0.15.0 is available');
  });
});

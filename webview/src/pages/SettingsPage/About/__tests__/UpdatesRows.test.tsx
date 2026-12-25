import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';
import { SettingKey } from '@/types/settings';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

/**
 * Settings > Updates & about, updates: the version with how the last check ended under it, whoever asked for it (up
 * to date, an update, no feed, a failure), its "Check for updates", the way an install that was started
 * shows there, and the switches for the check at start-up and for installing by itself when idle.
 */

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

let settings: Record<string, unknown>;
let scope: 'global' | 'project';
const updateSettingWithScope = vi.fn();
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ settings, scope, updateSettingWithScope }),
  useSettingsOrNull: () => ({ settings, scope, updateSettingWithScope, overrides: [] }),
}));

import { AppUpdateProvider } from '@/contexts/AppUpdateContext';
import { CheckForUpdatesOnStartRow } from '../CheckForUpdatesOnStartRow';
import { AutoInstallUpdatesRow } from '../AutoInstallUpdatesRow';
import { CheckForUpdatesRow } from '../CheckForUpdatesRow';

const push = (type: MessageType, payload: unknown) =>
  act(() => { handlers.get(type)?.forEach((handler) => handler({ payload })); });

const UPDATE = { version: '0.14.0', currentVersion: '0.13.0' };

/** What the host answers; a test replaces the entries it cares about. */
let answers: Record<string, unknown>;

function mount() {
  return render(
    <AppUpdateProvider>
      <CheckForUpdatesRow />
      <AutoInstallUpdatesRow />
      <CheckForUpdatesOnStartRow />
    </AppUpdateProvider>,
    { wrapper: makeQueryWrapper(createTestQueryClient()) },
  );
}

const checkNowButton = () => screen.getByRole('button', { name: 'Check for updates' });

/** What the page asked the feed of: not the ask for what the host already knows (`{ cached: true }`). */
const feedChecks = () => send.mock.calls.filter(([type, payload]) => type === MessageType.CHECK_FOR_UPDATE && !(payload as { cached?: boolean } | undefined)?.cached);

beforeEach(() => {
  handlers.clear();
  settings = {};
  scope = 'global';
  sessionStorage.clear();
  updateSettingWithScope.mockReset().mockResolvedValue(undefined);
  answers = {
    [MessageType.GET_VERSION]: { status: 'ok', pluginVersion: '0.13.0', cliVersion: null, requiresRestart: false, clientInfo: null, osInfo: null, updatesConfigured: true },
    [MessageType.CHECK_FOR_UPDATE]: { status: 'ok', available: false, currentVersion: '0.13.0' },
    [MessageType.INSTALL_UPDATE]: { status: 'ok' },
  };
  send.mockReset().mockImplementation(async (type: string) => answers[type] ?? { status: 'ok' });
});
afterEach(cleanup);

/** The row is there, with the version the host said is running. */
const versionRow = () => screen.findByText('Version 0.13.0');

describe('Updates: the version', () => {
  it('shows the version that is running', async () => {
    mount();
    expect(await versionRow()).toBeInTheDocument();
    expect(screen.queryByText(/has no update feed/)).toBeNull();
  });

  it('does not wait for the version of Claude Code to say its own', async () => {
    answers[MessageType.GET_VERSION] = new Promise(() => {});
    mount();
    expect(await versionRow()).toBeInTheDocument();
    expect(screen.getByText('Not checked since the app started.')).toBeInTheDocument();
  });

  it('says once, in one sentence, that a build without an update feed cannot update, and does not offer a check', async () => {
    answers[MessageType.GET_VERSION] = { ...(answers[MessageType.GET_VERSION] as object), updatesConfigured: false };
    mount();

    expect(await screen.findByText('This build of AI Bridge has no update feed, so it cannot update itself.')).toBeInTheDocument();
    expect(screen.getAllByText(/has no update feed/)).toHaveLength(1);
    expect(checkNowButton()).toBeDisabled();
    expect(feedChecks()).toHaveLength(0);
  });
});

describe('Updates: check on start', () => {
  const toggle = () => screen.getByRole('switch', { name: 'Check for updates on start' });

  it('is on until it is turned off', () => {
    mount();
    expect(toggle()).toHaveAttribute('aria-checked', 'true');
    cleanup();
    settings = { [SettingKey.CHECK_FOR_UPDATES_ON_START]: false };
    mount();
    expect(toggle()).toHaveAttribute('aria-checked', 'false');
  });

  it('saves the switch under checkForUpdatesOnStart', async () => {
    mount();
    fireEvent.click(toggle());
    await waitFor(() => expect(updateSettingWithScope).toHaveBeenCalled());
    expect(updateSettingWithScope).toHaveBeenCalledWith(
      'checkForUpdatesOnStart', false, expect.any(String), { throwOnError: true },
    );
  });

  it('is global-only: it is in the list the settings context keeps out of project files', async () => {
    const { isGlobalOnlySetting } = await import('@/utils/settingsScope');
    expect(isGlobalOnlySetting(SettingKey.CHECK_FOR_UPDATES_ON_START)).toBe(true);
  });
});

describe('Updates: install by itself', () => {
  const toggle = () => screen.getByRole('switch', { name: 'Install updates automatically' });

  it('is on until it is turned off, and says what idle means', () => {
    mount();
    expect(toggle()).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByText(/after 15 idle minutes/)).toBeInTheDocument();
    cleanup();
    settings = { [SettingKey.AUTO_INSTALL_UPDATES]: false };
    mount();
    expect(toggle()).toHaveAttribute('aria-checked', 'false');
  });

  it('saves the switch under autoInstallUpdates', async () => {
    mount();
    fireEvent.click(toggle());
    await waitFor(() => expect(updateSettingWithScope).toHaveBeenCalled());
    expect(updateSettingWithScope).toHaveBeenCalledWith(
      'autoInstallUpdates', false, expect.any(String), { throwOnError: true },
    );
  });

  it('is global-only: a project cannot turn it on or off', async () => {
    const { isGlobalOnlySetting } = await import('@/utils/settingsScope');
    expect(isGlobalOnlySetting(SettingKey.AUTO_INSTALL_UPDATES)).toBe(true);
  });
});

describe('Updates: how the last check ended', () => {
  const status = () => screen.queryByRole('status');

  it('says that none was made yet, and asks the feed nothing by itself', async () => {
    mount();
    await versionRow();
    expect(await screen.findByText('Not checked since the app started.')).toBeInTheDocument();
    expect(feedChecks()).toHaveLength(0);
  });

  it('shows how the start-up check ended while the page is open', async () => {
    mount();
    await versionRow();
    push(MessageType.UPDATE_CHECKED, { checkedAt: new Date().setHours(9, 5, 0, 0) });
    expect(status()).toHaveTextContent(/^Up to date\. Last checked: 09:05 AM$/);
    push(MessageType.UPDATE_CHECKED, { checkedAt: Date.now(), checkError: 'the feed answered 404' });
    expect(status()).toHaveTextContent('Could not check for updates: the feed answered 404');
  });

  it('shows how it ended in a window opened after it, with the day when that was not today', async () => {
    answers[MessageType.CHECK_FOR_UPDATE] = {
      status: 'ok', available: false, currentVersion: '0.13.0', checkedAt: new Date(2026, 0, 5, 9, 5).getTime(),
    };
    mount();
    expect(await screen.findByText(/^Up to date\. Last checked: Jan 5, 09:05 AM$/)).toBeInTheDocument();
    expect(feedChecks()).toHaveLength(0);
  });

  it('keeps the offer when a later check fails, and says both', async () => {
    mount();
    await versionRow();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    push(MessageType.UPDATE_CHECKED, { checkedAt: Date.now(), checkError: 'no network' });
    expect(status()).toHaveTextContent('AI Bridge 0.14.0 is available. Could not check for updates: no network');
    expect(screen.getByRole('button', { name: 'Install and restart' })).toBeInTheDocument();
  });

  it('says AI Bridge is up to date after a check the user asked for', async () => {
    mount();
    await versionRow();
    fireEvent.click(checkNowButton());
    expect(await screen.findByText(/^Up to date\. Last checked: /)).toBeInTheDocument();
    expect(feedChecks()).toHaveLength(1);
  });

  it('shows the checking state while the host answers', async () => {
    let answer: (value: unknown) => void = () => {};
    send.mockImplementation((type: string) =>
      type === MessageType.CHECK_FOR_UPDATE ? new Promise((resolve) => { answer = resolve; }) : Promise.resolve(answers[type] ?? { status: 'ok' }));
    mount();
    await versionRow();
    fireEvent.click(checkNowButton().closest('button')!);
    expect(await screen.findAllByText('Checking…')).not.toHaveLength(0);
    expect(screen.getByRole('button', { name: 'Checking…' })).toBeDisabled();
    await act(async () => { answer({ status: 'ok', available: false, currentVersion: '0.13.0' }); });
    expect(await screen.findByText(/^Up to date\. Last checked: /)).toBeInTheDocument();
  });

  it('shows an update it found, with "Install and restart" - and installs nothing until that is clicked', async () => {
    answers[MessageType.CHECK_FOR_UPDATE] = { status: 'ok', available: true, ...UPDATE };
    mount();
    await versionRow();
    fireEvent.click(checkNowButton());

    expect(await screen.findByText('AI Bridge 0.14.0 is available.')).toBeInTheDocument();
    expect(send.mock.calls.some(([type]) => type === MessageType.INSTALL_UPDATE)).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'Install and restart' }));
    expect(send).toHaveBeenCalledWith(MessageType.INSTALL_UPDATE);
  });

  it('shows an update the start-up check already found, without pressing anything', async () => {
    mount();
    await versionRow();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    expect(await screen.findByText('AI Bridge 0.14.0 is available.')).toBeInTheDocument();
  });

  it('says a reply is running when the host is busy', async () => {
    answers[MessageType.INSTALL_UPDATE] = { status: 'busy', reason: 'reply' };
    mount();
    await versionRow();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    await act(async () => { fireEvent.click(await screen.findByRole('button', { name: 'Install and restart' })); });

    expect(await screen.findByText('A reply is running. Try again when it finishes.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Install and restart' })).toBeInTheDocument();
  });

  it('says how many background tasks will be stopped, and "Install anyway" gives them up', async () => {
    answers[MessageType.INSTALL_UPDATE] = { status: 'busy', reason: 'backgroundTasks', count: 2 };
    mount();
    await versionRow();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    await act(async () => { fireEvent.click(await screen.findByRole('button', { name: 'Install and restart' })); });

    expect(await screen.findByText('2 background tasks will be stopped.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Install and restart' })).toBeNull();

    answers[MessageType.INSTALL_UPDATE] = { status: 'ok' };
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Install anyway' })); });
    expect(send).toHaveBeenLastCalledWith(MessageType.INSTALL_UPDATE, { allowBackgroundTasks: true });
  });

  it('shows how a started install is going instead of the result', async () => {
    mount();
    await versionRow();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    await act(async () => { fireEvent.click(await screen.findByRole('button', { name: 'Install and restart' })); });
    push(MessageType.UPDATE_PROGRESS, { downloaded: 40, total: 100 });

    expect(await screen.findByText('Downloading AI Bridge 0.14.0… 40%')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Install and restart' })).toBeNull();
    expect(checkNowButton()).toBeDisabled();
  });

  it('says a build without an update feed has none, if the host says so only now', async () => {
    answers[MessageType.CHECK_FOR_UPDATE] = { status: 'disabled', reason: 'not-configured' };
    mount();
    await versionRow();
    fireEvent.click(checkNowButton());
    expect(await screen.findByText('This build of AI Bridge has no update feed, so it cannot update itself.')).toBeInTheDocument();
  });

  it('says why a check failed', async () => {
    answers[MessageType.CHECK_FOR_UPDATE] = { status: 'error', error: 'could not reach the update server' };
    mount();
    await versionRow();
    fireEvent.click(checkNowButton());
    expect(await screen.findByText('Could not check for updates: could not reach the update server')).toBeInTheDocument();
    // And it can be pressed again.
    expect(checkNowButton()).toBeEnabled();
  });
});

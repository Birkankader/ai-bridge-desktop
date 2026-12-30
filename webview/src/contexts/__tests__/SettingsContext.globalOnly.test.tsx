import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { SettingsProvider, useSettings } from '../SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { MessageType } from '@/shared';
import { GLOBAL_ONLY_SETTING_KEYS, isGlobalOnlySetting } from '@/utils/settingsScope';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';

/**
 * Settings that name a program to run (docs/desktop/ARCHITECTURE.md, porting rule 6) exist
 * in the global scope only. The settings page offers a "This project" tab for the rest of its
 * rows, so the context is what keeps these four from being written into a project's file.
 */

const mocks = vi.hoisted(() => ({ send: vi.fn(), subscribe: vi.fn(() => () => {}) }));
vi.mock('../BridgeContext', () => ({ useBridgeContext: () => ({ isConnected: true, ...mocks }) }));
vi.mock('../WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory: '/project' }) }));

let app: ReturnType<typeof useSettings>;
function Probe() { app = useSettings(); return null; }

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  mocks.send.mockImplementation(async (type: string) => {
    if (type === MessageType.GET_SETTINGS) return { status: 'ok', settings: DEFAULT_SETTINGS, overrides: [] };
    return { status: 'ok' };
  });
});

const savedScopes = () =>
  mocks.send.mock.calls
    .filter(([type]) => type === MessageType.SAVE_SETTINGS)
    .map(([, payload]) => payload as { key: string; scope: string });

describe('global-only settings', () => {
  it('are the five that name a program to launch (the backend LAUNCH_KEYS) and the app-wide switches (APP_WIDE_KEYS)', () => {
    expect([...GLOBAL_ONLY_SETTING_KEYS].sort()).toEqual([
      'autoInstallUpdates', 'autoTextLanguage', 'checkForUpdatesOnStart', 'cliPath', 'harnessPaths', 'keepAwake', 'keepScreenAwake', 'ledgerView', 'nativeSetupClosed', 'openFilesWith', 'openFilesWithCustom', 'shortcuts', 'terminalApp', 'updateChannel',
    ]);
    expect(isGlobalOnlySetting('cliPath')).toBe(true);
    expect(isGlobalOnlySetting('nodePath')).toBe(false);
    expect(isGlobalOnlySetting(undefined)).toBe(false);
  });

  it('are saved to the global scope even from the project tab', async () => {
    render(<QueryClientProvider client={createTestQueryClient()}><SettingsProvider><Probe /></SettingsProvider></QueryClientProvider>);
    await waitFor(() => expect(app.isLoading).toBe(false));
    act(() => app.setScope('project'));

    await act(async () => {
      await app.updateSetting(SettingKey.TERMINAL_APP, 'kitty');
      await app.updateSetting(SettingKey.CLI_PATH, '/opt/claude');
      await app.updateSettingWithScope(SettingKey.OPEN_FILES_WITH, 'code', 'project');
      // The update check is decided before any project is open, so it is global-only too.
      await app.updateSetting(SettingKey.CHECK_FOR_UPDATES_ON_START, false);
      // The Ledger view is the person's interface, not a project's.
      await app.updateSetting(SettingKey.LEDGER_VIEW, true);
      // An ordinary setting still goes where the tab says.
      await app.updateSetting(SettingKey.CONTEXT_WARNING_TOKENS, 1234);
    });

    expect(savedScopes()).toEqual([
      { key: 'terminalApp', value: 'kitty', scope: 'global', workingDir: '/project' },
      { key: 'cliPath', value: '/opt/claude', scope: 'global', workingDir: '/project' },
      { key: 'openFilesWith', value: 'code', scope: 'global', workingDir: '/project' },
      { key: 'checkForUpdatesOnStart', value: false, scope: 'global', workingDir: '/project' },
      { key: 'ledgerView', value: true, scope: 'global', workingDir: '/project' },
      { key: 'contextWarningTokens', value: 1234, scope: 'project', workingDir: '/project' },
    ]);
  });
});

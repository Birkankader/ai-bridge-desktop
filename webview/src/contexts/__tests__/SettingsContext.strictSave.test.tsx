import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { SettingsProvider, useSettings } from '../SettingsContext';
import { ClaudeSettingsProvider, useClaudeSettings } from '../ClaudeSettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { MessageType } from '@/shared';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';

const mocks = vi.hoisted(() => ({ connected: true, send: vi.fn(), subscribe: vi.fn(() => () => {}) }));
vi.mock('../BridgeContext', () => ({ useBridgeContext: () => ({ isConnected: mocks.connected, ...mocks }) }));
vi.mock('../WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory: '/project' }) }));

let app: ReturnType<typeof useSettings>;
let claude: ReturnType<typeof useClaudeSettings>;
function Probe() { app = useSettings(); claude = useClaudeSettings(); return null; }
function setup() {
  const client = createTestQueryClient();
  render(<QueryClientProvider client={client}><SettingsProvider><ClaudeSettingsProvider><Probe /></ClaudeSettingsProvider></SettingsProvider></QueryClientProvider>);
  return client;
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.connected = true;
  localStorage.clear();
  mocks.send.mockImplementation(async (type: string) => {
    if (type === MessageType.GET_SETTINGS) return { status: 'ok', settings: DEFAULT_SETTINGS, overrides: [] };
    if (type === MessageType.GET_CLAUDE_SETTINGS) return { status: 'ok', settings: { effortLevel: 'low' }, overrides: [] };
    return { status: 'error', error: 'Disk write failed' };
  });
});

describe('scoped settings persistence errors with real providers', () => {
  it.each(['app', 'claude'])('rejects a failed backend ACK and rolls back %s settings when requested', async provider => {
    const client = setup();
    await waitFor(() => expect(claude.settings.effortLevel).toBe('low'));
    await act(async () => {
      const promise = provider === 'app'
        ? app.updateSettingWithScope(SettingKey.CONTEXT_WARNING_TOKENS, 12345, 'project', { throwOnError: true })
        : claude.updateSettingWithScope('effortLevel', 'high', 'project', { throwOnError: true });
      await expect(promise).rejects.toThrow('Disk write failed');
    });
    expect(client.getQueryData([MessageType.GET_SETTINGS, 'merged', '/project'])).toMatchObject({ settings: { contextWarningTokens: 32000 } });
    expect(client.getQueryData([MessageType.GET_CLAUDE_SETTINGS, 'merged', '/project'])).toMatchObject({ settings: { effortLevel: 'low' } });
  });

  it.each(['app', 'claude'])('preserves legacy %s callers that do not request rejection', async provider => {
    setup();
    await waitFor(() => expect(claude.settings.effortLevel).toBe('low'));
    await act(async () => {
      const promise = provider === 'app'
        ? app.updateSettingWithScope(SettingKey.CONTEXT_WARNING_TOKENS, 12345, 'project')
        : claude.updateSettingWithScope('effortLevel', 'high', 'project');
      await expect(promise).resolves.toBeUndefined();
    });
    expect(app.settings[SettingKey.CONTEXT_WARNING_TOKENS]).toBe(32000);
    expect(claude.settings.effortLevel).toBe('low');
  });
});


it.each(['backend rejection', 'disconnected'])('does not persist a failed normal setting change: %s', async kind => {
  if (kind === 'disconnected') {
    mocks.connected = false;
    localStorage.setItem('ai-bridge-settings', JSON.stringify(DEFAULT_SETTINGS));
  }
  setup();
  await waitFor(() => expect(app.isLoading).toBe(false));
  const saved = localStorage.getItem('ai-bridge-settings');
  if (kind === 'disconnected') mocks.connected = false;
  await act(async () => { await app.updateSetting(SettingKey.CONTEXT_WARNING_TOKENS, 12345); });
  expect(app.settings[SettingKey.CONTEXT_WARNING_TOKENS]).toBe(32000);
  expect(localStorage.getItem('ai-bridge-settings')).toBe(saved);
});

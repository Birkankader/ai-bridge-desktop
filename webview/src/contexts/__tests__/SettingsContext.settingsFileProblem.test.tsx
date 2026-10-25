/**
 * The global settings file can be corrupt while the app still runs (on defaults)
 * and refuses to overwrite it. The backend reports that state with every
 * GET_SETTINGS answer instead of waiting for the user's first save to fail, so
 * the provider must raise and withdraw it as those pushes arrive.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { SettingsProvider, useSettings } from '../SettingsContext';
import { DEFAULT_SETTINGS } from '@/types/settings';
import { MessageType } from '@/shared';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';

const bridge = vi.hoisted(() => ({
  isConnected: true,
  send: vi.fn(),
  subscribe: vi.fn(),
  handlers: new Map<string, (message: { type: string; payload?: Record<string, unknown> }) => void>(),
}));

vi.mock('../BridgeContext', () => ({
  useBridgeContext: () => ({ isConnected: bridge.isConnected, send: bridge.send, subscribe: bridge.subscribe }),
}));
vi.mock('../WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory: '/project' }) }));

let captured: ReturnType<typeof useSettings> | null = null;
function Probe() {
  captured = useSettings();
  return null;
}

function setup() {
  const client = createTestQueryClient();
  render(
    <QueryClientProvider client={client}>
      <SettingsProvider>
        <Probe />
      </SettingsProvider>
    </QueryClientProvider>,
  );
}

function emit(type: string, payload?: Record<string, unknown>) {
  const handler = bridge.handlers.get(type);
  if (!handler) throw new Error(`no handler for ${type}`);
  act(() => handler({ type, payload }));
}

beforeEach(() => {
  vi.clearAllMocks();
  bridge.isConnected = true;
  bridge.handlers.clear();
  localStorage.clear();
  bridge.subscribe.mockImplementation((type: string, handler: (message: { type: string; payload?: Record<string, unknown> }) => void) => {
    bridge.handlers.set(type, handler);
    return () => bridge.handlers.delete(type);
  });
  bridge.send.mockImplementation(async (type: string) => {
    if (type === MessageType.GET_SETTINGS) return { status: 'ok', settings: DEFAULT_SETTINGS, overrides: [] };
    return { status: 'ok' };
  });
});

describe('settings file status', () => {
  it('subscribes to the backend status push', async () => {
    setup();
    await waitFor(() => expect(captured?.isLoading).toBe(false));
    expect(bridge.subscribe).toHaveBeenCalledWith(MessageType.SETTINGS_FILE_STATUS, expect.any(Function));
  });

  it('starts without a problem', async () => {
    setup();
    await waitFor(() => expect(captured?.isLoading).toBe(false));
    expect(captured?.settingsFileProblem).toBeNull();
  });

  it('raises the problem with the path and reason when the file is unreadable', async () => {
    setup();
    await waitFor(() => expect(captured?.isLoading).toBe(false));

    emit(MessageType.SETTINGS_FILE_STATUS, {
      unreadable: true,
      filePath: '/home/u/.ai-bridge/settings.js',
      reason: 'Unexpected end of JSON input',
    });

    expect(captured?.settingsFileProblem).toEqual({
      filePath: '/home/u/.ai-bridge/settings.js',
      reason: 'Unexpected end of JSON input',
    });
  });

  it('withdraws the problem once the backend reports the file readable', async () => {
    setup();
    await waitFor(() => expect(captured?.isLoading).toBe(false));
    emit(MessageType.SETTINGS_FILE_STATUS, {
      unreadable: true,
      filePath: '/home/u/.ai-bridge/settings.js',
      reason: 'Unexpected end of JSON input',
    });

    emit(MessageType.SETTINGS_FILE_STATUS, { unreadable: false });

    expect(captured?.settingsFileProblem).toBeNull();
  });

  it('ignores a malformed payload instead of claiming a problem', async () => {
    setup();
    await waitFor(() => expect(captured?.isLoading).toBe(false));

    emit(MessageType.SETTINGS_FILE_STATUS, { unreadable: true });
    emit(MessageType.SETTINGS_FILE_STATUS, undefined);

    expect(captured?.settingsFileProblem).toBeNull();
  });
});

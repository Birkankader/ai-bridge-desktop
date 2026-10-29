import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { renderHook } from '@testing-library/react';
import { MessageType } from '@/shared';
import { SettingKey } from '@/types/settings';

const mocks = vi.hoisted(() => ({
  setSessionModel: vi.fn(),
  send: vi.fn(),
  updateClaudeSetting: vi.fn(),
  toastError: vi.fn(),
  currentSessionId: 'session-1' as string | null,
  currentSessionHarness: null as string | null,
  settings: {} as Record<string, unknown>,
}));

vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ setSessionModel: mocks.setSessionModel }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({ currentSessionId: mocks.currentSessionId,
  currentSessionHarness: mocks.currentSessionHarness }) }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send: mocks.send }) }));
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings: mocks.settings }) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({ updateSetting: mocks.updateClaudeSetting }) }));
vi.mock('react-hot-toast', () => ({ default: { error: mocks.toastError } }));

import { useModelSwitch } from '../useModelSwitch';

function configure(options: { sync?: boolean; harness?: string; sessionId?: string | null } = {}) {
  mocks.currentSessionHarness = null;
  mocks.settings = {
    [SettingKey.SYNC_MODEL_TO_DEFAULT]: options.sync ?? true,
    [SettingKey.HARNESS]: options.harness ?? 'claude',
  };
  mocks.currentSessionId = options.sessionId === undefined ? 'session-1' : options.sessionId;
}

async function switchModel(value: string) {
  const { result } = renderHook(() => useModelSwitch());
  await result.current(value);
}

beforeEach(() => {
  mocks.setSessionModel.mockReset();
  mocks.send.mockReset().mockResolvedValue({ status: 'ok' });
  mocks.updateClaudeSetting.mockReset().mockResolvedValue(undefined);
  mocks.toastError.mockReset();
  configure();
  vi.spyOn(console, 'error').mockImplementation(() => {});
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('useModelSwitch - session', () => {
  it('switches the session model at once, without waiting for the backend', async () => {
    let answer!: () => void;
    mocks.send.mockReturnValue(new Promise<void>(resolve => { answer = resolve; }));
    const { result } = renderHook(() => useModelSwitch());

    const switching = result.current('opus');

    expect(mocks.setSessionModel).toHaveBeenCalledExactlyOnceWith('opus');
    answer();
    await switching;
  });

  it('tells the backend with SET_MODEL when there is a current session', async () => {
    await switchModel('opus');

    expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.SET_MODEL, { model: 'opus' });
  });

  it('sends no SET_MODEL without a current session, but still switches the local model', async () => {
    configure({ sessionId: null, sync: false });

    await switchModel('opus');

    expect(mocks.setSessionModel).toHaveBeenCalledWith('opus');
    expect(mocks.send).not.toHaveBeenCalled();
    expect(mocks.toastError).not.toHaveBeenCalled();
  });
});

describe('useModelSwitch - native default', () => {
  it('writes the model default too when sync is on and the harness is Claude', async () => {
    configure({ sync: true, harness: 'claude' });

    await switchModel('opus');

    expect(mocks.updateClaudeSetting).toHaveBeenCalledExactlyOnceWith('model', 'opus');
  });

  it('leaves the model default alone when sync is off', async () => {
    configure({ sync: false });

    await switchModel('opus');

    expect(mocks.updateClaudeSetting).not.toHaveBeenCalled();
    expect(mocks.send).toHaveBeenCalledOnce();
  });

  it.each(['opencode', 'deepseek'])('never writes an ACP harness model (%s) into the Claude default, even with sync on', async harness => {
    configure({ sync: true, harness });

    await switchModel(`${harness}/some-model`);

    expect(mocks.updateClaudeSetting).not.toHaveBeenCalled();
    // The session itself still switches.
    expect(mocks.setSessionModel).toHaveBeenCalledWith(`${harness}/some-model`);
    expect(mocks.send).toHaveBeenCalledWith(MessageType.SET_MODEL, { model: `${harness}/some-model` });
  });
  it('leaves native model changes to the global provider settings', async () => {
    configure({ sync: true, harness: 'native' });
    const { result } = renderHook(() => useModelSwitch());
    await result.current('company-model');
    expect(mocks.setSessionModel).not.toHaveBeenCalled();
    expect(mocks.send).not.toHaveBeenCalled();
    expect(mocks.updateClaudeSetting).not.toHaveBeenCalled();
  });
  it('does not switch models for an off-page native session with Claude configured', async () => {
    configure({ harness: 'claude' }); mocks.currentSessionHarness = 'native';
    const { result } = renderHook(() => useModelSwitch());
    await result.current('company-model');
    expect(mocks.setSessionModel).not.toHaveBeenCalled();
    expect(mocks.send).not.toHaveBeenCalled();
    expect(mocks.updateClaudeSetting).not.toHaveBeenCalled();
  });

  it('writes the default without a session as well, so the choice survives a new session', async () => {
    configure({ sync: true, sessionId: null });

    await switchModel('opus');

    expect(mocks.updateClaudeSetting).toHaveBeenCalledExactlyOnceWith('model', 'opus');
    expect(mocks.send).not.toHaveBeenCalled();
  });

  it('issues both requests together, not one after the other', async () => {
    let answer!: () => void;
    mocks.send.mockReturnValue(new Promise<void>(resolve => { answer = resolve; }));
    const { result } = renderHook(() => useModelSwitch());

    const switching = result.current('opus');

    expect(mocks.send).toHaveBeenCalledOnce();
    expect(mocks.updateClaudeSetting).toHaveBeenCalledOnce();
    answer();
    await switching;
  });
});

describe('useModelSwitch - failure', () => {
  it('resolves, logs and toasts when SET_MODEL is rejected', async () => {
    mocks.send.mockRejectedValue(new Error('Bridge disconnected'));
    const { result } = renderHook(() => useModelSwitch());

    await expect(result.current('opus')).resolves.toBeUndefined();

    expect(mocks.toastError).toHaveBeenCalledExactlyOnceWith('The model could not be changed. Try again.');
    expect(console.error).toHaveBeenCalledWith('[useModelSwitch] switch failed', expect.any(Error));
    // The local switch happened before the request and stays.
    expect(mocks.setSessionModel).toHaveBeenCalledWith('opus');
  });

  it('resolves and toasts when writing the default is rejected', async () => {
    mocks.updateClaudeSetting.mockRejectedValue(new Error('settings.json is read-only'));
    const { result } = renderHook(() => useModelSwitch());

    await expect(result.current('opus')).resolves.toBeUndefined();

    expect(mocks.toastError).toHaveBeenCalledExactlyOnceWith('The model could not be changed. Try again.');
  });

  it('toasts once even when both requests fail', async () => {
    mocks.send.mockRejectedValue(new Error('a'));
    mocks.updateClaudeSetting.mockRejectedValue(new Error('b'));
    const { result } = renderHook(() => useModelSwitch());

    await expect(result.current('opus')).resolves.toBeUndefined();

    expect(mocks.toastError).toHaveBeenCalledOnce();
  });

  it('does not toast on success', async () => {
    await switchModel('opus');

    expect(mocks.toastError).not.toHaveBeenCalled();
  });
});

describe('useModelSwitch - identity', () => {
  it('returns the same function across re-renders while nothing it depends on changed', () => {
    const { result, rerender } = renderHook(() => useModelSwitch());
    const first = result.current;

    rerender();

    expect(result.current).toBe(first);
  });

  it('follows the current session: a new session id is used for the next switch', async () => {
    const { result, rerender } = renderHook(() => useModelSwitch());
    configure({ sessionId: null, sync: false });
    rerender();

    await result.current('opus');
    expect(mocks.send).not.toHaveBeenCalled();

    configure({ sessionId: 'session-2', sync: false });
    rerender();
    await result.current('opus');

    expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.SET_MODEL, { model: 'opus' });
  });
});

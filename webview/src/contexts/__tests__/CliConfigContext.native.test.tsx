import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { MessageType, type HarnessId } from '@/shared';
import { CliConfigProvider, useCliConfig } from '../CliConfigContext';
import { NativeModelRow } from '@/pages/SettingsPage/Model/NativeModelRow';

const state = vi.hoisted(() => ({ send: vi.fn(), configured: 'native' as HarnessId,
  current: null as null | { harness?: HarnessId }, currentSessionHarness: null as HarnessId | null,
  sessionId: null as string | null, model: 'company-model' }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send: state.send, subscribe: () => () => {} }) }));
vi.mock('../SettingsContext', () => ({ useSettingsOrNull: () => ({ settings: { harness: state.configured }, isLoading: false }) }));
vi.mock('../SessionContext', () => ({ useSessionContextOrNull: () => ({ currentSession: state.current,
  currentSessionHarness: state.currentSessionHarness, currentSessionId: state.sessionId }) }));
vi.mock('../WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory: 'D:\\project', loadsChatData: true }) }));

beforeEach(() => {
  state.model = 'company-model';
  state.currentSessionHarness = null;
  state.configured = 'native'; state.current = null; state.sessionId = null;
  state.send.mockReset().mockImplementation((type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.UPDATE_NATIVE_PROVIDER && typeof payload?.model === 'string') state.model = payload.model;
    if (type === MessageType.GET_CLI_CONFIG) return Promise.resolve({ controlResponse: { response: { response: {
      models: [{ value: state.model, displayName: state.model }], commands: [],
    } } } });
    return Promise.resolve({ protocol: 'openai_chat_completions', endpoint: 'https://gateway.test/chat',
      model: state.model, hasApiKey: false, credentialSource: 'stored' });
  });
});

function ModelLabel() {
  const { controlResponse } = useCliConfig();
  return <span data-testid="catalog-model">{controlResponse?.response.response.models[0]?.displayName}</span>;
}

describe('catalog runtime selection', () => {
  it('uses shared history runtime identity when a native chat is outside the rail page', async () => {
    state.configured = 'claude'; state.sessionId = 'older-native';
    const view = render(<CliConfigProvider><span>Chat</span></CliConfigProvider>, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    expect(state.send).not.toHaveBeenCalled();
    state.currentSessionHarness = 'native';
    view.rerender(<CliConfigProvider><span>Chat</span></CliConfigProvider>);
    await waitFor(() => expect(state.send).toHaveBeenCalledWith(MessageType.GET_CLI_CONFIG, {
      workingDir: 'D:\\project', refresh: false, harness: 'native', sessionId: 'older-native',
    }));
    expect(state.send).toHaveBeenCalledOnce();
  });
  it.each([
    ['native', null, 'native'],
    ['claude', { harness: 'native' }, 'native'],
    ['native', {}, 'claude'],
    ['native', { harness: 'opencode' }, 'opencode'],
  ] as const)('configured %s with session %j requests only %s metadata', async (configured, current, expected) => {
    state.configured = configured; state.current = current; state.sessionId = current ? 'saved-session' : null;
    render(<CliConfigProvider><span>Chat</span></CliConfigProvider>, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    await waitFor(() => expect(state.send).toHaveBeenCalledWith(MessageType.GET_CLI_CONFIG,
      { workingDir: 'D:\\project', refresh: false, harness: expected, sessionId: state.sessionId ?? undefined }));
    expect(state.send).toHaveBeenCalledOnce();
  });
  it('refreshes the model catalog after saving the provider without a Claude catalog probe', async () => {
    render(<CliConfigProvider><NativeModelRow /><ModelLabel /></CliConfigProvider>, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    await waitFor(() => expect(screen.getByTestId('catalog-model')).toHaveTextContent('company-model'));
    const model = screen.getByLabelText('AI Bridge model');
    await waitFor(() => expect(model).toHaveValue('company-model'));
    fireEvent.change(model, { target: { value: 'new-company-model' } }); fireEvent.blur(model);
    await waitFor(() => expect(screen.getByTestId('catalog-model')).toHaveTextContent('new-company-model'));
    const catalogCalls = state.send.mock.calls.filter(([type]) => type === MessageType.GET_CLI_CONFIG);
    expect(catalogCalls).toHaveLength(2);
    for (const [, payload] of catalogCalls) expect(payload.harness).toBe('native');
    expect(state.send.mock.calls.every(([type]) => [MessageType.GET_CLI_CONFIG, MessageType.GET_NATIVE_PROVIDER, MessageType.UPDATE_NATIVE_PROVIDER].includes(type))).toBe(true);
  });
});

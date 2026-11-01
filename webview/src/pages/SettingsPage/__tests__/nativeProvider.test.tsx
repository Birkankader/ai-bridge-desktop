import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { NativeApiKeyRow } from '../Model/NativeApiKeyRow';
import { NativeEndpointRow } from '../Model/NativeEndpointRow';
import { NativeBudgetRow } from '../Model/NativeBudgetRow';
import { NativeModelRow } from '../Model/NativeModelRow';
import { NativeProviderTestRow } from '../Model/NativeProviderTestRow';
import { NativeCommandEnvRow } from '../Model/NativeCommandEnvRow';
import { NativeConnectionTitle } from '../Model/NativeConnectionTitle';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));
const profile = { protocol: 'openai_chat_completions', endpoint: 'https://gateway.test/custom/complete',
  model: 'company/arbitrary-model', hasApiKey: true, credentialSource: 'stored', requestBudget: 100, imageInput: false, commandEnv: ['CARGO_HOME'] };

beforeEach(() => {
  send.mockReset().mockImplementation((type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.TEST_NATIVE_PROVIDER) return Promise.resolve({ status: 'ok', message: 'Connected' });
    return Promise.resolve({ ...profile, ...(payload?.endpoint ? { endpoint: payload.endpoint } : {}),
      ...(payload?.model ? { model: payload.model } : {}), ...(payload?.apiKey === null ? { hasApiKey: false } : {}),
      ...(payload?.commandEnv ? { commandEnv: payload.commandEnv } : {}) });
  });
});

describe('native provider settings IPC', () => {
  it('keeps the secret write-only, saves on blur and clears it explicitly', async () => {
    const client = createTestQueryClient();
    render(<NativeApiKeyRow />, { wrapper: makeQueryWrapper(client) });
    const input = screen.getByLabelText('API key');
    await waitFor(() => expect(input).toHaveAttribute('placeholder', 'API key configured'));
    expect(input).toHaveValue('');
    fireEvent.blur(input);
    expect(send).not.toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, expect.anything());
    fireEvent.change(input, { target: { value: 'private-test-credential' } });
    fireEvent.blur(input);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { apiKey: 'private-test-credential' }));
    expect(input).toHaveValue('');
    expect(JSON.stringify(client.getQueryData([MessageType.GET_NATIVE_PROVIDER]))).not.toContain('private-test-credential');
    expect(localStorage.getItem('ai-bridge-settings') ?? '').not.toContain('private-test-credential');
    fireEvent.click(screen.getByRole('button', { name: 'Clear key' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { apiKey: null }));
  });

  it('saves exact endpoint/model globally without resending the key, and tests only the saved profile', async () => {
    const client = createTestQueryClient();
    render(<><NativeEndpointRow /><NativeModelRow /><NativeBudgetRow /><NativeProviderTestRow /></>, { wrapper: makeQueryWrapper(client) });
    const endpoint = screen.getByLabelText('Endpoint URL');
    const model = screen.getByLabelText('AI Bridge model');
    const budget = screen.getByLabelText('Model-request budget');
    await waitFor(() => expect(endpoint).toHaveValue(profile.endpoint));
    expect(model).toHaveValue(profile.model);
    expect(budget).toHaveValue(100);
    fireEvent.change(budget, { target: { value: '40' } }); fireEvent.blur(budget);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { requestBudget: 40 }));
    fireEvent.change(budget, { target: { value: '500' } }); fireEvent.blur(budget);
    expect(screen.getByRole('alert')).toHaveTextContent('Enter a whole number between 1 and 300.');
    fireEvent.change(endpoint, { target: { value: 'https://gateway.test/exact/chat' } }); fireEvent.blur(endpoint);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { endpoint: 'https://gateway.test/exact/chat' }));
    fireEvent.change(model, { target: { value: 'custom-no-catalog-model' } }); fireEvent.blur(model);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { model: 'custom-no-catalog-model' }));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Test connection' })); });
    expect(send).toHaveBeenCalledWith(MessageType.TEST_NATIVE_PROVIDER);
    expect(screen.getByText('Connected')).toBeInTheDocument();
    const updates = send.mock.calls.filter(([type]) => type === MessageType.UPDATE_NATIVE_PROVIDER);
    for (const [, payload] of updates) {
      expect(payload).not.toHaveProperty('workingDir'); expect(payload).not.toHaveProperty('scope'); expect(payload).not.toHaveProperty('apiKey');
    }
  });

  it('shows the actual promise state: Saving while the save is out, Saved once it lands', async () => {
    const client = createTestQueryClient();
    render(<NativeEndpointRow />, { wrapper: makeQueryWrapper(client) });
    const endpoint = screen.getByLabelText('Endpoint URL');
    await waitFor(() => expect(endpoint).toHaveValue(profile.endpoint));
    let resolveSave: (value: unknown) => void = () => {};
    send.mockImplementation((type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.UPDATE_NATIVE_PROVIDER) {
        return new Promise((resolve) => { resolveSave = resolve; });
      }
      return Promise.resolve({ ...profile, ...(payload ?? {}) });
    });
    fireEvent.change(endpoint, { target: { value: 'https://gateway.test/slow' } });
    fireEvent.blur(endpoint);
    expect(await screen.findByText('Saving…')).toBeInTheDocument();
    await act(async () => { resolveSave({ ...profile, endpoint: 'https://gateway.test/slow' }); });
    expect(await screen.findByText('Saved')).toBeInTheDocument();
  });

  it('retries the failed patch from the Failed state', async () => {
    const client = createTestQueryClient();
    render(<NativeEndpointRow />, { wrapper: makeQueryWrapper(client) });
    const endpoint = screen.getByLabelText('Endpoint URL');
    await waitFor(() => expect(endpoint).toHaveValue(profile.endpoint));
    send.mockImplementationOnce(() => Promise.reject(new Error('offline')));
    fireEvent.change(endpoint, { target: { value: 'https://gateway.test/retry' } });
    fireEvent.blur(endpoint);
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not save');
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: /Retry saving/ })); });
    await waitFor(() => expect(screen.getByText('Saved')).toBeInTheDocument());
    expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { endpoint: 'https://gateway.test/retry' });
  });

  it('drops a connection result once the profile it was tested against changes', async () => {
    const client = createTestQueryClient();
    render(<><NativeModelRow /><NativeProviderTestRow /></>, { wrapper: makeQueryWrapper(client) });
    const model = screen.getByLabelText('AI Bridge model');
    await waitFor(() => expect(model).toHaveValue(profile.model));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Test connection' })); });
    expect(screen.getByText('Connected')).toBeInTheDocument();

    fireEvent.change(model, { target: { value: 'another/model' } });
    fireEvent.blur(model);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { model: 'another/model' }));
    await waitFor(() => expect(screen.queryByText('Connected')).toBeNull());
  });

  it('says the save failed instead of pretending the endpoint stuck', async () => {
    const client = createTestQueryClient();
    render(<NativeEndpointRow />, { wrapper: makeQueryWrapper(client) });
    const endpoint = screen.getByLabelText('Endpoint URL');
    await waitFor(() => expect(endpoint).toHaveValue(profile.endpoint));
    send.mockImplementation((type: string) => type === MessageType.UPDATE_NATIVE_PROVIDER
      ? Promise.reject(new Error('offline')) : Promise.resolve(profile));
    fireEvent.change(endpoint, { target: { value: 'https://gateway.test/new' } });
    fireEvent.blur(endpoint);
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('Could not save'));
  });

  it('drops a connection result when a stored key is rotated, though no visible field changes', async () => {
    const client = createTestQueryClient();
    render(<><NativeApiKeyRow /><NativeProviderTestRow /></>, { wrapper: makeQueryWrapper(client) });
    await waitFor(() => expect(screen.getByLabelText('API key')).toHaveAttribute('placeholder', 'API key configured'));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Test connection' })); });
    expect(screen.getByText('Connected')).toBeInTheDocument();

    const input = screen.getByLabelText('API key');
    fireEvent.change(input, { target: { value: 'rotated-secret-value' } });
    fireEvent.blur(input);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { apiKey: 'rotated-secret-value' }));
    await waitFor(() => expect(screen.queryByText('Connected')).toBeNull());
    expect(document.body.textContent ?? '').not.toContain('rotated-secret-value');
  });

  it('discards a test result that arrives after the profile changed', async () => {
    const client = createTestQueryClient();
    let resolveTest: (value: unknown) => void = () => {};
    render(<><NativeModelRow /><NativeProviderTestRow /></>, { wrapper: makeQueryWrapper(client) });
    const model = screen.getByLabelText('AI Bridge model');
    await waitFor(() => expect(model).toHaveValue(profile.model));
    send.mockImplementation((type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.TEST_NATIVE_PROVIDER) return new Promise((resolve) => { resolveTest = resolve; });
      return Promise.resolve({ ...profile, ...(payload ?? {}) });
    });

    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Test connection' })); });
    fireEvent.change(model, { target: { value: 'newer/model' } });
    fireEvent.blur(model);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { model: 'newer/model' }));
    await act(async () => { resolveTest({ status: 'ok', message: 'Connected' }); });
    await waitFor(() => expect(screen.queryByText('Connected')).toBeNull());
  });

  it('saves command environment names without values and rejects invalid names', async () => {
    const client = createTestQueryClient();
    render(<NativeCommandEnvRow />, { wrapper: makeQueryWrapper(client) });
    const input = screen.getByLabelText('Command environment variables');
    await waitFor(() => expect(input).toHaveValue('CARGO_HOME'));
    fireEvent.change(input, { target: { value: 'CARGO_HOME, JAVA_HOME' } });
    fireEvent.blur(input);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER,
      { commandEnv: ['CARGO_HOME', 'JAVA_HOME'] }));
    const payload = send.mock.calls.find(([type]) => type === MessageType.UPDATE_NATIVE_PROVIDER)?.[1];
    expect(JSON.stringify(payload)).not.toContain('/tools');
    fireEvent.change(input, { target: { value: 'BAD-NAME' } });
    fireEvent.blur(input);
    expect(screen.getByRole('alert')).toHaveTextContent('Use comma-separated names');
  });

  it('names the active profile in the connection section heading', async () => {
    send.mockImplementation(async (type: string) => (
      type === MessageType.GET_NATIVE_PROVIDER
        ? { ...profile, id: 'default', name: 'Gateway', activeProfileId: 'default',
            profiles: [{ ...profile, id: 'default', name: 'Gateway' }] }
        : {}
    ));
    const client = createTestQueryClient();
    render(<NativeConnectionTitle />, { wrapper: makeQueryWrapper(client) });
    // The fields below this heading edit that profile; the heading now says which.
    expect(await screen.findByText('AI Bridge connection — active profile: Gateway')).toBeInTheDocument();
  });

  it('says where the key is, and moves it to the store only on request', async () => {
    // The move is applied from its own response and then the provider query is refetched, so the
    // mock keeps state the way the core does: once the key is in the store, reads answer the store.
    let moved = false;
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.MOVE_NATIVE_CREDENTIAL) moved = true;
      return moved
        ? { ...profile, id: 'default', credentialLocation: 'windows_credential_manager', canMoveKeyToStore: false }
        : { ...profile, id: 'default', credentialLocation: 'file_profile', canMoveKeyToStore: true };
    });
    const client = createTestQueryClient();
    render(<NativeApiKeyRow />, { wrapper: makeQueryWrapper(client) });
    expect(await screen.findByText('Stored in a file in your profile')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Move key to Windows Credential Manager' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.MOVE_NATIVE_CREDENTIAL, { profileId: 'default' }));
    expect(await screen.findByText('Stored in Windows Credential Manager')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Move key to Windows Credential Manager' })).toBeNull();
    // The refetch after the move agrees with the move's own answer.
    expect(screen.queryByText('Stored in a file in your profile')).toBeNull();
  });

  it('reports a refused move instead of pretending the key left the file', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.MOVE_NATIVE_CREDENTIAL) throw new Error('Windows Credential Manager refused it');
      return { ...profile, id: 'default', credentialLocation: 'file_profile', canMoveKeyToStore: true };
    });
    const client = createTestQueryClient();
    render(<NativeApiKeyRow />, { wrapper: makeQueryWrapper(client) });
    const move = await screen.findByRole('button', { name: 'Move key to Windows Credential Manager' });
    fireEvent.click(move);
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not move the key');
    expect(screen.getByText('Stored in a file in your profile')).toBeInTheDocument();
  });
});

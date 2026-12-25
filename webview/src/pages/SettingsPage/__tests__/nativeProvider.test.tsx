import type { ReactElement } from 'react';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { NativeApiKeyRow } from '../Model/NativeApiKeyRow';
import { NativeEndpointRow } from '../Model/NativeEndpointRow';
import { NativeModelRow } from '../Model/NativeModelRow';
import { NativeProviderTestRow } from '../Model/NativeProviderTestRow';
import { NativeCommandEnvRow } from '../Model/NativeCommandEnvRow';
import { NativeConnectionTitle } from '../Model/NativeConnectionTitle';
import { NativeContextWindowRow } from '../Model/NativeContextWindowRow';
import { NativeReasoningEffortRow } from '../Model/NativeReasoningEffortRow';
import { NativeHeadersRow } from '../Model/NativeHeadersRow';
import { NativeExtraBodyRow } from '../Model/NativeExtraBodyRow';
import { NativeSideModelRow } from '../Model/NativeSideModelRow';
import { NativeEmbeddingModelRow } from '../Model/NativeEmbeddingModelRow';
import { NativeSummaryModelRow } from '../Model/NativeSummaryModelRow';
import { NativePromptCacheKeyRow } from '../Model/NativePromptCacheKeyRow';
import { NativeTranscriptionModelRow } from '../Model/NativeTranscriptionModelRow';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));
const profile = { protocol: 'openai_chat_completions', endpoint: 'https://gateway.test/custom/complete',
  model: 'company/arbitrary-model', hasApiKey: true, credentialSource: 'stored', requestBudget: 100, imageInput: false, commandEnv: ['CARGO_HOME'] };

beforeEach(() => {
  send.mockReset().mockImplementation((type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.TEST_NATIVE_PROVIDER) return Promise.resolve({ status: 'ok', message: 'the core\'s words' });
    return Promise.resolve({ ...profile, ...(payload?.endpoint ? { endpoint: payload.endpoint } : {}),
      ...(payload?.model ? { model: payload.model } : {}), ...(payload?.apiKey === null ? { hasApiKey: false } : {}),
      ...(payload?.commandEnv ? { commandEnv: payload.commandEnv } : {}) });
  });
});

const CONNECTED = 'The connection works: the model answered.';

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
    render(<><NativeEndpointRow /><NativeModelRow /><NativeProviderTestRow /></>, { wrapper: makeQueryWrapper(client) });
    const endpoint = screen.getByLabelText('Endpoint URL');
    const model = screen.getByLabelText('Default model');
    await waitFor(() => expect(endpoint).toHaveValue(profile.endpoint));
    expect(model).toHaveValue(profile.model);
    fireEvent.change(endpoint, { target: { value: 'https://gateway.test/exact/chat' } }); fireEvent.blur(endpoint);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { endpoint: 'https://gateway.test/exact/chat' }));
    fireEvent.change(model, { target: { value: 'custom-no-catalog-model' } }); fireEvent.blur(model);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { model: 'custom-no-catalog-model' }));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Test connection' })); });
    expect(send).toHaveBeenCalledWith(MessageType.TEST_NATIVE_PROVIDER);
    expect(screen.getByText(CONNECTED)).toBeInTheDocument();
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
    const model = screen.getByLabelText('Default model');
    await waitFor(() => expect(model).toHaveValue(profile.model));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Test connection' })); });
    expect(screen.getByText(CONNECTED)).toBeInTheDocument();

    fireEvent.change(model, { target: { value: 'another/model' } });
    fireEvent.blur(model);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { model: 'another/model' }));
    await waitFor(() => expect(screen.queryByText(CONNECTED)).toBeNull());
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
    expect(screen.getByText(CONNECTED)).toBeInTheDocument();

    const input = screen.getByLabelText('API key');
    fireEvent.change(input, { target: { value: 'rotated-secret-value' } });
    fireEvent.blur(input);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { apiKey: 'rotated-secret-value' }));
    await waitFor(() => expect(screen.queryByText(CONNECTED)).toBeNull());
    expect(document.body.textContent ?? '').not.toContain('rotated-secret-value');
  });

  it('shows a test that failed as an error, with the provider\'s own reason', async () => {
    render(<NativeProviderTestRow />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    const button = screen.getByRole('button', { name: 'Test connection' });
    await waitFor(() => expect(button).toBeEnabled());
    // The core answers it; it does not refuse the request.
    send.mockResolvedValueOnce({ status: 'error', message: '401: wrong key' });
    fireEvent.click(button);
    expect(await screen.findByRole('alert')).toHaveTextContent('401: wrong key');
    expect(screen.queryByText(CONNECTED)).toBeNull();
    fireEvent.click(button);
    expect(await screen.findByText(CONNECTED)).toBeInTheDocument();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('discards a test result that arrives after the profile changed', async () => {
    const client = createTestQueryClient();
    let resolveTest: (value: unknown) => void = () => {};
    render(<><NativeModelRow /><NativeProviderTestRow /></>, { wrapper: makeQueryWrapper(client) });
    const model = screen.getByLabelText('Default model');
    await waitFor(() => expect(model).toHaveValue(profile.model));
    send.mockImplementation((type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.TEST_NATIVE_PROVIDER) return new Promise((resolve) => { resolveTest = resolve; });
      return Promise.resolve({ ...profile, ...(payload ?? {}) });
    });

    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Test connection' })); });
    fireEvent.change(model, { target: { value: 'newer/model' } });
    fireEvent.blur(model);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { model: 'newer/model' }));
    await act(async () => { resolveTest({ status: 'ok', message: '' }); });
    await waitFor(() => expect(screen.queryByText(CONNECTED)).toBeNull());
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

  it('chooses a reasoning effort, and Default clears it so a refusing gateway can be cured', async () => {
    let current: Record<string, unknown> = { ...profile, reasoningEffort: 'max' };
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.UPDATE_NATIVE_PROVIDER) {
        current = { ...current, ...payload };
        if (current.reasoningEffort === null) delete current.reasoningEffort;
      }
      return current;
    });
    const client = createTestQueryClient();
    render(<NativeReasoningEffortRow />, { wrapper: makeQueryWrapper(client) });
    const select = screen.getByRole('combobox', { name: 'Reasoning effort' });
    await waitFor(() => expect(select).toHaveTextContent('Max'));
    fireEvent.click(select);
    fireEvent.click(screen.getByRole('option', { name: 'Default' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { reasoningEffort: null }));
    await waitFor(() => expect(select).toHaveTextContent('Default'));
    fireEvent.click(select);
    fireEvent.click(screen.getByRole('option', { name: 'Low' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { reasoningEffort: 'low' }));
  });

  it('saves request headers as an object, refuses what is not one and clears when empty', async () => {
    send.mockImplementation(async () => ({ ...profile, headers: { 'x-team': 'core' } }));
    const client = createTestQueryClient();
    render(<NativeHeadersRow />, { wrapper: makeQueryWrapper(client) });
    const input = screen.getByLabelText('Request headers');
    await waitFor(() => expect(JSON.parse((input as HTMLTextAreaElement).value)).toEqual({ 'x-team': 'core' }));
    // Leaving it untouched saves nothing.
    fireEvent.blur(input);
    expect(send).not.toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, expect.anything());
    for (const invalid of ['{not json', '["x-team"]', '"x-team"', 'null']) {
      fireEvent.change(input, { target: { value: invalid } });
      fireEvent.blur(input);
      expect(screen.getByRole('alert')).toHaveTextContent('Enter a JSON object');
    }
    expect(send).not.toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, expect.anything());
    fireEvent.change(input, { target: { value: '{"x-team":"platform"}' } });
    expect(screen.queryByRole('alert')).toBeNull();
    fireEvent.blur(input);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { headers: { 'x-team': 'platform' } }));
    fireEvent.change(input, { target: { value: '  ' } });
    fireEvent.blur(input);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { headers: null }));
  });

  it('shows the core\'s own reason when it refuses a header, and names the options for extra body', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.UPDATE_NATIVE_PROVIDER) throw new Error('headers may not set authorization');
      return profile;
    });
    const client = createTestQueryClient();
    render(<><NativeHeadersRow /><NativeExtraBodyRow /></>, { wrapper: makeQueryWrapper(client) });
    expect(screen.getByText(/tool_stream, thinking\.clear_thinking or, on the Anthropic protocol, output_config\.effort/)).toBeInTheDocument();
    const input = screen.getByLabelText('Request headers');
    fireEvent.change(input, { target: { value: '{"authorization":"Bearer x"}' } });
    fireEvent.blur(input);
    expect(await screen.findByRole('alert')).toHaveTextContent('headers may not set authorization');
  });

  it('saves the extra body on the Messages API without the OpenAI-only note', async () => {
    send.mockImplementation(async () => ({ ...profile, protocol: 'anthropic_messages', extraBody: { output_config: { effort: 'low' } } }));
    const client = createTestQueryClient();
    render(<NativeExtraBodyRow />, { wrapper: makeQueryWrapper(client) });
    const input = screen.getByLabelText('Extra request body');
    await waitFor(() => expect(input).toHaveValue(JSON.stringify({ output_config: { effort: 'low' } }, null, 2)));
    expect(screen.queryByText('Used only with the OpenAI-compatible protocol.')).toBeNull();
    fireEvent.change(input, { target: { value: '{"tool_stream":true,"thinking":{"clear_thinking":false}}' } });
    fireEvent.blur(input);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER,
      { extraBody: { tool_stream: true, thinking: { clear_thinking: false } } }));
  });

  it('saves a side model from the box or the gateway list and clears it with an empty box', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_MODELS) return { models: ['cheap-model'], source: 'gateway' };
      return { ...profile, id: 'default', sideModel: 'old-model' };
    });
    const client = createTestQueryClient();
    render(<NativeSideModelRow />, { wrapper: makeQueryWrapper(client) });
    const input = screen.getByLabelText('Side model');
    await waitFor(() => expect(input).toHaveValue('old-model'));
    fireEvent.change(input, { target: { value: '  ' } });
    fireEvent.blur(input);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { sideModel: null }));
    fireEvent.click(screen.getByRole('button', { name: /Refresh/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'cheap-model' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { sideModel: 'cheap-model' }));
  });

  it('saves and clears the embedding model, and lists and deletes the search indexes', async () => {
    let indexes = { indexes: [{ id: 'a1', name: 'acme-j', model: 'Qwen3-Embedding-8B', paths: ['D:/acme-j'],
      updatedAt: '2026-11-13T10:00:00Z', pieces: 4200, bytes: 5 * 1024 * 1024 }], bytes: 5 * 1024 * 1024 };
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_MODELS) return { models: ['Qwen3-Embedding-8B'], source: 'gateway' };
      if (type === MessageType.GET_CODE_INDEXES) return indexes;
      if (type === MessageType.DELETE_CODE_INDEXES) { indexes = { indexes: [], bytes: 0 }; return indexes; }
      return { ...profile, id: 'default', embeddingModel: 'old-embedding' };
    });
    const client = createTestQueryClient();
    render(<NativeEmbeddingModelRow />, { wrapper: makeQueryWrapper(client) });
    const input = screen.getByLabelText('Embedding model');
    await waitFor(() => expect(input).toHaveValue('old-embedding'));
    fireEvent.change(input, { target: { value: ' ' } });
    fireEvent.blur(input);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { embeddingModel: null }));
    fireEvent.click(screen.getByRole('button', { name: /Refresh/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'Qwen3-Embedding-8B' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { embeddingModel: 'Qwen3-Embedding-8B' }));
    // What the indexes hold on this computer, and the one button that removes them.
    expect(await screen.findByText(/Search indexes on this computer: 1, 5/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Delete indexes' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.DELETE_CODE_INDEXES));
    await waitFor(() => expect(screen.queryByText(/Search indexes on this computer/)).not.toBeInTheDocument());
    expect(screen.queryByRole('button', { name: 'Delete indexes' })).not.toBeInTheDocument();
  });

  it('offers summaries by the side model only when a side model is set', async () => {
    send.mockImplementation(async () => profile);
    const client = createTestQueryClient();
    const first = render(<NativeSummaryModelRow />, { wrapper: makeQueryWrapper(client) });
    await waitFor(() => expect(client.getQueryData([MessageType.GET_NATIVE_PROVIDER])).toBeTruthy());
    expect(screen.getByRole('switch', { name: 'Summaries use the side model' })).toBeDisabled();
    // A dead switch says what brings it to life.
    expect(screen.getByText('First choose a side model under Helper models.')).toBeInTheDocument();
    first.unmount();
    send.mockImplementation(async () => ({ ...profile, sideModel: 'cheap-model' }));
    const second = createTestQueryClient();
    render(<NativeSummaryModelRow />, { wrapper: makeQueryWrapper(second) });
    await waitFor(() => expect(second.getQueryData([MessageType.GET_NATIVE_PROVIDER])).toBeTruthy());
    const toggle = screen.getByRole('switch', { name: 'Summaries use the side model' });
    await waitFor(() => expect(toggle).toBeEnabled());
    expect(screen.queryByText(/^First choose a side model/)).toBeNull();
    fireEvent.click(toggle);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { summariesUseSideModel: true }));
  });

  it('shows the cache key on by default and saves its switch', async () => {
    const client = createTestQueryClient();
    render(<NativePromptCacheKeyRow />, { wrapper: makeQueryWrapper(client) });
    await waitFor(() => expect(client.getQueryData([MessageType.GET_NATIVE_PROVIDER])).toBeTruthy());
    const key = screen.getByRole('switch', { name: 'Per-chat cache key' });
    expect(key).toBeChecked();
    fireEvent.click(key);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { promptCacheKey: false }));
  });

  it('says where the window comes from and asks the gateway once when nothing was typed', async () => {
    let gateway = false;
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_MODELS) {
        gateway = true;
        return { models: ['GLM-5.3-Flash'], source: 'gateway' };
      }
      return { ...profile, id: 'default', ...(gateway
        ? { effectiveContextWindow: 500_000, contextWindowSource: 'gateway' }
        : { effectiveContextWindow: 1_000_000, contextWindowSource: 'default' }) };
    });
    const client = createTestQueryClient();
    render(<NativeContextWindowRow />, { wrapper: makeQueryWrapper(client) });
    // The answer changes the source, so the default may be gone by the time this looks.
    expect(await screen.findByText(/from the gateway/)).toHaveTextContent((500_000).toLocaleString());
    expect(screen.getByLabelText('Context window (tokens)')).toHaveAttribute('placeholder', '500000');
    expect(send.mock.calls.filter(([type]) => type === MessageType.GET_NATIVE_MODELS))
      .toEqual([[MessageType.GET_NATIVE_MODELS, { profileId: 'default' }]]);
  });

  it('keeps the default on show when the gateway cannot say, and the number stays editable', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_MODELS) {
        return { models: ['GLM-5.3-Flash'], source: 'default', error: 'HTTP 502' };
      }
      return { ...profile, id: 'default', effectiveContextWindow: 1_000_000, contextWindowSource: 'default' };
    });
    const client = createTestQueryClient();
    render(<NativeContextWindowRow />, { wrapper: makeQueryWrapper(client) });
    expect(await screen.findByText(/this app's default for the model/)).toBeInTheDocument();
    const input = screen.getByLabelText('Context window (tokens)');
    fireEvent.change(input, { target: { value: '200000' } });
    fireEvent.blur(input);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { contextWindow: 200000 }));
  });

  it('does not ask the gateway for a window the user typed, and says it is theirs', async () => {
    send.mockImplementation(async () => ({ ...profile, id: 'default', contextWindow: 64000,
      effectiveContextWindow: 64000, contextWindowSource: 'user' }));
    const client = createTestQueryClient();
    render(<NativeContextWindowRow />, { wrapper: makeQueryWrapper(client) });
    expect(await screen.findByText(/set by you/)).toBeInTheDocument();
    expect(send).not.toHaveBeenCalledWith(MessageType.GET_NATIVE_MODELS, expect.anything());
  });

  it('offers the default model and says the gateway\'s words when the list fails', async () => {
    send.mockImplementation(async (type: string) => (type === MessageType.GET_NATIVE_MODELS
      ? { models: ['GLM-5.3-Flash'], source: 'default', error: 'The gateway answered 502: upstream down' }
      : { ...profile, id: 'default' }));
    const client = createTestQueryClient();
    render(<NativeModelRow />, { wrapper: makeQueryWrapper(client) });
    const refresh = await screen.findByRole('button', { name: /Refresh/ });
    await waitFor(() => expect(refresh).toBeEnabled());
    await act(async () => { fireEvent.click(refresh); });
    expect(await screen.findByRole('alert')).toHaveTextContent('upstream down');
    expect(screen.getByRole('button', { name: 'GLM-5.3-Flash' })).toBeInTheDocument();
    expect(screen.getByLabelText('Default model')).toBeEnabled();
  });

  it('offers only models that can chat as the default and the side model, and every model for speech', async () => {
    send.mockImplementation(async (type: string) => (type === MessageType.GET_NATIVE_MODELS
      ? { models: ['chat-a', 'embedder', 'listener'], source: 'gateway' }
      : { ...profile, id: 'default', embeddingModel: 'embedder', transcriptionModel: 'listener' }));
    const offered = async (row: ReactElement) => {
      const { container, unmount } = render(row, { wrapper: makeQueryWrapper(createTestQueryClient()) });
      const refresh = await screen.findByRole('button', { name: /Refresh/ });
      await waitFor(() => expect(refresh).toBeEnabled());
      await act(async () => { fireEvent.click(refresh); });
      const names = [...container.querySelectorAll('li button[dir="ltr"]')].map(button => button.textContent);
      unmount();
      return names;
    };
    expect(await offered(<NativeModelRow />)).toEqual(['chat-a']);
    expect(await offered(<NativeSideModelRow />)).toEqual(['chat-a']);
    expect(await offered(<NativeTranscriptionModelRow />)).toEqual(['chat-a', 'embedder', 'listener']);
  });
});

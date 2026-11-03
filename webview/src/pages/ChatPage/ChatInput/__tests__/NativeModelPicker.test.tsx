import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType, type NativeProviderFile } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { NativeModelPicker } from '../NativeModelPicker';

const { send, setNativeModelChoice, setNativeModel, sheet } = vi.hoisted(() => ({
  send: vi.fn(),
  setNativeModelChoice: vi.fn(),
  setNativeModel: vi.fn(),
  sheet: {
    session: 'chat-1' as string | null,
    model: null as null | { profileId: string; profileName: string; protocol: 'openai_chat_completions' | 'anthropic_messages'; model: string; imageInput: boolean; choiceMissing: boolean },
  },
}));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: sheet.session, workingDirectory: '/workspace' }),
}));
vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({
    nativeModel: sheet.model,
    setNativeModel,
    setNativeModelChoice,
  }),
}));

const first = { id: 'first', name: 'Gateway', protocol: 'openai_chat_completions' as const,
  endpoint: 'https://gateway.test/v1/chat/completions', model: 'model-a', credentialSource: 'stored' as const,
  hasApiKey: true, requestBudget: 100, imageInput: true, commandEnv: [] };
const second = { id: 'second', name: 'Other provider', protocol: 'anthropic_messages' as const,
  endpoint: 'https://other.test/v1/messages', model: 'claude-a', credentialSource: 'environment' as const,
  hasApiKey: true, requestBudget: 100, imageInput: false, commandEnv: [] };
const provider: NativeProviderFile = { ...first, activeProfileId: 'first', profiles: [first, second] };

beforeEach(() => {
  send.mockReset();
  setNativeModelChoice.mockReset();
  setNativeModel.mockReset();
  sheet.session = 'chat-1';
  sheet.model = { profileId: 'first', profileName: 'Gateway', protocol: 'openai_chat_completions',
    model: 'model-a', imageInput: true, choiceMissing: false };
  send.mockImplementation((type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.GET_NATIVE_PROVIDER) return Promise.resolve(provider);
    if (type === MessageType.GET_NATIVE_MODELS) return Promise.resolve({ models: ['model-a', 'model-b'] });
    if (type === MessageType.SET_NATIVE_MODEL) {
      return Promise.resolve({ type: 'model_switched', profileId: 'second', profileName: 'Other provider',
        protocol: 'anthropic_messages', model: payload?.model });
    }
    return Promise.resolve({});
  });
});

describe('the built-in agent\'s model picker', () => {
  it('lists every profile, warns once about another provider and switches with the exact pair', async () => {
    const client = createTestQueryClient();
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(client) });
    await waitFor(() => expect(screen.getByRole('button', { name: /Other provider/ })).toBeInTheDocument());
    // No warning while the chat stays on its own profile.
    expect(screen.queryByText(/from the next message/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /Other provider/ }));
    // The same human name the Protocol row shows, localized the same way.
    expect(screen.getByText(/Other provider \(Anthropic Messages\) from the next message/)).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Model ID'), { target: { value: 'claude-typed' } });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Use' })); });
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.SET_NATIVE_MODEL, {
      workingDir: '/workspace', sessionId: 'chat-1', profileId: 'second', model: 'claude-typed',
    }));
    // The chip and the attachment button follow the new profile immediately.
    expect(setNativeModel).toHaveBeenCalledWith(expect.objectContaining({
      profileId: 'second', profileName: 'Other provider', model: 'claude-typed', imageInput: false, choiceMissing: false,
    }));
  });

  it('lists the provider\'s own models and applies a listed one', async () => {
    const client = createTestQueryClient();
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(client) });
    const listed = await screen.findByRole('button', { name: /model-b/ });
    await act(async () => { fireEvent.click(listed); });
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.SET_NATIVE_MODEL, {
      workingDir: '/workspace', sessionId: 'chat-1', profileId: 'first', model: 'model-b',
    }));
    // Refresh asks again with the explicit bypass flag.
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: /Refresh/ })); });
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.GET_NATIVE_MODELS, { profileId: 'first', refresh: true }));
  });

  it('carries a choice made before the first message with that send instead of storing it', async () => {
    sheet.session = null;
    sheet.model = null;
    const client = createTestQueryClient();
    const close = vi.fn();
    render(<NativeModelPicker onClose={close} />, { wrapper: makeQueryWrapper(client) });
    fireEvent.change(await screen.findByLabelText('Model ID'), { target: { value: 'typed-model' } });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Use' })); });
    expect(setNativeModelChoice).toHaveBeenCalledWith({ profileId: 'first', model: 'typed-model' });
    expect(send).not.toHaveBeenCalledWith(MessageType.SET_NATIVE_MODEL, expect.anything());
    expect(close).toHaveBeenCalled();
  });

  it('reports a provider that has no list endpoint and keeps the typed field usable', async () => {
    send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_PROVIDER) return Promise.resolve(provider);
      if (type === MessageType.GET_NATIVE_MODELS) {
        return Promise.reject(new Error('This provider has no documented model-list endpoint here; type the model ID instead.'));
      }
      return Promise.resolve({});
    });
    const client = createTestQueryClient();
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(client) });
    expect(await screen.findByRole('alert')).toHaveTextContent('type the model ID instead');
    expect(screen.getByLabelText('Model ID')).toBeEnabled();
  });

  it('says when the chat\'s saved profile was deleted', async () => {
    sheet.model = { profileId: 'gone', profileName: 'Deleted', protocol: 'openai_chat_completions',
      model: 'model-a', imageInput: true, choiceMissing: true };
    const client = createTestQueryClient();
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(client) });
    expect(await screen.findByText(/provider profile was deleted/)).toBeInTheDocument();
  });

  it('offers the default model beside the gateway\'s words when the list fails', async () => {
    send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_PROVIDER) return Promise.resolve(provider);
      if (type === MessageType.GET_NATIVE_MODELS) {
        return Promise.resolve({ models: ['GLM-5.3-Flash'], source: 'default', error: 'The gateway answered 503: down for maintenance' });
      }
      return Promise.resolve({});
    });
    const client = createTestQueryClient();
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(client) });
    expect(await screen.findByRole('alert')).toHaveTextContent('down for maintenance');
    expect(screen.getByRole('button', { name: /GLM-5\.3-Flash/ })).toBeInTheDocument();
    expect(screen.getByLabelText('Model ID')).toBeEnabled();
  });

  it('chooses the profile\'s reasoning effort, and Default clears it so a refusal can be cured', async () => {
    let current: NativeProviderFile = { ...provider, profiles: [{ ...first, reasoningEffort: 'max' }, second] };
    send.mockImplementation((type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.GET_NATIVE_MODELS) return Promise.resolve({ models: ['model-a'] });
      if (type === MessageType.UPDATE_NATIVE_PROVIDER) {
        const effort = payload?.reasoningEffort as 'low' | 'high' | 'max' | null;
        const { reasoningEffort: _dropped, ...rest } = current.profiles![0];
        current = { ...current, profiles: [effort ? { ...rest, reasoningEffort: effort } : rest, second] };
      }
      return Promise.resolve(current);
    });
    const client = createTestQueryClient();
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(client) });
    const group = await screen.findByRole('group', { name: 'Reasoning effort' });
    expect(within(group).getByRole('button', { name: 'Max' })).toHaveAttribute('aria-pressed', 'true');
    await act(async () => { fireEvent.click(within(group).getByRole('button', { name: 'Default' })); });
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { profileId: 'first', reasoningEffort: null }));
    await waitFor(() => expect(within(group).getByRole('button', { name: 'Default' })).toHaveAttribute('aria-pressed', 'true'));
    await act(async () => { fireEvent.click(within(group).getByRole('button', { name: 'High' })); });
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { profileId: 'first', reasoningEffort: 'high' }));
  });

  it('says why a reasoning effort could not be saved', async () => {
    send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_PROVIDER) return Promise.resolve(provider);
      if (type === MessageType.GET_NATIVE_MODELS) return Promise.resolve({ models: ['model-a'] });
      return Promise.reject(new Error('could not write the provider file'));
    });
    const client = createTestQueryClient();
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(client) });
    const low = await screen.findByRole('button', { name: 'Low' });
    await act(async () => { fireEvent.click(low); });
    expect(await screen.findByRole('alert')).toHaveTextContent('could not write the provider file');
  });

  it('has no reasoning effort for a protocol that does not send it', async () => {
    const client = createTestQueryClient();
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(client) });
    await screen.findByRole('group', { name: 'Reasoning effort' });
    fireEvent.click(screen.getByRole('button', { name: /Other provider/ }));
    await waitFor(() => expect(screen.queryByRole('group', { name: 'Reasoning effort' })).toBeNull());
  });
});

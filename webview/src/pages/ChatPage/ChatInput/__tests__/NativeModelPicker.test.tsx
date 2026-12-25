import { act, fireEvent, render, renderHook, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { Route } from '@/router';
import { MessageType, type NativeProviderFile } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { editProfile, useEditedProfileId } from '@/pages/SettingsPage/Model/useShownProfile';
import { OPEN_NATIVE_SETUP_EVENT } from '@/utils/openNativeSetup';
import { OPEN_SETTINGS_EVENT } from '@/utils/openSettingsAt';
import { NativeModelPicker } from '../NativeModelPicker';

const { send, setNativeModelChoice, setNativeModel, sheet } = vi.hoisted(() => ({
  send: vi.fn(),
  setNativeModelChoice: vi.fn(),
  setNativeModel: vi.fn(),
  sheet: {
    session: 'chat-1' as string | null,
    model: null as null | { profileId: string; profileName: string; protocol: 'openai_chat_completions' | 'anthropic_messages'; model: string; imageInput: boolean; choiceMissing: boolean },
    choice: null as null | { profileId: string; model: string },
  },
}));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: sheet.session, workingDirectory: '/workspace' }),
}));
vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({
    nativeModel: sheet.model,
    nativeModelChoice: sheet.choice,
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
  sheet.choice = null;
  editProfile(null);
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
  it('starts the keyboard at the chat\'s profile and goes along the choices, not out of the field for an ID', async () => {
    sheet.model = { ...sheet.model!, profileId: 'second', profileName: 'Other provider', model: 'claude-a' };
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    const other = await screen.findByRole('button', { name: /Other provider/ });
    await waitFor(() => expect(other).toHaveFocus());
    const model = await screen.findByRole('button', { name: 'model-b' });
    // Its models have come, and the keyboard is where it was.
    expect(other).toHaveFocus();

    const press = (key: string) => fireEvent.keyDown(document.activeElement!, { key });
    press('ArrowUp');
    expect(screen.getByRole('button', { name: /Gateway/ })).toHaveFocus();
    model.focus();
    press('ArrowUp');
    expect(screen.getByRole('button', { name: 'model-a' })).toHaveFocus();
    press('End');
    expect(screen.getByRole('button', { name: 'Close' })).toHaveFocus();

    const field = screen.getByRole('textbox');
    field.focus();
    expect(press('Home')).toBe(true);
    expect(press('ArrowDown')).toBe(true);
    expect(field).toHaveFocus();
  });

  it('keeps the keyboard on what was pressed while it is saved', async () => {
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    const model = await screen.findByRole('button', { name: 'model-b' });
    const answer = send.getMockImplementation()!;
    let refuse: (error: Error) => void = () => {};
    send.mockImplementation((type: string, payload?: Record<string, unknown>) => (
      type === MessageType.SET_NATIVE_MODEL || type === MessageType.UPDATE_NATIVE_PROVIDER
        ? new Promise((_, reject) => { refuse = reject; })
        : answer(type, payload)
    ));
    for (const [button, type] of [[model, MessageType.SET_NATIVE_MODEL], [screen.getByRole('button', { name: 'High' }), MessageType.UPDATE_NATIVE_PROVIDER]] as const) {
      button.focus();
      fireEvent.click(button);
      expect(button).toHaveAttribute('aria-disabled', 'true');
      expect(button).toHaveFocus();
      // A second press while the first is under way asks for nothing.
      fireEvent.click(button);
      expect(send.mock.calls.filter(([sent]) => sent === type)).toHaveLength(1);
      await act(async () => { refuse(new Error('Not now')); });
      expect(await screen.findByRole('alert')).toHaveTextContent('Not now');
      expect(button).not.toHaveAttribute('aria-disabled');
      expect(button).toHaveFocus();
    }
  });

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

  it('says what a choice reaches: this chat, or every chat of the profile', async () => {
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    const effort = await screen.findByRole('group', { name: 'Reasoning effort' });
    const model = await screen.findByRole('button', { name: 'model-b' });
    expect(screen.getAllByRole('heading').map(heading => heading.textContent)).toEqual(['This chat', 'All chats of this profile']);
    const [chat, all] = screen.getAllByRole('heading');
    const follows = (before: Element, after: Element) => Boolean(before.compareDocumentPosition(after) & Node.DOCUMENT_POSITION_FOLLOWING);
    expect(follows(chat, model) && follows(model, screen.getByLabelText('Model ID'))).toBe(true);
    expect(follows(screen.getByLabelText('Model ID'), all) && follows(all, effort)).toBe(true);
  });

  it('names the profile\'s default model and opens its settings row, on the profile it shows', async () => {
    const opened: unknown[] = [];
    const listen = (event: Event) => opened.push((event as CustomEvent).detail);
    window.addEventListener(OPEN_SETTINGS_EVENT, listen);
    const close = vi.fn();
    const wrapper = makeQueryWrapper(createTestQueryClient());
    render(<NativeModelPicker onClose={close} />, { wrapper });
    const edited = renderHook(() => useEditedProfileId());
    fireEvent.click(await screen.findByRole('button', { name: /Default model: model-a/ }));
    expect(opened).toEqual([{ route: Route.SETTINGS_MODEL, agent: 'native', settingId: 'native-model' }]);
    expect(close).toHaveBeenCalledTimes(1);
    expect(edited.result.current).toBeNull();

    // A profile that sends no reasoning effort has a default model all the same.
    fireEvent.click(screen.getByRole('button', { name: /Other provider/ }));
    fireEvent.click(screen.getByRole('button', { name: /Default model: claude-a/ }));
    expect(opened).toHaveLength(2);
    expect(edited.result.current).toBe('second');
    window.removeEventListener(OPEN_SETTINGS_EVENT, listen);
  });

  it('says when a profile has no default model yet', async () => {
    const bare = { ...first, model: '' };
    send.mockImplementation((type: string) => Promise.resolve(type === MessageType.GET_NATIVE_PROVIDER
      ? { ...provider, ...bare, profiles: [bare] } : { models: [] }));
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    expect(await screen.findByRole('button', { name: /No default model chosen/ })).toBeInTheDocument();
  });

  it('marks the model the next message goes to, before the chat has one of its own too', async () => {
    sheet.session = null;
    sheet.model = null;
    const marked = () => screen.getAllByRole('button', { pressed: true, name: /^model-/ }).map(button => button.textContent);
    const { unmount } = render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    await screen.findByRole('button', { name: 'model-b' });
    expect(marked()).toEqual(['model-a']);
    unmount();

    // One that was picked waits for the first message.
    sheet.choice = { profileId: 'first', model: 'model-b' };
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    await screen.findByRole('button', { name: 'model-b' });
    expect(marked()).toEqual(['model-b']);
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

  it('offers no model of one profile under another, however late its list comes', async () => {
    const asked: Record<string, (value: unknown) => void> = {};
    send.mockImplementation((type: string, payload?: Record<string, unknown>) => (type === MessageType.GET_NATIVE_MODELS
      ? new Promise((resolve) => { asked[String(payload?.profileId)] = resolve; }) : Promise.resolve(provider)));
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    await waitFor(() => expect(asked.first).toBeDefined());
    fireEvent.click(screen.getByRole('button', { name: /Other provider/ }));
    await waitFor(() => expect(asked.second).toBeDefined());
    await act(async () => { asked.second({ models: ['claude-b'] }); });
    await act(async () => { asked.first({ models: ['model-b'] }); });
    expect(screen.getByRole('button', { name: 'claude-b' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'model-b' })).toBeNull();

    // Nor while the other one's list is still on its way.
    fireEvent.click(screen.getByRole('button', { name: /Gateway/ }));
    expect(screen.queryByRole('button', { name: 'claude-b' })).toBeNull();
    expect(screen.getByRole('button', { name: /Listing/ })).toBeDisabled();
  });

  it('leaves out the models the profile names for code search and speech', async () => {
    send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_PROVIDER) {
        const own = { ...first, embeddingModel: 'embedder', transcriptionModel: 'listener' };
        return Promise.resolve({ ...provider, ...own, profiles: [own, second] });
      }
      return Promise.resolve({ models: ['model-a', 'embedder', 'model-b', 'listener'] });
    });
    render(<NativeModelPicker onClose={() => {}} />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    expect(await screen.findByRole('button', { name: 'model-b' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'embedder' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'listener' })).toBeNull();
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

  it('leads to the setup while the connection has no address or key, instead of asking for its models', async () => {
    const opened: unknown[] = [];
    const settings = (event: Event) => opened.push((event as CustomEvent).detail);
    const setup = () => opened.push('setup');
    window.addEventListener(OPEN_SETTINGS_EVENT, settings);
    window.addEventListener(OPEN_NATIVE_SETUP_EVENT, setup);
    const bare = [{ ...first, endpoint: '', hasApiKey: false }, { ...second, hasApiKey: false }];
    send.mockImplementation((type: string) => Promise.resolve(type === MessageType.GET_NATIVE_PROVIDER
      ? { ...provider, ...bare[0], profiles: bare } : {}));
    const wrapper = makeQueryWrapper(createTestQueryClient());
    render(<NativeModelPicker onClose={() => {}} />, { wrapper });
    expect(await screen.findByText(/has no address or key yet/)).toBeInTheDocument();
    expect(screen.queryByLabelText('Model ID')).toBeNull();
    expect(send).not.toHaveBeenCalledWith(MessageType.GET_NATIVE_MODELS, expect.anything());
    fireEvent.click(screen.getByRole('button', { name: 'Set up the connection' }));
    // The steps are the active profile's; another one opens on its own rows.
    fireEvent.click(screen.getByRole('button', { name: /Other provider/ }));
    // There is nothing to choose there yet, so the chat goes nowhere either.
    expect(screen.queryByText(/from the next message/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Set up the connection' }));
    expect(opened).toEqual(['setup', { route: Route.SETTINGS_MODEL, agent: 'native', settingId: 'native-endpoint' }]);
    window.removeEventListener(OPEN_SETTINGS_EVENT, settings);
    window.removeEventListener(OPEN_NATIVE_SETUP_EVENT, setup);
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

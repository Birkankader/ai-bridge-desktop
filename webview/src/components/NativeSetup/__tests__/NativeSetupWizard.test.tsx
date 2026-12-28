import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { ChatHarnessContext } from '@/hooks/useChatHarness';
import type { HarnessId, NativeProviderFile } from '@/shared';
import { SettingKey } from '@/types/settings';

const provider = vi.hoisted(() => ({
  data: undefined as unknown,
  update: vi.fn(),
  models: vi.fn(),
  test: vi.fn(),
}));
const appSettings = vi.hoisted(() => ({
  value: null as null | { isLoading: boolean; settings: Record<string, unknown>; updateSettingWithScope: ReturnType<typeof vi.fn> },
}));

vi.mock('@/pages/SettingsPage/Model/useNativeProvider', () => ({
  useNativeProvider: () => ({ data: provider.data, update: provider.update, models: provider.models, test: provider.test }),
}));
vi.mock('@/contexts/SettingsContext', () => ({ useSettingsOrNull: () => appSettings.value }));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({
    workingDirectory: '/work/app', inputMode: 'ask_before_edit', sessions: [],
    availableModes: ['ask_before_edit', 'plan', 'bypass'], setInputMode: vi.fn(),
  }),
}));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: undefined }) }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ appendMessage: vi.fn() }), useChatNativeModelOrNull: () => null }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: vi.fn() }));

import { EmptyState } from '@/pages/ChatPage/EmptyState';
import { NativeSetupWizard, offersNativeSetup } from '../NativeSetupWizard';

const empty = { id: 'default', endpoint: '', model: 'GLM-5.3-Flash', hasApiKey: false, profiles: [{ id: 'default', endpoint: '', hasApiKey: false }] };
const SECRET = 'test-key-not-real';

function mount(harness: HarnessId = 'native') {
  return render(<ChatHarnessContext.Provider value={harness}><EmptyState /></ChatHarnessContext.Provider>);
}

const wizard = () => screen.queryByRole('form', { name: 'Connect the built-in agent' });
const next = () => fireEvent.click(screen.getByRole('button', { name: 'Next' }));

function throughEndpointAndKey() {
  fireEvent.change(screen.getByLabelText('Endpoint URL'), { target: { value: ' https://gateway.example/v1/chat/completions ' } });
  next();
  fireEvent.change(screen.getByLabelText('API key'), { target: { value: SECRET } });
  next();
}

beforeEach(() => {
  provider.data = empty;
  provider.update.mockReset().mockResolvedValue(undefined);
  provider.models.mockReset().mockResolvedValue({ models: ['GLM-5.3-Flash', 'other'], source: 'gateway' });
  provider.test.mockReset().mockResolvedValue({ status: 'ok', message: 'The saved provider completed a streaming response.' });
  appSettings.value = { isLoading: false, settings: {}, updateSettingWithScope: vi.fn().mockResolvedValue(undefined) };
});
afterEach(cleanup);

describe('when the first-run setup is offered', () => {
  it('is offered on a clean install of the built-in agent', () => {
    mount();
    expect(wizard()).toBeInTheDocument();
  });

  it('goes on at the key when the office gives the gateway meanwhile, but never over a typed address', () => {
    const start = 'https://gateway.default/api/v1/chat/completions';
    const given = { ...empty, endpoint: start, defaultEndpoint: start, model: 'Acme-Large',
      profiles: [{ id: 'default', endpoint: start, hasApiKey: false }] };
    const { rerender } = render(<NativeSetupWizard onClose={vi.fn()} />);
    provider.data = given;
    rerender(<NativeSetupWizard onClose={vi.fn()} />);
    expect(screen.getByLabelText('API key')).toBeInTheDocument();
    cleanup();

    provider.data = empty;
    const typed = render(<NativeSetupWizard onClose={vi.fn()} />);
    fireEvent.change(screen.getByLabelText('Endpoint URL'), { target: { value: 'https://mine' } });
    provider.data = given;
    typed.rerender(<NativeSetupWizard onClose={vi.fn()} />);
    expect(screen.getByLabelText('Endpoint URL')).toHaveValue('https://mine');
  });

  it('never reaches a Claude Code user, whatever the provider file holds', () => {
    mount('claude');
    expect(wizard()).toBeNull();
    expect(offersNativeSetup(empty as unknown as NativeProviderFile, 'opencode', false)).toBe(false);
  });

  it('is offered on a new install whose profiles carry only the endpoint they start on, which it keeps', () => {
    const start = 'https://gateway.default/api/v1/chat/completions';
    provider.data = { ...empty, endpoint: start, defaultEndpoint: start,
      profiles: [{ id: 'default', endpoint: start, hasApiKey: false }, { id: 'b', endpoint: start, hasApiKey: false }] };
    mount();
    expect(wizard()).toBeInTheDocument();
    // It starts at the key, naming the gateway the key goes to.
    expect(screen.getByLabelText('API key')).toBeInTheDocument();
    expect(screen.getByText('Gateway: gateway.default')).toBeInTheDocument();
  });

  it('never reaches a user who has any profile with an endpoint or a key, even an unfinished one', () => {
    const start = 'https://gateway.default/api/v1/chat/completions';
    for (const profile of [
      { id: 'b', endpoint: 'https://x.example/v1/chat/completions', hasApiKey: false },
      { id: 'b', endpoint: '', hasApiKey: true },
      // The endpoint a profile starts on is no setup, but a key beside it is one.
      { id: 'b', endpoint: start, hasApiKey: true },
    ]) {
      provider.data = { ...empty, defaultEndpoint: start, profiles: [empty.profiles[0], profile] };
      const { unmount } = mount();
      expect(wizard()).toBeNull();
      unmount();
    }
  });

  it('stays closed once finished or skipped', () => {
    appSettings.value!.settings[SettingKey.NATIVE_SETUP_CLOSED] = true;
    mount();
    expect(wizard()).toBeNull();
    // What is left is the way into Settings the welcome screen always had.
    expect(screen.getByRole('button', { name: 'Set up the built-in agent' })).toBeInTheDocument();
  });

  it('does not flash before the settings have answered, nor when the provider file cannot be read', () => {
    appSettings.value!.isLoading = true;
    const first = mount();
    expect(wizard()).toBeNull();
    first.unmount();
    appSettings.value!.isLoading = false;
    provider.data = undefined;
    mount();
    expect(wizard()).toBeNull();
  });
});

describe('the steps', () => {
  it('saves endpoint, protocol and key together, once, and never renders the key back', async () => {
    mount();
    expect(provider.update).not.toHaveBeenCalled();
    throughEndpointAndKey();
    await waitFor(() => expect(provider.update).toHaveBeenCalledTimes(1));
    expect(provider.update).toHaveBeenCalledWith({
      profileId: 'default',
      endpoint: 'https://gateway.example/v1/chat/completions',
      protocol: 'openai_chat_completions',
      apiKey: SECRET,
    });
    await screen.findByLabelText('Model');
    expect(document.body.innerHTML).not.toContain(SECRET);
    // Going back shows an empty field, not the key.
    fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    expect((screen.getByLabelText('API key') as HTMLInputElement).value).toBe('');
  });

  it('takes the Anthropic protocol from a Messages API URL', async () => {
    mount();
    fireEvent.click(screen.getByRole('button', { name: 'Anthropic' }));
    expect((screen.getByLabelText('Endpoint URL') as HTMLInputElement).value).toBe('https://api.anthropic.com/v1/messages');
    next();
    fireEvent.change(screen.getByLabelText('API key'), { target: { value: SECRET } });
    next();
    await waitFor(() => expect(provider.update).toHaveBeenCalledWith(expect.objectContaining({ protocol: 'anthropic_messages' })));
  });

  it('stays on the key with the core\'s own words when the save is refused, and keeps the typed key for a retry', async () => {
    provider.update.mockRejectedValueOnce(new Error('Use HTTPS (or loopback HTTP), without URL credentials, query or fragment.'));
    mount();
    throughEndpointAndKey();
    expect(await screen.findByRole('alert')).toHaveTextContent('Use HTTPS');
    expect((screen.getByLabelText('API key') as HTMLInputElement).value).toBe(SECRET);
    expect(provider.models).not.toHaveBeenCalled();
  });

  it('offers the gateway\'s models and moves off a default it does not have', async () => {
    provider.models.mockResolvedValue({ models: ['alpha', 'beta'], source: 'gateway' });
    mount();
    throughEndpointAndKey();
    await waitFor(() => expect((screen.getByLabelText('Model') as HTMLInputElement).value).toBe('alpha'));
    expect(provider.models).toHaveBeenCalledWith('default', true);
    fireEvent.click(screen.getByRole('button', { name: 'beta' }));
    expect((screen.getByLabelText('Model') as HTMLInputElement).value).toBe('beta');
  });

  it('offers and proposes only models that can chat, and still takes any ID that is typed', async () => {
    provider.data = { ...empty, embeddingModel: 'embedder', transcriptionModel: 'listener' };
    provider.models.mockResolvedValue({ models: ['embedder', 'listener', 'alpha'], source: 'gateway' });
    mount();
    throughEndpointAndKey();
    await waitFor(() => expect((screen.getByLabelText('Model') as HTMLInputElement).value).toBe('alpha'));
    expect(screen.getByRole('button', { name: 'alpha' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'embedder' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'listener' })).toBeNull();
    fireEvent.change(screen.getByLabelText('Model'), { target: { value: 'listener' } });
    // What is chosen is on the list, whatever it is for.
    expect(screen.getByRole('button', { name: 'listener' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    await waitFor(() => expect(provider.update).toHaveBeenLastCalledWith({ profileId: 'default', model: 'listener' }));
  });

  it('keeps GLM-5.3-Flash editable with the gateway\'s words when the list fails', async () => {
    provider.models.mockResolvedValue({ models: ['GLM-5.3-Flash'], source: 'default', error: 'HTTP 404: no such route' });
    mount();
    throughEndpointAndKey();
    expect(await screen.findByRole('alert')).toHaveTextContent('HTTP 404: no such route');
    const field = screen.getByLabelText('Model') as HTMLInputElement;
    expect(field.value).toBe('GLM-5.3-Flash');
    fireEvent.change(field, { target: { value: 'my-model' } });
    expect(field.value).toBe('my-model');
  });

  it('does not overwrite what the user typed when the list arrives late', async () => {
    let answer: (value: unknown) => void = () => {};
    provider.models.mockReturnValue(new Promise((resolve) => { answer = resolve; }));
    mount();
    throughEndpointAndKey();
    fireEvent.change(await screen.findByLabelText('Model'), { target: { value: 'typed' } });
    answer({ models: ['alpha'], source: 'gateway' });
    await screen.findByRole('button', { name: 'alpha' });
    expect((screen.getByLabelText('Model') as HTMLInputElement).value).toBe('typed');
  });

  it('reports the gateway\'s own words from the test, after saving the model it asks about', async () => {
    provider.test.mockResolvedValue({ status: 'error', message: 'HTTP 401: invalid api key' });
    mount();
    throughEndpointAndKey();
    fireEvent.change(await screen.findByLabelText('Model'), { target: { value: 'typed' } });
    fireEvent.click(screen.getByRole('button', { name: 'Send a test request' }));
    expect(await screen.findByText('HTTP 401: invalid api key')).toHaveAttribute('role', 'alert');
    expect(provider.update).toHaveBeenLastCalledWith({ profileId: 'default', model: 'typed' });
    expect(provider.test).toHaveBeenCalledWith('default');
  });

  it('says in the app\'s own words that the test passed', async () => {
    mount();
    throughEndpointAndKey();
    fireEvent.change(await screen.findByLabelText('Model'), { target: { value: 'typed' } });
    fireEvent.click(screen.getByRole('button', { name: 'Send a test request' }));
    expect(await screen.findByText('The connection works: the model answered.')).toHaveAttribute('role', 'status');
  });

  it('never makes the test a condition of finishing: a test that hangs holds nothing', async () => {
    provider.test.mockReturnValue(new Promise(() => {}));
    mount();
    throughEndpointAndKey();
    await screen.findByLabelText('Model');
    fireEvent.click(screen.getByRole('button', { name: 'Send a test request' }));
    fireEvent.click(screen.getByRole('button', { name: 'Skip for now' }));
    expect(wizard()).toBeNull();
  });

  it('stays open through its own save and closes for good at Done', async () => {
    const { rerender } = mount();
    throughEndpointAndKey();
    await screen.findByLabelText('Model');
    // The save just made a connection, so the offer itself has ended.
    provider.data = { ...empty, endpoint: 'https://gateway.example/v1/chat/completions', hasApiKey: true };
    rerender(<ChatHarnessContext.Provider value="native"><EmptyState /></ChatHarnessContext.Provider>);
    expect(wizard()).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    await waitFor(() => expect(wizard()).toBeNull());
    expect(appSettings.value!.updateSettingWithScope).toHaveBeenCalledWith(SettingKey.NATIVE_SETUP_CLOSED, true, 'global');
  });

  it('keeps Done on screen with the reason when the model cannot be saved', async () => {
    mount();
    throughEndpointAndKey();
    fireEvent.change(await screen.findByLabelText('Model'), { target: { value: 'x' } });
    provider.update.mockRejectedValueOnce(new Error('The model could not be saved.'));
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(await screen.findByText('The model could not be saved.')).toBeInTheDocument();
    expect(appSettings.value!.updateSettingWithScope).not.toHaveBeenCalled();
    expect(screen.getByRole('button', { name: 'Done' })).toBeEnabled();
  });

  it('can be skipped from the first step, saves nothing and marks it closed', () => {
    mount();
    fireEvent.click(screen.getByRole('button', { name: 'Skip for now' }));
    expect(wizard()).toBeNull();
    expect(provider.update).not.toHaveBeenCalled();
    expect(appSettings.value!.updateSettingWithScope).toHaveBeenCalledWith(SettingKey.NATIVE_SETUP_CLOSED, true, 'global');
  });

  it('still lets the user out while the mark is being saved or never gets saved', () => {
    appSettings.value!.updateSettingWithScope.mockReturnValue(new Promise(() => {}));
    mount();
    fireEvent.click(screen.getByRole('button', { name: 'Skip for now' }));
    expect(wizard()).toBeNull();
  });
});

describe('the address a new profile starts on', () => {
  const start = 'https://gateway.default/api/v1/chat/completions';
  const prefilled = () => {
    provider.data = { ...empty, endpoint: start, defaultEndpoint: start,
      profiles: [{ id: 'default', endpoint: start, hasApiKey: false }] };
  };

  it('opens on the key as step 1 of 2, with no Back', () => {
    prefilled();
    mount();
    expect(screen.getByText('Step 1 of 2')).toBeInTheDocument();
    expect(screen.getByLabelText('API key')).toBeInTheDocument();
    expect(screen.queryByLabelText('Endpoint URL')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Back' })).toBeNull();
  });

  it('counts the model as step 2 of 2 and saves the kept address with the key', async () => {
    prefilled();
    mount();
    fireEvent.change(screen.getByLabelText('API key'), { target: { value: SECRET } });
    next();
    await waitFor(() => expect(provider.update).toHaveBeenCalledWith({
      profileId: 'default', endpoint: start, protocol: 'openai_chat_completions', apiKey: SECRET,
    }));
    await screen.findByLabelText('Model');
    expect(screen.getByText('Step 2 of 2')).toBeInTheDocument();
  });

  it('shows the endpoint again with Change, and counts three steps from then on', () => {
    prefilled();
    mount();
    fireEvent.click(screen.getByRole('button', { name: 'Change' }));
    expect((screen.getByLabelText('Endpoint URL') as HTMLInputElement).value).toBe(start);
    expect(screen.getByText('Step 1 of 3')).toBeInTheDocument();
    next();
    expect(screen.getByText('Step 2 of 3')).toBeInTheDocument();
    expect(screen.queryByText('Gateway: gateway.default')).toBeNull();
    // Back from the key goes to the address now.
    fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    expect(screen.getByLabelText('Endpoint URL')).toBeInTheDocument();
  });

  it('starts at the endpoint when the address is one the user typed, or there is none', () => {
    provider.data = { ...empty, endpoint: '', defaultEndpoint: start };
    const first = mount();
    expect(screen.getByLabelText('Endpoint URL')).toBeInTheDocument();
    expect(screen.getByText('Step 1 of 3')).toBeInTheDocument();
    first.unmount();
    // A typed one is an existing setup, so the welcome screen offers nothing; the dialog still can.
    provider.data = { ...empty, endpoint: 'https://mine.example/v1/chat/completions', defaultEndpoint: start };
    render(<NativeSetupWizard onClose={vi.fn()} />);
    expect((screen.getByLabelText('Endpoint URL') as HTMLInputElement).value).toBe('https://mine.example/v1/chat/completions');
    expect(screen.getByText('Step 1 of 3')).toBeInTheDocument();
  });

  it('waits for the provider before it picks a step, and can be left meanwhile', () => {
    provider.data = undefined;
    const onClose = vi.fn();
    render(<NativeSetupWizard onClose={onClose} />);
    expect(screen.getByRole('status')).toHaveTextContent('Reading the connection…');
    expect(screen.queryByLabelText('Endpoint URL')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Skip for now' }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});

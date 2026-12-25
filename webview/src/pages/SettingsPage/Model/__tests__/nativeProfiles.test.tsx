import { StrictMode } from 'react';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType, type NativeProviderFile, type NativeProviderProfile } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { NativeProfilesPanel } from '../NativeProfilesPanel';
import { NativeConnectionTitle } from '../NativeConnectionTitle';
import { NativeApiKeyRow } from '../NativeApiKeyRow';
import { NativeEndpointRow } from '../NativeEndpointRow';
import { NativeModelRow } from '../NativeModelRow';
import { NativeProviderTestRow } from '../NativeProviderTestRow';
import { HelperModelsTitle } from '../ProfileBoxTitle';
import { editProfile } from '../useShownProfile';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));

const base = { protocol: 'openai_chat_completions' as const, endpoint: 'https://gateway.test/v1/chat/completions',
  model: 'model-a', credentialSource: 'stored' as const, hasApiKey: true, requestBudget: 100,
  imageInput: false, commandEnv: [] };
const first: NativeProviderProfile = { ...base, id: 'first', name: 'Gateway' };
const second: NativeProviderProfile = { ...base, id: 'second', name: 'Second', model: 'model-b', endpoint: '', hasApiKey: false };
const withAddress: NativeProviderProfile = { ...second, endpoint: 'https://second.test/v1/chat/completions' };

/** What the core holds: a request changes one profile, and every answer mirrors the active one. */
let profiles: NativeProviderProfile[];
let active: string;
const file = (): NativeProviderFile =>
  ({ ...profiles.find(profile => profile.id === active)!, activeProfileId: active, profiles });
const answer = async (type: string, payload: Record<string, unknown> = {}): Promise<unknown> => {
  const { profileId, activeProfileId, fromProfileId, name, apiKey, ...patch } = payload;
  if (type === MessageType.TEST_NATIVE_PROVIDER) return { status: 'ok', message: '' };
  if (type === MessageType.GET_NATIVE_MODELS) return { status: 'ok', models: [], source: 'gateway' };
  if (type === MessageType.CREATE_NATIVE_PROFILE) {
    const source = profiles.find(profile => profile.id === fromProfileId);
    profiles = [...profiles, { ...(source ?? { ...base, endpoint: '', model: '' }), hasApiKey: false, id: `made-${profiles.length}`, name: String(name) }];
  }
  if (type === MessageType.DELETE_NATIVE_PROFILE) profiles = profiles.filter(profile => profile.id !== profileId);
  if (type === MessageType.UPDATE_NATIVE_PROVIDER) {
    if (activeProfileId) active = String(activeProfileId);
    profiles = profiles.map(profile => (profile.id === (profileId ?? active)
      ? { ...profile, ...patch, ...(name ? { name: String(name) } : {}), ...(apiKey ? { hasApiKey: true } : {}) } : profile));
  }
  return file();
};

/** The list, and rows of the box under it. */
const page = () => (
  <>
    <NativeProfilesPanel />
    <h2><NativeConnectionTitle /></h2>
    <NativeEndpointRow />
    <NativeApiKeyRow />
    <NativeModelRow />
    <NativeProviderTestRow />
  </>
);
const draw = async (tree = page()) => {
  const view = render(tree, { wrapper: makeQueryWrapper(createTestQueryClient()) });
  await screen.findAllByText('Active');
  return view;
};
const press = async (name: string, at = 0) => {
  await act(async () => { fireEvent.click(screen.getAllByRole('button', { name })[at]); });
};
const heading = () => screen.getByRole('heading', { name: /AI Bridge connection/ });

beforeEach(() => {
  profiles = [first, second];
  active = 'first';
  send.mockReset().mockImplementation(answer);
});

describe('named provider profiles', () => {
  it('marks the active profile and makes another one the default for new chats', async () => {
    await draw(<NativeProfilesPanel />);
    expect(screen.getAllByText('Active')).toHaveLength(1);
    await press('Use for new chats');
    expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { activeProfileId: 'second' });
  });

  it('says of the active profile only what the rows below do not', async () => {
    profiles = [first, withAddress];
    await draw(<NativeProfilesPanel />);
    // One of each: the other profile's.
    expect(screen.getAllByText(/OpenAI Chat Completions/)).toHaveLength(1);
    expect(screen.getByText(/model-b · No API key configured/)).toBeInTheDocument();
    expect(screen.queryByText(/model-a/)).toBeNull();
    expect(screen.queryByText(first.endpoint)).toBeNull();
    expect(screen.getAllByRole('button', { name: 'Test connection' })).toHaveLength(1);
    await press('Test connection');
    expect(send).toHaveBeenCalledWith(MessageType.TEST_NATIVE_PROVIDER, { profileId: 'second' });
    expect(screen.getByRole('status')).toHaveTextContent('The connection works: the model answered.');
  });

  it('shows a test that failed as an error until the profile changes', async () => {
    profiles = [first, withAddress];
    await draw(<NativeProfilesPanel />);
    // The core answers it; it does not refuse the request.
    send.mockResolvedValueOnce({ status: 'error', message: '401: wrong key' });
    await press('Test connection');
    expect(screen.getByRole('alert')).toHaveTextContent('401: wrong key');
    const name = screen.getAllByLabelText('Profile name')[1];
    fireEvent.change(name, { target: { value: 'Renamed' } });
    fireEvent.blur(name);
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
  });

  it('tests no profile that has no address, and says what is missing', async () => {
    await draw(<NativeProfilesPanel />);
    expect(screen.getByRole('button', { name: 'Test connection' })).toBeDisabled();
    expect(within(screen.getByRole('list')).getByText('Enter the endpoint URL first.')).toBeInTheDocument();
  });

  it('leaves the keyboard at the profile whose button went with its press', async () => {
    await draw(<NativeProfilesPanel />);
    screen.getByRole('button', { name: 'Use for new chats' }).focus();
    await press('Use for new chats');
    expect(screen.getByRole('group', { name: 'Second' })).toHaveFocus();

    // One button asks and takes it back, so a double click deletes nothing either.
    const ask = within(screen.getByRole('group', { name: 'Gateway' })).getByRole('button', { name: 'Delete' });
    ask.focus();
    fireEvent.click(ask);
    expect(ask).toHaveFocus();
    expect(ask).toHaveTextContent('Cancel');
    screen.getByRole('button', { name: 'Delete profile' }).focus();
    await press('Delete profile');
    expect(screen.getByRole('button', { name: 'Add profile' })).toHaveFocus();
  });

  it('renames on blur with the exact profile id, and duplicates without the credential', async () => {
    await draw(<NativeProfilesPanel />);
    const names = screen.getAllByLabelText('Profile name');
    fireEvent.change(names[1], { target: { value: 'Renamed' } });
    fireEvent.blur(names[1]);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { profileId: 'second', name: 'Renamed' }));
    await press('Duplicate', 1);
    expect(send).toHaveBeenCalledWith(MessageType.CREATE_NATIVE_PROFILE, { name: 'Renamed copy', fromProfileId: 'second' });
    // Nothing secret is ever part of a request or a rendered value.
    for (const [, payload] of send.mock.calls) {
      expect(JSON.stringify(payload ?? {})).not.toContain('apiKey');
    }
  });

  it('asks twice before deleting a profile', async () => {
    await draw(<NativeProfilesPanel />);
    await press('Delete', 1);
    expect(send).not.toHaveBeenCalledWith(MessageType.DELETE_NATIVE_PROFILE, expect.anything());
    await press('Delete profile');
    expect(send).toHaveBeenCalledWith(MessageType.DELETE_NATIVE_PROFILE, { profileId: 'second' });
  });

  it('shows the core\'s refusal instead of pretending a save worked', async () => {
    send.mockImplementation((type: string, payload?: Record<string, unknown>) => (type === MessageType.DELETE_NATIVE_PROFILE
      ? Promise.reject(new Error('Keep at least one provider profile.')) : answer(type, payload)));
    await draw(<NativeProfilesPanel />);
    await press('Delete', 1);
    await press('Delete profile');
    expect(await screen.findByRole('alert')).toHaveTextContent('Keep at least one provider profile.');
  });

  it('says why there is no profile to show when the file cannot be read', async () => {
    send.mockRejectedValue(new Error('Native provider profile is unreadable; it was preserved.'));
    render(<NativeProfilesPanel />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
    expect(await screen.findByRole('alert')).toHaveTextContent('Native provider profile is unreadable; it was preserved.');
    expect(screen.getByRole('button', { name: 'Add profile' })).toBeDisabled();
  });
});

describe('the only profile', () => {
  beforeEach(() => { profiles = [first]; });

  it('is one line: its name, that it is active, and what can be done with it', async () => {
    await draw(<NativeProfilesPanel />);
    expect(screen.getByText('Gateway')).toBeInTheDocument();
    expect(screen.getAllByRole('button').map(button => button.textContent)).toEqual(['Edit', 'Add profile']);
    expect(screen.queryByRole('textbox')).toBeNull();
    expect(screen.queryByText(/model-a/)).toBeNull();
  });

  it('is renamed and copied behind Edit, and never deleted', async () => {
    await draw(<NativeProfilesPanel />);
    await press('Edit');
    const name = screen.getByLabelText('Profile name');
    expect(name).toHaveFocus();
    expect(screen.getAllByRole('button').map(button => button.textContent)).toEqual(['Duplicate', 'Done', 'Add profile']);
    fireEvent.change(name, { target: { value: 'Work' } });
    // Done lets go of the field itself: a click does not move the focus to a button in WebKit.
    await press('Done');
    expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { profileId: 'first', name: 'Work' });
    expect(await screen.findByText('Work')).toBeInTheDocument();
    expect(screen.queryByLabelText('Profile name')).toBeNull();
  });
});

describe('a new profile', () => {
  it('is added from a form behind its button, and its fields are the ones on screen next', async () => {
    profiles = [first];
    await draw();
    expect(screen.queryByLabelText('New profile name')).toBeNull();
    await press('Add profile');
    const name = screen.getByLabelText('New profile name');
    expect(name).toHaveFocus();
    expect(screen.getByRole('button', { name: 'Add' })).toBeDisabled();
    fireEvent.change(name, { target: { value: ' Third ' } });
    await press('Add');
    expect(send).toHaveBeenCalledWith(MessageType.CREATE_NATIVE_PROFILE, { name: 'Third' });
    // Not the active one: it has no address or key yet, and new chats would start on it.
    expect(send).not.toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, expect.anything());
    expect(screen.queryByLabelText('New profile name')).toBeNull();
    expect(heading()).toHaveTextContent('AI Bridge connection — editing profile: Third');
    expect(screen.getByLabelText('Endpoint URL')).toHaveValue('');
  });

  it('shows a copy\'s fields too, since its key has to be entered again', async () => {
    await draw();
    await press('Duplicate');
    expect(heading()).toHaveTextContent('editing profile: Gateway copy');
    expect(screen.getByLabelText('Endpoint URL')).toHaveValue(first.endpoint);
  });

  it('keeps the form and what was typed when the core refuses it', async () => {
    send.mockImplementation((type: string, payload?: Record<string, unknown>) => (type === MessageType.CREATE_NATIVE_PROFILE
      ? Promise.reject(new Error('At most 32 provider profiles are allowed.')) : answer(type, payload)));
    await draw();
    await press('Add profile');
    fireEvent.change(screen.getByLabelText('New profile name'), { target: { value: 'Third' } });
    await press('Add');
    expect(screen.getByRole('alert')).toHaveTextContent('At most 32 provider profiles are allowed.');
    expect(screen.getByLabelText('New profile name')).toHaveValue('Third');
  });
});

describe('editing a profile that is not the active one', () => {
  it('shows it in the rows below and saves each change to it alone', async () => {
    await draw();
    expect(heading()).toHaveTextContent('AI Bridge connection — active profile: Gateway');
    expect(screen.getByLabelText('Endpoint URL')).toHaveValue(first.endpoint);
    await press('Edit');
    expect(heading()).toHaveTextContent('AI Bridge connection — editing profile: Second');
    expect(screen.getByText('Editing')).toBeInTheDocument();

    const endpoint = screen.getByLabelText('Endpoint URL');
    expect(endpoint).toHaveValue('');
    fireEvent.change(endpoint, { target: { value: 'https://second.test/v1/chat/completions' } });
    fireEvent.blur(endpoint);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER,
      { profileId: 'second', endpoint: 'https://second.test/v1/chat/completions' }));
    const key = screen.getByLabelText('API key');
    fireEvent.change(key, { target: { value: 'private-test-credential' } });
    fireEvent.blur(key);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER,
      { profileId: 'second', apiKey: 'private-test-credential' }));
    // The one test button there is now is the row's own.
    await waitFor(() => expect(screen.getAllByRole('button', { name: 'Test connection' })).toHaveLength(2));
    await press('Test connection', 1);
    expect(send).toHaveBeenCalledWith(MessageType.TEST_NATIVE_PROVIDER, { profileId: 'second' });
    expect(active).toBe('first');
    expect(profiles[0]).toEqual(first);
  });

  it('goes back to the active profile from the heading, from the profile and from the active one', async () => {
    await draw();
    await press('Edit');
    await press('Back to the active profile');
    expect(heading()).toHaveTextContent('active profile: Gateway');
    expect(screen.getByLabelText('Endpoint URL')).toHaveValue(first.endpoint);

    await press('Edit');
    await press('Done');
    expect(heading()).toHaveTextContent('active profile: Gateway');

    // While another one is shown, the active one has an Edit of its own: the first in the list.
    await press('Edit');
    await press('Edit');
    expect(heading()).toHaveTextContent('active profile: Gateway');
  });

  it('brings the fields into view with the keyboard on their heading, and leaves it nowhere else', async () => {
    const scrolled = vi.fn();
    Element.prototype.scrollIntoView = scrolled;
    await draw();
    expect(scrolled).not.toHaveBeenCalled();
    await press('Edit');
    expect(scrolled).toHaveBeenCalledTimes(1);
    expect(heading()).toContainElement(document.activeElement as HTMLElement);
    // The button goes with the choice.
    screen.getByRole('button', { name: 'Back to the active profile' }).focus();
    await press('Back to the active profile');
    expect(scrolled).toHaveBeenCalledTimes(1);
    expect(heading()).toContainElement(document.activeElement as HTMLElement);
  });

  it('is over once it is the active one, or gone', async () => {
    await draw();
    await press('Edit');
    await press('Use for new chats');
    expect(heading()).toHaveTextContent('active profile: Second');
    expect(screen.queryByText('Editing')).toBeNull();

    await press('Edit');
    expect(heading()).toHaveTextContent('editing profile: Gateway');
    await press('Delete');
    await press('Delete profile');
    expect(heading()).toHaveTextContent('active profile: Second');
  });

  it.each(['Edit', 'Use for new chats'])('never sends what failed to save for one profile to another (%s)', async (action) => {
    send.mockImplementation((type: string, payload?: Record<string, unknown>) => (payload?.apiKey
      ? Promise.reject(new Error('The key was not saved: locked')) : answer(type, payload)));
    await draw();
    const key = screen.getByLabelText('API key');
    fireEvent.change(key, { target: { value: 'private-test-credential' } });
    fireEvent.blur(key);
    expect(await screen.findByRole('alert')).toHaveTextContent('The key was not saved: locked');
    await press(action);
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.queryByRole('button', { name: /Retry/ })).toBeNull();
    expect(screen.getByLabelText('API key')).toHaveValue('');
  });

  it('saves what is still being typed to the profile it was typed for', async () => {
    await draw();
    const endpoint = screen.getByLabelText('Endpoint URL');
    endpoint.focus();
    fireEvent.change(endpoint, { target: { value: 'https://typed.test/v1/chat/completions' } });
    await press('Edit');
    expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { endpoint: 'https://typed.test/v1/chat/completions' });
    expect(screen.getByLabelText('Endpoint URL')).toHaveValue('');
  });

  it('ends when the list leaves the screen', async () => {
    const view = await draw();
    await press('Edit');
    await act(async () => { view.unmount(); });
    await draw();
    expect(heading()).toHaveTextContent('active profile: Gateway');
  });

  it('stays when it was chosen before the list came to the screen, as the chat\'s model menu does', async () => {
    editProfile('second');
    // The app's root is in StrictMode, which takes every effect back once and runs it again.
    await draw(<StrictMode>{page()}</StrictMode>);
    expect(heading()).toHaveTextContent('editing profile: Second');
    // The keyboard is left to the row the menu named.
    expect(document.activeElement).toBe(document.body);
  });

  it('is named at its rows too, since a search result and the Advanced box have no such heading', async () => {
    await draw();
    expect(screen.queryByText(/Editing: /)).toBeNull();
    await press('Edit');
    expect(screen.getAllByText('Editing: Second')).toHaveLength(4);
  });

  it('is named by the boxes under the connection too, which say nothing of the active one', async () => {
    await draw(<><NativeProfilesPanel /><h2><HelperModelsTitle /></h2></>);
    expect(screen.getByRole('heading', { name: 'Helper models' })).toBeInTheDocument();
    await press('Edit');
    expect(screen.getByRole('heading', { name: 'Helper models — Second' })).toBeInTheDocument();
  });
});

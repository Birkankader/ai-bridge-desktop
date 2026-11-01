import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType, type NativeProviderFile } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { NativeProfilesPanel } from '../NativeProfilesPanel';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));

const base = { protocol: 'openai_chat_completions' as const, endpoint: 'https://gateway.test/v1/chat/completions',
  model: 'model-a', credentialSource: 'stored' as const, hasApiKey: true, requestBudget: 100,
  imageInput: false, commandEnv: [] };
const first = { ...base, id: 'first', name: 'Gateway' };
const second = { ...base, id: 'second', name: 'Second', model: 'model-b', endpoint: '', hasApiKey: false };
const provider = (overrides: Partial<NativeProviderFile> = {}): NativeProviderFile =>
  ({ ...first, activeProfileId: 'first', profiles: [first, second], ...overrides });

beforeEach(() => {
  send.mockReset().mockImplementation((type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.TEST_NATIVE_PROVIDER) return Promise.resolve({ status: 'ok', message: 'Connected to the profile' });
    return Promise.resolve(provider(payload?.activeProfileId ? { activeProfileId: String(payload.activeProfileId) } : {}));
  });
});

describe('named provider profiles', () => {
  it('marks the active profile and makes another one the default for new chats', async () => {
    const client = createTestQueryClient();
    render(<NativeProfilesPanel />, { wrapper: makeQueryWrapper(client) });
    expect(await screen.findByRole('button', { name: 'Use for new chats' })).toBeInTheDocument();
    expect(screen.getAllByText('Active')).toHaveLength(1);
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Use for new chats' })); });
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { activeProfileId: 'second' }));
  });

  it('renames on blur with the exact profile id, and duplicates without the credential', async () => {
    const client = createTestQueryClient();
    render(<NativeProfilesPanel />, { wrapper: makeQueryWrapper(client) });
    const names = await screen.findAllByLabelText('Profile name');
    fireEvent.change(names[1], { target: { value: 'Renamed' } });
    fireEvent.blur(names[1]);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_PROVIDER, { profileId: 'second', name: 'Renamed' }));
    const duplicate = screen.getAllByRole('button', { name: 'Duplicate' });
    await act(async () => { fireEvent.click(duplicate[1]); });
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_NATIVE_PROFILE, {
      name: 'Second copy', fromProfileId: 'second',
    }));
    // Nothing secret is ever part of a request or a rendered value.
    for (const [, payload] of send.mock.calls) {
      expect(JSON.stringify(payload ?? {})).not.toContain('apiKey');
    }
  });

  it('asks twice before deleting a profile', async () => {
    const client = createTestQueryClient();
    render(<NativeProfilesPanel />, { wrapper: makeQueryWrapper(client) });
    const deletes = await screen.findAllByRole('button', { name: 'Delete' });
    await act(async () => { fireEvent.click(deletes[1]); });
    expect(send).not.toHaveBeenCalledWith(MessageType.DELETE_NATIVE_PROFILE, expect.anything());
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Delete profile' })); });
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.DELETE_NATIVE_PROFILE, { profileId: 'second' }));
  });

  it('never offers to delete the last remaining profile', async () => {
    send.mockResolvedValue(provider({ profiles: [first] }));
    const client = createTestQueryClient();
    render(<NativeProfilesPanel />, { wrapper: makeQueryWrapper(client) });
    await waitFor(() => expect(screen.getAllByRole('button', { name: 'Delete' })).toHaveLength(1));
    expect(screen.getByRole('button', { name: 'Delete' })).toBeDisabled();
  });

  it('tests exactly one profile and adds a new one by name', async () => {
    const client = createTestQueryClient();
    render(<NativeProfilesPanel />, { wrapper: makeQueryWrapper(client) });
    const tests = await screen.findAllByRole('button', { name: 'Test connection' });
    await act(async () => { fireEvent.click(tests[1]); });
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.TEST_NATIVE_PROVIDER, { profileId: 'second' }));
    expect(await screen.findByText('Connected to the profile')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('New profile name'), { target: { value: 'Third' } });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Add profile' })); });
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_NATIVE_PROFILE, { name: 'Third' }));
  });

  it('shows the core\'s refusal instead of pretending a save worked', async () => {
    send.mockImplementation((type: string) => {
      if (type === MessageType.DELETE_NATIVE_PROFILE) return Promise.reject(new Error('Keep at least one provider profile.'));
      return Promise.resolve(provider());
    });
    const client = createTestQueryClient();
    render(<NativeProfilesPanel />, { wrapper: makeQueryWrapper(client) });
    const deletes = await screen.findAllByRole('button', { name: 'Delete' });
    await act(async () => { fireEvent.click(deletes[1]); });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Delete profile' })); });
    expect(await screen.findByRole('alert')).toHaveTextContent('Keep at least one provider profile.');
  });
});

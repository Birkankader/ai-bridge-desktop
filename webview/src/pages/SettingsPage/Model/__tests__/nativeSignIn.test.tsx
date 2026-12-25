import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { NativeSignInRow } from '../NativeSignInRow';

const hoisted = vi.hoisted(() => ({
  send: vi.fn(),
  handlers: new Map<string, (message: { type: string; payload?: unknown }) => void>(),
}));
vi.mock('@/hooks/useBridge', () => ({
  useBridge: () => ({
    isConnected: true,
    send: hoisted.send,
    subscribe: (type: string, handler: (message: { type: string; payload?: unknown }) => void) => {
      hoisted.handlers.set(type, handler);
      return () => { hoisted.handlers.delete(type); };
    },
  }),
}));

const profile = { id: 'first', name: 'Gateway', protocol: 'openai_chat_completions', endpoint: 'https://gateway.test/v1/chat/completions',
  model: 'model-a', credentialSource: 'oauth', hasApiKey: false, requestBudget: 100, imageInput: false, commandEnv: [],
  oauth: { authorizationUrl: 'https://login.test/authorize', tokenUrl: 'https://login.test/token', clientId: 'client' } };

/** The core's push as the bridge hands it over: the whole envelope, not the payload alone. */
const finish = (payload: Record<string, unknown>) => act(async () => {
  hoisted.handlers.get(MessageType.NATIVE_PROVIDER_SIGN_IN_FINISHED)!({ type: MessageType.NATIVE_PROVIDER_SIGN_IN_FINISHED, payload });
});
const reads = () => hoisted.send.mock.calls.filter(([type]) => type === MessageType.GET_NATIVE_PROVIDER).length;

const startSignIn = async () => {
  render(<NativeSignInRow />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
  const button = await screen.findByRole('button', { name: 'Sign in with the browser' });
  // It is off until the fields hold what is saved, one step after it is drawn.
  await waitFor(() => expect(button).toBeEnabled());
  fireEvent.click(button);
  expect(await screen.findByText(/Waiting for the sign-in/)).toBeInTheDocument();
};

beforeEach(() => {
  hoisted.handlers.clear();
  hoisted.send.mockReset().mockImplementation(async (type: string) => (type === MessageType.SIGN_IN_NATIVE_PROVIDER
    ? { url: 'https://login.test/authorize' } : { ...profile, activeProfileId: 'first', profiles: [profile] }));
});

describe('signing in to a provider', () => {
  it('stops waiting and reads the profile again when the sign-in ends', async () => {
    await startSignIn();
    const before = reads();
    await finish({ profileId: 'first', status: 'ok' });
    expect(screen.queryByText(/Waiting for the sign-in/)).toBeNull();
    await waitFor(() => expect(reads()).toBeGreaterThan(before));
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('says why it failed', async () => {
    await startSignIn();
    await finish({ profileId: 'first', status: 'failed', error: 'access_denied' });
    expect(screen.getByRole('alert')).toHaveTextContent('access_denied');
  });

  it('goes on waiting when another profile\'s sign-in ends, and still reads the profiles again', async () => {
    await startSignIn();
    const before = reads();
    await finish({ profileId: 'second', status: 'failed', error: 'access_denied' });
    expect(screen.getByText(/Waiting for the sign-in/)).toBeInTheDocument();
    expect(screen.queryByRole('alert')).toBeNull();
    await waitFor(() => expect(reads()).toBeGreaterThan(before));
  });
});

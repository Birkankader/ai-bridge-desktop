import { StrictMode } from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { NativeProviderTestRow } from '../Model/NativeProviderTestRow';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));

it('finishes a connection test under the StrictMode used by the real app', async () => {
  send.mockImplementation((type: string) => Promise.resolve(type === MessageType.TEST_NATIVE_PROVIDER
    ? { status: 'ok', message: '' }
    : { protocol: 'openai_chat_completions', endpoint: 'https://gateway.test/v1',
      model: 'fixture-model', hasApiKey: true, credentialSource: 'stored',
      requestBudget: 10, imageInput: false, commandEnv: [] }));
  render(<StrictMode><NativeProviderTestRow /></StrictMode>, {
    wrapper: makeQueryWrapper(createTestQueryClient()),
  });
  const button = screen.getByRole('button', { name: 'Test connection' });
  await waitFor(() => expect(button).toBeEnabled());
  fireEvent.click(button);
  expect(await screen.findByText('The connection works: the model answered.')).toBeInTheDocument();
  expect(screen.getByRole('button', { name: 'Test connection' })).toBeEnabled();
});


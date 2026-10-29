import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { NativeApiKeyRow } from '../Model/NativeApiKeyRow';
import { NativeEndpointRow } from '../Model/NativeEndpointRow';
import { NativeBudgetRow } from '../Model/NativeBudgetRow';
import { NativeModelRow } from '../Model/NativeModelRow';
import { NativeProviderTestRow } from '../Model/NativeProviderTestRow';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));
const profile = { protocol: 'openai_chat_completions', endpoint: 'https://gateway.test/custom/complete',
  model: 'company/arbitrary-model', hasApiKey: true, credentialSource: 'stored', requestBudget: 100, imageInput: false };

beforeEach(() => {
  send.mockReset().mockImplementation((type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.TEST_NATIVE_PROVIDER) return Promise.resolve({ status: 'ok', message: 'Connected' });
    return Promise.resolve({ ...profile, ...(payload?.endpoint ? { endpoint: payload.endpoint } : {}),
      ...(payload?.model ? { model: payload.model } : {}), ...(payload?.apiKey === null ? { hasApiKey: false } : {}) });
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
    expect(screen.getByRole('status')).toHaveTextContent('Connected');
    const updates = send.mock.calls.filter(([type]) => type === MessageType.UPDATE_NATIVE_PROVIDER);
    for (const [, payload] of updates) {
      expect(payload).not.toHaveProperty('workingDir'); expect(payload).not.toHaveProperty('scope'); expect(payload).not.toHaveProperty('apiKey');
    }
  });
});

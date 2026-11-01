import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { WebSearchPanel } from '../Model/WebSearchPanel';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));
const view = { provider: 'exa', hasKey: false, keyLocation: 'file_private' };

beforeEach(() => {
  send.mockReset().mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.TEST_NATIVE_WEB_SEARCH) return { status: 'ok', results: 8 };
    if (type === MessageType.UPDATE_NATIVE_WEB_SEARCH) return { ...view, provider: payload?.provider };
    if (type === MessageType.SET_NATIVE_WEB_SEARCH_KEY) return { ...view, hasKey: payload?.apiKey !== null };
    return view;
  });
});

describe('web search settings', () => {
  it('saves the provider, says the shared free tier is used and tests only on request', async () => {
    const client = createTestQueryClient();
    render(<WebSearchPanel />, { wrapper: makeQueryWrapper(client) });
    // The section says the query is shown; the provider row says only what a keyless search uses.
    expect(await screen.findByText('The built-in agent can search the web through the provider chosen here. Every search shows you the query first.')).toBeInTheDocument();
    expect(screen.getByText("Without a key, searches use Exa's shared free tier, which has limits.")).toBeInTheDocument();
    expect(screen.getByLabelText('Provider')).toHaveValue('exa');
    fireEvent.change(screen.getByLabelText('Provider'), { target: { value: 'tavily' } });
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.UPDATE_NATIVE_WEB_SEARCH, { provider: 'tavily' }));
    expect(screen.queryByText('8 results came back.')).toBeNull();
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Test search' })); });
    expect(send).toHaveBeenCalledWith(MessageType.TEST_NATIVE_WEB_SEARCH);
    expect(await screen.findByText('8 results came back.')).toBeInTheDocument();
  });

  it('keeps the key write-only, says where a new key would go, and clears it explicitly', async () => {
    const client = createTestQueryClient();
    render(<WebSearchPanel />, { wrapper: makeQueryWrapper(client) });
    const input = screen.getByLabelText('API key (optional)');
    await waitFor(() => expect(input).toHaveAttribute('placeholder', 'No key configured'));
    // Nothing is stored yet, so the line is about a key the user would add, not a key that exists.
    expect(await screen.findByText('A key you add is stored in a file only you can read.')).toBeInTheDocument();
    fireEvent.change(input, { target: { value: 'private-search-key' } });
    fireEvent.blur(input);
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.SET_NATIVE_WEB_SEARCH_KEY, { apiKey: 'private-search-key' }));
    expect(input).toHaveValue('');
    await waitFor(() => expect(screen.getByText('Key storage: Stored in a file only you can read')).toBeInTheDocument());
    expect(JSON.stringify(client.getQueryData([MessageType.GET_NATIVE_WEB_SEARCH])))
      .not.toContain('private-search-key');
    expect(document.body.textContent ?? '').not.toContain('private-search-key');
  });

  it('hides the key and test rows while search is off and says why', async () => {
    send.mockResolvedValue({ ...view, provider: 'off' });
    const client = createTestQueryClient();
    render(<WebSearchPanel />, { wrapper: makeQueryWrapper(client) });
    expect(await screen.findByText(/Web search is off/)).toBeInTheDocument();
    // Neither a key nor a test can do anything, so neither row is drawn at all.
    expect(screen.queryByLabelText('API key (optional)')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Test search' })).toBeNull();
    expect(screen.queryByText(/shared free tier/)).toBeNull();
  });
});

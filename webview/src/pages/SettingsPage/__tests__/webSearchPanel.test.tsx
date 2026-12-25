import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { WebSearchPanel } from '../Model/WebSearchPanel';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));
const keys = { serper: false, exa: false, parallel: false, tinyfish: false, tavily: false, searxng: false, firecrawl: false, jina: false, cohere: false };
const view = {
  provider: 'exa', scraper: 'builtin', reranker: 'local', keys, hasKey: false, keyLocation: 'file_private',
};

beforeEach(() => {
  send.mockReset().mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.TEST_NATIVE_WEB_SEARCH) {
      return { status: 'ok', provider: 'tavily', results: 8, pagesRead: 5, notes: ['Exa failed (HTTP 500). These results are from Tavily.'] };
    }
    if (type === MessageType.UPDATE_NATIVE_WEB_SEARCH) return { ...view, ...payload };
    if (type === MessageType.SET_NATIVE_WEB_SEARCH_KEY) {
      const service = payload?.service as keyof typeof keys;
      return { ...view, provider: 'serper', keys: { ...keys, [service]: payload?.apiKey !== null } };
    }
    return view;
  });
});

describe('web search settings', () => {
  it('saves each choice as it changes and tests only on request', async () => {
    const client = createTestQueryClient();
    render(<WebSearchPanel />, { wrapper: makeQueryWrapper(client) });
    expect(await screen.findByLabelText('Page reading')).toHaveValue('builtin');
    expect(screen.getByText("Without a key, searches use Exa's shared free tier, which has limits.")).toBeInTheDocument();
    expect(screen.getByLabelText('Provider')).toHaveValue('exa');
    expect(screen.getByLabelText('Ranking')).toHaveValue('local');
    // The fallback offers every provider but the chosen one.
    const fallback = screen.getByLabelText('Fallback provider');
    expect(offeredOptions(fallback).map(option => option.value)).toEqual(['', 'serper', 'parallel', 'tinyfish', 'firecrawl', 'tavily', 'searxng']);

    chooseValue(fallback, 'tavily');
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_WEB_SEARCH, { fallback: 'tavily' }));
    chooseValue(screen.getByLabelText('Fallback provider'), '');
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_WEB_SEARCH, { fallback: null }));
    chooseValue(screen.getByLabelText('Page reading'), 'firecrawl');
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_WEB_SEARCH, { scraper: 'firecrawl' }));
    // A reader with a key of its own gets its own key row, which says who reads without one.
    expect(await screen.findByLabelText('Firecrawl API key')).toBeInTheDocument();
    expect(screen.getByText('Reading pages with Firecrawl needs a key; until it has one, this computer reads them.')).toBeInTheDocument();
    chooseValue(screen.getByLabelText('Ranking'), 'cohere');
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_WEB_SEARCH, { reranker: 'cohere' }));

    expect(screen.queryByText(/results, 5 pages read/)).toBeNull();
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Test search' })); });
    // Longer than an ordinary request: every free service may be asked before one answers.
    expect(send).toHaveBeenCalledWith(MessageType.TEST_NATIVE_WEB_SEARCH, {}, { timeout: 120_000 });
    expect(await screen.findByText('Tavily: 8 results, 5 pages read.')).toBeInTheDocument();
    expect(screen.getByText('Exa failed (HTTP 500). These results are from Tavily.')).toBeInTheDocument();
  });

  it('asks for the SearXNG address only when SearXNG is used and saves it on blur', async () => {
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) =>
      type === MessageType.UPDATE_NATIVE_WEB_SEARCH ? { ...view, provider: 'searxng', ...payload } : { ...view, provider: 'searxng' });
    const client = createTestQueryClient();
    render(<WebSearchPanel />, { wrapper: makeQueryWrapper(client) });
    const address = await screen.findByLabelText('SearXNG address');
    fireEvent.change(address, { target: { value: ' http://localhost:8080 ' } });
    fireEvent.blur(address);
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.UPDATE_NATIVE_WEB_SEARCH, { searxngUrl: 'http://localhost:8080' }));
  });

  it('keeps every key write-only, one per service, and clears it explicitly', async () => {
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.SET_NATIVE_WEB_SEARCH_KEY) {
        return { ...view, provider: 'serper', keys: { ...keys, serper: payload?.apiKey !== null } };
      }
      return { ...view, provider: 'serper' };
    });
    const client = createTestQueryClient();
    render(<WebSearchPanel />, { wrapper: makeQueryWrapper(client) });
    const input = await screen.findByLabelText('Serper API key');
    expect(input).toHaveAttribute('placeholder', 'No key configured');
    expect(screen.getByText('Serper needs a key; until it has one it is not used.')).toBeInTheDocument();
    // Exa is not in use, so it has no key row.
    expect(screen.queryByLabelText('Exa API key')).toBeNull();
    expect(screen.getByText('A key you add is stored in a file only you can read.')).toBeInTheDocument();
    fireEvent.change(input, { target: { value: 'private-search-key' } });
    fireEvent.blur(input);
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.SET_NATIVE_WEB_SEARCH_KEY, { service: 'serper', apiKey: 'private-search-key' }));
    expect(input).toHaveValue('');
    await waitFor(() => expect(screen.getByText('Key storage: Stored in a file only you can read')).toBeInTheDocument());
    expect(screen.getByLabelText('Serper API key')).toHaveAttribute('placeholder', 'Key configured');
    expect(JSON.stringify(client.getQueryData([MessageType.GET_NATIVE_WEB_SEARCH]))).not.toContain('private-search-key');
    expect(document.body.textContent ?? '').not.toContain('private-search-key');
    fireEvent.click(screen.getByRole('button', { name: 'Clear key' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.SET_NATIVE_WEB_SEARCH_KEY, { service: 'serper', apiKey: null }));
  });

  it('asks for no key on Automatic, and offers only what it does not ask as the fallback', async () => {
    send.mockResolvedValue({ ...view, provider: 'auto' });
    const client = createTestQueryClient();
    render(<WebSearchPanel />, { wrapper: makeQueryWrapper(client) });
    const fallback = await screen.findByLabelText('Fallback provider');
    expect(offeredOptions(fallback).map(option => option.value)).toEqual(['', 'serper', 'searxng']);
    expect(screen.getByText(/No key needed: asks the free tiers of Parallel, Exa, TinyFish, Firecrawl and Tavily/)).toBeInTheDocument();
    expect(screen.getByLabelText('Provider')).toHaveValue('auto');
    expect(screen.queryByLabelText(/API key$/)).toBeNull();
    // With no key to type there is nothing to say about where one is kept.
    expect(screen.queryByText(/A key you add is stored|Key storage/)).toBeNull();
  });

  it.each([['firecrawl', 'Firecrawl'], ['tinyfish', 'TinyFish']])('says that %s picked alone needs no key', async (id, name) => {
    send.mockResolvedValue({ ...view, provider: id });
    const client = createTestQueryClient();
    render(<WebSearchPanel />, { wrapper: makeQueryWrapper(client) });
    expect(await screen.findByLabelText(`${name} API key`)).toBeInTheDocument();
    expect(screen.getByText(`Without a key, searches use ${name}'s shared free tier, which has limits.`)).toBeInTheDocument();
    expect(screen.getByText('Optional. The key is never shown again.')).toBeInTheDocument();
  });

  it('hides everything else while search is off and says why', async () => {
    send.mockResolvedValue({ ...view, provider: 'off' });
    const client = createTestQueryClient();
    render(<WebSearchPanel />, { wrapper: makeQueryWrapper(client) });
    expect(await screen.findByText(/Web search is off/)).toBeInTheDocument();
    expect(screen.queryByLabelText('Fallback provider')).toBeNull();
    expect(screen.queryByLabelText('Exa API key')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Test search' })).toBeNull();
    expect(screen.queryByText(/shared free tier/)).toBeNull();
  });
});

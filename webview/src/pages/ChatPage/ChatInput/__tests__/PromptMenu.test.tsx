import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { PromptMenu } from '../PromptMenu';
import { MessageType } from '@/shared';
import { i18n } from '@/i18n';
import { INSERT_INTO_COMPOSER_EVENT, type InsertIntoComposerDetail } from '../composerEvents';

const state = vi.hoisted(() => {
  const pushes = new Map<string, () => void>();
  return {
    send: vi.fn(),
    pushes,
    subscribe: (type: string, handler: () => void) => {
      pushes.set(type, handler);
      return () => { pushes.delete(type); };
    },
  };
});
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: state.send, subscribe: state.subscribe }) }));

const label = (key: string) => i18n.t(`mcpPrompts.${key}`, { ns: 'chat' });
const catalogue = {
  prompts: [{ serverId: 's1', serverName: 'Fixture', configRevision: 'r1', name: 'review', title: 'Review', description: 'Review the change', arguments: [{ name: 'path', description: 'File path', required: true }] }],
  errors: [],
};
const none = { prompts: [], errors: [] };
const prompt = { serverId: 's1', serverName: 'Fixture', name: 'review', messages: [{ role: 'user', text: 'Review src/a' }], excludedContent: {}, totalBytes: 11 };

beforeEach(() => {
  state.send.mockReset();
  state.send.mockImplementation((type: string) => {
    if (type === MessageType.GET_NATIVE_MCP_PROMPTS) return Promise.resolve(catalogue);
    if (type === MessageType.GET_NATIVE_MCP_PROMPT) return Promise.resolve(prompt);
    return Promise.resolve({});
  });
});
afterEach(cleanup);

const button = () => screen.findByRole('button', { name: label('button') });
const asked = () => state.send.mock.calls.filter(([type]) => type === MessageType.GET_NATIVE_MCP_PROMPTS).length;

describe('the button of the native MCP prompts', () => {
  it('is there only once a server offers a prompt: when the composer appears, a turn ends or the servers change', async () => {
    let offered: typeof catalogue | typeof none = none;
    state.send.mockImplementation(async () => offered);
    const { container, rerender } = render(<PromptMenu turnActive={false} />);
    await act(async () => {});
    expect(asked()).toBe(1);
    expect(container).toBeEmptyDOMElement();

    // The first turn of the chat reads what the servers offer.
    rerender(<PromptMenu turnActive />);
    await act(async () => {});
    expect(container).toBeEmptyDOMElement();
    offered = catalogue;
    rerender(<PromptMenu turnActive={false} />);
    expect(await button()).toBeVisible();

    // The server was turned off in Settings, maybe in another window.
    offered = none;
    await act(async () => { state.pushes.get(MessageType.NATIVE_MCP_SERVERS_UPDATED)?.(); });
    expect(container).toBeEmptyDOMElement();
    // Asking never fetches a prompt, which would call a server.
    expect(state.send).not.toHaveBeenCalledWith(MessageType.GET_NATIVE_MCP_PROMPT, expect.anything());
  });

  it('is not there when the prompts cannot be read', async () => {
    state.send.mockRejectedValue(new Error('no core'));
    const { container } = render(<PromptMenu turnActive={false} />);
    await act(async () => {});
    expect(container).toBeEmptyDOMElement();
  });
});

describe('native MCP prompt picker', () => {
  it('asks for the retained catalogue again on open and inserts the fetched prompt text', async () => {
    const user = userEvent.setup();
    let inserted = '';
    const listener = (event: Event) => {
      inserted = (event as CustomEvent<InsertIntoComposerDetail>).detail.text;
    };
    window.addEventListener(INSERT_INTO_COMPOSER_EVENT, listener);
    render(<PromptMenu turnActive={false} />);
    await user.click(await button());
    expect(asked()).toBe(2);
    await user.click(await screen.findByText('Review'));
    await user.type(screen.getByRole('textbox'), 'src/a');
    await user.click(screen.getByRole('button', { name: label('insert') }));
    await waitFor(() => expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_MCP_PROMPT,
      { serverId: 's1', name: 'review', arguments: { path: 'src/a' } }));
    await waitFor(() => expect(inserted).toBe('Review src/a'));
    window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, listener);
  });

  it('refuses to fetch a prompt until its required arguments are filled', async () => {
    const user = userEvent.setup();
    render(<PromptMenu turnActive={false} />);
    await user.click(await button());
    await user.click(await screen.findByText('Review'));
    await user.click(screen.getByRole('button', { name: label('insert') }));
    expect(await screen.findByText(label('requiredMissing'))).toBeVisible();
    expect(state.send).not.toHaveBeenCalledWith(MessageType.GET_NATIVE_MCP_PROMPT, expect.anything());
  });

  it('keeps the keyboard in the list and gives it back to the button when it closes', async () => {
    const user = userEvent.setup();
    render(<PromptMenu turnActive={false} />);
    const opener = await button();
    await user.click(opener);
    expect(screen.getByRole('button', { name: /^Review/ })).toHaveFocus();
    await user.keyboard('{Enter}');
    expect(screen.getByRole('textbox')).toHaveFocus();
    await user.click(screen.getByRole('button', { name: label('cancel') }));
    expect(screen.getByRole('button', { name: /^Review/ })).toHaveFocus();
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(opener).toHaveFocus();

    await user.click(opener);
    await user.click(screen.getByRole('button', { name: 'Close' }));
    expect(opener).toHaveFocus();
  });

  it('says so when the prompts went away before it was opened, and why when they cannot be read', async () => {
    const user = userEvent.setup();
    render(<PromptMenu turnActive={false} />);
    const opener = await button();
    state.send.mockResolvedValue(none);
    await user.click(opener);
    expect(await screen.findByText(label('empty'))).toBeVisible();
    await user.click(opener);
    // Closed with nothing to offer, the button goes too.
    expect(opener).not.toBeInTheDocument();
    cleanup();

    state.send.mockResolvedValueOnce(catalogue).mockRejectedValue(new Error('no core'));
    render(<PromptMenu turnActive={false} />);
    await user.click(await button());
    expect(await screen.findByText('no core')).toBeVisible();
  });
});

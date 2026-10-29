import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { PromptMenu } from '../PromptMenu';
import { MessageType } from '@/shared';
import { i18n } from '@/i18n';
import { INSERT_INTO_COMPOSER_EVENT, type InsertIntoComposerDetail } from '../composerEvents';

const state = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: state.send }) }));

const label = (key: string) => i18n.t(`mcpPrompts.${key}`, { ns: 'chat' });
const catalogue = {
  prompts: [{ serverId: 's1', serverName: 'Fixture', configRevision: 'r1', name: 'review', title: 'Review', description: 'Review the change', arguments: [{ name: 'path', description: 'File path', required: true }] }],
  errors: [],
};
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

describe('native MCP prompt picker', () => {
  it('loads the retained catalogue on open and inserts the fetched prompt text', async () => {
    const user = userEvent.setup();
    let inserted = '';
    const listener = (event: Event) => {
      inserted = (event as CustomEvent<InsertIntoComposerDetail>).detail.text;
    };
    window.addEventListener(INSERT_INTO_COMPOSER_EVENT, listener);
    render(<PromptMenu />);
    expect(state.send).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: label('button') }));
    expect(await screen.findByText('Review')).toBeVisible();
    expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_MCP_PROMPTS, {});
    await user.click(screen.getByText('Review'));
    await user.type(screen.getByRole('textbox'), 'src/a');
    await user.click(screen.getByRole('button', { name: label('insert') }));
    await waitFor(() => expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_MCP_PROMPT,
      { serverId: 's1', name: 'review', arguments: { path: 'src/a' } }));
    await waitFor(() => expect(inserted).toBe('Review src/a'));
    window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, listener);
  });

  it('refuses to fetch a prompt until its required arguments are filled', async () => {
    const user = userEvent.setup();
    render(<PromptMenu />);
    await user.click(screen.getByRole('button', { name: label('button') }));
    await user.click(await screen.findByText('Review'));
    await user.click(screen.getByRole('button', { name: label('insert') }));
    expect(await screen.findByText(label('requiredMissing'))).toBeVisible();
    expect(state.send).not.toHaveBeenCalledWith(MessageType.GET_NATIVE_MCP_PROMPT, expect.anything());
  });

  it('shows the empty catalogue without contacting a server', async () => {
    const user = userEvent.setup();
    state.send.mockImplementation(() => Promise.resolve({ prompts: [], errors: [] }));
    render(<PromptMenu />);
    await user.click(screen.getByRole('button', { name: label('button') }));
    expect(await screen.findByText(label('empty'))).toBeVisible();
    expect(state.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_MCP_PROMPTS, {});
  });
});

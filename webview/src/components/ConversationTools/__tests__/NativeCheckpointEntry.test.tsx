import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ChatHarnessContext } from '@/hooks/useChatHarness';
import { ConversationToolsButton } from '../ConversationToolsButton';
import { i18n } from '@/i18n';

const state = vi.hoisted(() => ({ rewind: true, compaction: true as boolean | undefined }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfigOrNull: () => ({ controlResponse: { response: { response: { capabilities: { rewind: state.rewind, compaction: state.compaction, fork: false } } } } }) }));
vi.mock('../NativeCheckpointsDialog', () => ({ NativeCheckpointsDialog: () => <div role="dialog">Native checkpoints</div> }));
vi.mock('../NativeCompactionDialog', () => ({ NativeCompactionDialog: () => <div role="dialog">Native compaction</div> }));
vi.mock('../ConversationToolsPanel', () => ({ ConversationToolsPanel: () => <div role="dialog">Conversation search</div> }));
beforeEach(() => { state.rewind = true; state.compaction = true; });
afterEach(cleanup);

describe('native conversation tools entry', () => {
  it('opens checkpoints with native rewind enabled and fork disabled', async () => {
    const user = userEvent.setup();
    render(<ChatHarnessContext.Provider value="native"><ConversationToolsButton /></ChatHarnessContext.Provider>);
    await user.click(screen.getByRole('button', { name: i18n.t('checkpoints.title', { ns: 'chat' }) }));
    expect(await screen.findByRole('dialog')).toHaveTextContent('Native checkpoints');
  });
  it('honors a backend that disables native rewind', () => {
    state.rewind = false;
    render(<ChatHarnessContext.Provider value="native"><ConversationToolsButton /></ChatHarnessContext.Provider>);
    expect(screen.getByRole('button', { name: i18n.t('checkpoints.title', { ns: 'chat' }) })).toBeDisabled();
  });
  it('opens the visible compaction action independently of checkpoints', async () => {
    state.rewind = false;
    render(<ChatHarnessContext.Provider value="native"><ConversationToolsButton /></ChatHarnessContext.Provider>);
    const button = screen.getByRole('button', { name: i18n.t('compaction.title', { ns: 'chat' }) });
    expect(button).toBeEnabled();
    await userEvent.setup().click(button);
    expect(await screen.findByRole('dialog')).toHaveTextContent('Native compaction');
  });
  it.each([false, undefined])('requires advertised native compaction capability (%s)', value => {
    state.compaction = value;
    render(<ChatHarnessContext.Provider value="native"><ConversationToolsButton /></ChatHarnessContext.Provider>);
    expect(screen.getByRole('button', { name: i18n.t('compaction.title', { ns: 'chat' }) })).toBeDisabled();
  });
  it('keeps Claude conversation tools and compact routing untouched', async () => {
    render(<ChatHarnessContext.Provider value="claude"><ConversationToolsButton /></ChatHarnessContext.Provider>);
    expect(screen.queryByRole('button', { name: i18n.t('compaction.title', { ns: 'chat' }) })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: i18n.t('checkpoints.title', { ns: 'chat' }) })).not.toBeInTheDocument();
    await userEvent.setup().click(screen.getByRole('button', { name: /Search conversations and bookmarks/ }));
    expect(await screen.findByRole('dialog')).toHaveTextContent('Conversation search');
  });
  it('offers native chats the same conversation search and bookmarks panel', async () => {
    render(<ChatHarnessContext.Provider value="native"><ConversationToolsButton /></ChatHarnessContext.Provider>);
    expect(screen.getByRole('button', { name: i18n.t('checkpoints.title', { ns: 'chat' }) })).toBeInTheDocument();
    await userEvent.setup().click(screen.getByRole('button', { name: /Search conversations and bookmarks/ }));
    expect(await screen.findByRole('dialog')).toHaveTextContent('Conversation search');
  });
});
